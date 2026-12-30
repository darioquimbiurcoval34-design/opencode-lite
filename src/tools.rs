//! Implementacion de las herramientas que puede invocar el modelo.
//!
//! Contrato publico:
//! - [`specs`] devuelve las especificaciones (nombre, descripcion, JSON Schema).
//! - [`run`] ejecuta una herramienta con los argumentos crudos que envia el modelo.
//!
//! Reglas de diseno:
//! - Nunca se hace `unwrap()` sobre datos provenientes del modelo.
//! - Todos los errores se traducen a un [`Outcome`] con `is_error = true` y un
//!   mensaje legible, nunca a un panico.
//! - Los archivos grandes se procesan con limites de memoria (grep salta > 2 MB).

use crate::types::ToolSpec;
use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

/// Resultado de ejecutar una herramienta.
pub struct Outcome {
    pub output: String,
    pub is_error: bool,
}

impl Outcome {
    fn ok(output: impl Into<String>) -> Outcome {
        Outcome {
            output: output.into(),
            is_error: false,
        }
    }

    fn error(output: impl Into<String>) -> Outcome {
        Outcome {
            output: output.into(),
            is_error: true,
        }
    }
}

/// Opciones de seguridad para ejecutar herramientas.
pub struct Opciones<'a> {
    /// Si es true, las rutas NO pueden salir del directorio de trabajo.
    pub jaula: bool,
    /// Si es Some, se llama antes de ejecutar `bash`; devuelve true para permitir.
    pub confirmar: Option<&'a dyn Fn(&str) -> bool>,
}

/// Limites compartidos.
const MAX_LINEAS_READ: usize = 200;
const MAX_CHARS_READ: usize = 12_000;
const MAX_RESULTADOS: usize = 200;
const MAX_CHARS_LINEA_GREP: usize = 300;
const MAX_BYTES_GREP: u64 = 2 * 1024 * 1024;
const MAX_CHARS_BASH: usize = 20_000;
const CABECERA_BINARIA: usize = 8_000;
const GUARDADAS_GLOB: usize = 5_000;

/// Directorios que nunca se recorren.
const DIRS_IGNORADOS: [&str; 6] = [
    ".git",
    "node_modules",
    "target",
    "dist",
    ".venv",
    "__pycache__",
];

// ---------------------------------------------------------------------------
// Especificaciones
// ---------------------------------------------------------------------------

/// Especificaciones (nombre, descripcion, JSON Schema) de todas las herramientas.
pub fn specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec {
            name: "read".to_string(),
            description: "Lee un archivo de texto y devuelve sus lineas numeradas. Usa offset (linea inicial, 1-based) y limit (default 200 lineas) para leer por partes.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Ruta del archivo (relativa al directorio de trabajo o absoluta)." },
                    "offset": { "type": "integer", "description": "Linea inicial, 1-based (opcional)." },
                    "limit": { "type": "integer", "description": "Numero maximo de lineas a devolver (default 200)." }
                },
                "required": ["path"]
            }),
        },
        ToolSpec {
            name: "write".to_string(),
            description: "Escribe un archivo nuevo (o reemplaza su contenido completo). Crea los directorios padre si faltan.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Ruta del archivo a escribir." },
                    "content": { "type": "string", "description": "Contenido completo del archivo." }
                },
                "required": ["path", "content"]
            }),
        },
        ToolSpec {
            name: "edit".to_string(),
            description: "Reemplaza un fragmento exacto de texto dentro de un archivo. `old_string` debe aparecer una sola vez salvo que replace_all sea true.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Ruta del archivo a editar." },
                    "old_string": { "type": "string", "description": "Texto exacto a reemplazar." },
                    "new_string": { "type": "string", "description": "Texto de reemplazo." },
                    "replace_all": { "type": "boolean", "description": "Si es true reemplaza todas las apariciones (default false)." }
                },
                "required": ["path", "old_string", "new_string"]
            }),
        },
        ToolSpec {
            name: "bash".to_string(),
            description: "Ejecuta un comando de shell en el directorio de trabajo y devuelve stdout+stderr combinados.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Comando a ejecutar." },
                    "timeout_ms": { "type": "integer", "description": "Tiempo maximo de ejecucion en milisegundos (default 120000)." }
                },
                "required": ["command"]
            }),
        },
        ToolSpec {
            name: "glob".to_string(),
            description: "Busca archivos recursivamente usando un patron glob (`*`, `**`, `?` y alternativas separadas por `|`). Devuelve rutas relativas ordenadas.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Patron glob, por ejemplo `**/*.rs|**/*.toml`." },
                    "path": { "type": "string", "description": "Directorio base de la busqueda (opcional, default el directorio de trabajo)." }
                },
                "required": ["pattern"]
            }),
        },
        ToolSpec {
            name: "grep".to_string(),
            description: "Busca un texto literal (no regex) dentro de archivos de texto, recursivamente. Devuelve `ruta:linea: texto`.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "pattern": { "type": "string", "description": "Texto literal a buscar." },
                    "path": { "type": "string", "description": "Directorio o archivo base (opcional, default el directorio de trabajo)." },
                    "include": { "type": "string", "description": "Glob del nombre de archivo a incluir, por ejemplo `*.rs` (opcional)." }
                },
                "required": ["pattern"]
            }),
        },
        ToolSpec {
            name: "ls".to_string(),
            description: "Lista el contenido de un directorio: primero los subdirectorios (con `/` final) y luego los archivos con su tamano.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Directorio a listar (opcional, default el directorio de trabajo)." }
                }
            }),
        },
        ToolSpec {
            name: "todowrite".to_string(),
            description: "Registra y muestra la lista de tareas pendientes del agente. No modifica archivos.".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "todos": {
                        "type": "array",
                        "description": "Lista de tareas.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "content": { "type": "string", "description": "Descripcion de la tarea." },
                                "status": { "type": "string", "description": "pending | in_progress | completed" }
                            },
                            "required": ["content", "status"]
                        }
                    }
                },
                "required": ["todos"]
            }),
        },
    ]
}

