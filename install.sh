#!/usr/bin/env bash
# Instala el binario ya compilado de ocl en ~/.local/bin
# (para compilar desde el codigo esta scripts/build-local.sh).
set -e

REPO="darioquimbiurcoval34-design/opencode-lite"
URL="https://github.com/$REPO/releases/latest/download/ocl-linux-x86_64"

OS="$(uname -s)"
ARCH="$(uname -m)"

if [ "$OS" != "Linux" ] || [ "$ARCH" != "x86_64" ]; then
  echo "Sistema no soportado: $OS $ARCH" >&2
  echo "Por ahora solo hay binario para Linux x86_64." >&2
  echo "En Windows usa install.ps1; en macOS compila desde el codigo:" >&2
  echo "  git clone https://github.com/$REPO && cd opencode-lite && ./scripts/build-local.sh" >&2
  exit 1
fi

# curl es lo unico que hace falta; wget se usa si no esta.
if command -v curl >/dev/null 2>&1; then
  DESCARGA="curl -fsSL $URL -o"
elif command -v wget >/dev/null 2>&1; then
  DESCARGA="wget -qO"
else
  echo "Hace falta curl o wget para descargar." >&2
  exit 1
fi

DEST="$HOME/.local/bin"
mkdir -p "$DEST"

echo "Descargando ocl..."
$DESCARGA "$DEST/ocl"
chmod +x "$DEST/ocl"

echo "Instalado en $DEST/ocl"

case ":$PATH:" in
  *":$DEST:"*)
    ;;
  *)
    echo ""
    echo "Aun no esta en el PATH. Anadelo con:"
    echo "  echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.bashrc && source ~/.bashrc"
    echo "  (en zsh usa ~/.zshrc)"
    ;;
esac

echo ""
echo "Prueba:  ocl --version"
echo "Configura una clave una sola vez:  ocl --connect"
