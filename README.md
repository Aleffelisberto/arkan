# Arkan

Hub de emuladores para macOS, Linux e Windows: biblioteca bonita, configuração automática
pelo hardware e navegação completa por controle, do sofá ou da mesa.

A v1 cobre **SNES** e **PS1**. O Arkan não distribui jogos: você importa os seus, e o hub
oferece um catálogo de homebrew liberado pelos autores.

> Status: **prova de conceito**. Este repositório ainda não tem o hub (Tauri + Svelte);
> tem o runtime de jogo que ele vai abrir, e o protótipo navegável da interface em
> [`docs/prototype/index.html`](docs/prototype/index.html).

## Arquitetura

```
┌──────────────────────────────┐        ┌───────────────────────────────┐
│ Hub (Tauri + Svelte)         │ abre → │ Runtime de jogo (Rust nativo) │
│ biblioteca, ajustes, saves   │        │ janela winit + wgpu           │
│ (em breve)                   │        │ áudio cpal · controle gilrs   │
└──────────────────────────────┘        │ core libretro (bsnes, ...)    │
                                        └───────────────────────────────┘
```

O jogo roda numa janela nativa, fora da webview, para ter latência baixa e acesso direto
à GPU (Metal no macOS, Vulkan no Linux, DX12 no Windows).

| Crate | O que faz |
|---|---|
| `crates/arkan-libretro` | Carrega um core libretro, roda frames, converte vídeo para RGBA8, coleta áudio, save state e SRAM |
| `crates/arkan-run` | Prova de conceito: janela, renderização com scanlines opcionais, áudio com controle de taxa dinâmico, teclado e controle |

## Rodando a prova de conceito

### macOS

```sh
xcode-select --install                     # ferramentas de linha de comando, se ainda não tiver
curl https://sh.rustup.rs -sSf | sh        # Rust

git clone https://github.com/Aleffelisberto/arkan && cd arkan
scripts/fetch-core.sh bsnes                # baixa cores/bsnes_libretro.dylib do buildbot do libretro
python3 scripts/make-test-rom.py           # gera arkan-test.sfc (tela vermelha, só para testar)

cargo run --release -p arkan-run -- --core cores/bsnes_libretro.dylib --rom arkan-test.sfc
```

Depois troque `--rom` por um jogo homebrew de SNES que o autor libera para download.

### Linux

Igual ao macOS, com as bibliotecas de áudio e de controle:

```sh
sudo apt install libasound2-dev libudev-dev pkg-config
```

Sem elas, dá para compilar sem áudio e controle: `cargo run -p arkan-run --no-default-features -- ...`

### Controles

| Tecla | SNES | Tecla | Ação |
|---|---|---|---|
| setas | direcional | F2 | salvar estado |
| Z / X | B / A | F4 | carregar estado |
| A / S | Y / X | F3 | scanlines |
| Q / W | L / R | F5 | reset |
| Enter | Start | F11 | tela cheia |
| Backspace | Select | Esc | sair (grava o save do cartucho) |

Controles (DualSense, Xbox, 8BitDo...) são detectados automaticamente.

### Diagnóstico

```sh
arkan-run --core cores/bsnes_libretro.dylib --probe
arkan-run --core cores/bsnes_libretro.dylib --rom arkan-test.sfc --headless 120
```

O modo `--headless` roda sem janela, testa salvar e carregar estado e grava o último frame
em `arkan-data/saves/<jogo>.ppm`. É o que a CI roda em macOS e Linux.

## Licença

GPL-3.0-or-later. Os cores libretro têm licenças próprias e são baixados separadamente.
