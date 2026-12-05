#!/bin/bash
# CLI для Linux. Без аргументов собирает обе архитектуры, --arch выбирает одну.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
source "$SCRIPT_DIR/prepare.sh"

PATCH_REVISION="2"
VERSION="${UPSTREAM_TAG#app/}-vroxory${PATCH_REVISION}"
TAG="hysteria2-fork-${UPSTREAM_TAG#app/}-${PATCH_REVISION}"
MODE="${1:-}"
ARCHES=(amd64 arm64)
case "$MODE" in
    ""|--publish|--skip-cli) ;;
    --arch)
        case "${2:-}" in
            amd64|arm64) ARCHES=("$2") ;;
            *) echo "Укажите amd64 или arm64" >&2; exit 1 ;;
        esac
        ;;
    *) echo "Неизвестный режим: $MODE" >&2; exit 1 ;;
esac

ensure_sources
if [[ "$MODE" == "--skip-cli" ]]; then
    echo "✓ Исходное дерево готово: $SOURCE_DIR"
    exit 0
fi

build_cli() {
    local arch asset key
    local manifest="$BUILD_DIR/hashes.tmp"
    ASSETS=()
    : > "$manifest"
    for arch in "${ARCHES[@]}"; do
        asset="$BUILD_DIR/hysteria2-vroxory-linux-$arch"
        key="$({ printf '%s\n' "$SOURCE_KEY" "$VERSION" "$arch"; GOOS=linux GOARCH="$arch" go env GOAMD64 GOARM64; hash_files "$SCRIPT_DIR/build.sh"; } | hash_stream)"
        if [[ -x "$asset" ]] && cache_matches "$asset.key" "$key"; then
            echo "✓ Linux/$arch: готовый vroxcore"
        else
            echo "→ собираю $(basename "$asset")..."
            (cd "$SOURCE_DIR/app" && CGO_ENABLED=0 GOOS=linux GOARCH="$arch" go build -trimpath \
                -ldflags "-s -w -X github.com/apernet/hysteria/app/v2/cmd.appVersion=${VERSION}" \
                -o "$asset.tmp" .)
            mv "$asset.tmp" "$asset"
            printf '%s\n' "$key" > "$asset.key"
        fi
        printf '%s  %s\n' "$(hash_stream < "$asset")" "$(basename "$asset")" >> "$manifest"
        ASSETS+=("$asset")
    done
    mv "$manifest" "$BUILD_DIR/hashes.txt"
    cat "$BUILD_DIR/hashes.txt"
    if [[ "$MODE" == "--publish" ]]; then
        echo ""
        echo "▶ Публикация в beardrubyblue/VroxVPN, тег ${TAG}..."
        gh release create "$TAG" \
            "${ASSETS[@]}" \
            "$BUILD_DIR/hashes.txt" \
            --title "hysteria2-fork ${UPSTREAM_TAG} (vroxory patch ${PATCH_REVISION})" \
            --notes "Сборка hysteria2 (форк ${UPSTREAM_TAG}) с выборочной маршрутизацией по списку доменов и IP-подсетей. См. packaging/hysteria2-patch/routing.patch." \
            --repo "beardrubyblue/VroxVPN"
        echo ""
        echo "✓ Опубликовано: https://github.com/beardrubyblue/VroxVPN/releases/tag/${TAG}"
    fi
}

with_build_lock "$BUILD_DIR/cli.lock" build_cli
