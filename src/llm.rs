//! Cliente LLM: habla con proveedores OpenAI-compatibles y Anthropic usando `ureq`.
//!
//! Expone una unica funcion [`chat`] que convierte la conversacion interna
//! (`Message`/`Part`) al formato del proveedor, envia la peticion en modo
//! streaming (SSE) y devuelve el turno del asistente ya ensamblado.

use std::io::{BufRead, BufReader, Read};
use std::thread;
use std::time::Duration;

use serde_json::{json, Value};

use crate::config::{Config, Provider};
use crate::types::{Message, Part, ToolCall, ToolSpec};

/// Turno devuelto por el modelo.
pub struct Turn {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    pub stop_reason: String,
}

/// Envia la conversacion al modelo y devuelve el turno del asistente.
/// `on_text` se invoca con cada trozo nuevo de texto (streaming SSE).
pub fn chat(
    cfg: &Config,
    system: &str,
    messages: &[Message],
    tools: &[ToolSpec],
    on_text: &mut dyn FnMut(&str),
) -> Result<Turn, String> {
    // Reutilizamos el mismo callback mutable en todos los intentos.
    let emitir = on_text;
    let mut peticion = || match cfg.provider {
        Provider::OpenAi => request_openai(cfg, system, messages, tools, &mut *emitir),
        Provider::Anthropic => request_anthropic(cfg, system, messages, tools, &mut *emitir),
    };
    with_retry(&mut peticion)
}

// ---------------------------------------------------------------------------
// Reintentos
// ---------------------------------------------------------------------------

/// Error clasificado: solo los fallos transitorios se reintentan.
enum Fail {
    /// 429, 5xx o error de red: merece reintento.
    Retry(String),
    /// 4xx (no 429) o respuesta inservible: se devuelve tal cual.
    Fatal(String),
}

/// Esperas entre intentos (3 reintentos -> 4 intentos en total).
const DELAYS: [u64; 3] = [1, 3, 7];

fn with_retry<T>(op: &mut dyn FnMut() -> Result<T, Fail>) -> Result<T, String> {
    let mut ultimo = String::from("error desconocido al llamar al modelo");
    for intento in 0..=DELAYS.len() {
        match op() {
            Ok(v) => return Ok(v),
            Err(Fail::Fatal(msg)) => return Err(msg),
            Err(Fail::Retry(msg)) => {
                ultimo = msg;
                if intento < DELAYS.len() {
                    thread::sleep(Duration::from_secs(DELAYS[intento]));
                }
            }
        }
    }
    Err(ultimo)
}

// ---------------------------------------------------------------------------
// Agente HTTP
// ---------------------------------------------------------------------------

/// Agente con timeouts por fase: sin timeout global, porque el streaming puede tardar.
fn build_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(240)))
        .timeout_global(None)
        // Manejamos los codigos de estado a mano para poder leer el cuerpo de error.
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

// ---------------------------------------------------------------------------
// Utilidades de URL
// ---------------------------------------------------------------------------

fn openai_url(base: &str) -> String {
    let b = base.trim_end_matches('/');
    if b.ends_with("/chat/completions") {
        b.to_string()
    } else {
        format!("{}/chat/completions", b)
    }
}

fn anthropic_url(base: &str) -> String {
    let b = base.trim_end_matches('/');
    if b.ends_with("/v1/messages") || b.ends_with("/messages") {
        b.to_string()
    } else if b.ends_with("/v1") {
        format!("{}/messages", b)
    } else {
        format!("{}/v1/messages", b)
    }
}

// ---------------------------------------------------------------------------
// Acumulador del turno
// ---------------------------------------------------------------------------

#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    args: String,
}

struct Acc {
    text: String,
    calls: Vec<PartialCall>,
    stop: String,
}

impl Acc {
    fn new() -> Acc {
        Acc {
            text: String::new(),
            calls: Vec::new(),
            stop: String::new(),
        }
    }

    /// Hueco del `index` indicado, creando los intermedios si hace falta.
    fn slot(&mut self, idx: usize) -> &mut PartialCall {
        while self.calls.len() <= idx {
            self.calls.push(PartialCall::default());
        }
        &mut self.calls[idx]
    }

