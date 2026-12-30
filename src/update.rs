// ---------------------------------------------------------------------------
// Autoactualizacion: `ocl --update`
//
// Consulta el ultimo release publicado en GitHub, elige el binario que
// corresponde al sistema operativo actual, lo descarga a un archivo temporal
// y sustituye al ejecutable en ejecucion.
// ---------------------------------------------------------------------------

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::ui::Ui;

/// Publica el repo (owner/nombre) donde se hospedan los releases.
pub const REPO: &str = "darioquimbiurcoval34-design/opencode-lite";

/// Tamano maximo aceptado para el binario descargado (40 MB).
const MAX_BYTES: u64 = 40 * 1024 * 1024;

/// Numero de version actual del binario.
pub fn version_actual() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Agente HTTP con timeouts acotados: la actualizacion no debe colgarse.
fn build_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(120)))
        // Manejamos los codigos de estado a mano para poder leer el cuerpo de error.
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
}

/// Un asset del release: nombre y URL de descarga.
struct Asset {
    name: String,
    url: String,
}

/// Comprueba el ultimo release y, si hay una version nueva, descarga el binario
/// y sustituye al ejecutable actual. Devuelve un texto con el resultado.
pub fn actualizar(ui: &Ui) -> Result<String, String> {
    let actual = version_actual();
    let agent = build_agent();

    // 1. Metadatos del ultimo release.
    let api = format!(
        "https://api.github.com/repos/{}/releases/latest",
        REPO
    );
    let mut res = agent
        .get(&api)
        .header("user-agent", "ocl-updater")
        .header("accept", "application/vnd.github+json")
        .call()
        .map_err(|e| format!("fallo de red consultando el release: {}", e))?;
    let status = res.status().as_u16();
    let cuerpo = res
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("leyendo la respuesta de GitHub: {}", e))?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "GitHub respondio HTTP {}: {}",
            status,
            cuerpo.chars().take(300).collect::<String>()
        ));
    }

    // 2. Parseo del JSON del release.
    let valor: serde_json::Value =
        serde_json::from_str(&cuerpo).map_err(|e| format!("JSON invalido de GitHub: {}", e))?;
    let tag = valor
        .get("tag_name")
        .and_then(|t| t.as_str())
        .ok_or_else(|| "el release no trae 'tag_name'".to_string())?;
    // Normalizamos la version quitando la 'v' inicial (v0.2.0 -> 0.2.0).
    let version = tag.trim().trim_start_matches(['v', 'V']).to_string();
    if version.is_empty() {
        return Err("el release trae un 'tag_name' vacio".to_string());
    }

    // 3. Ya estamos al dia.
    if version == actual {
        return Ok(format!("Ya tienes la ultima version ({})", actual));
    }

    // 4. Elegimos el asset que corresponde a esta plataforma.
    let mut assets: Vec<Asset> = Vec::new();
    if let Some(arr) = valor.get("assets").and_then(|a| a.as_array()) {
        for a in arr {
            let name = a.get("name").and_then(|n| n.as_str()).unwrap_or("");
            let url = a
                .get("browser_download_url")
                .and_then(|u| u.as_str())
                .unwrap_or("");
            if !name.is_empty() && !url.is_empty() {
                assets.push(Asset {
                    name: name.to_string(),
                    url: url.to_string(),
                });
            }
        }
    }
    // Si el release no publica binario para este SO no es un error: es una respuesta.
    let elegido = match assets.into_iter().find(|a| nombre_coincide(&a.name)) {
        Some(a) => a,
        None => return Ok(mensaje_sin_binario(&valor, &version)),
    };

    // 5. Descarga a un archivo temporal.
    ui.info(&format!("Descargando {}...", version));
    let mut temporal = std::env::temp_dir();
    temporal.push(format!("ocl-update-{}{}", version, ext_temporal()));

    let mut res = agent
        .get(&elegido.url)
        .header("user-agent", "ocl-updater")
        .call()
        .map_err(|e| format!("fallo de red descargando el binario: {}", e))?;
    let status = res.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("la descarga del binario devolvio HTTP {}", status));
    }

    let mut archivo = fs::File::create(&temporal)
        .map_err(|e| format!("no se pudo crear el temporal {}: {}", temporal.display(), e))?;
    let mut reader = res.body_mut().as_reader();
    let mut buf = [0u8; 64 * 1024];
    let mut total: u64 = 0;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|e| format!("error de red durante la descarga: {}", e))?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > MAX_BYTES {
            // Abortamos: el release no deberia pesar tanto.
            drop(archivo);
            let _ = fs::remove_file(&temporal);
            return Err("el binario del release supera los 40 MB, descarga abortada".to_string());
        }
        archivo
            .write_all(&buf[..n])
            .map_err(|e| format!("error escribiendo el temporal: {}", e))?;
    }
    archivo
        .flush()
        .map_err(|e| format!("error vaciando el temporal: {}", e))?;
    drop(archivo);

    if total == 0 {
        let _ = fs::remove_file(&temporal);
        return Err("el binario descargado esta vacio".to_string());
    }

    // 6. Sustituimos el ejecutable actual.
    let actual_exe = std::env::current_exe()
        .map_err(|e| format!("no se pudo localizar el ejecutable actual: {}", e))?;
    sustituir(&actual_exe, &temporal)?;

    // El temporal ya esta copiado: lo borramos si sigue existiendo.
    let _ = fs::remove_file(&temporal);

    // 7. Listo.
    Ok(format!("Actualizado a {}", version))
}

