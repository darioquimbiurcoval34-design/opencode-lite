//! ocl — agente de codigo ligero, un solo binario, sin servidor.
//!
//! Uso:
//!   ocl                        conversacion interactiva (nueva sesion)
//!   ocl -c                     continua la ultima sesion del directorio
//!   ocl "arregla el bug"       un solo turno y termina
//!   ocl --sessions             lista sesiones guardadas

mod agent;
mod config;
mod connect;
mod doctor;
mod llm;
mod prompt;
mod providers;
mod session;
mod tools;
mod tui;
mod types;
mod ui;
mod update;

use config::{Config, Overrides};
use session::Session;
use std::io::{IsTerminal, Write};
use std::path::PathBuf;
use ui::Ui;

const VERSION: &str = env!("CARGO_PKG_VERSION");

struct Args {
    model: Option<String>,
    provider: Option<String>,
    base_url: Option<String>,
    api_key: Option<String>,
    continuar: bool,
    sesion: Option<String>,
    one_shot: Option<String>,
    listar: bool,
    modelos: bool,
    conectar: bool,
    init: bool,
    tui: bool,
    actualizar: bool,
    doctor: bool,
    confirm: bool,
    jail: bool,
    // Indican si el flag se paso explicitamente (para distinguir de "no dado").
    confirm_fijado: bool,
    jail_fijado: bool,
    ayuda: bool,
    version: bool,
}

impl Default for Args {
    fn default() -> Self {
        Args {
            model: None,
            provider: None,
            base_url: None,
            api_key: None,
            continuar: false,
            sesion: None,
            one_shot: None,
            listar: false,
            modelos: false,
            conectar: false,
            init: false,
            tui: false,
            actualizar: false,
            doctor: false,
            confirm: false,
            jail: false,
            confirm_fijado: false,
            jail_fijado: false,
            ayuda: false,
            version: false,
        }
    }
}

fn parse_args() -> Args {
    let mut a = Args::default();
    let mut sueltos: Vec<String> = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => a.ayuda = true,
            "-V" | "--version" => a.version = true,
            "-c" | "--continue" => a.continuar = true,
            "-l" | "--sessions" | "--list" => a.listar = true,
            "--models" => a.modelos = true,
            "--doctor" => a.doctor = true,
            "--connect" => a.conectar = true,
            "--tui" => a.tui = true,
            "--update" => a.actualizar = true,
            "--init" => a.init = true,
            "--confirm" => {
                a.confirm = true;
                a.confirm_fijado = true;
            }
            "--no-confirm" => {
                a.confirm = false;
                a.confirm_fijado = true;
            }
            "--jail" => {
                a.jail = true;
                a.jail_fijado = true;
            }
            "--no-jail" => {
                a.jail = false;
                a.jail_fijado = true;
            }
            "-m" | "--model" => a.model = Some(valor(&mut it, &arg)),
            "-p" | "--provider" => a.provider = Some(valor(&mut it, &arg)),
            "-b" | "--base-url" => a.base_url = Some(valor(&mut it, &arg)),
            "-k" | "--key" => a.api_key = Some(valor(&mut it, &arg)),
            "-s" | "--session" => a.sesion = Some(valor(&mut it, &arg)),
            "-q" | "--print" => a.one_shot = Some(valor(&mut it, &arg)),
            otro if otro.starts_with("--model=") => a.model = Some(otro[8..].to_string()),
            otro if otro.starts_with("--provider=") => a.provider = Some(otro[11..].to_string()),
            otro if otro.starts_with("--base-url=") => a.base_url = Some(otro[11..].to_string()),
            otro if otro.starts_with("--key=") => a.api_key = Some(otro[6..].to_string()),
            otro if otro.starts_with("--session=") => a.sesion = Some(otro[10..].to_string()),
            otro if otro.starts_with('-') && otro.len() > 1 => {
                eprintln!("Opcion desconocida: {}", otro);
                eprintln!("Usa: ocl --help");
                std::process::exit(2);
            }
            texto => sueltos.push(texto.to_string()),
        }
    }
    if a.one_shot.is_none() && !sueltos.is_empty() {
        a.one_shot = Some(sueltos.join(" "));
    }
    a
}

