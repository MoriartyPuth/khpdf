#!/usr/bin/env bash
# Builds the browser demo into web/www (serve that folder statically).
# Needs: rustup target add wasm32-unknown-unknown
#        cargo install wasm-bindgen-cli --version <same as wasm-bindgen in Cargo.lock>
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build -p khpdf-web --release --target wasm32-unknown-unknown
wasm-bindgen --target web --no-typescript --out-dir web/www/pkg \
  target/wasm32-unknown-unknown/release/khpdf_web.wasm
echo "Built web/www. Try: python3 -m http.server -d web/www 8080"
