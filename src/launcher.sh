#!/bin/bash
# InstaTray launcher (Contents/MacOS/InstaTray): makes sure every requirement is installed, then starts
# the back (Contents/MacOS/instatray-back) detached.
APP_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
RES="$APP_DIR/Contents/Resources"
# STATE, TOOLS, msg, find_brew, brew_native
. "$RES/common.sh"
LOG="$STATE/setup.log"
mkdir -p "$STATE"

notify() { osascript -e "display notification \"$1\" with title \"InstaTray\"" >/dev/null 2>&1; }

find_brew
# test hook: INSTATRAY_FAKE_NO_BREW=1 behaves as if Homebrew were missing
[ -n "${INSTATRAY_FAKE_NO_BREW:-}" ] && BREW=""

if [ -z "$BREW" ]; then
  # Homebrew's installer asks for the administrator password, so it runs in Terminal where it can be typed
  text="$(msg "InstaTray necesita Homebrew para instalar yt-dlp, gallery-dl, ffmpeg y deno.

Se abrirá la Terminal con el instalador oficial de Homebrew; te pedirá tu contraseña de administrador." \
"InstaTray needs Homebrew to install yt-dlp, gallery-dl, ffmpeg and deno.

Terminal will open with Homebrew's official installer; it will ask for your administrator password.")"
  cancel="$(msg "Cancelar" "Cancel")"
  install="$(msg "Instalar" "Install")"
  answer=$(osascript -e "button returned of (display dialog \"$text\" buttons {\"$cancel\", \"$install\"} default button \"$install\" with title \"InstaTray\" with icon note)" 2>/dev/null)
  [ "$answer" = "$install" ] && open -a Terminal "$RES/setup.command"
  exit 0
fi

PREFIX="$(brew_native --prefix)"
missing=()
for tool in "${TOOLS[@]}"; do
  [ -x "$PREFIX/bin/$tool" ] || missing+=("$tool")
done
# test hook: INSTATRAY_FORCE_INSTALL="deno" treats that package as missing
for f in ${INSTATRAY_FORCE_INSTALL:-}; do missing+=("$f"); done

if [ ${#missing[@]} -gt 0 ]; then
  notify "$(msg "Instalando lo que falta: ${missing[*]}. Puede tardar unos minutos." \
    "Installing what is missing: ${missing[*]}. This can take a few minutes.")"
  echo "$(date '+%F %T') brew install ${missing[*]}" >>"$LOG"
  if ! HOMEBREW_NO_AUTO_UPDATE=1 brew_native install "${missing[@]}" >>"$LOG" 2>&1; then
    notify "$(msg "No se pudo instalar: ${missing[*]}. El detalle está en setup.log" \
      "Could not install: ${missing[*]}. Details are in setup.log")"
    open -R "$LOG"
    exit 1
  fi
  echo "$(date '+%F %T') installed ${missing[*]}" >>"$LOG"
fi

# The back (Contents/MacOS/instatray-back, Rust) is the menu-bar item, the clipboard and the downloads; it starts the
# window (the front, Contents/MacOS/instatray-window) only when asked. It runs detached so this script can exit.
nohup "$APP_DIR/Contents/MacOS/instatray-back" >/dev/null 2>&1 &
