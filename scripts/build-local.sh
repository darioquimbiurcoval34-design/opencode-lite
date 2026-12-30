#!/usr/bin/env bash
# Compila ocl desde el codigo y lo instala en ~/bin (que ya esta en el PATH de este equipo).
# Es el instalador para desarrollo local; para instalar el binario publicado usa install.sh.
set -e

# La raiz del repo (este script vive en scripts/).
cd "$(dirname "$0")/.."

# El enlazador MSVC no esta instalado en este equipo; se usa el mingw local.
if [ -d "$HOME/.mingw64/mingw64/bin" ]; then
  export PATH="$HOME/.mingw64/mingw64/bin:$PATH"
  TOOLCHAIN="+stable-x86_64-pc-windows-gnu"
else
  TOOLCHAIN=""
fi

echo "Compilando..."
cargo $TOOLCHAIN build --release

DEST="$HOME/bin"
mkdir -p "$DEST"

EXE="target/release/ocl.exe"
[ -f "$EXE" ] || EXE="target/release/ocl"

cp "$EXE" "$DEST/$(basename "$EXE")"
echo "Instalado en $DEST/$(basename "$EXE")"

if [ -f "$HOME/.opencode-lite/config.json" ]; then
  echo "Configuracion existente: $HOME/.opencode-lite/config.json"
else
  echo "Aun no hay configuracion. Crea una con:  ocl --init"
fi

echo "Prueba:  ocl --version"
