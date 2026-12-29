#!/usr/bin/env bash
# Roll this checkout out to the Gladsheim installation on this host:
# build, wait until the engine is idle, back up, install, restart, verify.
# Test the new engine on a copy before it can start approved turns.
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
BRIDGE=gladsheim-mattermost.service
ENGINE=gladsheim-engine.service
WAIT=${GLADSHEIM_ROLLOUT_WAIT:-900}
cd "$ROOT"
COMMIT=$(git rev-parse HEAD)
git diff --quiet "$COMMIT" || { echo "rollout: uncommitted changes, commit first" >&2; exit 1; }
REV=$(git rev-parse --short=7 "$COMMIT")
if [ "${1:-}" = --detach ]; then
    exec systemd-run --user --collect --unit "gladsheim-rollout-$REV-$(date +%H%M%S)" \
        --setenv=PATH="$PATH" --setenv=GLADSHEIM_LIB="$LIB" --setenv=GLADSHEIM_DATA="$DATA" \
        --working-directory="$ROOT" "$ROOT/scripts/rollout.sh"
fi
OUT=$HOME/.local/state/gladsheim-rollouts/$REV-$(date +%Y%m%dT%H%M%S)
export GLADSHEIM_HOME=$DATA/home

# A Nix build needs its store paths. The link in $OUT below protects them from
# garbage collection for as long as this rollout's backup is kept.
STORE=
if command -v nix >/dev/null; then
    STORE=$(nix --extra-experimental-features "nix-command flakes" build --no-link \
        --print-out-paths "git+file://$ROOT?rev=$COMMIT")
    NEW=$STORE/bin/gladsheim
else
    cargo build --release --locked
    NEW=$ROOT/target/release/gladsheim
fi
"$NEW" --version | grep -q "$REV" || { echo "rollout: binary is not $REV" >&2; exit 1; }

active=()
for unit in "$ENGINE" "$BRIDGE"; do
    if systemctl --user is-active -q "$unit"; then
        active+=("$unit")
    fi