// ---------------------------------------------------------------------------
// Lectura de argumentos JSON
// ---------------------------------------------------------------------------

/// Envoltorio sobre el JSON de argumentos para leer campos con mensajes claros.
struct Argumentos {
    valor: serde_json::Value,
}

impl Argumentos {
    fn nuevo(valor: serde_json::Value) -> Argumentos {
        Argumentos { valor }
    }

    /// Devuelve el campo si existe y no es `null`.
    fn campo(&self, nombre: &str) -> Option<&serde_json::Value> {
        match self.valor.get(nombre) {
            Some(v) if !v.is_null() => Some(v),
            _ => None,
        }
    }

    /// Campo de texto obligatorio.
    fn texto_req(&self, nombre: &str) -> Result<String, String> {
        let v = self
            .campo(nombre)
            .ok_or_else(|| format!("falta el campo requerido `{nombre}`"))?;
        valor_a_texto(v, nombre)
    }

    /// Campo de texto opcional.
    fn texto_opt(&self, nombre: &str) -> Result<Option<String>, String> {
        match self.campo(nombre) {
            None => Ok(None),
            Some(v) => Ok(Some(valor_a_texto(v, nombre)?)),
        }
    }

    /// Campo entero positivo opcional (acepta numeros o texto numerico).
    fn entero_opt(&self, nombre: &str) -> Result<Option<u64>, String> {
        let v = match self.campo(nombre) {
            None => return Ok(None),
            Some(v) => v,
        };
        let n = match v {
            serde_json::Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    if i < 0 {
                        return Err(format!("el campo `{nombre}` debe ser un entero positivo"));
                    }
                    i as u64
                } else if let Some(u) = n.as_u64() {
                    u
                } else if let Some(f) = n.as_f64() {
                    if !f.is_finite() || f < 0.0 {
                        return Err(format!("el campo `{nombre}` debe ser un entero positivo"));
                    }
                    f as u64
                } else {
                    return Err(format!("el campo `{nombre}` debe ser un entero"));
                }
            }
            serde_json::Value::String(s) => s.trim().parse::<u64>().map_err(|_| {
                format!("el campo `{nombre}` debe ser un entero positivo (recibido: `{s}`)")
            })?,
            _ => return Err(format!("el campo `{nombre}` debe ser un entero")),
        };
        Ok(Some(n))
    }

    /// Campo booleano opcional (acepta tambien "true"/"false").
    fn bool_opt(&self, nombre: &str) -> Result<Option<bool>, String> {
        let v = match self.campo(nombre) {
            None => return Ok(None),
            Some(v) => v,
        };
        match v {
            serde_json::Value::Bool(b) => Ok(Some(*b)),
            serde_json::Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "si" | "sí" => Ok(Some(true)),
                "false" | "0" | "no" => Ok(Some(false)),
                _ => Err(format!("el campo `{nombre}` debe ser booleano")),
            },
            _ => Err(format!("el campo `{nombre}` debe ser booleano")),
        }
    }
}

/// Convierte un valor JSON escalar en texto; rechaza objetos y listas.
fn valor_a_texto(v: &serde_json::Value, nombre: &str) -> Result<String, String> {
    match v {
        serde_json::Value::String(s) => Ok(s.clone()),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        serde_json::Value::Bool(b) => Ok(b.to_string()),
        _ => Err(format!(
            "el campo `{nombre}` debe ser texto (recibido un objeto o lista)"
        )),
    }
}

// ---------------------------------------------------------------------------
// Punto de entrada
// ---------------------------------------------------------------------------

