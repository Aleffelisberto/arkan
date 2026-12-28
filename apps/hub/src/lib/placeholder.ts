// Capa gerada para jogo sem capa no libretro-thumbnails (ou sem internet).
//
// Segue um padrão: na capa, a mídia do console (cartucho, disco, estojo ou UMD, desenhados do zero,
// sem logos) com uma etiqueta na cor do console, uma estampa e o nome do jogo; no fundo, só a
// estampa. A estampa, a posição do brilho e os detalhes vêm do id do jogo, então
// cada jogo tem a sua e ela nunca muda (o mesmo SVG sempre: nada pisca ao atualizar a tela).

import type { Console, Game } from './api'

const PAL: Record<Console, string[]> = {
  SNES: ['#7c62c9', '#b9a9e6', '#5a46a8'],
  PS1: ['#9a9aa8', '#5c5c6a', '#c8c8d2'],
  PS2: ['#2a5ae0', '#6ea0ff', '#163a9c'],
  N64: ['#e63c3c', '#f0c828', '#28aa5a', '#3264e6'],
  GBA: ['#6a52e0', '#a896ff', '#4632b4'],
  PSP: ['#3a9ab4', '#8fd0de', '#1e5a6e'],
}
const NAME: Record<Console, string> = { SNES: 'SUPER NINTENDO', PS1: 'PLAYSTATION', PS2: 'PLAYSTATION 2', N64: 'NINTENDO 64', GBA: 'GAME BOY ADVANCE', PSP: 'PLAYSTATION PORTABLE' }

function seed(s: string): number {
  let h = 2166136261
  for (const c of s) h = Math.imul(h ^ c.charCodeAt(0), 16777619)
  return h >>> 0
}
const rng = (s: number) => () => {
  s = (s * 16807) % 2147483647
  return (s - 1) / 2147483646
}
const esc = (t: string) => t.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')

/** Quebra o nome em até `max` linhas de ~`cols` letras (a última ganha "…" se sobrar). */
function lines(title: string, cols: number, max: number): string[] {
  const out: string[] = []
  let cur = ''
  for (const w of title.replace(/\s*\(.*?\)\s*/g, ' ').trim().split(/\s+/)) {
    if (cur && (cur + ' ' + w).length > cols) {
      out.push(cur)
      cur = w
    } else cur = cur ? cur + ' ' + w : w
  }
  if (cur) out.push(cur)
  if (out.length > max) {
    out.length = max
    out[max - 1] = out[max - 1].replace(/\s*\S*$/, '') + '…'
  }
  return out
}

/** Estampa: anéis, listras, pontos ou losangos, na cor do console e bem apagada. */
function pattern(kind: number, r: () => number, w: number, h: number, pal: string[]): string {
  const p: string[] = []
  const c = (i: number) => pal[i % pal.length]
  if (kind === 0) {
    // anéis saindo de um canto
    const cx = r() < 0.5 ? w * 0.85 : w * 0.15, cy = h * (0.2 + r() * 0.2)
    for (let i = 1; i <= 9; i++) p.push(`<circle cx="${cx}" cy="${cy}" r="${(i * Math.max(w, h)) / 9}" fill="none" stroke="${c(i)}" stroke-width="${w * 0.012}" opacity="${0.22 - i * 0.018}"/>`)
  } else if (kind === 1) {
    // listras diagonais
    const step = w * (0.07 + r() * 0.04)
    for (let x = -h; x < w + h; x += step) p.push(`<path d="M${x} 0 L${x + h} ${h}" stroke="${c(Math.round(x / step))}" stroke-width="${step * 0.28}" opacity=".13"/>`)
  } else if (kind === 2) {
    // grade de pontos que some para baixo
    const step = w * 0.08
    for (let y = step / 2; y < h * 0.7; y += step)
      for (let x = step / 2; x < w; x += step) p.push(`<circle cx="${x}" cy="${y}" r="${w * 0.011}" fill="${c(Math.round(x / step + y / step))}" opacity="${(0.32 * (1 - y / (h * 0.7))).toFixed(2)}"/>`)
  } else {
    // losangos grandes sobrepostos (o losango do Arkan)
    for (let i = 0; i < 4; i++) {
      const s = w * (0.25 + r() * 0.35), x = w * r(), y = h * r() * 0.6
      p.push(`<rect x="${x - s / 2}" y="${y - s / 2}" width="${s}" height="${s}" fill="${c(i)}" opacity=".12" transform="rotate(45 ${x} ${y})"/>`)
    }
  }
  return p.join('')
}

const memo = new Map<string, string>()

/**
 * Etiqueta da mídia: fundo nas cores do console, a estampa do jogo e o nome embaixo.
 * `x, y, w, h` em unidades do desenho (300×300); `round` arredonda os cantos.
 */
