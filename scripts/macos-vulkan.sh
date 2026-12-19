#!/usr/bin/env bash
# macOS: deixa o Vulkan (MoltenVK) onde os cores procuram.
#
# Cores como o ParaLLEl PS2 abrem o loader sozinhos, em <executável>/../Frameworks
# (o layout de um .app) e depois nos caminhos padrão do dyld, que não incluem o
# Homebrew. Para o binário em target/release, isso é target/Frameworks.
# O app empacotado leva o MoltenVK em Contents/Frameworks e não precisa disto.
set -euo pipefail

if ! command -v brew >/dev/null; then
  echo "instale o Homebrew (https://brew.sh) e rode de novo" >&2
  exit 1
fi
brew list molten-vk >/dev/null 2>&1 || brew install molten-vk
brew list vulkan-loader >/dev/null 2>&1 || brew install vulkan-loader

LIB="$(brew --prefix)/lib"
OUT="$(cd "$(dirname "$0")/.." && pwd)/target/Frameworks"
mkdir -p "$OUT"
ln -sf "$LIB/libvulkan.1.dylib" "$OUT/libvulkan.dylib"
ln -sf "$LIB/libMoltenVK.dylib" "$OUT/libMoltenVK.dylib"
echo "pronto: $OUT -> $LIB"
