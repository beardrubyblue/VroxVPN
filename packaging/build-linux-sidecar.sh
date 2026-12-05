#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
namespace="${TAURI_ENV_ARCH:-$(uname -m)}"
case "$namespace" in
    x86_64) go_arch=amd64 ;;
    aarch64|arm64) go_arch=arm64; namespace=aarch64 ;;
    *) echo "Неподдерживаемая архитектура Linux: $namespace" >&2; exit 1 ;;
esac

build="${VROX_GO_BUILD_DIR:-$SCRIPT_DIR/hysteria2-patch/build}"
"$SCRIPT_DIR/hysteria2-patch/build.sh" --arch "$go_arch"
source_path="$build/hysteria2-vroxory-linux-$go_arch"
destination="$SCRIPT_DIR/../app/src-tauri/binaries/vroxcore-$namespace-unknown-linux-gnu"
mkdir -p "$(dirname "$destination")"
if ! cmp -s "$source_path" "$destination"; then
    install -m 755 "$source_path" "$destination"
fi
