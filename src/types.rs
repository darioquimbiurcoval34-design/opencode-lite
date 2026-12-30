//! Tipos compartidos por todos los modulos.

use serde::{Deserialize, Serialize};

/// Una llamada a herramienta que pide el modelo.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// Argumentos como texto JSON (crudo, tal como lo envia el modelo).
    pub arguments: String,
}

/// Pieza de contenido de un mensaje.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    Text {
        text: String,
    },
    ToolCall {
        id: String,
        name: String,
        arguments: String,
    },
    ToolResult {
        id: String,
        name: String,
        output: String,
        is_error: bool,
    },
}

/// Un mensaje de la conversacion. `role`: "user" | "assistant".
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Message {
    pub role: String,
    pub parts: Vec<Part>,
}

impl Message {

    pub fn assistant(parts: Vec<Part>) -> Message {
        Message {
            role: "assistant".into(),
            parts,
        }
    }

    pub fn as_text(&self) -> String {
        let mut out = String::new();
        for p in &self.parts {
            if let Part::Text { text } = p {
                out.push_str(text);
            }
        }
        out
    }

    /// Coste aproximado en caracteres, para la poda de contexto.
    pub fn char_len(&self) -> usize {
        self.parts
            .iter()
            .map(|p| match p {
                Part::Text { text } => text.len(),
                Part::ToolCall { name, arguments, .. } => name.len() + arguments.len(),
                Part::ToolResult { name, output, .. } => name.len() + output.len(),
            })
            .sum::<usize>()
            + 32
    }
}

/// Especificacion de herramienta que se envia al modelo.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// JSON Schema de los argumentos.
    pub parameters: serde_json::Value,
}
