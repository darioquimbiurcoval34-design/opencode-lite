//! Catalogo estatico de proveedores compatibles con opencode-lite.
//!
//! Todo aqui es datos puros: no se hace red ni se lee el archivo de configuracion.
//! La deteccion de claves se limita a mirar variables de entorno; el VALOR de la
//! clave nunca se imprime ni se devuelve en las listas de deteccion.
//!
//! Lo usan `connect.rs` (menu de conexion) y la UI para mostrar nombres, URLs de
//! ayuda y modelos sugeridos. `models` vacio significa "la lista se pide en vivo"
//! con `GET {base_url}/models`.

use crate::config::Provider;

/// Ficha de un proveedor conocido.
///
/// `id` es el identificador corto y estable (el que se guarda en la config),
/// `name` es el texto bonito para menus.
#[derive(Clone, Copy, Debug)]
pub struct Preset {
    /// Identificador corto y unico, en minusculas (p. ej. `"openai"`).
    pub id: &'static str,
    /// Nombre legible para menus y listas.
    pub name: &'static str,
    /// Protocolo que habla el endpoint (OpenAI-compatible o Anthropic).
    pub provider: Provider,
    /// URL base del endpoint. Vacia solo en el preset `custom`.
    pub base_url: &'static str,
    /// Variable de entorno donde se busca la clave de API.
    pub key_env: &'static str,
    /// Pagina web donde conseguir una clave. Vacia si no aplica.
    pub key_url: &'static str,
    /// Modelos conocidos. `&[]` = se obtienen en vivo con `GET /models`.
    pub models: &'static [&'static str],
    /// `true` si funciona sin clave (servidores locales).
    pub key_optional: bool,
    /// Comentario corto que se muestra junto al preset.
    pub note: &'static str,
}

/// Modelos conocidos del proveedor propio de opencode.
const OPENCODE_MODELS: &[&str] = &[
    "big-pickle",
    "deepseek-v4.1-flash-free",
    "glm-5.3-flash-free",
    "kimi-k2.5-free",
    "mimo-v2.5-free",
    "grok-code",
];

