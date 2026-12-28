<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { api, thumb, tilde, ago, playtime, hubPad, watchHubPad, type Console, type Filter2d, type PostFx, type Achievements, type CheevoGame, type Game, type State, type Suggestion, type Video, type PadPower, type FreeList, type FreeGame } from './lib/api'
  import { fade } from 'svelte/transition'
  import { placeholder } from './lib/placeholder'
  import Cover from './lib/Cover.svelte'
  import Osk from './lib/Osk.svelte'
  import Controls from './lib/Controls.svelte'
  import { snd, sfxOn, setSfx, unlockAudio } from './lib/sound'
  import { startMusic, stopMusic, musicOn, setMusic } from './lib/music'
  import { watchMarquee } from './lib/marquee'
  import Boot from './lib/Boot.svelte'
  import Slider from './lib/Slider.svelte'
  import { trivia } from './lib/trivia'
  import FolderBrowser from './lib/FolderBrowser.svelte'
  import { glow } from './lib/smoothbg'
  import { recommend, currentScreen, aspectLabel, isWide, linesLabel, type Rec, type Screen as RecScreen } from './lib/recommend'

  type Scr = 'home' | 'lib' | 'add' | 'set' | 'ach' | 'setup' | 'game' | 'disc'
  const CONS = ['Todos', 'SNES', 'PS1', 'PS2', 'N64', 'GBA', 'PSP'] as const
  type Con = (typeof CONS)[number]
  // tela de console vazio: nome por extenso, ano e uma frase do que ele tem de bom
  const THEME: Record<Exclude<Con, 'Todos'>, { name: string; year: number; line: string }> = {
    SNES: { name: 'Super Nintendo', year: 1990, line: 'Os clássicos de 16 bits: plataforma, RPG e corrida com cores que marcaram época.' },
    PS1: { name: 'PlayStation', year: 1994, line: 'Onde o 3D começou de verdade: aventuras, luta e corrida que viraram lenda.' },
    PS2: { name: 'PlayStation 2', year: 2000, line: 'A maior biblioteca de todos os tempos, com aventuras enormes para jogar na TV.' },
    N64: { name: 'Nintendo 64', year: 1996, line: 'Mundos em 3D para explorar e partidas para jogar junto no sofá.' },
    GBA: { name: 'Game Boy Advance', year: 2001, line: 'Os portáteis que cabiam no bolso, agora na tela grande.' },
    PSP: { name: 'PlayStation Portable', year: 2004, line: 'Jogos com cara de console de mesa num portátil, agora com a nitidez de uma TV.' },
  }
  type Item = { kind: 'game'; g: Game } | { kind: 'add' } | { kind: 'all' }
  const ROWMAX = 10
  const TILE = 208 + 14

  // o estado vem inteiro do servidor a cada poucos segundos: sem proxy profundo
  let st = $state.raw<State | null>(null)
  // atalhos de teclado que mudam no Mac (o sistema fica com o F11)
  const isMac = /Mac/.test(navigator.userAgent)
  // curiosidade do dia (lib/trivia.ts): puxa para os consoles que a pessoa tem; muda à meia-noite
  const today = $derived.by(() => {
    void clock
    return trivia([...new Set((st?.games ?? []).map((g) => g.console))])
  })
  // jogos livres (Descobrir): carrega ao entrar na tela e acompanha os downloads
  let free = $state.raw<FreeList | null>(null)
  async function loadFree() {
    try {
      free = await api.free()
    } catch {
      free = { online: false, games: [] }
    }
  }
  $effect(() => {
    if (top !== 'disc') return
    void loadFree()
    const t = setInterval(() => {
      if (free?.games.some((g) => g.progress != null)) void loadFree()
    }, 800)
    return () => clearInterval(t)
  })
  async function pickFree(g: FreeGame) {
    const lib = g.game_id ? games.find((x) => x.id === g.game_id) : null
    if (lib) return launch(lib)
    if (g.progress != null) return
    snd('ok')
    try {
      await api.getFree(g.id)
      await loadFree()
    } catch (e) {
      say((e as Error).message, true)
    }
  }
  const mb = (b: number) => (b < 1048576 ? `${Math.max(1, Math.round(b / 1024))} KB` : `${(b / 1048576).toFixed(1).replace('.', ',')} MB`)
  const TRIVIA_COLOR: Record<string, string> = { SNES: '#b9a9e6', N64: '#f0c828', GBA: '#a896ff', PS1: '#c8c8d2', PS2: '#6ea0ff', PSP: '#8fd0de' }
  // carga dos controles que o macOS conhece: o app do Mac lê no GameController e entrega aqui
  // (o hub não consegue). Quando vem, vale mais que a do hub, que no Mac só vê o modo Switch
  let sysPads = $state.raw<PadPower[]>([])
  ;(window as unknown as { arkanPadPower: (p: PadPower[]) => void }).arkanPadPower = (p) => {
    if (JSON.stringify(p) !== JSON.stringify(sysPads)) sysPads = p
  }
  const pads = $derived(sysPads.length ? sysPads : (st?.pads ?? []))
  let stack = $state<Scr[]>(['home'])
  const top = $derived(stack[stack.length - 1])
  let con = $state<Con>('Todos')
  let idx = $state(0)
  // jogo selecionado pelo id: a fileira reordena quando o tempo de jogo muda
  let selId = $state<string | null>(null)
  // último aparelho usado, para as dicas mostrarem LB RB ou Q E
  let usingPad = $state(false)
  // teclado na tela (para quem está no controle)
  let osk = $state<HTMLInputElement | null>(null)
  // tela de controles capturando uma tecla/botão
  let capturing = $state(false)
  // confirmações de dois toques
  let confirmStop = $state(false)
  let confirmRemove = $state<string | null>(null)
  let confirmPrev = $state<string | null>(null)
  let toast = $state<{ msg: string; err: boolean; id: number } | null>(null)
  let launching = $state<string | null>(null)
  let clock = $state('')
  let scale = $state(1)
  let sound = $state(sfxOn())
  let music = $state(musicOn())
  let hidden = $state(document.hidden)

  // ---------------------------------------------------------------- modo console
  // abertura: espera o estado para saber se está ligada
  let boot = $state<'wait' | 'on' | 'off'>('wait')
  // menu rápido (botão central do controle, ou Esc na tela inicial); 'keys': lista de atalhos
  let qmenu = $state<null | 'main' | 'keys'>(null)
  // navegador de pastas que funciona com o controle
  let browsing = $state(false)
  let fb: FolderBrowser | undefined = $state()
  // cursor some enquanto a pessoa usa o controle e volta ao mexer o mouse
  let cursorOff = $state(false)
  // proteção de tela: jogo em destaque agora (null: desligada)
  let saver = $state<Game | null>(null)
  let lastInput = Date.now()
  const ipc = (window as unknown as { ipc?: { postMessage: (m: string) => void } }).ipc

  function openQ() {
    if (st?.playing || browsing) return
    snd('ok')
    qmenu = 'main'
    void loadSysVol()
    setTimeout(refocus, 30)
  }

  // volume do computador (o da barra do sistema), para mexer na música sem levantar.
  // undefined: ainda não leu; null: o sistema não deixa mudar (o controle some)
  let sysVol = $state<number | null | undefined>(undefined)
  async function loadSysVol() {
    try {
      sysVol = (await api.sysVolume()).pct
    } catch {
      sysVol = null
    }
  }
  /** Manda só o valor mais recente, um pedido de cada vez: arrastar a barra não enfileira
   *  dezenas de mudanças. */
  function latestOnly(send: (v: number) => Promise<unknown>) {
    let busy = false
    let want: number | null = null
    return async (v: number) => {
      want = v
      if (busy) return
      busy = true
      try {
        while (want !== null) {
          const w: number = want
          want = null
          await send(w)
        }
      } catch (e) {
        say((e as Error).message, true)
      } finally {
        busy = false
      }
    }
  }
  const sendSysVol = latestOnly((v) => api.setSysVolume(v))
  function setSysVol(v: number) {
    if (sysVol == null || v === sysVol) return
    snd('move')
    sysVol = v
    void sendSysVol(v)
  }
  function closeQ() {
    snd('back')
    qmenu = null
    setTimeout(refocus, 30)
  }
  async function power(a: 'sleep') {
    snd('ok')
    qmenu = null
    try {
      await api.power(a)
    } catch (e) {
      say((e as Error).message, true)
    }
    refocus()
  }
  function quitApp() {
    snd('back')
    ipc?.postMessage('quit')
  }

  // qualquer aperto conta como "alguém está aí"; com a proteção ligada, só acorda
  function touched(): boolean {
    lastInput = Date.now()
    if (!saver) return false
    const g = saver
    saver = null
    // volta para a tela inicial com o jogo que estava passando em destaque
    const i = row.findIndex((it) => it.kind === 'game' && it.g.id === g.id)
    if (i >= 0 && top === 'home') select(i)
    setTimeout(refocus, 30)
    return true
  }
  function saverTick() {
    const min = st?.video.screensaver_min ?? 0
    if (saver) {
      // a cena seguinte só entra depois de carregada: a troca é uma mistura, sem passar pelo preto
      const next = pickSaver(saver)
      const img = new Image()
      img.onload = img.onerror = () => {
        if (saver) saver = next
      }
      img.src = thumb(next, 'Named_Snaps')
      return
    }
    if (!min || st?.playing || osk || boot !== 'off' || capturing || !games.length || hidden) return
    if (Date.now() - lastInput >= min * 60_000) {
      qmenu = null
      saver = pickSaver(null)
    }
  }
  function pickSaver(prev: Game | null): Game {
    const pool = games.length > 1 && prev ? games.filter((g) => g.id !== prev.id) : games
    return pool[Math.floor(Math.random() * pool.length)]
  }

  // tela "ajustes"
  const SAVER_STEPS = [5, 10, 30, 0]
  // volume dos jogos: a barra mostra o valor novo na hora; o hub grava o mais recente
  let gameVolLocal = $state<number | null>(null)
  const gameVol = $derived(gameVolLocal ?? st?.video.game_volume ?? 100)
  const sendGameVol = latestOnly(async (v) => {
    apply(await api.setVideo({ game_volume: v }))
    if (gameVolLocal === v) gameVolLocal = null
  })
  function setGameVol(v: number) {
    if (v === gameVol) return
    snd('move')
    gameVolLocal = v
    void sendGameVol(v)
  }
  $effect(() => {
    if (cat === 'Som' && top === 'set') void loadSysVol()
  })
  const CATS = ['Biblioteca', 'Sistema', 'Sincronização', 'Vídeo', 'Som', 'RetroAchievements', 'Controles', 'Sobre'] as const
  type Cat = (typeof CATS)[number]
  let cat = $state<Cat>('Biblioteca')
  let confirmClear = $state(false)
  let raUser = $state('')
  let raPass = $state('')
  let raBusy = $state(false)
  let syncInput = $state('')
  let syncBusy = $state(false)

  // tela "conquistas"
  let ach = $state.raw<Achievements | null>(null)
  let achSel = $state<string | null>(null)
  const achGame = $derived<CheevoGame | null>(ach?.games.find((g) => g.stem === achSel) ?? ach?.games[0] ?? null)
  const achTotals = $derived(
    (ach?.games ?? []).reduce((t, g) => ({ unlocked: t.unlocked + g.unlocked, total: t.total + g.total }), { unlocked: 0, total: 0 }),
  )

  async function loadAch() {
    try {
      ach = await api.achievements()
    } catch (err) {
      say((err as Error).message, true)
    }
  }

  /** Abre a tela de conquistas; com `game`, já no jogo da biblioteca. */
  async function openAch(game?: Game) {
    achSel = null
    push('ach')
    await loadAch()
    if (game) achSel = ach?.games.find((g) => g.game === game.id)?.stem ?? null
    setTimeout(refocus, 30)
  }

  const fmtDay = (t: number) => new Date(t * 1000).toLocaleDateString('pt-BR', { day: '2-digit', month: 'short', year: 'numeric' })

  // tela "adicionar jogos"
  let sugg = $state<Suggestion[] | null>(null)
  let pathInput = $state('')
  let busy = $state(false)
  let added = $state<{ label: string; found: number; fresh: Game[] } | null>(null)

  const games = $derived(st?.games ?? [])
  const byCon = (c: Con) => (c === 'Todos' ? games : games.filter((g) => g.console === c))
  const filtered = $derived(byCon(con))
  const recent = $derived([...filtered].sort((a, b) => b.last - a.last || a.title.localeCompare(b.title)))
  const row = $derived<Item[]>([
    ...recent.slice(0, ROWMAX).map((g) => ({ kind: 'game' as const, g })),
    ...(filtered.length > ROWMAX ? [{ kind: 'all' as const }] : []),
    { kind: 'add' as const },
  ])
  const cur = $derived(Math.max(0, Math.min(idx, row.length - 1)))
  const sel = $derived(row[cur])
  const selGame = $derived(sel?.kind === 'game' ? sel.g : null)
  // console escolhido sem nenhum jogo: a tela ganha a cara dele
  const emptyCon = $derived(con !== 'Todos' && !filtered.length ? con : null)
  const libList = $derived([...filtered].sort((a, b) => a.title.localeCompare(b.title)))
  const playingGame = $derived(st?.playing ? games.find((g) => g.id === st!.playing!.id) ?? null : null)
  // emuladores que ainda faltam para os consoles que estão na biblioteca
  const missingCores = $derived(st ? [...new Set(games.map((g) => g.console))].filter((c) => !st!.cores[c]) : [])

  // a fileira mudou de ordem (jogo novo, tempo de jogo): a seleção segue o mesmo jogo
  $effect(() => {
    const i = selId ? row.findIndex((it) => it.kind === 'game' && it.g.id === selId) : -1
    if (i >= 0 && i !== idx) idx = i
    else if (idx > row.length - 1) idx = Math.max(0, row.length - 1)
  })
  function select(i: number) {
    idx = i
    const it = row[i]
    selId = it?.kind === 'game' ? it.g.id : null
  }

  // ---------------------------------------------------------------- estado
  let errSeq: number | null = null
  let wasPlaying: { id: string; title: string } | null = null
  let addedSeq: number | null = null
  let skippedSeq: number | null = null
  // cada ação que troca o estado incrementa: uma consulta que começou antes é descartada
  let gen = 0

  // no Mac, a primeira vez que o controle é usado: avisa que o botão central também abre o app
  // Jogos do sistema, e onde desligar (Ajustes › Controles explica e abre o lugar certo)
  $effect(() => {
    if (!isMac || !usingPad || localStorage.getItem('arkan.aviso-home')) return
    localStorage.setItem('arkan.aviso-home', '1')
    say('Se o botão central abrir o app Jogos do Mac, veja como desligar em Ajustes › Controles')
  })

  function say(msg: string, err = false) {
    const id = Date.now()
    toast = { msg, err, id }
    setTimeout(() => toast?.id === id && (toast = null), err ? 7000 : 4200)
  }

  /** Aplica um estado novo e avisa do que mudou (jogo fechou, erro novo, jogos novos). */
  function apply(s: State, quiet = false) {
    if (wasPlaying && !s.playing) {
      const g = s.games.find((x) => x.id === wasPlaying!.id)
      if (!s.error || s.error_seq === errSeq) say(`${wasPlaying.title} · progresso salvo${g ? ` · ${fmtPlay(g.seconds)} no total` : ''}`)
      confirmStop = false
      if (stack.includes('ach')) loadAch()
      refocus()
    }
    // na primeira leitura só anota: um erro antigo não reaparece ao recarregar a página
    if (errSeq !== null && s.error_seq !== errSeq && s.error && !quiet) {
      snd('error')
      say(s.error, true)
    }
    errSeq = s.error_seq
    if (addedSeq !== null && s.added.seq !== addedSeq && s.added.titles.length) {
      const t = s.added.titles
      snd('ok')
      say(t.length === 1 ? `Novo jogo na biblioteca: ${t[0]}` : `${t.length} jogos novos: ${t.slice(0, 2).join(', ')}${t.length > 2 ? '…' : ''}`)
    }
    addedSeq = s.added.seq
    // arquivo novo na pasta que não abriu (download pela metade, console que não tem...)
    if (skippedSeq !== null && s.skipped_new.seq !== skippedSeq && s.skipped_new.files.length) {
      const f = s.skipped_new.files
      const why = f.length === 1 ? s.skipped.find((x) => x.file === f[0])?.reason : null
      snd('error')
      say(why ? `${f[0]} não entrou: ${why}` : `${f.length} arquivos não entraram na biblioteca · veja em Ajustes › Biblioteca`, true)
    }
    skippedSeq = s.skipped_new.seq
    wasPlaying = s.playing
    st = s
  }

  async function refresh() {
    const g0 = gen
    try {
      const s = await api.state()
      if (g0 === gen) apply(s)
    } catch {
      // servidor fora do ar: a próxima rodada tenta de novo
    }
  }

  /** Roda uma ação que devolve o estado novo; erros viram aviso. */
  async function act(f: () => Promise<State>, quiet = false): Promise<boolean> {
    gen++
    try {
      apply(await f(), quiet)
      return true
    } catch (e) {
      snd('error')
      say((e as Error).message, true)
      return false
    }
  }

  function fmtPlay(s: number) {
    const p = playtime(s)
    return `${p.big} ${p.unit}`
  }

  function poll() {
    refresh().finally(() => setTimeout(poll, st?.playing ? 1000 : 3000))
  }

  // ---------------------------------------------------------------- navegação entre telas
  function root(): HTMLElement | null {
    if (osk) return document.getElementById('osk')
    if (st?.playing) return document.getElementById('s-playing')
    if (browsing) return document.getElementById('browse')
    if (qmenu) return document.getElementById('qmenu')
    return document.getElementById('s-' + top)
  }

  async function refocus() {
    await tick()
    const r = root()
    if (!r) return
    const el =
      (browsing ? r.querySelector<HTMLElement>('.use') : null) ??
      (top === 'home' && !st?.playing && !qmenu ? r.querySelector<HTMLElement>(`[data-tile="${cur}"]`) : null) ??
      (top === 'set' ? r.querySelector<HTMLElement>('[data-cat].on') : null) ??
      (top === 'ach' ? r.querySelector<HTMLElement>('[data-ag].on') : null) ??
      r.querySelector<HTMLElement>('[data-f]')
    el?.focus({ preventScroll: true })
  }

  function push(s: Scr) {
    snd('ok')
    if (s === 'add') {
      sugg = null
      added = null
      pathInput = ''
      loadSugg()
    }
    stack = [...stack, s]
    setTimeout(refocus, 60)
  }

  function loadSugg() {
    api.suggest().then((x) => (sugg = x)).catch(() => (sugg = sugg ?? []))
  }

  // Select + Y no controle (ou F11 no navegador; no Mac o sistema fica com o F11): no app pede à
  // janela nativa, no navegador usa a API da página
  function toggleFullscreen() {
    snd('ok')
    const ipc = (window as unknown as { ipc?: { postMessage: (m: string) => void } }).ipc
    if (ipc) ipc.postMessage('fullscreen')
    else if (document.fullscreenElement) document.exitFullscreen()
    else document.documentElement.requestFullscreen().catch(() => {})
  }

  function back() {
    if (osk) return closeOsk()
    if (st?.playing) return
    if (qmenu === 'keys') {
      snd('back')
      qmenu = 'main'
      return setTimeout(refocus, 30)
    }
    if (qmenu) return closeQ()
    if (browsing) {
      if (fb?.up()) return
      snd('back')
      browsing = false
      return setTimeout(refocus, 30)
    }
    if (document.activeElement instanceof HTMLInputElement) {
      document.activeElement.blur()
      refocus()
      return
    }
    if (stack.length < 2) return snd('bump')
    snd('back')
    // sair da recomendação sem aplicar também conta: não pergunta de novo
    if (top === 'setup') void api.setupDone().catch(() => {})
    stack = stack.slice(0, -1)
    refocus()
  }

  // ---------------------------------------------------------------- recomendação de tela
  let rec = $state<Rec>({ widescreen: true, ps1: 1, n64: 1, ps2: 1, psp: 2 })
  let recBase = $state<Rec>({ widescreen: true, ps1: 1, n64: 1, ps2: 1, psp: 2 })
  let recScreen = $state<RecScreen>({ width: 0, height: 0 })
  function openSetup(first = false) {
    recScreen = currentScreen()
    recBase = recommend(recScreen, st?.setup?.chip ?? '')
    rec = { ...recBase }
    if (first) {
      stack = [...stack, 'setup']
      setTimeout(refocus, 60)
    } else push('setup')
  }
  type RecCon = 'PS1' | 'N64' | 'PS2' | 'PSP'
  const REC_KEY = { PS1: 'ps1', N64: 'n64', PS2: 'ps2', PSP: 'psp' } as const
  const recSteps = (c: RecCon) => st?.resolution_steps?.[c] ?? [1]
  function recCycle(c: RecCon) {
    snd('move')
    const k = REC_KEY[c]
    const steps = recSteps(c)
    rec = { ...rec, [k]: steps.find((s) => s > rec[k]) ?? steps[0] }
  }
  async function applySetup() {
    snd('ok')
    const ok = await act(() =>
      api.setVideo({ widescreen: rec.widescreen, ps1_resolution: rec.ps1, n64_resolution: rec.n64, ps2_resolution: rec.ps2, psp_resolution: rec.psp }),
    )
    if (!ok) return
    await act(() => api.setupDone(), true)
    stack = stack.filter((s) => s !== 'setup')
    say('Vídeo ajustado para a sua tela')
    refocus()
  }

  function setCon(c: Con) {
    if (c === con) return
    snd('switch')
    con = c
    select(0)
    refocus()
  }
  const cycle = (d: number) => setCon(CONS[(CONS.indexOf(con) + d + CONS.length) % CONS.length])

  // ---------------------------------------------------------------- ações
  /** Troca o ponto de "continuar" com o da sessão anterior (dois toques; de novo desfaz). */
  async function previousResume(g: Game) {
    if (confirmPrev !== g.id) {
      snd('bump')
      confirmPrev = g.id
      return
    }
    confirmPrev = null
    if (await act(() => api.previousResume(g.id))) {
      snd('ok')
      say(`${g.title}: "Continuar" agora volta ao ponto anterior. Aperte de novo para desfazer.`)
    }
  }

  async function launch(g: Game, resume = g.has_resume) {
    if (st?.playing || launching) return say('Já tem um jogo aberto.', true)
    snd('launch')
    launching = st?.cores?.[g.console]
      ? resume ? 'Continuando de onde parou…' : 'Abrindo…'
      : `Baixando o emulador de ${g.console} (só na primeira vez)…`
    gen++
    try {
      apply(await api.launch(g.id, resume))
    } catch (e) {
      snd('error')
      say((e as Error).message, true)
      // o mesmo erro também vem no estado: anota o contador para não avisar duas vezes
      try {
        const s = await api.state()
        errSeq = s.error_seq
        apply(s)
      } catch {}
    } finally {
      setTimeout(() => (launching = null), 500)
    }
  }

  async function forceClose() {
    if (!confirmStop) {
      snd('bump')
      confirmStop = true
      return
    }
    snd('back')
    confirmStop = false
    if (await act(api.stop)) say('Jogo fechado à força. O que não foi salvo se perdeu.')
  }

  function activate(it: Item) {
    if (it.kind === 'game') return launch(it.g)
    if (it.kind === 'add') return push('add')
    push('lib')
  }

  let preSel = -1
  function tileClick(e: MouseEvent, i: number) {
    // com o mouse, o primeiro clique seleciona e o segundo abre (como no controle)
    if (e.detail > 0 && preSel !== i) {
      select(i)
      snd('move')
      return
    }
    activate(row[i])
  }

  async function addFolder(path: string, label = path) {
    if (!path.trim() || busy) return
    busy = true
    try {
      gen++
      const r = await api.addFolder(path)
      apply(r.state)
      const fresh = r.new.map((id) => r.state.games.find((g) => g.id === id)).filter(Boolean) as Game[]
      added = { label, found: r.found, fresh }
      snd(r.found ? 'found' : 'bump')
      pathInput = ''
      loadSugg()
      await tick()
      document.querySelector<HTMLElement>('#s-add [data-done]')?.focus()
    } catch (e) {
      snd('error')
      say((e as Error).message, true)
    } finally {
      busy = false
    }
  }

  // seletor de pastas do sistema (Finder no Mac); cancelar não faz nada
  let picking = $state(false)
  function openBrowser() {
    if (busy) return
    snd('ok')
    browsing = true
  }
  function browsed(path: string) {
    browsing = false
    void addFolder(path, tilde(path))
  }
  async function pickAndAdd() {
    if (busy) return
    snd('ok')
    busy = picking = true
    let path: string | null = null
    try {
      path = (await api.pickFolder()).path
    } catch (e) {
      say((e as Error).message, true)
      pathEl?.focus()
    } finally {
      busy = picking = false
    }
    if (path) await addFolder(path, tilde(path))
  }
  // sugestões que ainda não estão na biblioteca e têm jogo
  const freshSugg = $derived((sugg ?? []).filter((s) => !s.added && s.count > 0))

  // remover pasta pede um segundo toque: tira todos os jogos dela da biblioteca
  async function removeFolder(path: string) {
    if (confirmRemove !== path) {
      snd('bump')
      confirmRemove = path
      return
    }
    snd('back')
    confirmRemove = null
    if (await act(() => api.removeFolder(path))) {
      loadSugg()
      refocus()
    }
  }

  async function rescan() {
    snd('ok')
    if (await act(api.rescan)) say(`${games.length} ${games.length == 1 ? 'jogo' : 'jogos'} na biblioteca`)
  }

  async function setVideo(v: Partial<Video>) {
    snd('ok')
    await act(() => api.setVideo(v))
  }

  // resolução por jogo, nos consoles que têm o ajuste: geral → 1× → 2× → … → geral
  const resSteps = (c: Console) => st?.resolution_steps?.[c] ?? []
  const resLabel = (r: number) => (r === 1 ? 'nativa' : `${r}×`)
  const resGeneral = (c: Console) =>
    (c === 'PS2'
      ? st?.video.ps2_resolution
      : c === 'PS1'
        ? st?.video.ps1_resolution
        : c === 'N64'
          ? st?.video.n64_resolution
          : c === 'PSP'
            ? st?.video.psp_resolution
            : 1) ?? 1
  async function cycleRes(g: Game) {
    snd('ok')
    const steps = resSteps(g.console)
    const cur = g.settings.resolution
    const next = cur == null ? steps[0] : (steps.find((s) => s > cur) ?? null)
    await act(() => api.setGame(g.id, { resolution: next }))
  }
  // resolução geral de um console, na tela de ajustes
  function nextGeneral(c: Console) {
    const steps = resSteps(c)
    return steps.find((s) => s > resGeneral(c)) ?? 1
  }
  // pós-processamento dos consoles 3D, na ordem do menu do jogo
  const POSTFX: PostFx[] = ['aacolor', 'aa', 'off']
  const POSTFX_LABEL: Record<PostFx, string> = { off: 'desligado', aa: 'sem serrilhado', aacolor: 'sem serrilhado + cores vivas' }
  const nextPostfx = (p: PostFx | undefined) => POSTFX[(POSTFX.indexOf(p ?? 'aacolor') + 1) % POSTFX.length]

  // filtros dos consoles 2D, na ordem do menu do jogo
  const SNES_FILTERS: Filter2d[] = ['smooth', 'crt', 'pixel']
  const GBA_FILTERS: Filter2d[] = ['smooth', 'lcd', 'pixel']
  const FILTER_LABEL: Record<Filter2d, string> = { pixel: 'pixel cru', smooth: 'suave', crt: 'TV de tubo', lcd: 'tela LCD' }
  function nextFilter(list: Filter2d[], cur: Filter2d | undefined) {
    return list[(list.indexOf(cur ?? 'smooth') + 1) % list.length]
  }
  // widescreen do jogo: o geral (ajustes de vídeo) até o jogo ter o seu
  const wideOn = (g: Game) => g.settings.widescreen ?? st?.video.widescreen ?? false
  // resolução fixa pelo ajuste automático (ligado) deste jogo
  // a linha "Ajustes do jogo" aparece quando o jogo tem algo para ajustar
  const gameHasSettings = (g: Game) => resSteps(g.console).length > 0 || g.console === 'PS2' || g.compat != null
  // algo diferente do geral neste jogo
  const gameCustom = (g: Game) => g.settings.resolution != null || g.settings.widescreen != null || g.compat?.on === false
  // resumo curto na linha: resolução em uso e o que mais estiver ligado
  function gameSummary(g: Game) {
    const parts: string[] = []
    const r = fixedRes(g) ?? g.settings.resolution ?? (resSteps(g.console).length ? resGeneral(g.console) : null)
    if (r != null) parts.push(r === 1 ? 'nativa' : `${r}×`)
    if (g.console === 'PS2' && wideOn(g)) parts.push('16:9')
    if (g.compat?.on) parts.push('ajuste auto')
    return parts.join(' · ') || 'ver'
  }
  const fixedRes = (g: Game) => (g.compat?.on ? g.compat.resolution : null)
  async function toggleCompat(g: Game) {
    snd('ok')
    await act(() => api.setGame(g.id, { compat: !g.compat?.on }))
  }
  async function toggleWide(g: Game) {
    snd('ok')
    await act(() => api.setGame(g.id, { widescreen: !wideOn(g) }))
  }

  async function setSync(path: string | null) {
    if (syncBusy) return
    syncBusy = true
    snd('ok')
    if (await act(() => api.setSync(path))) {
      syncInput = ''
      if (path && st?.sync.error) say(st.sync.error, true)
      else if (path) say(`Saves sincronizados com ${home(st?.sync.dir ?? path)}`)
      await tick()
      refocus()
    }
    syncBusy = false
  }

  async function syncNow() {
    if (syncBusy) return
    syncBusy = true
    snd('ok')
    if (await act(api.syncNow)) {
      const s = st!.sync
      if (s.error) say(s.error, true)
      else say(s.pulled + s.pushed ? `${s.pulled} trazidos, ${s.pushed} levados` : 'Tudo em dia')
    }
    syncBusy = false
  }

  async function raLogin(e?: Event) {
    e?.preventDefault()
    if (raBusy || !raUser.trim() || !raPass) return
    raBusy = true
    try {
      gen++
      apply(await api.raLogin(raUser.trim(), raPass))
      raPass = ''
      snd('found')
      say(`Conectado ao RetroAchievements como ${st?.ra?.username}`)
      await tick()
      refocus()
    } catch (err) {
      snd('error')
      say((err as Error).message, true)
    } finally {
      raBusy = false
    }
  }

  async function raLogout() {
    snd('back')
    await act(api.raLogout)
    await tick()
    refocus()
  }

  async function clearLib() {
    if (!confirmClear) {
      snd('bump')
      confirmClear = true
      return
    }
    snd('back')
    confirmClear = false
    if (await act(api.clearLibrary)) {
      select(0)
      say('Biblioteca esvaziada. Seus arquivos e saves continuam no disco.')
    }
  }

  const home = (p: string) => p.replace(/^\/(home|Users)\/[^/]+/, '~')

  // ---------------------------------------------------------------- teclado na tela
  function openOsk(el: HTMLInputElement) {
    snd('ok')
    osk = el
    setTimeout(refocus, 30)
  }
  function closeOsk() {
    snd('back')
    const el = osk
    osk = null
    el?.focus({ preventScroll: true })
  }
  function oskDone() {
    const el = osk
    closeOsk()
    // "OK" no teclado da tela faz o mesmo que Enter no campo
    const form = el?.closest('form')
    if (form) form.requestSubmit()
    else if (el?.dataset.enter === 'sync') setSync(syncInput)
    else if (el === pathEl) addFolder(pathInput)
  }
  let pathEl = $state<HTMLInputElement | null>(null)

  function toggleMusic() {
    music = !music
    setMusic(music)
    snd('ok')
  }

  function toggleSound() {
    sound = !sound
    setSfx(sound)
    snd('ok')
  }

  // ---------------------------------------------------------------- foco espacial
  const visible = (e: HTMLElement) => {
    const r = e.getBoundingClientRect()
    return r.width > 0 && r.height > 0
  }

  function move(dir: 'l' | 'r' | 'u' | 'd') {
    const r0 = root()
    if (!r0) return
    const els = [...r0.querySelectorAll<HTMLElement>('[data-f]')].filter(visible)
    const a = document.activeElement as HTMLElement
    if (!els.includes(a)) return refocus()
    // barra de volume focada: ◀ ▶ mudam o valor, não o foco
    if ((dir === 'l' || dir === 'r') && a.dataset.slider != null) {
      a.dispatchEvent(new CustomEvent('slide', { detail: dir === 'r' ? 1 : -1 }))
      return
    }
    const r = a.getBoundingClientRect(),
      cx = r.left + r.width / 2,
      cy = r.top + r.height / 2
    let best: HTMLElement | null = null,
      bs = 1e9
    for (const e of els) {
      if (e === a) continue
      const q = e.getBoundingClientRect(),
        dx = q.left + q.width / 2 - cx,
        dy = q.top + q.height / 2 - cy
      let m = 0,
        c = 0
      if (dir == 'r') { if (q.left < r.right - 6) continue; m = dx; c = dy }
      if (dir == 'l') { if (q.right > r.left + 6) continue; m = -dx; c = dy }
      if (dir == 'd') { if (q.top < r.bottom - 6) continue; m = dy; c = dx }
      if (dir == 'u') { if (q.bottom > r.top + 6) continue; m = -dy; c = dx }
      const s = m + Math.abs(c) * 2.4
      if (s < bs) { bs = s; best = e }
    }
    if (!best) return snd('bump')
    snd('move')
    // entrar na fileira de jogos sempre cai no jogo selecionado
    if (best.dataset.tile != null && a.dataset.tile == null)
      best = r0.querySelector<HTMLElement>(`[data-tile="${idx}"]`) ?? best
    if (best.dataset.cat != null && a.dataset.cat == null)
      best = r0.querySelector<HTMLElement>('[data-cat].on') ?? best
    if (best.dataset.ag != null && a.dataset.ag == null)
      best = r0.querySelector<HTMLElement>('[data-ag].on') ?? best
    best.focus({ preventScroll: true })
    if (best.dataset.tile == null) best.scrollIntoView({ block: 'nearest', behavior: 'smooth' })
  }

  function press(fromPad = false) {
    const a = document.activeElement as HTMLElement | null
    // no controle, A num campo de texto abre o teclado na tela
    if (fromPad && a instanceof HTMLInputElement && root()?.contains(a)) return openOsk(a)
    if (a && a !== document.body && root()?.contains(a)) a.click()
    else refocus()
  }

  function onKey(e: KeyboardEvent) {
    usingPad = false
    cursorOff = false
    if (touched()) return e.preventDefault()
    if (boot === 'on') {
      e.preventDefault()
      boot = 'off'
      return
    }
    if (launching || capturing) return
    // atalhos com Cmd/Ctrl/Alt ficam para o navegador (copiar, colar, recarregar)
    if (e.metaKey || e.ctrlKey || e.altKey) return
    const inInput = e.target instanceof HTMLInputElement
    const k = e.key
    if (osk && !inInput && k.length === 1 && k !== ' ') return
    if (inInput) {
      if (k === 'Enter') {
        e.preventDefault()
        const el = e.target as HTMLInputElement
        const form = el.closest('form')
        if (form) form.requestSubmit()
        else if (el.dataset.enter === 'sync') setSync(syncInput)
        else addFolder(pathInput)
      }
      else if (k === 'Escape') back()
      else if (k === 'ArrowUp') { e.preventDefault(); move('u') }
      else if (k === 'ArrowDown') { e.preventDefault(); move('d') }
      return
    }
    const cons = (top === 'home' || top === 'lib') && !st?.playing && !osk
    const map: Record<string, () => void> = {
      ArrowLeft: () => move('l'), ArrowRight: () => move('r'), ArrowUp: () => move('u'), ArrowDown: () => move('d'),
      Enter: () => press(), ' ': () => press(), Escape: () => (stack.length < 2 && !qmenu && !browsing && !st?.playing ? openQ() : back()), Backspace: back, F11: toggleFullscreen,
      ...(cons ? { q: () => cycle(-1), e: () => cycle(1), PageUp: () => cycle(-1), PageDown: () => cycle(1) } : {}),
    }
    const f = map[k]
    if (f) { e.preventDefault(); f() }
  }

  // controle (Gamepad API): A abre, B volta, LB/RB troca de console
  // `padStep` roda a cada pintura (Gamepad API, repetição ao segurar) e também assim que o
  // hub entrega um aperto: com a tela pesada (capas desfocadas em tela cheia) a pintura
  // atrasa, e o aperto com ela.
  let padStep: (t: number) => void = () => {}
  function padLoop() {
    const held = new Map<string, number>()
    padStep = (t: number) => {
      const pads = navigator.getGamepads?.() ?? []
      const down = new Set<string>()
      // controle lido pelo hub (o Chrome do Mac não mostra todos)
      const hp = new Set(hubPad.pressed)
      const [hx, hy] = hubPad.stick
      if (hp.has('DPadLeft') || hx < -0.5) down.add('l')
      if (hp.has('DPadRight') || hx > 0.5) down.add('r')
      if (hp.has('DPadUp') || hy > 0.5) down.add('u')
      if (hp.has('DPadDown') || hy < -0.5) down.add('d')
      if (hp.has('South')) down.add('a')
      if (hp.has('East')) down.add('b')
      if (hp.has('West')) down.add('x')
      if (hp.has('North')) down.add('y')
      if (hp.has('LeftTrigger')) down.add('lb')
      if (hp.has('RightTrigger')) down.add('rb')
      if (hp.has('Start')) down.add('start')
      if (hp.has('Select')) down.add('select')
      if (hp.has('Mode')) down.add('home')
      for (const p of pads) {
        if (!p) continue
        const b = (i: number) => !!p.buttons[i]?.pressed
        const ax = p.axes[0] ?? 0, ay = p.axes[1] ?? 0
        if (b(14) || ax < -0.5) down.add('l')
        if (b(15) || ax > 0.5) down.add('r')
        if (b(12) || ay < -0.5) down.add('u')
        if (b(13) || ay > 0.5) down.add('d')
        if (b(0)) down.add('a')
        if (b(1)) down.add('b')
        if (b(2)) down.add('x')
        if (b(3)) down.add('y')
        if (b(4)) down.add('lb')
        if (b(5)) down.add('rb')
        if (b(9)) down.add('start')
        if (b(8)) down.add('select')
        if (b(16)) down.add('home')
      }
      if (down.size) {
        usingPad = true
        cursorOff = true
      }
      for (const k of [...held.keys()]) if (!down.has(k)) held.delete(k)
      for (const k of down) {
        const since = held.get(k)
        const repeat = 'lrud'.includes(k) && since != null && t - since > 380
        if (since == null || repeat) {
          held.set(k, since == null ? t : t - 270)
          if (launching || capturing || !document.hasFocus()) continue
          if (touched()) continue
          if (boot === 'on') {
            boot = 'off'
            continue
          }
          const cons = (top === 'home' || top === 'lib') && !st?.playing && !osk
          if (k === 'y' && down.has('select')) toggleFullscreen()
          else if (k === 'home') qmenu ? closeQ() : openQ()
          // Start também abre: no Windows (XInput) o botão central nem chega ao Arkan
          else if (k === 'start' && !osk && !st?.playing && !browsing) qmenu ? closeQ() : openQ()
          else if (k === 'a') press(true)
          else if (k === 'b') back()
          else if (osk && k === 'x') oskKey?.('⌫')
          else if (osk && k === 'y') oskKey?.(' ')
          else if (osk && k === 'start') oskDone()
          else if (k === 'lb' && cons) cycle(-1)
          else if (k === 'rb' && cons) cycle(1)
          else if ('lrud'.includes(k)) move(k as 'l' | 'r' | 'u' | 'd')
        }
      }
    }
    const frame = (t: number) => {
      padStep(t)
      requestAnimationFrame(frame)
    }
    requestAnimationFrame(frame)
  }

  let oskKey: ((k: string) => void) | undefined = $state()

  // o jogo abriu ou fechou: o foco vai para a tela certa
  const isPlaying = $derived(!!st?.playing)
  $effect(() => {
    void isPlaying
    refocus()
  })

  // música de fundo: some enquanto um jogo está aberto ou a janela está escondida
  $effect(() => {
    if (music && !isPlaying && !hidden) startMusic()
    else stopMusic(isPlaying ? 1 : 2)
  })

  onMount(() => {
    const onVis = () => (hidden = document.hidden)
    document.addEventListener('visibilitychange', onVis)
    // sem a flag de autoplay (navegador comum), o áudio só pode começar depois de um gesto
    const unlock = unlockAudio
    addEventListener('keydown', unlock, { capture: true })
    addEventListener('pointerdown', unlock, { capture: true })
    const fit = () => (scale = Math.min(innerWidth / 1280, innerHeight / 720))
    fit()
    addEventListener('resize', fit)
    const tickClock = () => (clock = new Date().toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' }))
    tickClock()
    const ci = setInterval(tickClock, 10000)
    addEventListener('focus', refresh)
    const saverIv = setInterval(saverTick, 12000)
    const onPointer = () => {
      cursorOff = false
      touched()
    }
    addEventListener('pointermove', onPointer)
    addEventListener('pointerdown', onPointer)
    refresh().then(() => {
      boot = st?.video.boot_intro === false ? 'off' : 'on'
      if (!games.length) select(0)
      // atalho de desenvolvimento: /#ajustes, /#Vídeo... abre direto na tela
      const h = decodeURIComponent(location.hash.slice(1))
      if (h === 'ajustes' || CATS.includes(h as Cat)) {
        stack = ['home', 'set']
        if (h !== 'ajustes') cat = h as Cat
      } else if (h === 'conquistas') openAch()
      else if (h === 'protecao') setTimeout(() => (saver = pickSaver(null)), 2500)
      refocus()
      poll()
      // primeira abertura: recomenda widescreen e resoluções para esta tela
      if (st?.setup?.show) openSetup(true)
    })
    padLoop()
    watchHubPad(() => padStep(performance.now()))
    // texto que não cabe passa de um lado para o outro
    const stopMarquee = watchMarquee(document.getElementById('app')!)
    return () => {
      stopMarquee()
      clearInterval(saverIv)
      removeEventListener('pointermove', onPointer)
      removeEventListener('pointerdown', onPointer)
      removeEventListener('resize', fit)
      clearInterval(ci)
      document.removeEventListener('visibilitychange', onVis)
      removeEventListener('keydown', unlock, { capture: true })
      removeEventListener('pointerdown', unlock, { capture: true })
    }
  })

  const ok = $derived(usingPad ? 'A' : 'Enter')
  const no = $derived(usingPad ? 'B' : 'Esc')
  const hints = $derived(
    top === 'home'
      ? qmenu || browsing
        ? [{ b: no, t: 'Voltar', f: back }, { b: ok, t: 'Escolher', f: () => press() }]
        : [
            { b: usingPad ? 'Start' : 'Esc', t: 'Menu', f: openQ },
            { b: ok, t: selGame ? (selGame.has_resume ? 'Continuar' : 'Jogar') : sel?.kind === 'add' ? 'Adicionar jogos' : 'Abrir', f: () => press() },
          ]
      : top === 'lib'
        ? [{ b: no, t: 'Voltar', f: back }, { b: ok, t: 'Jogar', f: () => press() }]
        : [
            { b: no, t: 'Voltar', f: back },
            { b: ok, t: 'Escolher', f: () => press() },
          ],
  )
</script>

<svelte:window onkeydown={onKey} />

{#snippet pills()}
  <div class="pills">
    <button class="sh" onclick={() => cycle(-1)} tabindex="-1" aria-label="Console anterior">{usingPad ? 'LB' : 'Q'}</button>
    {#each CONS as c (c)}
      <button class="pill" class:on={con === c} onclick={() => setCon(c)} tabindex="-1" aria-pressed={con === c}>{c}<small>{byCon(c).length}</small></button>
    {/each}
    <button class="sh" onclick={() => cycle(1)} tabindex="-1" aria-label="Próximo console">{usingPad ? 'RB' : 'E'}</button>
  </div>
{/snippet}

{#snippet sysVolCtl()}
  <Slider value={sysVol ?? 0} step={5} label="Volume do computador" compact={qmenu !== null} onchange={setSysVol} />
{/snippet}

{#snippet hintbar()}
  <div class="hints">
    {#each hints as h (h.t)}
      <button class="hint" onclick={h.f} tabindex="-1"><b>{h.b}</b>{h.t}</button>
    {/each}
  </div>
{/snippet}

{#snippet bat(b: { pct: number; plugged: boolean })}
  <!-- bateria do computador: vermelha quando fraca e fora da tomada -->
  <i class="bat" class:low={!b.plugged && b.pct <= 20} class:plug={b.plugged} title={b.plugged ? 'na tomada' : 'na bateria'}>
    <b><u style="width:{Math.max(8, Math.min(100, b.pct))}%"></u></b>{b.pct}%{#if b.plugged}<svg viewBox="0 0 24 24"><path d="M13 2 4 14h7l-1 8 9-12h-7z" /></svg>{/if}
  </i>
{/snippet}

{#snippet padbat(p: PadPower, n: number | null)}
  <!-- um controle: número (com mais de um) e nome, para saber qual é qual; verde no cabo,
       vermelho fraco; "com fio" quando não tem bateria -->
  <i class="bat pad" class:low={!p.plugged && p.pct != null && p.pct <= 20} class:plug={p.plugged} title={p.pct == null ? 'controle com fio' : p.plugged ? 'controle carregando' : 'bateria do controle'}>
    <svg class="pg" viewBox="0 0 24 16"><path d="M7 1h10a6 6 0 0 1 6 6v2.5a5.5 5.5 0 0 1-9.6 3.6L12.6 12h-1.2l-.8 1.1A5.5 5.5 0 0 1 1 9.5V7a6 6 0 0 1 6-6Z" /><circle cx="7.5" cy="6.5" r="1.6" /><circle cx="16.5" cy="6.5" r="1.6" /></svg><em>{#if n}<span class="n">{n}</span>{/if}{p.name}</em>{p.pct == null ? 'com fio' : `${p.pct}%`}
  </i>
{/snippet}

{#snippet addTile()}
  <div class="plus"><svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14" /></svg></div>
  <div>Adicionar jogos</div>
{/snippet}

<div id="stage" class:nocursor={cursorOff}>
  <div id="app" style="transform:scale({scale})">
    <!-- ======================================================= INÍCIO -->
    <section class="scr" class:on={top === 'home'} class:under={top !== 'home'} id="s-home">
      <div class="bg">
        {#if selGame}
          {#key selGame.id}
            <div class="layer"><Cover game={selGame} kind="Named_Snaps" fit="fill" w={1280} h={720} /></div>
          {/key}
        {:else if emptyCon}
          {#key emptyCon}
            <div class="cbg c-{emptyCon.toLowerCase()}" aria-hidden="true">
              <div class="motif"></div>
              <span class="wm">{emptyCon}</span>
            </div>
          {/key}
        {/if}
      </div>
      <div class="shade" style="background:linear-gradient(rgba(0,0,0,.5),rgba(0,0,0,.15) 22%,rgba(0,0,0,.2) 30%,rgba(0,0,0,.6) 58%,rgba(0,0,0,.94) 80%)"></div>

      <div class="top">
        <div class="logo"><i></i>ARKAN</div>
        <div class="sys">
          <button class="ib" data-f aria-label="Biblioteca" onclick={() => push('lib')}><svg viewBox="0 0 24 24"><rect x="3" y="3" width="7" height="7" rx="1.5" /><rect x="14" y="3" width="7" height="7" rx="1.5" /><rect x="3" y="14" width="7" height="7" rx="1.5" /><rect x="14" y="14" width="7" height="7" rx="1.5" /></svg><span class="tip">Biblioteca</span></button>
          <button class="ib" data-f aria-label="Conquistas" onclick={() => openAch()}><svg viewBox="0 0 24 24"><path d="M8 21h8M12 17v4M7 4h10v5a5 5 0 0 1-10 0z" /><path d="M7 6H4v1a3 3 0 0 0 3 3M17 6h3v1a3 3 0 0 1-3 3" /></svg><span class="tip">Conquistas</span></button>
          <button class="ib" data-f aria-label="Descobrir" onclick={() => push('disc')}><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" /><path d="m15.5 8.5-2 5-5 2 2-5z" /></svg><span class="tip">Descobrir</span></button>
          <button class="ib" data-f aria-label="Adicionar jogos" onclick={() => push('add')}><svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14" /></svg><span class="tip">Adicionar jogos</span></button>
          <button class="ib" data-f aria-label="Procurar de novo" onclick={rescan}><svg viewBox="0 0 24 24"><path d="M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7" /></svg><span class="tip">Procurar de novo</span></button>
          <button class="ib" data-f aria-label="Ajustes" onclick={() => push('set')}><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="3" /><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" /></svg><span class="tip">Ajustes</span></button>
        </div>
        <div class="st">
          <small><i class:off={missingCores.length > 0}></i>{missingCores.length ? `emulador de ${missingCores.join(', ')} baixa no 1º jogo` : 'pronto para jogar'}</small>
          <!-- um controle embaixo do outro: lado a lado, três já empurravam o resto do topo -->
          {#if pads.length}<span class="pads">{#each pads as p, i (i)}{@render padbat(p, pads.length > 1 ? i + 1 : null)}{/each}</span>{/if}
          {#if st?.battery}{@render bat(st.battery)}{/if}
          <span>{clock}</span>
        </div>
      </div>

      <div class="hpills">{@render pills()}</div>

      <div class="rowwrap">
        <div class="track" style="transform:translateX({96 - cur * TILE}px)">
          {#each row as it, i (it.kind === 'game' ? it.g.id : it.kind)}
            <button
              class="tile"
              class:sel={i === cur}
              class:add={it.kind === 'add'}
              class:all={it.kind === 'all'}
              class:soon={it.kind === 'game' && !it.g.playable}
              data-f
              data-tile={i}
              aria-label={it.kind === 'game' ? `${it.g.title} (${it.g.console})` : it.kind === 'add' ? 'Adicionar jogos' : 'Ver todos'}
              onfocus={() => select(i)}
              onpointerdown={() => (preSel = cur === i ? i : -1)}
              onclick={(e) => tileClick(e, i)}
            >
              {#if it.kind === 'game'}
                <Cover game={it.g} />
                <span class="badge">{it.g.console}</span>
              {:else if it.kind === 'add'}
                {@render addTile()}
              {:else}
                <div><svg viewBox="0 0 24 24"><rect x="3" y="3" width="7" height="7" rx="1.5" /><rect x="14" y="3" width="7" height="7" rx="1.5" /><rect x="3" y="14" width="7" height="7" rx="1.5" /><rect x="14" y="14" width="7" height="7" rx="1.5" /></svg>Ver todos · {filtered.length}</div>
              {/if}
            </button>
          {/each}
        </div>
      </div>

      {#if selGame}
        <div class="gtitle">
          <h1>{selGame.title}</h1>
          <span class="tag">{selGame.console}</span>
          {#if selGame.region}<span class="tag o">{selGame.region}</span>{/if}
        </div>
        {#key selGame.id}
          <div class="cards">
            <button class="card act" data-f onclick={() => launch(selGame!)}>
              <h3>{selGame.has_resume ? 'Continuar de onde parou' : 'Jogar'}</h3>
              <div class="shot">
                <Cover game={selGame} kind="Named_Titles" fit="fill" w={320} h={200} />
                <div class="ov">
                  <span class="play"><svg viewBox="0 0 12 12"><path d="M2 1l9 5-9 5z" /></svg>{selGame.has_resume ? 'Continuar' : 'Jogar agora'}</span>
                  <span class="mono">{ok}</span>
                </div>
              </div>
            </button>
            <div class="card">
              <h3>Tempo de jogo</h3>
              <div class="big">{playtime(selGame.seconds).big}<small>{playtime(selGame.seconds).unit}</small></div>
              <div class="sub">{ago(selGame.last)}</div>
              <div class="fresh">
              {#if selGame.has_resume}
                <!-- "Continuar" volta ao ponto gravado ao sair; aqui ignora esse ponto -->
                <button class="btn sm" data-f onclick={() => launch(selGame!, false)}>Começar do início</button>
              {/if}
              {#if selGame.prev_resume}
                <!-- troca com o ponto da sessão anterior; apertar de novo desfaz -->
                <button class="btn sm" class:danger={confirmPrev === selGame.id} data-f onblur={() => (confirmPrev = null)} onclick={() => previousResume(selGame!)}>
                  {confirmPrev === selGame.id ? `De novo: ${ago(selGame.prev_resume)}` : 'Ponto anterior'}
                </button>
              {/if}
              </div>
            </div>
            <div class="card">
              <h3>Progresso</h3>
              {#if selGame.console !== 'PS2' && selGame.console !== 'PSP'}
                <!-- no PS2 o save do jogo fica no memory card, e no PSP no memory stick, não num .srm -->
                <div class="chk"><span>Save do jogo</span><span class:ok={selGame.has_save}>{selGame.has_save ? 'salvo' : '—'}</span></div>
              {/if}
              <div class="chk"><span>Save state</span><span class:ok={selGame.has_state}>{selGame.has_state ? 'slot 1' : '—'}</span></div>
              {#if selGame.cheevos}
                <button class="chk set" data-f onclick={() => openAch(selGame!)}>
                  <span>Conquistas</span>
                  <span class:ok={selGame.cheevos.unlocked > 0}>{selGame.cheevos.unlocked} de {selGame.cheevos.total}</span>
                </button>
              {/if}
              {#if gameHasSettings(selGame)}
                <!-- resolução, widescreen e ajuste automático ficam numa tela própria -->
                <button class="chk set" data-f onclick={() => push('game')}>
                  <span>Ajustes do jogo</span>
                  <span class:ok={gameCustom(selGame)}>{gameSummary(selGame)} ›</span>
                </button>
              {/if}
              {#if !gameHasSettings(selGame)}
                <div class="sub" style="margin-top:auto">salve e carregue pelo menu do jogo ({usingPad ? 'botão central ou Start + Select' : 'Esc'})</div>
              {/if}
            </div>
          </div>
        {/key}
      {:else if sel?.kind === 'add'}
        {#if emptyCon}
          <div class="gtitle"><h1>Nenhum jogo de {THEME[emptyCon].name} ainda</h1><span class="tag o">{THEME[emptyCon].year}</span></div>
          <p class="lead2">
            {THEME[emptyCon].line}
            Se você tem jogos de {THEME[emptyCon].name} guardados no computador, mostre a pasta onde eles estão e o Arkan cuida do resto.
          </p>
        {:else if games.length}
          <div class="gtitle"><h1>Adicionar mais jogos</h1></div>
          <p class="lead2">
            Tem mais jogos guardados no computador? Escolha a pasta onde eles estão e o Arkan encontra cada um sozinho, coloca as capas e
            deixa tudo pronto para jogar, guardando seu tempo de jogo e onde você parou.
          </p>
        {:else if st?.scanning}
          <!-- a primeira busca roda depois de a tela abrir: vazio aqui ainda não é "sem jogos" -->
          <div class="gtitle"><h1>Procurando seus jogos</h1></div>
          <p class="lead2">O Arkan está olhando as suas pastas. Os jogos aparecem aqui em instantes.</p>
        {:else}
          <div class="gtitle"><h1>Vamos montar sua biblioteca</h1></div>
          <p class="lead2">
            Escolha a pasta onde estão seus jogos de <b>Super Nintendo</b>, <b>PlayStation</b>, <b>PlayStation 2</b>, <b>Nintendo 64</b>,
            <b>Game Boy Advance</b> ou <b>PSP</b>. O Arkan encontra cada um, coloca as capas e guarda seu tempo de jogo e onde você parou.
          </p>
        {/if}
        {#if !(st?.scanning && !games.length && !emptyCon)}
        <button class="btn p cta" data-f onclick={() => push('add')}>
          <svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14" /></svg>{emptyCon ? `Adicionar jogos de ${THEME[emptyCon].name}` : 'Escolher pasta de jogos'}
        </button>
        {/if}
      {:else if sel?.kind === 'all'}
        <div class="gtitle"><h1>Ver a biblioteca inteira</h1></div>
      {/if}

      {@render hintbar()}
    </section>

    <!-- ======================================================= BIBLIOTECA -->
    <section class="scr" class:on={top === 'lib'} class:under={top === 'add' && stack.includes('lib')} id="s-lib">
      <div class="shade" use:glow={{ x: 0.3, rgb: [26, 26, 34] }}></div>
      <div class="lhead">
        <h1>Biblioteca</h1>
        <span class="tag o">{filtered.length} {filtered.length == 1 ? 'jogo' : 'jogos'}</span>
        {@render pills()}
      </div>
      <div class="lgrid">
        {#if stack.includes('lib')}
        {#each libList as g (g.id)}
          <div class="it">
            <button class="tile" class:soon={!g.playable} data-f aria-label="{g.title} ({g.console})" onclick={() => launch(g)}>
              <Cover game={g} />
              <span class="badge">{g.console}</span>
            </button>
            <p>{g.title}</p>
            <span>{g.region ?? g.console} · {g.seconds ? fmtPlay(g.seconds) : 'novo'}</span>
          </div>
        {:else}
          <div class="lempty">
            <h2>{games.length ? `Nenhum jogo de ${con}` : 'Nenhum jogo ainda'}</h2>
            <p>Adicione uma pasta com seus arquivos de jogo.</p>
            <div class="btns"><button class="btn p" data-f onclick={() => push('add')}>Adicionar jogos</button></div>
          </div>
        {/each}
        {/if}
      </div>
      {@render hintbar()}
    </section>

    <!-- ======================================================= DESCOBRIR -->
    <!-- para quem está no hub sem vontade de jogar o de sempre: curiosidade do dia e jogos livres -->
    <section class="scr" class:on={top === 'disc'} id="s-disc">
      <div class="shade" use:glow={{ x: 0.5, rgb: [20, 30, 40] }}></div>
      <div class="lhead">
        <h1>Descobrir</h1>
      </div>
      <div class="disc">
        <button class="trivia" data-f style="--c:{TRIVIA_COLOR[today.con]}" onclick={() => snd('move')}>
          <small>{today.kicker} · {THEME[today.con].name}</small>
          <p>{today.text}</p>
        </button>
        <div class="freeh">
          <h2>Jogos livres</h2>
          <p>Feitos por fãs e distribuídos de graça pelos próprios autores. O download vem do site de cada um e o jogo entra na sua biblioteca.</p>
        </div>
        {#if !free}
          <p class="freemsg">Procurando…</p>
        {:else if !free.online && !free.games.length}
          <p class="freemsg">Sem internet agora. Os jogos livres aparecem quando o computador estiver conectado.</p>
        {:else if !free.games.length}
          <p class="freemsg">A lista está sendo montada. Volte daqui a pouco.</p>
        {:else}
          <div class="freeg">
            {#each free.games as g (g.id)}
              <button class="fg" data-f onclick={() => pickFree(g)}>
                <span class="fgc">{@html placeholder({ id: 'livre-' + g.id, title: g.title, console: g.console } as unknown as Game, true, 300, 300)}</span>
                <span class="fgi">
                  <small>{g.console} · {g.author} · {g.year}</small>
                  <b>{g.title}</b>
                  <span class="fgd">{g.desc}</span>
                  <span class="fga" class:err={g.error} class:ok={g.game_id}>
                    {#if g.game_id}Na biblioteca · jogar
                    {:else if g.progress != null}<i style="width:{Math.round(g.progress * 100)}%"></i>Baixando {Math.round(g.progress * 100)}%
                    {:else if g.error}Não deu: {g.error} · tentar de novo
                    {:else if g.installed}Colocando na biblioteca…
                    {:else}Baixar · {mb(g.size)}{/if}
                  </span>
                </span>
              </button>
            {/each}
          </div>
          {#if !free.online}<p class="freemsg">Sem internet agora: dá para ver a lista, mas o download espera a conexão.</p>{/if}
        {/if}
      </div>
      {@render hintbar()}
    </section>

    <!-- ======================================================= CONQUISTAS -->
    <section class="scr" class:on={top === 'ach'} class:under={top === 'set' && stack.includes('ach')} id="s-ach">
      <div class="shade" use:glow={{ x: 0.7, rgb: [34, 29, 18] }}></div>
      <div class="lhead">
        <h1>Conquistas</h1>
        {#if ach?.user}
          <span class="tag o">{ach.user.username}</span>
          <span class="tag gold">{ach.user.score.toLocaleString('pt-BR')} pts</span>
          {#if achTotals.total}<span class="tag o">{achTotals.unlocked} de {achTotals.total} conquistas</span>{/if}
          {#if ach.pending}<span class="tag o">{ach.pending} {ach.pending === 1 ? 'conquista' : 'conquistas'} esperando internet</span>{/if}
        {/if}
      </div>
      {#if stack.includes('ach')}
        {#if ach === null}
          <div class="aempty"><p>carregando…</p></div>
        {:else if !ach.user}
          <div class="aempty">
            <h2>Conecte sua conta do RetroAchievements</h2>
            <p>Com a conta conectada, o Arkan acompanha as conquistas enquanto você joga e mostra o progresso aqui.</p>
            <div class="btns"><button class="btn p" data-f onclick={() => { cat = 'RetroAchievements'; push('set') }}>Abrir os ajustes</button></div>
          </div>
        {:else if !ach.games.length}
          <div class="aempty">
            <h2>Nenhuma conquista por enquanto</h2>
            <p>Abra um jogo que tenha conquistas no RetroAchievements: o progresso aparece aqui assim que o jogo carregar.</p>
          </div>
        {:else}
          <div class="agames">
            {#each ach.games as g (g.stem)}
              <button class="ag" class:on={achGame?.stem === g.stem} data-f data-ag onfocus={() => (achSel = g.stem)} onclick={() => (achSel = g.stem)}>
                {#if g.image}<img src={g.image} alt="" />{:else}<span class="ph"></span>{/if}
                <span class="t">
                  <b>{g.title}</b>
                  <small>{g.console ?? 'fora da biblioteca'} · {g.unlocked} de {g.total}</small>
                  <span class="bar"><i style="width:{g.total ? (g.unlocked / g.total) * 100 : 0}%"></i></span>
                </span>
              </button>
            {/each}
          </div>
          {#if achGame}
            <div class="alist">
              <div class="ahead">
                <h2>{achGame.title}</h2>
                <span>{achGame.unlocked} de {achGame.total} · {achGame.points} de {achGame.points_total} pts{achGame.unlocked === achGame.total ? ' · completo!' : ''}</span>
                {#if achGame.game}
                  {@const lg = games.find((x) => x.id === achGame!.game)}
                  {#if lg}<button class="btn sm p" data-f onclick={() => launch(lg)}>{lg.has_resume ? 'Continuar' : 'Jogar'}</button>{/if}
                {/if}
              </div>
              {#each achGame.achievements as a (a.id)}
                <div class="ac" class:got={a.unlocked > 0} data-f tabindex="-1">
                  <img src={a.unlocked ? a.badge : a.badge_locked} alt="" loading="lazy" />
                  <span class="t">
                    <b>{a.title}</b>
                    <small>{a.description}</small>
                  </span>
                  <span class="m">
                    <b>{a.points} pts</b>
                    <small>{a.unlocked ? fmtDay(a.unlocked) : a.progress || (a.rarity ? `${a.rarity.toFixed(1)}% dos jogadores` : 'bloqueada')}</small>
                  </span>
                </div>
              {/each}
            </div>
          {/if}
        {/if}
      {/if}
      {@render hintbar()}
    </section>

    <!-- ======================================================= ADICIONAR -->
    <section class="scr" class:on={top === 'add'} id="s-add">
      <div class="shade" use:glow={{ x: 0.5, rgb: [26, 26, 34] }}></div>
      <div class="aw">
        <h1>Adicionar jogos</h1>
        <p class="lead">Mostre onde seus jogos estão guardados. O Arkan reconhece cada um sozinho e coloca na biblioteca com capa.</p>

        {#if added}
          <div class="li">
            <span>{added.label}</span>
            <span class="v" class:ok={added.found > 0} class:no={!added.found}>{added.found ? `${added.found} ${added.found == 1 ? 'jogo' : 'jogos'}` : 'nenhum jogo'}</span>
          </div>
          {#if added.fresh.length}
            <div class="minis">
              {#each added.fresh.slice(0, 20) as g, i (g.id)}
                <div style="animation-delay:{i * 60}ms"><Cover game={g} /></div>
              {/each}
            </div>
            <p class="result"><b>{added.fresh.length} {added.fresh.length == 1 ? 'novo' : 'novos'}</b> · {added.fresh.map((g) => g.title).slice(0, 3).join(', ')}{added.fresh.length > 3 ? '…' : ''}</p>
          {:else if added.found}
            <p class="result">Esses jogos já estavam na biblioteca.</p>
          {/if}
          <div class="btns">
            <button class="btn p" data-f data-done onclick={back}>Pronto</button>
            <button class="btn" data-f onclick={() => { snd('back'); added = null; setTimeout(refocus, 30) }}>Outra pasta</button>
          </div>
        {:else}
          <button class="pick" data-f disabled={busy} onclick={openBrowser}>
            <span class="ico"><svg viewBox="0 0 24 24"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" /><path d="M12 11v5M9.5 13.5h5" /></svg></span>
            <span><b>{picking ? 'Esperando você escolher…' : busy ? 'Procurando jogos…' : 'Escolher pasta'}</b>Ande pelas pastas do computador com o controle. Pode ser a pasta que tem tudo misturado.</span>
          </button>
          <button class="finder" tabindex="-1" disabled={busy} onclick={pickAndAdd}>ou abrir o {navigator.platform.startsWith('Mac') ? 'Finder' : 'seletor do sistema'}</button>

          {#if sugg === null}
            <h3>Sugestões</h3>
            <div class="li"><span class="dim">procurando pastas com jogos…</span></div>
          {:else if freshSugg.length}
            <h3>Achamos jogos aqui</h3>
            {#each freshSugg as s (s.path)}
              <button class="li src" data-f disabled={busy} onclick={() => addFolder(s.path, s.label)}>
                <span><b>{s.label}</b>{s.titles.slice(0, 3).join(' · ')}{s.count > 3 ? ' …' : ''}</span>
                <span class="v add">+ {s.count} {s.count == 1 ? 'jogo' : 'jogos'}</span>
              </button>
            {/each}
          {/if}

          {#if st?.folders.length}
            <h3>Já na sua biblioteca</h3>
            {#each st.folders as f, i (f)}
              <button class="li src" class:danger={confirmRemove === f} data-f onblur={() => (confirmRemove = null)} onclick={() => removeFolder(f)}>
                <span><b>{tilde(f)}</b>{st.folder_games ? `${st.folder_games[i]} ${st.folder_games[i] == 1 ? 'jogo' : 'jogos'}` : ''}</span>
                <span class="v">{confirmRemove === f ? 'aperte de novo para tirar' : 'tirar da biblioteca'}</span>
              </button>
            {/each}
          {/if}

          <h3>Prefere digitar o caminho?</h3>
          <div class="li path">
            <input data-f bind:this={pathEl} bind:value={pathInput} placeholder="ex.: ~/Jogos" spellcheck="false" aria-label="Caminho da pasta" />
            <button class="btn sm p" onclick={() => addFolder(pathInput)} disabled={busy || !pathInput.trim()} tabindex="-1">{busy ? 'lendo…' : 'Adicionar'}</button>
          </div>

          <p class="fnote">
            Funciona com jogos de Super Nintendo, PlayStation, PlayStation 2, Nintendo 64 e Game Boy Advance, inclusive compactados.
            O Arkan olha até 4 pastas para dentro e não mexe nos seus arquivos. Tirar uma pasta da biblioteca não apaga nada.
          </p>
        {/if}
      </div>
      {@render hintbar()}
    </section>

    <!-- ======================================================= AJUSTES DO JOGO -->
    <section class="scr" class:on={top === 'game'} id="s-game">
      <div class="shade" use:glow={{ x: 0.5, rgb: [26, 26, 34] }}></div>
      {#if selGame}
        <div class="aw">
          <h1>Ajustes do jogo</h1>
          <p class="lead">{selGame.title} · valem só para este jogo; o resto segue os ajustes gerais de vídeo.</p>
          {#if resSteps(selGame.console).length && fixedRes(selGame) != null}
            <!-- travada pelo ajuste automático: mostra a real e não muda -->
            <button class="opt ro" data-f>
              <div><b>Resolução</b>fixa enquanto o ajuste automático estiver ligado</div>
              <span class="val">{resLabel(fixedRes(selGame)!)}</span>
            </button>
          {:else if resSteps(selGame.console).length}
            <button class="opt" data-f onclick={() => cycleRes(selGame!)}>
              <div><b>Resolução</b>{selGame.settings.resolution != null ? 'escolhida para este jogo' : 'segue a geral do console'} · aperte para trocar</div>
              <span class="val">{selGame.settings.resolution != null ? resLabel(selGame.settings.resolution) : `geral · ${resLabel(resGeneral(selGame.console))}`}</span>
            </button>
          {/if}
          {#if selGame.console === 'PS2'}
            <button class="opt" data-f onclick={() => toggleWide(selGame!)}>
              <div><b>Widescreen 16:9</b>nos jogos que têm patch, ocupa a largura toda da tela</div>
              <span class="tg" class:on={wideOn(selGame)}></span>
            </button>
          {/if}
          {#if selGame.compat}
            <button class="opt" data-f onclick={() => toggleCompat(selGame!)}>
              <div>
                <b>Ajuste automático · {selGame.compat.fix}</b>
                {selGame.compat.reason}
                {#if selGame.compat.issue}<span class="bug">Bug: {selGame.compat.issue.replace(/^https?:\/\//, '')}</span>{/if}
              </div>
              <span class="tg" class:on={selGame.compat.on}></span>
            </button>
          {/if}
          <p class="fnote">Salvar e carregar estados ficam no menu do jogo (Esc ou o botão Home do controle).</p>
        </div>
      {/if}
      {@render hintbar()}
    </section>

    <!-- ======================================================= AJUSTES -->
    <section class="scr" class:on={top === 'setup'} id="s-setup">
      <div class="shade" use:glow={{ x: 0.5, rgb: [26, 26, 34] }}></div>
      <div class="aw">
        <h1>Ajustar para a sua tela</h1>
        <p class="lead">
          Tela de <b>{recScreen.width} × {recScreen.height}</b> ({aspectLabel(recScreen)}){st?.setup?.chip ? ` e ${st.setup.chip}` : ''}.
          Estas são as configurações que recomendamos; aperte uma linha para trocar. Tudo continua nos ajustes de vídeo.
        </p>
        <button class="opt" data-f onclick={() => { snd('move'); rec = { ...rec, widescreen: !rec.widescreen } }}>
          <div><b>Widescreen nos jogos de PS2</b>{isWide(recScreen) ? 'sua tela é larga: os jogos com patch ocupam a largura toda (16:9)' : 'sua tela é mais quadrada: o 4:3 original preenche melhor'}{rec.widescreen === recBase.widescreen ? ' · recomendado' : ''}</div>
          <span class="tg" class:on={rec.widescreen}></span>
        </button>
        {#each [['PS1', 'polígonos sem tremer acima da nativa · leve'], ['N64', '2× roda liso; 4× pede uma GPU forte'], ['PS2', '2× roda liso; 4× pede uma GPU forte'], ['PSP', '2× já fica nítido e é leve; 4× passa de 1080p']] as [c, note] (c)}
          {@const v = rec[REC_KEY[c as RecCon]]}
          <button class="opt" data-f onclick={() => recCycle(c as RecCon)}>
            <div><b>Resolução do {c}</b>{note}{v === recBase[REC_KEY[c as RecCon]] ? ' · recomendado' : ''}</div>
            <span class="val">{v === 1 ? 'nativa' : `${v}× · ${linesLabel(c as RecCon, v)}`}</span>
          </button>
        {/each}
        <div class="btns">
          <!-- Aplicar ocupa a largura: descendo das opções com o controle, o foco cai nele -->
          <button class="btn p" style="flex:1;justify-content:center" data-f onclick={applySetup}>Aplicar</button>
          <button class="btn" data-f onclick={back}>Agora não</button>
        </div>
      </div>
    </section>

    <section class="scr" class:on={top === 'set'} class:under={top === 'add' && stack.includes('set')} id="s-set">
      <div class="shade" use:glow={{ x: 0.2, rgb: [26, 26, 34] }}></div>
      <div class="swrap">
        <div class="scat">
          <h1 class="stitle">Ajustes</h1>
          {#each CATS as c (c)}
            <button class="si" class:on={cat === c} data-f data-cat={c} onfocus={() => { if (cat !== c) { cat = c; confirmClear = false; confirmRemove = null } }} onclick={() => (cat = c)}>{c}</button>
          {/each}
        </div>
        {#key cat}
        <div class="spanel">
          {#if cat === 'Biblioteca'}
            <h2>Biblioteca</h2>
            {#each st?.folders ?? [] as f (f)}
              <button class="opt" class:danger={confirmRemove === f} data-f onblur={() => (confirmRemove = null)} onclick={() => removeFolder(f)}>
                <div><b class="mono">{home(f)}</b>pasta de jogos</div><span class="val dimv">{confirmRemove === f ? 'aperte de novo para remover' : 'remover'}</span>
              </button>
            {/each}
            <button class="opt" data-f onclick={() => push('add')}>
              <div><b>Adicionar pasta</b>procura jogos de SNES, PS1, PS2, N64, GBA e PSP dentro dela</div><span class="val">+</span>
            </button>
            <button class="opt" data-f onclick={rescan}>
              <div><b>Procurar jogos de novo</b>o Arkan já olha as pastas sozinho; use se algo não aparecer</div><span class="val">{games.length} {games.length == 1 ? 'jogo' : 'jogos'}</span>
            </button>
            <button class="opt" class:danger={confirmClear} data-f onclick={clearLib} onblur={() => (confirmClear = false)}>
              <div><b>Esvaziar biblioteca</b>esquece as pastas; arquivos, saves e tempo de jogo ficam no disco</div>
              <span class="val">{confirmClear ? 'aperte de novo para confirmar' : ''}</span>
            </button>
            {#if st?.skipped.length}
              <h2>Ficaram de fora</h2>
              {#each st.skipped.slice(0, 40) as s (s.dir + s.file)}
                <button class="opt" data-f>
                  <div><b>{s.file}</b>{s.reason} · <span class="mono">{s.dir}</span></div>
                </button>
              {/each}
              {#if st.skipped.length > 40}<p class="dimv">e mais {st.skipped.length - 40}</p>{/if}
            {/if}
          {:else if cat === 'Sistema'}
            <h2>Sistema</h2>
            <button class="opt" data-f onclick={() => setVideo({ hub_fullscreen: !st?.video.hub_fullscreen })}>
              <div><b>Abrir o Arkan em tela cheia</b>como um console: sem as barras do computador · Select + Y entra e sai a qualquer hora</div><span class="tg" class:on={st?.video.hub_fullscreen}></span>
            </button>
            {#if st?.pad_launch.ready}
              <button class="opt" data-f onclick={() => { snd('ok'); void act(() => api.setPadLaunch(!st?.pad_launch.on)) }}>
                <div><b>Ligar pelo controle</b>com o Arkan fechado, aperte ⌂ três vezes seguidas e ele abre · fica um programa pequeno ouvindo o controle desde que o computador liga</div><span class="tg" class:on={st?.pad_launch.on}></span>
              </button>
            {/if}
            <button class="opt" data-f onclick={() => setVideo({ boot_intro: !st?.video.boot_intro })}>
              <div><b>Abertura ao ligar</b>o logo do Arkan com um som curto · qualquer botão pula</div><span class="tg" class:on={st?.video.boot_intro}></span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ screensaver_min: SAVER_STEPS[(SAVER_STEPS.indexOf(st?.video.screensaver_min ?? 5) + 1) % SAVER_STEPS.length] })}>
              <div><b>Proteção de tela</b>parado na tela inicial, mostra seus jogos um por um · protege TVs que marcam a imagem</div>
              <span class="val">{st?.video.screensaver_min ? `${st.video.screensaver_min} min` : 'nunca'}</span>
            </button>
            <button class="opt" data-f onclick={() => { snd('ok'); qmenu = 'keys'; setTimeout(refocus, 30) }}>
              <div><b>Atalhos do controle</b>tudo o que dá para fazer sem levantar do sofá</div><span class="val">›</span>
            </button>
          {:else if cat === 'Vídeo'}
            <h2>Vídeo</h2>
            <button class="opt" data-f onclick={() => setVideo({ scanlines: !st?.video.scanlines })}>
              <div><b>Scanlines</b>linhas finas como numa TV de tubo</div><span class="tg" class:on={st?.video.scanlines}></span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ fullscreen: !st?.video.fullscreen })}>
              <div><b>Abrir em tela cheia</b>o jogo já começa ocupando a tela toda · Select + Y no controle entra e sai da tela cheia a qualquer hora, no Arkan e no jogo</div><span class="tg" class:on={st?.video.fullscreen}></span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ scale: (st?.video.scale ?? 3) >= 5 ? 2 : (st?.video.scale ?? 3) + 1 })}>
              <div><b>Tamanho da janela</b>em múltiplos da resolução original · 256×224 no SNES</div><span class="val">{st?.video.scale ?? 3}×</span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ sharp_3d: !st?.video.sharp_3d })}>
              <div><b>Imagem nítida nos consoles 3D</b>PS1, N64, PS2 e PSP esticados com bicúbico e realce de borda, sem pixels desiguais</div><span class="tg" class:on={st?.video.sharp_3d}></span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ snes_filter: nextFilter(SNES_FILTERS, st?.video.snes_filter) })}>
              <div><b>Filtro do SNES</b>suave: pixels nítidos e do mesmo tamanho · TV de tubo: linhas de varredura e brilho de fósforo</div>
              <span class="val">{FILTER_LABEL[st?.video.snes_filter ?? 'smooth']}</span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ gba_filter: nextFilter(GBA_FILTERS, st?.video.gba_filter) })}>
              <div><b>Filtro do GBA</b>suave: pixels nítidos e do mesmo tamanho · tela LCD: a grade fina entre os pixels</div>
              <span class="val">{FILTER_LABEL[st?.video.gba_filter ?? 'smooth']}</span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ gba_color: !st?.video.gba_color })}>
              <div><b>Cores do GBA como no aparelho</b>os jogos foram pintados para a tela escura do GBA; sem isso as cores saem estouradas</div><span class="tg" class:on={st?.video.gba_color}></span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ postfx: nextPostfx(st?.video.postfx) })}>
              <div><b>Realce nos consoles 3D</b>PS1, N64, PS2 e PSP: suaviza o serrilhado e a trama de pontinhos (FXAA) e dá vida às cores apagadas, sem estourar as fortes</div>
              <span class="val">{POSTFX_LABEL[st?.video.postfx ?? 'aacolor']}</span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ ps2_enhanced: !st?.video.ps2_enhanced })}>
              <div><b>Texturas nítidas no PS2</b>filtro anisotrópico 16× (chão e paredes de lado sem borrão) e efeitos de luz e fumaça mais fiéis · custa ~10% de desempenho</div><span class="tg" class:on={st?.video.ps2_enhanced}></span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ ps2_bios_intro: !st?.video.ps2_bios_intro })}>
              <div><b>Abertura do PS2</b>mostra a animação da BIOS (os cubos e o som de ligar) antes do jogo · "Continuar de onde parou" pula a abertura de qualquer jeito</div><span class="tg" class:on={st?.video.ps2_bios_intro}></span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ rumble: !st?.video.rumble })}>
              <div><b>Vibração do controle</b>quando o jogo pede: PS1, PS2 e o Rumble Pak do N64 · no Mac: controles no modo Switch, DualShock 4 e DualSense (o modo Android dos GameSir não vibra)</div><span class="tg" class:on={st?.video.rumble}></span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ ps1_resolution: nextGeneral('PS1') })}>
              <div><b>Resolução do PS1</b>acima da nativa, desenha pela GPU e corrige os polígonos tremendo · 3× é 720p, 5× passa de 1080p · jogos 2D quase não mudam</div>
              <span class="val">{resLabel(resGeneral('PS1'))}</span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ n64_resolution: nextGeneral('N64') })}>
              <div><b>Resolução do N64</b>acima da nativa, desenha pela GPU · 2× é 480p e roda liso; 4× é pesado</div>
              <span class="val">{resLabel(resGeneral('N64'))}</span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ ps2_resolution: nextGeneral('PS2') })}>
              <div><b>Resolução do PS2</b>desenha os jogos de PS2 em mais pixels pela GPU · 2× costuma rodar liso; 4× pede uma GPU forte</div>
              <span class="val">{resLabel(resGeneral('PS2'))}</span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ psp_resolution: nextGeneral('PSP') })}>
              <div><b>Resolução do PSP</b>o PSP tem só 272 linhas: 2× (544p) já fica nítido na TV e é leve · 4× passa de 1080p</div>
              <span class="val">{resLabel(resGeneral('PSP'))}</span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ widescreen: !st?.video.widescreen })}>
              <div><b>Widescreen nos jogos de PS2</b>16:9 nos jogos que têm o patch, ocupando a largura da TV · cada jogo também pode ter o seu (no card ou no menu dele)</div><span class="tg" class:on={st?.video.widescreen}></span>
            </button>
            <button class="opt" data-f onclick={() => openSetup()}>
              <div><b>Recomendar para esta tela</b>olha a tela e o computador e sugere widescreen e resoluções; você escolhe antes de aplicar</div><span class="val">abrir</span>
            </button>
            <p class="snote">Scanlines e tela cheia também mudam pelo menu do jogo (Esc), e o que você mudar lá fica salvo aqui. A resolução vale a partir do próximo jogo aberto; cada jogo também pode ter a sua (no card do jogo ou no menu dele).</p>
          {:else if cat === 'Sincronização'}
            <h2>Sincronização de saves</h2>
            {#if st?.sync.dir}
              <button class="opt ro" data-f>
                <div><b class="mono">{home(st.sync.dir)}</b>{st.sync.error ?? (st.sync.last ? `última vez ${ago(st.sync.last)} · ${st.sync.pulled} trazidos, ${st.sync.pushed} levados` : 'ainda não sincronizou')}</div>
                <span class="val" class:okv={!st.sync.error} class:dimv={!!st.sync.error}>{st.sync.error ? 'erro' : 'ligada'}</span>
              </button>
              <button class="opt" data-f onclick={syncNow} disabled={syncBusy}><div><b>Sincronizar agora</b>o Arkan já sincroniza sozinho ao abrir e antes e depois de cada jogo</div><span class="val">{syncBusy ? '…' : '↻'}</span></button>
              <button class="opt" data-f onclick={() => setSync(null)}><div><b>Desligar</b>os saves continuam nos dois lugares</div><span class="val dimv">desligar</span></button>
            {:else}
              <label class="li path"><span class="lab">Pasta</span><input data-f data-enter="sync" bind:value={syncInput} placeholder="~/Dropbox/Arkan" spellcheck="false" aria-label="Pasta de sincronização" /></label>
              <div class="btns" style="margin-top:6px"><button class="btn p" data-f onclick={() => setSync(syncInput)} disabled={syncBusy || !syncInput.trim()}>{syncBusy ? 'Sincronizando…' : 'Usar esta pasta'}</button></div>
            {/if}
            <p class="snote">Escolha uma pasta que já é sincronizada entre seus computadores (Dropbox, iCloud Drive, Google Drive, Syncthing). O Arkan copia para lá os saves, save states, memory cards do PS2 e saves do PSP, e traz de lá os mais novos. Se o mesmo save mudou nos dois computadores, fica o mais recente e o outro vai para <span class="mono">sync-backup</span> na pasta de dados.</p>
          {:else if cat === 'Som'}
            <h2>Som</h2>
            <button class="opt" data-f onclick={toggleMusic}>
              <div><b>Música de fundo</b>uma melodia calma, composta na hora, enquanto você escolhe o jogo · some quando o jogo abre</div><span class="tg" class:on={music}></span>
            </button>
            <button class="opt" data-f onclick={toggleSound}>
              <div><b>Efeitos sonoros</b>sons ao navegar, abrir e voltar</div><span class="tg" class:on={sound}></span>
            </button>
            <!-- volume só dos jogos: dá para jogar baixinho com música tocando em outro programa -->
            <div class="opt vol">
              <div><b>Volume dos jogos</b>só o som do jogo; o do computador fica como está · também no menu do jogo</div>
              <Slider value={gameVol} step={10} label="Volume dos jogos" onchange={setGameVol} />
            </div>
            {#if sysVol != null}
              <div class="opt vol">
                <div><b>Volume do computador</b>o mesmo da barra do sistema: muda também a música de outros programas · também no menu rápido e no menu do jogo</div>
                {@render sysVolCtl()}
              </div>
            {/if}
          {:else if cat === 'RetroAchievements'}
            <h2>RetroAchievements</h2>
            {#if st?.ra}
              <button class="opt ro" data-f><div><b>{st.ra.username}</b>conectado · {st.ra.score} {st.ra.score === 1 ? 'ponto' : 'pontos'}</div><span class="val okv">modo casual</span></button>
              <button class="opt" data-f onclick={raLogout}><div><b>Sair da conta</b>o Arkan esquece o token de acesso</div><span class="val dimv">sair</span></button>
              <p class="snote">As conquistas aparecem durante o jogo e vão para o seu perfil em retroachievements.org.</p>
            {:else}
              <form class="raform" onsubmit={raLogin}>
                <label class="li path"><span class="lab">Usuário</span><input data-f bind:value={raUser} autocomplete="username" spellcheck="false" /></label>
                <label class="li path"><span class="lab">Senha</span><input data-f type="password" bind:value={raPass} autocomplete="current-password" /></label>
                <div class="btns" style="margin-top:6px"><button class="btn p" data-f type="submit" disabled={raBusy}>{raBusy ? 'Entrando…' : 'Entrar'}</button></div>
              </form>
              <p class="snote">O Arkan guarda só o token de acesso, nunca a senha. Não tem conta? Crie em retroachievements.org.</p>
            {/if}
            <p class="snote">Modo casual: as conquistas contam no seu perfil, fora do ranking hardcore. O modo hardcore ainda não está disponível no Arkan.</p>
          {:else if cat === 'Controles'}
            <h2>Controles</h2>
            {#if isMac}
              <!-- o macOS abre o app Jogos com o botão central (⌂), por cima do Arkan e do jogo -->
              <button class="opt" style="margin-bottom:14px" data-f onclick={() => api.padSettings().catch((e) => say((e as Error).message, true))}>
                <div><b>O botão central abre o app Jogos do Mac?</b>o macOS usa esse botão para ele mesmo, por cima do Arkan e do jogo. Nos ajustes que vão abrir, escolha o controle e, em Atalhos do Controle, desligue “Ativar os atalhos do controle”</div>
                <span class="val">abrir ajustes</span>
              </button>
            {/if}
            {#if st}
              <Controls controls={st.controls} {usingPad} bind:capturing onsave={(c) => act(() => api.setControls(c))} onreset={() => act(() => api.setControls({ reset: true }))} />
            {/if}
            <p class="snote">Escolha um botão do console e aperte a tecla ou o botão do controle que você quer usar. Esc, F1–F12 e o botão central do controle ficam reservados para o menu do Arkan. No N64, A fica no B do SNES e B no Y; no PS2 e no PSP, ✕ embaixo e ○ à direita. Vale a partir do próximo jogo aberto.</p>
          {:else}
            <h2>Sobre</h2>
            <button class="opt ro" data-f><div><b>Arkan</b>seus jogos antigos com cara de console · livre e de código aberto · em beta</div><span class="val">{st?.version} beta</span></button>
            <button class="opt ro" data-f><div><b>SNES</b>emulador bsnes (libretro)</div><span class="val" class:okv={st?.core_ready}>{st?.core_ready ? 'instalado' : 'baixa no primeiro jogo'}</span></button>
            <button class="opt ro" data-f><div><b>PS1</b>emulador SwanStation (libretro)</div><span class="val" class:okv={st?.cores?.PS1}>{st?.cores?.PS1 ? 'instalado' : 'baixa no primeiro jogo'}</span></button>
            <button class="opt ro" data-f><div><b>PS2</b>emulador ParaLLEl PS2, do PCSX2 (libretro, pela GPU com Vulkan)</div><span class="val" class:okv={st?.cores?.PS2}>{st?.cores?.PS2 ? 'instalado' : 'baixa no primeiro jogo'}</span></button>
            <button class="opt ro" data-f><div><b>N64</b>emulador Mupen64Plus-Next (libretro)</div><span class="val" class:okv={st?.cores?.N64}>{st?.cores?.N64 ? 'instalado' : 'baixa no primeiro jogo'}</span></button>
            <button class="opt ro" data-f><div><b>GBA</b>emulador mGBA (libretro)</div><span class="val" class:okv={st?.cores?.GBA}>{st?.cores?.GBA ? 'instalado' : 'baixa no primeiro jogo'}</span></button>
            <button class="opt ro" data-f><div><b>PSP</b>emulador PPSSPP (libretro, pela GPU com Vulkan)</div><span class="val" class:okv={st?.cores?.PSP}>{st?.cores?.PSP ? 'instalado' : 'baixa no primeiro jogo'}</span></button>
            <button class="opt ro" data-f><div><b>BIOS do PS1</b>copiada das suas pastas de jogos (ex.: SCPH1001.BIN)</div><span class="val" class:okv={!!st?.ps1_bios} class:dimv={!st?.ps1_bios}>{st?.ps1_bios ?? 'não encontrada'}</span></button>
            <button class="opt ro" data-f><div><b>BIOS do PS2</b>copiada das suas pastas de jogos (arquivo .bin de 4 MB)</div><span class="val" class:okv={!!st?.ps2_bios} class:dimv={!st?.ps2_bios}>{st?.ps2_bios ?? 'não encontrada'}</span></button>
            <button class="opt ro" data-f><div><b>Vulkan</b>usado pelo PS2 e pelo PSP{st?.vulkan ? '' : ' · no Mac: scripts/macos-vulkan.sh'}</div><span class="val" class:okv={st?.vulkan} class:dimv={!st?.vulkan}>{st?.vulkan ? 'pronto' : 'não encontrado'}</span></button>
            <button class="opt ro" data-f><div><b>Dados</b>saves, save states e emuladores</div><span class="val dimv mono">{home(st?.data_dir ?? '')}</span></button>
            <button class="opt ro" data-f><div><b>Capas</b>libretro-thumbnails</div><span class="val dimv">sem conta, sem chave</span></button>
          {/if}
        </div>
        {/key}
      </div>
      {@render hintbar()}
    </section>

    <!-- ======================================================= JOGANDO -->
    {#if st?.playing}
      <div class="playing" id="s-playing">
        <div class="box">
          {#if playingGame}<div class="pc"><Cover game={playingGame} /></div>{/if}
          <div>
            <div class="eyebrow"><i></i>JOGANDO · {Math.floor(st.playing.for / 60)}:{String(st.playing.for % 60).padStart(2, '0')}</div>
            <h1>{st.playing.title}</h1>
            <p>Para pausar, aperte o botão central do controle, Start + Select ou Esc: lá tem salvar, carregar e voltar para cá. Seu progresso é guardado sozinho quando você sai.</p>
            <div class="btns">
              <button class="btn" class:danger={confirmStop} data-f onblur={() => (confirmStop = false)} onclick={forceClose}>
                {confirmStop ? 'Aperte de novo: o que não foi salvo se perde' : 'O jogo travou? Fechar à força'}
              </button>
            </div>
          </div>
        </div>
      </div>
    {/if}

    {#if browsing}
      <FolderBrowser bind:this={fb} onpick={browsed} onmoved={() => setTimeout(refocus, 30)} />
      <div class="fbhints">{@render hintbar()}</div>
    {/if}

    {#if qmenu}
      <!-- menu rápido: como o painel do botão central nos consoles -->
      <div class="qscrim" onclick={closeQ} aria-hidden="true"></div>
      <div class="qmenu" id="qmenu">
        <div class="qtime">{clock}<small>{new Date().toLocaleDateString('pt-BR', { weekday: 'long', day: 'numeric', month: 'long' })}{#if st?.battery} · {st.battery.pct}% de bateria{st.battery.plugged ? ', na tomada' : ''}{/if}</small></div>
        {#if qmenu === 'main'}
          <button class="qi" data-f onclick={closeQ}>Voltar ao Arkan</button>
          <button class="qi" data-f onclick={() => { toggleFullscreen(); }}>Tela cheia<span>Select + Y</span></button>
          {#if sysVol != null}
            <div class="qi qvol">Volume{@render sysVolCtl()}</div>
          {/if}
          <button class="qi" data-f onclick={() => { snd('ok'); qmenu = 'keys'; setTimeout(refocus, 30) }}>Atalhos do controle<span>›</span></button>
          <button class="qi" data-f onclick={() => { qmenu = null; push('set') }}>Ajustes<span>›</span></button>
          <div class="qsep"></div>
          <button class="qi" data-f onclick={() => power('sleep')}>Repouso<span>o computador dorme</span></button>
          {#if ipc}<button class="qi off" data-f onclick={quitApp}>Sair do Arkan</button>{/if}
        {:else}
          <div class="qkeys">
            <h3>No Arkan</h3>
            {#each [['A', 'Enter', 'escolher'], ['B', 'Esc', 'voltar'], ['LB RB', 'Q E', 'trocar de console'], ['Start ou ⌂', 'Esc na tela inicial', 'este menu'], ['Select + Y', isMac ? 'Ctrl ⌘ F' : 'F11', 'tela cheia']] as [p, k, t] (t)}
              <div class="qk"><b>{usingPad ? p : k}</b>{t}</div>
            {/each}
            <h3>No jogo</h3>
            {#each [['⌂ ou Start + Select', 'Esc', 'pausa e abre o menu'], ['segurar ⌂', 'F1', 'mostra os atalhos'], ['Select + RB', 'F2', 'salva o estado'], ['Select + LB', 'F4', 'carrega o estado'], ['Select + Y', 'F11', 'tela cheia']] as [p, k, t] (t)}
              <div class="qk"><b>{usingPad ? p : k}</b>{t}</div>
            {/each}
          </div>
          <button class="qi" data-f onclick={back}>Voltar</button>
        {/if}
      </div>
    {/if}

    {#if saver}
      <!-- proteção de tela: um jogo da biblioteca por vez, a cena desfocada e andando devagar;
           na troca, a nova se mistura com a anterior -->
      <div class="saver" onclick={() => touched()} aria-hidden="true">
        {#key saver.id}
          <div class="svl" transition:fade={{ duration: 2400 }}>
            <div class="sv"><Cover game={saver} kind="Named_Snaps" fit="fill" w={1280} h={720} /></div>
          </div>
        {/key}
        {#key saver.id}
          <div class="svt" in:fade={{ duration: 1600, delay: 900 }} out:fade={{ duration: 700 }}>
            <small>{saver.console}</small>
            <h2>{saver.title}</h2>
            <p>{saver.seconds ? `${fmtPlay(saver.seconds)} jogados · ` : ''}aperte qualquer botão</p>
          </div>
        {/key}
        <!-- a curiosidade do dia também passa na proteção de tela -->
        <div class="svq"><small>{today.kicker}</small>{today.text}</div>
        <div class="svc">{clock}</div>
      </div>
    {/if}

    {#if boot === 'on'}
      <Boot ondone={() => { boot = 'off'; refocus() }} />
    {:else if boot === 'wait'}
      <div class="blackout"></div>
    {/if}

    {#if osk}
      {#key osk}<Osk target={osk} bind:press={oskKey} ondone={oskDone} onclose={closeOsk} />{/key}
    {/if}

    {#if launching}
      <div class="launching"><div></div><p style="position:absolute;bottom:80px;color:var(--dim)">{launching}</p></div>
    {/if}

    {#if toast}
      {#key toast.id}
        <div class="toast" class:err={toast.err}><i>{toast.err ? '!' : '✓'}</i>{toast.msg}</div>
      {/key}
    {/if}
  </div>
</div>
