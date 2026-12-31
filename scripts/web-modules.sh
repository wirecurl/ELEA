#!/usr/bin/env sh
# Builds the modules of crates/web, each with nothing but what it is for, into the folders of that in the one given.
set -eu

lib=$1
# Every browser the app is built for has it, and noise takes half as long to be taken out.
export RUSTFLAGS='-C target-feature=+simd128'
for feature in detail level relight retouch; do
  cargo build --locked --package elea-web --profile web --target wasm32-unknown-unknown \
    --no-default-features --features "$feature"
  mkdir -p "$lib/$feature"
  cp target/wasm32-unknown-unknown/web/elea_web.wasm "$lib/$feature/"
done
