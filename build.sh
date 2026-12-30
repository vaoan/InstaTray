#!/bin/bash
# Builds InstaTray.app (menu-bar app) next to this script.
set -euo pipefail
cd "$(dirname "$0")"

rm -rf build InstaTray.app
mkdir -p build

# Rust (back/): the back (menu-bar item, clipboard, queue, downloads), the window (the front) and the icon renderer.
# No Java: the engine's Java library (core/) is only published for Unichat (pom.xml, JitPack), test.sh tests it.
. back/cargo-env.sh # CARGO (only to know there is one), PATH, windows_target
[ -n "$CARGO" ] || { echo "No cargo: install rustup (https://rustup.rs)"; exit 1; }
(cd back && cargo build -q --release -p instatray -p instatray-window -p instatray-icon)
REL=back/target/release

# Icon: render PNGs (instatray-icon), pack with iconutil
"$REL/instatray-icon" iconset build/InstaTray.iconset
iconutil -c icns build/InstaTray.iconset -o build/InstaTray.icns

APP=InstaTray.app/Contents
mkdir -p "$APP/MacOS" "$APP/Resources"
cp "$REL/instatray-back" "$APP/MacOS/instatray-back"
cp "$REL/instatray-window" "$APP/MacOS/instatray-window" # the back starts it next to itself

# Native menu-bar item (the back drives it); without swiftc there is no menu-bar item
# It is an app of its own inside this one (Contents/Helpers/InstaTrayBar.app): it posts the notifications, and macOS
# refuses them ("not allowed", no question asked) to a program that is not its bundle's main one.
BAR="$APP/Helpers/InstaTrayBar.app/Contents"
rm -f "$APP/Resources/InstaTrayBar" "$APP/MacOS/InstaTrayBar" # where older builds put it
rm -rf "$APP/Helpers"
if command -v swiftc >/dev/null; then
  mkdir -p "$BAR/MacOS" "$BAR/Resources"
  swiftc -O src/InstaTrayBar.swift -o "$BAR/MacOS/InstaTrayBar"
  cp build/InstaTray.icns "$BAR/Resources/"
else
  echo "swiftc not found: InstaTrayBar not built (no menu-bar item)"
fi
cp build/InstaTray.icns "$APP/Resources/"

# Launcher: offers Homebrew's installer (setup.command) when it is missing, else starts the back detached (the back
# installs the tools)
cp src/launcher.sh "$APP/MacOS/InstaTray"
cp src/setup.command "$APP/Resources/setup.command"
cp src/common.sh "$APP/Resources/common.sh" # sourced by both
chmod +x "$APP/MacOS/InstaTray" "$APP/Resources/setup.command"

# The bundle's version is the app's ([workspace.package] in back/Cargo.toml: only that section is read, so a version
# written above it can't be taken)
VERSION=$(sed -n '/^\[workspace\.package\]/,/^\[/ s/^version = "\(.*\)"$/\1/p' back/Cargo.toml | head -1)
[ -n "$VERSION" ] || { echo "No version in back/Cargo.toml's [workspace.package]"; exit 1; }
cat > "$APP/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>InstaTray</string>
  <key>CFBundleDisplayName</key><string>InstaTray</string>
  <key>CFBundleIdentifier</key><string>local.instatray</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>InstaTray</string>
  <key>CFBundleIconFile</key><string>InstaTray</string>
  <key>LSArchitecturePriority</key>
  <array><string>arm64</string></array>
  <key>LSUIElement</key><true/>
</dict>
</plist>
EOF

# The helper's own Info.plist: named InstaTray (the name and icon its notifications show)
if [ -d "$BAR" ]; then
  cat > "$BAR/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>InstaTray</string>
  <key>CFBundleDisplayName</key><string>InstaTray</string>
  <key>CFBundleIdentifier</key><string>local.instatray.helper</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>InstaTrayBar</string>
  <key>CFBundleIconFile</key><string>InstaTray</string>
  <key>LSUIElement</key><true/>
</dict>
</plist>
EOF
fi

echo "Built $(pwd)/InstaTray.app"

