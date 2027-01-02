# Decisões de produto e arquitetura

Registro das decisões tomadas antes do código, para consulta.

## Produto

- **Consoles da v1:** SNES, PS1, PS2, N64 e GBA. Depois veio o PSP (seção "PSP").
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

- Visual preto e minimalista, fonte Figtree (texto) e Geist Mono (números e atalhos), pouca cor; animações sutis de
  fundo (gradiente que se move devagar, partículas) para a tela não parecer vazia.
- **Início:** último jogo em destaque com "Continuar", fileiras de jogos abaixo.
- **Troca de console:** seletor central no topo (Todos · SNES · PS1 · Homebrew), trocado
  com LB/RB no controle. Trocar de console muda o destaque, as fileiras e a cor de fundo.
- **Primeiro boot:** no estilo de console (logo, "pressione qualquer botão", três passos
  centralizados: sistema, biblioteca, controle), não de instalador.
- **Menu no jogo:** painel lateral, com o jogo visível ao fundo.
- Protótipo navegável: [`prototype/index.html`](prototype/index.html).

## Técnica

- **Hub:** Svelte 5 + Vite. O CSS veio direto do protótipo, sem Tailwind. O plano inicial era
  o Tauri; no fim, o app do Mac usa tao + wry direto (ver "App nativo em vez do Tauri").
- **Hub no navegador:** no Linux e no Windows (e no Mac sem o app), o `arkan-hub` serve a mesma
  interface numa janela do Chrome/Chromium/Edge em modo app, falando com as rotas `/api/*`.
- **Menu durante o jogo:** desenhado pelo próprio runtime (CPU + wgpu, fonte Figtree embutida),
  não pela webview, para funcionar igual em qualquer sistema. Esc ou o botão central pausam.
- **Ajustes de vídeo:** um arquivo só (`video.json` na pasta de dados), lido e gravado pelo
  hub e pelo runtime.
- **PS1:** SwanStation. Na resolução nativa usa o renderizador por software; acima dela,
  o Vulkan (pelo contexto de GPU do Arkan) com escala interna e PGXP (corrige a geometria
  tremida e a textura torta dos jogos 3D). Jogos 2D não ganham nada com a escala. Discos em `.zip` (cue + bin) são
  identificados pelo CRC32 da maior faixa, lido do cabeçalho do zip (igual ao Redump), e
  extraídos para `cache/<nome do zip>/` ao abrir. A BIOS (scph*.bin de 512 KB) é copiada das
  pastas do usuário para `system/`; o SwanStation escolhe a certa pelo conteúdo.
- **N64:** Mupen64Plus-Next. Na nativa, RDP angrylion em software; em 2× e 4×, o
  paraLLEl-RDP (Vulkan) com upscaling (4× é pesado no M1). O build do ParaLLEl N64 para Mac
  não traz o paraLLEl-RDP, por isso a troca. O "core dumped" antigo do Mupen era do Arkan:
  passava `required_features` nulo ao `create_device` do core, e o recompilador do Mupen
  estraga os registradores d8–d15 (que o ABI manda preservar), então o Arkan chama
  `retro_run` por um trampolim que os salva. Saves e estados do ParaLLEl N64 podem não
  abrir no Mupen. No Mac, o paraLLEl-RDP travava 50 a 1000 ms a cada efeito novo (a cena do
  cavalo no título do Zelda, ~20 vezes): ele compila os shaders especializados em segundo
  plano e pergunta se já estão prontos com `FAIL_ON_PIPELINE_COMPILE_REQUIRED`, que o
  MoltenVK aceita e ignora, compilando na hora. O cache de shaders do macOS é compartilhado
  e pequeno, então isso voltava a cada sessão. O ubershader resolve, mas a 2× com janela
  cai para ~45 fps. `scripts/build-n64-core.sh` compila o core com
  `patches/n64/moltenvk-async-pipelines.patch`, que marca a flag como quebrada no Metal
  (como o core já faz na NVIDIA): com o cache frio, de 20 travadas para 0, e 78 → 105 fps. O id é o CRC32
  na ordem .z64 (a do No-Intro), convertendo .v64 e .n64. Nomes do GoodN64 ("(U) (V1.2) [!]")
  viram nomes No-Intro ("(USA) (Rev 2)") para achar a capa. A janela usa ~240 linhas como
  base da escala, porque o core declara 480.
- **GBA:** mGBA (MPL 2.0), sem BIOS (usa a interna). Cores corrigidas para a tela do
  aparelho por padrão (`mgba_color_correction=GBA`): os jogos foram pintados para uma tela
  escura e sem isso saem estourados num monitor.
- **Realce dos consoles 3D:** um passe a mais (`post.wgsl`) na resolução do jogo, antes de
  esticar: FXAA "lite" (5 + 4 leituras, só onde há contraste) e vibrance. Feito no Arkan e
  não no core para valer igual em PS1, N64 e PS2. No PS2 vêm junto, do core, o filtro
  anisotrópico 16× e o blending "High": na cena das orbs do God of War em 2×, 105 → ~95 fps
  sem janela e 60 cravados com janela.
- **Controles no hub:** o Chrome do macOS não expõe todo gamepad à página (um "HID gamepad"
  genérico não aparece em `getGamepads()`). O hub lê os controles com o gilrs, como o
  runtime, e a página pergunta em `/api/pad`; o Chrome fica como fonte extra. Direcionais
  que chegam como eixo (hat) viram os 4 botões no hub e no jogo. GameSir Nova Lite no Mac:
  só o modo Android (luz verde-clara; Menu + View por 2 s troca) funciona. O XInput não tem
  driver no macOS e o NS Pro manda lixo sem o handshake do Switch.
- **Filtros 2D (SNES, GBA):** num shader só (`blit.wgsl`), sem a cadeia de shaders do
  RetroArch. O padrão é o "sharp bilinear", que deixa todos os pixels do mesmo tamanho em
  escala quebrada (tela cheia) sem borrar. TV de tubo só no SNES (feixe gaussiano que
  engrossa no claro mais máscara de abertura, que some em janela pequena para não virar
  moiré) e grade de LCD só no GBA.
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
- **Cores:** bsnes (SNES), SwanStation (PS1), Mupen64Plus-Next (N64) e PPSSPP (PSP), GPL; mGBA, MPL 2.0. Snes9x foi descartado por proibir
  uso comercial; DuckStation, por mudar para uma licença que restringe redistribuição.
