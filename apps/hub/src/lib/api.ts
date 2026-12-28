// Cliente das rotas do arkan-hub (servidor local em 127.0.0.1), no app do Mac e no navegador.

export type Console = 'SNES' | 'PS1' | 'PS2' | 'N64' | 'GBA' | 'PSP'

export interface Game {
  id: string
  title: string
  name: string
  region: string | null
  console: Console
  file: string | null
  size: number
  thumb: string
  system: string
  playable: boolean
  last: number
  seconds: number
  has_save: boolean
  has_state: boolean
  /** há um estado gravado ao sair: dá para continuar de onde parou */
  has_resume: boolean
  /** ponto de "continuar" da sessão anterior (segundos desde 1970) */
  prev_resume: number | null
  /** ajustes só deste jogo; null segue o geral */
  /** `resolution`: múltiplo da nativa (passos em State.resolution_steps); widescreen só no PS2 */
  settings: { resolution: number | null; widescreen: boolean | null }
  /** ajuste de compatibilidade que o Arkan liga sozinho neste jogo (lista compat/jogos.toml) */
  compat: Compat | null
  /** conquistas do RetroAchievements já vistas neste jogo (null se nunca carregou) */
  cheevos: { unlocked: number; total: number } | null
}

export interface Compat {
  /** o que muda, curto: "imagem por software" */
  fix: string
  /** por que, para o jogador */
  reason: string
  /** link do bug no emulador */
  issue: string | null
  /** resolução fixa enquanto o ajuste está ligado */
  resolution: number | null
  /** false: o jogador desligou neste jogo */
  on: boolean
}

export interface Achievement {
  id: number
  title: string
  description: string
  points: number
  badge: string
  badge_locked: string
  /** segundos desde 1970; 0 = bloqueada */
  unlocked: number
  progress?: string
  rarity: number
}

export interface CheevoGame {
  stem: string
  /** id do jogo na biblioteca, se ainda estiver lá */
  game: string | null
  console: Console | null
  thumb: string | null
  system: string | null
  title: string
  image: string
  game_id: number
  unlocked: number
  total: number
  points: number
  points_total: number
  updated: number
  achievements: Achievement[]
}

export interface Achievements {
  /** feitas sem internet, ainda não enviadas */
  pending: number
  user: { username: string; score: number } | null
  games: CheevoGame[]
}

export type Controls = { keyboard: Record<string, string>; gamepad: Record<string, string> }

export interface SyncState {
  dir: string | null
  last: number
  pulled: number
  pushed: number
  error: string | null
}

export interface State {
  folders: string[]
  folder_games?: number[]
  games: Game[]
  playing: { id: string; title: string; for: number } | null
  /** um jogo está abrindo (baixando o emulador, extraindo) */
  launching: boolean
  core_ready: boolean
  error: string | null
  /** muda a cada erro novo: a interface avisa uma vez só */
  error_seq: number
  controls: Controls
  sync: SyncState
  video: Video
  data_dir: string
  /** bateria do computador; null em desktop */
  battery: { pct: number; plugged: boolean } | null
  /** carga de cada controle que diz a sua; `pct` nulo é controle com fio */
  pads?: PadPower[]
  version: string
  ra: { username: string; score: number } | null
  cores: Record<Console, boolean>
  /** resoluções internas de cada console que tem o ajuste (as mesmas do menu do jogo) */
  resolution_steps: Partial<Record<Console, number[]>>
  /** jogos que apareceram sozinhos nas pastas; avisar quando seq muda */
  added: { seq: number; titles: string[] }
  /** arquivos das pastas que não viraram jogo, com o motivo (dir já vem pronto para mostrar) */
  skipped: { file: string; dir: string; reason: string }[]
  /** arquivos que acabaram de ficar de fora; avisar quando seq muda */
  skipped_new: { seq: number; files: string[] }
  /** ⌂ três vezes abre o Arkan fechado; ready: a instalação trouxe o arkan-watch */
  pad_launch: { on: boolean; ready: boolean }
  /** primeira busca nas pastas ainda rodando (a biblioteca vazia ainda não quer dizer nada) */
  scanning: boolean
  ps1_bios: string | null
  ps2_bios: string | null
  /** o PS2 renderiza com Vulkan; no macOS depende do MoltenVK ao lado do runtime */
  vulkan: boolean
  /** primeira abertura: recomendar vídeo para a tela; chip = processador ("Apple M1") */
  setup: { show: boolean; chip: string }
}

