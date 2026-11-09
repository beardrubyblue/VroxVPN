#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
APP_DIR="$PROJECT_ROOT/app"
BUNDLE_APP="$APP_DIR/src-tauri/target/release/bundle/macos/vrox.vpn.app"

SIGN_IDENTITY="${SIGN_IDENTITY:-Apple Development: Aleksandr Sysoev (9HJL3Q2UJ6)}"
EXT_SRC="/Users/beardrubyblue/Library/Developer/Xcode/DerivedData/VroxVPNNetworkExtension-fnusnatsbnqqkjatgojdrgmjitvu/Build/Products/Release/VroxTunnelExtension.appex"
EXT_PROVISION="$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles/7fce777c-297c-4455-9b46-3ca5887acd6c.provisionprofile"
APP_PROVISION="$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles/cf7991b0-599d-4de7-9e27-184d0ce7c63b.provisionprofile"

echo "==> Building frontend and backend..."
cd "$APP_DIR"
pnpm build
./node_modules/.bin/tauri build --bundles app --no-sign

echo "==> Embedding Network Extension..."
mkdir -p "$BUNDLE_APP/Contents/PlugIns"
ditto "$EXT_SRC" "$BUNDLE_APP/Contents/PlugIns/VroxTunnelExtension.appex"
cp "$EXT_PROVISION" "$BUNDLE_APP/Contents/PlugIns/VroxTunnelExtension.appex/Contents/embedded.provisionprofile"
cp "$APP_PROVISION" "$BUNDLE_APP/Contents/embedded.provisionprofile"

echo "==> Codesigning VroxTunnelExtension.appex..."
codesign --force --options runtime --sign "$SIGN_IDENTITY" \
  --entitlements "$APP_DIR/src-tauri/macos/tunnel.entitlements" \
  "$BUNDLE_APP/Contents/PlugIns/VroxTunnelExtension.appex"

echo "==> Codesigning vrox.vpn.app..."
codesign --force --options runtime --sign "$SIGN_IDENTITY" \
  --entitlements "$APP_DIR/src-tauri/macos/entitlements.plist" \
  "$BUNDLE_APP"

echo "==> Verifying signatures..."
codesign --verify --deep --strict --verbose=2 "$BUNDLE_APP"

DEST_APP="/Applications/vrox.vpn.app"
echo "==> Installing into $DEST_APP..."
killall app 2>/dev/null || true
rm -rf "$DEST_APP"
ditto "$BUNDLE_APP" "$DEST_APP"

echo "==> Cleaning up build bundle to prevent Spotlight duplicates..."
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -u "$BUNDLE_APP" 2>/dev/null || true
rm -rf "$BUNDLE_APP"
rm -rf "$APP_DIR/dist"

echo "==> Registering /Applications/vrox.vpn.app with LaunchServices & pluginkit..."
pluginkit -r /Applications/.vrox.vpn.ios.app/Wrapper/vrox.vpn.app/PlugIns/VroxTunnelExtension.appex 2>/dev/null || true
pluginkit -r /Applications/vrox.vpn.ios.app/Wrapper/vrox.vpn.app/PlugIns/VroxTunnelExtension.appex 2>/dev/null || true
pluginkit -a "$DEST_APP/Contents/PlugIns/VroxTunnelExtension.appex" 2>/dev/null || true
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$DEST_APP" 2>/dev/null || true

echo "==> Done! App is installed and registered at: $DEST_APP"