done
previous=
restore() {
    if [[ -n $previous && -d $previous ]]; then
        # A signal can arrive just after the new directory was installed.
        [[ ! -e $LIB ]] || return 0
        mv "$previous" "$LIB"
    fi
    if (( ${#active[@]} )); then
        systemctl --user start "${active[@]}"
    fi
}
trap restore EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# The engine refuses to shut down while an answer is being written.
systemctl --user stop "$BRIDGE"
end=$((SECONDS + WAIT))
until "$LIB/gladsheim" shutdown >/dev/null 2>&1 || ! systemctl --user is-active -q "$ENGINE"; do
    if [ $SECONDS -ge $end ]; then
        echo "rollout: engine still busy after ${WAIT}s, nothing changed" >&2
        exit 1
    fi
    sleep 5
done
systemctl --user stop "$ENGINE"

umask 077
mkdir -p "$OUT"
[ -z "$STORE" ] || nix-store --realise "$STORE" --add-root "$OUT/program" >/dev/null
mkdir "$OUT/before"
cp -a "$LIB" "$OUT/before/lib"
python3 -I - "$DATA" "$OUT/before" <<'PY'
from contextlib import ExitStack, closing
from pathlib import Path
import sqlite3
import sys

data, before = map(Path, sys.argv[1:])
with ExitStack() as locks:
    # Keep both databases locked until both copies pass the check.
    sources = {}
    for path in (data / "home/state.sqlite3", data / "bridge.db"):
        uri = path.resolve().as_uri() + "?mode=rw"
        db = locks.enter_context(closing(sqlite3.connect(uri, uri=True)))
        db.execute("PRAGMA locking_mode=EXCLUSIVE")
        db.execute("BEGIN EXCLUSIVE")
        db.commit()
        sources[path.name] = db
    for name, db in sources.items():
        with closing(sqlite3.connect(before / name)) as copy:
            db.backup(copy)
            if copy.execute("PRAGMA integrity_check").fetchall() != [("ok",)]:
                raise SystemExit(f"rollout: {name} backup failed its integrity check")
PY

# The service can start approved work before its socket opens.
# Rehearse the migration without native work and leave the backup intact.
python3 -I - "$NEW" "$OUT/before/state.sqlite3" <<'PY'
from contextlib import closing
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import time

binary, backup = sys.argv[1:]
with tempfile.TemporaryDirectory(prefix="glad-") as home:
    state = Path(home) / "state.sqlite3"
    shutil.copyfile(backup, state)
    env = dict(os.environ, GLADSHEIM_HOME=home, GLADSHEIM_WORK=home + "/work")
    engine = subprocess.Popen([binary, "engine"], env=env)
    try:
        for _ in range(100):
            if engine.poll() is not None:
                raise SystemExit("rollout: test engine exited")
            if subprocess.run([binary, "--json", "list"], env=env, timeout=15,
                              stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
                break
            time.sleep(.1)
        else:
            raise SystemExit("rollout: test engine did not open the rooms")
        # The list command shows only the latest 50 rooms.
        with closing(sqlite3.connect(state)) as db:
            rooms = db.execute("SELECT id FROM reviews").fetchall()
        for (room,) in rooms:
            subprocess.run([binary, "--json", "show", room], env=env, timeout=30,
                           stdout=subprocess.DEVNULL, check=True)
        subprocess.run([binary, "shutdown"], env=env, timeout=15, check=True)
        if engine.wait(timeout=10):
            raise SystemExit("rollout: test engine failed to stop")
    finally:
        if engine.poll() is None:
            engine.kill()
            engine.wait()
PY

NEXT=$(mktemp -d "$LIB.next.XXXXXX")
install -m 755 "$NEW" "$NEXT/gladsheim"
git ls-tree -z --name-only "$COMMIT:integrations/mattermost" |
    while IFS= read -r -d '' file; do
        [[ $file == *.py || $file == [a-z][a-z].json ]] || continue
        git cat-file blob "$COMMIT:integrations/mattermost/$file" > "$NEXT/$file"
        chmod 644 "$NEXT/$file"
    done
previous=$NEXT.before
mv "$LIB" "$previous"
mv "$NEXT" "$LIB"
trap - EXIT INT TERM
rm -rf "$previous"

start_engine() {
    systemctl --user start "$ENGINE" || return 1
    for _ in {1..20}; do
        "$LIB/gladsheim" --json list >/dev/null 2>&1 && break
        sleep 0.5
    done
    sleep 5
    systemctl --user is-active -q "$ENGINE" && "$LIB/gladsheim" --json list >/dev/null
}

if ! start_engine; then
    echo "rollout: engine check failed. Kept the new programs and both databases." >&2
    echo "Check journalctl --user -u $ENGINE and verify deliveries." >&2
    echo "Fix the cause and start $ENGINE. Check gladsheim list before starting $BRIDGE." >&2
    echo "Do not restore $OUT/before." >&2
    exit 1
fi

# The bridge replaces the catalog after checking the private channel.
# The new file can get the old inode number, so compare the time too.
catalog=$GLADSHEIM_HOME/mattermost.json
previous=
if [[ -f $catalog ]]; then
    previous=$(stat -c '%i %y' "$catalog")
fi
start_bridge() {
    local current
    systemctl --user start "$BRIDGE" || return 1
    for _ in {1..30}; do
        if [[ -f $catalog ]] && current=$(stat -c '%i %y' "$catalog") && [[ $current != "$previous" ]]; then
            sleep 5
            systemctl --user is-active -q "$BRIDGE" || return 1
            systemctl --user is-active -q "$ENGINE" || return 1
            "$LIB/gladsheim" --json list >/dev/null || return 1
            return
        fi
        sleep 0.5
    done
    return 1
}

# Starting the bridge can publish messages. Keep all delivery records.
if ! start_bridge; then
    systemctl --user stop "$BRIDGE" || echo "rollout: stop $BRIDGE manually" >&2
    echo "rollout: bridge check failed. Kept the new programs and both databases." >&2
    echo "Check journalctl --user -u $BRIDGE -u $ENGINE and verify deliveries." >&2
    echo "Fix the cause, then run systemctl --user start $BRIDGE. Do not restore $OUT/before." >&2
    exit 1
fi
# Keep the newest five backups. Only touch directories named like $OUT.
(
    cd "${OUT%/*}"
    find . -mindepth 1 -maxdepth 1 -type d -regextype posix-extended \
        -regex '\./[0-9a-f]{7,40}-[0-9]{8}T[0-9]{6}' -printf '%f\n' |
        sort -t- -k2 | head -n -5 | xargs -r rm -rf --
) || echo "rollout: could not remove old backups in ${OUT%/*}" >&2
echo "rollout: $("$LIB/gladsheim" --version) is live, previous state in $OUT/before"
