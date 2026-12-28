# Peças de terceiros

O Arkan é GPL-3.0-or-later (ver [`LICENSE`](LICENSE)). Ele usa e, em alguns casos, distribui
junto peças de outros projetos, cada uma com a sua licença.

## Dentro do app do Mac (`.dmg`)

| Peça | Licença | Código |
|---|---|---|
| Core de PS2 (LRPS2, do PCSX2), com os ajustes de `patches/` | GPL-3.0 | [libretro/ps2](https://github.com/libretro/ps2), revisão em `scripts/build-ps2-core.sh` |
| Core de N64 (Mupen64Plus-Next), com os ajustes de `patches/` | GPL-2.0 | [libretro/mupen64plus-libretro-nx](https://github.com/libretro/mupen64plus-libretro-nx), revisão em `scripts/build-n64-core.sh` |
| MoltenVK | Apache-2.0 | [KhronosGroup/MoltenVK](https://github.com/KhronosGroup/MoltenVK) |
| Vulkan Loader | Apache-2.0 | [KhronosGroup/Vulkan-Loader](https://github.com/KhronosGroup/Vulkan-Loader) |
| rcheevos (RetroAchievements) | MIT | [RetroAchievements/rcheevos](https://github.com/RetroAchievements/rcheevos), cópia em `crates/arkan-cheevos/rcheevos` |
| Fontes Figtree e Geist Mono | SIL OFL 1.1 | [`apps/hub/public/fonts`](apps/hub/public/fonts) (texto da licença em `OFL.txt`) |

Os cores de PS2 e N64 são compilados pelo código-fonte nas revisões fixadas nos scripts, com os
patches desta pasta: `scripts/build-ps2-core.sh` e `scripts/build-n64-core.sh` refazem os mesmos
binários. As bibliotecas Rust e npm estão em `Cargo.lock` e `apps/hub/package-lock.json`, todas
com licenças compatíveis com a GPL-3.0 (MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0).

## Baixados no primeiro uso

Não vão no repositório nem no app; o Arkan baixa do buildbot oficial do libretro quando o
primeiro jogo do console é aberto.

| Core | Licença | Código |
|---|---|---|
| bsnes (SNES) | GPL-3.0 | [libretro/bsnes](https://github.com/libretro/bsnes) |
| SwanStation (PS1) | GPL-3.0 | [libretro/swanstation](https://github.com/libretro/swanstation) |
| mGBA (GBA) | MPL-2.0 | [libretro/mgba](https://github.com/libretro/mgba) |
| PPSSPP (PSP) | GPL-2.0-or-later | [libretro/ppsspp](https://github.com/libretro/ppsspp) (core e os arquivos de `assets/system/PPSSPP.zip`) |

As capas vêm do [libretro-thumbnails](https://github.com/libretro-thumbnails) e os jogos livres do
Descobrir, das páginas dos próprios autores (licença de cada um em `catalog/jogos-livres.toml`).
