#!/bin/bash
# Go-компонент Android, ABI arm64. Android API совпадает с minSdk клиента.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
source "$SCRIPT_DIR/env.sh"
source "$SCRIPT_DIR/../packaging/hysteria2-patch/prepare.sh"
OUT_DIR="${VROX_ANDROID_LIBS_DIR:-$SCRIPT_DIR/../app/src-tauri/gen/android/app/libs}"
ANDROID_API=31
mkdir -p "$OUT_DIR"
OUT_DIR="$(cd "$OUT_DIR" && pwd)"

build_aar() {
    local key stage
    key="$(
        {
            printf '%s\n' "$SOURCE_KEY" "$ANDROID_API" "$ANDROID_NDK_HOME" "$ANDROID_HOME"
            javac -version 2>&1
            hash_files "$SCRIPT_DIR/build-go-aar.sh" "$(command -v gomobile)" "$(command -v gobind)" \
                "$ANDROID_NDK_HOME/source.properties" "$ANDROID_HOME"/platforms/*/source.properties
        } | hash_stream
    )"
    if [[ -s "$OUT_DIR/netunnel.aar" ]] && cache_matches "$OUT_DIR/.netunnel.key" "$key"; then
        echo "✓ Android: готовый netunnel.aar"
        return
    fi

    ensure_sources
    stage="$(mktemp -d "$OUT_DIR/.aar.XXXXXX")"
    if ! (cd "$SOURCE_DIR/app" && gomobile bind -target android/arm64 -androidapi "$ANDROID_API" \
        -javapkg com.vroxory -o "$stage/netunnel.aar" ./netunnel); then
        rm -rf "$stage"
        return 1
    fi
    mv "$stage/netunnel.aar" "$OUT_DIR/netunnel.aar"
    if [[ -f "$stage/netunnel-sources.jar" ]]; then
        mv "$stage/netunnel-sources.jar" "$OUT_DIR/"
    fi
    rmdir "$stage"
    printf '%s\n' "$key" > "$OUT_DIR/.netunnel.key"
    echo "✓ $OUT_DIR/netunnel.aar"
}

with_build_lock "$OUT_DIR/.netunnel.lock" build_aar
