#!/usr/bin/env bash
set -euo pipefail

# Resolve examples and output paths relative to this project.
cd -- "$(dirname -- "$0")"
gui=target/release/yacs-gui
if [[ ! -x "$gui" ]]; then
    if ! command -v cargo >/dev/null 2>&1; then
        echo "Install Rust and Cargo to build YetAnotherCircuitSim." >&2
        exit 1
    fi
    cargo build --release --locked -p yacs-gui --target-dir target
fi

if (( $# == 0 )); then
    set -- examples/counter/simulation.json
fi
exec "$gui" "$@"
