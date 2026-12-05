#!/bin/bash
# Один Go-фреймворк для iPhone, iPad и запуска iOS-приложения на Apple Silicon.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
source "$SCRIPT_DIR/../packaging/hysteria2-patch/prepare.sh"
OUT_DIR="${VROX_IOS_FRAMEWORK_DIR:-$SCRIPT_DIR/Frameworks}"
IOS_MIN_VERSION="16.4"
# Слайс симулятора нужен только при явной локальной сборке под симулятор.
TARGET="${VROX_IOS_GO_TARGET:-ios/arm64}"
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"

build_framework() {
    local key stage
    key="$(
        {
            printf '%s\n' "$SOURCE_KEY" "$TARGET" "$IOS_MIN_VERSION"
            xcodebuild -version
            xcrun --sdk iphoneos --show-sdk-path
            hash_files "$SCRIPT_DIR/build-go-framework.sh" "$(command -v gomobile)" "$(command -v gobind)"
        } | hash_stream
    )"
    if [[ -s "$OUT_DIR/GoNetunnel.xcframework/Info.plist" ]] &&
        cache_matches "$OUT_DIR/.netunnel.key" "$key"; then
        echo "✓ iOS: готовый GoNetunnel.xcframework"
        return
    fi

    ensure_sources
    stage="$(mktemp -d "$OUT_DIR/.framework.XXXXXX")"
    if ! (cd "$SOURCE_DIR/app" && gomobile bind -target "$TARGET" -iosversion "$IOS_MIN_VERSION" \
        -o "$stage/GoNetunnel.xcframework" ./netunnel); then
        rm -rf "$stage"
        return 1
    fi
    rm -rf "$OUT_DIR/GoNetunnel.xcframework"
    mv "$stage/GoNetunnel.xcframework" "$OUT_DIR/"
    rmdir "$stage"
    printf '%s\n' "$key" > "$OUT_DIR/.netunnel.key"
    echo "✓ $OUT_DIR/GoNetunnel.xcframework"
}

with_build_lock "$OUT_DIR/.netunnel.lock" build_framework