    /// Convierte lo acumulado en el turno final, saneando ids y argumentos.
    fn into_turn(self) -> Turn {
        let mut tool_calls = Vec::new();
        for c in self.calls {
            // Una llamada sin nombre no es utilizable.
            if c.name.trim().is_empty() {
                continue;
            }
            let id = if c.id.trim().is_empty() {
                format!("call_{}", tool_calls.len() + 1)
            } else {
                c.id.trim().to_string()
            };
            let arguments = if c.args.trim().is_empty() {
                "{}".to_string()
            } else {
                c.args
            };
            tool_calls.push(ToolCall {
                id,
                name: c.name.trim().to_string(),
                arguments,
            });
        }
        let stop_reason = if self.stop.trim().is_empty() {
            if tool_calls.is_empty() {
                "stop".to_string()
            } else {
                "tool_calls".to_string()
            }
        } else {
            self.stop
        };
        Turn {
            text: self.text,
            tool_calls,
            stop_reason,
        }
    }
}

/// Anade texto al acumulador y lo notifica al llamante.
fn emit(text: &str, acc: &mut Acc, on_text: &mut dyn FnMut(&str)) {
    if text.is_empty() {
        return;
    }
    acc.text.push_str(text);
    on_text(text);
}

// ---------------------------------------------------------------------------
// Conversion de la conversacion a formato OpenAI
// ---------------------------------------------------------------------------

fn tool_result_text(name: &str, output: &str, is_error: bool) -> String {
    let mut s = String::new();
    if is_error {
        s.push_str("ERROR: ");
    }
    if !name.trim().is_empty() {
        s.push_str(&format!("[{}] ", name.trim()));
    }
    s.push_str(output);
    s
}

fn openai_tool_call(id: &str, name: &str, arguments: &str) -> Value {
    let args = if arguments.trim().is_empty() {
        "{}".to_string()
    } else {
        arguments.to_string()
    };
    json!({
        "id": id,
        "type": "function",
        "function": { "name": name, "arguments": args }
    })
}

fn flush_assistant(out: &mut Vec<Value>, text: &mut String, calls: &mut Vec<Value>) {
    let t = std::mem::take(text);
    let c = std::mem::take(calls);
    if t.trim().is_empty() && c.is_empty() {
        return;
    }
    let content = if t.trim().is_empty() {
        Value::Null
    } else {
        json!(t)
    };
    let mut msg = json!({ "role": "assistant", "content": content });
    if !c.is_empty() {
        msg["tool_calls"] = Value::Array(c);
    }
    out.push(msg);
}

fn flush_user(out: &mut Vec<Value>, text: &mut String) {
    let t = std::mem::take(text);
    if t.trim().is_empty() {
        return;
    }
    out.push(json!({ "role": "user", "content": t }));
}

/// Traduce la conversacion interna a la lista `messages` de OpenAI.
fn openai_messages(system: &str, messages: &[Message]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    if !system.trim().is_empty() {
        out.push(json!({ "role": "system", "content": system }));
    }
    for m in messages {
        if m.role == "assistant" {
            let mut text = String::new();
            let mut calls: Vec<Value> = Vec::new();
            for p in &m.parts {
                match p {
                    Part::Text { text: t } => text.push_str(t),
                    Part::ToolCall {
                        id,
                        name,
                        arguments,
                    } => calls.push(openai_tool_call(id, name, arguments)),
                    Part::ToolResult {
                        id,
                        name,
                        output,
                        is_error,
                    } => {
                        // Un resultado de herramienta rompe el mensaje del assistant.
                        flush_assistant(&mut out, &mut text, &mut calls);
                        out.push(json!({
                            "role": "tool",
                            "tool_call_id": id,
                            "content": tool_result_text(name, output, *is_error)
                        }));
                    }
                }
            }
            flush_assistant(&mut out, &mut text, &mut calls);
        } else {
            let mut text = String::new();
            for p in &m.parts {
                match p {
                    Part::Text { text: t } => text.push_str(t),
                    Part::ToolCall {
                        id,
                        name,
                        arguments,
                    } => {
                        flush_user(&mut out, &mut text);
                        out.push(json!({
                            "role": "assistant",
                            "content": Value::Null,
                            "tool_calls": [openai_tool_call(id, name, arguments)]
                        }));
                    }
                    Part::ToolResult {
                        id,
                        name,
                        output,
                        is_error,
                    } => {
                        flush_user(&mut out, &mut text);
                        out.push(json!({
                            "role": "tool",
                            "tool_call_id": id,
                            "content": tool_result_text(name, output, *is_error)
                        }));
                    }
                }
            }
            flush_user(&mut out, &mut text);
        }
    }
    out
}

