#!/bin/bash
# Opened in Terminal by InstaTray when Homebrew is missing: installs Homebrew with its official installer
# (it asks for the administrator password), then InstaTray's requirements, then opens InstaTray again.
APP_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
# TOOLS, msg, find_brew, brew_native (common.sh sits next to this file, in Contents/Resources)
. "$APP_DIR/Contents/Resources/common.sh"

echo "== $(msg "InstaTray: instalando Homebrew (te pedirá tu contraseña de administrador)" \
  "InstaTray: installing Homebrew (it will ask for your administrator password)") =="
if ! /bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"; then
  msg "No se pudo instalar Homebrew." "Could not install Homebrew."; echo
  read -r -p "$(msg "Presiona Enter para cerrar." "Press Enter to close.")"
  exit 1
fi

find_brew

echo "== $(msg "Instalando yt-dlp, gallery-dl, ffmpeg y deno" "Installing yt-dlp, gallery-dl, ffmpeg and deno") =="
if ! brew_native install "${TOOLS[@]}"; then
  msg "No se pudieron instalar los requisitos." "Could not install the requirements."; echo
  read -r -p "$(msg "Presiona Enter para cerrar." "Press Enter to close.")"
  exit 1
fi

echo "== $(msg "Listo. Abriendo InstaTray" "Done. Opening InstaTray") =="
open "$APP_DIR"
