#!/usr/bin/env bash
# Roll this checkout out to the Gladsheim installation on this host:
# build, wait until the engine is idle, back up, install, restart, verify.
# A failed start restores the previous programs and data.
#
#   scripts/rollout.sh            run now, in this terminal
#   scripts/rollout.sh --detach   run as a transient user unit, so a turn
#                                 inside the engine can ask for it and end
#
# ponytail: one host, one installation, systemd user units. A second layout
# gets its own variables below, not a framework.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
LIB=${GLADSHEIM_LIB:-$HOME/.local/lib/gladsheim-mattermost}
DATA=${GLADSHEIM_DATA:-$HOME/.local/share/gladsheim-mattermost}
UNITS=(gladsheim-mattermost.service gladsheim-engine.service)
WAIT=${GLADSHEIM_ROLLOUT_WAIT:-900}
cd "$ROOT"
git diff --quiet HEAD || { echo "rollout: uncommitted changes, commit first" >&2; exit 1; }
REV=$(git rev-parse --short HEAD)
if [ "${1:-}" = --detach ]; then
    exec systemd-run --user --collect --unit "gladsheim-rollout-$REV-$(date +%H%M%S)" \
        --setenv=PATH="$PATH" --setenv=GLADSHEIM_LIB="$LIB" --setenv=GLADSHEIM_DATA="$DATA" \
        --working-directory="$ROOT" "$ROOT/scripts/rollout.sh"
fi
OUT=$HOME/.local/state/gladsheim-rollouts/$REV-$(date +%Y%m%dT%H%M%S)
export GLADSHEIM_HOME=$DATA/home

build=(cargo build --release --locked)
command -v cc >/dev/null || build=(nix shell nixpkgs#gcc -c "${build[@]}")
"${build[@]}"
NEW=$ROOT/target/release/gladsheim
"$NEW" --version | grep -q "$REV" || { echo "rollout: binary is not $REV" >&2; exit 1; }

# The engine refuses to shut down while an answer is being written.
systemctl --user stop gladsheim-mattermost.service
end=$((SECONDS + WAIT))
until "$LIB/gladsheim" shutdown >/dev/null 2>&1 || ! systemctl --user is-active -q gladsheim-engine.service; do
    if [ $SECONDS -ge $end ]; then
        systemctl --user start gladsheim-mattermost.service
        echo "rollout: engine still busy after ${WAIT}s, nothing changed" >&2
        exit 1
    fi
    sleep 5
done
systemctl --user stop gladsheim-engine.service

umask 077
mkdir -p "$OUT/before"
cp -a "$LIB" "$OUT/before/lib"
cp -a "$DATA/home/state.sqlite3" "$DATA/bridge.db" "$OUT/before/"
NEXT=$(mktemp -d "$LIB.next.XXXXXX")
install -m 755 "$NEW" "$NEXT/gladsheim"
install -m 644 integrations/mattermost/*.py "$NEXT/"
rm -rf "$LIB"
mv "$NEXT" "$LIB"

start() {
    systemctl --user start "${UNITS[@]}"
    for _ in $(seq 20); do
        "$LIB/gladsheim" --json list >/dev/null 2>&1 && break
        sleep 0.5
    done
    sleep 5
    "$LIB/gladsheim" --json list >/dev/null && systemctl --user is-active -q "${UNITS[@]}"
}
if start; then
    echo "rollout: $("$LIB/gladsheim" --version) is live, previous state in $OUT/before"
else
    echo "rollout: start failed, restoring the previous state" >&2
    systemctl --user stop "${UNITS[@]}" || true
    rm -rf "$LIB"
    cp -a "$OUT/before/lib" "$LIB"
    cp -a "$OUT/before/state.sqlite3" "$DATA/home/state.sqlite3"
    cp -a "$OUT/before/bridge.db" "$DATA/bridge.db"
    systemctl --user start "${UNITS[@]}"
    exit 1
fi