fn openai_tools(tools: &[ToolSpec]) -> Value {
    Value::Array(
        tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters
                    }
                })
            })
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// Conversion de la conversacion a formato Anthropic
// ---------------------------------------------------------------------------

/// Parsea los argumentos a objeto JSON; `{}` si no es un objeto valido.
fn parse_input(arguments: &str) -> Value {
    if arguments.trim().is_empty() {
        return json!({});
    }
    match serde_json::from_str::<Value>(arguments) {
        Ok(v) if v.is_object() => v,
        _ => json!({}),
    }
}

/// Traduce la conversacion interna a `messages` de Anthropic (alternando roles
/// y fusionando mensajes consecutivos del mismo rol).
fn anthropic_messages(messages: &[Message]) -> Vec<Value> {
    let mut merged: Vec<(String, Vec<Value>)> = Vec::new();
    for m in messages {
        let role = if m.role == "assistant" {
            "assistant"
        } else {
            "user"
        };
        let mut blocks: Vec<Value> = Vec::new();
        for p in &m.parts {
            match p {
                Part::Text { text } => {
                    if !text.is_empty() {
                        blocks.push(json!({ "type": "text", "text": text }));
                    }
                }
                Part::ToolCall {
                    id,
                    name,
                    arguments,
                } => {
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": id,
                        "name": name,
                        "input": parse_input(arguments)
                    }));
                }
                Part::ToolResult {
                    id,
                    name,
                    output,
                    is_error,
                } => {
                    blocks.push(json!({
                        "type": "tool_result",
                        "tool_use_id": id,
                        "content": tool_result_text(name, output, *is_error),
                        "is_error": *is_error
                    }));
                }
            }
        }
        if blocks.is_empty() {
            continue;
        }
        if let Some(last) = merged.last_mut() {
            if last.0 == role {
                last.1.extend(blocks);
                continue;
            }
        }
        merged.push((role.to_string(), blocks));
    }
    merged
        .into_iter()
        .map(|(role, blocks)| json!({ "role": role, "content": blocks }))
        .collect()
}

fn anthropic_tools(tools: &[ToolSpec]) -> Value {
    Value::Array(
        tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.parameters
                })
            })
            .collect(),
    )
}

// ---------------------------------------------------------------------------
// Lectura de errores HTTP
// ---------------------------------------------------------------------------

fn snippet(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let recorte: String = s.chars().take(max).collect();
    format!("{}...", recorte)
}

/// Extrae el mensaje de error de un cuerpo JSON (`error.message` o `message`).
fn error_message_from_body(body: &str) -> String {
    if let Ok(v) = serde_json::from_str::<Value>(body) {
        if let Some(m) = v.pointer("/error/message").and_then(|x| x.as_str()) {
            return m.to_string();
        }
        if let Some(m) = v.get("message").and_then(|x| x.as_str()) {
            return m.to_string();
        }
        if let Some(m) = v.get("error").and_then(|x| x.as_str()) {
            return m.to_string();
        }
    }
    let t = body.trim();
    if t.is_empty() {
        "sin cuerpo de respuesta".to_string()
    } else {
        snippet(t, 400)
    }
}

fn error_message_from_value(v: &Value) -> String {
    if let Some(m) = v.get("message").and_then(|x| x.as_str()) {
        return m.to_string();
    }
    if let Some(m) = v.pointer("/error/message").and_then(|x| x.as_str()) {
        return m.to_string();
    }
    if let Some(m) = v.get("error").and_then(|x| x.as_str()) {
        return m.to_string();
    }
    snippet(&v.to_string(), 400)
}

/// Convierte un estado HTTP no satisfactorio en un fallo clasificado.
fn http_fail(status: u16, body: &str) -> Fail {
    let msg = format!("HTTP {}: {}", status, error_message_from_body(body));
    if status == 429 || status >= 500 {
        Fail::Retry(msg)
    } else {
        Fail::Fatal(msg)
    }
}

