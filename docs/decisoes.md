# Decisões de produto e arquitetura

Registro das decisões tomadas antes do código, para consulta.

## Produto

- **Consoles da v1:** SNES, PS1, PS2, N64 e GBA.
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
- **PS1:** SwanStation com o renderizador por software (opção `swanstation_GPU_Renderer`),
  porque o Arkan ainda não dá contexto de GPU aos cores. Discos em `.zip` (cue + bin) são
  identificados pelo CRC32 da maior faixa, lido do cabeçalho do zip (igual ao Redump), e
  extraídos para `cache/<nome do zip>/` ao abrir. A BIOS (scph*.bin de 512 KB) é copiada das
  pastas do usuário para `system/`; o SwanStation escolhe a certa pelo conteúdo.
- **N64:** ParaLLEl N64 com o RDP angrylion e o RSP cxd4, os dois em software, pelo mesmo
  motivo do PS1. O Mupen64Plus-Next quebrou (core dumped) com esses plugins. O id é o CRC32
  na ordem .z64 (a do No-Intro), convertendo .v64 e .n64. Nomes do GoodN64 ("(U) (V1.2) [!]")
  viram nomes No-Intro ("(USA) (Rev 2)") para achar a capa. A janela usa ~240 linhas como
  base da escala, porque o core declara 480.
- **GBA:** mGBA (MPL 2.0), sem BIOS (usa a interna).
- **PS2:** ParaLLEl PS2 (fork do PCSX2) com o renderizador Vulkan. É o único core que
  recebe a GPU: o Arkan cria a instância e o device Vulkan (aceitando a negociação v1/v2 do
  libretro), entrega a `retro_hw_render_interface_vulkan` e copia cada frame de volta para
  a CPU, então janela, menu e scanlines são os mesmos dos outros consoles. A cópia custa
  pouco (God of War roda a ~97 fps sem janela num M1). No macOS o Vulkan é o MoltenVK, que o
  core procura em `<executável>/../Frameworks` (o `.app` vai levar ele em `Contents/Frameworks`).
  O OpenGL do macOS (4.1) não basta para o renderizador OpenGL do PCSX2.
  - BIOS (`.bin` de 4 MB) em `system/pcsx2/bios`; o core só a usa com a opção `pcsx2_bios`,
    que o runtime preenche sozinho.
  - Disco: `.iso`, `.chd`, `.cso`. O `SYSTEM.CNF` diz se `.iso`/`.cue` é PS1 (`BOOT`) ou PS2
    (`BOOT2`) e dá o código do jogo (SLUS-20946), que vira o id; no `.chd`, a tag `DVD ` dos
    metadados marca PS2.
  - Save state só depois de 5 s de jogo: salvar no primeiro segundo do boot trava o core.
  - Controle: analógicos e direcional separados (DualShock 2).
- **Opções dos cores:** o Arkan lê os padrões declarados pelos cores (`SET_VARIABLES` e
  core options v1/v2) e só sobrescreve as que fixa. Antes, toda opção não fixada chegava
  "vazia" ao core.
- **Analógico:** setas e analógico esquerdo viram o analógico do console só nos cores de N64;
  no resto continuam como direcional.
- **Pastas observadas:** o hub confere a cada 3 s uma assinatura das pastas (nome, tamanho e
  data dos arquivos) e reescaneia quando muda; jogos novos viram um aviso na interface.
  Polling em vez de inotify/FSEvents: igual nos três sistemas, sem dependência, e o custo é
  listar diretórios. Downloads pela metade (.part, .crdownload) não têm extensão de jogo.
- **Capas:** libretro-thumbnails pelo espelho no GitHub (thumbnails.libretro.com instável).
- **Runtime de jogo:** frontend libretro próprio em Rust, janela nativa com winit + wgpu.
  A webview não renderiza o jogo.
- **Controle:** lido no Rust (gilrs) e repassado à interface, porque o suporte a gamepad
  nas webviews (WebKitGTK principalmente) é instável. A interface tem um gerenciador de
  foco direcional próprio.
