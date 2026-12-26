#!/bin/bash
# Builds InstaTray.app (menu-bar app) next to this script.
set -euo pipefail
cd "$(dirname "$0")"

JDK="${JAVA_HOME:-/opt/homebrew/opt/openjdk}"
JAVAC="$JDK/bin/javac"
JAR="$JDK/bin/jar"
JAVA="$JDK/bin/java"

rm -rf build InstaTray.app
mkdir -p build/classes

# --release 21: runs on any recent Java that Homebrew installs
"$JAVAC" --release 21 -d build/classes core/src/instatray/core/*.java src/*.java # core = the engine library
cat lang/en/*.tsv > build/classes/en.tsv # English texts (Lang), one file per source file
"$JAR" --create --file build/InstaTray.jar --main-class InstaTray -C build/classes .

# Icon: render PNGs with Java, pack with iconutil
"$JAVA" -cp build/classes -Djava.awt.headless=true AeroIcon build/InstaTray.iconset
iconutil -c icns build/InstaTray.iconset -o build/InstaTray.icns
cp build/InstaTray.iconset/icon_512x512@2x.png icon.png

APP=InstaTray.app/Contents
mkdir -p "$APP/MacOS" "$APP/Resources"
cp build/InstaTray.jar "$APP/Resources/"

# Native menu-bar item (narrower than Java's TrayIcon); without swiftc the app falls back to TrayIcon
if command -v swiftc >/dev/null; then
  swiftc -O src/InstaTrayBar.swift -o "$APP/Resources/InstaTrayBar"
else
  echo "swiftc not found: InstaTrayBar not built (Java tray icon will be used)"
fi
cp build/InstaTray.icns "$APP/Resources/"

# The back (Rust, back/): menu-bar item, clipboard, queue, downloads. The front (the jar) is only the window.
CARGO="$(command -v cargo || echo /opt/homebrew/opt/rustup/bin/cargo)"
export PATH="$(dirname "$CARGO"):$PATH" # rustup's cargo finds rustc next to it
(cd back && "$CARGO" build -q --release -p instatray)
cp back/target/release/instatray-back "$APP/MacOS/instatray-back"

# Launcher checks/installs the requirements (Homebrew, Java, yt-dlp, ffmpeg, deno) and starts the back detached
cp src/launcher.sh "$APP/MacOS/InstaTray"
cp src/setup.command "$APP/Resources/setup.command"
chmod +x "$APP/MacOS/InstaTray" "$APP/Resources/setup.command"

cat > "$APP/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>InstaTray</string>
  <key>CFBundleDisplayName</key><string>InstaTray</string>
  <key>CFBundleIdentifier</key><string>local.instatray</string>
  <key>CFBundleVersion</key><string>1.0</string>
  <key>CFBundleShortVersionString</key><string>1.0</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleExecutable</key><string>InstaTray</string>
  <key>CFBundleIconFile</key><string>InstaTray</string>
  <key>LSArchitecturePriority</key>
  <array><string>arm64</string></array>
  <key>LSUIElement</key><true/>
</dict>
</plist>
EOF

echo "Built $(pwd)/InstaTray.app"

# Windows package, zipped. At the top only "Install InstaTray.cmd" (user asked: obvious what to click, and no
# .ps1 files, which nobody knows how to open); the jar, the .ico and the uninstaller go in files/. Names in English (user asked).
# Each .cmd = windows/header.cmd + its PowerShell script, with CRLF line ends (cmd needs them).
WIN=dist/InstaTray-Windows
rm -rf dist
mkdir -p "$WIN/files"
windows_cmd() { cat windows/header.cmd "$1" | awk '{ sub(/\r$/, ""); printf "%s\r\n", $0 }' > "$2"; }
windows_cmd windows/install.ps1 "$WIN/Install InstaTray.cmd"
windows_cmd windows/uninstall.ps1 "$WIN/files/Uninstall InstaTray.cmd"
cp build/InstaTray.jar "$WIN/files/"
# the back for Windows, cross-built (mingw-w64 from Homebrew links it)
(cd back && "$CARGO" build -q --release -p instatray --target x86_64-pc-windows-gnu)
cp back/target/x86_64-pc-windows-gnu/release/instatray-back.exe "$WIN/files/InstaTray.exe"
"$JAVA" -cp build/classes -Djava.awt.headless=true AeroIcon --ico "$WIN/files/InstaTray.ico"
(cd dist && zip -qr InstaTray-Windows.zip InstaTray-Windows)
echo "Built $(pwd)/dist/InstaTray-Windows.zip"

# Signed with the local "InstaTray Local Signing" certificate when the login keychain has it (self-signed, made once;
# see CLAUDE.md): macOS then keeps the Downloads/Documents permissions across builds, since they are tied to the
# identifier + certificate. Ad-hoc otherwise (every build is a new app to macOS and asks again).
SIGN=$(security find-identity -p codesigning 2>/dev/null | awk '/"InstaTray Local Signing"/ {print $2; exit}')
codesign --force --deep -s "${SIGN:--}" InstaTray.app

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
touch InstaTray.app # refresh Finder icon cache