// ---------------------------------------------------------------------------
// OpenAI: peticion + streaming
// ---------------------------------------------------------------------------

fn request_openai(
    cfg: &Config,
    system: &str,
    messages: &[Message],
    tools: &[ToolSpec],
    on_text: &mut dyn FnMut(&str),
) -> Result<Turn, Fail> {
    let url = openai_url(&cfg.base_url);
    let mut body = json!({
        "model": cfg.model,
        "messages": openai_messages(system, messages),
        "stream": true,
        "max_tokens": cfg.max_tokens
    });
    if let Some(t) = cfg.temperature {
        body["temperature"] = json!(t);
    }
    if !tools.is_empty() {
        body["tools"] = openai_tools(tools);
    }

    let agent = build_agent();
    let mut res = agent
        .post(&url)
        .header("authorization", format!("Bearer {}", cfg.api_key))
        .header("content-type", "application/json")
        .send_json(&body)
        .map_err(|e| Fail::Retry(format!("error de red al llamar a {}: {}", url, e)))?;

    let status = res.status().as_u16();
    let content_type = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();

    if !(200..300).contains(&status) {
        let mut cuerpo = String::new();
        res.body_mut()
            .as_reader()
            .read_to_string(&mut cuerpo)
            .unwrap_or(0);
        return Err(http_fail(status, &cuerpo));
    }

    // Leemos la primera linea para distinguir SSE de una respuesta JSON normal.
    let mut reader = BufReader::new(res.body_mut().as_reader());
    let mut primera = String::new();
    reader
        .read_line(&mut primera)
        .map_err(|e| Fail::Retry(format!("error de red leyendo la respuesta: {}", e)))?;

    let inicio = primera.trim_start();
    let es_sse = content_type.contains("text/event-stream")
        || inicio.starts_with("data:")
        || inicio.starts_with("event:");

    let mut acc = Acc::new();

    if es_sse {
        let mut lineas: Vec<String> = Vec::new();
        lineas.push(primera);
        let mut resto = String::new();
        reader
            .read_to_string(&mut resto)
            .map_err(|e| Fail::Retry(format!("error de red leyendo el stream: {}", e)))?;
        lineas.extend(resto.lines().map(|l| l.to_string()));
        for l in lineas {
            if feed_openai_sse(&l, &mut acc, on_text)? {
                break;
            }
        }
    } else {
        let mut cuerpo = primera;
        let mut resto = String::new();
        reader
            .read_to_string(&mut resto)
            .map_err(|e| Fail::Retry(format!("error de red leyendo la respuesta: {}", e)))?;
        cuerpo.push_str(&resto);
        openai_body(&cuerpo, &mut acc, on_text)?;
    }

    Ok(acc.into_turn())
}

/// Procesa una linea SSE de OpenAI. Devuelve `true` si el stream ha terminado.
fn feed_openai_sse(
    line: &str,
    acc: &mut Acc,
    on_text: &mut dyn FnMut(&str),
) -> Result<bool, Fail> {
    let l = line.trim();
    if l.is_empty() || l.starts_with(':') {
        return Ok(false);
    }
    let data = match l.strip_prefix("data:") {
        Some(rest) => rest.trim(),
        // Ignoramos `event:`/`id:` y cualquier otro campo SSE.
        None => return Ok(false),
    };
    if data.is_empty() {
        return Ok(false);
    }
    if data == "[DONE]" {
        return Ok(true);
    }
    match serde_json::from_str::<Value>(data) {
        // Un trozo corrupto no debe abortar todo el stream.
        Err(_) => Ok(false),
        Ok(v) => {
            apply_openai_value(&v, acc, on_text)
                .map_err(|m| Fail::Fatal(format!("error del proveedor en el stream: {}", m)))?;
            Ok(false)
        }
    }
}

/// Cuerpo completo (no SSE) en formato OpenAI.
fn openai_body(cuerpo: &str, acc: &mut Acc, on_text: &mut dyn FnMut(&str)) -> Result<(), Fail> {
    if cuerpo.trim().is_empty() {
        return Ok(());
    }
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| {
        Fail::Fatal(format!(
            "respuesta JSON invalida: {} ({})",
            e,
            snippet(cuerpo, 300)
        ))
    })?;
    apply_openai_value(&v, acc, on_text).map_err(Fail::Fatal)
}

