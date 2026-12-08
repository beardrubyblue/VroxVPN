#!/bin/bash
# Сборка настоящего iOS-приложения (Tauri, app/src-tauri/gen/apple/) для
# TestFlight: Go-фреймворк → `tauri ios build --archive-only` → ручной
# export (.ipa) → инструкция по загрузке через `xcrun altool`.
#
# Раньше этот скрипт собирал VroxVPNHost-iOS из macos-ext/ (удалён) — голый
# SwiftUI-харнесс со спайка NE (две кнопки, тестовый конфиг 127.0.0.1:1)
# с ТЕМ ЖЕ bundle id com.vroxory.vpn: App Store Connect его принимал, и
# тестировщики получили бы заглушку вместо VPN-клиента. Переписан на
# Tauri-сборку (см. docs/ARCHITECTURE.md, «iOS: настоящее Tauri-приложение»).
#
# Почему export вручную, а не `tauri ios build --export-method`: Tauri
# генерирует ExportOptions с Automatic-подписью, игнорируя Manual-конфиг
# проекта, и падает на «requires a provisioning profile with the Network
# Extensions feature». Поэтому --archive-only + xcodebuild -exportArchive
# с gen/apple/ExportOptionsManual.plist.
#
# Почему бэкап Info.plist/pbxproj: `--build-number` внутри вызывает
# `agvtool new-version -all` (cargo-mobile2), который переписывает
# CFBundleVersion во ВСЕХ Info.plist проекта и CURRENT_PROJECT_VERSION в
# pbxproj — в т.ч. заменяет `$(CURRENT_PROJECT_VERSION)` в Info.plist
# расширения на литерал. Это и была регрессия «CFBundleVersion
# перезатёрся хардкодом», которую уже дважды чинили руками. Файлы
# возвращаются в исходное состояние после сборки (trap на EXIT).
#
# Предпосылки:
#   1. Профили «vrox.vpn iOS App Store» / «vrox.vpn tunnel iOS App Store»
#      (App Store Connect, iOS, capability Network Extensions) и
#      сертификат «Apple Distribution» установлены локально.
#   2. `pnpm install` в app/, Rust-таргет aarch64-apple-ios, gomobile.
#   3. App-specific password для загрузки (appleid.apple.com).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
APP_DIR="$REPO_ROOT/app"
APPLE_DIR="$APP_DIR/src-tauri/gen/apple"
ARCHIVE_PATH="$APPLE_DIR/build/app_iOS.xcarchive"
EXPORT_PATH="$APPLE_DIR/build/export-appstore"
EXPORT_OPTIONS_PLIST="${VROX_EXPORT_OPTIONS_PLIST:-$APPLE_DIR/ExportOptionsManual.plist}"
TEAM_ID="${TEAM_ID:-QRZT5R3Q28}"

# Файлы, которые трогает agvtool (см. шапку) — пути от корня репозитория.
VERSIONED_FILES=(
    "app/src-tauri/gen/apple/app.xcodeproj/project.pbxproj"
    "app/src-tauri/gen/apple/app_iOS/Info.plist"
    "ios/TunnelExtension/Info.plist"
)

# Монотонный build-номер без ручного счётчика — тот же приём, что в
# build-testflight.sh. Tauri допишет его к версии: 4.0.0 → 4.0.0.<N>.
BUILD_NUMBER="${VROX_BUILD_NUMBER:-$(git -C "$REPO_ROOT" rev-list --count HEAD)}"
[[ "$BUILD_NUMBER" =~ ^[1-9][0-9]*$ ]] || { echo "Некорректный номер сборки" >&2; exit 1; }
echo "→ build-номер: $BUILD_NUMBER"

BACKUP_DIR="$(mktemp -d)"
restore_versioned_files() {
    for file in "${VERSIONED_FILES[@]}"; do
        cp "$BACKUP_DIR/$(basename "$(dirname "$file")")-$(basename "$file")" "$REPO_ROOT/$file"
    done
    rm -rf "$BACKUP_DIR"
}
for file in "${VERSIONED_FILES[@]}"; do
    cp "$REPO_ROOT/$file" "$BACKUP_DIR/$(basename "$(dirname "$file")")-$(basename "$file")"
