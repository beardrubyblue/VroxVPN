#!/bin/bash
# Собирает vroxgw_<версия>_<архитектура>.deb для Debian/Ubuntu.
# Использование: build-deb.sh [amd64|arm64], по умолчанию amd64.
#
# vroxgw собирается в Docker (rust:alpine, цель musl): бинарник статический
# и не зависит от версии glibc на VM — сборка на свежем glibc и запуск на
# старой Ubuntu иначе падали бы с «GLIBC_2.xx not found».
# vroxcore (наш форк hysteria2) — тот же, что у Linux-приложения:
# packaging/hysteria2-patch/build.sh кладёт его в build/, либо путь
# передаётся явно через VROXCORE=...
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$SCRIPT_DIR/../.." && pwd)"
source "$SCRIPT_DIR/../cache/common.sh"
VERSION="$(grep -m1 '^version' "$REPO/crates/vroxgw/Cargo.toml" | cut -d'"' -f2)"
ARCH="${1:-amd64}"
case "$ARCH" in
    amd64|arm64) ;;
    *) echo "Использование: $0 [amd64|arm64]" >&2; exit 1 ;;
esac

if [[ -z "${VROXCORE:-}" ]]; then
    "$REPO/packaging/hysteria2-patch/build.sh" --arch "$ARCH"
    VROXCORE="${VROX_GO_BUILD_DIR:-$REPO/packaging/hysteria2-patch/build}/hysteria2-vroxory-linux-$ARCH"
fi
OUT="$SCRIPT_DIR/build"
PACKAGE="vroxgw_${VERSION}_${ARCH}"
TARGET_DIR="crates/vroxgw/target/docker/$ARCH"

if [[ ! -f "$VROXCORE" ]]; then
    echo "✗ нет $VROXCORE — соберите packaging/hysteria2-patch/build.sh или задайте VROXCORE=" >&2
    exit 1
fi

# Готовый компилятор хранится как локальный Docker-образ по архитектуре.
# docker create видит локальный rust:1-alpine и под отдельным BuildKit-драйвером.
BUILD_IMAGE="vroxgw-builder:v1-$ARCH"
prepare_builder() (
    if docker image inspect "$BUILD_IMAGE" >/dev/null 2>&1; then return; fi
    local container
    container="$(docker create --platform "linux/$ARCH" rust:1-alpine \
        apk add --no-cache musl-dev cmake make perl)"
    trap 'docker rm "$container" >/dev/null' EXIT
    docker start --attach "$container"
    if [[ "$(docker inspect --format '{{.State.ExitCode}}' "$container")" != 0 ]]; then
        echo "Ошибка установки инструментов сборки" >&2
        return 1
    fi
    docker commit "$container" "$BUILD_IMAGE" >/dev/null
)

mkdir -p "$OUT"
with_build_lock "$OUT/.builder-$ARCH.lock" prepare_builder
echo "→ собираю vroxgw ${VERSION} (linux/$ARCH, musl)..."
docker run --rm --platform "linux/$ARCH" \
    -v "$REPO:/src" -w /src/crates/vroxgw \
    -v "vroxgw-cargo-registry-$ARCH:/usr/local/cargo/registry" \
    -e "CARGO_TARGET_DIR=/src/$TARGET_DIR" \
    "$BUILD_IMAGE" cargo build --release --locked
BIN="$REPO/$TARGET_DIR/release/vroxgw"

STAGE="$(mktemp -d "$OUT/.package-$ARCH.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT
PKG="$STAGE/$PACKAGE"
mkdir -p "$PKG/DEBIAN" "$PKG/usr/bin" "$PKG/usr/lib/vroxgw" \
    "$PKG/etc/vroxgw" "$PKG/etc/sysctl.d" "$PKG/lib/systemd/system"
install -m 755 "$BIN" "$PKG/usr/bin/vroxgw"
install -m 755 "$VROXCORE" "$PKG/usr/lib/vroxgw/vroxcore"
install -m 600 "$SCRIPT_DIR/debian/config.toml" "$PKG/etc/vroxgw/config.toml"
install -m 644 "$SCRIPT_DIR/debian/60-vroxgw.conf" "$PKG/etc/sysctl.d/60-vroxgw.conf"
install -m 644 "$SCRIPT_DIR/debian/vroxgw.service" "$PKG/lib/systemd/system/vroxgw.service"
install -m 755 "$SCRIPT_DIR/debian/postinst" "$SCRIPT_DIR/debian/prerm" "$PKG/DEBIAN/"
echo "/etc/vroxgw/config.toml" > "$PKG/DEBIAN/conffiles"
cat > "$PKG/DEBIAN/control" <<CONTROL
Package: vroxgw
Version: ${VERSION}
Architecture: ${ARCH}
Maintainer: Vroxory
Depends: nftables, iputils-ping, ca-certificates
Section: net
Priority: optional
Description: vrox.vpn gateway — шлюз hysteria2 для локальной сети
 Поднимает тоннель по подписке vrox.vpn и пропускает через него
 только трафик из списка доменов и подсетей.
CONTROL

# dpkg-deb запускаем в Docker. Для упаковки подходит архитектура хоста.
docker run --rm -v "$OUT:/out" debian:stable-slim \
    dpkg-deb --root-owner-group -Zgzip -z3 --build "/out/$(basename "$STAGE")/$PACKAGE" >/dev/null
mv "$PKG.deb" "$OUT/$PACKAGE.deb"
echo "✓ $OUT/$PACKAGE.deb"
