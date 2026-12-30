//! Diagnostico de la instalacion (`ocl --doctor`).
//!
//! Ejecuta una bateria de comprobaciones sobre la configuracion, la red, el
//! modelo configurado y las herramientas locales, e imprime una linea por
//! comprobacion. Nunca pide entrada al usuario: funciona con stdin no interactivo.

use crate::config::Config;
use crate::llm::list_models;
use crate::tools::{self, Opciones};
use crate::ui::Ui;
use std::path::Path;

/// Ejecuta el diagnostico de `ocl --doctor`. Devuelve 0 si todo esta bien y 1 si hay fallos.
pub fn run(cfg: &Config, cwd: &Path, ui: &Ui) -> i32 {
    // Contadores del resumen final.
    let mut pasadas: usize = 0;
    let mut fallidas: usize = 0;
    let mut avisos: usize = 0;

    // Opciones de herramientas: mismo modo jaula que la sesion, sin confirmacion
    // (el diagnostico no puede bloquearse esperando a stdin).
    let op = Opciones {
        jaula: cfg.jail,
        confirmar: None,
    };

    ui.header("ocl doctor");

    // --- 1) version (informativo, siempre ok) ---
    ui.ok(&format!("version: {}", env!("CARGO_PKG_VERSION")));
    pasadas += 1;

    // --- 2) config: ruta y si existe ---
    let ruta_cfg = Config::config_path();
    if ruta_cfg.exists() {
        ui.ok(&format!("config: {}", ruta_cfg.display()));
        pasadas += 1;
    } else {
        // Un archivo ausente no es un fallo: se usan variables de entorno o valores por defecto.
        ui.info(&format!("config: {} (no existe)", ruta_cfg.display()));
        pasadas += 1;
    }

    // --- 3) proveedor: proveedor, modelo y host ---
    ui.ok(&format!("proveedor: {}", cfg.summary()));
    pasadas += 1;

    // --- 4) clave de API ---
    let clave = cfg.api_key.trim();
    if clave.is_empty() {
        if es_local(&cfg.base_url) {
            ui.ok(&format!(
                "clave de API: sin clave (host local, no hace falta): {}",
                cfg.base_url
            ));
            pasadas += 1;
        } else {
            ui.error(&format!(
                "clave de API: falta la clave para {} (define OCL_API_KEY o guarda api_key en config.json)",
                cfg.base_url
            ));
            fallidas += 1;
        }
    } else {
        // Solo se muestran los 4 ultimos caracteres; la clave completa nunca sale.
        let longitud = clave.chars().count();
        let mas_corta: String = clave
            .chars()
            .rev()
            .take(4)
            .collect::<Vec<char>>()
            .into_iter()
            .rev()
            .collect();
        ui.ok(&format!(
            "clave de API: ...{} ({} caracteres)",
            mas_corta, longitud
        ));
        pasadas += 1;
    }

    // --- 5) conexion: listar modelos del proveedor ---
    let modelos = match list_models(cfg) {
        Ok(lista) => {
            ui.ok(&format!("conexion: ok, {} modelos disponibles", lista.len()));
            pasadas += 1;
            Some(lista)
        }
        Err(e) => {
            ui.error(&format!("conexion: {}", recortar(&e, 200)));
            fallidas += 1;
            None
        }
    };

    // --- 6) modelo disponible (solo si la conexion funciono) ---
    if let Some(lista) = modelos.as_ref() {
        if lista.iter().any(|m| m == &cfg.model) {
            ui.ok(&format!("modelo disponible: {}", cfg.model));
            pasadas += 1;
        } else {
            // Un modelo desconocido no es un fallo: el proveedor puede aceptarlo igual.
            let cerca = parecidos(&cfg.model, lista);
            let sufijo = if cerca.is_empty() {
                String::new()
            } else {
                format!(" - parecidos: {}", cerca.join(", "))
            };
            ui.warn(&format!(
                "modelo disponible: '{}' no aparece en la lista{}",
                cfg.model, sufijo
            ));
            avisos += 1;
        }
    }

    // --- 7) herramienta bash ---
    let bash = tools::run(
        "bash",
        r#"{"command":"echo ocl-ok"}"#,
        cwd,
        &op,
    );
    if !bash.is_error && bash.output.contains("ocl-ok") {
        ui.ok("herramienta bash: ok");
        pasadas += 1;
    } else {
        ui.error(&format!(
            "herramienta bash: fallo ({})",
            recortar(bash.output.trim(), 120)
        ));
        fallidas += 1;
    }

    // --- 8) escritura en cwd ---
    let prueba_escritura = cwd.join(".ocl-doctor-test");
    match std::fs::write(&prueba_escritura, "ocl-escritura\n") {
        Ok(_) => {
            let _ = std::fs::remove_file(&prueba_escritura);
            ui.ok(&format!("escritura en cwd: ok ({})", cwd.display()));
            pasadas += 1;
        }
        Err(e) => {
            ui.error(&format!(
                "escritura en cwd: fallo en {}: {}",
                cwd.display(),
                recortar(&e.to_string(), 120)
            ));
            fallidas += 1;
        }
    }

    // --- 9) herramienta read ---
    let nombre_read = ".ocl-doctor-test2";
    let ruta_read = cwd.join(nombre_read);
    let texto_read = "ocl-lectura-ok";
    match std::fs::write(&ruta_read, texto_read) {
        Ok(_) => {
            let args = format!(r#"{{"path":"{}"}}"#, nombre_read);
            let leido = tools::run("read", &args, cwd, &op);
            let _ = std::fs::remove_file(&ruta_read);
            if !leido.is_error && leido.output.contains(texto_read) {
                ui.ok("herramienta read: ok");
                pasadas += 1;
            } else {
                ui.error(&format!(
                    "herramienta read: fallo ({})",
                    recortar(leido.output.trim(), 120)
                ));
                fallidas += 1;
            }
        }
        Err(e) => {
            ui.error(&format!(
                "herramienta read: no se pudo preparar el archivo de prueba: {}",
                recortar(&e.to_string(), 120)
            ));
            fallidas += 1;
        }
    }

    // --- 10) seguridad: estado de confirm y jail ---
    ui.ok(&format!(
        "seguridad: confirm={} jail={}",
        on_off(cfg.confirm),
        on_off(cfg.jail)
    ));
    pasadas += 1;

    // --- resumen final ---
    ui.header(&format!(
        "resultado: {} ok, {} fallos, {} avisos",
        pasadas, fallidas, avisos
    ));
    if fallidas > 0 {
        1
    } else {
        0
    }
}

/// `true` si la URL apunta a una maquina local (no hace falta clave de API).
fn es_local(url: &str) -> bool {
    let resto = match url.find("://") {
        Some(i) => &url[i + 3..],
        None => url,
    };
    let host = match resto.find('/') {
        Some(i) => &resto[..i],
        None => resto,
    };
    // Quitamos el puerto para comparar solo el nombre del host.
    let nombre = if let Some(resto) = host.strip_prefix('[') {
        // IPv6 entre corchetes: "[::1]:8080" o "[::1]".
        match resto.split_once(']') {
            Some((h, _)) => h,
            None => resto,
        }
    } else {
        match host.rsplit_once(':') {
            Some((h, _)) => h,
            None => host,
        }
    };
    matches!(
        nombre.to_ascii_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "0.0.0.0" | "::1"
    )
}

/// Nombre legible de un interruptor booleano de seguridad.
fn on_off(v: bool) -> &'static str {
    if v {
        "on"
    } else {
        "off"
    }
}