/// Ejecuta una herramienta. `arguments` es el JSON crudo que envia el modelo.
/// `cwd` es el directorio de trabajo base; `op` reune las opciones de seguridad.
pub fn run(name: &str, arguments: &str, cwd: &Path, op: &Opciones) -> Outcome {
    // 1) Parsear los argumentos (vacio equivale a objeto vacio).
    let crudo = arguments.trim();
    let valor: serde_json::Value = if crudo.is_empty() {
        serde_json::json!({})
    } else {
        match serde_json::from_str(crudo) {
            Ok(v) => v,
            Err(e) => {
                return Outcome::error(format!(
                    "los argumentos de `{name}` no son JSON valido: {e}"
                ))
            }
        }
    };

    if !valor.is_object() {
        return Outcome::error(format!(
            "los argumentos de `{name}` deben ser un objeto JSON"
        ));
    }

    let args = Argumentos::nuevo(valor);

    // 2) Despachar a la herramienta correspondiente.
    let resultado = match name {
        "read" => tool_read(&args, cwd, op),
        "write" => tool_write(&args, cwd, op),
        "edit" => tool_edit(&args, cwd, op),
        "bash" => tool_bash(&args, cwd, op),
        "glob" => tool_glob(&args, cwd, op),
        "grep" => tool_grep(&args, cwd, op),
        "ls" => tool_ls(&args, cwd, op),
        "todowrite" => tool_todowrite(&args),
        otro => Err(format!(
            "herramienta desconocida: `{otro}`. Disponibles: read, write, edit, bash, glob, grep, ls, todowrite"
        )),
    };

    match resultado {
        Ok(o) => o,
        Err(mensaje) => Outcome::error(mensaje),
    }
}

// ---------------------------------------------------------------------------
// Utilidades de rutas
// ---------------------------------------------------------------------------

/// Canonicaliza una ruta aunque el archivo final no exista: canonicaliza el
/// ancestro existente mas cercano y aplica el resto de componentes de forma
/// lexica (resolviendo `.` y `..`).
fn canonicalizar_objetivo(ruta: &Path) -> Option<PathBuf> {
    if let Ok(p) = std::fs::canonicalize(ruta) {
        return Some(p);
    }
    let componentes: Vec<Component> = ruta.components().collect();
    let mut i = componentes.len();
    while i > 0 {
        let mut prefijo = PathBuf::new();
        for c in &componentes[..i] {
            prefijo.push(c.as_os_str());
        }
        if let Ok(base) = std::fs::canonicalize(&prefijo) {
            let mut resultado = base;
            for c in &componentes[i..] {
                match c {
                    Component::Normal(n) => resultado.push(n),
                    Component::ParentDir => {
                        if !resultado.pop() {
                            return None;
                        }
                    }
                    Component::CurDir => {}
                    _ => return None,
                }
            }
            return Some(resultado);
        }
        i -= 1;
    }
    None
}

/// Convierte una ruta relativa en absoluta usando `cwd`.
/// Con la jaula activa rechaza cualquier ruta que resuelva fuera de `cwd`.
fn resolver(cwd: &Path, ruta: &str, op: &Opciones) -> Result<PathBuf, String> {
    let p = Path::new(ruta);
    let absoluta = if p.is_absolute() {
        p.to_path_buf()
    } else {
        cwd.join(p)
    };
    if !op.jaula {
        return Ok(absoluta);
    }
    let cwd_canon = std::fs::canonicalize(cwd)
        .map_err(|e| format!("no se pudo resolver el directorio de trabajo: {e}"))?;
    let objetivo = canonicalizar_objetivo(&absoluta).ok_or_else(|| {
        format!("ruta fuera del directorio de trabajo (modo jaula): {ruta}")
    })?;
    if !objetivo.starts_with(&cwd_canon) {
        return Err(format!(
            "ruta fuera del directorio de trabajo (modo jaula): {ruta}"
        ));
    }
    // Se devuelve la ruta original (ya validada) para conservar la forma que
    // espera el resto de utilidades (prefijos relativos, etc.).
    Ok(absoluta)
}

/// Prefijo relativo a `cwd` de la base de busqueda (cadena vacia si no aplica).
fn prefijo_relativo(cwd: &Path, base: &Path) -> String {
    match base.strip_prefix(cwd) {
        Ok(p) => p.to_string_lossy().replace('\\', "/").trim_end_matches('/').to_string(),
        Err(_) => String::new(),
    }
}

/// Indica si un directorio debe ignorarse en los recorridos recursivos.
fn dir_ignorado(nombre: &str) -> bool {
    DIRS_IGNORADOS.iter().any(|d| *d == nombre)
}