export interface Video {
  scanlines: boolean
  fullscreen: boolean
  scale: number
  /** resolução interna do PS2: 1 (nativa), 2, 4 ou 8 */
  ps2_resolution: number
  /** resolução interna do PS1: 1 (nativa, software) a 5; acima de 1 desenha pela GPU */
  ps1_resolution: number
  /** resolução interna do N64: 1 (nativa, software), 2 ou 4; acima de 1 desenha pela GPU */
  n64_resolution: number
  /** resolução interna do PSP: 1 (nativa, 272 linhas) a 4; sempre pela GPU */
  psp_resolution: number
  /** consoles 3D: redimensiona com bicúbico nítido em vez de repetir o pixel */
  sharp_3d: boolean
  /** como o SNES e o GBA chegam à tela; crt só no SNES, lcd só no GBA */
  snes_filter: Filter2d
  gba_filter: Filter2d
  /** GBA: cores da tela do aparelho (mGBA) */
  gba_color: boolean
  /** consoles 3D: pós-processamento do Arkan (FXAA; com realce de cor em aacolor) */
  postfx: PostFx
  /** PS2: filtro anisotrópico 16× e blending de precisão alta */
  ps2_enhanced: boolean
  /** PS2: mostra a abertura da BIOS ao abrir o jogo (o core pula por padrão) */
  ps2_bios_intro: boolean
  rumble: boolean
  /** PS2: widescreen 16:9 nos jogos com patch, se o jogo não tiver o seu ajuste */
  widescreen: boolean
  /** o app abre em tela cheia ("modo console") */
  hub_fullscreen: boolean
  /** minutos parado no hub até a proteção de tela (0: nunca) */
  screensaver_min: number
  /** abertura com logo e som ao abrir o Arkan */
  boot_intro: boolean
  /** volume dos jogos, 0 a 100 (separado do volume do computador) */
  game_volume: number
}

export type PostFx = 'off' | 'aa' | 'aacolor'

export type Filter2d = 'pixel' | 'smooth' | 'crt' | 'lcd'

/** Uma pasta no navegador de pastas do hub. */
export interface Browse {
  path: string
  parent: string | null
  /** pastas dentro desta, com o caminho já montado pelo hub (a barra muda no Windows) */
  dirs: { name: string; path: string }[]
  /** arquivos de jogo direto nesta pasta (estimativa pela extensão) */
  games: number
  places: { label: string; path: string }[]
}

export interface Suggestion {
  path: string
  label: string
  count: number
  added: boolean
  titles: string[]
}

// Token desta execução do hub: vem embutido no index.html e vai em todo POST, para que
// outros sites abertos no navegador não consigam mandar comandos ao hub.
let TOKEN = document.querySelector<HTMLMetaElement>('meta[name="arkan-token"]')?.content ?? ''

// O hub gera um token novo a cada execução: se ele reiniciou com a janela aberta, a página
// busca o index.html de novo (mesma origem) para pegar o token atual.
async function renewToken(): Promise<boolean> {
  try {
    const html = await (await fetch('/', { cache: 'no-store' })).text()
    const t = new DOMParser().parseFromString(html, 'text/html').querySelector<HTMLMetaElement>('meta[name="arkan-token"]')?.content
    if (!t || t === TOKEN) return false
    TOKEN = t
    return true
  } catch {
    return false
  }
}

async function send(path: string, body?: unknown): Promise<Response> {
  return fetch(path, body === undefined ? {} : {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'X-Arkan-Token': TOKEN },
    body: JSON.stringify(body),
  })
}

async function call<T>(path: string, body?: unknown): Promise<T> {
  let r: Response
  try {
    r = await send(path, body)
    if (r.status === 403 && body !== undefined && (await renewToken())) r = await send(path, body)
  } catch {
    throw new Error('o Arkan não está respondendo')
  }
  let j: any = null
  try {
    j = await r.json()
  } catch {
    // resposta sem JSON (servidor reiniciando, proxy): cai no erro abaixo
  }
  if (!r.ok || j === null) throw new Error(j?.error ?? `erro ${r.status}`)
  return j as T
}

/** Controle lido pelo próprio hub (mesmos nomes de botão do controls.json; stick com y para cima). */
export interface HubPad {
  name: string | null
  pressed: string[]
  stick: [number, number]
}

/** Último estado do controle lido pelo hub, atualizado por `watchHubPad`. */
export let hubPad: HubPad = { name: null, pressed: [], stick: [0, 0] }

/** Acompanha o controle lido pelo hub. Cada pedido espera a próxima mudança (`since`), então o
 *  aperto chega à página assim que acontece. Sem foco, espera um pouco entre os pedidos. */
export function watchHubPad(onChange?: () => void) {
  let seq = 0
  const tick = async () => {
    let wait = 0
    try {
      const q = document.hasFocus() ? `?since=${seq}` : ''
      const r = await fetch(`/api/pad${q}`, { cache: 'no-store' })
      if (r.ok) {
        hubPad = await r.json()
        seq = (hubPad as HubPad & { seq?: number }).seq ?? 0
        // trata o aperto já, sem esperar a próxima pintura da tela
        onChange?.()
      }
      if (!document.hasFocus()) wait = 400
    } catch {
      hubPad = { name: null, pressed: [], stick: [0, 0] }
      wait = 1000
    }
    setTimeout(tick, wait)
  }
  tick()
}

