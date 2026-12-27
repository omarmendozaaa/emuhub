#!/bin/sh
# Compila el servidor a WebAssembly. Lo llama wrangler, también al desplegar
# con el botón: allí no hay Rust, así que se instala primero.
set -e
PATH="${CARGO_HOME:-$HOME/.cargo}/bin:$PATH"
if ! command -v cargo >/dev/null; then
	curl --proto '=https' -sSf https://static.rust-lang.org/rustup/rustup-init.sh | sh -s -- -y --profile minimal
fi
if command -v rustup >/dev/null; then
	rustup target add wasm32-unknown-unknown
fi
worker-build --version 2>/dev/null | grep -q '0\.10\.' || cargo install --locked worker-build --version '^0.10'
worker-build --release
