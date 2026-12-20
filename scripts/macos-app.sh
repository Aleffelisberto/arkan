#!/usr/bin/env bash
# macOS: monta target/Arkan.app (janela própria, sem navegador).
#
#   Contents/MacOS/      arkan-app (a janela), arkan-hub, arkan-run e arkan-watch
#   Contents/Resources/  ui/ (o hub compilado), o ICD do Vulkan e, com --cores, cores/
#   Contents/Frameworks/ loader do Vulkan + MoltenVK (PS2 e PSP rodam pela GPU)
#
# Uso: scripts/macos-app.sh [--cores] [--dmg] [--install]
#   --cores    compila os cores de PS2 e N64 com os ajustes do Arkan e os põe dentro do app
#              (o hub usa esses antes de baixar os do buildbot); leva alguns minutos
#   --dmg      gera target/Arkan-<versão>-<arquitetura>.dmg, para distribuir
#   --install  copia para ~/Applications
# ARKAN_VERSION troca a versão (o fluxo de release usa a da tag). Os dados continuam em
# ~/Library/Application Support/arkan.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

CORES=0; DMG=0; INSTALL=0
for a in "$@"; do
  case "$a" in
    --cores) CORES=1 ;;
    --dmg) DMG=1 ;;
    --install) INSTALL=1 ;;
    *) echo "opção desconhecida: $a (use --cores, --dmg, --install)" >&2; exit 1 ;;
  esac
done

command -v brew >/dev/null || { echo "precisa do Homebrew (molten-vk e vulkan-loader)" >&2; exit 1; }
brew list molten-vk >/dev/null 2>&1 || brew install molten-vk
brew list vulkan-loader >/dev/null 2>&1 || brew install vulkan-loader
LIB="$(brew --prefix)/lib"

(cd apps/hub && { [ -d node_modules ] || npm ci; } && npm run build)
cargo build --release -p arkan-app -p arkan-hub -p arkan-run -p arkan-watch

APP="$ROOT/target/Arkan.app"
VERSION="${ARKAN_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"
ARCH="$(uname -m)"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources/vulkan/icd.d" "$APP/Contents/Frameworks"

for b in arkan-app arkan-hub arkan-run arkan-watch; do cp "target/release/$b" "$APP/Contents/MacOS/"; done
cp -R apps/hub/dist "$APP/Contents/Resources/ui"
# licenças: a do Arkan e as das peças de terceiros que vão dentro do app (cores, MoltenVK, fontes)
cp LICENSE TERCEIROS.md "$APP/Contents/Resources/"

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

if [ "$CORES" = 1 ]; then
  scripts/build-ps2-core.sh "$APP/Contents/Resources/cores"
  scripts/build-n64-core.sh "$APP/Contents/Resources/cores"
fi

# Versão mínima do macOS: a maior que algum binário do app pede. As bibliotecas do Homebrew
# são feitas para o macOS da máquina que compilou; por isso o fluxo de release compila numa
# versão antiga do macOS, para o app abrir em mais máquinas.
MINOS="$(for f in "$APP"/Contents/MacOS/* "$APP"/Contents/Frameworks/*.dylib "$APP"/Contents/Resources/cores/*.dylib; do
  [ -f "$f" ] && otool -l "$f" | awk '/minos/{print $2; exit}' || true
done | sort -V | tail -1)"
MINOS="${MINOS:-11.0}"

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
  <key>LSMinimumSystemVersion</key><string>$MINOS</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSAppTransportSecurity</key><dict><key>NSAllowsLocalNetworking</key><true/></dict>
  $ICON
</dict>
</plist>
PLIST

# assinatura local (ad-hoc): o macOS em Apple Silicon não roda binário sem assinatura. Pelo
# nome do app, para as permissões dadas valerem nas próximas versões (scripts/macos-sign.sh).
"$ROOT/scripts/macos-sign.sh" "$APP"
echo "pronto: $APP"

if [ "$DMG" = 1 ]; then
  DMGFILE="$ROOT/target/Arkan-$VERSION-$ARCH.dmg"
  STAGE="$(mktemp -d)"
  cp -R "$APP" "$STAGE/"
  ln -s /Applications "$STAGE/Applications"
  rm -f "$DMGFILE"
  hdiutil create -quiet -volname "Arkan $VERSION" -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMGFILE"
  rm -rf "$STAGE"
  echo "dmg: $DMGFILE ($(du -h "$DMGFILE" | cut -f1))"
fi

if [ "$INSTALL" = 1 ]; then
  mkdir -p "$HOME/Applications"
  rm -rf "$HOME/Applications/Arkan.app"
  cp -R "$APP" "$HOME/Applications/"
  echo "instalado: $HOME/Applications/Arkan.app"
fi
