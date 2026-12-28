#!/bin/bash
# Opened in Terminal by InstaTray's launcher when Homebrew is missing: installs Homebrew with its official installer
# (it asks for the administrator password), then opens InstaTray again, whose back installs the tools.
APP_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
# msg (common.sh sits next to this file, in Contents/Resources)
. "$APP_DIR/Contents/Resources/common.sh"

# fail "español" "English": says what went wrong, waits for Enter (Terminal would close the window) and exits
fail() {
  msg "$1" "$2"; echo
  read -r -p "$(msg "Pulsa Enter para cerrar." "Press Enter to close.")"
  exit 1
}

echo "== $(msg "InstaTray: instalando Homebrew (te pedirá tu contraseña de administrador)" \
  "InstaTray: installing Homebrew (it will ask for your administrator password)") =="
/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)" ||
  fail "No se pudo instalar Homebrew." "Could not install Homebrew."

echo "== $(msg "Listo. Abriendo InstaTray" "Done. Opening InstaTray") =="
open "$APP_DIR"
