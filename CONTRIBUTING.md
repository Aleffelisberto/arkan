# Como contribuir com o Arkan

Valeu por querer ajudar! Este guia junta tudo o que você precisa para mexer no Arkan e abrir
uma PR, seja escrevendo à mão ou com uma IA (Claude, Codex, Cursor…). Se você usa IA, peça para
ela ler este arquivo inteiro antes de começar: as regras daqui valem para ela também.

- [Mapa do projeto](#mapa-do-projeto)
- [Preparando a máquina](#preparando-a-máquina)
- [Rodando](#rodando)
- [Fluxos comuns](#fluxos-comuns)
- [Testando sem bagunçar seus dados](#testando-sem-bagunçar-seus-dados)
- [Antes de abrir a PR](#antes-de-abrir-a-pr)
- [Estilo](#estilo)
- [Para quem abre PR com IA](#para-quem-abre-pr-com-ia)
- [Versões e releases](#versões-e-releases)

## Mapa do projeto

O Arkan tem duas metades que conversam por linha de comando:

```
 Arkan.app (arkan-app: janela tao + WebView)
   └─ arkan-hub   servidor local em 127.0.0.1 (tiny_http) + interface Svelte (apps/hub)
        └─ abre ─► arkan-run   o jogo: janela winit + wgpu, áudio, controle, menu, core libretro
```

| Onde | O que mora lá |
|---|---|
| `apps/hub` | Interface do hub (Svelte 5 + Vite). Quase tudo está em `src/App.svelte`; estilos em `src/app.css`; chamadas ao servidor em `src/lib/api.ts` |
| `crates/arkan-hub` | Servidor do hub: rotas `/api/*`, biblioteca, capas, sincronização, abre o `arkan-run` |
| `crates/arkan-run` | Runtime do jogo: vídeo (`video.rs`), áudio, entrada (`input.rs`), menu do jogo (`menu.rs`, desenhado pelo próprio runtime com `overlay.rs`), vibração, bateria |
| `crates/arkan-libretro` | Carrega o core libretro, converte vídeo, save state, contexto Vulkan para PS2/N64/PSP |
| `crates/arkan-library` | Varre pastas, identifica jogos (CRC32, código do disco), ajustes por jogo e a lista de compatibilidade |
| `crates/arkan-cheevos` | RetroAchievements (modo casual) sobre a rcheevos |
| `crates/arkan-pad` | Leitura HID dos controles que o macOS lê errado (modo Switch) |
| `crates/arkan-app` | O app de janela própria que embrulha o hub |
| `crates/arkan-watch` | Ouve o controle com o Arkan fechado: ⌂ três vezes abre o Arkan |
| `compat/jogos.toml` | Ajustes automáticos por jogo (ver [fluxo](#um-jogo-roda-com-bug)) |
| `patches/` | Ajustes nos cores de PS2 e N64 aplicados pelos scripts de build |
| `scripts/` | Montar o app, baixar e compilar cores, gerar a ROM de teste |
| `docs/decisoes.md` | **Por que** as coisas são como são. Leia a seção do que você vai mexer |
| `docs/prototype` | Protótipo da interface que deu origem ao visual |

Dados do usuário: `~/Library/Application Support/arkan` (macOS), `~/.local/share/arkan`
(Linux) ou `%APPDATA%\arkan` (Windows). Lá ficam `config.json`, `video.json`, `controls.json`, `games/<jogo>.json`, `saves/`,
`covers/`, BIOS, cores baixados e, no app do Mac, o registro em `logs/hub.log` (com o hub no
navegador, o registro sai no terminal).

## Preparando a máquina

- Rust estável (`rustup`), Node 22, Python 3.
- macOS: Xcode Command Line Tools e Homebrew (para o MoltenVK do PS2 e do PSP).
- Linux: `sudo apt install libasound2-dev libudev-dev pkg-config curl unzip`, Chrome ou
  Chromium e um driver Vulkan (`mesa-vulkan-drivers`) para PS2, N64 e PSP.
- Windows: Git for Windows (os scripts rodam no Git Bash), Rust com o Visual Studio Build
  Tools, Edge ou Chrome. Python pelo instalador oficial ou `winget install Python.Python.3.12`.

```sh
git clone https://github.com/Aleffelisberto/arkan && cd arkan
cd apps/hub && npm install && cd ../..
scripts/fetch-core.sh bsnes            # core de SNES para testar
python3 scripts/make-test-rom.py       # gera arkan-test.sfc (uma tela vermelha)
```

## Rodando

Os exemplos usam `.dylib` (Mac); no Linux é `.so` e no Windows, `.dll`.

| Quero… | Comando |
|---|---|
| Só o jogo | `cargo run --release -p arkan-run -- --core cores/bsnes_libretro.dylib --rom arkan-test.sfc` |
| O hub no navegador | `cd apps/hub && npm run build && cd ../.. && cargo run --release -p arkan-hub` |
| A interface com recarga ao vivo | `arkan-hub --no-open --token dev` e, em outro terminal, `cd apps/hub && ARKAN_TOKEN=dev npm run dev` |
| O app de verdade (macOS) | `scripts/macos-app.sh` (monta `target/Arkan.app`); `--cores` põe PS2/N64 dentro; `--install` copia para `~/Applications` |

Variáveis que ajudam a testar:

| Variável | Para quê |
|---|---|
| `ARKAN_DATA=<pasta>` / `ARKAN_PORT=<porta>` | App com outra pasta de dados e outra porta |
| `ARKAN_FPS=1` | Imprime fps e tempo por frame a cada 5 s |
| `ARKAN_MENU=<s>` | Abre o menu do jogo sozinho depois de `s` segundos (capturas de tela) |
| `ARKAN_MENU_CHEEVOS=1` | Junto com o anterior, já abre a lista de conquistas |
| `ARKAN_AUTOQUIT=<s>` | Fecha o jogo sozinho |
| `ARKAN_AUTOSAVE_SECS=<s>` | Intervalo do ponto de "Continuar" (padrão 300) |
| `ARKAN_LOG=debug` | Mais log dos cores |
| `ARKAN_PAD_DEBUG=1` / `ARKAN_PAD_LOG=1` | O que o controle está mandando |
| `ARKAN_RA_OFFLINE=1` | RetroAchievements sem internet |

Diagnóstico do runtime: `arkan-run --core <core> --probe`, `--options` (opções do core),
`--headless <frames>` (sem janela, é o que a CI roda) e `--rumble-test`.

## Fluxos comuns

### Mudar a interface do hub

1. Edite `apps/hub/src/App.svelte` e `apps/hub/src/app.css`.
2. Toda tela precisa funcionar com **controle, teclado e mouse**. Elementos focáveis levam
   `data-f`; a navegação por direcional anda entre eles.
3. Pense como console: nada de diálogos do sistema (Finder, alertas) no caminho principal,
   e todo lugar tem volta pelo controle (B). Veja "Modo console" em `docs/decisoes.md`.
4. Texto para o jogador em português do Brasil, simples e sem jargão (nada de ".chd",
   "core" ou "subpasta" em tela principal).
5. A tela é desenhada em 1280×720 e escalada; confira nesse tamanho.
6. `cd apps/hub && npm run check && npm run build`.

### Nova rota no servidor

Rotas ficam no `match` de `handle()` em `crates/arkan-hub/src/main.rs`. Toda rota que muda
algo é `POST` e já passa pela checagem de origem e token. Do lado da interface, adicione a
chamada em `apps/hub/src/lib/api.ts`. O estado que a interface lê vem de `state_json()`.

### Mudar o menu do jogo

O menu é desenhado pelo `arkan-run` (não é HTML): itens em `menu.rs` (`Action`, `Item`),
lógica em `main.rs` (`items` monta a lista, `act` executa). Para ver o resultado:
`ARKAN_MENU=2 cargo run --release -p arkan-run -- --core cores/bsnes_libretro.dylib --rom arkan-test.sfc`.

### Um jogo roda com bug

1. Procure o bug no emulador original (para PS2, o PCSX2) e na internet: quase sempre já
   tem issue aberta.
2. Teste opções até achar o que resolve (`arkan-run --options` lista as do core). Meça o fps
   com `ARKAN_FPS=1`.
3. Adicione uma entrada em `compat/jogos.toml` com `reason` em linguagem de jogador e o
   link da issue. O cabeçalho do arquivo explica cada campo.
4. Na PR, conte o que testou e os números de fps.

O jogador vê o ajuste no menu e na tela do jogo e pode desligá-lo, então seja honesto no
`fix` e no `reason`.

### Console novo ou core novo

Converse antes numa issue: isso mexe em `arkan-library` (formatos e identificação), no hub
(filtros, textos, tela de console vazio) e no runtime (mapa de botões, opções do core).

## Testando sem bagunçar seus dados

**Nunca** teste um build em desenvolvimento com a sua pasta de dados real: um jogo aberto em
teste grava o ponto de "Continuar" por cima do seu. Use sempre uma pasta separada:

```sh
ARKAN_DATA=/tmp/arkan-teste ARKAN_PORT=7879 target/Arkan.app/Contents/MacOS/arkan-app
cargo run --release -p arkan-run -- --data /tmp/arkan-teste --core ... --rom ...
```

Ler a sua pasta real (copiar um save, olhar um JSON) tudo bem; escrever nela, não.

## Antes de abrir a PR

O mesmo que a CI roda (nos três sistemas):

```sh
cargo test --workspace
cargo clippy --workspace          # a CI roda, mas não falha com aviso: não aumente o número
cd apps/hub && npm run check && npm run build
```

E mais:

- **Testou de verdade?** Mudança visual pede captura de tela na PR. Mudança de jogo pede o
  nome do jogo e o que você viu.
- **Decisão nova?** Registre em `docs/decisoes.md`, na seção certa: o que foi decidido e por
  quê. É o lugar que evita que alguém desfaça a sua escolha sem saber.
- **Mudou o que o usuário faz?** Atualize o `README.md`.
- Uma PR por assunto. Se ficou grande, divida.

Descrição da PR: o que muda para quem joga, como testou, e capturas quando for visual. O
modelo de PR já traz essa lista.

## Relatando bugs

Use os modelos em [Issues › New issue](https://github.com/Aleffelisberto/arkan/issues/new/choose):
"Algo deu errado" para bugs do Arkan e "Um jogo roda com problema" para jogos específicos.
Nunca anexe ROMs, BIOS ou links para eles. Falha de segurança vai pelo [`SECURITY.md`](SECURITY.md).

## Estilo

- Código em inglês nos nomes; **comentários, commits, textos e docs em português**.
- Comentários explicam o porquê, não o quê. Siga o tom dos que já existem.
- Mensagem de commit: uma linha curta no presente contando o efeito
  ("Jogo abre no mesmo espaço do hub em tela cheia"), corpo opcional.
- Siga o formato dos arquivos ao redor (linhas longas são normais aqui, até umas 140 colunas).
- Nada de dependência nova sem motivo forte; diga na PR por que ela é necessária.

## Para quem abre PR com IA

IA ajuda muito aqui, mas a PR é sua: você responde por ela. Algumas regras para o agente
(copie para o prompt se a sua ferramenta não ler este arquivo sozinha):

1. Leia este arquivo, o `README.md` e a seção de `docs/decisoes.md` do que vai mexer **antes**
   de escrever código.
2. Rode os testes e checagens da seção [Antes de abrir a PR](#antes-de-abrir-a-pr) e só diga
   que passou se passou de fato. Copie a saída quando falhar.
3. Use pasta de dados separada (`ARKAN_DATA`) para qualquer teste que abra o app ou um jogo.
4. Não inclua jogos comerciais, BIOS, cores compilados, chaves ou dados pessoais no repositório.
   O Arkan não distribui jogos.
5. Não reescreva o que não foi pedido: mudanças pequenas e focadas são revisadas mais rápido.
6. Não invente opção de core nem número de fps: teste ou deixe claro que não testou.
7. Textos para o jogador em português, sem termos técnicos.
8. Diga na descrição da PR que ela foi feita com ajuda de IA e qual ferramenta.

O `AGENTS.md` na raiz resume isso para os agentes que o leem automaticamente.

## Versões e releases

Só quem mantém o projeto publica. Uma tag `vX.Y.Z` dispara `.github/workflows/release.yml`,
que monta o app num macOS 15, compila os cores com os patches, gera o `.dmg` e cria a Release.
Por enquanto só sai o `.dmg` de Mac com Apple Silicon; Linux e Windows compilam pelo código.

O `main` é protegido: tudo entra por PR, com a CI passando nos três sistemas.