# Signed with the local "InstaTray Local Signing" certificate when the login keychain has it (self-signed, made once;
# see CLAUDE.md): macOS then keeps the Downloads/Documents permissions across builds, since they are tied to the
# identifier + certificate. Ad-hoc otherwise (every build is a new app to macOS and asks again).
# Inside out, without the deprecated --deep: first the programs in Contents/MacOS besides the launcher (each keeps its
# file name as identifier, as --deep gave them), then the bundle, whose seal covers the rest (the launcher, the
# resources).
SIGN=$(security find-identity -p codesigning 2>/dev/null | awk '/"InstaTray Local Signing"/ {print $2; exit}')
codesign --force -s "${SIGN:--}" "$APP/MacOS/instatray-back" "$APP/MacOS/instatray-window"
# the menu-bar helper's own app (identifier from its Info.plist)
if [ -d "$BAR" ]; then
  codesign --force -s "${SIGN:--}" "$APP/Helpers/InstaTrayBar.app"
fi
codesign --force -s "${SIGN:--}" InstaTray.app

# Installed copy in ~/Applications. Not run from the repo: an app inside ~/Documents is refused every hard link
# touching ~/Documents (macOS privacy, silently, no prompt), which "Ver" needs (QuickTime's ~/Movies link). The same
# bundle copied outside Documents is allowed (checked 2026-12-26).
INSTALLED="$HOME/Applications/InstaTray.app"
mkdir -p "$HOME/Applications"
rm -rf "$INSTALLED"
cp -R InstaTray.app "$INSTALLED"
echo "Installed: $INSTALLED"

# Double-click shortcut in ~/Documents, to the installed copy
LINK="$HOME/Documents/InstaTray.app"
if [ -L "$LINK" ] || [ ! -e "$LINK" ]; then
  ln -sfn "$INSTALLED" "$LINK"
  echo "Shortcut: $LINK"
fi
touch "$INSTALLED" # refresh Finder's icon cache

# Windows package, zipped. At the top only "Install InstaTray.cmd" (user asked: obvious what to click, and no
# .ps1 files, which nobody knows how to open); the two programs, the .ico and the uninstaller go in files/. Names in
# English (user asked).
# Each .cmd = windows/header.cmd + windows/common.ps1 (shared by both) + its PowerShell script, with CRLF line ends
# (cmd needs them).
# Last, so that a Mac without the Windows toolchain still gets its app built, signed and installed (a zip built
# before is then left as it was).
if ! windows_target || ! command -v x86_64-w64-mingw32-gcc >/dev/null; then
  echo "SKIP Windows zip: needs \`rustup target add x86_64-pc-windows-gnu\` and \`brew install mingw-w64\`"
  exit 0
fi
rm -rf dist
# The files' names, as the scripts know them: read from common.ps1 ($backExe = '…'), so they are written once for the
# scripts (back/app's platform.rs window_exes and autostart.rs name them too)
ps1_name() { sed -n "s/^\\\$$1 = '\\(.*\\)'\$/\\1/p" windows/common.ps1; }
BACK_EXE=$(ps1_name backExe)
WINDOW_EXE=$(ps1_name windowExe)
ICON_FILE=$(ps1_name iconFile)
UNINSTALLER=$(ps1_name uninstaller)
for n in BACK_EXE WINDOW_EXE ICON_FILE UNINSTALLER; do
  [ -n "${!n}" ] || { echo "No $n in windows/common.ps1"; exit 1; }
done
WIN=dist/InstaTray-Windows
mkdir -p "$WIN/files"
windows_cmd() { cat windows/header.cmd windows/common.ps1 "$1" | awk '{ sub(/\r$/, ""); printf "%s\r\n", $0 }' > "$2"; }
windows_cmd windows/install.ps1 "$WIN/Install InstaTray.cmd"
windows_cmd windows/uninstall.ps1 "$WIN/files/$UNINSTALLER"
# the back and the window for Windows, cross-built (mingw-w64 from Homebrew links them), renamed as the scripts expect
(cd back && cargo build -q --release -p instatray -p instatray-window --target x86_64-pc-windows-gnu)
WREL=back/target/x86_64-pc-windows-gnu/release
cp "$WREL/instatray-back.exe" "$WIN/files/$BACK_EXE"
cp "$WREL/instatray-window.exe" "$WIN/files/$WINDOW_EXE" # found by platform.rs window_exes, next to the back
"$REL/instatray-icon" ico "$WIN/files/$ICON_FILE"
(cd dist && zip -qr InstaTray-Windows.zip InstaTray-Windows)
echo "Built $(pwd)/dist/InstaTray-Windows.zip"
