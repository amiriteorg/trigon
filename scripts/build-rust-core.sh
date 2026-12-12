#!/usr/bin/env bash
# Build Trigon's engine (crates/trigon-core) as the static library the native app links, for
# the platform Xcode is building (apple/project.yml runs it before compiling).
#   PLATFORM_NAME=macosx CONFIGURATION=Release scripts/build-rust-core.sh
set -euo pipefail
case "${PLATFORM_NAME:-macosx}" in
  iphonesimulator) TARGET=aarch64-apple-ios-sim ;;
  iphoneos) TARGET=aarch64-apple-ios ;;
  macosx) TARGET=aarch64-apple-darwin ;;
  *) echo "error: Trigon's engine has no build for ${PLATFORM_NAME}" >&2; exit 1 ;;
esac
PROFILE=()
[ "${CONFIGURATION:-Debug}" = Release ] && PROFILE=(--release)
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "${BASH_SOURCE[0]}")/.."
if [ "$TARGET" = aarch64-apple-darwin ]; then
  # Building for this Mac: Xcode's macOS SDK is the one its C dependencies need.
  cargo build --locked -p trigon-core --lib --target "$TARGET" "${PROFILE[@]}"
else
  # Xcode points SDKROOT at the iPad SDK; build scripts compiled for this Mac must not see it.
  env -u SDKROOT -u MACOSX_DEPLOYMENT_TARGET cargo build --locked -p trigon-core --lib --target "$TARGET" "${PROFILE[@]}"
fi