- **Abertura da BIOS do PS2:** o ParaLLEl PS2 pula a abertura (`pcsx2_fastboot`, ligado por
  padrão); o Arkan deixa assim e oferece "Abertura do PS2" (`ps2_bios_intro`, desligada). No
  Mac a abertura roda a ~25 fps: o recompilador ARM do core (lrps2, "Phase C.3") só traduz o
  começo de cada bloco e entrega o resto ao interpretador, e o programa da abertura passa quase
  todo o tempo nele (amostrado: `intADDIU`, `intLW`, `intBEQ`…). Resolução, realce, texturas,
  modo de leitura da GPU e clock do EE não mudam nada. O jogo em si fica no caminho traduzido.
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
  - **Consoles:** SNES, PS1, N64, GBA, PS2 e PSP, em modo casual. O console vem da extensão do
    arquivo (nos discos .cue/.bin, do core: PS2 se for o ParaLLEl PS2; .iso/.cso/.chd/.pbp
    abertos pelo PPSSPP são PSP).
  - **Memória:** montada pelo `rc_libretro.c` da própria rcheevos (o mesmo código do
    RetroArch), a partir do mapa de memória do core (`SET_MEMORY_MAPS`) ou, sem mapa, dos
    blocos de `retro_get_memory_data`. Assim os endereços batem com os que os autores das
    conquistas testaram. Se o core não expõe nada, as conquistas ficam desligadas com aviso.
    Alguns cores só alocam a RAM no primeiro frame (o Mupen64Plus-Next no N64): sem a RAM
    principal nem mapa, o runtime tenta de novo a cada frame por até 300 frames.
  - **Tela de conquistas no hub:** o runtime grava um retrato do jogo em
    `cheevos/<nome do arquivo>.json` (título, imagem, cada conquista com pontos, emblema,
    data e raridade) ao carregar o jogo e a cada conquista; o hub só lê esses arquivos
    (`GET /api/achievements`) e liga cada um ao jogo da biblioteca pelo nome do arquivo.
    Assim o hub não precisa do hash nem de chave da Web API, e a tela funciona offline.
    Só aparecem jogos abertos no Arkan com a conta conectada. As "conquistas" de aviso que
    o servidor manda (ids a partir de 101000001, ex.: "Unknown Emulator") não entram no
    retrato nem viram aviso de desbloqueio; a de versão não suportada vira um aviso em
    português.
  - **Hash:** calculado pela rhash numa thread à parte, lendo o arquivo já extraído do zip.
    Discos .cue/.bin/.iso funcionam com o leitor de CD da rcheevos; .chd, .cso e .pbp ainda
    não (mostra um aviso em vez de mandar um hash errado).
  - **Rede:** uma thread por sessão atende as requisições em ordem, com tempo limite (10 s
    para conectar, 30 s para ler).
  - **Conquistas no menu do jogo:** item "Conquistas" (X de Y) no menu de pausa quando há
    sessão; abre uma lista desenhada na própria camada do menu, com os dados tirados da
    sessão na hora (inclui progresso medido, ex.: "3/10"). Só texto: os pontos ficam no
    lugar do emblema, para não depender de baixar imagens (que offline nem existiriam).
  - **Sem internet:** a cada jogo aberto com conexão, o runtime guarda as respostas de
    `achievementsets` (lista de conquistas, pelo hash) e `startsession` (já desbloqueadas,
    pelo id do jogo) em `cheevos/offline/`. Sem conexão (erro de rede ou 5xx), responde
    com essas cópias, e o login é montado a partir da conta gravada (o token não é copiado
    para outro arquivo). Conquistas feitas assim recebem um "sucesso" local, vão para
    `cheevos/offline/pending.json` e são marcadas na sessão guardada (para não dispararem
    de novo). Quando uma requisição volta a dar certo (o ping a cada 2 minutos testa), o
    runtime envia a fila; sem jogo aberto, o hub tenta a cada 2 minutos. O envio usa o
    `o` (segundos desde o desbloqueio) da API, assinado pela própria rcheevos
    (`csrc/award.c`), que o servidor aceita como desbloqueio atrasado. Recusa definitiva
    (4xx, ex.: conquista apagada) tira da fila; erro de rede ou 5xx mantém. Jogo nunca
    aberto com internet fica sem conquistas offline, com aviso. Para testar sem desligar a
    rede: `ARKAN_RA_OFFLINE=1`.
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
  Dropbox/iCloud/Syncthing já sincroniza; o Arkan copia `saves/`, os saves do PSP e os memory cards do PS2 para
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

## PS2: desempenho e ajustes por jogo

- **Leitura do quadro em pipeline:** o core desenha pela GPU (Vulkan) e o Arkan copia o quadro
  para a CPU e manda para a janela (wgpu). Esperar a cópia do próprio frame obrigava a CPU a
  esperar a GPU desenhar o frame inteiro, sem emular nada nesse tempo. Agora a cópia do frame N
  vai para a fila e sai o N-1 (dois buffers): no God of War num M1, a gameplay foi de 65 para
  ~117 fps sem janela (60 cravados na janela, inclusive em 4×). Custa um frame de atraso.
- **paraLLEl-GS** (o renderizador próprio do core) roda a metade da velocidade no M1: fica o
  renderizador Vulkan do PCSX2.
- **Compatibilidade por jogo** fica com o core: ele traz a base do PCSX2 (GameIndex) e aplica
  sozinho as correções de cada jogo pelo serial. O Arkan não repete isso.
- **Ajustes por jogo** (`games/<jogo>.json`): resolução, widescreen e opções extras, por cima
  dos gerais. A resolução interna só vale ao carregar o core, então o menu do jogo grava o
  estado e sai com o código 75; o hub reabre o jogo com `--resume`. Sem o hub, o runtime se
  reabre sozinho (`exec` no Unix). Reabrir pelo hub evita o `exec` de um app de janela no
  macOS, que perdia a política de processo interativo ("Task policy set failed").
