#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

echo "==> Cleaning build artifacts and caches in $ROOT_DIR..."

# 1. Crates target directories
rm -rf "$ROOT_DIR"/crates/*/target

# 2. Android & Apple generated build artifacts
rm -rf "$ROOT_DIR"/app/src-tauri/gen/android/app/build
rm -rf "$ROOT_DIR"/app/src-tauri/gen/android/.gradle
rm -rf "$ROOT_DIR"/app/src-tauri/gen/android/build
rm -rf "$ROOT_DIR"/app/src-tauri/gen/apple/build
rm -rf "$ROOT_DIR"/app/src-tauri/gen/apple/Externals
rm -rf "$ROOT_DIR"/ios/Frameworks/GoNetunnel.xcframework
rm -f "$ROOT_DIR"/ios/Frameworks/.netunnel.key
rm -f "$ROOT_DIR"/app/src-tauri/gen/android/app/libs/{netunnel.aar,netunnel-sources.jar,.netunnel.key}

# 3. Packaging build artifacts
rm -rf "$ROOT_DIR"/packaging/vroxgw/build
rm -rf "$ROOT_DIR"/packaging/hysteria2-patch/build

# 4. Heavy unused target caches in app/src-tauri
rm -rf "$ROOT_DIR"/app/src-tauri/target/aarch64-apple-ios
rm -rf "$ROOT_DIR"/app/src-tauri/target/aarch64-linux-android
rm -rf "$ROOT_DIR"/app/src-tauri/target/debug
rm -rf "$ROOT_DIR"/app/src-tauri/target/release/bundle

# 5. Frontend dist
rm -rf "$ROOT_DIR"/app/dist

echo "==> Done! Repository is clean."
