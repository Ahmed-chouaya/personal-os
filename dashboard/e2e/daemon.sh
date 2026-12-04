#!/bin/sh
# Starts an isolated test daemon on the port e2e picked: fresh data folder, fake claude and composio.
# Nothing here touches the real data folder, accounts or Claude quota.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
DATA=$(mktemp -d "${TMPDIR:-/tmp}/posd-e2e.XXXXXX")
# Projects live beside the data folder, never inside it (the daemon refuses that).
REPOS=$(mktemp -d "${TMPDIR:-/tmp}/posd-projects.XXXXXX")
trap 'rm -rf "$DATA" "$REPOS"' EXIT INT TERM
export POS_E2E=1 POS_SANDBOX=off POS_CANARY=off POS_PROJECTS_ROOT="$REPOS" POS_CACHE_DIR="$DATA/cache" POS_MIN_FREE_GB=0 POS_SCHEDULER=off POS_OPENCODE="$HERE/fakes/opencode" POS_DATA_DIR="$DATA" POS_PORT="$1" POS_CLAUDE="$HERE/fakes/claude" POS_COMPOSIO="$HERE/fakes/composio" POS_CURL="$HERE/fakes/curl" POS_FFPROBE="$HERE/fakes/ffprobe" POS_DASHBOARD="$ROOT/dashboard/dist"
# No background work during tests: every schedule off.
mkdir -p "$DATA" "$POS_PROJECTS_ROOT/hello"
# A project a test can register: a real repo with one commit.
git -C "$POS_PROJECTS_ROOT/hello" init -q -b main
printf '# Hello\n\nA demo project.\n' > "$POS_PROJECTS_ROOT/hello/README.md"
git -C "$POS_PROJECTS_ROOT/hello" add README.md
git -C "$POS_PROJECTS_ROOT/hello" -c user.email=e2e@test -c user.name=e2e commit -qm first
# A skill folder a test can import (outside the daemon's data folder).
mkdir -p "$POS_PROJECTS_ROOT/import-skill"
printf '%s\n' '---' 'name: Imported skill' 'description: Made for the e2e test' '---' '' 'Follow the steps.' > "$POS_PROJECTS_ROOT/import-skill/SKILL.md"
"$ROOT/daemon/target/debug/posd" serve &
PID=$!
sleep 1
# The per-install API token lives in the served page; every request below carries it.
TOKEN=$(curl -s "http://127.0.0.1:$1/" | sed -n 's/.*name="pos-token" content="\([^"]*\)".*/\1/p')
# The projects folder the daemon may read.
curl -s -X PUT -H "X-POS: $TOKEN" -H 'Content-Type: application/json' -d "{\"projects_root\":\"$POS_PROJECTS_ROOT\"}" "http://127.0.0.1:$1/api/settings" >/dev/null || true
# Autopilots own the schedule now; keep every one of them off during tests.
for id in $(curl -s -H "X-POS: $TOKEN" "http://127.0.0.1:$1/api/autopilots" | python3 -c "import json,sys; print(' '.join(str(a['id']) for a in json.load(sys.stdin)))"); do
  curl -s -X PUT -H "X-POS: $TOKEN" -H 'Content-Type: application/json' -d '{"enabled":false}' "http://127.0.0.1:$1/api/autopilots/$id" >/dev/null || true
done
wait $PID
