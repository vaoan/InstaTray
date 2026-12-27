#!/bin/bash
# Opened in Terminal by InstaTray when Homebrew is missing: installs Homebrew with its official installer
# (it asks for the administrator password), then InstaTray's requirements, then opens InstaTray again.
APP_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
# TOOLS, TOOLS_TEXT, msg, join_list, find_brew, brew_native (common.sh sits next to this file, in Contents/Resources)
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

find_brew

echo "== $(msg "Instalando $TOOLS_TEXT" "Installing $TOOLS_TEXT") =="
brew_native install "${TOOLS[@]}" ||
  fail "No se pudieron instalar los requisitos." "Could not install the requirements."

echo "== $(msg "Listo. Abriendo InstaTray" "Done. Opening InstaTray") =="
open "$APP_DIR"
