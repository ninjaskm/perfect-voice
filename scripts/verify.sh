#!/usr/bin/env bash
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

version="$(tr -d '[:space:]' < VERSION)"
if ! [[ "$version" =~ ^([0-9]+)\.([0-9]{3})$ ]]; then
  echo "verify: VERSION '$version' must look like 0.001" >&2; exit 1
fi
cargo_version="${BASH_REMATCH[1]}.0.$((10#${BASH_REMATCH[2]}))"

grep -Fq "version = \"$cargo_version\"" Cargo.toml || { echo "verify: Cargo.toml version is not $cargo_version" >&2; exit 1; }
grep -Fq "$version" README.md || { echo "verify: README.md does not mention $version" >&2; exit 1; }
grep -Fq "$version" CHANGELOG.md || { echo "verify: CHANGELOG.md does not mention $version" >&2; exit 1; }
grep -Fq "MIT License" LICENSE || { echo "verify: LICENSE is not MIT" >&2; exit 1; }

for file in README.md CONTEXTO.md PENDENCIAS.md CHANGELOG.md AGENTS.md Comandos.md LICENSE Cargo.toml build.rs src/lib.rs src/main.rs; do
  [ -f "$file" ] || { echo "verify: missing $file" >&2; exit 1; }
done

if [ -d .git ]; then
  if git ls-files | grep -E '(^|/)\.env|keystore|\.jks' >/dev/null; then
    echo "verify: forbidden tracked file" >&2; exit 1
  fi
fi

echo "PERFECT_VOICE_VERIFY_OK $version"
