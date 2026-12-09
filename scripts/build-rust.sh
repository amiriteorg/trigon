#!/usr/bin/env bash
# Build Trigon's Rust core (crates/trigon) as the static library the iPad app links.
# Xcode runs this before compiling (apple/project.yml); it can also run by hand:
#   PLATFORM_NAME=iphonesimulator CONFIGURATION=Debug scripts/build-rust.sh
set -euo pipefail
case "${PLATFORM_NAME:-iphonesimulator}" in
  iphonesimulator) TARGET=aarch64-apple-ios-sim ;;
  iphoneos) TARGET=aarch64-apple-ios ;;
  *) echo "error: Trigon's core has no build for ${PLATFORM_NAME}" >&2; exit 1 ;;
esac
PROFILE=()
[ "${CONFIGURATION:-Debug}" = Release ] && PROFILE=(--release)
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "${BASH_SOURCE[0]}")/.."
# Xcode points SDKROOT at the iOS SDK; build scripts compiled for this Mac must not see it.
env -u SDKROOT cargo build --locked -p trigon --lib --no-default-features --target "$TARGET" "${PROFILE[@]}"