- **4× no M1 é demais para os efeitos:** em cenas comuns fica em 15 ms por frame (limite
  16,7); com efeitos de tela cheia (as orbs do God of War) a GPU passa de 100 ms por frame.
  Em 2× fica em 9,5 ms sem frames lentos. Para aproximar de 1080p sem o custo, os consoles 3D
  são esticados com um bicúbico nítido com anti-halo (a ideia do FSR) em vez de "nearest",
  que em escala quebrada (896 → 1080 linhas) deixa os pixels desiguais.
- **Desenhar logo depois de emular**, e não por `request_redraw`: o macOS juntava pedidos e
  a tela mostrava 20–30 fps com o jogo andando a 60. A espera pela tela (vsync) é ociosa: é a
  folga que sobra no frame.
- **Ainda pesado:** os primeiros segundos depois de abrir ou continuar (boot e compilação de
  shaders) caem para 15–20 fps.
- **Travadas pontuais do core:** de vez em quando o core leva 50–100 ms em um frame só (uma
  ou duas vezes por minuto no God of War). A espera pela GPU nesses frames é zero, então o
  custo está no próprio emulador (recompilação do EE/VU, imprevisível de fora). O frontend
  não corre mais atrás delas: um atraso de até 3 frames é recuperado, e acima disso o
  relógio só reinicia. Antes, cada travada virava ~10 frames acelerados logo depois.
  `ARKAN_FPS=1` registra cada uma ("engasgo: frame N levou X ms").
- **As orbs do God of War (core próprio no macOS):** com orbs na tela o jogo caía para ~40 fps,
  esperando a GPU, e nada mudava: nem resolução 1×, nem as opções de vídeo, nem os ajustes do
  MoltenVK. Instrumentando o core: cada lote de orbs (~100 triângulos) lê a tela que ele mesmo
  desenha, e o "auto flush" desse core o desenha em até 64 rodadas, atualizando uma cópia da
  tela antes de cada uma. Cada atualização fecha e reabre o render pass: ~900 por quadro, e no
  MoltenVK cada um tem um custo fixo (por isso a resolução não mudava nada). Desenhando o lote
  de uma vez a partir de uma cópia só (como o PCSX2 sem auto flush), a cena vai a ~90 fps e os
  quadros medidos saem idênticos pixel a pixel. `patches/ps2/autoflush-runs.patch` cria a opção
  `pcsx2_autoflush_runs` no core (libretro/ps2, versão fixada em `scripts/build-ps2-core.sh`), e
  o Arkan a desliga só nos jogos de `game_settings::builtin_options` (hoje, God of War): em
  outros jogos a precisão pode importar. O core do buildbot não tem a opção e a ignora. O
  caminho limpo é a opção entrar no core oficial; até lá, o script compila o nosso.
  Descartados no caminho: barreiras de textura (desligá-las não mudou nada), compilação de
  shaders (a mesma em cenas leves e pesadas) e falta de memória.

## Progresso, app e vibração

- **Ponto de "Continuar" protegido:** o retrato (`{jogo}.auto.state`) é gravado a cada 5 minutos
  numa thread separada (a cópia da memória do core leva ~10 ms no PS2; a escrita no disco fica
  fora do frame) e ao sair. Na primeira gravação de cada sessão o retrato anterior vira
  `{jogo}.auto.prev.state`: um retrato ruim (o jogo travou, o save caiu num lugar errado) nunca
  apaga o único ponto bom. O hub troca os dois em "Ponto anterior".
- **Atalhos no controle:** Select + RB salva e Select + LB carrega o estado (slot do menu). O
  RB/LB do atalho não vai para o jogo, para não disparar uma ação no meio.
- **App nativo em vez do Tauri:** `arkan-app` usa tao + wry (as mesmas peças por baixo do Tauri)
  só para a janela e o WebView, e reaproveita o hub HTTP inteiro: nada da interface muda e a
  versão no navegador continua funcionando. O jogo segue em outro processo (`arkan-run`, wgpu):
  pôr o renderizador dentro do WebView custaria a latência e o Vulkan do PS2. Para parecer uma
  janela só, o app grava a área de conteúdo em `window.json` e o hub passa `--window x,y,w,h`
  ao runtime, que abre exatamente por cima; o app se esconde ao perder o foco durante o jogo e
  volta quando o jogo fecha. Aberto pelo app (`ARKAN_APP=1`), o hub sai sozinho se o app sumir,
  mas só depois que o jogo em andamento fechar.
- **Vibração:** o core pede pela interface de rumble do libretro (motor forte e fraco; o PS2
  pede da thread do EE, por isso o estado fica em atômicos, fora do contexto por thread). No
  Linux e no Windows vai pelo force feedback do gilrs. No macOS o gilrs não tem force feedback
  (`set_ff_state` vazio), e trocar a leitura dos controles toda pelo SDL só pela vibração não
  compensava. Então o `rumble.rs` fala direto com o controle pelo HID (`hidapi`, sem
  exclusividade, para o gilrs e o hub continuarem lendo os botões), com os mesmos relatórios
  dos drivers HIDAPI do SDL: Switch Pro (liga a vibração com o subcomando 0x48 e manda 0x10 a
  cada 50 ms enquanto vibra, senão ele para), DualShock 4 (0x05, com a luz junto: os
  compatíveis só aceitam os dois), DualSense (0x02) e o canal próprio dos GameSir mais novos
  (0xA2 0x03). O GameSir Nova Lite no modo Android (3537:1041) não vibra: o descritor de
  gamepad não tem relatório de saída, e o canal 0xFF7A aceita escritas mas não responde nem à
  consulta de informações (`01 01`), então o receptor não repassa nada nesse modo. No modo
  Switch ele aparece como Pro Controller. As escritas ficam numa thread própria, a vibração
  zera ao pausar e ao sair, e `arkan-run --rumble-test` testa sem jogo.