done
trap restore_versioned_files EXIT

rm -rf "$ARCHIVE_PATH" "$EXPORT_PATH"

echo "==> [1/3] Go-фреймворк и Archive (tauri ios build, Release — Apple Distribution)"
(cd "$APP_DIR" && APPLE_DEVELOPMENT_TEAM="$TEAM_ID" \
    pnpm tauri ios build --archive-only --ci --target aarch64 --build-number "$BUILD_NUMBER")

# Tauri может дописать номер к версии. App Store Connect принимает до
# трёх компонентов CFBundleVersion, поэтому у обоих бандлов оставляем номер.
APP_BUNDLE="$ARCHIVE_PATH/Products/Applications/vrox.vpn.app"
EXTENSION="$APP_BUNDLE/PlugIns/VroxTunnelExtension.appex"
if [[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$APP_BUNDLE/Info.plist")" != "$BUILD_NUMBER" ||
      "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$EXTENSION/Info.plist")" != "$BUILD_NUMBER" ]]; then
    codesign -d --extract-certificates="$BACKUP_DIR/signing-cert" "$APP_BUNDLE"
    IDENTITY="$(openssl x509 -inform DER -in "$BACKUP_DIR/signing-cert0" -noout -fingerprint -sha1 | cut -d= -f2 | tr -d :)"
    for bundle in "$EXTENSION" "$APP_BUNDLE"; do
        entitlements="$BACKUP_DIR/$(basename "$bundle").entitlements"
        codesign -d --xml --entitlements :- "$bundle" > "$entitlements"
        plutil -replace CFBundleVersion -string "$BUILD_NUMBER" "$bundle/Info.plist"
        codesign --force --sign "$IDENTITY" --timestamp=none --generate-entitlement-der \
            --entitlements "$entitlements" "$bundle"
    done
    plutil -replace ApplicationProperties.CFBundleVersion -string "$BUILD_NUMBER" "$ARCHIVE_PATH/Info.plist"
    codesign --verify --deep --strict "$APP_BUNDLE"
fi

echo "==> [2/3] Export (.ipa, Manual-подпись)"
xcodebuild -exportArchive \
    -archivePath "$ARCHIVE_PATH" \
    -exportPath "$EXPORT_PATH" \
    -exportOptionsPlist "$EXPORT_OPTIONS_PLIST" | tail -10

IPA_PATH="$(find "$EXPORT_PATH" -maxdepth 1 -name '*.ipa' | head -1)"
if [[ -z "$IPA_PATH" ]]; then
    echo "✗ .ipa не найден в $EXPORT_PATH — шаг export не прошёл?" >&2
    exit 1
fi

# App Store Connect требует одинаковый CFBundleVersion у приложения и
# встроенного расширения — проверяем по архиву, а не верим на слово.
APP_VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$APP_BUNDLE/Info.plist")"
EXT_VERSION="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' \
    "$EXTENSION/Info.plist")"
if [[ "$APP_VERSION" != "$BUILD_NUMBER" || "$EXT_VERSION" != "$BUILD_NUMBER" ]]; then
    echo "✗ CFBundleVersion не совпадает: app=$APP_VERSION, extension=$EXT_VERSION" >&2
    exit 1
fi

echo ""
echo "✓ Готово: $IPA_PATH (CFBundleVersion $APP_VERSION)"
echo ""

echo "==> Очистка промежуточных архивов..."
rm -rf "$ARCHIVE_PATH"

echo "==> [3/3] Загрузка в App Store Connect:"
echo "  xcrun altool --upload-app -f \"$IPA_PATH\" -t ios \\"
echo "    -u <Apple ID email> -p <app-specific-password>"
echo ""
echo "Билд появится в App Store Connect → TestFlight через несколько минут"
echo "(внутренним тестировщикам — сразу, без Beta App Review)."
