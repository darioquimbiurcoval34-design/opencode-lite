//! Configuracion de la aplicacion: proveedor, modelo, base_url y clave de API.
//!
//! Orden de prioridad al resolver cada valor:
//!   1. `Overrides` (flags de linea de comandos)
//!   2. Variables de entorno
//!   3. Archivo `~/.opencode-lite/config.json`
//!   4. Valores por defecto

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Proveedor de la API del modelo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    OpenAi,
    Anthropic,
}

impl Provider {
    /// Nombre corto, tal como se muestra en `summary()`.
    pub fn as_str(&self) -> &'static str {
        match self {
            Provider::OpenAi => "openai",
            Provider::Anthropic => "anthropic",
        }
    }

    /// Modelo por defecto de cada proveedor.
    fn default_model(&self) -> &'static str {
        match self {
            Provider::OpenAi => "gpt-4o-mini",
            Provider::Anthropic => "claude-sonnet-4-5",
        }
    }

    /// URL base por defecto de cada proveedor.
    fn default_base_url(&self) -> &'static str {
        match self {
            Provider::OpenAi => "https://api.openai.com/v1",
            Provider::Anthropic => "https://api.anthropic.com",
        }
    }

    /// Variables de entorno donde se busca la clave de este proveedor.
    fn key_envs(&self) -> &'static [&'static str] {
        match self {
            Provider::OpenAi => &["OPENAI_API_KEY"],
            Provider::Anthropic => &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"],
        }
    }

    /// Variables de entorno donde se busca la URL base de este proveedor.
    fn url_envs(&self) -> &'static [&'static str] {
        match self {
            Provider::OpenAi => &["OPENAI_BASE_URL"],
            Provider::Anthropic => &["ANTHROPIC_BASE_URL"],
        }
    }

}

/// Valores que llegan desde la linea de comandos y tienen maxima prioridad.
#[derive(Clone, Debug, Default)]
pub struct Overrides {
    pub model: Option<String>,
    pub provider: Option<String>,
    pub base_url: Option<String>,
    pub confirm: Option<bool>,
    pub jail: Option<bool>,
    pub api_key: Option<String>,
}

/// Configuracion final ya resuelta.
#[derive(Clone, Debug)]
pub struct Config {
    pub provider: Provider,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub max_tokens: u32,
    pub temperature: Option<f32>,
    pub max_steps: u32,
    pub context_chars: usize,
    pub color: bool,
    /// Pide confirmacion antes de ejecutar comandos `bash`.
    pub confirm: bool,
    /// Confina todas las rutas al directorio de trabajo.
    pub jail: bool,
}

/// Contenido opcional de `~/.opencode-lite/config.json`.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
struct FileConfig {
    provider: Option<String>,
    base_url: Option<String>,
    api_key: Option<String>,
    model: Option<String>,
    max_tokens: Option<u32>,
    temperature: Option<f32>,
    max_steps: Option<u32>,
    context_chars: Option<usize>,
    color: Option<bool>,
    confirm: Option<bool>,
    jail: Option<bool>,
}

/// Lee una variable de entorno, devolviendo `None` si no existe o esta vacia.
fn env(name: &str) -> Option<String> {
    match std::env::var(name) {
        Ok(v) => {
            let t = v.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_string())
            }
        }
        Err(_) => None,
    }
}

/// Primer valor no vacio de una lista de variables de entorno.
fn env_first(names: &[&str]) -> Option<String> {
    names.iter().find_map(|n| env(n))
}

