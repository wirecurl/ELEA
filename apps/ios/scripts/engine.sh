#!/usr/bin/env bash
# Builds crates/ios for iPhones and the simulator and packs it with its Swift side into the package Engine.
# Needs Xcode. `engine.sh dev` skips the optimisation, which takes most of the time.
set -euo pipefail
cd "$(dirname "$0")/../../.."

profile=${1:-phone}
folder=$profile
features=()
# The tests, which compare drawings with the core, are built with this one.
[ "$profile" = dev ] && folder=debug && features=(--features comparison)
engine=apps/ios/Engine
target=$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
# As in Config/Shared.xcconfig; the C code of the dependencies is built for it.
IPHONEOS_DEPLOYMENT_TARGET=$(sed -n 's/^IPHONEOS_DEPLOYMENT_TARGET = //p' apps/ios/Config/Shared.xcconfig)
export IPHONEOS_DEPLOYMENT_TARGET

rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cargo build --locked --package elea-ios --lib --profile "$profile" \
  ${features[@]+"${features[@]}"} \
  --target aarch64-apple-ios --target aarch64-apple-ios-sim

headers=$target/elea-ios-headers
rm -rf "$headers" "$engine/EleaEngineFFI.xcframework" "$engine/Sources/EleaEngine/Generated"
bindings() {
  cargo run --quiet --locked --package elea-ios --features bindings --bin elea-ios-bindings -- \
    "$target/aarch64-apple-ios/$folder/libelea_ios.a" "$@"
}
bindings "$engine/Sources/EleaEngine/Generated" --swift-sources
bindings "$headers" --headers --modulemap --module-name elea_iosFFI --modulemap-filename module.modulemap

xcodebuild -create-xcframework \
  -library "$target/aarch64-apple-ios/$folder/libelea_ios.a" -headers "$headers" \
  -library "$target/aarch64-apple-ios-sim/$folder/libelea_ios.a" -headers "$headers" \
  -output "$engine/EleaEngineFFI.xcframework"
