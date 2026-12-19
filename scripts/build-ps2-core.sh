#!/usr/bin/env bash
# Compila o core de PS2 (ParaLLEl PS2, libretro/ps2) com os ajustes do Arkan e o instala na
# pasta de dados, no lugar do baixado do buildbot (o hub só baixa quando não há nenhum).
#
# Por quê: no macOS o Vulkan passa pelo MoltenVK, e o "auto flush" do core (um lote que lê o
# que ele mesmo desenhou é desenhado rodada por rodada, com uma cópia da tela antes de cada uma)
# interrompe a GPU centenas de vezes por quadro. As orbs vermelhas do God of War caíam para
# ~40 fps. patches/ps2/autoflush-runs.patch cria a opção `pcsx2_autoflush_runs`; desligada, o
# lote é desenhado de uma vez a partir de uma cópia só. O Arkan a desliga nos jogos listados em
# arkan_library::game_settings::builtin_options. Detalhes em docs/decisoes.md.
#
# Uso: scripts/build-ps2-core.sh [pasta-de-destino]
#   padrão: <dados do Arkan>/cores (macOS: ~/Library/Application Support/arkan/cores)
set -euo pipefail

REPO="https://github.com/libretro/ps2.git"
# Versão testada; o patch é aplicado sobre ela. Ao atualizar, rode de novo a medição das orbs.
REV="7bc4ad66710d95c3e3a69e2685f31790cfdedb44"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
PATCH="$ROOT/patches/ps2/autoflush-runs.patch"

case "$(uname -s)" in
  Darwin) PLATFORM="osx";   EXT="dylib"; DATA="$HOME/Library/Application Support/arkan"; JOBS="$(sysctl -n hw.ncpu)" ;;
  Linux)  PLATFORM="unix";  EXT="so";    DATA="${XDG_DATA_HOME:-$HOME/.local/share}/arkan"; JOBS="$(nproc)" ;;
  *) echo "sistema $(uname -s) ainda não suportado por este script" >&2; exit 1 ;;
esac
OUT="${1:-$DATA/cores}"
SRC="${XDG_CACHE_HOME:-$HOME/.cache}/arkan/ps2-src"

if [ ! -d "$SRC/.git" ]; then
  mkdir -p "$(dirname "$SRC")"
  git clone --filter=blob:none "$REPO" "$SRC"
fi
git -C "$SRC" fetch -q origin "$REV" 2>/dev/null || git -C "$SRC" fetch -q origin
git -C "$SRC" checkout -q --force "$REV"
git -C "$SRC" clean -q -fdx -e '*.o' -e '*.d'
git -C "$SRC" apply "$PATCH"

if [ "$PLATFORM" = osx ]; then
  # o Makefile pede esta lista de símbolos exportados, que não vem no repositório
  printf '%s\n' '_retro_*' '_ps2_audit_*' '_pcsx2_jithash_dump' > "$SRC/libretro.osx.def"
fi

make -C "$SRC" -j"$JOBS" platform="$PLATFORM"
mkdir -p "$OUT"
cp "$SRC/pcsx2_libretro.$EXT" "$OUT/pcsx2_libretro.$EXT.tmp"
mv "$OUT/pcsx2_libretro.$EXT.tmp" "$OUT/pcsx2_libretro.$EXT"
echo "pronto: $OUT/pcsx2_libretro.$EXT (libretro/ps2 ${REV:0:7} + ajustes do Arkan)"
