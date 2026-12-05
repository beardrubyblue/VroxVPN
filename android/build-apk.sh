#!/bin/bash
# ABI Go-библиотеки и приложения совпадают на поддерживаемых устройствах.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
source "$SCRIPT_DIR/env.sh"
cd "$SCRIPT_DIR/../app"
exec pnpm tauri android build --target aarch64 --apk "$@"