/// Aplica un objeto OpenAI: sirve tanto para `choices[0].delta` (streaming)
/// como para `choices[0].message` (respuesta completa).
fn apply_openai_value(
    v: &Value,
    acc: &mut Acc,
    on_text: &mut dyn FnMut(&str),
) -> Result<(), String> {
    if let Some(e) = v.get("error") {
        if !e.is_null() {
            return Err(error_message_from_value(e));
        }
    }
    let choice = match v
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|a| a.first())
    {
        Some(c) => c,
        None => return Ok(()),
    };

    if let Some(fr) = choice.get("finish_reason").and_then(|x| x.as_str()) {
        if !fr.is_empty() {
            acc.stop = fr.to_string();
        }
    }

    let delta = choice.get("delta").filter(|d| d.is_object());
    let message = choice.get("message").filter(|d| d.is_object());
    let bloque = match delta.or(message) {
        Some(b) => b,
        None => return Ok(()),
    };

    // Contenido: cadena o lista de partes con `text`.
    if let Some(content) = bloque.get("content") {
        match content {
            Value::String(s) => emit(s, acc, on_text),
            Value::Array(partes) => {
                for p in partes {
                    if let Some(t) = p.get("text").and_then(|x| x.as_str()) {
                        emit(t, acc, on_text);
                    }
                }
            }
            _ => {}
        }
    }

    // Llamadas a herramienta incrementales, agrupadas por `index`.
    if let Some(arr) = bloque.get("tool_calls").and_then(|x| x.as_array()) {
        for (pos, tc) in arr.iter().enumerate() {
            let idx = tc
                .get("index")
                .and_then(|x| x.as_u64())
                .map(|x| x as usize)
                .unwrap_or(pos);
            let slot = acc.slot(idx);
            if let Some(id) = tc.get("id").and_then(|x| x.as_str()) {
                if !id.is_empty() {
                    slot.id = id.to_string();
                }
            }
            if let Some(f) = tc.get("function") {
                if let Some(n) = f.get("name").and_then(|x| x.as_str()) {
                    if !n.is_empty() {
                        slot.name = n.to_string();
                    }
                }
                if let Some(a) = f.get("arguments").and_then(|x| x.as_str()) {
                    slot.args.push_str(a);
                }
            }
        }
    }

    Ok(())
}

// ---------------------------------------------------------------------------
// Anthropic: peticion + streaming
// ---------------------------------------------------------------------------

fn request_anthropic(
    cfg: &Config,
    system: &str,
    messages: &[Message],
    tools: &[ToolSpec],
    on_text: &mut dyn FnMut(&str),
) -> Result<Turn, Fail> {
    let url = anthropic_url(&cfg.base_url);
    let mut body = json!({
        "model": cfg.model,
        "messages": anthropic_messages(messages),
        "max_tokens": cfg.max_tokens,
        "stream": true
    });
    if !system.trim().is_empty() {
        body["system"] = json!(system);
    }
    if !tools.is_empty() {
        body["tools"] = anthropic_tools(tools);
    }

    let agent = build_agent();
    let mut res = agent
        .post(&url)
        .header("x-api-key", cfg.api_key.clone())
        .header("anthropic-version", "2023-06-01")
        .header("content-type", "application/json")
        .send_json(&body)
        .map_err(|e| Fail::Retry(format!("error de red al llamar a {}: {}", url, e)))?;

    let status = res.status().as_u16();
    let content_type = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();

    if !(200..300).contains(&status) {
        let mut cuerpo = String::new();
        res.body_mut()
            .as_reader()
            .read_to_string(&mut cuerpo)
            .unwrap_or(0);
        return Err(http_fail(status, &cuerpo));
    }

    let mut reader = BufReader::new(res.body_mut().as_reader());
    let mut primera = String::new();
    reader
        .read_line(&mut primera)
        .map_err(|e| Fail::Retry(format!("error de red leyendo la respuesta: {}", e)))?;

    let inicio = primera.trim_start();
    let es_sse = content_type.contains("text/event-stream")
        || inicio.starts_with("event:")
        || inicio.starts_with("data:");

    let mut acc = Acc::new();

    if es_sse {
        let mut lineas: Vec<String> = Vec::new();
        lineas.push(primera);
        let mut resto = String::new();
        reader
            .read_to_string(&mut resto)
            .map_err(|e| Fail::Retry(format!("error de red leyendo el stream: {}", e)))?;
        lineas.extend(resto.lines().map(|l| l.to_string()));
        for l in lineas {
            feed_anthropic_sse(&l, &mut acc, on_text)?;
        }
    } else {
        let mut cuerpo = primera;
        let mut resto = String::new();
        reader
            .read_to_string(&mut resto)
            .map_err(|e| Fail::Retry(format!("error de red leyendo la respuesta: {}", e)))?;
        cuerpo.push_str(&resto);
        anthropic_body(&cuerpo, &mut acc, on_text)?;
    }

    Ok(acc.into_turn())
}

