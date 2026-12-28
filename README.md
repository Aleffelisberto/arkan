<p align="center">
  <img src="assets/icon-1024.png" width="148" alt="Logo do Arkan">
</p>

<h1 align="center">Arkan</h1>

<p align="center">
  <b>Seus jogos antigos, com cara de console novo.</b><br>
  Super Nintendo, PlayStation, PlayStation 2, Nintendo 64, Game Boy Advance e PSP numa biblioteca bonita,<br>
  pronta para jogar no sofá com controle ou na mesa com teclado.
</p>

<p align="center">
  <b>Beta</b> · download pronto só para Mac com Apple Silicon · Linux e Windows compilando pelo código
</p>

<p align="center">
  <a href="https://github.com/Aleffelisberto/arkan/releases/latest"><b>⬇ Baixar para Mac</b></a>
  &nbsp;·&nbsp;
  <a href="CONTRIBUTING.md">Quero ajudar</a>
  &nbsp;·&nbsp;
  <a href="docs/decisoes.md">Por que é assim?</a>
</p>

---

> **O Arkan está em beta.** Estamos no começo: testando funções, corrigindo bugs e ajustando o
> Arkan aos jogos, então algo pode mudar ou falhar de uma versão para outra. Por enquanto, o
> download pronto é só o `.dmg` para Mac com Apple Silicon. No Linux e no Windows dá para
> compilar e rodar pelos scripts ([veja como](#compilando-você-mesmo)); os downloads prontos
> para eles chegam depois. Achou um bug?
> [Conte numa issue](https://github.com/Aleffelisberto/arkan/issues/new/choose).

<p align="center">
  <img src="docs/imagens/navegando.webp" width="880" alt="Navegando pela biblioteca do Arkan com o teclado: os jogos passam um a um e as abas trocam de console">
</p>

## O que é isso?

O Arkan é um hub de emuladores que tenta parecer o menu de um console moderno, e não uma
planilha de configurações. Você mostra onde estão seus jogos, ele encontra cada um, coloca as
capas e deixa tudo pronto. Abriu, jogou. Fechou, ele lembra onde você parou.

Por baixo ele usa emuladores libretro consagrados (bsnes, SwanStation, PCSX2, Mupen64Plus-Next,
mGBA e PPSSPP) e já vem com os ajustes que a gente descobriu no caminho, para você não precisar abrir
fórum nenhum.

> O Arkan não vem com jogos e não baixa jogos comerciais. Use os seus.

## Por que o Arkan?

É como ter um console moderno dos jogos antigos no seu computador: você liga, escolhe o jogo
com o controle e joga. O Arkan cuida de tudo o que antes pedia tutorial e fórum.

O RetroArch é poderoso, mas é uma central de configurações. ES-DE, Batocera e LaunchBox são
vitrines bonitas que abrem outro programa para jogar. O OpenEmu é simples, mas pensado para
mouse e teclado, e só no Mac. O Arkan junta o que eles têm separado:

- **Zero configuração de verdade.** Ele acha os jogos até pelo conteúdo (nome ou extensão
  errados não atrapalham), pega a BIOS sozinho, baixa as capas, recomenda a resolução para a
  sua tela e liga os ajustes que cada jogo precisa, mostrando o porquê.
- **Do menu ao jogo, é o mesmo console.** O menu durante o jogo é do próprio Arkan, com o mesmo
  visual e o mesmo controle; o "Continuar" volta exatamente onde você parou; ⌂ três vezes abre
  o Arkan; dá para mudar o volume do computador e ver a bateria do controle sem sair do sofá.
- **Feito para quem joga, não para quem configura.** Em português, sem jargão, tudo pelo
  controle (ou teclado, ou mouse) e sem janelas do sistema no caminho.
- **Controles do mundo real.** Trata o que os outros ignoram, como controles no modo Switch
  que mandam bateria falsa ou botões trocados, e a zona morta dos analógicos.
- **PS2 que roda bem no Mac com Apple Silicon,** com o emulador já dentro do app e ajustes de
  desempenho.
- **Extras de console moderno:** conquistas (RetroAchievements, até sem internet), saves em
  vários computadores, jogos livres para baixar e proteção de tela com os seus jogos.

<table>
  <tr>
    <td width="50%"><img src="docs/imagens/inicio.jpg" alt="Tela inicial com os jogos em fila, separados por console"></td>
    <td width="50%"><img src="docs/imagens/menu-do-jogo.jpg" alt="Menu do Arkan aberto por cima de um jogo de GBA: salvar, carregar, volume e filtros"></td>
  </tr>
  <tr>
    <td align="center"><sub>A biblioteca: escolha o console e o jogo pelo controle</sub></td>
    <td align="center"><sub>Durante o jogo, o botão central abre o menu do Arkan</sub></td>
  </tr>
  <tr>
    <td colspan="2"><img src="docs/imagens/descobrir.jpg" alt="Tela Descobrir com a curiosidade do dia e jogos livres para baixar"></td>
  </tr>
  <tr>
    <td colspan="2" align="center"><sub>Descobrir: jogos feitos por fãs, de graça, que entram na biblioteca com um botão</sub></td>
  </tr>
</table>

<sub>As imagens usam só jogos livres do Descobrir (Anguna, Skyland, Styx…).</sub>

## O que ele faz

- 🎮 **Controle em tudo.** O hub inteiro navega pelo controle (ou teclado, ou mouse). DualSense,
  Xbox, 8BitDo, Pro Controller, GameSir… e vibra quando o jogo pede.
- 👥 **Jogar junto no sofá.** Cada controle ligado é um jogador: até 4 no N64 e 2 no SNES, PS1 e
  PS2. Dá para trocar quem é quem pelo menu do jogo.
- ⏯️ **Continuar de onde parou.** Saiu no meio da fase? O "Continuar" volta exatamente ali. Se
  algo der errado, o ponto anterior fica guardado.
- 🖼️ **Capas e tempo de jogo.** As capas vêm sozinhas e ficam salvas para abrir sem internet.
- ✨ **Imagem caprichada.** Resolução maior no PS1, N64, PS2 e PSP, widescreen no PS2 quando o jogo
  permite, imagem nítida, menos serrilhado, TV de tubo no SNES e tela de LCD no GBA.
- 🛠️ **Ajustes por jogo.** Tem jogo que precisa de um jeitinho para rodar bem. O Arkan liga
  sozinho e mostra o porquê (dá para desligar). A lista mora em
  [`compat/jogos.toml`](compat/jogos.toml).
- 🏆 **RetroAchievements.** Conquistas durante o jogo, até sem internet (elas sobem depois).
- ☁️ **Saves em vários computadores.** Aponte uma pasta do Dropbox, iCloud ou Syncthing e os
  saves andam junto.
- 🛋️ **Cara de console.** Abre em tela cheia com uma abertura curtinha, tem menu rápido no
  botão central (repouso, sair, atalhos), proteção de tela com os seus jogos e até um
  navegador de pastas que anda com o controle. Segure o botão central durante o jogo para ver
  todos os atalhos.
- 🔋 **Fica de olho na bateria** do notebook e avisa antes de acabar.

## Começando

### No Mac (o jeito fácil)

1. Baixe o `.dmg` da [última versão](https://github.com/Aleffelisberto/arkan/releases/latest)
   e arraste o Arkan para Aplicativos.
2. Na primeira vez o macOS vai desconfiar (o app ainda não é notarizado pela Apple): vá em
   **Ajustes do Sistema › Privacidade e Segurança › Abrir Mesmo Assim**.
3. Abra o Arkan, escolha a pasta onde estão seus jogos e pronto.

Precisa de um Mac com Apple Silicon. Os emuladores de PS2 e N64 já vêm dentro; os outros (PSP
incluído) são baixados sozinhos no primeiro jogo de cada console.

**PS1 e PS2 pedem a BIOS do console.** Deixe o arquivo numa das suas pastas de jogos (no PS1,
algo como `SCPH1001.BIN`; no PS2, o `.bin` de 4 MB) e o Arkan acha e guarda sozinho. O PSP não precisa de BIOS.

### No Linux e no Windows

Durante o beta ainda não tem download pronto (ele chega depois), mas dá para compilar e rodar
pelos scripts (veja [Compilando você mesmo](#compilando-você-mesmo)).
O hub abre numa janela do Chrome, Chromium ou Edge. O Windows é o sistema menos testado: se
algo der errado, [conte numa issue](https://github.com/Aleffelisberto/arkan/issues/new/choose).

## Controles

No hub: direcional ou setas para andar, **A**/Enter para escolher, **B**/Esc para voltar,
**LB**/**RB** (ou Q/E) para trocar de console. Num campo de texto, o A abre um teclado na tela.

Durante o jogo, o **botão central** do controle (ou Esc) pausa e abre o menu do Arkan: salvar,
carregar, filtros, resolução, conquistas e sair. Atalhos rápidos: **Select + RB** salva,
**Select + LB** carrega e **Select + Y** (△ no PlayStation) liga e desliga a tela cheia, no
jogo e no hub. Nada de levantar do sofá.

<details>
<summary>Teclado durante o jogo</summary>

| Tecla | Console | Tecla | Ação |
|---|---|---|---|
| setas | direcional | F2 | salvar estado |
| Z / X | B / A | F4 | carregar estado |
| A / S | Y / X | F3 | scanlines |
| Q / W | L / R | F5 | reiniciar |
| Enter | Start | F11 | tela cheia |
| Backspace | Select | Esc | menu do Arkan |
| E / R | L2 / R2 (Z do N64) | | |
| I J K L | analógico direito (botões C do N64) | | |

Tudo isso dá para trocar em **Ajustes › Controles**.
</details>

## Compilando você mesmo

Você vai precisar de [Rust](https://rustup.rs), Node 22 e Python 3, e mais:

- **Mac:** Xcode Command Line Tools e Homebrew (o MoltenVK do PS2 e do PSP vem dele).
- **Linux:** `sudo apt install libasound2-dev libudev-dev pkg-config curl unzip`, o Chrome ou
  o Chromium (para a janela do hub) e um driver Vulkan para PS2, N64 e PSP (`mesa-vulkan-drivers`
  na maioria das placas).
- **Windows:** [Git for Windows](https://gitforwindows.org) (os scripts rodam no Git Bash), o
  Rust com o Visual Studio Build Tools (o `rustup` oferece instalar) e o Edge ou o Chrome.

```sh
git clone https://github.com/Aleffelisberto/arkan && cd arkan
cd apps/hub && npm install && npm run build && cd ../..
```

**App de Mac** (janela própria, igual ao da Release):

```sh
scripts/macos-app.sh --install            # monta o Arkan.app e copia para ~/Applications
scripts/macos-app.sh --cores --dmg        # com os emuladores de PS2/N64 dentro, e o .dmg
```

**Hub no navegador** (Mac, Linux ou Windows, abre numa janela do Chrome/Chromium/Edge):

```sh
cargo build --release -p arkan-run -p arkan-hub
./target/release/arkan-hub
```

No Mac, para o PS2 fora do app, rode uma vez `scripts/macos-vulkan.sh` (MoltenVK) e
`scripts/build-ps2-core.sh` / `scripts/build-n64-core.sh` (os cores com os nossos ajustes de
desempenho).

**Só o jogo, sem hub** (bom para testar):

```sh
scripts/fetch-core.sh bsnes
python3 scripts/make-test-rom.py          # uma ROM de teste que mostra uma tela vermelha
# .dylib no Mac, .so no Linux, .dll no Windows
cargo run --release -p arkan-run -- --core cores/bsnes_libretro.dylib --rom arkan-test.sfc
```

Seus dados ficam em `~/Library/Application Support/arkan` (Mac), `~/.local/share/arkan`
(Linux) ou `%APPDATA%\arkan` (Windows). O registro do que aconteceu (bom para mandar junto
com um relato de bug) fica em `logs/hub.log` dentro dessa pasta, no app do Mac; com o hub no
navegador, ele sai no próprio terminal.

## Como funciona por dentro

```
 Arkan.app ─ janela com o hub (Svelte), servido por um servidor local
     └─ abre ─► arkan-run: o jogo numa janela nativa (wgpu), com áudio, controle e menu próprios
```

O jogo roda fora da webview para ter latência baixa e falar direto com a GPU (Metal no Mac,
Vulkan no Linux). O servidor do hub só escuta em `127.0.0.1` e só aceita comandos da própria
página.

| Pasta | O que tem |
|---|---|
| `apps/hub` | A interface (Svelte 5 + Vite) |
| `crates/arkan-hub` | Servidor do hub: biblioteca, capas, saves, abre os jogos |
| `crates/arkan-run` | O jogo: vídeo, áudio, controle, menu, vibração |
| `crates/arkan-libretro` | Fala com os emuladores libretro |
| `crates/arkan-library` | Acha e identifica os jogos; ajustes por jogo |
| `crates/arkan-cheevos` | RetroAchievements |
| `crates/arkan-pad` | Controles que o macOS lê errado |
| `crates/arkan-app` | O app de janela própria |
| `crates/arkan-watch` | Abre o Arkan pelo controle (⌂ três vezes) |

## Quer ajudar?

Opa, bora! O [`CONTRIBUTING.md`](CONTRIBUTING.md) tem o mapa do projeto, os fluxos mais comuns
(mudar a interface, consertar um jogo que roda com bug, mexer no menu) e o que conferir antes
da PR. Vai usar IA para abrir a PR? Tudo certo, só aponte ela para esse guia primeiro.

Achou um bug ou um jogo que roda estranho? [Abra uma issue](https://github.com/Aleffelisberto/arkan/issues/new/choose):
os modelos já perguntam o que ajuda (sistema, controle, console, jogo e o registro). Se você descobrir o ajuste que resolve, melhor ainda: ele vira uma linha em
[`compat/jogos.toml`](compat/jogos.toml) e todo mundo ganha.

Achou uma falha de segurança? Não abra issue pública: veja o [`SECURITY.md`](SECURITY.md).
Quem participa segue o [código de conduta](CODE_OF_CONDUCT.md).

## Licença

GPL-3.0-or-later. Os emuladores libretro têm licenças próprias; os que vão dentro do app do Mac
e as outras peças de terceiros estão listados em [`TERCEIROS.md`](TERCEIROS.md).