export const api = {
  state: () => call<State>('/api/state'),
  achievements: () => call<Achievements>('/api/achievements'),
  browse: (path: string) => call<Browse>(`/api/browse?path=${encodeURIComponent(path)}`),
  free: () => call<FreeList>('/api/free'),
  sysVolume: () => call<{ pct: number | null }>('/api/sysvol'),
  setSysVolume: (pct: number) => call<{ pct: number | null }>('/api/sysvol', { pct }),
  getFree: (id: string) => call<{ ok: boolean }>('/api/free', { id }),
  padSettings: () => call<{ ok: boolean }>('/api/pad-settings', {}),
  power: (action: 'sleep') => call<{ ok: boolean }>('/api/power', { action }),
  pickFolder: () => call<{ path: string | null }>('/api/pick', {}),
  suggest: () => call<Suggestion[]>('/api/suggest'),
  addFolder: (path: string) => call<{ found: number; new: string[]; state: State }>('/api/folders', { path }),
  removeFolder: (path: string) => call<State>('/api/folders/remove', { path }),
  rescan: () => call<State>('/api/rescan', {}),
  setVideo: (v: Partial<Video>) => call<State>('/api/video', v),
  setPadLaunch: (on: boolean) => call<State>('/api/pad-launch', { on }),
  setupDone: () => call<State>('/api/setup', {}),
  clearLibrary: () => call<State>('/api/library/clear', {}),
  raLogin: (username: string, password: string) => call<State>('/api/ra/login', { username, password }),
  raLogout: () => call<State>('/api/ra/logout', {}),
  launch: (id: string, resume = false) => call<State>('/api/launch', { id, resume }),
  previousResume: (id: string) => call<State>('/api/resume/previous', { id }),
  stop: () => call<State>('/api/stop', {}),
  setGame: (id: string, s: { resolution?: number | null; widescreen?: boolean | null; compat?: boolean }) => call<State>('/api/game', { id, ...s }),
  setControls: (c: Controls | { reset: true }) => call<State>('/api/controls', c),
  setSync: (path: string | null) => call<State>('/api/sync', { path }),
  syncNow: () => call<State>('/api/sync/now', {}),
}

// Artes do libretro-thumbnails (sem chave), pelo hub: ele baixa do espelho no GitHub uma
// vez e guarda no disco, então a biblioteca abre sem internet e sem refazer os pedidos.
export type ThumbKind = 'Named_Boxarts' | 'Named_Titles' | 'Named_Snaps'
export function thumb(g: Game, kind: ThumbKind): string {
  const repo = g.system.replace(/ /g, '_')
  // v: muda quando o cache antigo do navegador deve ser ignorado (2: symlinks do repositório)
  const q = new URLSearchParams({ repo, kind, name: g.thumb, v: '2' })
  return `/api/cover?${q}`
}

export function playtime(s: number): { big: string; unit: string } {
  if (s < 60) return { big: s ? '<1' : '0', unit: 'min' }
  if (s < 3600) return { big: String(Math.round(s / 60)), unit: 'min' }
  const h = s / 3600
  return { big: h < 10 ? h.toFixed(1).replace('.', ',') : String(Math.round(h)), unit: 'h' }
}

export function ago(t: number): string {
  if (!t) return 'nunca jogado'
  const d = Date.now() / 1000 - t
  if (d < 90) return 'agora há pouco'
  if (d < 3600) return `há ${Math.round(d / 60)} min`
  if (d < 86400) return `há ${Math.round(d / 3600)} h`
  const days = Math.round(d / 86400)
  return days == 1 ? 'ontem' : `há ${days} dias`
}

export function size(b: number): string {
  if (b < 1024 * 1024) return `${Math.max(1, Math.round(b / 1024))} KB`
  if (b < 1024 * 1024 * 1024) return `${(b / 1024 / 1024).toFixed(1).replace('.', ',')} MB`
  return `${(b / 1024 / 1024 / 1024).toFixed(2).replace('.', ',')} GB`
}

/** Carga de um controle: `pct` nulo é controle com fio (sem bateria). */
export type PadPower = { name: string; pct: number | null; plugged: boolean }

/** Caminho com a pasta pessoal trocada por "~" (Mac, Linux e Windows), para caber na tela. */
export const tilde = (p: string) => p.replace(/^(\/(Users|home)\/[^/]+|[A-Za-z]:\\Users\\[^\\]+)/, '~')

/** Jogo livre (homebrew distribuído de graça pelo autor), do catálogo do Arkan. */
export interface FreeGame {
  id: string
  title: string
  console: Console
  author: string
  year: number
  license: string
  page: string
  size: number
  desc: string
  installed: boolean
  /** id na biblioteca, quando já está nela */
  game_id: string | null
  /** 0 a 1 enquanto baixa */
  progress: number | null
  error: string | null
}
export interface FreeList {
  online: boolean
  games: FreeGame[]
}

