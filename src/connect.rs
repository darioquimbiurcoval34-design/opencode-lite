//! Asistente interactivo `/connect`: elige proveedor, clave y modelo, prueba la
//! conexion y guarda el resultado en `~/.opencode-lite/config.json`.
//!
//! Reglas de seguridad:
//!   - Nunca se imprime la clave completa (como mucho sus 4 ultimos caracteres).
//!   - Ninguna entrada del usuario se desempaqueta con `unwrap()`: un EOF en
//!     cualquier pregunta cancela el asistente.

use crate::config::Config;
use crate::providers::{self, Preset};
use crate::ui::Ui;

/// Ancho objetivo (en columnas) de las lineas del listado de proveedores.
const ANCHO: usize = 80;
/// Maximo de modelos que se listan numerados antes de resumir el resto.
const MAX_LISTADOS: usize = 40;

/// Pide una linea con `ui.ask`. Un EOF (`None`) se trata como cancelacion.
fn preguntar(ui: &Ui, etiqueta: &str) -> Result<String, String> {
    match ui.ask(etiqueta) {
        Some(valor) => Ok(valor),
        None => Err("cancelado".to_string()),
    }
}

/// Recorta un texto a `max` caracteres (con `…` al final si sobra) para que las
/// lineas no se desborden de las 80 columnas.
fn recorta(texto: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if texto.chars().count() <= max {
        return texto.to_string();
    }
    let corte: String = texto.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", corte.trim_end())
}

/// `true` para respuestas afirmativas escritas por el usuario.
fn es_si(respuesta: &str) -> bool {
    matches!(
        respuesta.trim().to_ascii_lowercase().as_str(),
        "s" | "si" | "sí" | "y" | "yes" | "1"
    )
}

/// Ultimos `n` caracteres de un texto; se usa solo como pista de la clave.
fn cola(texto: &str, n: usize) -> String {
    let total = texto.chars().count();
    texto.chars().skip(total.saturating_sub(n)).collect()
}

/// Resumen corto de los modelos de un preset, para la linea del listado.
fn resumen_modelos(preset: &Preset) -> String {
    if preset.models.is_empty() {
        return String::new();
    }
    let mut texto = preset
        .models
        .iter()
        .take(2)
        .copied()
        .collect::<Vec<&str>>()
        .join(", ");
    if preset.models.len() > 2 {
        texto.push_str(&format!(" +{}", preset.models.len() - 2));
    }
    format!(" ({})", texto)
}

/// Resuelve lo escrito por el usuario a un preset: numero (1-based), id exacto
/// o id parcial (el que empieza por el texto escrito).
fn resolver(entrada: &str) -> Option<&'static Preset> {
    let texto = entrada.trim();
    if texto.is_empty() {
        return None;
    }
    // 1) numero de la lista (1-based)
    if let Ok(n) = texto.parse::<usize>() {
        if n >= 1 {
            if let Some(p) = providers::presets().get(n - 1) {
                return Some(p);
            }
        }
    }
    // 2) id exacto, tal cual o en minusculas
    if let Some(p) = providers::find(texto) {
        return Some(p);
    }
    let minus = texto.to_ascii_lowercase();
    if let Some(p) = providers::find(&minus) {
        return Some(p);
    }
    // 3) id parcial (sin distinguir mayusculas)
    providers::presets()
        .iter()
        .find(|p| p.id.to_ascii_lowercase().starts_with(&minus))
}

