# Arkan

Hub de emuladores para macOS, Linux e Windows: biblioteca bonita, configuração automática
pelo hardware e navegação completa por controle, do sofá ou da mesa.

A v1 cobre **SNES**, **PS1**, **PS2**, **N64** e **GBA**. O Arkan não distribui jogos: você importa os seus, e o hub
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
| `crates/arkan-libretro` | Carrega um core libretro, roda frames, converte vídeo para RGBA8, coleta áudio, save state e SRAM; contexto Vulkan para cores que renderizam pela GPU |
| `crates/arkan-run` | Runtime: janela, renderização com scanlines opcionais, áudio com controle de taxa dinâmico, teclado e controle. Abre `.sfc`, `.smc`, `.zip` e `.7z` |
| `crates/arkan-library` | Biblioteca: varre pastas, identifica jogos pelo CRC32 (padrão No-Intro), monta títulos e nomes de capa |
| `crates/arkan-hub` | Servidor local que serve a interface e abre o `arkan-run` |
| `crates/arkan-app` | App de janela própria (tao + WebView do sistema): mostra o hub sem navegador e faz o jogo abrir em cima da mesma janela |
| `crates/arkan-cheevos` | RetroAchievements (modo casual) sobre a rcheevos: login por token, conquistas durante o jogo (também sem internet, enviadas depois) e o retrato que a tela "Conquistas" do hub mostra |
| `crates/arkan-pad` | Lê direto pelo HID os controles que o macOS lê errado: Pro Controller e controles no modo Switch (como o GameSir Nova Lite) |
| `apps/hub` | Interface do hub (Svelte 5 + Vite) |

## Baixar (macOS)

