#!/usr/bin/env bash
# Compila o core de N64 (Mupen64Plus-Next, libretro/mupen64plus-libretro-nx) com o ajuste do
# Arkan e o instala na pasta de dados, no lugar do baixado do buildbot (o hub só baixa quando
# não há nenhum). Só faz diferença no macOS.
#
# Por quê: acima da resolução nativa o N64 desenha pelo paraLLEl-RDP, que compila shaders
# especializados em segundo plano e usa a versão genérica enquanto isso. Para saber se um
# shader já está pronto, ele pede ao Vulkan com FAIL_ON_PIPELINE_COMPILE_REQUIRED; o MoltenVK
# anuncia suporte mas ignora a flag e compila na hora, travando o jogo 50 a 1000 ms a cada
# efeito novo (a cena do Link no cavalo, no título do Zelda, travava ~20 vezes).
# patches/n64/moltenvk-async-pipelines.patch trata a flag como quebrada no Metal, como o
# próprio core já faz no driver da NVIDIA. Detalhes em docs/decisoes.md.
#
# Uso: scripts/build-n64-core.sh [pasta-de-destino]
#   padrão: ~/Library/Application Support/arkan/cores
set -euo pipefail

REPO="https://github.com/libretro/mupen64plus-libretro-nx.git"
# Versão testada (a mesma do buildbot em dezembro de 2026); o patch é aplicado sobre ela.
REV="8623e490a8773fcb6c10f424cebbdb0ac44e88ea"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PATCH="$ROOT/patches/n64/moltenvk-async-pipelines.patch"

if [ "$(uname -s)" != Darwin ]; then
  echo "só o macOS precisa deste core: no Linux o Vulkan é nativo e o do buildbot não trava" >&2
  exit 1
fi
OUT="${1:-$HOME/Library/Application Support/arkan/cores}"
SRC="${XDG_CACHE_HOME:-$HOME/.cache}/arkan/mupen-src"

if [ ! -d "$SRC/.git" ]; then
  mkdir -p "$(dirname "$SRC")"
  git clone --filter=blob:none "$REPO" "$SRC"
fi
git -C "$SRC" fetch -q origin "$REV" 2>/dev/null || git -C "$SRC" fetch -q origin
git -C "$SRC" checkout -q --force "$REV"
git -C "$SRC" clean -q -fdx -e '*.o' -e '*.d'
git -C "$SRC" apply "$PATCH"
# O zlib e o libpng antigos que vêm junto tratam TARGET_OS_MAC como o Mac clássico (zlib troca
# o fdopen por NULL, libpng inclui <fp.h>), e os SDKs novos definem TARGET_OS_MAC: num build do
# zero com o Xcode 16 os cabeçalhos do sistema quebram. As versões novas dos dois tiraram essa
# condição; aqui também.
for f in custom/dependencies/libzlib/zutil.h libretro-common/include/compat/zutil.h \
         libretro-common/include/compat/zlib/zutil.h; do
  sed -i '' 's/defined(MACOS) || defined(TARGET_OS_MAC)/defined(MACOS)/' "$SRC/$f"
done
sed -i '' 's/defined(__SC__) || defined(TARGET_OS_MAC)/defined(__SC__)/' "$SRC/custom/dependencies/libpng/pngpriv.h"

make -C "$SRC" -j"$(sysctl -n hw.ncpu)" platform=osx
mkdir -p "$OUT"
cp "$SRC/mupen64plus_next_libretro.dylib" "$OUT/mupen64plus_next_libretro.dylib.tmp"
mv "$OUT/mupen64plus_next_libretro.dylib.tmp" "$OUT/mupen64plus_next_libretro.dylib"
echo "pronto: $OUT/mupen64plus_next_libretro.dylib (mupen64plus-libretro-nx ${REV:0:7} + ajuste do Arkan)"
