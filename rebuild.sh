#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"

cargo clean --release --target-dir target
cargo build --release --workspace --locked --target-dir target
echo "Rebuild complete. See target/release."
