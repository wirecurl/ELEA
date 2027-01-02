#!/usr/bin/env bash
# Builds or tests the app: `xcode.sh build`, `xcode.sh test [xcodebuild options]`.
# IOS_SIMULATOR names the simulator to test on.
set -euo pipefail
cd "$(dirname "$0")/.."

# The Command Line Tools have an `xcodebuild` too, which only says that Xcode is missing.
if ! xcodebuild -version >/dev/null 2>&1; then
  echo "Skipped: the iOS app needs Xcode 27, which is not installed or not selected (xcode-select -p)."
  exit 0
fi

action=${1:-}
case $action in
  build) destination="generic/platform=iOS Simulator" ;;
  test) destination="platform=iOS Simulator,name=${IOS_SIMULATOR:-iPhone 18 Pro}" ;;
  *)
    echo "usage: $0 build|test [xcodebuild options]" >&2
    exit 2
    ;;
esac
shift

# Quick when nothing in Rust has changed; with an old library it would be another app that is tested.
scripts/engine.sh dev
swift format lint --strict --parallel --recursive Elea Shared Uploads EleaTests EleaUITests Engine/Package.swift
# The library in Rust is built for no Intel Macs.
exec xcodebuild "$action" -quiet -project Elea.xcodeproj -scheme Elea \
  -destination "$destination" -derivedDataPath build/DerivedData ARCHS=arm64 "$@"
