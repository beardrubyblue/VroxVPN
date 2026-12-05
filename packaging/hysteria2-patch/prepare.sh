#!/bin/bash
# Подготовленные исходники неизменяемы и общие для Go CLI и gomobile.
set -euo pipefail
PATCH_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$PATCH_DIR/../cache/common.sh"

UPSTREAM_TAG="app/v2.12.3"
GOVISOR_VERSION="v0.0.0-20260224225140-573d5e7127a8"
AMNEZIA_VERSION="v3.1.20260828"
MOBILE_VERSION="v0.0.0-20261011034528-197770444867"
export GOTOOLCHAIN="${VROX_GO_TOOLCHAIN:-go1.26.4}"

BUILD_DIR="${VROX_GO_BUILD_DIR:-$PATCH_DIR/build}"
mkdir -p "$BUILD_DIR"
BUILD_DIR="$(cd "$BUILD_DIR" && pwd)"
SOURCE_KEY="$(
    cd "$PATCH_DIR"
    {
        printf '%s\n' "$UPSTREAM_TAG" "$GOTOOLCHAIN" "$GOVISOR_VERSION" "$AMNEZIA_VERSION" "$MOBILE_VERSION"
        go version
        go env GOFLAGS GOWORK GOEXPERIMENT
        hash_files prepare.sh direct-domains.patch routing.patch directmatch*.go dnssniff*.go split_tun.go netunnel/*.go routing/*.go
    } | hash_stream
)"
SOURCE_DIR="$BUILD_DIR/sources/$SOURCE_KEY"

get_upstream() {
    local upstream="$BUILD_DIR/hysteria"
    if ! git -C "$upstream" rev-parse --verify "$UPSTREAM_TAG^{commit}" >/dev/null 2>&1; then
        git clone --depth 1 --branch "$UPSTREAM_TAG" https://github.com/apernet/hysteria.git "$upstream" >&2
    fi
}

prepare_source() (
    if [[ -s "$SOURCE_DIR/.ready" ]]; then return; fi
    local stage upstream="$BUILD_DIR/hysteria"
    with_build_lock "$BUILD_DIR/upstream.lock" get_upstream
    stage="$(mktemp -d "$BUILD_DIR/sources/.prepare.XXXXXX")"
    trap 'rm -rf "$stage"' EXIT
    mkdir "$stage/tree"
    git -C "$upstream" archive "$UPSTREAM_TAG^{commit}" | tar -xf - -C "$stage/tree"
    cd "$stage/tree"
    # Архив не должен унаследовать корень Git родительского репозитория.
    git init -q
    git apply --include="app/cmd/client.go" "$PATCH_DIR/direct-domains.patch"
    git apply --include="app/internal/tun/server.go" "$PATCH_DIR/direct-domains.patch"
    git apply "$PATCH_DIR/routing.patch"
    rm -r .git
    cp "$PATCH_DIR"/directmatch*.go "$PATCH_DIR"/dnssniff*.go "$PATCH_DIR/split_tun.go" app/internal/tun/
    mkdir app/vroxroute app/netunnel
    cp "$PATCH_DIR"/routing/*.go app/vroxroute/
    cp "$PATCH_DIR"/netunnel/*.go app/netunnel/
    go work edit -go=1.26.4
    cd app
    go get "gvisor.dev/gvisor@$GOVISOR_VERSION" "github.com/amnezia-vpn/amneziawg-go/v3@$AMNEZIA_VERSION"
    go get -tool "golang.org/x/mobile/cmd/gobind@$MOBILE_VERSION"
    go mod tidy
    # gomobile перечисляет весь граф, но компилирует только нужные модули.
    go list -m all >/dev/null
    go vet ./netunnel/...
    printf '%s\n' "$SOURCE_KEY" > ../.ready
    cd "$BUILD_DIR"
    mv "$stage/tree" "$SOURCE_DIR"
)

ensure_sources() {
    if [[ -s "$SOURCE_DIR/.ready" ]]; then return; fi
    mkdir -p "$BUILD_DIR/sources"
    with_build_lock "$SOURCE_DIR.lock" prepare_source
}
