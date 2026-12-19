// Cliente das rotas do arkan-hub. No app Tauri estas funções viram `invoke(...)`.

export type Console = 'SNES' | 'PS1' | 'PS2' | 'N64' | 'GBA'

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
  version: string
  ra: { username: string; score: number } | null
  cores: Record<Console, boolean>
  /** jogos que apareceram sozinhos nas pastas; avisar quando seq muda */
  added: { seq: number; titles: string[] }
  ps1_bios: string | null
  ps2_bios: string | null
  /** o PS2 renderiza com Vulkan; no macOS depende do MoltenVK ao lado do runtime */
  vulkan: boolean
}

export interface Video {
  scanlines: boolean
  fullscreen: boolean
  scale: number
  /** resolução interna do PS2: 1 (nativa), 2, 4 ou 8 */
  ps2_resolution: number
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
const TOKEN = document.querySelector<HTMLMetaElement>('meta[name="arkan-token"]')?.content ?? ''

async function call<T>(path: string, body?: unknown): Promise<T> {
  let r: Response
  try {
    r = await fetch(path, body === undefined ? {} : {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', 'X-Arkan-Token': TOKEN },
      body: JSON.stringify(body),
    })
  } catch {
    throw new Error('o hub não está respondendo')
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

export const api = {
  state: () => call<State>('/api/state'),
  suggest: () => call<Suggestion[]>('/api/suggest'),
  addFolder: (path: string) => call<{ found: number; new: string[]; state: State }>('/api/folders', { path }),
  removeFolder: (path: string) => call<State>('/api/folders/remove', { path }),
  rescan: () => call<State>('/api/rescan', {}),
  setVideo: (v: Partial<Video>) => call<State>('/api/video', v),
  clearLibrary: () => call<State>('/api/library/clear', {}),
  raLogin: (username: string, password: string) => call<State>('/api/ra/login', { username, password }),
  raLogout: () => call<State>('/api/ra/logout', {}),
  launch: (id: string, resume = false) => call<State>('/api/launch', { id, resume }),
  stop: () => call<State>('/api/stop', {}),
  setControls: (c: Controls | { reset: true }) => call<State>('/api/controls', c),
  setSync: (path: string | null) => call<State>('/api/sync', { path }),
  syncNow: () => call<State>('/api/sync/now', {}),
}

// Artes do libretro-thumbnails (sem chave), pelo hub: ele baixa do espelho no GitHub uma
// vez e guarda no disco, então a biblioteca abre sem internet e sem refazer os pedidos.
export type ThumbKind = 'Named_Boxarts' | 'Named_Titles' | 'Named_Snaps'
export function thumb(g: Game, kind: ThumbKind): string {
  const repo = g.system.replace(/ /g, '_')
  const q = new URLSearchParams({ repo, kind, name: g.thumb })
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
