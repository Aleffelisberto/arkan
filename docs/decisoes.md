# Decisões de produto e arquitetura

Registro das decisões tomadas antes do código, para consulta.

## Produto

- **Consoles da v1:** SNES e PS1.
- **Jogos:** o Arkan não baixa jogos comerciais. O usuário importa os próprios arquivos
  (identificados por hash contra as listas No-Intro e Redump) e o hub oferece um catálogo
  de homebrew liberado pelos autores.
- **Uso:** sofá (notebook ligado na TV, com controle) e mesa (mouse e teclado). Uma única
  interface que se adapta: com controle, foco grande e dicas de botões; com mouse, mais compacta.
- **Escopo da v1:** save states com miniatura, filtros CRT, RetroAchievements e
  sincronização de saves.
- **Sincronização:** uma pasta escolhida pelo usuário (Syncthing, Dropbox, Google Drive
  desktop). Sem servidor próprio.
- **Metadados e capas:** só fontes sem chave de API (libretro-thumbnails).
- **Distribuição:** gratuito e open source (GPL-3.0). macOS e Linux primeiro, Windows depois.

## Interface

- Visual preto e minimalista, fonte Geist / Geist Mono, pouca cor; animações sutis de
  fundo (gradiente que se move devagar, partículas) para a tela não parecer vazia.
- **Início:** último jogo em destaque com "Continuar", fileiras de jogos abaixo.
- **Troca de console:** seletor central no topo (Todos · SNES · PS1 · Homebrew), trocado
  com LB/RB no controle. Trocar de console muda o destaque, as fileiras e a cor de fundo.
- **Primeiro boot:** no estilo de console (logo, "pressione qualquer botão", três passos
  centralizados: sistema, biblioteca, controle), não de instalador.
- **Menu no jogo:** painel lateral, com o jogo visível ao fundo.
- Protótipo navegável: [`prototype/index.html`](prototype/index.html).

## Técnica

- **Hub:** Tauri + Svelte 5 + Vite. O CSS veio direto do protótipo, sem Tailwind.
- **Hub no navegador (ponte):** enquanto o Tauri não está pronto (e em máquinas sem as
  bibliotecas do WebKitGTK 4.1), o `arkan-hub` serve a mesma interface numa janela do
  Chrome/Chromium em modo app. As rotas `/api/*` viram comandos do Tauri depois.
- **Menu durante o jogo:** desenhado pelo próprio runtime (CPU + wgpu, fonte Geist embutida),
  não pela webview, para funcionar igual em qualquer sistema. Esc ou o botão central pausam.
- **Ajustes de vídeo:** um arquivo só (`video.json` na pasta de dados), lido e gravado pelo
  hub e pelo runtime.
- **Capas:** libretro-thumbnails pelo espelho no GitHub (thumbnails.libretro.com instável).
- **Runtime de jogo:** frontend libretro próprio em Rust, janela nativa com winit + wgpu.
  A webview não renderiza o jogo.
- **Controle:** lido no Rust (gilrs) e repassado à interface, porque o suporte a gamepad
  nas webviews (WebKitGTK principalmente) é instável. A interface tem um gerenciador de
  foco direcional próprio.
- **Cores:** bsnes (SNES) e SwanStation (PS1), ambos GPL. Snes9x foi descartado por proibir
  uso comercial; DuckStation, por mudar para uma licença que restringe redistribuição.
- **RetroAchievements:** via `rcheevos` (MIT, vendorizada em `crates/arkan-cheevos/rcheevos`,
  v12.5.0), com o `rc_client`. Regras conferidas em dezembro de 2026
  ([Hardcore Compliance Requirements](https://docs.retroachievements.org/general/hardcore-compliance-requirements.html)):
  - **Casual primeiro.** Qualquer emulador pode integrar em modo casual sem aprovação. O Arkan
    roda sempre com o hardcore desligado e não mostra a opção.
  - **Hardcore depois.** Exige o Arkan público há pelo menos 6 meses e aprovação por mensagem
    à conta RAdmin no site (não por GitHub/Discord). Antes disso, unlocks hardcore de clientes
    desconhecidos viram casual.
  - **Para o pedido de hardcore, falta:** bloquear carregar save state, rewind, câmera lenta,
    avanço de quadro e cheats em hardcore; reiniciar o jogo ao ligar o hardcore; checar
    sistemas e configurações de core permitidos (`rc_libretro_*`).
  - **User-Agent fixo:** `Arkan/<versão> (<SO>) <core>_libretro/<versão> rcheevos/<versão>`.
  - **Conta:** login com senha uma vez no hub; guardamos só usuário e token em
    `retroachievements.json` (0600) na pasta de dados. Próximo passo: chaveiro do sistema.
  - **Memória (SNES):** RAM do sistema em 0x000000 e RAM do cartucho em 0x020000, lidas direto
    do core (`retro_get_memory_data`).
  - **Ação pendente:** registrar o Arkan como cliente casual com a RAdmin
    (https://retroachievements.org/messages/create?to=RAdmin), com o User-Agent e o link do projeto.
