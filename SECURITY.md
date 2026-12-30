# Seguridad

## Reportar una vulnerabilidad

- NO abras un issue publico con el detalle. Usa el reporte privado de
  vulnerabilidades de GitHub ("Security" > "Report a vulnerability").
- Incluye: version de `ocl` (`ocl --version`), sistema operativo, pasos para
  reproducir y el impacto que crees que tiene.
- Respondemos en un plazo de 72 h. Si el fallo es critico (ejecucion de codigo,
  fuga de claves) se publica un parche antes de cualquier detalle.

## Claves de API

- Las claves viven **solo** en `~/.opencode-lite/config.json` (fuera del
  repositorio) o en variables de entorno (`OCL_API_KEY`, `OPENAI_API_KEY`,
  `ANTHROPIC_API_KEY`, ...). **Nunca** en el repositorio.
- Recomendacion: usar **variables de entorno**; asi la clave no queda escrita
  en disco y no se puede filtrar por accidente al compartir la carpeta.
- `config.json`, `.env` y `.env.*` estan en `.gitignore`.
- El binario envia la clave unicamente al endpoint configurado (`base_url`) o al
  inferido por el proveedor. No hay telemetria ni servidores intermedios.
- Si sospechas que una clave se filtro: rotala en el panel del proveedor y
  revisa el historial con `git log -p | grep -i api_key`.

## Alcance

Fuera de alcance: fallos del propio proveedor de modelos, y configuraciones
deliberadamente inseguras (por ejemplo `--base-url http://` en claro a un host
remoto).
