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
for k in brief weekly_review eng_review drafts github_profile career ideas research; do
  curl -s -X PUT -H 'X-POS: 1' -H 'Content-Type: application/json' -d "{\"every.$k\":\"0\"}" "http://127.0.0.1:$1/api/settings" >/dev/null || true
done
wait $PID
