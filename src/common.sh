# shellcheck shell=bash
# Sourced by bash, never run (so no "#!" line): shared by the launcher (Contents/MacOS/InstaTray) and setup.command
# (Contents/Resources), which source it from Contents/Resources/common.sh (build.sh copies it there): the state
# folder, the messages' language, Homebrew.
# Defines STATE, LANG_EN (read once, from the settings or the system) and functions; runs nothing else. The PATH of
# an app opened from Finder is minimal, so brew is found in Homebrew's two prefixes and called by its full path.

STATE="$HOME/Library/Application Support/InstaTray"

# Messages in the app's language (Ajustes → Idioma): the "language" setting, else the system's first language
# (Spanish only if it is Spanish), as back/shared/src/lang.rs decides it (english_for, system_language).
lang_english() {
  local s first
  s=$(sed -n 's/^language=//p' "$STATE/settings.properties" 2>/dev/null | tail -1 | tr -d '\r' \
    | tr '[:upper:]' '[:lower:]')
  case "$s" in en) return 0 ;; es) return 1 ;; esac
  first=$(defaults read -g AppleLanguages 2>/dev/null | sed -n '2p' | tr -d ' ",')
  case "$first" in es*) return 1 ;; *) return 0 ;; esac
}
LANG_EN=0
lang_english && LANG_EN=1
# msg "español" "English"
msg() { if [ "$LANG_EN" = 1 ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }

# BREW = Homebrew's brew (Apple silicon prefix first), "" when it isn't installed. The two prefixes = back/app's
# platform.rs BREW_BIN_DIRS: keep them in sync
find_brew() {
  BREW=""
  local b
  for b in /opt/homebrew/bin/brew /usr/local/bin/brew; do
    [ -x "$b" ] && BREW="$b" && return
  done
}
