#!/usr/bin/env bash
# Build a release binary and install Notidesk for the current user (no Flatpak).
# Usage: tools/install-local.sh [PREFIX]   (default PREFIX: ~/.local)
set -euo pipefail
cd "$(dirname "$0")/.."
PREFIX="${1:-$HOME/.local}"
ID=io.github.onatakduman.Notidesk
cargo build --release --locked
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/notidesk" -t "$PREFIX/bin"
install -Dm644 "data/$ID.desktop" -t "$PREFIX/share/applications"
install -Dm644 "data/$ID.metainfo.xml" -t "$PREFIX/share/metainfo"
for s in 64 128 256 512; do
  install -Dm644 "data/icons/hicolor/${s}x${s}/apps/$ID.png" -t "$PREFIX/share/icons/hicolor/${s}x${s}/apps"
done
gtk-update-icon-cache -qtf "$PREFIX/share/icons/hicolor" 2>/dev/null || true
update-desktop-database -q "$PREFIX/share/applications" 2>/dev/null || true
echo "Installed to $PREFIX. Make sure $PREFIX/bin is on your PATH."