/// Recorre `dir` recursivamente. `visitante(relativa, absoluta)` devuelve `false`
/// para detener el recorrido. Las rutas relativas usan `/` como separador.
fn recorrer(dir: &Path, prefijo: &str, visitante: &mut dyn FnMut(&str, &Path) -> bool) -> bool {
    let entradas = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return true, // directorio ilegible: se ignora y se continua
    };

    // Orden alfabetico para que la salida sea determinista.
    let mut rutas: Vec<PathBuf> = entradas.filter_map(|e| e.ok().map(|e| e.path())).collect();
    rutas.sort();

    for ruta in rutas {
        let nombre = match ruta.file_name().and_then(|n| n.to_str()) {
            Some(n) => n.to_string(),
            None => continue, // nombres no UTF-8: se ignoran
        };
        let rel = if prefijo.is_empty() {
            nombre.clone()
        } else {
            format!("{prefijo}/{nombre}")
        };

        // symlink_metadata: no seguimos enlaces simbolicos para evitar bucles.
        let meta = match std::fs::symlink_metadata(&ruta) {
            Ok(m) => m,
            Err(_) => continue,
        };

        if meta.is_dir() {
            if dir_ignorado(&nombre) {
                continue;
            }
            if !recorrer(&ruta, &rel, visitante) {
                return false;
            }
        } else if meta.is_file() && !visitante(&rel, &ruta) {
            return false;
        }
    }
    true
}

/// Detecta contenido binario por la presencia de bytes NUL.
fn es_binario(bytes: &[u8]) -> bool {
    bytes.iter().take(CABECERA_BINARIA).any(|b| *b == 0)
}

/// Recorta un texto por el inicio conservando el final (ultimos `max` chars).
fn recortar_final(texto: &str, max: usize) -> String {
    let n = texto.chars().count();
    if n <= max {
        return texto.to_string();
    }
    texto.chars().skip(n - max).collect()
}

/// Recorta una linea a `max` caracteres.
fn recortar_linea(linea: &str, max: usize) -> String {
    let limpia = linea.trim();
    if limpia.chars().count() <= max {
        limpia.to_string()
    } else {
        limpia.chars().take(max).collect()
    }
}

// ---------------------------------------------------------------------------
// Matcher de glob propio
// ---------------------------------------------------------------------------

/// Normaliza un patron glob: separadores `/`, sin `./` inicial ni `/` final.
fn normalizar_patron(patron: &str) -> String {
    let mut p = patron.trim().replace('\\', "/");
    while let Some(resto) = p.strip_prefix("./") {
        p = resto.to_string();
    }
    while p.ends_with('/') && p.len() > 1 {
        p.pop();
    }
    p
}

/// Empareja un segmento (sin barras) con `*` y `?` mediante programacion dinamica.
fn coincide_segmento(patron: &str, texto: &str) -> bool {
    let p: Vec<char> = patron.chars().collect();
    let t: Vec<char> = texto.chars().collect();
    let mut dp = vec![vec![false; t.len() + 1]; p.len() + 1];
    dp[0][0] = true;
    for i in 1..=p.len() {
        if p[i - 1] == '*' {
            dp[i][0] = dp[i - 1][0];
        }
    }
    for i in 1..=p.len() {
        for j in 1..=t.len() {
            dp[i][j] = match p[i - 1] {
                '*' => dp[i - 1][j] || dp[i][j - 1],
                '?' => dp[i - 1][j - 1],
                c => dp[i - 1][j - 1] && c == t[j - 1],
            };
        }
    }
    dp[p.len()][t.len()]
}

/// Empareja listas de segmentos; `**` casa con cero o mas segmentos.
fn coincide_lista(patron: &[&str], ruta: &[&str]) -> bool {
    if patron.is_empty() {
        return ruta.is_empty();
    }
    if patron[0] == "**" {
        // `**` puede consumir 0, 1, 2... segmentos
        for i in 0..=ruta.len() {
            if coincide_lista(&patron[1..], &ruta[i..]) {
                return true;
            }
        }
        false
    } else if ruta.is_empty() {
        false
    } else {
        coincide_segmento(patron[0], ruta[0]) && coincide_lista(&patron[1..], &ruta[1..])
    }
}

/// Empareja una ruta completa (separada por `/`) contra un patron ya normalizado.
fn coincide_ruta(patron: &str, ruta: &str) -> bool {
    let p: Vec<&str> = patron.split('/').filter(|s| !s.is_empty()).collect();
    let r: Vec<&str> = ruta.split('/').filter(|s| !s.is_empty()).collect();
    coincide_lista(&p, &r)
}

/// Prueba todas las alternativas (`a|b|c`) contra una ruta. Si la alternativa
/// no contiene `/` se compara solo contra el nombre del archivo.
fn coincide_alternativas(alternativas: &[String], ruta: &str) -> bool {
    let nombre = ruta.rsplit('/').next().unwrap_or(ruta);
    for alt in alternativas {
        if alt.contains('/') {
            if coincide_ruta(alt, ruta) {
                return true;
            }
        } else if coincide_segmento(alt, nombre) {
            return true;
        }
    }
    false
}

