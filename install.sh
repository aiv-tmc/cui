#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PREFIX="${CUI_PREFIX:-$HOME/.local}"
if [[ "${1:-}" == "--nixos" ]]; then exec "$ROOT/scripts/install-nixos.sh" "${@:2}"; fi
if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  echo "Usage: ./install.sh [--nixos] [--prefix PATH]"
  echo "Installs the standalone CUI Rust SDK and documentation for the current user."
  exit 0
fi
if [[ "${1:-}" == "--prefix" ]]; then PREFIX="${2:?missing prefix}"; fi
command -v cargo >/dev/null 2>&1 || { echo "Rust/Cargo is required. Install Rust from https://rustup.rs" >&2; exit 1; }
cd "$ROOT"
echo "Refreshing the CUI workspace lockfile..."
cargo generate-lockfile
cargo test --workspace --all-features
DEST="$PREFIX/share/cui"
mkdir -p "$DEST" "$PREFIX/bin" "${XDG_CONFIG_HOME:-$HOME/.config}/environment.d"
rm -rf "$DEST.new"
mkdir -p "$DEST.new"
cp -a Cargo.toml Cargo.lock README.md LICENSE src crates docs examples flake.nix "$DEST.new/"
rm -rf "$DEST"
mv "$DEST.new" "$DEST"
printf 'CUI_SDK_PATH=%s\n' "$DEST" > "${XDG_CONFIG_HOME:-$HOME/.config}/environment.d/60-cui.conf"
cat <<MSG
CUI SDK installed to: $DEST
Environment file: ${XDG_CONFIG_HOME:-$HOME/.config}/environment.d/60-cui.conf
Open a new login session for CUI_SDK_PATH to be imported.
For NixOS use: ./install.sh --nixos
MSG
