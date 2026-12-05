#!/bin/bash
# Общие функции кеша сборки. Метка готовности записывается после сборки.
hash_stream() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum | cut -d' ' -f1
    else
        shasum -a 256 | cut -d' ' -f1
    fi
}

hash_files() {
    local file
    for file in "$@"; do
        [[ -f "$file" ]] || continue
        printf '%s\0' "$file"
        hash_stream < "$file"
    done
}

with_build_lock() (
    local lock="$1" attempts=0
    shift
    while ! mkdir "$lock" 2>/dev/null; do
        if (( attempts++ >= 300 )); then
            printf 'Не удалось дождаться сборки: %s\n' "$lock" >&2
            return 1
        fi
        sleep 1
    done
    trap 'rmdir "$lock"' EXIT
    "$@"
)

cache_matches() {
    [[ -f "$1" && "$(< "$1")" == "$2" ]]
}