/// Divide un patron en alternativas normalizadas y no vacias.
fn alternativas_de(patron: &str) -> Vec<String> {
    patron
        .split('|')
        .map(normalizar_patron)
        .filter(|s| !s.is_empty())
        .collect()
}

// ---------------------------------------------------------------------------
// 1) read
// ---------------------------------------------------------------------------

fn tool_read(a: &Argumentos, cwd: &Path, op: &Opciones) -> Result<Outcome, String> {
    let path = a.texto_req("path")?;
    let offset = a.entero_opt("offset")?.unwrap_or(1).max(1);
    let limit = a.entero_opt("limit")?.unwrap_or(MAX_LINEAS_READ as u64).max(1) as usize;
    let ruta = resolver(cwd, &path, op)?;

    let meta = std::fs::metadata(&ruta).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("no existe el archivo: {path}"),
        std::io::ErrorKind::PermissionDenied => format!("sin permisos para leer: {path}"),
        _ => format!("no se pudo acceder a `{path}`: {e}"),
    })?;
    if meta.is_dir() {
        return Err(format!(
            "`{path}` es un directorio, no un archivo (usa la herramienta `ls`)"
        ));
    }

    // Deteccion de binarios: bytes NUL en los primeros 8000 bytes.
    {
        let mut f = std::fs::File::open(&ruta)
            .map_err(|e| format!("no se pudo abrir `{path}`: {e}"))?;
        let mut cabecera = vec![0u8; CABECERA_BINARIA];
        let mut leidos = 0usize;
        while leidos < cabecera.len() {
            match f.read(&mut cabecera[leidos..]) {
                Ok(0) => break,
                Ok(n) => leidos += n,
                Err(_) => break,
            }
        }
        if es_binario(&cabecera[..leidos]) {
            return Err(format!(
                "`{path}` parece ser un archivo binario (contiene bytes NUL); no se puede mostrar como texto"
            ));
        }
    }

    let archivo = std::fs::File::open(&ruta)
        .map_err(|e| format!("no se pudo abrir `{path}`: {e}"))?;
    let mut lector = BufReader::new(archivo);

    let mut salida = String::new();
    let mut bytes: Vec<u8> = Vec::new();
    let mut num: u64 = 0; // numero de linea actual (1-based)
    let mut mostradas: usize = 0;
    let mut chars: usize = 0;
    let mut truncado = false;

    loop {
        bytes.clear();
        let leidos = lector
            .read_until(b'\n', &mut bytes)
            .map_err(|e| format!("error leyendo `{path}`: {e}"))?;
        if leidos == 0 {
            break;
        }
        num += 1;

        // Saltar las lineas anteriores al offset.
        if num < offset {
            continue;
        }
        // Si ya se decidio truncar, solo seguimos contando lineas para el aviso.
        if truncado {
            continue;
        }

        // Quitar el salto de linea final antes de mostrar.
        while bytes.last() == Some(&b'\n') || bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        let texto = String::from_utf8_lossy(&bytes).to_string();
        let coste = texto.chars().count() + 9; // numero + "| " + salto

        if mostradas >= limit || (chars + coste > MAX_CHARS_READ && mostradas > 0) {
            truncado = true;
            continue;
        }

        // Caso extremo: la primera linea ya supera el presupuesto de caracteres.
        let texto = if chars + coste > MAX_CHARS_READ {
            truncado = true;
            let disponible = MAX_CHARS_READ.saturating_sub(chars + 9).max(1);
            texto.chars().take(disponible).collect::<String>()
        } else {
            texto
        };

        chars += texto.chars().count() + 9;
        salida.push_str(&format!("{:>6}| {}\n", num, texto));
        mostradas += 1;
    }

    if truncado {
        salida.push_str(&format!("\n... (truncado: {} lineas en total)", num));
    }

    let salida = salida.trim_end().to_string();
    if salida.is_empty() {
        return Ok(Outcome::ok("(archivo vacio o sin lineas en ese rango)"));
    }
    Ok(Outcome::ok(salida))
}

// ---------------------------------------------------------------------------
// 2) write
// ---------------------------------------------------------------------------

fn tool_write(a: &Argumentos, cwd: &Path, op: &Opciones) -> Result<Outcome, String> {
    let path = a.texto_req("path")?;
    let content = a.texto_req("content")?;
    let ruta = resolver(cwd, &path, op)?;

    // Crear directorios padre si faltan.
    if let Some(padre) = ruta.parent() {
        if !padre.as_os_str().is_empty() && !padre.exists() {
            std::fs::create_dir_all(padre)
                .map_err(|e| format!("no se pudo crear el directorio de `{path}`: {e}"))?;
        }
    }

    std::fs::write(&ruta, content.as_bytes())
        .map_err(|e| format!("no se pudo escribir `{path}`: {e}"))?;

    Ok(Outcome::ok(format!(
        "Escrito {path} ({} bytes)",
        content.as_bytes().len()
    )))
}

