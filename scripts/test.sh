#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
command -v cargo >/dev/null || { echo "cargo not found. Install Rust from https://rustup.rs/" >&2; exit 1; }
cargo test
echo "PERFECT_VOICE_TEST_OK"
