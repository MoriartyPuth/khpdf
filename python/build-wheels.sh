#!/usr/bin/env bash
# Builds the khmerpdf wheels (macOS universal2, Linux x86_64 and aarch64) and the source
# package into dist/. Run on macOS with: pip install maturin ziglang twine
#   rustup target add x86_64-apple-darwin x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu
# Windows wheels need a Windows machine (or CI); the source package covers Windows users
# who have Rust installed.
set -euo pipefail
cd "$(dirname "$0")"
rm -rf ../dist
maturin build --release --target universal2-apple-darwin --out ../dist
for target in x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu; do
  maturin build --release --zig --compatibility manylinux2014 --target "$target" --out ../dist
done
maturin sdist --out ../dist
twine check ../dist/*
echo "Ready to upload: twine upload dist/*"
