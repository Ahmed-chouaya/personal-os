#!/bin/sh
# Starts an isolated test daemon on the port e2e picked: fresh data folder, fake claude and composio.
# Nothing here touches the real data folder, accounts or Claude quota.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
DATA=$(mktemp -d "${TMPDIR:-/tmp}/posd-e2e.XXXXXX")
trap 'rm -rf "$DATA"' EXIT INT TERM
export POS_E2E=1 POS_SANDBOX=off POS_CACHE_DIR="$DATA/cache" POS_MIN_FREE_GB=0 POS_SCHEDULER=off POS_OPENCODE="$HERE/fakes/opencode" POS_DATA_DIR="$DATA" POS_PORT="$1" POS_CLAUDE="$HERE/fakes/claude" POS_COMPOSIO="$HERE/fakes/composio" POS_CURL="$HERE/fakes/curl" POS_FFPROBE="$HERE/fakes/ffprobe" POS_DASHBOARD="$ROOT/dashboard/dist"
# No background work during tests: every schedule off.
mkdir -p "$DATA"
"$ROOT/daemon/target/debug/posd" serve &
PID=$!
sleep 1
# Autopilots own the schedule now; keep every one of them off during tests.
for id in $(curl -s -H 'X-POS: 1' "http://127.0.0.1:$1/api/autopilots" | python3 -c "import json,sys; print(' '.join(str(a['id']) for a in json.load(sys.stdin)))"); do
  curl -s -X PUT -H 'X-POS: 1' -H 'Content-Type: application/json' -d '{"enabled":false}' "http://127.0.0.1:$1/api/autopilots/$id" >/dev/null || true
done
wait $PID