/// Todos los proveedores conocidos, en el orden en que se muestran.
static PRESETS: &[Preset] = &[
    Preset {
        id: "opencode",
        name: "OpenCode (big-pickle, modelos -free)",
        provider: Provider::OpenAi,
        base_url: "https://opencode.ai/inference/openai/v1",
        key_env: "OPENCODE_API_KEY",
        key_url: "https://opencode.ai/auth",
        models: OPENCODE_MODELS,
        key_optional: false,
        note: "Modelos gratis y de pago del propio opencode",
    },
    Preset {
        id: "openai",
        name: "OpenAI",
        provider: Provider::OpenAi,
        base_url: "https://api.openai.com/v1",
        key_env: "OPENAI_API_KEY",
        key_url: "https://platform.openai.com/api-keys",
        models: &[],
        key_optional: false,
        note: "Modelos GPT y o-series",
    },
    Preset {
        id: "anthropic",
        name: "Anthropic (Claude)",
        provider: Provider::Anthropic,
        base_url: "https://api.anthropic.com",
        key_env: "ANTHROPIC_API_KEY",
        key_url: "https://console.anthropic.com/settings/keys",
        models: &[],
        key_optional: false,
        note: "Modelos Claude",
    },
    Preset {
        id: "openrouter",
        name: "OpenRouter",
        provider: Provider::OpenAi,
        base_url: "https://openrouter.ai/api/v1",
        key_env: "OPENROUTER_API_KEY",
        key_url: "https://openrouter.ai/keys",
        models: &[],
        key_optional: false,
        note: "Cientos de modelos con una sola clave",
    },
    Preset {
        id: "groq",
        name: "Groq",
        provider: Provider::OpenAi,
        base_url: "https://api.groq.com/openai/v1",
        key_env: "GROQ_API_KEY",
        key_url: "https://console.groq.com/keys",
        models: &[],
        key_optional: false,
        note: "Muy rapido y con nivel gratuito",
    },
    Preset {
        id: "deepseek",
        name: "DeepSeek",
        provider: Provider::OpenAi,
        base_url: "https://api.deepseek.com/v1",
        key_env: "DEEPSEEK_API_KEY",
        key_url: "https://platform.deepseek.com/api_keys",
        models: &[],
        key_optional: false,
        note: "Modelos DeepSeek baratos",
    },
    Preset {
        id: "gemini",
        name: "Google Gemini",
        provider: Provider::OpenAi,
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        key_env: "GEMINI_API_KEY",
        key_url: "https://aistudio.google.com/apikey",
        models: &[],
        key_optional: false,
        note: "Nivel gratuito generoso",
    },
    Preset {
        id: "mistral",
        name: "Mistral",
        provider: Provider::OpenAi,
        base_url: "https://api.mistral.ai/v1",
        key_env: "MISTRAL_API_KEY",
        key_url: "https://console.mistral.ai/api-keys",
        models: &[],
        key_optional: false,
        note: "Modelos Mistral",
    },
    Preset {
        id: "together",
        name: "Together AI",
        provider: Provider::OpenAi,
        base_url: "https://api.together.xyz/v1",
        key_env: "TOGETHER_API_KEY",
        key_url: "https://api.together.ai/settings/api-keys",
        models: &[],
        key_optional: false,
        note: "Modelos abiertos alojados",
    },
    Preset {
        id: "xai",
        name: "xAI (Grok)",
        provider: Provider::OpenAi,
        base_url: "https://api.x.ai/v1",
        key_env: "XAI_API_KEY",
        key_url: "https://console.x.ai",
        models: &[],
        key_optional: false,
        note: "Modelos Grok",
    },
    Preset {
        id: "cerebras",
        name: "Cerebras",
        provider: Provider::OpenAi,
        base_url: "https://api.cerebras.ai/v1",
        key_env: "CEREBRAS_API_KEY",
        key_url: "https://cloud.cerebras.ai",
        models: &[],
        key_optional: false,
        note: "Inferencia muy rapida",
    },
    Preset {
        id: "tokenharbor",
        name: "TokenHarbor",
        provider: Provider::OpenAi,
        base_url: "https://tokenharbor.ai/v1",
        key_env: "TOKENHARBOR_API_KEY",
        key_url: "https://tokenharbor.ai/dashboard/models",
        models: &[],
        key_optional: false,
        note: "Proxy con modelos gratis (:free)",
    },
    Preset {
        id: "ollama",
        name: "Ollama (local)",
        provider: Provider::OpenAi,
        base_url: "http://localhost:11434/v1",
        key_env: "OLLAMA_API_KEY",
        key_url: "",
        models: &[],
        key_optional: true,
        note: "Modelos locales, no necesita clave ni internet",
    },
    Preset {
        id: "lmstudio",
        name: "LM Studio (local)",
        provider: Provider::OpenAi,
        base_url: "http://localhost:1234/v1",
        key_env: "LMSTUDIO_API_KEY",
        key_url: "",
        models: &[],
        key_optional: true,
        note: "Modelos locales en tu PC",
    },
    Preset {
        id: "custom",
        name: "Otro (URL compatible con OpenAI)",
        provider: Provider::OpenAi,
        base_url: "",
        key_env: "CUSTOM_API_KEY",
        key_url: "",
        models: &[],
        key_optional: false,
        note: "Cualquier endpoint /chat/completions compatible",
    },
];

/// Todos los proveedores conocidos, en el orden en que se muestran.
pub fn presets() -> &'static [Preset] {
    PRESETS
}

/// Busca un preset por id (sin distinguir mayusculas).
///
/// Se ignoran los espacios sobrantes, para aceptar lo que el usuario teclee.
pub fn find(id: &str) -> Option<&'static Preset> {
    let buscado = id.trim();
    if buscado.is_empty() {
        return None;
    }
    PRESETS.iter().find(|p| p.id.eq_ignore_ascii_case(buscado))
}

/// Lee del entorno la variable `key_env` del preset. `None` si no existe o esta vacia.
pub fn env_key(p: &Preset) -> Option<String> {
    env_key_var(p).and_then(env_valor)
}

/// Lista de ids de proveedores con clave detectada en el entorno.
///
/// Devuelve pares `(id_preset, nombre_de_variable)`. Nunca devuelve el valor de
/// la clave: solo se informa de que variable estaba presente.
pub fn detect_env_keys() -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    for p in PRESETS {
        if let Some(var) = env_key_var(p) {
            if env_valor(var).is_some() {
                out.push((p.id, var));
            }
        }
    }
    out
}

