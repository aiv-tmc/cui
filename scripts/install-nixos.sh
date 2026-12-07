#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
command -v nix >/dev/null 2>&1 || { echo "Nix is required." >&2; exit 1; }
FEATURES='nix-command flakes'
echo "Refreshing CUI lockfile using the flake development shell..."
nix --extra-experimental-features "$FEATURES" develop "${ROOT}#default" --command cargo generate-lockfile --manifest-path "$ROOT/Cargo.toml"
nix --extra-experimental-features "$FEATURES" build "$ROOT#cui-sdk"
cat <<MSG
CUI SDK built successfully.

Add this flake input to your NixOS configuration:
  inputs.cui.url = "path:$ROOT";

Import inputs.cui.nixosModules.default and enable:
  programs.cui.enable = true;

Then apply your normal configuration with nixos-rebuild switch.
The module installs the SDK source/docs and sets CUI_SDK_PATH.
MSG