// ---------------------------------------------------------------------------
// 3) edit
// ---------------------------------------------------------------------------

fn tool_edit(a: &Argumentos, cwd: &Path, op: &Opciones) -> Result<Outcome, String> {
    let path = a.texto_req("path")?;
    let old_string = a.texto_req("old_string")?;
    let new_string = a.texto_req("new_string")?;
    let replace_all = a.bool_opt("replace_all")?.unwrap_or(false);
    let ruta = resolver(cwd, &path, op)?;

    if old_string.is_empty() {
        return Err("`old_string` no puede estar vacio".to_string());
    }

    let contenido = std::fs::read_to_string(&ruta)
        .map_err(|e| format!("no se pudo leer `{path}`: {e}"))?;

    let apariciones = contenido.matches(&old_string).count();
    if apariciones == 0 {
        return Err(format!("old_string no encontrado en {path}"));
    }
    if apariciones > 1 && !replace_all {
        return Err(format!(
            "old_string aparece {apariciones} veces en {path}; debe ser unico. Amplia el contexto o usa replace_all: true"
        ));
    }

    let nuevo = if replace_all {
        contenido.replace(&old_string, &new_string)
    } else {
        contenido.replacen(&old_string, &new_string, 1)
    };

    std::fs::write(&ruta, nuevo)
        .map_err(|e| format!("no se pudo escribir `{path}`: {e}"))?;

    Ok(Outcome::ok(format!(
        "Editado {path} ({apariciones} reemplazos)"
    )))
}

// ---------------------------------------------------------------------------
// 4) bash
// ---------------------------------------------------------------------------

/// Construye el comando de shell segun la plataforma y la variable `OCL_SHELL`.
fn construir_comando(comando: &str) -> Command {
    // OCL_SHELL tiene prioridad: por ejemplo "bash -lc".
    if let Ok(shell) = std::env::var("OCL_SHELL") {
        let shell = shell.trim().to_string();
        if !shell.is_empty() {
            let mut partes = shell.split_whitespace();
            if let Some(programa) = partes.next() {
                let mut c = Command::new(programa);
                for parte in partes {
                    c.arg(parte);
                }
                c.arg(comando);
                return c;
            }
        }
    }

    if cfg!(windows) {
        let mut c = Command::new("cmd.exe");
        c.arg("/C").arg(comando);
        c
    } else {
        let mut c = Command::new("sh");
        c.arg("-c").arg(comando);
        c
    }
}

fn tool_bash(a: &Argumentos, cwd: &Path, op: &Opciones) -> Result<Outcome, String> {
    let comando = a.texto_req("command")?;
    if comando.trim().is_empty() {
        return Err("`command` esta vacio".to_string());
    }
    let timeout_ms = a.entero_opt("timeout_ms")?.unwrap_or(120_000);
    // Confirmacion del usuario: se pregunta antes de lanzar nada.
    if let Some(confirmar) = op.confirmar {
        if !confirmar(&comando) {
            return Ok(Outcome {
                output: "comando rechazado por el usuario".into(),
                is_error: true,
            });
        }
    }
    let limite = Duration::from_millis(timeout_ms.clamp(50, 3_600_000));

    let mut cmd = construir_comando(&comando);
    cmd.current_dir(cwd);
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut hijo = cmd
        .spawn()
        .map_err(|e| format!("no se pudo iniciar el comando: {e}"))?;

    // Hilos que drenan las tuberias para que el hijo no se bloquee.
    let (tx, rx) = mpsc::channel::<(bool, Vec<u8>)>();
    if let Some(mut sal) = hijo.stdout.take() {
        let tx = tx.clone();
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = sal.read_to_end(&mut buf);
            let _ = tx.send((false, buf));
        });
    }
    if let Some(mut err) = hijo.stderr.take() {
        let tx = tx.clone();
        thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = err.read_to_end(&mut buf);
            let _ = tx.send((true, buf));
        });
    }
    drop(tx);

    // Espera con sondeo: try_wait + sleep(50ms) hasta agotar el timeout.
    let inicio = Instant::now();
    let mut estado: Option<std::process::ExitStatus> = None;
    let mut expirado = false;
    loop {
        match hijo.try_wait() {
            Ok(Some(st)) => {
                estado = Some(st);
                break;
            }
            Ok(None) => {
                if inicio.elapsed() >= limite {
                    expirado = true;
                    let _ = hijo.kill();
                    let _ = hijo.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("error esperando el proceso: {e}")),
        }
    }

    // Recoger lo capturado (espera acotada para no quedarnos colgados).
    let mut captura_out: Vec<u8> = Vec::new();
    let mut captura_err: Vec<u8> = Vec::new();
    let mut recibidos = 0usize;
    let espera_inicio = Instant::now();
    let tope_espera = Duration::from_millis(2_000);
    while recibidos < 2 {
        let transcurrido = espera_inicio.elapsed();
        if transcurrido >= tope_espera {
            break;
        }
        let d = tope_espera - transcurrido;
        match rx.recv_timeout(d) {
            Ok((es_err, buf)) => {
                if es_err {
                    captura_err = buf;
                } else {
                    captura_out = buf;
                }
                recibidos += 1;
            }
            Err(_) => break,
        }
    }

    // Unir stdout y stderr en un solo texto.
    let mut texto = String::from_utf8_lossy(&captura_out).to_string();
    let texto_err = String::from_utf8_lossy(&captura_err).to_string();
    if !texto_err.is_empty() {
        if !texto.is_empty() && !texto.ends_with('\n') {
            texto.push('\n');
        }
        texto.push_str(&texto_err);
    }

    // Truncar conservando el final (lo mas reciente es lo mas util).
    let texto = recortar_final(&texto, MAX_CHARS_BASH);

    if expirado {
        let cuerpo = if texto.trim().is_empty() {
            "TIMEOUT".to_string()
        } else {
            format!("{}\nTIMEOUT", texto.trim_end())
        };
        return Ok(Outcome {
            output: cuerpo,
            is_error: true,
        });
    }

    match estado.and_then(|s| s.code()) {
        Some(0) => {
            let cuerpo = if texto.trim().is_empty() {
                "(sin salida)".to_string()
            } else {
                texto.trim_end().to_string()
            };
            Ok(Outcome::ok(cuerpo))
        }
        Some(codigo) => {
            let cuerpo = if texto.trim().is_empty() {
                format!("exit code {codigo}")
            } else {
                format!("exit code {codigo}\n{}", texto.trim_end())
            };
            Ok(Outcome {
                output: cuerpo,
                is_error: true,
            })
        }
        None => {
            let cuerpo = if texto.trim().is_empty() {
                "el proceso termino sin codigo de salida".to_string()
            } else {
                format!(
                    "el proceso termino sin codigo de salida\n{}",
                    texto.trim_end()
                )
            };
            Ok(Outcome {
                output: cuerpo,
                is_error: true,
            })
        }
    }
}

