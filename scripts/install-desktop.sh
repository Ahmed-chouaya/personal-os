#!/bin/sh
# Installs the Tauri desktop window for the current user. The daemon stays a systemd user service;
# this only adds ~/.local/bin/personal-os-desktop, an icon and a .desktop entry. No root.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
BIN="$ROOT/src-tauri/target/release/personal-os-desktop"
if [ ! -x "$BIN" ]; then
  echo "Building the desktop app (first run compiles Tauri; a few minutes)…"
  (cd "$ROOT/src-tauri" && cargo build --release)
fi
mkdir -p "$HOME/.local/bin" "$HOME/.local/share/applications" "$HOME/.local/share/icons/hicolor/256x256/apps"
cp "$BIN" "$HOME/.local/bin/personal-os-desktop"
cp "$ROOT/src-tauri/icons/icon.png" "$HOME/.local/share/icons/hicolor/256x256/apps/personal-os.png"
cat > "$HOME/.local/share/applications/personal-os.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Personal OS
Comment=A window over your Personal OS daemon
Exec=$HOME/.local/bin/personal-os-desktop
Icon=personal-os
Terminal=false
Categories=Utility;
StartupWMClass=personal-os-desktop
DESKTOP
command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$HOME/.local/share/applications" >/dev/null 2>&1 || true
echo "Personal OS desktop installed: $HOME/.local/bin/personal-os-desktop"
echo "It shows the running service (127.0.0.1:7878). Start the service with: systemctl --user start posd"
