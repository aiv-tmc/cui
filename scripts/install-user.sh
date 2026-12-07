#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"

if ! command -v nix >/dev/null 2>&1; then
  echo "Error: Nix is not installed. Enable the Nix package manager first." >&2
  exit 1
fi

exec nix --extra-experimental-features 'nix-command flakes' profile install "$ROOT#cui-sdk"
