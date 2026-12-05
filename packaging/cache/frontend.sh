#!/bin/bash
# Tauri запускает этот шаг для всех платформ. Vite хранит результат в app/dist.
set -euo pipefail
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
source "$SCRIPT_DIR/common.sh"
cd "$SCRIPT_DIR/../../app"

frontend_key() {
    {
        node --version
        pnpm --version
        env | LC_ALL=C sort | awk -F= '$1 ~ /^(VITE_|NODE_ENV$)/'
        hash_files package.json pnpm-lock.yaml vite.config.* tsconfig*.json index.html .env*
        # Хешируем фронтенд одним процессом Git, включая новые файлы.
        find src public -type f ! -name .DS_Store -print | LC_ALL=C sort | {
            files=()
            while IFS= read -r path; do files+=("$path"); done
            printf '%s\n' "${files[@]}"
            git hash-object --no-filters -- "${files[@]}"
        }
    } | hash_stream
}

build_frontend() {
    local key
    key="$(frontend_key)"
    if [[ -s dist/index.html ]] && cache_matches dist/.vrox-build.key "$key"; then
        echo "✓ Frontend: готовая сборка"
        return
    fi
    pnpm build
    printf '%s\n' "$key" > dist/.vrox-build.key
}

mkdir -p src-tauri/target
with_build_lock src-tauri/target/vrox-frontend.lock build_frontend
