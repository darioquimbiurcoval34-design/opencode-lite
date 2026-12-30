# ocl — opencode ligero, sin servidor

Agente de código para **PCs de bajos recursos**. Un solo `.exe` de ~5 MB, escrito en Rust,
que habla **directo** con la API del modelo.

Nada de `opencode --service server`, nada de bun/node, nada de daemon, nada de TUI con
gráficos: texto plano en la terminal. Funciona con cualquier terminal, sin códecs ni
renderizado especial.

## Instalar

**Windows** (PowerShell):

```powershell
irm https://raw.githubusercontent.com/darioquimbiurcoval34-design/opencode-lite/main/install.ps1 | iex
```

**Linux / macOS** (terminal):

```bash
curl -fsSL https://raw.githubusercontent.com/darioquimbiurcoval34-design/opencode-lite/main/install.sh | bash
```

El script detecta el sistema y la arquitectura; hoy el binario publicado es solo para
Linux x86_64 (en otro sistema avisa y no hace nada). En macOS por ahora se compila
desde el código: `./scripts/build-local.sh`.

El binario es **autocontenido**: no hace falta instalar ningun runtime (ni node, ni
bun, ni .NET, ni Python). Es un solo ejecutable de ~5 MB.

Para actualizar no hay que volver a descargarlo a mano:

```bash
ocl --update
```

`ocl --update` baja la ultima release de GitHub y reemplaza el binario por ti.

## Por qué es ligero

| | opencode oficial | ocl |
|---|---|---|
| Proceso servidor | sí (TypeScript/bun) | **no** |
| Node/bun instalado | obligatorio | **no hace falta** |
| RAM en reposo | ~200-400 MB (servidor + cliente) | **~10 MB** |
| Binario | instalador + runtime | **1 exe de 5 MB** |
| Dependencias | cientos | **3 crates** (serde, serde_json, ureq) |
| Salida | TUI a pantalla completa | texto plano + ANSI opcional |

Funciona igual en una PC de 2 GB: no mantiene el historial en memoria de más, poda el
contexto automáticamente y guarda las sesiones en disco.

## Uso

```bash
ocl                          # conversación interactiva
ocl "arregla el bug de login"  # un turno y sale
ocl -c                       # continúa la última sesión
ocl -s <id>                  # retoma una sesión concreta
ocl --sessions               # lista sesiones guardadas
ocl --models                 # lista los modelos del endpoint configurado
ocl --init                   # crea ~/.opencode-lite/config.json
ocl --connect                # asistente: proveedor + clave + modelo
```

Dentro de la conversación: `/help`, `/model <nombre>`, `/connect`, `/new`, `/sessions`,
`/tools`, `/cwd`, `/save`, `/exit`.

Opciones: `-m/--model`, `-p/--provider openai|anthropic`, `-b/--base-url`, `-k/--key`.

## Configuración

Prioridad: **CLI > variables de entorno > `~/.opencode-lite/config.json` > defaults**.

```json
{
  "provider": "openai",
  "base_url": "https://api.openai.com/v1",
  "api_key": "<tu clave>",
  "model": "gpt-4o-mini",
  "max_tokens": 4096,
  "max_steps": 25,
  "context_chars": 120000,
  "color": true
}
```

Variables de entorno reconocidas: `OCL_API_KEY`, `OCL_MODEL`, `OCL_BASE_URL`,
`OCL_PROVIDER`, `OCL_HOME`, `OCL_COLOR`. También las estándar: `OPENAI_API_KEY`,
`OPENAI_BASE_URL`, `OPENAI_MODEL`, `ANTHROPIC_API_KEY` / `ANTHROPIC_AUTH_TOKEN`,
`ANTHROPIC_BASE_URL`.

El `provider` se detecta solo: si el modelo empieza por `claude` o solo hay claves de
Anthropic, usa la API de Anthropic; si no, formato OpenAI-compatible.