/// Recorta un texto a `max` caracteres (anadiendo "..." si sobra texto).
fn recortar(texto: &str, max: usize) -> String {
    let limpio = texto.replace(['\r', '\n'], " ");
    let total = limpio.chars().count();
    if total <= max {
        return limpio;
    }
    let mut salida: String = limpio.chars().take(max).collect();
    salida.push_str("...");
    salida
}

/// Sugiere hasta tres nombres de modelo parecidos al pedido.
fn parecidos(modelo: &str, modelos: &[String]) -> Vec<String> {
    let minus = modelo.to_ascii_lowercase();
    // Prefijo anterior a los dos puntos ("llama3:8b" -> "llama3").
    let prefijo = match minus.split_once(':') {
        Some((p, _)) => p.to_string(),
        None => minus.clone(),
    };

    // Primera pasada: mismo prefijo o que lo contenga.
    let mut salida: Vec<String> = modelos
        .iter()
        .filter(|m| {
            let lm = m.to_ascii_lowercase();
            !prefijo.is_empty() && (lm == prefijo || lm.starts_with(&prefijo) || lm.contains(&prefijo))
        })
        .cloned()
        .collect();

    // Segunda pasada: una porcion corta del nombre pedido.
    if salida.is_empty() {
        let trozo: String = minus.chars().take(4).collect();
        if !trozo.is_empty() {
            salida = modelos
                .iter()
                .filter(|m| m.to_ascii_lowercase().contains(&trozo))
                .cloned()
                .collect();
        }
    }

    salida.truncate(3);
    salida
}
