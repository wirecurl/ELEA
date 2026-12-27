#!/usr/bin/env sh
# Builds the modules of crates/web, each with nothing but what it is for, into the folders of that in the one given.
set -eu

lib=$1
for feature in level retouch; do
  cargo build --locked --package elea-web --profile web --target wasm32-unknown-unknown \
    --no-default-features --features "$feature"
  mkdir -p "$lib/$feature"
  cp target/wasm32-unknown-unknown/web/elea_web.wasm "$lib/$feature/"
done