Sirve para OpenAI, Anthropic, OpenRouter, Groq, DeepSeek, TokenHarbor, y también
**local** (Ollama / LM Studio: `--base-url http://localhost:11434/v1` sin clave).
Ver la tabla completa en [Proveedores soportados](#proveedores-soportados).

## Conectar un proveedor (/connect)

`ocl --connect` (o `/connect` dentro de la sesión) abre un asistente de texto plano
que hace tres cosas:

1. **Lista los proveedores compatibles** (ver tabla abajo). Se elige por número o
   escribiendo el nombre.
2. **Pide la clave**: si la variable de entorno del proveedor ya está definida, la
   detecta y ofrece usarla sin escribirla; si no, la pide por teclado (no se muestra
   en pantalla). Los proveedores locales no piden clave.
3. **Elige el modelo**: consulta el catálogo del endpoint y muestra la lista, o
   permite escribir el nombre a mano.

Al terminar guarda `provider`, `base_url`, `api_key` y `model` en
`~/.opencode-lite/config.json` (con permisos de solo-usuario donde el sistema lo
permita) y la conversación continúa con esa configuración.

Si el endpoint no soporta `GET /models` (algunos gateways y servidores locales no lo
implementan), el asistente avisa y **igual guarda la configuración** con el modelo que
hayas escrito a mano: no es un error.

## Proveedores soportados

Todos hablan formato OpenAI-compatible salvo Anthropic (que usa su propia API; `ocl`
lo detecta solo).

| Proveedor | `base_url` | Variable de entorno de la clave |
|---|---|---|
| `opencode` | `https://opencode.ai/inference/openai/v1` | `OPENCODE_API_KEY` |
| `openai` | `https://api.openai.com/v1` | `OPENAI_API_KEY` |
| `anthropic` | `https://api.anthropic.com` | `ANTHROPIC_API_KEY` |
| `openrouter` | `https://openrouter.ai/api/v1` | `OPENROUTER_API_KEY` |
| `groq` | `https://api.groq.com/openai/v1` | `GROQ_API_KEY` |
| `deepseek` | `https://api.deepseek.com/v1` | `DEEPSEEK_API_KEY` |
| `gemini` | `https://generativelanguage.googleapis.com/v1beta/openai` | `GEMINI_API_KEY` |
| `mistral` | `https://api.mistral.ai/v1` | `MISTRAL_API_KEY` |
| `together` | `https://api.together.xyz/v1` | `TOGETHER_API_KEY` |
| `xai` | `https://api.x.ai/v1` | `XAI_API_KEY` |
| `cerebras` | `https://api.cerebras.ai/v1` | `CEREBRAS_API_KEY` |
| `tokenharbor` | `https://tokenharbor.ai/v1` | `TOKENHARBOR_API_KEY` |
| `ollama` | `http://localhost:11434/v1` | *sin clave* |
| `lmstudio` | `http://localhost:1234/v1` | *sin clave* |

En el catálogo de modelos del endpoint de **opencode**, los modelos `*-free` y
`big-pickle` requieren `OPENCODE_API_KEY`; el nivel sin clave tiene un límite por IP
(útil para probar, pero se agota con facilidad).

## Seguridad y claves

- Las claves viven en `~/.opencode-lite/config.json`, **fuera del repositorio** y
  listado en `.gitignore`, o en variables de entorno (`OCL_API_KEY`, `OPENAI_API_KEY`, ...).
- La clave se envía **únicamente** al endpoint configurado (`base_url`). No hay
  telemetría, ni servidor intermedio, ni envío a otro sitio.
- No hay claves escritas en el código ni en este README.
- Recomendación: usar variables de entorno, así la clave no queda en disco.
- Detalles y cómo reportar un fallo: [SECURITY.md](SECURITY.md).

## Herramientas del agente

`read` · `write` · `edit` · `bash` · `glob` · `grep` · `ls` · `todowrite`

- `edit` es un reemplazo exacto y falla si el texto no es único (seguro).
- `bash` tiene timeout (120 s por defecto) y trunca la salida a los últimos 20 000 caracteres.
- `glob` y `grep` ignoran `.git`, `node_modules`, `target`, `dist`, `.venv`, `__pycache__`.
- `OCL_SHELL=bash -lc` cambia el intérprete de `bash` (en Windows usa `cmd.exe /C` por defecto).

## Gestión de contexto (clave en PC modestas)

Antes de cada llamada se ejecuta `Session::prune(context_chars)`:
1. recorta a 400 caracteres los resultados de herramientas antiguos,
2. si aún sobra, descarta los mensajes más viejos (nunca el último).

Cada sesión se guarda en `~/.opencode-lite/sessions/<id>.json` después de cada paso,
así que un corte de luz no pierde el trabajo.

## Red y errores

- Streaming SSE en los dos proveedores (texto en vivo).
- Si el servidor responde JSON normal en vez de SSE, también funciona.
- Reintentos con espera 1s / 3s / 7s en 429, 5xx y fallos de red.
- Timeouts: conexión 30 s, lectura 240 s (sin límite global: las respuestas largas tardan).
- Si el modelo corta por límite de tokens, avisa en vez de callarse.

## Compilar

Requiere Rust y un enlazador (MSVC o mingw). En esta máquina el enlazador útil es el
mingw de `~/.mingw64`:

```bash
export PATH="$HOME/.mingw64/mingw64/bin:$PATH"
cargo +stable-x86_64-pc-windows-gnu build --release
cp target/release/ocl.exe ~/bin/ocl.exe
```

O simplemente: `./scripts/build-local.sh`

## Estructura

```
src/
  main.rs      CLI, REPL y comandos de barra
  agent.rs     bucle del agente (modelo -> herramientas -> resultados)
  llm.rs       transporte: OpenAI y Anthropic, SSE, reintentos, --models
  tools.rs     las 8 herramientas + su JSON Schema
  session.rs   guardar/cargar/podar sesiones
  config.rs    resolución de configuración y proveedor
  prompt.rs    prompt de sistema + reglas del proyecto (AGENTS.md)
  ui.rs        salida de terminal (colores opcionales)
  types.rs     tipos compartidos (Message, Part, ToolSpec)
```

El prompt de sistema sigue la misma idea que el de opencode
(`packages/core/src/session/runner/prompt/system.txt`): identidad de agente autónomo,
bloque de entorno, reglas de uso de herramientas, seguridad y estilo de respuesta.

## Límites de seguridad (léelo antes de usarlo con modelos de terceros)

El modelo decide qué herramientas usar, igual que en opencode o Claude Code. Ten en cuenta:

- **`bash` se ejecuta sin pedir confirmación.** Si usas un modelo en el que no confías
  totalmente, revísale el comportamiento. El comando tiene timeout y su salida se trunca,
  pero no hay lista negra de comandos.
- **`read`, `write`, `edit`, `glob` y `grep` aceptan rutas absolutas y `..`**, así que pueden
  salir del directorio de trabajo (útil para monorepos, pero es superficie de escritura).
  Arranca `ocl` dentro del proyecto y usa un modelo decente.
- **Las claves de API viven solo en `~/.opencode-lite/config.json`** (o en variables de
  entorno). Ese archivo está en tu carpeta personal y en `.gitignore`: nunca lo subas.
- Las herramientas solo se ejecutan en tu máquina; lo único que sale a la red es la
  petición al `base_url` que tú configures.

## Límites conocidos

- No hay plugins, LSP ni servidor de compartición (son justamente lo que pedía servidor).
- No hay TUI a pantalla completa: es a propósito (texto plano = menos RAM, cero requisitos
  de terminal).
- `grep` busca texto literal, no expresiones regulares.
- `-c` retoma la última sesión *global*, no una por directorio.
