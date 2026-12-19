#!/usr/bin/env bash
# macOS: monta target/Arkan.app (janela própria, sem navegador).
#
#   Contents/MacOS/      arkan-app (a janela), arkan-hub e arkan-run
#   Contents/Resources/  ui/ (o hub compilado) e o ICD do Vulkan
#   Contents/Frameworks/ loader do Vulkan + MoltenVK (o PS2 roda pela GPU)
#
# Uso: scripts/macos-app.sh [--install]   (--install copia para ~/Applications)
# Os dados continuam em ~/Library/Application Support/arkan.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

command -v brew >/dev/null || { echo "precisa do Homebrew (molten-vk e vulkan-loader)" >&2; exit 1; }
brew list molten-vk >/dev/null 2>&1 || brew install molten-vk
brew list vulkan-loader >/dev/null 2>&1 || brew install vulkan-loader
LIB="$(brew --prefix)/lib"

(cd apps/hub && { [ -d node_modules ] || npm ci; } && npm run build)
cargo build --release -p arkan-app -p arkan-hub -p arkan-run

APP="$ROOT/target/Arkan.app"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/vulkan/icd.d" "$APP/Contents/Frameworks"

for b in arkan-app arkan-hub arkan-run; do cp "target/release/$b" "$APP/Contents/MacOS/"; done
cp -R apps/hub/dist "$APP/Contents/Resources/ui"

cp -L "$LIB/libvulkan.1.dylib" "$APP/Contents/Frameworks/libvulkan.dylib"
cp -L "$LIB/libMoltenVK.dylib" "$APP/Contents/Frameworks/libMoltenVK.dylib"
chmod u+w "$APP/Contents/Frameworks/"*.dylib
install_name_tool -id @rpath/libvulkan.dylib "$APP/Contents/Frameworks/libvulkan.dylib" 2>/dev/null
install_name_tool -id @rpath/libMoltenVK.dylib "$APP/Contents/Frameworks/libMoltenVK.dylib" 2>/dev/null
cat > "$APP/Contents/Resources/vulkan/icd.d/MoltenVK_icd.json" <<'JSON'
{
    "file_format_version": "1.0.0",
    "ICD": {
        "library_path": "../../../Frameworks/libMoltenVK.dylib",
        "api_version": "1.4.0",
        "is_portability_driver": true
    }
}
JSON

ICON=""
if [ -f assets/Arkan.icns ]; then cp assets/Arkan.icns "$APP/Contents/Resources/"; ICON="<key>CFBundleIconFile</key><string>Arkan</string>"; fi

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Arkan</string>
  <key>CFBundleDisplayName</key><string>Arkan</string>
  <key>CFBundleIdentifier</key><string>dev.arkan.app</string>
  <key>CFBundleExecutable</key><string>arkan-app</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>$VERSION</string>
  <key>CFBundleShortVersionString</key><string>$VERSION</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
  $ICON
</dict>
</plist>
PLIST

# assinatura local (ad-hoc): o macOS em Apple Silicon não roda binário sem assinatura
codesign --force --deep --sign - "$APP" >/dev/null
echo "pronto: $APP"

if [ "${1:-}" = "--install" ]; then
  mkdir -p "$HOME/Applications"
  rm -rf "$HOME/Applications/Arkan.app"
  cp -R "$APP" "$HOME/Applications/"
  echo "instalado: $HOME/Applications/Arkan.app"
fi