/// Lee el valor de un flag; si falta, avisa y sale con codigo 2.
fn valor(it: &mut impl Iterator<Item = String>, flag: &str) -> String {
    match it.next() {
        Some(v) => v,
        None => {
            eprintln!("Falta el valor de {}.", flag);
            eprintln!("Usa: ocl --help");
            std::process::exit(2);
        }
    }
}

fn ayuda() -> String {
    format!(
        r#"ocl {VERSION} — agente de codigo ligero, sin servidor

USO
  ocl                          conversacion interactiva (sesion nueva)
  ocl -c                       continua la ultima sesion de este directorio
  ocl "tarea"                  un turno y termina
  ocl -q "tarea"               igual, pensado para scripts

MODELO
  -m, --model <nombre>         modelo (por defecto gpt-4o-mini / claude-sonnet-4-5)
  -p, --provider <openai|anthropic>
  -b, --base-url <url>         endpoint OpenAI-compatible (OpenRouter, Groq, DeepSeek,
                               Ollama, LM Studio...)
  -k, --key <clave>            clave de API (mejor por variable de entorno)

SEGURIDAD
  --confirm                    pide confirmacion antes de cada comando bash
  --jail                       confina las rutas al directorio de trabajo
  --no-confirm, --no-jail      desactivan la opcion correspondiente

SESIONES
  --models                     lista los modelos que ofrece el endpoint
  --connect                    asistente: proveedor, clave y modelo
  --tui                        interfaz de pantalla completa (o OCL_TUI=1)
  --update                     descarga e instala la ultima version
  -c, --continue               ultima sesion
  -s, --session <id>           sesion concreta
  -l, --sessions               lista las sesiones guardadas

VARIABLES DE ENTORNO
  OCL_API_KEY, OCL_MODEL, OCL_BASE_URL, OCL_PROVIDER
  OCL_CONFIRM, OCL_JAIL (1/true/si/yes o 0/false/no)
  OPENAI_API_KEY / OPENAI_BASE_URL / OPENAI_MODEL
  ANTHROPIC_API_KEY o ANTHROPIC_AUTH_TOKEN / ANTHROPIC_BASE_URL
  OCL_HOME (carpeta de datos, por defecto ~/.opencode-lite)

COMANDOS DENTRO DE LA CONVERSACION
  /help  /connect  /model <nombre>  /sessions  /new  /tools  /save  /exit

CONFIGURACION
  {cfg}  (se crea con ocl --init)
"#,
        cfg = Config::config_path().display()
    )
}

fn comando_init() -> Result<(), String> {
    let ruta = Config::config_path();
    if ruta.exists() {
        println!("Ya existe: {}", ruta.display());
        return Ok(());
    }
    if let Some(dir) = ruta.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("No se pudo crear {}: {}", dir.display(), e))?;
    }
    let ejemplo = r#"{{
  "provider": "openai",
  "base_url": "https://api.openai.com/v1",
  "api_key": "<tu clave>",
  "model": "gpt-4o-mini",
  "max_tokens": 4096,
  "max_steps": 25,
  "context_chars": 120000,
  "color": true
}}
"#;
    std::fs::write(&ruta, ejemplo).map_err(|e| format!("No se pudo escribir {}: {}", ruta.display(), e))?;
    println!("Configuracion creada en {}", ruta.display());
    println!("Editala y pon tu clave de API (o exporta OCL_API_KEY).");
    Ok(())
}