- **Modo Switch lido pelo próprio Arkan (`arkan-pad`):** o Pro Controller, e o GameSir no modo
  Switch, manda o estado no relatório 0x30 da Nintendo, mas declara no descritor HID o formato
  do modo simples (0x3F). O macOS e o gilrs seguem o descritor e leem o contador do relatório
  como botões: apertos fantasmas o tempo todo. O `arkan-pad` abre o controle pelo HID (sem
  exclusividade), pede o modo completo (subcomando 0x03 0x30), lê a calibração de fábrica dos
  analógicos na memória do controle (0x603D e 0x6046, com valores padrão se vierem absurdos) e
  decodifica botões e analógicos como o driver do SDL, entregando com os nomes do gilrs. O hub
  e o runtime ignoram os eventos do gilrs para esse controle. Botões pela posição, como nos
  outros controles: no layout da Nintendo o B (embaixo) é o "South". O GameSir no modo Switch
  é diferente: manda os botões pelo nome do Xbox impresso neles (o "A" de baixo chega como o A
  da Nintendo, que fica à direita). Ele é reconhecido
  porque mantém a interface própria (página 0xFF7A), que o Pro Controller original não tem, e
  só nele A↔B e X↔Y voltam para a posição (medido no Nova Lite). Os analógicos seguem o Pro
  Controller: uma primeira medida sugeriu o vertical invertido, mas no jogo isso o deixava ao
  contrário. Pelo Bluetooth a interface própria não aparece e o GameSir fica idêntico a um Pro
  Controller (nome, fabricante e descritor): os botões saíam trocados. Ali vale o endereço
  Bluetooth, anotado em `gamesir.json` na pasta de dados (`["AA:BB:CC:00:11:22"]`), para um Pro
  Controller de verdade continuar certo. No Linux o driver
  `hid-nintendo` do kernel já resolve, e o `arkan-pad` não faz nada.
- **Home do controle e o jogo na janela do app (macOS).** O macOS trata o controle como de
  jogo e usa o Home (e o Capture) para gestos do sistema, como a Central de Controle. O app e o
  runtime pedem, pelo GameController, que esses botões fiquem com o Arkan
  (`preferredSystemGestureState = Disabled`), refazendo o pedido a cada 2 s para pegar controles
  conectados depois; só vale com o Arkan na frente. No macOS 26 isso não basta: o sistema só
  entrega o Home a apps na lista "Home Button Overrides" (Ajustes → Controles de Jogo) ou com o
  atalho do Home desligado lá, e um app não consegue se pôr nessa lista. Aberto pelo app, o `arkan-run` roda como
  app acessório (sem ícone na Dock nem no Cmd+Tab) com o título "Arkan", cobrindo a janela do
  hub, e em tela cheia se o hub estiver (o app confere a janela a cada 400 ms e grava no
  `window.json`, com `fs`; nem toda mudança gera evento). A tela cheia nativa (Space próprio)
  não pega num app acessório, então o jogo usa a tela cheia simples e, em foco, sobe acima da
  barra de menus (nível 25 do NSWindow), voltando ao normal sem foco; voltar ao app enquanto o jogo roda traz o jogo para a frente. O hub entrega o controle
  à interface por long-poll (`/api/pad?since=N`), que responde no momento do aperto em vez de
  esperar a próxima consulta. O atraso de segundos no som do menu vinha da música de fundo: com
  a janela de lado os timers ficam presos, e ao voltar ela agendava todos os compassos perdidos
  de uma vez no mesmo contexto de áudio. Agora ela recomeça do agora.
- **Jogos em `.7z`** (`sevenz-rust2`, Rust puro): mesmo tratamento do `.zip`. O 7z costuma ser
  sólido, então identificar um disco descompacta só o começo da entrada (o SYSTEM.CNF) com uma
  thread: com várias, o LZMA2 descompacta muito à frente e o começo levava 15 s num disco de
  PS2 (2 ms com uma). O jogo inteiro é extraído ao abrir, uma vez, para
  `cache/7z-<chave>/` (2,4 GB em ~17 s), com todas as entradas juntas, como o zip faz com
  .cue/.bin.
- **Sons do menu com contexto de áudio próprio**, separado da música (o reverb e as notas da
  música pesam no processamento), e o aperto do controle é tratado assim que o hub o entrega,
  sem esperar a próxima pintura da tela (que atrasa com a tela pesada, em tela cheia).
- **Capa de jogo sem região no nome** ("Jogo.7z"): o libretro-thumbnails só tem "Jogo (USA)
  (En,Fr,Es)". Sem o nome exato, o hub baixa a lista da pasta pela API do GitHub (duas
  chamadas, guardada uma semana em `covers/<repo>/<kind>/index.json`) e usa o nome que começa
  com "<jogo> (", preferindo EUA, mundo, Europa e Japão.
- **Recomendação de vídeo na primeira abertura:** a interface mede a tela (pixels físicos) e o
  hub informa o chip (`sysctl`). Widescreen do PS2 ligado a partir de 16:10; resolução
  interna a maior que não passa da altura da tela: PS1 até 5× (1080 → 4×), N64 e PS2 em 2×,
  4× só com Pro/Max/Ultra ou M3 em diante e tela alta (no M1, 4× cai abaixo de 60 fps). O
  jogador troca cada item antes de aplicar. Aparece uma vez (`setup_done` no config.json),
  e não para quem já tem `video.json` de uma versão anterior; reabre pelos ajustes de vídeo.
  O widescreen ganhou um valor geral, que vale até o jogo ter o seu.
- **Tela cheia sem trocar de Space:** a janela do jogo nasce escondida, entra no Space ativo
  (`MoveToActiveSpace | FullScreenAuxiliary`) e só então aparece; com o hub em tela cheia
  nativa ele não se esconde enquanto o jogo roda (esconder fechava o Space dele).
