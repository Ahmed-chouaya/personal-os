#!/bin/sh
# Build Personal OS and run it as a systemd user service that starts at boot.
set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)

(cd "$ROOT/dashboard" && npm install --silent && npm run build)
(cd "$ROOT/daemon" && cargo build --release)

mkdir -p "$HOME/.config/systemd/user" "$HOME/.local/bin"
ln -sf "$ROOT/daemon/target/release/posd" "$HOME/.local/bin/posd"

# Studio agents run node (Remotion, the motion kit); a version-manager install isn't on the default PATH.
NODE_DIR=$(dirname "$(command -v node 2>/dev/null || echo /usr/bin/node)")

cat > "$HOME/.config/systemd/user/posd.service" <<EOF
[Unit]
Description=Personal OS daemon
After=network-online.target

[Service]
ExecStart=$ROOT/daemon/target/release/posd serve
Environment=PATH=%h/.local/bin:$NODE_DIR:/usr/local/bin:/usr/bin:/bin
# The data folder, DB and backups are private to the author (the DB holds private context).
UMask=0077
Environment=POS_DASHBOARD=$ROOT/dashboard/dist
Restart=on-failure
RestartSec=10
# A refused database (a newer build's) exits 78; do not loop over it.
RestartPreventExitStatus=78
# Stopping the service kills every agent process it started.
KillMode=control-group
# A runaway studio render can't take the whole machine down (the render itself is killed first).
MemoryMax=75%

[Install]
WantedBy=default.target
EOF

# Linger lets the user service start at boot without logging in.
loginctl enable-linger "$USER" || echo "warning: could not enable linger; the daemon will start at login instead"
# Studio runs on OpenCode inside a daemon-built sandbox (spec v4.6); fail early and clearly if the tools are missing.
for tool in bwrap socat; do
  command -v "$tool" >/dev/null || echo "warning: $tool is not installed; studio jobs on OpenCode models will fail until it is"
done
systemctl --user daemon-reload
systemctl --user enable --now posd.service
systemctl --user restart posd.service
echo "Personal OS running: http://127.0.0.1:7878"
