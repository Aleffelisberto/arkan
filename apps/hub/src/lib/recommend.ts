// Recomendação de vídeo para a tela e o computador: widescreen e a resolução interna de cada
// console 3D. Vale para a primeira abertura (e pelo botão nos ajustes de vídeo); o jogador
// escolhe antes de aplicar.

export interface Screen {
  /** pixels de verdade (pontos × densidade), como o jogo vai ocupar */
  width: number
  height: number
}

export interface Rec {
  widescreen: boolean
  ps1: number
  n64: number
  ps2: number
  psp: number
}

/** Tela onde a janela está, em pixels físicos. */
export function currentScreen(): Screen {
  const d = window.devicePixelRatio || 1
  return { width: Math.round(screen.width * d), height: Math.round(screen.height * d) }
}

/** Proporção legível: 16:9, 16:10, 4:3, 21:9 ou o número. */
export function aspectLabel(s: Screen): string {
  const r = s.width / s.height
  const known: [string, number][] = [['16:9', 16 / 9], ['16:10', 16 / 10], ['4:3', 4 / 3], ['5:4', 5 / 4], ['21:9', 64 / 27], ['3:2', 3 / 2]]
  const near = known.find(([, v]) => Math.abs(v - r) < 0.03)
  return near ? near[0] : `${r.toFixed(2)}:1`
}

/** A partir de 16:10 a tela é larga: o patch 16:9 do PS2 aproveita a largura. */
export const isWide = (s: Screen) => s.width / s.height >= 1.55

/**
 * GPU que aguenta 4× no PS2 e no N64. Medido: num M1 (e M2) comum o 4× cai abaixo de 60 fps
 * em cenas pesadas; Pro, Max, Ultra e os M3 em diante sobram.
 */
export function strongGpu(chip: string): boolean {
  if (/\b(Pro|Max|Ultra)\b/.test(chip)) return true
  const m = chip.match(/Apple M(\d+)/)
  return !!m && Number(m[1]) >= 3
}

/**
 * Resoluções nativas: PS1 e N64 ~240 linhas, PS2 448, PSP 272. A recomendada é a que chega mais
 * perto da altura da tela sem passar muito dela (acima disso só custa desempenho), limitada
 * pelo que a GPU aguenta e pelos passos que cada core aceita.
 */
export function recommend(s: Screen, chip: string): Rec {
  const strong = strongGpu(chip)
  const h = s.height
  // a maior que não passa da altura da tela (5% de folga): 1080 → 4× (960p), 1200 → 5×
  const ps1 = Math.max(1, Math.min(5, Math.floor((h * 1.05) / 240)))
  const n64 = h >= 900 && strong ? 4 : h >= 400 ? 2 : 1
  const ps2 = h >= 1400 && strong ? 4 : h >= 700 ? 2 : 1
  // PSP: 2× (544p) é leve até num M1; 3× (816p) e 4× (1088p) só com GPU forte e tela que mostre
  const psp = strong ? Math.max(2, Math.min(4, Math.floor((h * 1.05) / 272))) : h >= 500 ? 2 : 1
  return { widescreen: isWide(s), ps1, n64, ps2, psp }
}

/** Linhas aproximadas de uma resolução interna ("~960p"). */
export function linesLabel(console: 'PS1' | 'N64' | 'PS2' | 'PSP', r: number): string {
  const base = console === 'PS2' ? 448 : console === 'PSP' ? 272 : 240
  return `~${base * r}p`
}