fn listar_sesiones() {
    let sesiones = Session::list();
    if sesiones.is_empty() {
        println!("No hay sesiones guardadas en {}", Session::dir().display());
        return;
    }
    println!("Sesiones en {}:", Session::dir().display());
    for (id, titulo, n) in sesiones {
        println!("  {:22}  {:3} msgs  {}", id, n, titulo);
    }
    println!("\nRetoma una con:  ocl --session <id>");
}

/// Carga la sesion pedida: -s <id>, o -c (ultima), o una nueva.
fn abrir_sesion(args: &Args, cfg: &Config, ui: &Ui) -> Session {
    if let Some(id) = &args.sesion {
        match Session::load(id) {
            Ok(s) => {
                ui.info(&format!("Sesion retomada: {} ({} mensajes)", s.id, s.messages.len()));
                return s;
            }
            Err(e) => ui.error(&format!("No se pudo abrir la sesion {}: {}", id, e)),
        }
    }
    if args.continuar {
        if let Some(s) = Session::latest() {
            ui.info(&format!("Sesion retomada: {} ({} mensajes)", s.id, s.messages.len()));
            return s;
        }
        ui.warn("No hay sesiones previas; empiezo una nueva.");
    }
    match Session::new(&cfg.model) {
        Ok(s) => s,
        Err(e) => {
            ui.error(&format!("No se pudo crear la sesion: {}", e));
            std::process::exit(1);
        }
    }
}