/// Procesa una linea SSE de Anthropic (`event:` se ignora: el tipo va en el JSON).
fn feed_anthropic_sse(line: &str, acc: &mut Acc, on_text: &mut dyn FnMut(&str)) -> Result<(), Fail> {
    let l = line.trim();
    if l.is_empty() || l.starts_with(':') || l.starts_with("event:") {
        return Ok(());
    }
    let data = match l.strip_prefix("data:") {
        Some(rest) => rest.trim(),
        None => return Ok(()),
    };
    if data.is_empty() || data == "[DONE]" {
        return Ok(());
    }
    match serde_json::from_str::<Value>(data) {
        Err(_) => Ok(()),
        Ok(v) => {
            apply_anthropic_value(&v, acc, on_text)
                .map_err(|m| Fail::Fatal(format!("error del proveedor en el stream: {}", m)))
        }
    }
}

/// Cuerpo completo (no SSE) en formato Anthropic.
fn anthropic_body(cuerpo: &str, acc: &mut Acc, on_text: &mut dyn FnMut(&str)) -> Result<(), Fail> {
    if cuerpo.trim().is_empty() {
        return Ok(());
    }
    let v: Value = serde_json::from_str(cuerpo).map_err(|e| {
        Fail::Fatal(format!(
            "respuesta JSON invalida: {} ({})",
            e,
            snippet(cuerpo, 300)
        ))
    })?;
    apply_anthropic_value(&v, acc, on_text).map_err(Fail::Fatal)
}

/// Aplica un objeto Anthropic: eventos SSE o mensaje completo con `content[]`.
fn apply_anthropic_value(
    v: &Value,
    acc: &mut Acc,
    on_text: &mut dyn FnMut(&str),
) -> Result<(), String> {
    let ty = v.get("type").and_then(|x| x.as_str()).unwrap_or("");
    match ty {
        "content_block_start" => {
            let idx = v.get("index").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let block = v.get("content_block");
            let bty = block
                .and_then(|b| b.get("type"))
                .and_then(|x| x.as_str())
                .unwrap_or("");
            if bty == "tool_use" {
                let slot = acc.slot(idx);
                if let Some(id) = block.and_then(|b| b.get("id")).and_then(|x| x.as_str()) {
                    if !id.is_empty() {
                        slot.id = id.to_string();
                    }
                }
                if let Some(n) = block
                    .and_then(|b| b.get("name"))
                    .and_then(|x| x.as_str())
                {
                    if !n.is_empty() {
                        slot.name = n.to_string();
                    }
                }
                // Algunos proxies envian ya el input completo en lugar de deltas.
                if let Some(inp) = block.and_then(|b| b.get("input")) {
                    let vacio = inp.as_object().map(|o| o.is_empty()).unwrap_or(true);
                    if !vacio {
                        if let Ok(s) = serde_json::to_string(inp) {
                            slot.args.push_str(&s);
                        }
                    }
                }
            } else if bty == "text" {
                if let Some(t) = block
                    .and_then(|b| b.get("text"))
                    .and_then(|x| x.as_str())
                {
                    emit(t, acc, on_text);
                }
            }
            Ok(())
        }
        "content_block_delta" => {
            let idx = v.get("index").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let delta = v.get("delta");
            let dty = delta
                .and_then(|d| d.get("type"))
                .and_then(|x| x.as_str())
                .unwrap_or("");
            match dty {
                "text_delta" => {
                    if let Some(t) = delta.and_then(|d| d.get("text")).and_then(|x| x.as_str()) {
                        emit(t, acc, on_text);
                    }
                }
                "input_json_delta" => {
                    if let Some(p) = delta
                        .and_then(|d| d.get("partial_json"))
                        .and_then(|x| x.as_str())
                    {
                        acc.slot(idx).args.push_str(p);
                    }
                }
                _ => {}
            }
            Ok(())
        }
        "message_delta" => {
            if let Some(sr) = v
                .get("delta")
                .and_then(|d| d.get("stop_reason"))
                .and_then(|x| x.as_str())
            {
                if !sr.is_empty() {
                    acc.stop = sr.to_string();
                }
            }
            Ok(())
        }
        "error" => {
            let nodo = v.get("error").unwrap_or(v);
            Err(error_message_from_value(nodo))
        }
        _ => {
            // Respuesta completa (o `message_start`): contiene `content[]` y `stop_reason`.
            if v.get("content").map(|c| c.is_array()).unwrap_or(false) {
                apply_anthropic_message(v, acc, on_text);
            }
            Ok(())
        }
    }
}

