// Arte procedural (a mesma do protótipo): usada quando o jogo não tem capa no
// libretro-thumbnails ou quando não há internet.

const TH = [
  { sky: ['#2b1055', '#d53369', '#ffb347'], sun: '#ffe29a', far: '#6b2d6e', mid: '#43184f', near: '#1c0b24', spr: '#ffe9c7', clouds: 0, stars: 0, x: '' },
  { sky: ['#0a3d91', '#2fa4e7', '#c6ecff'], sun: '#ffffff', far: '#4f8fc0', mid: '#2b6c9c', near: '#103e63', spr: '#ffd23f', clouds: 1, stars: 0, x: 'waves' },
  { sky: ['#0f2027', '#2c5364', '#a8e063'], sun: '#f6ffb8', far: '#2e5f4a', mid: '#1c4433', near: '#0b2419', spr: '#ff6b6b', clouds: 0, stars: 0, x: 'trees' },
  { sky: ['#f6d365', '#fda085', '#ff6a3d'], sun: '#fff3c4', far: '#c8643c', mid: '#9b4426', near: '#5a2412', spr: '#2b2b2b', clouds: 0, stars: 0, x: '' },
  { sky: ['#03001e', '#2a0845', '#7303c0'], sun: '#ff4ecd', far: '#240b36', mid: '#150424', near: '#07010f', spr: '#5ef1ff', clouds: 0, stars: 1, x: 'city' },
  { sky: ['#5b86e5', '#9fd3ff', '#eef9ff'], sun: '#ffffff', far: '#c9dff2', mid: '#9dbfdf', near: '#ffffff', spr: '#d7263d', clouds: 1, stars: 0, x: 'snow' },
  { sky: ['#1a0000', '#6e0b0b', '#ff5e1a'], sun: '#ffd27a', far: '#3d0808', mid: '#240404', near: '#0e0101', spr: '#ffb000', clouds: 0, stars: 0, x: 'lava' },
  { sky: ['#000005', '#0b0b2b', '#232a6b'], sun: '#e8d8ff', far: '#1a1a40', mid: '#10102a', near: '#06060f', spr: '#9effa0', clouds: 0, stars: 1, x: 'planet' },
]
const SPR = [
  ['..XXXX..', '.XXXXXX.', '.XoXXoX.', '.XXXXXX.', '..XXXX..', '.XXXXXX.', 'X.XXXX.X', '..X..X..'],
  ['...XX...', '..XXXX..', '..XooX..', '...XX...', '.XXXXXX.', 'X.XXXX.X', '..X..X..', '.XX..XX.'],
  ['...X....', '..XXX...', '.XXXXX..', 'XXoXoXX.', 'XXXXXXX.', '.X.X.X..', 'X.....X.', '........'],
  ['........', '..XXXX..', '.XXXXXXX', 'XXXXXXXX', 'XoXXXXoX', '.o....o.', '........', '........'],
  ['X.....X.', 'XX...XX.', 'XXXXXXX.', 'XoXXXoX.', 'XXXXXXX.', '.XXXXX..', '.X...X..', '........'],
]

export function seed(s: string): number {
  let h = 2166136261
  for (const c of s) h = Math.imul(h ^ c.charCodeAt(0), 16777619)
  return h >>> 0
}

let uid = 0
const rng = (s: number) => () => {
  s = (s * 16807) % 2147483647
  return (s - 1) / 2147483646
}
const ridge = (r: () => number, w: number, h: number, base: number, amp: number, n: number) => {
  let d = `M0 ${h}`
  for (let i = 0; i <= n; i++) d += ` L${((i / n) * w).toFixed(1)} ${(base - r() * amp).toFixed(1)}`
  return d + ` L${w} ${h}Z`
}

