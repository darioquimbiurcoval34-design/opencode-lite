//! Bucle del agente: envia el mensaje, ejecuta las herramientas que pida el
//! modelo y repite hasta que el modelo responde sin herramientas.

use crate::config::Config;
use crate::llm;
use crate::prompt;
use crate::session::Session;
use crate::tools;
use crate::types::{Message, Part, ToolCall};
use crate::ui::Ui;
use std::path::Path;
use std::time::Instant;

/// Salida del bucle del agente. La implementan el modo texto (`Ui`) y la TUI.
pub trait Output {
    fn stream(&self, text: &str);
    fn newline(&self);
    fn tool_start(&self, name: &str, args: &str);
    fn tool_end(&self, ok: bool, ms: u128);
    fn warn(&self, msg: &str);
    #[allow(dead_code)]
    fn info(&self, msg: &str);
    #[allow(dead_code)]
    fn ok(&self, msg: &str);
}

impl Output for Ui {
    fn stream(&self, text: &str) {
        Ui::stream(self, text)
    }
    fn newline(&self) {
        Ui::newline(self)
    }
    fn tool_start(&self, name: &str, args: &str) {
        Ui::tool_start(self, name, args)
    }
    fn tool_end(&self, ok: bool, ms: u128) {
        Ui::tool_end(self, ok, ms)
    }
    fn warn(&self, msg: &str) {
        Ui::warn(self, msg)
    }
    fn info(&self, msg: &str) {
        Ui::info(self, msg)
    }
    fn ok(&self, msg: &str) {
        Ui::ok(self, msg)
    }
}

/// Lista legible de herramientas para el prompt de sistema.
pub fn tools_block() -> String {
    tools::specs()
        .iter()
        .map(|s| format!("- `{}`: {}", s.name, first_line(&s.description)))
        .collect::<Vec<_>>()
        .join("\n")
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("").trim()
}

/// Prompt de sistema completo: base + reglas del proyecto si existen.
pub fn system_prompt(cwd: &Path) -> String {
    let mut p = prompt::system_prompt(cwd, &tools_block());
    if let Some(rules) = prompt::project_rules(cwd) {
        p.push_str("\n\n");
        p.push_str(&rules);
    }
    p
}

/// Vista corta de los argumentos para mostrar en pantalla.
fn preview(arguments: &str) -> String {
    let limpio = arguments.replace('\n', " ").replace("  ", " ");
    let limpio = limpio.trim();
    if limpio.len() <= 110 {
        return limpio.to_string();
    }
    let mut corte = 110;
    while corte > 0 && !limpio.is_char_boundary(corte) {
        corte -= 1;
    }
    format!("{}...", &limpio[..corte])
}

/// Ejecuta un turno completo del usuario.
///
/// Anade el mensaje del usuario a la sesion y buclea: pedir al modelo ->
/// ejecutar herramientas -> devolver resultados, hasta que el modelo contesta
/// sin herramientas o se alcanza `max_steps`.
pub fn run_turn(
    cfg: &Config,
    sess: &mut Session,
    user_text: &str,
    cwd: &Path,
    ui: &dyn Output,
) -> Result<(), String> {
    sess.push_part("user", Part::Text { text: user_text.to_string() });

    let specs = tools::specs();
    let system = system_prompt(cwd);
    let mut steps: u32 = 0;

    loop {
        if steps >= cfg.max_steps {
            ui.warn(&format!(
                "Limite de {} pasos alcanzado. Escribe 'continua' para seguir.",
                cfg.max_steps
            ));
            break;
        }
        steps += 1;

        // La poda de contexto evita que la sesion crezca sin control en PC pequenos.
        sess.prune(cfg.context_chars);

        let turn = {
            let mut emitir = |trozo: &str| ui.stream(trozo);
            llm::chat(cfg, &system, &sess.messages, &specs, &mut emitir)
        }?;

        // Montar el mensaje del asistente con lo que devolvio el modelo.
        let mut partes: Vec<Part> = Vec::new();
        if !turn.text.is_empty() {
            partes.push(Part::Text {
                text: turn.text.clone(),
            });
        }
        for tc in &turn.tool_calls {
            partes.push(Part::ToolCall {
                id: tc.id.clone(),
                name: tc.name.clone(),
                arguments: tc.arguments.clone(),
            });
        }

        if partes.is_empty() {
            ui.warn("El modelo respondio vacio.");
            break;
        }
        sess.messages.push(Message::assistant(partes));
        if !turn.text.is_empty() {
            ui.newline();
        }

        // Aviso honesto cuando el modelo se queda sin presupuesto de salida.
        if turn.stop_reason == "max_tokens" || turn.stop_reason == "length" {
            ui.warn("La respuesta se corto por limite de tokens (sube max_tokens o pide 'continua').");
        }

        if turn.tool_calls.is_empty() {
            break;
        }

        // Ejecutar las herramientas pedidas, en orden.
        for tc in &turn.tool_calls {
            ejecutar(cfg, sess, tc, cwd, ui);
        }
        let _ = sess.save();
    }

    sess.save()?;
    Ok(())
}

/// Ejecuta una herramienta y anota su resultado en la sesion.
fn ejecutar(cfg: &Config, sess: &mut Session, tc: &ToolCall, cwd: &Path, ui: &dyn Output) {
    ui.tool_start(&tc.name, &preview(&tc.arguments));
    let inicio = Instant::now();
    // Confirmacion opcional (OCL_CONFIRM=1 / --confirm) y jaula (OCL_JAIL=1 / --jail).
    let confirmar = |cmd: &str| -> bool { pedir_confirmacion(cmd) };
    let op = tools::Opciones {
        jaula: cfg.jail,
        confirmar: if cfg.confirm { Some(&confirmar) } else { None },
    };
    let out = tools::run(&tc.name, &tc.arguments, cwd, &op);
    let ms = inicio.elapsed().as_millis();
    ui.tool_end(!out.is_error, ms);

    // El resultado se marca tambien en el texto para modelos que ignoran el flag.
    let mut salida = out.output;
    if out.is_error && !salida.starts_with("ERROR") {
        salida = format!("ERROR: {}", salida);
    }
    let limite = cfg.context_chars / 4;
    let salida = recortar(&salida, limite.max(4000));

    sess.push_part(
        "user",
        Part::ToolResult {
            id: tc.id.clone(),
            name: tc.name.clone(),
            output: salida,
            is_error: out.is_error,
        },
    );
}

/// Recorta una cadena larga conservando el final (lo util suele estar ahi).
fn recortar(texto: &str, max: usize) -> String {
    if texto.len() <= max {
        return texto.to_string();
    }
    let mut inicio = texto.len() - max;
    while inicio < texto.len() && !texto.is_char_boundary(inicio) {
        inicio += 1;
    }
    format!("... (salida recortada)\n{}", &texto[inicio..])
}

/// Pregunta por teclado si se permite ejecutar un comando de `bash`.
/// Se usa cuando `OCL_CONFIRM=1` o `--confirm`. Ante cualquier duda (EOF,
/// error de lectura) se rechaza.
fn pedir_confirmacion(cmd: &str) -> bool {
    use std::io::Write;
    print!("
  ejecutar en bash?  {}
  [s/N] ", cmd);
    let _ = std::io::stdout().flush();
    let mut buf = String::new();
    match std::io::stdin().read_line(&mut buf) {
        Ok(0) | Err(_) => false,
        Ok(_) => {
            let r = buf.trim().to_ascii_lowercase();
            r == "s" || r == "si" || r == "y" || r == "yes"
        }
    }
}
