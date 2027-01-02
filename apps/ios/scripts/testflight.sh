#!/usr/bin/env bash
# Brings the app to TestFlight in steps, so that what was checked is what is sent:
#   testflight.sh archive   builds the app and signs it with no one's name; needs no key
#   testflight.sh export    signs the archive for TestFlight and has Apple validate it; delivers nothing
#   testflight.sh upload    sends the app of the last export; internal testers get it at once
# `export` and `upload` take the App Store Connect key from the environment, see "TestFlight" in the README.
set -euo pipefail
cd "$(dirname "$0")/.."

out=$PWD/build/TestFlight
archive=$out/Elea.xcarchive
ipa=$out/Elea.ipa

setting() { xcodebuild -project Elea.xcodeproj -target Elea -configuration Release -showBuildSettings 2>/dev/null | sed -n "s/^ *$1 = //p"; }

# The commit of what is there, and nothing when something differs from it.
commit() { [ -n "$(git -C ../.. status --porcelain)" ] || git rev-parse HEAD; }

logged() {
  local log=$out/$1.log
  shift
  "$@" >"$log" 2>&1 || {
    grep -E "error:|FAILED" "$log" | head -40 >&2 || true
    echo "failed, see $log" >&2
    exit 1
  }
}

need_key() {
  : "${ASC_KEY_ID:?is not set: the id of the App Store Connect key}"
  : "${ASC_ISSUER_ID:?is not set: the issuer of the App Store Connect key}"
  : "${ASC_KEY_PATH:?is not set: the file AuthKey_<id>.p8}"
}

# altool looks for the key by its id in this directory.
apple() {
  API_PRIVATE_KEYS_DIR=$(dirname "$ASC_KEY_PATH") xcrun altool "$@" --api-key "$ASC_KEY_ID" --api-issuer "$ASC_ISSUER_ID"
}

groups_of() { codesign -d --entitlements - --xml "$1" 2>/dev/null | plutil -extract keychain-access-groups.0 raw - 2>/dev/null; }

# The crates in the app that say of themselves that they are cryptography.
encryption() {
  LC_ALL=C comm -12 \
    <(cargo metadata --locked --format-version 1 |
      jq -r '.packages[] | select(.categories + .keywords | index("cryptography")) | .name' | LC_ALL=C sort -u) \
    <(cargo tree --locked --package elea-ios --target aarch64-apple-ios --edges normal --prefix none |
      cut -d ' ' -f 1 | LC_ALL=C sort -u)
}

archive() {
  local team number app group
  team=$(setting DEVELOPMENT_TEAM)
  : "${team:?is missing: DEVELOPMENT_TEAM in Config/Local.xcconfig}"
  if ! diff Config/encryption.txt <(encryption) >&2; then
    echo "the encryption in the app is not what was stated to Apple, see \"TestFlight\" in the README" >&2
    exit 1
  fi
  # Apple takes each number once and only a higher one than the last: the minute in UTC is both.
  number=$(date -u +%Y%m%d%H%M)
  rm -rf "$out"
  mkdir -p "$out"
  commit >"$out/commit"

  logged engine scripts/engine.sh phone
  # Unsigned: a development key is in the login keychain, which is locked over SSH.
  logged archive xcodebuild archive -project Elea.xcodeproj -scheme Elea -configuration Release \
    -destination "generic/platform=iOS" -derivedDataPath build/TestFlightData -archivePath "$archive" \
    CODE_SIGNING_ALLOWED=NO CURRENT_PROJECT_VERSION="$number"

  # The export keeps the entitlements it finds and adds none. Without that group the extension does not find who is signed
  # in, and the backup stands still while the app is closed.
  app=$archive/Products/Applications/Elea.app
  group=$team.$(setting PRODUCT_BUNDLE_IDENTIFIER)
  cp Config/Uploads.entitlements "$out/Uploads.entitlements"
  plutil -replace keychain-access-groups -json "[\"$group\"]" "$out/Uploads.entitlements"
  codesign --force --sign - --entitlements "$out/Uploads.entitlements" "$app/Extensions/EleaUploads.appex"
  codesign --force --sign - "$app"
  echo "archived build $number"
}

export_() {
  need_key
  local team app
  team=$(setting DEVELOPMENT_TEAM)
  rm -rf "$out/ready" "$out/app" "$ipa"
  cat >"$out/ExportOptions.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>method</key>
	<string>app-store-connect</string>
	<key>destination</key>
	<string>export</string>
	<key>teamID</key>
	<string>$team</string>
	<key>signingStyle</key>
	<string>automatic</string>
	<key>manageAppVersionAndBuildNumber</key>
	<false/>
	<key>testFlightInternalTestingOnly</key>
	<true/>
</dict>
</plist>
PLIST
  logged export xcodebuild -exportArchive -archivePath "$archive" -exportOptionsPlist "$out/ExportOptions.plist" \
    -exportPath "$out" -allowProvisioningUpdates -authenticationKeyPath "$ASC_KEY_PATH" \
    -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID"

  ditto -x -k "$ipa" "$out/app"
  app=$out/app/Payload/Elea.app
  if [ "$(groups_of "$app/Extensions/EleaUploads.appex")" != "$team.$(setting PRODUCT_BUNDLE_IDENTIFIER)" ]; then
    echo "the extension has lost the keychain group of the app" >&2
    exit 1
  fi
  apple --validate-app "$ipa"
  touch "$out/ready"
  [ -s "$out/commit" ] || echo "a trial with changes that are not committed, upload will refuse it"
  echo "ready: $ipa"
}

upload() {
  need_key
  if [ ! -f "$out/ready" ] || [ ! -s "$out/commit" ] || [ "$(cat "$out/commit")" != "$(commit)" ]; then
    echo "there is no validated build of this commit: run archive and export first" >&2
    exit 1
  fi
  apple --upload-app -f "$ipa"
}

case ${1:-} in
  archive | upload) "$1" ;;
  export) export_ ;;
  *)
    sed -n '2,6p' "$0" >&2
    exit 2
    ;;
esac
