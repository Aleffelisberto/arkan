#!/usr/bin/env bash
# Baixa um core libretro pronto do buildbot oficial para a plataforma atual.
# Uso: scripts/fetch-core.sh [core] [pasta]     ex.: scripts/fetch-core.sh bsnes cores
set -euo pipefail

CORE="${1:-bsnes}"
OUT="${2:-cores}"

case "$(uname -s)-$(uname -m)" in
  Darwin-arm64)  PLAT="apple/osx/arm64";  EXT="dylib" ;;
  Darwin-x86_64) PLAT="apple/osx/x86_64"; EXT="dylib" ;;
  Linux-x86_64)  PLAT="linux/x86_64";     EXT="so" ;;
  # Windows pelo Git Bash (ou MSYS2)
  MINGW64*-x86_64|MSYS*-x86_64) PLAT="windows/x86_64"; EXT="dll" ;;
  *) echo "plataforma $(uname -s)-$(uname -m) ainda não suportada por este script" >&2; exit 1 ;;
esac

URL="https://buildbot.libretro.com/nightly/${PLAT}/latest/${CORE}_libretro.${EXT}.zip"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "baixando $URL"
curl -fL --progress-bar "$URL" -o "$TMP/core.zip"
mkdir -p "$OUT"
unzip -o -q "$TMP/core.zip" -d "$OUT"
echo "pronto: $OUT/${CORE}_libretro.${EXT}"
