#!/usr/bin/env bash
set -euo pipefail

if ! command -v cargo >/dev/null 2>&1; then
  echo "error: cargo is required to build aitail" >&2
  echo "install a Rust toolchain from https://rustup.rs" >&2
  exit 1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INSTALL_DIR="${AITAIL_INSTALL_DIR:-$HOME/.local/bin}"

echo "building aitail release binary..."
cargo build --release --manifest-path "$ROOT/Cargo.toml"

mkdir -p "$INSTALL_DIR"
install -m 0755 "$ROOT/target/release/aitail" "$INSTALL_DIR/aitail"

echo "installed aitail to $INSTALL_DIR/aitail"

case ":$PATH:" in
  *":$INSTALL_DIR:"*) ;;
  *)
    echo "warning: $INSTALL_DIR is not on PATH" >&2
    echo "add this to your shell profile:" >&2
    echo "  export PATH=\"$INSTALL_DIR:\$PATH\"" >&2
    ;;
esac
