#!/bin/bash
# Shared by the launcher (Contents/MacOS/InstaTray) and setup.command (Contents/Resources), which source it from
# Contents/Resources/common.sh (build.sh copies it there): the state folder, the messages' language, Homebrew.
# Sets nothing but variables and functions; the PATH of an app opened from Finder is minimal, so every tool is
# called by its full path or found in Homebrew's two prefixes.

STATE="$HOME/Library/Application Support/InstaTray"

# The requirements Homebrew installs (the tools Fetch runs, and deno for YouTube)
TOOLS=(yt-dlp gallery-dl ffmpeg deno)

# Messages in the app's language (Ajustes → Idioma): the "language" setting, else the system's first language
# (Spanish only if it is Spanish), as back/shared/src/lang.rs decides it (english_for, system_language).
lang_english() {
  local s first
  s=$(sed -n 's/^language=//p' "$STATE/settings.properties" 2>/dev/null | tail -1 | tr -d '\r' | tr '[:upper:]' '[:lower:]')
  case "$s" in en) return 0 ;; es) return 1 ;; esac
  first=$(defaults read -g AppleLanguages 2>/dev/null | sed -n '2p' | tr -d ' ",')
  case "$first" in es*) return 1 ;; *) return 0 ;; esac
}
LANG_EN=0
lang_english && LANG_EN=1
# msg "español" "English"
msg() { if [ "$LANG_EN" = 1 ]; then printf '%s' "$2"; else printf '%s' "$1"; fi; }

# join_list a b c: "a, b y c" / "a, b and c"
join_list() {
  local out="$1"
  shift
  while [ $# -gt 1 ]; do
    out="$out, $1"
    shift
  done
  [ $# -eq 1 ] && out="$out$(msg " y " " and ")$1"
  printf '%s' "$out"
}
# "yt-dlp, gallery-dl, ffmpeg y deno", for the messages
TOOLS_TEXT="$(join_list "${TOOLS[@]}")"

# BREW = Homebrew's brew (Apple silicon prefix first), "" when it isn't installed
find_brew() {
  BREW=""
  local b
  for b in /opt/homebrew/bin/brew /usr/local/bin/brew; do
    [ -x "$b" ] && BREW="$b" && return
  done
}

# Every brew call goes through here. HOMEBREW_NO_AUTO_UPDATE: no `brew update` before each command (the app's own
# calls set it too). Opening the .app from Finder can run the scripts under Rosetta; Homebrew refuses installs into
# /opt/homebrew then, so that brew runs as arm64.
brew_native() {
  if [ "$BREW" = /opt/homebrew/bin/brew ] && [ "$(uname -m)" = x86_64 ]; then
    HOMEBREW_NO_AUTO_UPDATE=1 arch -arm64 "$BREW" "$@"
  else
    HOMEBREW_NO_AUTO_UPDATE=1 "$BREW" "$@"
  fi
}