- **Lista de compatibilidade (`compat/jogos.toml`):** os ajustes que o Arkan liga sozinho em
  certos jogos saem do código para uma lista legível, embutida no binário, com o motivo e o
  link do bug. O jogo é achado pelo código do disco (o id do PS2 no hub) ou pelo começo do
  nome do arquivo. O jogador vê o ajuste no menu do jogo (com o motivo embaixo) e no hub (o
  motivo aparece no rodapé com a linha selecionada), e pode desligá-lo por jogo
  (`compat: false` no `games/<jogo>.json`). Um ajuste pode travar a resolução, que aparece
  como "fixa neste jogo". Primeiro caso: Prince of Persia: Sands of Time por software em 1×
  (o renderizador por GPU embaralha a tela na hora de jogar, PCSX2 #9815).
- **Fontes embutidas, Figtree no texto:** o hub carregava a Geist do Google Fonts e, sem
  internet, caía na fonte do sistema. Agora as fontes vêm no app (`public/fonts`, só o
  subconjunto latino). O texto passou para a Figtree, mais próxima do visual dos consoles
  atuais (as fontes do PS5, Xbox e Switch são proprietárias); a Geist Mono segue nos números
  e atalhos. O menu do jogo usa a mesma Figtree.
- **Cursor some em tela cheia** depois de 2 s parado e volta ao mexer o mouse.
- **Adicionar jogos pelo seletor do sistema:** a ação principal da tela é "Escolher pasta",
  que abre o seletor de pastas do próprio sistema (`/api/pick`: `choose folder` do AppleScript
  no Mac, zenity ou kdialog no Linux). Sem seletor, a pessoa digita o caminho. As sugestões só
  mostram pastas com jogo que ainda não estão na biblioteca, e as que já estão aparecem uma vez,
  com quantos jogos trouxeram. Formatos de arquivo saíram da tela.
- **Console vazio com cara própria:** filtrar um console sem jogos mostra um fundo com as cores
  e uma forma que lembram o console (sem logos), o nome por extenso, o ano e um botão para
  adicionar jogos dele.
- **Bateria no menu do jogo:** o `arkan-run` lê a bateria a cada minuto (`pmset` no Mac,
  `/sys/class/power_supply` no Linux, `GetSystemPowerStatus` no Windows), mostra no canto do menu e avisa uma vez ao passar de
  20% e de 10% fora da tomada. Sem bateria (desktop), não mostra nada.
- **Tela cheia pelo controle:** Select + Y (o botão de cima, △ no PlayStation) entra e sai da
  tela cheia, no jogo e no hub. No jogo, o Y do atalho não chega ao console, como o RB/LB dos
  atalhos de estado. No app, a página pede à janela nativa por IPC do WebView (`fullscreen`);
  no navegador, usa a API de tela cheia da página.

## Modo console

O objetivo é que o Arkan pareça um console, não um programa de computador. Referências: Steam
Deck (segurar o botão Steam mostra os atalhos), Switch e PS5 (menu rápido no botão central,
energia pelo controle), Playnite (modo tela cheia que nunca leva a um lugar de onde o controle
não volta) e ES-DE/Batocera (proteção de tela com os jogos, adicionar jogos sem diálogos do
sistema).

- **Atalhos fáceis de achar:** no jogo, segurar o botão central abre o menu com a lista de
  atalhos por cima (soltar fecha); também pelo item "Atalhos" do menu e pelo F1. A dica do
  começo do jogo fala do controle se houver um conectado, e do teclado se não.
- **Controle desconectado pausa o jogo** com uma tela de "reconecte e aperte A", se ele era o
  último controle e alguém estava jogando com ele.
- **Menu rápido no hub:** o botão central (ou Esc na tela inicial) abre um painel com hora,
  tela cheia, atalhos, ajustes, repouso e sair do Arkan. O Start também abre, porque no
  Windows o botão central do Xbox fica com o sistema (XInput e Windows.Gaming.Input não o
  entregam); lá, no jogo, o menu é Start + Select e a dica do começo fala dele. O repouso vai
  pelo hub (`/api/power`: `pmset sleepnow` no Mac, `systemctl suspend` no Linux, `SetSuspendState`
  no Windows, que hiberna se a hibernação estiver ligada); sair vai por IPC para o app. Desligar
  o computador ficou de fora por enquanto.
- **Fundo das telas internas sem anéis:** o brilho escuro do topo é desenhado num canvas com
  queda suave e dithering (`lib/smoothbg.ts`); com `radial-gradient`, os poucos tons de um
  degradê tão escuro viravam anéis.
- **Abre em tela cheia** por padrão (Ajustes › Sistema), com abertura curta (logo e acorde,
  qualquer botão pula).
- **Cursor some no hub** quando a pessoa usa o controle e volta ao mexer o mouse.
- **Navegador de pastas próprio** (`/api/browse`), que anda com o direcional; o seletor do
  sistema fica como link para quem usa mouse (AppleScript no Mac, zenity/kdialog no Linux,
  `FolderBrowserDialog` pelo PowerShell no Windows). O hub devolve o caminho de cada pasta
  pronto, para a página nunca montar caminho com "/"; no Windows os lugares incluem as letras
  de disco, e as pastas pessoais vêm do `dirs` (que acha o nome traduzido no Linux).
- **Tela cheia também fora do Mac:** com "abrir em tela cheia" ligado, a janela de app do
  Chrome/Edge abre com `--start-fullscreen`. No Windows o Chrome e o Edge são procurados nas
  pastas de programas (não ficam no PATH).
- **Proteção de tela:** depois de 5 minutos parado (5, 10, 30 ou nunca), mostra os jogos da
  biblioteca um por um, com zoom lento; qualquer botão acorda sem disparar nada.
- **Textos sem cara de computador:** nada de "hub", "janela própria" ou "forçar" na interface.
- **Capa gerada para jogo sem capa** (`lib/placeholder.ts`): a mídia do console desenhada do
  zero, sem logos (cartucho no SNES, N64 e GBA, disco no PS1, estojo de DVD no PS2), com uma
  etiqueta nas cores do console, uma estampa (anéis, listras, pontos ou losangos) e o nome do
  jogo; no fundo das telas, só a estampa. Tudo sai
  do id do jogo e fica guardado, então a capa é sempre a mesma. A arte antiga (paisagens do
  protótipo) ganhava um id novo a cada atualização do estado e piscava, levando o fundo junto.
- **Abertura mais lenta:** uns 4 s, com o logo esmaecendo e desfocando devagar enquanto o
  Arkan aparece por trás.
- **Bateria também no hub,** ao lado do relógio e no menu rápido. A leitura (`battery` em
  `arkan-library`) é a mesma do menu do jogo; o hub lê no máximo a cada 30 s.
- **Bateria do controle,** no topo do hub e no menu do jogo (embaixo do título), um controle
  por linha, com o nome curto ("Xbox", "DualSense", sem o "Wireless Controller" que todos têm,
  `arkan_pad::short_name`) e numerado quando há mais de um, para saber qual é qual; um ao
  lado do outro, três já quebravam o topo. A carga vem com a
  porcentagem, verde no cabo (carregando ou com fio), vermelha abaixo de 20% fora do cabo;
  "com fio" quando o controle não tem bateria. No jogo, avisa uma vez ao passar de 20% e de 10%.
  Cada sistema conta de um jeito: no Linux e no Windows, o `power_info` do gilrs (no Windows
  pelo XInput a carga vem em degraus: 0, 33, 67, 100); no Mac o gilrs não sabe, então vêm do
  GameController (Xbox, DualSense, Pro Controller) e do relatório do modo Switch (byte 2, em
  quartos). O GameController só responde num app com janela: no hub, quem lê é o app
  (`arkan-app`) e entrega à página (`window.arkanPadPower`); no jogo, o `arkan-run` lê junto
  com a reserva dos botões do sistema. Controle que não diz a carga não aparece.
- **CI nos três sistemas:** o Windows entrou na matriz (testes, interface e build), porque quase
  ninguém aqui testa nele na mão.
- **Volume só do jogo** (`Video.game_volume`, 0 a 100): para jogar baixinho com música tocando
  em outro programa, sem mexer no volume do computador. Muda no menu do jogo (◀ ▶ ou A, de 10
  em 10, vale na hora) e em Ajustes › Som (− e +, cada um focável). O som é multiplicado pelo
  quadrado do volume, que é como o ouvido percebe: os passos de baixo ficam úteis.

## Descobrir

Para quem está no hub e não quer jogar o de sempre. Uma tela própria (ícone de bússola no
topo), sem precisar de nada além do que o Arkan já tem.

- **Curiosidade do dia** (`lib/trivia.ts`): fatos da história dos consoles do Arkan,
  embutidos (funciona sem internet). No dia de um aniversário de lançamento, ele vem primeiro
  ("Hoje, há 28 anos..."); nos outros, um fato que troca à meia-noite, dois dias em três dos
  consoles que a pessoa tem. Só datas conferidas, sempre com o país (Japão, Estados Unidos),
  porque mudam de uma região para outra. Também aparece na proteção de tela.
- **Jogos livres** (`catalog/jogos-livres.toml`, `crates/arkan-hub/src/free.rs`): homebrew que os
  próprios autores distribuem de graça, com um botão que baixa e põe na biblioteca (na pasta
  `jogos-livres` dos dados, que entra nas pastas sozinha). Regras para entrar na lista: licença
  ou aviso do autor que permite baixar, nada de personagem ou marca de terceiros (nada de fã
  game de Mario, Sonic, Pokémon), e link direto do autor (release do GitHub ou o site dele; o
  Arkan nunca hospeda as ROMs). O SHA-256 de cada arquivo fica no catálogo: se o autor trocar o
  arquivo, o Arkan recusa até alguém conferir de novo. O hub lê o catálogo do GitHub (a lista
  cresce sem versão nova) e, sem internet, a cópia embutida. Jogos em zip são extraídos e
  ganham o nome do jogo, já que homebrew não está nas listas de jogos conhecidos. A capa é a
  gerada (`placeholder.ts`). Cartões que já estão na biblioteca viram "jogar".

## Arquivos que não aparecem

Arquivos baixados chegam com nome errado, pela metade ou de um console que o Arkan não tem, e
antes simplesmente sumiam. Agora a busca olha o conteúdo e, quando não dá para abrir, diz por
quê (`sniff.rs`, `examine`, `scan_report`).

- **Formato pelo conteúdo, não pelo nome.** Um `.7z` renomeado para `.zip` (caso real: PES
  2013) é aberto como 7z; o tipo vem dos primeiros bytes. `.bin`, `.img`, `.mdf` e `.rom` não
  dizem o console: o Arkan lê o cabeçalho (N64, GBA, SNES; NES, Game Boy e Mega Drive viram
  "console que ainda não tem") e, se não for cartucho, o sistema de arquivos do disco. Dentro
  de zip e 7z vale o mesmo para a maior entrada com essas extensões.
- **O disco diz o que é** (`disc::Kind`): `SYSTEM.CNF` decide PS1 ou PS2; os primeiros jogos de
  PS1 só têm `PSX.EXE`; `UMD_DATA.BIN`/`PSP_GAME` é PSP (e vira jogo; ver "PSP"); GameCube e Wii pelo número mágico do
  cabeçalho. Um `.iso` que é ISO 9660 sem nada disso (instalador, backup) não vira "jogo de
  PS2". Disco ilegível fica com o que a extensão diz, como antes; só os de extensão genérica
  (`.bin`) não viram jogo no escuro.
- **Motivos** que aparecem em Ajustes › Biblioteca ("Ficaram de fora") e num aviso quando o
  arquivo cai na pasta com o Arkan aberto: ainda baixando (`.crdownload`, `.part`, pasta
  `.download` do Safari), parte de arquivo dividido (`.7z.001`, `.z01`, `.part2.rar`), `.rar`
  (não abrimos: extrair), compactado dentro de compactado, compactado que não abre (download
  pela metade), `.cue` sem a faixa ao lado, e console que o Arkan não tem (pela extensão ou
  pelo conteúdo). Arquivo comum que não é jogo (foto, pdf, firmware) não aparece na lista.
- As faixas citadas por um `.cue` não são examinadas como jogos soltos.

## Do sofá: volume do computador e ligar pelo controle

- **Volume do computador** (`arkan_library::sysvol`): o mesmo da barra do sistema, para
  aumentar a música de outro programa sem levantar. Fica no menu do jogo (◀ ▶ ou A), no menu
  rápido do hub e em Ajustes › Som, de 5 em 5. macOS pelo `osascript`; Windows pelo
  `IAudioEndpointVolume` da saída padrão; Linux pelo `wpctl`, `pactl` ou `amixer`, o primeiro
  que existir. Onde nenhum funciona, o item some. Mudar sai numa thread que aplica só o último
  pedido (o `osascript` leva ~0,2 s); o menu do jogo lê o valor ao abrir, também numa thread.
- **Ligar pelo controle** (`crates/arkan-watch`, opção em Ajustes › Sistema, desligada de
  início): um programa pequeno, separado do hub, que abre junto com o sistema e ouve o
  controle; ⌂ três vezes em 1,5 s abre o Arkan. Separado porque o hub só existe com o Arkan
  aberto. Registro: LaunchAgent no macOS, `~/.config/autostart` no Linux, chave `Run` no
  Windows (`arkan_library::autostart`). Com o hub respondendo na porta, solta o controle por
  completo: um terceiro programa mandando comandos a um controle no modo Switch (além do hub
  e do jogo) o fazia piscar e desconectar. Quem lê é um processo filho (`--listen`), encerrado
  quando o Arkan abre e recriado quando fecha. Um só por vez (segura a porta local 47878) e sai sozinho quando a opção é
  desligada. No Windows lê pelo XInput (`XInputGetStateEx`, que traz o botão central): o
  gilrs de lá só recebe o controle com janela em foco. Por isso, no Windows, só controles do
  tipo Xbox; o botão central também pode estar com a Xbox Game Bar.

## Abrir sem esperar o macOS

- **A busca nas pastas roda depois de a interface abrir** (`Hub::load` não procura mais;
  `main` procura numa thread depois de subir o servidor). Ler uma pasta protegida, como
  Downloads, faz o macOS perguntar se pode, e até a resposta o `opendir` fica parado: antes o
  hub inteiro esperava, o app desistia em 15 s e o aviso de erro cobria a pergunta. Enquanto a
  primeira busca roda, `scanning` faz a tela inicial dizer "Procurando seus jogos" em vez de
  "Vamos montar sua biblioteca".
- **Assinatura pelo nome** (`scripts/macos-sign.sh`): continua local (ad hoc, sem certificado
  da Apple), mas com o requisito `identifier "dev.arkan.app"`. A assinatura ad hoc comum muda a
  cada build, e o macOS tratava cada versão como outro app, perguntando de novo pela pasta
  Downloads. Os programas ao lado (`arkan-hub`, `arkan-run`, `arkan-watch`) ganham o nome
  `dev.arkan.<programa>`. Um certificado próprio seria mais forte, mas exigiria marcá-lo como
  confiável no sistema (com a senha da conta) em cada Mac.
## Bateria do GameSir no modo Switch

O GameSir no modo Switch ligado por USB (o receptor 2.4G, que aparece como "Pro Controller" da
Zikway, ou o cabo) manda sempre `0x91` no byte de carga: "cheio, carregando, na tomada",
com qualquer carga. O Arkan mostrava 100% até o controle desligar sem bateria. Agora, nesse
caso (`no_power` no leitor do modo Switch), a carga não aparece: melhor nada do que um número
falso. O macOS (GameController) não vê esse controle, e a interface própria do GameSir
(página 0xFF7A) não manda nada sem ser perguntada; perguntar exigiria o protocolo deles. O Pro
Controller da Nintendo continua mostrando a carga. Por Bluetooth, a do GameSir também é lida, mas
ainda não foi conferido se ele manda a carga verdadeira por lá.

## Volume em barra

Os volumes (dos jogos e do computador, no hub e no menu do jogo) são só uma barra, sem − e +
nem número ao lado. Com a barra focada, ◀ ▶ levam para trás ou para frente (a navegação
espacial manda o passo para a barra em vez de trocar o foco); com o mouse, clicar ou arrastar.
Os pedidos ao sistema saem um de cada vez, sempre com o último valor, para a barra não travar
quando o controle é segurado.

## Analógicos

Medido no GameSir no modo Switch: a calibração de fábrica (centro 0x800, alcance 0x7FD para
cada lado) bate com o que o controle manda (0 a 4095, parado exatamente no centro), e o alcance
é redondo, igual em todas as direções (diagonal a cerca de 0,72 em cada eixo, como num
analógico de verdade). A zona morta passou a ser redonda e reescalada: era eixo a eixo (0,08 no
leitor do modo Switch e 0,12 no jogo), o que puxava as diagonais leves para a cruz e fazia o
valor pular de 0 para 0,12. Agora conta a distância do centro e, fora da zona morta, o valor
começa em zero e chega a 1 na borda, na mesma direção.

## Proteção de tela desfocada

As capturas de tela dos jogos são pequenas: ampliadas e nítidas, pareciam o jogo parado na tela
inicial. Agora a cena fica desfocada e escura, como fundo, andando devagar o tempo todo, e cada
jogo fica 12 segundos. A próxima cena só entra depois de carregada e se mistura com a anterior
(2,4 s), sem passar pelo preto; o nome do jogo aparece depois que a cena entra.

## Botão central no Mac

O macOS (26) usa o botão central do controle para abrir o app Jogos, por cima do Arkan e do jogo.
Não há como o Arkan impedir isso: o ajuste é do sistema, em Controles de Videogame › Atalhos do
Controle. No Mac, Ajustes › Controles começa com um aviso que explica e abre esse lugar, e na
primeira vez que o controle é usado aparece um lembrete. Nos outros sistemas, nada muda.

## Projeto aberto

O repositório é público (GPL-3.0-or-later) para outras pessoas testarem e mandarem PRs. Issues
nascem dos modelos em `.github/ISSUE_TEMPLATE` (bug do Arkan ou jogo com problema, que já pedem
sistema, controle, console e o registro), sem issue em branco; PRs trazem a lista de checagens.
Falha de segurança vai pelo relato privado do GitHub (`SECURITY.md`). O `main` é protegido:
tudo entra por PR com a CI passando nos três sistemas. O app do Mac leva a `LICENSE` e o
`TERCEIROS.md` (cores, MoltenVK, fontes), porque distribui binários GPL e Apache de outros
projetos; a interface leva o `OFL.txt` das fontes.

## Beta

O Arkan está em beta: funções e ajustes por jogo ainda mudam rápido. Por enquanto, a única
versão pronta para baixar é o `.dmg` para Mac com Apple Silicon; Linux e Windows compilam pelo
código (README) e ganham download pronto depois do beta. As Releases levam "(beta)" no título e
um aviso nas notas, mas não são marcadas como "pré-lançamento" no GitHub: assim o link
`releases/latest` do README continua apontando para a versão mais nova.

## Aviso do arkan-watch no Mac

O hub registra o `arkan-watch` para abrir junto com o sistema toda vez que abre. O registro
(LaunchAgent) era regravado sempre, mesmo igual, e o macOS tratava cada regravação como item
novo: aparecia "arkan-watch pode rodar em segundo plano" ao abrir o Arkan e no login seguinte,
por cima do jogo. Agora ele só é gravado quando muda (outra pasta de dados, outra porta, app em
outro lugar). Depois de instalar uma versão nova o aviso ainda pode aparecer uma vez: o
programa mudou e o macOS confere de novo.

## Biblioteca zip 9

A `zip` 2 tinha falhas de segurança (arquivo zip preparado podia sobrescrever arquivos ou
esgotar a memória ao extrair). O Arkan abre zips de jogos e dos downloads do Descobrir, então
subiu para a 9.0.5 ou mais nova. Nela, ler o nome de um arquivo dentro do zip pode falhar
(nome que não é texto válido); esses arquivos são ignorados, como os de extensão desconhecida.

## PSP

- **Core:** PPSSPP (GPL-2.0 ou posterior), baixado do buildbot do libretro no primeiro jogo, como
  o mGBA. O build do buildbot para Mac (arm64), Linux e Windows (x86_64) já desenha com Vulkan
  pelo contexto de GPU do Arkan, o mesmo caminho do PS2 (no Mac, MoltenVK): não precisou de
  core compilado nem de OpenGL. Opções fixas: `ppsspp_backend=vulkan`, sem pulo de quadros.
- **Arquivos do PPSSPP:** fontes, a imagem dos menus do sistema (`ppge_atlas.zim`) e a lista
  de compatibilidade vêm do `PPSSPP.zip` do buildbot (assets do libretro), extraído em
  `system/PPSSPP` junto com o core. O `ppge_atlas.zim` é gravado por último e marca que a
  extração terminou. Não há BIOS: o PPSSPP faz o papel do sistema do aparelho.
- **Resolução:** 1×–4× sobre 480×272 (`psp_resolution`, padrão 2×; o assistente sugere pela
  altura da tela, até 4×). A janela usa 272 linhas como base. No Vulkan o PPSSPP só troca a
  resolução ao reabrir o jogo.
- **Formatos:** `.iso`, `.cso`, `.chd` e `.pbp` (soltos, em zip ou 7z). O console vem do
  conteúdo: ISO com `PSP GAME` ou `PSP_GAME`/`UMD_DATA.BIN`; CSO (CISO v0/v1) lido por
  blocos; PBP pelo `PARAM.SFO` (categoria `ME` é jogo de PS1 da loja e fica de fora). O
  nome e o código (`ULUS-10041`) vêm do `PARAM.SFO`. CSO v2 e ZSO não são inspecionados.
  O CHD só diz "DVD": é PSP se uma das três pastas acima tiver "psp" ou "PlayStation Portable"
  no nome; senão continua PS2, como antes.
- **Homebrew (`EBOOT.PBP`):** todos se chamam `EBOOT.PBP`, então o nome no hub e o do save
  (Continuar) vêm do título do `PARAM.SFO` (`arkan-run --stem`). O PPSSPP trata um caminho
  com `PSP/GAME/` como se estivesse no cartão de memória e não acha o jogo; o Arkan abre por
  um atalho para a pasta em `cache/psp-boot/` (link simbólico no macOS/Linux; no Windows,
  link físico ou cópia). Homebrew dentro de zip é extraído só com o arquivo maior: os que
  dependem de outros arquivos na pasta precisam estar soltos.
- **Saves:** o cartão de memória do PPSSPP é `saves/PSP/`. A sincronização leva só
  `saves/PSP/SAVEDATA` (os saves de verdade); o cache de shaders, os estados internos e o
  resto ficam em cada máquina. O save state tem ~80 MB.
- **Conquistas:** RetroAchievements pelo `rc_hash` do PSP: `.iso` e `.pbp` funcionam; `.cso`
  e `.chd` não têm hash na rcheevos e ficam com aviso. A memória vem do bloco de 64 MB que o
  PPSSPP expõe (sem mapa de memória).
- **Controle:** modo com analógico (`DualAnalog`): o analógico esquerdo é o do PSP.

## Vários jogadores no mesmo computador

- **Cada controle é um jogador.** Antes todos os controles e o teclado iam para o jogador 1. Agora
  o primeiro controle é o jogador 1, o segundo é o 2, e assim por diante, na ordem em que foram
  ligados. O teclado é sempre o jogador 1.
- **Quantos jogadores:** 4 no N64; 2 no SNES, PS1 e PS2 (as duas entradas dos aparelhos); 1 no GBA
  e no PSP, em que o multiplayer era entre aparelhos. Com mais controles do que jogadores, os que
  sobram mexem no jogador 1, como era antes (num jogo de um jogador, qualquer controle joga).
- **Quem sai e quem chega:** um controle que desconecta libera o jogador dele, e o próximo que
  ligar ocupa o primeiro jogador livre. Conectar com o jogo aberto mostra "Controle conectado:
  jogador N". O jogo só pausa pedindo o controle de volta quando um jogador que estava jogando
  fica sem nenhum controle.
- **Trocar jogadores:** com dois ou mais controles, o menu do jogo ganha "Trocar jogadores", que
  passa o 1 para o 2, o 2 para o 1 (com mais, roda) e mostra quem é quem embaixo.
- **Menu e atalhos:** qualquer controle abre o menu e usa os atalhos, como num console.
- **Ainda não tem:** multitap (3 ou 4 jogadores no SNES, PS1 e PS2) e vibração separada por
  jogador: a vibração continua sendo a do jogador 1, em todos os controles.
