#!/usr/bin/env bash
# Builds dist/notidesk_<version>_<arch>.deb inside a Debian 13 (trixie) container.
# Usage: packaging/build-deb.sh   (run from the repository root, as root in the container)
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends build-essential pkg-config curl ca-certificates git \
  libgtk-4-dev libadwaita-1-dev libsoup-3.0-dev libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev \
  dpkg-dev >/dev/null
if ! command -v cargo >/dev/null; then
  curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo-deb >/dev/null || cargo install cargo-deb --locked
cargo deb --locked --output dist/
ls -l dist/*.deb
