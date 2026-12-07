#!/usr/bin/env bash
set -euo pipefail

if ! command -v nix >/dev/null 2>&1; then
  echo "Error: Nix is not installed." >&2
  exit 1
fi

mapfile -t indices < <(nix profile list | awk '/cui-sdk/ {print $1}')
if ((${#indices[@]} == 0)); then
  echo "No cui-sdk entry found in the current user profile."
  exit 0
fi

for index in "${indices[@]}"; do
  nix profile remove "$index"
done
