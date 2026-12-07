#!/usr/bin/env bash
# Verifies the whole workspace builds, tests and lints cleanly.
set -euo pipefail
cd "$(dirname "$0")/.."

cargo fmt --all --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