fn main() {
    let args = parse_args();

    if args.version {
        println!("ocl {}", VERSION);
        return;
    }
    if args.ayuda {
        println!("{}", ayuda());
        return;
    }
    if args.listar {
        listar_sesiones();
        return;
    }
    // Auto-actualizacion desde GitHub (ocl --update).
    if args.actualizar {
        let tui2 = Ui::new();
        match update::actualizar(&tui2) {
            Ok(msg) => println!("{}", msg),
            Err(e) => {
                tui2.error(&e);
                std::process::exit(1);
            }
        }
        return;
    }

    if args.init {
        if let Err(e) = comando_init() {
            eprintln!("error: {}", e);
            std::process::exit(1);
        }
        return;
    }

    let ov = Overrides {
        model: args.model.clone(),
        provider: args.provider.clone(),
        base_url: args.base_url.clone(),
        confirm: if args.confirm_fijado {
            Some(args.confirm)
        } else {
            None
        },
        jail: if args.jail_fijado {
            Some(args.jail)
        } else {
            None
        },
        api_key: args.api_key.clone(),
    };

    let mut cfg = match Config::load(&ov) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {}", e);
            eprintln!("\nPrueba: ocl --init   (crea la configuracion)");
            std::process::exit(1);
        }
    };

    let mut tui = Ui::new();
    tui.color = cfg.color;

    // Diagnostico del entorno (ocl --doctor).
    if args.doctor {
        let cwd_doc = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let codigo = doctor::run(&cfg, &cwd_doc, &tui);
        std::process::exit(codigo);
    }

    // Asistente para elegir proveedor, clave y modelo.
    if args.conectar {
        match connect::run(&cfg, &tui) {
            Ok(nuevo) => {
                cfg = nuevo;
                tui.dim(&format!("Activo: {}", cfg.summary()));
            }
            Err(e) => {
                tui.error(&e);
                std::process::exit(1);
            }
        }
        return;
    }

    // Listar los modelos que ofrece el endpoint configurado.
    if args.modelos {
        match llm::list_models(&cfg) {
            Ok(ids) => {
                if ids.is_empty() {
                    println!("El endpoint no devolvio modelos.");
                }
                for id in ids {
                    println!("{}", id);
                }
            }
            Err(e) => {
                tui.error(&e);
                std::process::exit(1);
            }
        }
        return;
    }

    let cwd: PathBuf = match std::env::current_dir() {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: no se pudo leer el directorio actual: {}", e);
            std::process::exit(1);
        }
    };

    let mut sess = abrir_sesion(&args, &cfg, &tui);

    // Modo de un solo turno (sin conversacion).
    if let Some(tarea) = args.one_shot.clone() {
        if let Err(e) = agent::run_turn(&cfg, &mut sess, &tarea, &cwd, &tui) {
            tui.error(&e);
            std::process::exit(1);
        }
        return;
    }

    // Interfaz de pantalla completa (opcional): --tui o OCL_TUI=1.
    // Solo si la salida es una terminal real; si falla, se cae al modo texto.
    let quiere_tui = args.tui
        || std::env::var("OCL_TUI")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
    if quiere_tui && std::io::stdout().is_terminal() {
        match tui::run(&cfg, &mut sess, &cwd) {
            Ok(()) => return,
            Err(e) => {
                tui.warn(&format!("TUI no disponible ({}); sigo en modo texto.", e));
            }
        }
    }

    tui.banner(&cfg.summary(), &cwd.display().to_string());
    tui.dim("Escribe tu tarea. /help para comandos, /exit para salir.");

    loop {
        let linea = match tui.prompt() {
            Some(l) => l,
            None => break, // EOF: entrada cerrada (tuberia, Ctrl+D)
        };
        let texto = linea.trim();
        if texto.is_empty() {
            continue;
        }

        // Comandos de barra.
        if texto.starts_with('/') {
            let mut partes = texto.splitn(2, ' ');
            let cmd = partes.next().unwrap_or("").to_lowercase();
            let resto = partes.next().unwrap_or("").trim().to_string();
            match cmd.as_str() {
                "/exit" | "/quit" | "/q" => break,
                "/help" => {
                    println!("{}", ayuda_comandos());
                }
                "/new" => match Session::new(&cfg.model) {
                    Ok(s) => {
                        sess = s;
                        tui.ok("Sesion nueva.");
                    }
                    Err(e) => tui.error(&e),
                },
                "/sessions" => listar_sesiones(),
                "/connect" => match connect::run(&cfg, &tui) {
                    Ok(nuevo) => {
                        cfg = nuevo;
                        tui.dim(&format!("Activo: {}", cfg.summary()));
                    }
                    Err(e) => tui.warn(&format!("Sin cambios: {}", e)),
                },
                "/tools" => {
                    for s in tools::specs() {
                        tui.info(&format!("{}: {}", s.name, s.description.lines().next().unwrap_or("")));
                    }
                }
                "/model" => {
                    if resto.is_empty() {
                        tui.info(&format!("Modelo actual: {} ({})", cfg.model, cfg.provider.as_str()));
                    } else {
                        cfg.model = resto.clone();
                        sess.model = resto.clone();
                        tui.ok(&format!("Modelo: {}", cfg.model));
                    }
                }
                "/save" => match sess.save() {
                    Ok(()) => tui.ok(&format!("Sesion guardada: {}", sess.id)),
                    Err(e) => tui.error(&e),
                },
                "/cwd" => tui.info(&format!("Directorio: {}", cwd.display())),
                otro => tui.warn(&format!("Comando desconocido: {}. Prueba /help", otro)),
            }
            continue;
        }

        // Turno normal del agente.
        if let Err(e) = agent::run_turn(&cfg, &mut sess, texto, &cwd, &tui) {
            tui.error(&e);
            let _ = std::io::stdout().flush();
        }
    }

    let _ = sess.save();
    tui.dim(&format!("Sesion {} guardada. Vuelve con: ocl -c", sess.id));
}

fn ayuda_comandos() -> String {
    [
        "Comandos:",
        "  /help            esta ayuda",
        "  /model [nombre]  muestra o cambia el modelo",
        "  /new             empieza una sesion nueva",
        "  /sessions        lista sesiones guardadas",
        "  /connect         conecta un proveedor (clave + modelo)",
        "  /tools           herramientas disponibles",
        "  /cwd             directorio de trabajo",
        "  /save            guarda la sesion ahora",
        "  /exit            salir",
    ]
    .join("\n")
}