// ---------------------------------------------------------------------------
// 5) glob
// ---------------------------------------------------------------------------

fn tool_glob(a: &Argumentos, cwd: &Path, op: &Opciones) -> Result<Outcome, String> {
    let patron = a.texto_req("pattern")?;
    let base_arg = a.texto_opt("path")?;
    let base = resolver(cwd, base_arg.as_deref().unwrap_or("."), op)?;

    if !base.is_dir() {
        return Err(format!(
            "el directorio base no existe o no es un directorio: {}",
            base_arg.unwrap_or_else(|| ".".to_string())
        ));
    }

    let alternativas = alternativas_de(&patron);
    if alternativas.is_empty() {
        return Err(format!("`pattern` no es valido: `{patron}`"));
    }

    let prefijo = prefijo_relativo(cwd, &base);
    let mut guardadas: Vec<String> = Vec::new();
    let mut total: usize = 0;

    recorrer(&base, &prefijo, &mut |rel, _abs| {
        if coincide_alternativas(&alternativas, rel) {
            total += 1;
            if guardadas.len() < GUARDADAS_GLOB {
                guardadas.push(rel.to_string());
            }
        }
        true
    });

    if total == 0 {
        return Ok(Outcome::ok(format!(
            "Sin coincidencias para `{patron}`"
        )));
    }

    guardadas.sort();
    let mut salida = guardadas
        .iter()
        .take(MAX_RESULTADOS)
        .cloned()
        .collect::<Vec<String>>()
        .join("\n");

    if total > MAX_RESULTADOS {
        salida.push_str(&format!("\n... ({} mas)", total - MAX_RESULTADOS));
    }

    Ok(Outcome::ok(salida))
}

// ---------------------------------------------------------------------------
// 6) grep
// ---------------------------------------------------------------------------

fn tool_grep(a: &Argumentos, cwd: &Path, op: &Opciones) -> Result<Outcome, String> {
    let patron = a.texto_req("pattern")?;
    if patron.is_empty() {
        return Err("`pattern` no puede estar vacio".to_string());
    }
    let base_arg = a.texto_opt("path")?;
    let include = a.texto_opt("include")?.unwrap_or_default();
    let include_alts = alternativas_de(&include);
    let base = resolver(cwd, base_arg.as_deref().unwrap_or("."), op)?;

    if !base.exists() {
        return Err(format!(
            "la ruta no existe: {}",
            base_arg.unwrap_or_else(|| ".".to_string())
        ));
    }

    let mut resultados: Vec<String> = Vec::new();

    // Si la base es un archivo suelto, se busca solo en el.
    if base.is_file() {
        buscar_en_archivo(&base, &base_arg.unwrap_or_default(), &patron, &mut resultados);
    } else {
        let prefijo = prefijo_relativo(cwd, &base);
        recorrer(&base, &prefijo, &mut |rel, abs| {
            if resultados.len() >= MAX_RESULTADOS {
                return false;
            }
            // Filtro por nombre de archivo.
            if !include_alts.is_empty() && !coincide_alternativas(&include_alts, rel) {
                return true;
            }
            buscar_en_archivo(abs, rel, &patron, &mut resultados);
            resultados.len() < MAX_RESULTADOS
        });
    }

    if resultados.is_empty() {
        return Ok(Outcome::ok("Sin coincidencias"));
    }
    Ok(Outcome::ok(resultados.join("\n")))
}