function label(id: string, game: Game, n: number, r: () => number, pal: string[], x: number, y: number, w: number, h: number, round: number, opts: { cols: number; fs: number; maxLines?: number; center?: boolean; titleY?: number; nameY?: number }): string {
  const p: string[] = []
  p.push(`<clipPath id="${id}l"><rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${round}"/></clipPath>`)
  p.push(`<linearGradient id="${id}lg" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="${pal[0]}"/><stop offset="1" stop-color="${pal[pal.length - 1]}"/></linearGradient>`)
  p.push(`<g clip-path="url(#${id}l)"><rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#${id}lg)"/>`)
  p.push(`<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="#000" opacity=".35"/>`)
  p.push(`<g transform="translate(${x} ${y})">${pattern(n % 4, r, w, h, ['#fff', ...pal])}</g>`)
  // escurece embaixo para o nome ler bem
  p.push(`<linearGradient id="${id}ls" x1="0" y1="0" x2="0" y2="1"><stop offset=".35" stop-color="#000" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity=".7"/></linearGradient>`)
  p.push(`<rect x="${x}" y="${y}" width="${w}" height="${h}" fill="url(#${id}ls)"/>`)
  const ls = lines(game.title, opts.cols, opts.maxLines ?? 3)
  const lh = opts.fs * 1.12
  const pad = w * 0.08
  const y0 = (opts.titleY ?? y + h - pad) - (ls.length - 1) * lh
  // no disco o texto fica centralizado, dentro do círculo
  const tx = opts.center ? x + w / 2 : x + pad
  const anchor = opts.center ? ' text-anchor="middle"' : ''
  ls.forEach((l, i) => p.push(`<text x="${tx}" y="${y0 + i * lh}"${anchor} font-family="Figtree, sans-serif" font-weight="700" font-size="${opts.fs}" fill="#fff">${esc(l)}</text>`))
  p.push(`<text x="${tx}" y="${opts.nameY ?? y + pad + 6}"${anchor} font-family="Geist Mono, monospace" font-size="${opts.fs * 0.42}" letter-spacing="1.2" fill="#fff" opacity=".8">${NAME[game.console] ?? game.console}</text>`)
  p.push('</g>')
  return p.join('')
}