As versões ficam em [Releases](https://github.com/Aleffelisberto/arkan/releases): baixe o
`.dmg`, arraste o Arkan para Aplicativos e, na primeira vez, libere em Ajustes do Sistema ›
Privacidade e Segurança › Abrir Mesmo Assim (o app ainda não é notarizado pela Apple). Precisa
de Apple Silicon. Os emuladores de PS2 e N64 já vêm dentro, com os ajustes do Arkan.

Para publicar uma versão: `git tag v0.2.0 && git push origin v0.2.0`. O fluxo
`.github/workflows/release.yml` monta o app num macOS 15 (para abrir em mais Macs), compila os
cores, gera o `.dmg` e cria a Release. Rodando o fluxo à mão, o `.dmg` fica como artefato.

## App (macOS)

Para compilar você mesmo, com Xcode Command Line Tools, Rust, Node e Homebrew instalados:

```sh
scripts/macos-app.sh --install           # monta target/Arkan.app e copia para ~/Applications
scripts/macos-app.sh --cores --dmg       # com os cores de PS2/N64 dentro, e o .dmg
```

O `Arkan.app` abre o hub numa janela própria (WebView do sistema, sem navegador) e leva junto o
hub, o runtime, a interface e o MoltenVK, então o PS2 não depende do Homebrew depois de montado.
O jogo abre exatamente em cima da janela do app, no mesmo tamanho e lugar; o app sai da frente
enquanto você joga e volta quando o jogo fecha. Fechar o app (Cmd+Q) encerra o hub junto.
Os dados continuam em `~/Library/Application Support/arkan`. `ARKAN_DATA` e `ARKAN_PORT` abrem o
app com outra pasta de dados e outra porta (testes).

O logo fica em `assets/`: `logo.svg` (a marca), `logo-wordmark.svg` (marca + nome),
`icon.svg` (ícone do app, também usado na aba do hub) e `Arkan.icns`, gerado do `icon.svg` em
todos os tamanhos com `iconutil`.

## Rodando o hub (versão no navegador)

Sem o app, o hub roda numa janela do Chrome/Chromium em modo app, servida por um servidor
local. Nada é instalado no sistema.

```sh
cd apps/hub && npm install && npm run build && cd ../..
cargo build --release -p arkan-run -p arkan-hub   # no Linux sem libasound/libudev: -p arkan-run --no-default-features
./target/release/arkan-hub
```

Na primeira vez, adicione uma pasta com jogos (`~/Downloads`, `~/Jogos`...). Os emuladores
(bsnes no SNES, SwanStation no PS1, ParaLLEl PS2 no PS2, Mupen64Plus-Next no N64, mGBA no GBA) são baixados do buildbot do libretro no primeiro jogo de cada
console. Para PS1, deixe a BIOS (ex.: `SCPH1001.BIN`) numa das pastas: o Arkan copia para a pasta de dados.
O mesmo vale para a BIOS do PS2 (o `.bin` de 4 MB). O PS2 renderiza pela GPU com Vulkan: no macOS,
rode `scripts/macos-vulkan.sh` uma vez (instala o MoltenVK pelo Homebrew e o deixa onde o core procura). No Mac, rode também `scripts/build-ps2-core.sh`: compila o core de PS2 com um ajuste que tira as
quedas de fps do MoltenVK em efeitos como as orbs do God of War, e `scripts/build-n64-core.sh`,
que tira as travadas do N64 acima da resolução nativa (veja `docs/decisoes.md`). As capas vêm do libretro-thumbnails.
Os dados ficam em `~/.local/share/arkan` (Linux) ou `~/Library/Application Support/arkan` (macOS).

Controles no hub: setas, Enter, Esc, Q/E troca o console; ou controle (A, B, LB/RB). No
controle, A num campo de texto abre um teclado na tela.

O que o hub faz além de abrir jogos:

- **Continuar de onde parou:** ao sair de um jogo, o Arkan grava um estado (`saves/<jogo>.auto.state`)
  e o próximo "Continuar" volta exatamente ali. "Começar do início" ignora esse estado.
- **Remapear botões:** Ajustes › Controles, teclado e controle (`controls.json` na pasta de dados).
- **Sincronizar saves** entre computadores: Ajustes › Sincronização, com uma pasta que já é
  sincronizada (Dropbox, iCloud Drive, Syncthing). Leva saves, save states e memory cards do
  PS2; ao abrir o hub e antes e depois de cada jogo, fica o arquivo mais novo e o outro vai para
  `sync-backup/`.
- **Resolução do PS2** (nativa, 2×, 4×, 8×) em Ajustes › Vídeo, e **por jogo** no cartão do
  jogo ou no menu durante o jogo (Esc › Resolução). O core só aplica a resolução ao carregar,
  então trocar no menu grava o ponto e reabre o jogo exatamente ali. O mesmo vale para o
  patch de widescreen 16:9 (quando a base do core tem um para o jogo). Os ajustes de cada jogo
  ficam em `games/<jogo>.json`, que também aceita opções do core (`"options": {...}`).
- **Forçar fechar** um jogo travado, na tela "Jogando".
- **Resolução interna** no PS1 (até 5×, com PGXP), N64 (2× e 4×) e PS2 (até 4×), no geral
  ou por jogo, em Ajustes › Vídeo, na capa do jogo ou no menu do jogo.
- **Imagem nítida nos consoles 3D** (PS1, N64, PS2): bicúbico com realce de borda em vez de
  repetir pixels, em Ajustes › Vídeo ou no menu do jogo.
- **Realce nos consoles 3D**: FXAA (tira o serrilhado e a trama do dithering) e cores mais
  vivas, feitos pelo Arkan na resolução do jogo. No PS2, também texturas nítidas (filtro
  anisotrópico 16×) e blending de precisão alta.
- **Qualquer controle que o jogo lê também navega no hub**: o hub lê os controles por conta
  própria, porque o Chrome do Mac não mostra todos (ex.: GameSir Nova Lite no modo Android).
- **Filtros do SNES e do GBA**: suave (pixels nítidos e todos do mesmo tamanho, o padrão),
  TV de tubo no SNES, tela LCD no GBA, ou o pixel cru. No GBA, as cores podem imitar a tela
  do aparelho (ligado por padrão).
- **Capas guardadas no disco** (`covers/`): a biblioteca abre sem internet.

O servidor só escuta em 127.0.0.1 e só aceita comandos da própria página (origem do hub e um
token aleatório por execução, embutido no `index.html`). Para desenvolver a interface com o Vite:
`arkan-hub --no-open --token dev` e `ARKAN_TOKEN=dev npm run dev`.

## Rodando só o runtime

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
| Backspace | Select | Esc | menu do Arkan (pausa) |
| E / R | L2 / R2 (Z do N64) | | |
| I J K L | analógico direito (botões C do N64) | | |

No N64 as setas e o analógico esquerdo do controle movem o analógico do console; o A do N64
fica no Z e o B no A, como no RetroArch.

Controles (DualSense, Xbox, 8BitDo...) são detectados automaticamente. No controle, o menu abre
pelo botão central (Guide/PS/Home) ou Start + Select; Select + RB salva o estado e Select + LB
carrega (o RB/LB do atalho não chega ao jogo). O controle vibra quando o jogo pede (PS1, PS2
e o Rumble Pak do N64). No Mac funciona com Pro Controller e controles no modo Switch (como o
GameSir Nova Lite), DualShock 4 e DualSense por cabo ou receptor; o modo Android dos GameSir
não tem vibração. No modo Switch, o Arkan decodifica o controle por conta própria (o macOS
lê os botões errado nesse modo); `cargo run --release -p arkan-pad --example pad-events` mostra
o que ele está lendo. Desliga em Ajustes ou no menu do jogo, e
`arkan-run --rumble-test` testa sem jogo.

O Arkan grava sozinho o ponto de "Continuar" a cada 5 minutos (`ARKAN_AUTOSAVE_SECS` muda o
intervalo) e ao sair. O ponto da sessão anterior fica guardado: se algo der errado, o card
"Tempo de jogo" do hub tem "Ponto anterior", que troca os dois (apertar de novo desfaz).

O menu do Arkan pausa o jogo e tem continuar, salvar e carregar estado, reiniciar, scanlines,
tela cheia e sair para o Arkan (gravando o save do cartucho). Trocar de janela também pausa.

Os botões acima são o padrão; dá para trocar no hub (Ajustes › Controles), e o runtime lê
`controls.json` ao abrir o jogo.

### Diagnóstico

```sh
arkan-run --core cores/bsnes_libretro.dylib --probe
arkan-run --core cores/bsnes_libretro.dylib --rom arkan-test.sfc --headless 120
```

`--options` lista as opções do core com os valores aceitos (com `--rom`, as do jogo).
`ARKAN_FPS=1` imprime a cada 5 s quantos frames foram emulados e desenhados e quanto tempo
cada um levou. `--headless <n> --resume` mede a partir do ponto em que você parou.

O modo `--headless` roda sem janela, testa salvar e carregar estado e grava o último frame
em `arkan-data/saves/<jogo>.ppm`. É o que a CI roda em macOS e Linux.

## Licença

GPL-3.0-or-later. Os cores libretro têm licenças próprias e são baixados separadamente.
