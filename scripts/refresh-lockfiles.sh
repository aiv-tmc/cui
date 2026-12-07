#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
command -v cargo >/dev/null || { echo "Rust/Cargo is required" >&2; exit 1; }

cargo generate-lockfile --manifest-path "$ROOT/Cargo.toml"
cargo generate-lockfile --manifest-path "$ROOT/crates/cui-render-wgpu/Cargo.toml"
echo "CUI workspace and standalone WGPU backend lockfiles refreshed."