/// True si el nombre del asset corresponde al SO/arquitectura actuales.
fn nombre_coincide(name: &str) -> bool {
    let n = name.to_lowercase();
    match std::env::consts::OS {
        "windows" => n.contains("windows") && n.ends_with(".exe"),
        "linux" => n.contains("linux"),
        "macos" => n.contains("macos"),
        _ => false,
    }
}

/// Extension que le toca al archivo temporal segun el SO.
fn ext_temporal() -> &'static str {
    if std::env::consts::OS == "windows" {
        ".exe"
    } else {
        ""
    }
}

/// Mensaje cuando el release no publica binario para esta plataforma.
fn mensaje_sin_binario(valor: &serde_json::Value, version: &str) -> String {
    let url = valor
        .get("html_url")
        .and_then(|u| u.as_str())
        .unwrap_or("https://github.com/darioquimbiurcoval34-design/opencode-lite/releases");
    format!(
        "El release {} no publica binario para {} ({}). Descargalo a mano en {}",
        version,
        std::env::consts::OS,
        std::env::consts::ARCH,
        url
    )
}

/// Ruta `<actual>.old` para apartar el ejecutable en uso.
fn ruta_old(actual: &Path) -> PathBuf {
    let mut s = actual.as_os_str().to_os_string();
    s.push(".old");
    PathBuf::from(s)
}

/// Copia `nuevo` sobre `actual` con los permisos adecuados.
fn copiar_binario(nuevo: &Path, actual: &Path) -> Result<(), String> {
    fs::copy(nuevo, actual).map_err(|e| {
        format!(
            "no se pudo escribir el ejecutable {}: {}",
            actual.display(),
            e
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // El binario tiene que quedar ejecutable tras la copia.
        fs::set_permissions(actual, fs::Permissions::from_mode(0o755))
            .map_err(|e| format!("no se pudieron fijar los permisos: {}", e))?;
    }
    Ok(())
}

#[cfg(windows)]
fn sustituir(actual: &Path, nuevo: &Path) -> Result<(), String> {
    // En Windows no se puede sobrescribir un exe en ejecucion: lo apartamos.
    let viejo = ruta_old(actual);
    if fs::rename(actual, &viejo).is_err() {
        // Puede que el .old sobrante de una actualizacion previa este estorbando.
        let _ = fs::remove_file(&viejo);
        fs::rename(actual, &viejo).map_err(|e| {
            format!(
                "no se pudo apartar el ejecutable en uso ({}). Ejecuta `ocl --update` de nuevo o cierra otras instancias de ocl",
                e
            )
        })?;
    }
    copiar_binario(nuevo, actual)?;
    // El .old se queda: se borrara en la proxima actualizacion.
    Ok(())
}

#[cfg(not(windows))]
fn sustituir(actual: &Path, nuevo: &Path) -> Result<(), String> {
    // En Linux/macOS el ejecutable en uso se puede sobrescribir.
    copiar_binario(nuevo, actual)
}
