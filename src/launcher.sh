#!/bin/bash
# InstaTray launcher (Contents/MacOS/InstaTray): without Homebrew, offers to install it (setup.command in Terminal);
# with it, starts the back (Contents/MacOS/instatray-back) detached. The back installs whatever tool is missing.
APP_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
RES="$APP_DIR/Contents/Resources"
# msg, find_brew
. "$RES/common.sh"

find_brew
# test hook: INSTATRAY_FAKE_NO_BREW=1 behaves as if Homebrew were missing
[ -n "${INSTATRAY_FAKE_NO_BREW:-}" ] && BREW=""

if [ -z "$BREW" ]; then
  # Homebrew's installer asks for the administrator password, so it runs in Terminal where it can be typed
  text="$(msg "InstaTray necesita Homebrew para instalar las herramientas con las que descarga los videos.

Se abrirá la Terminal con el instalador oficial de Homebrew; te pedirá tu contraseña de administrador." \
"InstaTray needs Homebrew to install the tools it downloads videos with.

Terminal will open with Homebrew's official installer; it will ask for your administrator password.")"
  cancel="$(msg "Cancelar" "Cancel")"
  install="$(msg "Instalar" "Install")"
  # the texts reach AppleScript as arguments, never pasted into its source (no quoting to break)
  answer=$(osascript - "$text" "$cancel" "$install" 2>/dev/null <<'APPLESCRIPT'
on run argv
  set {body, cancelLabel, installLabel} to argv
  button returned of (display dialog body buttons {cancelLabel, installLabel} default button installLabel ¬
    with title "InstaTray" with icon note)
end run
APPLESCRIPT
)
  [ "$answer" = "$install" ] && open -a Terminal "$RES/setup.command"
  exit 0
fi

# The back (Contents/MacOS/instatray-back, Rust) is the menu-bar item, the clipboard and the downloads, and installs
# any missing tool itself (toolsetup); it starts the window (the front, Contents/MacOS/instatray-window) only when
# asked. It runs detached so this script can exit.
nohup "$APP_DIR/Contents/MacOS/instatray-back" >/dev/null 2>&1 &
