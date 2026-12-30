//! Sesiones: historial de mensajes persistido en disco.
//!
//! Cada sesion se guarda como `<data_dir>/sessions/<id>.json`.

use crate::types::{Message, Part};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Limite de caracteres al que se recorta cada salida de herramienta en la poda.
const LIMITE_SALIDA: usize = 400;
/// Tamano a partir del cual se guarda en formato compacto en vez de "pretty".
const MAX_PRETTY_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Session {
    pub id: String,
    pub model: String,
    /// Segundos unix de creacion.
    pub created: u64,
    pub messages: Vec<Message>,
    /// Ruta del archivo en disco (no se serializa).
    #[serde(skip)]
    pub file: PathBuf,
}

impl Session {
    /// Directorio donde viven los archivos de sesion.
    pub fn dir() -> PathBuf {
        let d = crate::config::Config::data_dir().join("sessions");
        let _ = std::fs::create_dir_all(&d);
        d
    }

    /// Ruta del archivo de una sesion concreta.
    fn path_de(id: &str) -> PathBuf {
        Self::dir().join(format!("{}.json", id))
    }

    /// Valida que un id no intente escapar del directorio de sesiones.
    fn id_valido(id: &str) -> bool {
        !id.is_empty()
            && !id.contains('/')
            && !id.contains('\\')
            && !id.contains("..")
            && !id.contains(':')
    }

    /// Crea una sesion nueva con un id unico generado sin dependencias externas.
    ///
    /// Formato del id: `s<unix>-<hex6>`.
    pub fn new(model: &str) -> Result<Session, String> {
        let ahora = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("reloj del sistema invalido: {}", e))?;
        let secs = ahora.as_secs();
        let nanos = ahora.subsec_nanos();

        // Mezcla los nanosegundos con los segundos para obtener 4 bytes "aleatorios"
        // distintos en cada arranque, sin usar crates externos.
        let mut x = nanos ^ (secs as u32).wrapping_mul(2_654_435_761);
        x ^= x >> 15;
        x = x.wrapping_mul(0x2c1b_3c6d);
        x ^= x >> 12;
        x = x.wrapping_mul(0x297a_2d39);
        x ^= x >> 15;
        let hex = format!("{:06x}", x & 0x00ff_ffff);

