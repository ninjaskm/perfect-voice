#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
command -v cargo >/dev/null || { echo "cargo not found. Install Rust from https://rustup.rs/" >&2; exit 1; }
./scripts/verify.sh
cargo build --release
version="$(tr -d '[:space:]' < VERSION)"
exe="$root/target/release/perfect-voice"
[ -f "$exe" ] || exe="$root/target/release/perfect-voice.exe"
[ -f "$exe" ] || { echo "release exe not found" >&2; exit 1; }
echo "artifact: $exe"
echo "version: $version"
sha256sum "$exe" 2>/dev/null || shasum -a 256 "$exe"
echo "PERFECT_VOICE_BUILD_OK $version"
