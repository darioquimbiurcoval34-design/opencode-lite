# Changelog

Todos los cambios importantes de `ocl` se anotan en este archivo, en espanol y para
gente que usa el binario (no es una lista de commits).

El proyecto sigue [Versionado semantico](https://semver.org/lang/es/): `MAJOR.MINOR.PATCH`.

## [0.3.0] - 2026-12-30

### Added

- `ocl --doctor`: diagnostico de la instalacion en una sola pasada. No pide entrada por
  teclado (sirve con stdin no interactivo) y comprueba, en este orden:
  1. la version del binario,
  2. la ruta de `config.json` y si existe (que no exista **no** es un fallo: se usan
     variables de entorno o los valores por defecto),
  3. el proveedor, el modelo y el host activos,
  4. la clave de API (sin clave solo avisa de error si el host **no** es local; de la
     clave se muestran unicamente los 4 ultimos caracteres y su longitud),
  5. la conexion, pidiendo `GET /models` al endpoint configurado,
  6. si el modelo configurado aparece en el catalogo (si no aparece es **aviso**, no
     fallo, y sugiere hasta tres nombres parecidos),
  7. la herramienta `bash` (ejecutando `echo ocl-ok` con exit code 0),
  8. la escritura en el directorio de trabajo,
  9. la herramienta `read` (escribiendo y leyendo un archivo temporal),
  10. el estado de los interruptores de seguridad (`--confirm` y `--jail`).

- Cada comprobacion imprime `ok`, `aviso` o `fallo`, y al final un resumen
  `ok / fallos / avisos`.
- **Codigo de salida**: `0` si no hay fallos (los avisos no cuentan) y `1` si alguna
  comprobacion fallo. Pensado para scripts y para CI:
  `ocl --doctor || echo "instalacion rota"`.

## [0.2.1]

### Changed

- Publicados binarios precompilados para **Windows x86_64** (`ocl-windows-x86_64.exe`) y
  **Linux x86_64** (`ocl-linux-x86_64`) en GitHub Releases, colgados del tag
  `v*` por el workflow de release.
- `install.ps1` descarga `ocl-windows-x86_64.exe`; `install.sh` descarga
  `ocl-linux-x86_64` (en macOS y otras arquitecturas avisa y no rompe nada).

### Fixed

- `ocl --update` verificado contra los nombres reales de los binarios publicados: el
  autoactualizador elige `ocl-windows-x86_64.exe` en Windows y `ocl-linux-x86_64` en
  Linux, lo baja a un temporal y sustituye al ejecutable en ejecucion.

## [0.2.0]

### Added

- **TUI ligera** (`ocl --tui`, o `OCL_TUI=1`): pantalla completa con crossterm,
  texto y colores ANSI basicos, sin animaciones. Solo se activa si la salida es una
  terminal real; si falla, cae con un aviso al modo texto de siempre.
- **`/connect` con 15 proveedores**: asistente de proveedor + clave + modelo. Incluye
  presets para OpenCode, OpenAI, Anthropic, OpenRouter, Groq, DeepSeek, Gemini,
  Mistral, Together, xAI, Cerebras, TokenHarbor, Ollama, LM Studio y uno generico
  (`custom`) para cualquier URL compatible con OpenAI.
- **`ocl --update`**: autoactualizacion desde GitHub Releases (descarga el binario del
  sistema, lo verifica y reemplaza el ejecutable en uso).
- **`--confirm`** (o `OCL_CONFIRM=1`): pide confirmacion antes de cada comando `bash`.
- **`--jail`** (o `OCL_JAIL=1`): confina las rutas de las herramientas al directorio de
  trabajo. Existen tambien `--no-confirm` y `--no-jail` para desactivarlos.
- **CI y release automatico** en GitHub Actions: `ci.yml` compila y corre `cargo test`
  en Ubuntu y Windows en cada push/PR a `main`; `release.yml` publica los binarios al
  empujar un tag `v*`.

### Changed

- Dependencia nueva `crossterm` (la unica que se anadio para la TUI).

## [0.1.0]

### Added

- Primera version: bucle de agente (modelo -> herramientas -> resultados) con
  `max_steps` configurable.
- 8 herramientas: `read`, `write`, `edit`, `bash`, `glob`, `grep`, `ls`, `todowrite`.
- Transporte **OpenAI-compatible** y **Anthropic** propios, ambos con **SSE** en vivo y
  reintentos (1s / 3s / 7s) en 429, 5xx y fallos de red. Si el servidor responde JSON
  normal en vez de SSE, tambien funciona.
- Sesiones guardadas en `~/.opencode-lite/sessions/<id>.json` con poda automatica de
  contexto (`Session::prune`).
- `ocl --models` para listar los modelos del endpoint configurado.
- `ocl --sessions` para listar las sesiones guardadas.
- Configuracion por capas: CLI > variables de entorno > `config.json` > defaults, con
  `ocl --init` para crear el archivo de ejemplo.

### Notas

- **No habia `/connect`**: la clave y el modelo se configuraban editando
  `~/.opencode-lite/config.json` o exportando variables de entorno
  (`OCL_API_KEY`, `OPENAI_API_KEY`, ...). El asistente llego en 0.2.0.

Formato basado en [Keep a Changelog](https://keepachangelog.com/es-ES/1.1.0/).