- **Cores:** bsnes (SNES), SwanStation (PS1) e ParaLLEl N64, GPL; mGBA, MPL 2.0. Snes9x foi descartado por proibir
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
    `retroachievements.json` (criado já com 0600 e gravado via arquivo temporário + rename) na pasta de dados. Próximo passo: chaveiro do sistema.
  - **Consoles:** SNES, PS1, N64, GBA e PS2, em modo casual. O console vem da extensão do
    arquivo (nos discos .cue/.bin, do core: PS2 se for o ParaLLEl PS2).
  - **Memória:** montada pelo `rc_libretro.c` da própria rcheevos (o mesmo código do
    RetroArch), a partir do mapa de memória do core (`SET_MEMORY_MAPS`) ou, sem mapa, dos
    blocos de `retro_get_memory_data`. Assim os endereços batem com os que os autores das
    conquistas testaram. Se o core não expõe nada, as conquistas ficam desligadas com aviso.
  - **Hash:** calculado pela rhash numa thread à parte, lendo o arquivo já extraído do zip.
    Discos .cue/.bin/.iso funcionam com o leitor de CD da rcheevos; .chd, .cso e .pbp ainda
    não (mostra um aviso em vez de mandar um hash errado).
  - **Rede:** uma thread por sessão atende as requisições em ordem, com tempo limite (10 s
    para conectar, 30 s para ler).
  - **Ação pendente:** registrar o Arkan como cliente casual com a RAdmin
    (https://retroachievements.org/messages/create?to=RAdmin), com o User-Agent e o link do projeto.

## Hub: segurança, sincronização e controles

- **Servidor local fechado para outros sites:** qualquer página aberta no navegador consegue
  mandar pedidos para 127.0.0.1. Por isso o hub confere o `Host` (contra DNS rebinding) e, em
  todo POST, a origem do próprio hub, o token aleatório da execução (vai num `<meta>` do
  index.html) e `Content-Type: application/json` (um formulário de outro site não consegue
  mandar). Arquivos estáticos só com componentes normais de caminho, dentro da pasta da interface.
- **Capas pelo hub:** `/api/cover` baixa do espelho do libretro-thumbnails no GitHub uma vez e
  guarda em `covers/` (nome do arquivo é um hash, nunca o nome do jogo). Capa inexistente fica
  marcada por um dia.
- **Sincronização de saves:** por pasta, sem servidor nosso. O usuário aponta uma pasta que o
  Dropbox/iCloud/Syncthing já sincroniza; o Arkan copia `saves/` e os memory cards do PS2 para
  `<pasta>/arkan/`. Ganha o arquivo mais novo (com 2 s de folga para relógios e sistemas de
  arquivos); o perdedor local vai para `sync-backup/<data>/`, nunca é apagado. Roda ao abrir o
  hub, antes de abrir um jogo e depois que ele fecha; nunca com jogo aberto.
- **Continuar de onde parou:** o runtime grava `saves/<jogo>.auto.state` ao sair (inclusive
  Cmd+Q) e `--resume` carrega esse estado; no PS2, só depois dos primeiros 300 frames (salvar
  ou carregar no começo do boot trava o core).
- **Remapeamento:** `controls.json` com botão libretro → tecla (nomes de `KeyboardEvent.code`,
  iguais aos do winit) e botão libretro → botão do gilrs. Esc, F1–F12 e o botão central ficam
  reservados para o Arkan. Na tela, trocar para uma tecla já usada troca as duas de lugar.
- **PS2 com Play!:** testado e descartado por enquanto: desenha com OpenGL, que o Arkan não
  oferece (só Vulkan e software).
- **Pendente:** apresentar o quadro Vulkan direto na wgpu (hoje o quadro do PS2 volta para a
  CPU a cada frame, o que custa alguns fps em 4× e 8×) e o app Tauri com o MoltenVK em
  `Contents/Frameworks`.
