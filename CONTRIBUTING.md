# Contribuir a ocl

Gracias por el interes. El proyecto es intencionalmente pequeno: 4 crates, sin
servidor, sin dependencias de node. Las contribuciones deben seguir esa linea.

## Compilar

```bash
cargo build            # debug
cargo build --release  # binario final (target/release/ocl.exe)
```

En Windows **sin MSVC** hay que usar el mingw (el de esta maquina esta en
`~/.mingw64`):

```bash
export PATH="$HOME/.mingw64/mingw64/bin:$PATH"
cargo +stable-x86_64-pc-windows-gnu build --release
```

O directamente `./scripts/build-local.sh`, que detecta el mingw y copia el binario a
`~/bin`. (El `install.sh` de la raiz es otra cosa: el instalador que descarga el
binario publicado en las releases.)

## Estructura de `src/`

- `main.rs` — CLI, REPL y comandos de barra (`/model`, `/connect`, `/new`, ...).
- `agent.rs` — bucle del agente: modelo -> herramientas -> resultados.
- `llm.rs` — transporte HTTP: OpenAI y Anthropic, SSE, reintentos, `--models`.
- `tools.rs` — las herramientas (`read`, `write`, `edit`, `bash`, `glob`, ...) y su JSON Schema.
- `session.rs` — guardar, cargar y podar sesiones en `~/.opencode-lite/sessions/`.
- `config.rs` — resolucion de configuracion, proveedor y catalogo de proveedores.
- `providers.rs` — catalogo de los 15 proveedores de `/connect`.
- `connect.rs` — asistente `/connect` (proveedor + clave + modelo).
- `tui.rs` — TUI opcional a pantalla completa (crossterm).
- `update.rs` — autoactualizacion desde GitHub Releases (`--update`).
- `doctor.rs` — diagnostico de la instalacion (`--doctor`).
- `prompt.rs` — prompt de sistema y reglas del proyecto (`AGENTS.md`).
- `ui.rs` — salida de terminal, con colores opcionales.
- `types.rs` — tipos compartidos (`Message`, `Part`, `ToolSpec`).

## Estilo

- **Comentarios en espanol**, cortos y explicando el *por que*, no el *que*.
- **Sin `unwrap()`** sobre datos que vienen del usuario, del modelo o de la red:
  devolver `Result` o usar `match`/`unwrap_or`. Un `unwrap()` que puede abortar
  en un archivo de configuracion corrupto es un bug.
- **Sin crates nuevos sin justificar** en el PR. El atractivo del proyecto es
  pesar 5 MB y depender de 4 crates (serde, serde_json, ureq, crossterm).
- Sin `unsafe`. Sin dependencias de node/bun.
- Mensajes de usuario y de error en espanol, en minusculas y sin emojis.

## Mandar un PR

1. Abre un issue antes si el cambio es grande (nueva herramienta, nuevo
   proveedor, cambio de configuracion).
2. `git checkout -b fix/algo-corto` desde `main`.
3. Compila y prueba a mano el flujo que tocaste (`cargo build` es obligatorio).
4. PR pequeno y de un solo tema, con una linea explicando que hace y como se
   probo. Nada de secretos, rutas personales (`C:\Users\...`) ni `config.json`
   en el diff.