export function art(key: string, w: number, h: number): string {
  const n = seed(key)
  const t = TH[n % TH.length]
  const r = rng((n % 2147483000) + 1)
  const id = 'a' + uid++
  const p: string[] = []
  p.push(`<defs><linearGradient id="${id}" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${t.sky[0]}"/><stop offset=".6" stop-color="${t.sky[1]}"/><stop offset="1" stop-color="${t.sky[2]}"/></linearGradient><radialGradient id="${id}g"><stop offset="0" stop-color="${t.sun}" stop-opacity=".55"/><stop offset="1" stop-color="${t.sun}" stop-opacity="0"/></radialGradient></defs>`)
  p.push(`<rect width="${w}" height="${h}" fill="url(#${id})"/>`)
  if (t.stars) for (let i = 0; i < 70; i++) { const s = r() < 0.15 ? 2.4 : 1.2; p.push(`<rect x="${(r() * w).toFixed(0)}" y="${(r() * h * 0.6).toFixed(0)}" width="${(s * w) / 400}" height="${(s * w) / 400}" fill="#fff" opacity="${(0.3 + r() * 0.7).toFixed(2)}"/>`) }
  const sx = w * (0.55 + r() * 0.3), sy = h * (0.22 + r() * 0.12), sr = Math.min(w, h) * (0.09 + r() * 0.05)
  p.push(`<circle cx="${sx}" cy="${sy}" r="${sr * 3.2}" fill="url(#${id}g)"/><circle cx="${sx}" cy="${sy}" r="${sr}" fill="${t.sun}"/>`)
  if (t.x == 'planet') p.push(`<circle cx="${w * 0.2}" cy="${h * 0.3}" r="${h * 0.16}" fill="#6a4fd1"/><ellipse cx="${w * 0.2}" cy="${h * 0.3}" rx="${h * 0.28}" ry="${h * 0.04}" fill="none" stroke="#c9b8ff" stroke-width="${h * 0.012}" opacity=".8"/>`)
  if (t.clouds) for (let i = 0; i < 5; i++) { const cx = r() * w, cy = h * (0.12 + r() * 0.3), cw = w * (0.12 + r() * 0.14); p.push(`<g fill="#fff" opacity="${(0.55 + r() * 0.3).toFixed(2)}"><ellipse cx="${cx}" cy="${cy}" rx="${cw}" ry="${cw * 0.22}"/><ellipse cx="${cx - cw * 0.35}" cy="${cy - cw * 0.12}" rx="${cw * 0.45}" ry="${cw * 0.26}"/><ellipse cx="${cx + cw * 0.25}" cy="${cy - cw * 0.16}" rx="${cw * 0.4}" ry="${cw * 0.28}"/></g>`) }
  p.push(`<path d="${ridge(r, w, h, h * 0.62, h * 0.22, 9)}" fill="${t.far}"/>`)
  if (t.x == 'city') for (let x = 0; x < w; ) { const bw = w * (0.04 + r() * 0.05), bh = h * (0.12 + r() * 0.28); p.push(`<rect x="${x}" y="${h * 0.78 - bh}" width="${bw}" height="${bh + h * 0.3}" fill="${t.mid}"/>`); for (let wy = h * 0.78 - bh + h * 0.02; wy < h * 0.76; wy += h * 0.035) for (let wx = x + bw * 0.15; wx < x + bw * 0.85; wx += bw * 0.25) if (r() < 0.35) p.push(`<rect x="${wx}" y="${wy}" width="${bw * 0.12}" height="${h * 0.014}" fill="${r() < 0.5 ? '#ff4ecd' : '#5ef1ff'}" opacity=".85"/>`); x += bw + w * 0.006 }
  else p.push(`<path d="${ridge(r, w, h, h * 0.74, h * 0.14, 14)}" fill="${t.mid}"/>`)
  if (t.x == 'lava') p.push(`<path d="M${w * 0.48} ${h * 0.74} L${w * 0.56} ${h * 0.5} L${w * 0.62} ${h * 0.5} L${w * 0.72} ${h * 0.74}Z" fill="#2a0303"/><ellipse cx="${w * 0.59}" cy="${h * 0.49}" rx="${w * 0.05}" ry="${h * 0.02}" fill="#ff7a1a"/>`)
  p.push(`<path d="${ridge(r, w, h, h * 0.86, h * 0.06, 6)}" fill="${t.near}"/>`)
  if (t.x == 'trees') for (let i = 0; i < 14; i++) { const tx = r() * w, th = h * (0.1 + r() * 0.12), ty = h * 0.86; p.push(`<path d="M${tx} ${ty - th} L${tx + th * 0.32} ${ty} L${tx - th * 0.32} ${ty}Z" fill="#06180f"/>`) }
  if (t.x == 'waves') for (let i = 0; i < 6; i++) { const y = h * (0.88 + i * 0.02); p.push(`<path d="M0 ${y} Q ${w * 0.25} ${y - h * 0.012} ${w * 0.5} ${y} T ${w} ${y}" stroke="#bfe6ff" stroke-width="${h * 0.004}" fill="none" opacity=".5"/>`) }
  if (t.x == 'snow') for (let i = 0; i < 40; i++) p.push(`<circle cx="${r() * w}" cy="${r() * h}" r="${h * 0.004}" fill="#fff" opacity=".8"/>`)
  const sp = SPR[(n >>> 5) % SPR.length], ps = Math.max(2, Math.round(h * 0.03)), bx = w * 0.24, by = h * 0.86 - ps * 8
  sp.forEach((row, y) => [...row].forEach((c, x) => { if (c != '.') p.push(`<rect x="${bx + x * ps}" y="${by + y * ps}" width="${ps}" height="${ps}" fill="${c == 'o' ? '#111' : t.spr}"/>`) }))
  return `<svg viewBox="0 0 ${w} ${h}" preserveAspectRatio="xMidYMid slice">${p.join('')}</svg>`
}