        let id = format!("s{}-{}", secs, hex);
        let file = Self::path_de(&id);
        Ok(Session {
            id,
            model: model.to_string(),
            created: secs,
            messages: Vec::new(),
            file,
        })
    }

    /// Carga la sesion cuyo archivo se modifico mas recientemente.
    pub fn latest() -> Option<Session> {
        let dir = Self::dir();
        let entradas = std::fs::read_dir(&dir).ok()?;
        let mut mejor: Option<(SystemTime, PathBuf)> = None;
        for e in entradas.flatten() {
            let ruta = e.path();
            if ruta.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let modificado = match e.metadata().and_then(|m| m.modified()) {
                Ok(t) => t,
                Err(_) => continue,
            };
            let reemplazar = match &mejor {
                Some((t, _)) => modificado > *t,
                None => true,
            };
            if reemplazar {
                mejor = Some((modificado, ruta));
            }
        }
        let (_, ruta) = mejor?;
        let id = ruta.file_stem()?.to_str()?;
        Session::load(id).ok()
    }

    /// Carga una sesion por id.
    pub fn load(id: &str) -> Result<Session, String> {
        if !Self::id_valido(id) {
            return Err(format!("id de sesion invalido: {}", id));
        }
        let ruta = Self::path_de(id);
        let texto = std::fs::read_to_string(&ruta)
            .map_err(|e| format!("no se pudo leer {}: {}", ruta.display(), e))?;
        let mut s: Session = serde_json::from_str(&texto)
            .map_err(|e| format!("sesion corrupta {}: {}", ruta.display(), e))?;
        s.file = ruta;
        Ok(s)
    }

    /// Guarda la sesion en disco (crea el directorio si hace falta).
    pub fn save(&self) -> Result<(), String> {
        let dir = Self::dir();
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("no se pudo crear {}: {}", dir.display(), e))?;
        let ruta = if self.file.as_os_str().is_empty() {
            Self::path_de(&self.id)
        } else {
            self.file.clone()
        };
        let bonito = serde_json::to_string_pretty(self)
            .map_err(|e| format!("no se pudo serializar la sesion: {}", e))?;
        // Si el archivo es muy grande, guardamos en formato compacto.
        let datos = if bonito.len() > MAX_PRETTY_BYTES {
            serde_json::to_string(self)
                .map_err(|e| format!("no se pudo serializar la sesion: {}", e))?
        } else {
            bonito
        };
        std::fs::write(&ruta, datos)
            .map_err(|e| format!("no se pudo escribir {}: {}", ruta.display(), e))
    }

    /// Anade una parte a la conversacion, reutilizando el ultimo mensaje si
    /// tiene el mismo rol.
    pub fn push_part(&mut self, role: &str, part: Part) {
        if let Some(ultimo) = self.messages.last_mut() {
            if ultimo.role == role {
                ultimo.parts.push(part);
                return;
            }
        }
        self.messages.push(Message {
            role: role.to_string(),
            parts: vec![part],
        });
    }

    /// Total de caracteres aproximados de la conversacion.
    fn total_chars(&self) -> usize {
        self.messages.iter().map(|m| m.char_len()).sum()
    }

    /// Poda la conversacion para que quepa en `max_chars`.
    ///
    /// 1. Recorta las salidas de herramientas mas antiguas a 400 caracteres.
    /// 2. Si aun no basta, descarta los mensajes mas antiguos (conservando
    ///    siempre el ultimo).
    ///
    /// Devuelve cuantos caracteres se liberaron.
    pub fn prune(&mut self, max_chars: usize) -> usize {
        let antes = self.total_chars();
        if antes <= max_chars {
            return 0;
        }
        let mut actual = antes;

        // Paso 1: recortar salidas de herramientas, de la mas antigua a la mas nueva.
        'recorte: for msg in self.messages.iter_mut() {
            for part in msg.parts.iter_mut() {
                if actual <= max_chars {
                    break 'recorte;
                }
                if let Part::ToolResult { output, .. } = part {
                    let largo = output.len();
                    if largo <= LIMITE_SALIDA {
                        continue;
                    }
                    // Cortamos respetando los limites de caracteres UTF-8.
                    let mut corte = LIMITE_SALIDA;
                    while corte > 0 && !output.is_char_boundary(corte) {
                        corte -= 1;
                    }
                    let mut nuevo = String::with_capacity(corte + 20);
                    nuevo.push_str(&output[..corte]);
                    nuevo.push_str("\n... (recortado)");
                    let ahorro = largo.saturating_sub(nuevo.len());
                    *output = nuevo;
                    actual = actual.saturating_sub(ahorro);
                }
            }
        }

        // Paso 2: descartar mensajes antiguos (nunca el ultimo).
        while actual > max_chars && self.messages.len() > 1 {
            let quitado = self.messages.remove(0);
            actual = actual.saturating_sub(quitado.char_len());
        }

        antes.saturating_sub(self.total_chars())
    }

    /// Titulo legible: primeros 60 caracteres del primer mensaje de usuario.
    pub fn title(&self) -> String {
        for m in &self.messages {
            if m.role == "user" {
                let texto = m.as_text();
                let limpio = texto.split_whitespace().collect::<Vec<_>>().join(" ");
                if !limpio.is_empty() {
                    return limpio.chars().take(60).collect();
                }
            }
        }
        "(sin titulo)".to_string()
    }

    /// Lista las sesiones guardadas: `(id, titulo, nº de mensajes)`,
    /// ordenadas por fecha de modificacion descendente.
    /// Los archivos corruptos o ilegibles se ignoran.
    pub fn list() -> Vec<(String, String, usize)> {
        let dir = Self::dir();
        let entradas = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => return Vec::new(),
        };
        let mut filas: Vec<(SystemTime, String, String, usize)> = Vec::new();
        for e in entradas.flatten() {
            let ruta = e.path();
            if ruta.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let modificado = match e.metadata().and_then(|m| m.modified()) {
                Ok(t) => t,
                Err(_) => continue,
            };
            let texto = match std::fs::read_to_string(&ruta) {
                Ok(t) => t,
                Err(_) => continue,
            };
            let sesion: Session = match serde_json::from_str(&texto) {
                Ok(s) => s,
                Err(_) => continue, // archivo corrupto: se ignora
            };
            let id = ruta
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&sesion.id)
                .to_string();
            filas.push((modificado, id, sesion.title(), sesion.messages.len()));
        }
        filas.sort_by(|a, b| b.0.cmp(&a.0));
        filas
            .into_iter()
            .map(|(_, id, titulo, n)| (id, titulo, n))
            .collect()
    }
}