/// Mensaje Anthropic completo: bloques `text` y `tool_use`.
fn apply_anthropic_message(v: &Value, acc: &mut Acc, on_text: &mut dyn FnMut(&str)) {
    if let Some(sr) = v.get("stop_reason").and_then(|x| x.as_str()) {
        if !sr.is_empty() {
            acc.stop = sr.to_string();
        }
    }
    let blocks = match v.get("content").and_then(|c| c.as_array()) {
        Some(b) => b,
        None => return,
    };
    let mut n = 0usize;
    for b in blocks {
        match b.get("type").and_then(|x| x.as_str()).unwrap_or("") {
            "text" => {
                if let Some(t) = b.get("text").and_then(|x| x.as_str()) {
                    emit(t, acc, on_text);
                }
            }
            "tool_use" => {
                let idx = acc.calls.len() + n;
                n += 1;
                let slot = acc.slot(idx);
                if let Some(id) = b.get("id").and_then(|x| x.as_str()) {
                    slot.id = id.to_string();
                }
                if let Some(name) = b.get("name").and_then(|x| x.as_str()) {
                    slot.name = name.to_string();
                }
                if let Some(input) = b.get("input") {
                    if let Ok(s) = serde_json::to_string(input) {
                        slot.args.push_str(&s);
                    }
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Listado de modelos (ocl --models)
// ---------------------------------------------------------------------------

/// Lista los modelos disponibles en el endpoint configurado (GET /models).
pub fn list_models(cfg: &Config) -> Result<Vec<String>, String> {
    let base = cfg.base_url.trim_end_matches('/');
    let url = match cfg.provider {
        Provider::Anthropic => {
            if base.ends_with("/v1") {
                format!("{}/models", base)
            } else {
                format!("{}/v1/models", base)
            }
        }
        Provider::OpenAi => {
            if base.ends_with("/chat/completions") {
                format!("{}/models", base.trim_end_matches("/chat/completions"))
            } else {
                format!("{}/models", base)
            }
        }
    };

    let agent = build_agent();
    let mut req = agent.get(&url);
    if !cfg.api_key.is_empty() {
        req = match cfg.provider {
            Provider::OpenAi => req.header("authorization", &format!("Bearer {}", cfg.api_key)),
            Provider::Anthropic => req
                .header("x-api-key", &cfg.api_key)
                .header("anthropic-version", "2023-06-01"),
        };
    }

    let mut res = req.call().map_err(|e| format!("fallo de red: {}", e))?;
    let status = res.status().as_u16();
    let cuerpo = res
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("leyendo la respuesta: {}", e))?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "HTTP {}: {}",
            status,
            cuerpo.chars().take(300).collect::<String>()
        ));
    }

    let valor: serde_json::Value =
        serde_json::from_str(&cuerpo).map_err(|e| format!("JSON invalido: {}", e))?;
    let mut ids: Vec<String> = Vec::new();
    if let Some(arr) = valor.get("data").and_then(|d| d.as_array()) {
        for m in arr {
            if let Some(id) = m.get("id").and_then(|i| i.as_str()) {
                ids.push(id.to_string());
            }
        }
    }
    ids.sort();
    Ok(ids)
}