/// Busca el texto literal `patron` en un archivo y acumula `ruta:linea: texto`.
fn buscar_en_archivo(absoluta: &Path, relativa: &str, patron: &str, resultados: &mut Vec<String>) {
    let meta = match std::fs::metadata(absoluta) {
        Ok(m) => m,
        Err(_) => return,
    };
    // Saltar archivos demasiado grandes para no cargar memoria de mas.
    if meta.len() > MAX_BYTES_GREP {
        return;
    }
    let bytes = match std::fs::read(absoluta) {
        Ok(b) => b,
        Err(_) => return,
    };
    if es_binario(&bytes) {
        return;
    }
    let texto = String::from_utf8_lossy(&bytes);
    for (i, linea) in texto.lines().enumerate() {
        if linea.contains(patron) {
            resultados.push(format!(
                "{}:{}: {}",
                relativa,
                i + 1,
                recortar_linea(linea, MAX_CHARS_LINEA_GREP)
            ));
            if resultados.len() >= MAX_RESULTADOS {
                return;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// 7) ls
// ---------------------------------------------------------------------------

/// Formatea un tamano en bytes de forma legible.
fn tamano_legible(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.0} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.1} GB", b / GB)
    }
}

fn tool_ls(a: &Argumentos, cwd: &Path, op: &Opciones) -> Result<Outcome, String> {
    let base_arg = a.texto_opt("path")?;
    let base = resolver(cwd, base_arg.as_deref().unwrap_or("."), op)?;

    let entradas = std::fs::read_dir(&base).map_err(|e| {
        format!(
            "no se pudo listar `{}`: {e}",
            base_arg.unwrap_or_else(|| ".".to_string())
        )
    })?;

    let mut dirs: Vec<String> = Vec::new();
    let mut archivos: Vec<(String, String)> = Vec::new();

    for entrada in entradas.filter_map(|e| e.ok()) {
        let nombre = match entrada.file_name().into_string() {
            Ok(n) => n,
            Err(_) => continue, // nombres no UTF-8: se ignoran
        };
        let meta = match entrada.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.is_dir() {
            dirs.push(format!("{nombre}/"));
        } else {
            archivos.push((nombre, tamano_legible(meta.len())));
        }
    }

    dirs.sort();
    archivos.sort_by(|x, y| x.0.cmp(&y.0));

    let mut lineas: Vec<String> = Vec::new();
    for d in dirs.iter().take(MAX_RESULTADOS) {
        lineas.push(d.clone());
    }
    for (nombre, tam) in archivos.iter() {
        if lineas.len() >= MAX_RESULTADOS {
            break;
        }
        lineas.push(format!("{nombre} ({tam})"));
    }

    if lineas.is_empty() {
        return Ok(Outcome::ok("(directorio vacio)"));
    }
    Ok(Outcome::ok(lineas.join("\n")))
}

// ---------------------------------------------------------------------------
// 8) todowrite
// ---------------------------------------------------------------------------

fn tool_todowrite(a: &Argumentos) -> Result<Outcome, String> {
    let valor = a
        .campo("todos")
        .ok_or_else(|| "falta el campo requerido `todos`".to_string())?;
    let lista = valor
        .as_array()
        .ok_or_else(|| "el campo `todos` debe ser una lista".to_string())?;

    if lista.is_empty() {
        return Ok(Outcome::ok("(lista de tareas vacia)"));
    }

    let mut lineas: Vec<String> = Vec::new();
    for (i, item) in lista.iter().enumerate() {
        let obj = item
            .as_object()
            .ok_or_else(|| format!("el elemento {} de `todos` debe ser un objeto", i + 1))?;
        let contenido = obj
            .get("content")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("falta `content` en el elemento {} de `todos`", i + 1))?;
        let estado = obj
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("pending")
            .trim()
            .to_ascii_lowercase();
        let marca = match estado.as_str() {
            "completed" => "[x]",
            "in_progress" => "[~]",
            _ => "[ ]",
        };
        lineas.push(format!("{marca} {contenido}"));
    }

    Ok(Outcome::ok(lineas.join("\n")))
}
