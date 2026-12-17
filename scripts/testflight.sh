#!/usr/bin/env bash
# Archive Trigon (the native app, scheme TrigonNative) and upload it to App Store Connect for TestFlight.
#   scripts/testflight.sh [BUILD_NUMBER]        archive, export and upload
#   UPLOAD=0 scripts/testflight.sh [BUILD]       archive and export only (an .ipa in build/testflight)
# The build number defaults to the commit count, so every commit uploads a higher one.
# Signing uses the App Store Connect API key in ~/.appstoreconnect (ASC_KEY_ID, ASC_ISSUER_ID in
# an .env there, the key as private_keys/AuthKey_<id>.p8); the key never enters the repository.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

TEAM="${TEAM:-XKA8CGC2AB}"
ENV_FILE="${ASC_ENV:-$HOME/.appstoreconnect/quod.env}"
BUILD="${1:-$(git rev-list --count HEAD)}"
OUT="${OUT:-build/testflight}"
UPLOAD="${UPLOAD:-1}"

# Run before loading signing settings. A filtered or missing corpus must not pass.
echo "Checking STEP import for build $BUILD"
STEP_REPORT=$(cargo test --locked -p trigon-core --test step_conformance -- --nocapture 2>&1) ||
  { result=$?; printf '%s\n' "$STEP_REPORT" >&2; exit "$result"; }
printf '%s\n' "$STEP_REPORT"
grep -q '^STEP: .* files passed both paths' <<<"$STEP_REPORT" ||
  { echo "error: STEP conformance report missing" >&2; exit 1; }

[ -f "$ENV_FILE" ] || { echo "error: no App Store Connect key settings at $ENV_FILE" >&2; exit 1; }
# shellcheck disable=SC1090
set -a; . "$ENV_FILE"; set +a
KEY="$HOME/.appstoreconnect/private_keys/AuthKey_${ASC_KEY_ID}.p8"
[ -f "$KEY" ] || { echo "error: no key file for the key id in $ENV_FILE" >&2; exit 1; }
AUTH=(-allowProvisioningUpdates -authenticationKeyPath "$KEY" -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID")

rm -rf "$OUT"
mkdir -p "$OUT"
printf '%s\n' "$STEP_REPORT" >"$OUT/step-conformance.log"
echo "Archiving build $BUILD"
xcodebuild -project apple/Trigon.xcodeproj -scheme TrigonNative -configuration Release \
  -destination 'generic/platform=iOS' -archivePath "$OUT/Trigon.xcarchive" \
  DEVELOPMENT_TEAM="$TEAM" CURRENT_PROJECT_VERSION="$BUILD" "${AUTH[@]}" archive >"$OUT/archive.log" 2>&1 ||
  { tail -30 "$OUT/archive.log" >&2; exit 1; }

DEST=export
[ "$UPLOAD" = 1 ] && DEST=upload
cat >"$OUT/ExportOptions.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>method</key><string>app-store-connect</string>
  <key>destination</key><string>$DEST</string>
  <key>teamID</key><string>$TEAM</string>
  <key>signingStyle</key><string>automatic</string>
  <key>uploadSymbols</key><true/>
  <key>manageAppVersionAndBuildNumber</key><false/>
</dict>
</plist>
PLIST
echo "Exporting ($DEST)"
xcodebuild -exportArchive -archivePath "$OUT/Trigon.xcarchive" -exportPath "$OUT/export" \
  -exportOptionsPlist "$OUT/ExportOptions.plist" "${AUTH[@]}" >"$OUT/export.log" 2>&1 ||
  { tail -30 "$OUT/export.log" >&2; exit 1; }
grep -E "Upload succeeded|EXPORT SUCCEEDED|Uploaded" "$OUT/export.log" || true
echo "Build $BUILD done"
