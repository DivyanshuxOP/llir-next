#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
INSTALL_DIR="${LLIR_INSTALL_DIR:-$HOME/.local/bin}"
mkdir -p "$INSTALL_DIR"

if [ -x "$ROOT_DIR/llirc" ] && [ ! -f "$ROOT_DIR/Cargo.toml" ]; then
    cp -f "$ROOT_DIR/llirc" "$INSTALL_DIR/llirc"
    chmod +x "$INSTALL_DIR/llirc"
else
    cd "$ROOT_DIR"
    cargo build --release --bin llirc
    ln -sf "$ROOT_DIR/target/release/llirc" "$INSTALL_DIR/llirc"
fi

echo "Installed llirc -> $INSTALL_DIR/llirc"
"$INSTALL_DIR/llirc" --version