/// Interpreta un valor booleano de variable de entorno o configuracion.
fn parse_bool(s: &str) -> Option<bool> {
    match s.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "si" | "sí" | "yes" => Some(true),
        "0" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// Interpreta el nombre de un proveedor de forma tolerante.
fn parse_provider(s: &str) -> Option<Provider> {
    match s.trim().to_ascii_lowercase().as_str() {
        "anthropic" | "claude" => Some(Provider::Anthropic),
        "openai" | "gpt" | "openai-compatible" | "compatible" | "ollama" | "local" => {
            Some(Provider::OpenAi)
        }
        _ => None,
    }
}

/// Extrae el host (con puerto si lo hay) de una URL, sin depender de crates externos.
fn host_of(url: &str) -> &str {
    let resto = match url.find("://") {
        Some(i) => &url[i + 3..],
        None => url,
    };
    match resto.find('/') {
        Some(i) => &resto[..i],
        None => resto,
    }
}

/// `true` si la URL apunta a una maquina local (no hace falta clave de API).
fn is_local_host(url: &str) -> bool {
    let host = host_of(url).to_ascii_lowercase();
    // Quitamos el puerto para comparar solo el nombre del host.
    let nombre = match host.rsplit_once(':') {
        Some((h, _)) => h.to_string(),
        None => host.clone(),
    };
    matches!(nombre.as_str(), "localhost" | "127.0.0.1" | "0.0.0.0" | "[::1]" | "::1")
}

impl Config {
    /// Directorio de datos de la aplicacion (`~/.opencode-lite`).
    ///
    /// Usa `OCL_HOME` si esta definido; si no, `USERPROFILE` en Windows o `HOME`
    /// en el resto de sistemas. Crea el directorio si no existe.
    pub fn data_dir() -> PathBuf {
        if let Some(home) = env("OCL_HOME") {
            let p = PathBuf::from(home);
            let _ = std::fs::create_dir_all(&p);
            return p;
        }
        let base = if cfg!(windows) {
            env("USERPROFILE").or_else(|| env("HOME"))
        } else {
            env("HOME").or_else(|| env("USERPROFILE"))
        };
        let p = match base {
            Some(b) => PathBuf::from(b).join(".opencode-lite"),
            // Ultimo recurso: directorio actual.
            None => PathBuf::from(".opencode-lite"),
        };
        let _ = std::fs::create_dir_all(&p);
        p
    }

    /// Ruta del archivo de configuracion `~/.opencode-lite/config.json`.
    pub fn config_path() -> PathBuf {
        Self::data_dir().join("config.json")
    }

    /// Lee el archivo de configuracion. Un archivo ausente o corrupto se ignora
    /// (se usan los valores por defecto).
    fn read_file_config() -> FileConfig {
        let ruta = Self::config_path();
        let texto = match std::fs::read_to_string(&ruta) {
            Ok(t) => t,
            Err(_) => return FileConfig::default(),
        };
        serde_json::from_str::<FileConfig>(&texto).unwrap_or_default()
    }

    /// Resuelve la configuracion aplicando las prioridades descritas arriba.
    pub fn load(ov: &Overrides) -> Result<Config, String> {
        let file = Self::read_file_config();

        // --- Modelo: overrides > OCL_MODEL > (OPENAI_MODEL | ANTHROPIC_MODEL) > archivo ---
        let modelo_previo = ov
            .model
            .clone()
            .or_else(|| env("OCL_MODEL"))
            .or_else(|| env("OPENAI_MODEL"))
            .or_else(|| env("ANTHROPIC_MODEL"))
            .or_else(|| file.model.clone());

        // --- Proveedor: overrides > env > archivo > deteccion automatica ---
        let proveedor_explicito = ov
            .provider
            .as_deref()
            .and_then(parse_provider)
            .or_else(|| env("OCL_PROVIDER").as_deref().and_then(parse_provider))
            .or_else(|| file.provider.as_deref().and_then(parse_provider));

        let provider = match proveedor_explicito {
            Some(p) => p,
            None => {
                // 1) Si el modelo empieza por "claude" -> Anthropic.
                let por_modelo = modelo_previo
                    .as_deref()
                    .map(|m| m.trim().to_ascii_lowercase().starts_with("claude"))
                    .unwrap_or(false);
                let hay_openai = env("OPENAI_API_KEY").is_some();
                let hay_anthropic = env("ANTHROPIC_API_KEY").is_some()
                    || env("ANTHROPIC_AUTH_TOKEN").is_some();
                if por_modelo {
                    Provider::Anthropic
                } else if hay_anthropic && !hay_openai {
                    Provider::Anthropic
                } else {
                    Provider::OpenAi
                }
            }
        };

        // --- base_url ---
        let mut base_url = ov
            .base_url
            .clone()
            .or_else(|| env("OCL_BASE_URL"))
            .or_else(|| env_first(provider.url_envs()))
            .or_else(|| file.base_url.clone())
            .unwrap_or_else(|| provider.default_base_url().to_string());
        // Sin barra final, para componer rutas de forma predecible.
        while base_url.ends_with('/') && base_url.len() > 1 {
            base_url.pop();
        }

        // --- api_key ---
        let api_key = ov
            .api_key
            .clone()
            .or_else(|| env("OCL_API_KEY"))
            .or_else(|| env_first(provider.key_envs()))
            // Si el proveedor elegido no tenia clave en el entorno, aceptamos la del otro
            // proveedor antes de rendirnos (util cuando el usuario define una sola clave).
            .or_else(|| env("OPENAI_API_KEY"))
            .or_else(|| env("ANTHROPIC_API_KEY"))
            .or_else(|| env("ANTHROPIC_AUTH_TOKEN"))
            .or_else(|| file.api_key.clone())
            .unwrap_or_default();

        // --- Resto de parametros: archivo > defaults ---
        let model = modelo_previo.unwrap_or_else(|| provider.default_model().to_string());
        let max_tokens = file.max_tokens.unwrap_or(4096);
        let temperature = file.temperature;
        let max_steps = file.max_steps.unwrap_or(25);
        let context_chars = file.context_chars.unwrap_or(120_000);
        let color = file.color.unwrap_or(true);
        // Seguridad: override/CLI > entorno > config.json > false.
        let confirm = ov
            .confirm
            .or_else(|| env("OCL_CONFIRM").as_deref().and_then(parse_bool))
            .or(file.confirm)
            .unwrap_or(false);
        let jail = ov
            .jail
            .or_else(|| env("OCL_JAIL").as_deref().and_then(parse_bool))
            .or(file.jail)
            .unwrap_or(false);

        // Validacion: sin clave solo se permite contra un host local (Ollama, LM Studio...).
        if api_key.trim().is_empty() && !is_local_host(&base_url) {
            return Err(format!(
                "Falta la clave de API para {}.\n  \
                 Opciones:\n    \
                 1) ejecuta: ocl --connect   (asistente paso a paso),\n    \
                 2) exporta OCL_API_KEY (o {} segun el proveedor),\n    \
                 3) o guarda {{\"api_key\": \"...\"}} en {}\n  \
                 Proveedor: {} | base_url: {}\n  \
                 (Si apuntas a un servidor local como Ollama o LM Studio no necesitas clave.)",
                provider.as_str(),
                provider.key_envs().join(" / "),
                Self::config_path().display(),
                provider.as_str(),
                base_url,
            ));
        }

        Ok(Config {
            provider,
            base_url,
            api_key,
            model,
            max_tokens,
            temperature,
            max_steps,
            context_chars,
            color,
            confirm,
            jail,
        })
    }

    /// Guarda la configuracion en `~/.opencode-lite/config.json`.
    ///
    /// Aviso: la clave de API se escribe en claro en ese archivo. Vive en tu
    /// carpeta personal, nunca dentro de un repositorio.
    pub fn save(&self) -> Result<(), String> {
        let ruta = Config::config_path();
        if let Some(dir) = ruta.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("no se pudo crear {}: {}", dir.display(), e))?;
        }
        let archivo = FileConfig {
            provider: Some(self.provider.as_str().to_string()),
            base_url: Some(self.base_url.clone()),
            api_key: if self.api_key.is_empty() {
                None
            } else {
                Some(self.api_key.clone())
            },
            model: Some(self.model.clone()),
            max_tokens: Some(self.max_tokens),
            temperature: self.temperature,
            max_steps: Some(self.max_steps),
            context_chars: Some(self.context_chars),
            color: Some(self.color),
            confirm: Some(self.confirm),
            jail: Some(self.jail),
        };
        let texto = serde_json::to_string_pretty(&archivo)
            .map_err(|e| format!("no se pudo serializar la configuracion: {}", e))?;
        std::fs::write(&ruta, texto + "\n")
            .map_err(|e| format!("no se pudo escribir {}: {}", ruta.display(), e))
    }

    /// Resumen corto y legible, por ejemplo: `openai · gpt-4o-mini · api.openai.com`.
    pub fn summary(&self) -> String {
        format!(
            "{} · {} · {}",
            self.provider.as_str(),
            self.model,
            host_of(&self.base_url)
        )
    }
}
