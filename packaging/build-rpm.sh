#!/usr/bin/env bash
# Builds dist/notidesk-<version>-1.<arch>.rpm inside a Fedora container.
# Usage: packaging/build-rpm.sh   (run from the repository root, as root in the container)
set -euo pipefail
dnf install -y -q gcc git rpm-build gtk4-devel libadwaita-devel libsoup3-devel \
  gstreamer1-devel gstreamer1-plugins-base-devel >/dev/null
if ! command -v cargo >/dev/null; then
  curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
fi
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo-generate-rpm >/dev/null || cargo install cargo-generate-rpm --locked
cargo build --release --locked
mkdir -p dist
cargo generate-rpm --output dist/
ls -l dist/*.rpm
