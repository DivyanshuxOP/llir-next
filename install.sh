#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
INSTALL_DIR="${LLIR_INSTALL_DIR:-$HOME/.local/bin}"
case "${1:-}" in
    ""|--uninstall) ;;
    *) echo "Usage: bash install.sh [--uninstall]" >&2; exit 2 ;;
esac
if (( $# > 1 )); then exit 2; fi
if [[ "$INSTALL_DIR" != /* ]]; then INSTALL_DIR="$PWD/$INSTALL_DIR"; fi
target="$INSTALL_DIR/llirc"
if [ -x "$ROOT_DIR/llirc" ] && [ ! -f "$ROOT_DIR/Cargo.toml" ]; then
    source_binary="$ROOT_DIR/llirc"
else
    source_binary="$ROOT_DIR/target/release/llirc"
    if [[ "${1:-}" != --uninstall ]]; then
        (cd "$ROOT_DIR" && cargo build --locked --release --bin llirc --target-dir target)
    fi
fi

if [[ "${1:-}" == --uninstall ]]; then
    if [[ ! -e "$target" && ! -L "$target" ]]; then exit 0; fi
    if [[ ! -f "$target" || ! -f "$source_binary" ]] || ! cmp -s -- "$source_binary" "$target"; then
        echo "Refusing removal. Use the matching build or archive." >&2
        exit 1
    fi
    rm -- "$target"
    exit 0
fi

mkdir -p -- "$INSTALL_DIR"
# A same-directory rename preserves the installed executable until validation succeeds.
stage="$(mktemp "$INSTALL_DIR/.llirc.XXXXXXXX")"
trap 'rm -f -- "$stage"' EXIT
cp -- "$source_binary" "$stage"
chmod 755 "$stage"
"$stage" --version
mv -fT -- "$stage" "$target"
trap - EXIT
echo "Installed llirc -> $target"