/// Asistente interactivo `/connect`. Pide proveedor, clave y modelo, prueba la
/// conexion y guarda el resultado en ~/.opencode-lite/config.json.
pub fn run(base: &Config, ui: &Ui) -> Result<Config, String> {
    ui.header("Conectar un proveedor");

    // --- 1) Claves ya presentes en el entorno (solo nombres, nunca valores) ---
    let detectadas = providers::detect_env_keys();
    if !detectadas.is_empty() {
        let lista: Vec<String> = detectadas
            .iter()
            .map(|(id, var)| format!("{} ({})", id, var))
            .collect();
        ui.warn(&format!(
            "Claves detectadas en tu entorno: {}",
            lista.join(", ")
        ));
    }

    // --- 2) Listado numerado de proveedores ---
    let disponibles = providers::presets();
    if disponibles.is_empty() {
        ui.error("No hay proveedores disponibles.");
        return Err("no hay proveedores disponibles".to_string());
    }
    for (i, p) in disponibles.iter().enumerate() {
        let izquierda = format!("  {:>2}) {:<14}", i + 1, p.id);
        let ancho = ANCHO.saturating_sub(izquierda.chars().count());
        let derecha = format!("{}{}", p.name, resumen_modelos(p));
        println!("{}{}", izquierda, recorta(&derecha, ancho));
        // Segunda linea, tenue: URL base y nota del proveedor.
        let detalle = if p.note.is_empty() {
            p.base_url.to_string()
        } else {
            format!("{} · {}", p.base_url, p.note)
        };
        ui.dim(&format!("      {}", recorta(&detalle, ANCHO - 8)));
    }

    // --- 3) Eleccion del proveedor ---
    let entrada = preguntar(ui, "Numero o id del proveedor (Enter para cancelar): ")?;
    if entrada.trim().is_empty() {
        return Err("cancelado".to_string());
    }
    let preset = match resolver(&entrada) {
        Some(p) => p,
        None => {
            ui.error("Proveedor desconocido");
            return Err(format!("proveedor desconocido: {}", entrada.trim()));
        }
    };

    // --- 4) URL base (solo el preset "custom" la pide a mano) ---
    let mut base_url = preset.base_url.to_string();
    if preset.id == "custom" {
        let escrita = preguntar(ui, "URL base (ej. https://miapi.com/v1): ")?;
        let escrita = escrita.trim();
        if escrita.is_empty() {
            ui.error("La URL base no puede estar vacia.");
            return Err("falta la URL base".to_string());
        }
        base_url = escrita.to_string();
    }
    // Sin barra final, igual que hace `Config::load`.
    while base_url.ends_with('/') && base_url.len() > 1 {
        base_url.pop();
    }

    // --- 5) Clave de API ---
    let mut api_key = String::new();
    let mut desde_entorno = false;
    if let Some(detectada) = providers::env_key(preset) {
        let resp = preguntar(
            ui,
            &format!(
                "Se detecto {} en tu entorno. Usarla? [S/n] ",
                preset.key_env
            ),
        )?;
        if resp.trim().is_empty() || es_si(&resp) {
            api_key = detectada;
            desde_entorno = true;
        }
    }
    if !desde_entorno {
        if !preset.key_url.is_empty() {
            ui.info(&format!("Conseguir una clave: {}", preset.key_url));
        }
        api_key = preguntar(ui, "Clave de API (Enter para dejarla vacia): ")?
            .trim()
            .to_string();
    }
    if api_key.is_empty() && !preset.key_optional {
        ui.error("Sin clave no se puede usar este proveedor.");
        return Err("falta la clave de API".to_string());
    }
    if !api_key.is_empty() {
        // Pista minima: solo los ultimos 4 caracteres.
        ui.dim(&format!("clave ...{}", cola(&api_key, 4)));
    }

    // --- 6) Configuracion candidata (parte de la actual) ---
    let mut cfg = base.clone();
    cfg.provider = preset.provider;
    cfg.base_url = base_url;
    cfg.api_key = api_key;
    cfg.model = preset
        .models
        .first()
        .map(|m| m.to_string())
        .unwrap_or_default();

    // --- 7) Prueba de conexion: listar modelos (GET /models) ---
    // Algunos proxies no soportan ese endpoint (404); en ese caso se avisa y se
    // deja al usuario decidir si guarda igualmente.
    let remotos: Option<Vec<String>> = match crate::llm::list_models(&cfg) {
        Ok(lista) => {
            ui.ok(&format!(
                "Conexion correcta: {} modelos disponibles.",
                lista.len()
            ));
            Some(lista)
        }
        Err(e) => {
            ui.warn(&format!("No se pudo listar modelos: {}", e));
            let resp = preguntar(ui, "Guardar igualmente? [s/N] ")?;
            if !es_si(&resp) {
                ui.error("No se guardo nada.");
                return Err("cancelado".to_string());
            }
            None
        }
    };

    // --- 8) Eleccion del modelo ---
    // Candidatos: los del preset si los trae; si no, los que devolvio el endpoint.
    let candidatos: Vec<String> = if !preset.models.is_empty() {
        preset.models.iter().map(|m| m.to_string()).collect()
    } else {
        remotos.unwrap_or_default()
    };

    if candidatos.is_empty() {
        // Sin listas usables: se pide el nombre a mano.
        let escrito = preguntar(ui, "Nombre del modelo: ")?;
        let escrito = escrito.trim();
        if !escrito.is_empty() {
            cfg.model = escrito.to_string();
        } else if cfg.model.is_empty() {
            // No habia modelo previo: se conserva el de la configuracion base.
            cfg.model = base.model.clone();
        }
    } else {
        let mostrados = candidatos.len().min(MAX_LISTADOS);
        for (i, m) in candidatos.iter().take(MAX_LISTADOS).enumerate() {
            println!("  {:>2}) {}", i + 1, recorta(m, ANCHO - 8));
        }
        if candidatos.len() > mostrados {
            ui.dim(&format!("... y {} mas", candidatos.len() - mostrados));
        }
        let defecto = candidatos.first().cloned().unwrap_or_default();
        let escrito = preguntar(
            ui,
            &format!("Modelo (numero, nombre, o Enter para {}): ", defecto),
        )?;
        let escrito = escrito.trim();
        let elegido = if escrito.is_empty() {
            defecto
        } else {
            // Numero dentro de rango -> ese modelo; cualquier otra cosa -> el
            // texto tal cual, como nombre de modelo.
            match escrito.parse::<usize>() {
                Ok(n) if n >= 1 && n <= candidatos.len() => candidatos
                    .get(n - 1)
                    .cloned()
                    .unwrap_or_else(|| escrito.to_string()),
                _ => escrito.to_string(),
            }
        };
        cfg.model = elegido;
    }

    if cfg.model.trim().is_empty() {
        ui.error("Hace falta un nombre de modelo.");
        return Err("modelo vacio".to_string());
    }

    // --- 9) Guardar la configuracion ---
    cfg.save()?;
    ui.ok(&format!("Guardado en {}", Config::config_path().display()));
    ui.ok(&format!(
        "Modelo activo: {} ({})",
        cfg.model,
        cfg.provider.as_str()
    ));
    ui.dim("Tu clave queda en ese archivo, en tu carpeta personal. No lo subas a un repositorio.");

    // --- 10) ---
    Ok(cfg)
}
