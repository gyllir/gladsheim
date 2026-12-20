#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target/check}"
cargo fmt --all --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo build --locked
cargo test --workspace --locked
python3 tests/pilot.py
python3 tests/pilot_choices.py
python3 tests/pilot_fresh.py
python3 tests/pilot_limits.py
GLADSHEIM_BIN="$CARGO_TARGET_DIR/debug/gladsheim" python3 integrations/mattermost/check.py
python3 scripts/demo.py
python3 tests/successor.py
python3 integrations/mattermost/check-successor.py