/// Nombre de la variable de entorno que contiene la clave del preset.
///
/// Para el preset de Anthropic se acepta `ANTHROPIC_AUTH_TOKEN` como respaldo de
/// `ANTHROPIC_API_KEY` (asi lo llama tambien el propio CLI de Anthropic).
fn env_key_var(p: &Preset) -> Option<&'static str> {
    if p.provider == Provider::Anthropic && p.key_env == "ANTHROPIC_API_KEY" {
        if env_valor("ANTHROPIC_API_KEY").is_some() {
            return Some("ANTHROPIC_API_KEY");
        }
        if env_valor("ANTHROPIC_AUTH_TOKEN").is_some() {
            return Some("ANTHROPIC_AUTH_TOKEN");
        }
        return None;
    }
    if env_valor(p.key_env).is_some() {
        Some(p.key_env)
    } else {
        None
    }
}

/// Valor recortado de una variable de entorno. `None` si no existe o esta vacia.
fn env_valor(nombre: &str) -> Option<String> {
    match std::env::var(nombre) {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Preset falso que apunta a una variable de entorno de prueba.
    fn preset_de_prueba(var: &'static str) -> Preset {
        Preset {
            id: "prueba",
            name: "Prueba",
            provider: Provider::OpenAi,
            base_url: "",
            key_env: var,
            key_url: "",
            models: &[],
            key_optional: true,
            note: "",
        }
    }

    #[test]
    fn find_encuentra_por_id() {
        let p = find("openai").expect("openai debe existir");
        assert_eq!(p.id, "openai");
        assert_eq!(p.base_url, "https://api.openai.com/v1");

        // Sin distinguir mayusculas ni espacios sobrantes.
        assert_eq!(find("  OpenAI  ").map(|p| p.id), Some("openai"));
        assert_eq!(find("ANTHROPIC").map(|p| p.name), Some("Anthropic (Claude)"));
    }

    #[test]
    fn find_devuelve_none_si_no_existe() {
        assert!(find("no-existe").is_none());
        assert!(find("").is_none());
    }

    #[test]
    fn presets_tienen_ids_unicos_y_en_orden() {
        let lista = presets();
        assert_eq!(lista.len(), 15);
        assert_eq!(lista[0].id, "opencode");
        assert_eq!(lista.last().map(|p| p.id), Some("custom"));
        for (i, p) in lista.iter().enumerate() {
            for q in &lista[i + 1..] {
                assert_ne!(p.id, q.id, "id repetido: {}", p.id);
            }
        }
        // Solo Anthropic habla el protocolo de Anthropic.
        assert_eq!(
            find("anthropic").map(|p| p.provider),
            Some(Provider::Anthropic)
        );
        // Los locales son los unicos que funcionan sin clave.
        let sin_clave: Vec<&str> = lista
            .iter()
            .filter(|p| p.key_optional)
            .map(|p| p.id)
            .collect();
        assert_eq!(sin_clave, vec!["ollama", "lmstudio"]);
    }

    #[test]
    fn env_key_lee_la_variable_o_devuelve_none() {
        // Variable que no existe -> None.
        let ausente = preset_de_prueba("OCL_TEST_CLAVE_QUE_NO_EXISTE_9F3A");
        assert!(env_key(&ausente).is_none());

        // Variable definida -> Some con el valor recortado.
        std::env::set_var("OCL_TEST_CLAVE_OK", "  valor-de-prueba  ");
        let presente = preset_de_prueba("OCL_TEST_CLAVE_OK");
        assert_eq!(env_key(&presente).as_deref(), Some("valor-de-prueba"));

        // Variable vacia o solo con espacios -> None.
        std::env::set_var("OCL_TEST_CLAVE_VACIA", "   ");
        let vacia = preset_de_prueba("OCL_TEST_CLAVE_VACIA");
        assert!(env_key(&vacia).is_none());

        std::env::remove_var("OCL_TEST_CLAVE_OK");
        std::env::remove_var("OCL_TEST_CLAVE_VACIA");
    }

    #[test]
    fn detect_env_keys_no_revela_valores() {
        // Solo comprobamos la forma: pares de textos estaticos, sin el valor.
        std::env::set_var("OCL_TEST_DETECTAR", "secreto-muy-largo-123");
        let detectadas = detect_env_keys();
        for (id, var) in &detectadas {
            assert!(find(id).is_some(), "id desconocido detectado: {}", id);
            assert!(!var.contains("secreto-muy-largo"), "se filtro un valor");
        }
        std::env::remove_var("OCL_TEST_DETECTAR");
    }
}