/** A mídia do console, desenhada do zero (sem logos): cartucho, disco, estojo ou UMD. */
function media(game: Game, n: number, r: () => number, pal: string[], id: string): string {
  const p: string[] = []
  // sombra no "chão"
  p.push(`<ellipse cx="150" cy="268" rx="105" ry="10" fill="#000" opacity=".45"/>`)
  switch (game.console) {
    case 'SNES': {
      // cartucho largo e cinza-claro, com estrias nas laterais embaixo
      p.push(`<path d="M42 70 Q42 56 56 56 H244 Q258 56 258 70 V246 Q258 256 248 256 H52 Q42 256 42 246 Z" fill="#c9c9d1"/>`)
      p.push(`<path d="M42 70 Q42 56 56 56 H244 Q258 56 258 70 V78 H42 Z" fill="#dcdce2"/>`)
      for (let i = 0; i < 6; i++) p.push(`<rect x="50" y="${206 + i * 7}" width="22" height="3" rx="1.5" fill="#a4a4ae"/><rect x="228" y="${206 + i * 7}" width="22" height="3" rx="1.5" fill="#a4a4ae"/>`)
      p.push(label(id, game, n, r, pal, 70, 84, 160, 150, 6, { cols: 13, fs: 17 }))
      break
    }
    case 'N64': {
      // cartucho escuro, mais largo em cima, com frisos nos lados
      p.push(`<path d="M50 52 Q50 42 60 42 H240 Q250 42 250 52 L242 252 Q242 260 234 260 H66 Q58 260 58 252 Z" fill="#3c3c44"/>`)
      for (let i = 0; i < 9; i++) p.push(`<rect x="60" y="${150 + i * 11}" width="8" height="5" rx="1" fill="#2a2a30"/><rect x="232" y="${150 + i * 11}" width="8" height="5" rx="1" fill="#2a2a30"/>`)
      p.push(label(id, game, n, r, pal, 76, 58, 148, 128, 5, { cols: 13, fs: 16 }))
      p.push(`<rect x="110" y="214" width="80" height="26" rx="4" fill="#2f2f36"/>`)
      break
    }
    case 'GBA': {
      // cartucho pequeno, com o canto de cima chanfrado e a etiqueta quase toda
      p.push(`<path d="M80 58 H196 L222 84 V246 Q222 256 212 256 H88 Q78 256 78 246 V60 Z" fill="#9c9ca8"/>`)
      p.push(`<rect x="118" y="44" width="64" height="18" rx="4" fill="#8a8a96"/>`)
      p.push(label(id, game, n, r, pal, 90, 92, 120, 140, 5, { cols: 11, fs: 15 }))
      break
    }
    case 'PS1': {
      // disco com a etiqueta impressa e o miolo transparente
      p.push(`<clipPath id="${id}d"><circle cx="150" cy="148" r="116"/></clipPath>`)
      p.push(`<circle cx="150" cy="148" r="118" fill="#d8d8e0"/>`)
      p.push(`<g clip-path="url(#${id}d)">${label(id, game, n, r, pal, 32, 30, 236, 236, 0, { cols: 14, fs: 17, maxLines: 2, center: true, titleY: 228, nameY: 80 })}</g>`)
      p.push(`<circle cx="150" cy="148" r="34" fill="#e6e6ec"/><circle cx="150" cy="148" r="26" fill="#bcbcc6"/><circle cx="150" cy="148" r="12" fill="#0c0c11"/>`)
      p.push(`<path d="M80 70 A100 100 0 0 1 150 40" stroke="#fff" stroke-width="10" opacity=".12" fill="none" stroke-linecap="round"/>`)
      break
    }
    case 'PSP': {
      // UMD: capinha de plástico escuro com o topo arredondado, a etiqueta quase toda na
      // frente e, em cima, a janelinha por onde se vê o disco
      p.push(`<path d="M58 96 Q58 40 150 34 Q242 40 242 96 V246 Q242 258 230 258 H70 Q58 258 58 246 Z" fill="#26262e"/>`)
      p.push(`<path d="M58 96 Q58 40 150 34 Q242 40 242 96 V104 Q242 52 150 46 Q58 52 58 104 Z" fill="#3a3a44"/>`)
      p.push(`<circle cx="150" cy="70" r="20" fill="#9aa0ac"/><circle cx="150" cy="70" r="13" fill="#c4c8d0"/><circle cx="150" cy="70" r="5" fill="#26262e"/>`)
      p.push(`<path d="M134 62 A18 18 0 0 1 150 52" stroke="#fff" stroke-width="3" opacity=".35" fill="none" stroke-linecap="round"/>`)
      p.push(label(id, game, n, r, pal, 72, 100, 156, 146, 6, { cols: 13, fs: 16 }))
      p.push(`<rect x="100" y="250" width="100" height="4" rx="2" fill="#1a1a20"/>`)
      break
    }
    default: {
      // PS2: estojo de DVD preto com a capa por dentro do plástico
      p.push(`<rect x="72" y="22" width="156" height="240" rx="8" fill="#141418"/>`)
      p.push(`<rect x="72" y="22" width="12" height="240" rx="4" fill="#0c0c0f"/>`)
      p.push(label(id, game, n, r, pal, 88, 30, 132, 224, 3, { cols: 11, fs: 16, maxLines: 4 }))
      p.push(`<rect x="88" y="30" width="132" height="224" rx="3" fill="url(#${id}gl)"/>`)
      p.push(`<linearGradient id="${id}gl" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#fff" stop-opacity=".14"/><stop offset=".4" stop-color="#fff" stop-opacity="0"/></linearGradient>`)
    }
  }
  return p.join('')
}

/** Capa (a mídia do console com o nome) ou fundo (só a estampa, para telas e capturas). */
export function placeholder(game: Game, cover: boolean, w: number, h: number): string {
  const key = `${game.id}:${cover}:${w}x${h}`
  const hit = memo.get(key)
  if (hit) return hit
  const n = seed(game.id)
  const r = rng((n % 2147483000) + 1)
  const pal = PAL[game.console] ?? PAL.PS1
  const id = 'ph' + n.toString(36) + (cover ? 'c' : 'f') + w
  let svg: string
  if (cover) {
    // fundo escuro com o brilho do console, e a mídia no meio
    const bg = `<defs><radialGradient id="${id}b" cx="150" cy="40" r="260" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="${pal[0]}" stop-opacity=".45"/><stop offset="1" stop-color="#000" stop-opacity="0"/></radialGradient></defs><rect width="300" height="300" fill="#0c0c11"/><rect width="300" height="300" fill="url(#${id}b)"/>`
    svg = `<svg viewBox="0 0 300 300" preserveAspectRatio="xMidYMid meet">${bg}${media(game, n, r, pal, id)}</svg>`
  } else {
    const gx = (0.2 + r() * 0.6) * w
    const p: string[] = []
    p.push(`<defs><radialGradient id="${id}" cx="${gx}" cy="0" r="${Math.max(w, h) * 1.1}" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="${pal[0]}" stop-opacity=".55"/><stop offset=".55" stop-color="${pal[pal.length - 1]}" stop-opacity=".12"/><stop offset="1" stop-color="#000" stop-opacity="0"/></radialGradient></defs>`)
    p.push(`<rect width="${w}" height="${h}" fill="#0c0c11"/><rect width="${w}" height="${h}" fill="url(#${id})"/>`)
    p.push(pattern(n % 4, r, w, h, pal))
    svg = `<svg viewBox="0 0 ${w} ${h}" preserveAspectRatio="xMidYMid slice">${p.join('')}</svg>`
  }
  memo.set(key, svg)
  return svg
}
