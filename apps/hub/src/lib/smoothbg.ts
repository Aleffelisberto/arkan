// Fundo das telas internas: um brilho que sai do alto e some no preto.
//
// Feito com radial-gradient, um degradê tão escuro tem poucos tons (de 26 a 0) e cada tom vira
// um anel visível. Aqui ele é desenhado num canvas com uma queda suave e um ruído de meio tom
// (dithering), que esconde os degraus. Cada combinação é desenhada uma vez só.

const W = 1280
const H = 720
const cache = new Map<string, Promise<string>>()

export type Glow = { x: number; rgb: [number, number, number] }

function draw({ x, rgb }: Glow): Promise<string> {
  const c = document.createElement('canvas')
  c.width = W
  c.height = H
  const ctx = c.getContext('2d')!
  const img = ctx.createImageData(W, H)
  const d = img.data
  const cx = x * W
  // elipse larga e baixa, como "ellipse at x 0%": some por volta de 75% da altura
  const rx = W * 0.95
  const ry = H * 1.05
  for (let py = 0; py < H; py++) {
    const dy = py / ry
    for (let px = 0; px < W; px++) {
      const dx = (px - cx) / rx
      const t = Math.min(1, Math.sqrt(dx * dx + dy * dy))
      // queda suave (smoothstep invertido), sem quina no fim
      const k = 1 - t * t * (3 - 2 * t)
      // ruído triangular de ±1 tom: troca os anéis por um grão invisível
      const n = Math.random() + Math.random() - 1
      const i = (py * W + px) * 4
      d[i] = rgb[0] * k + n
      d[i + 1] = rgb[1] * k + n
      d[i + 2] = rgb[2] * k + n
      d[i + 3] = 255
    }
  }
  ctx.putImageData(img, 0, 0)
  return new Promise((ok) => c.toBlob((b) => ok(b ? URL.createObjectURL(b) : ''), 'image/png'))
}

/** Ação do Svelte: `<div class="shade" use:glow={{ x: 0.5, rgb: [26, 26, 34] }}>`. */
export function glow(node: HTMLElement, g: Glow) {
  const key = `${g.x}:${g.rgb.join(',')}`
  let p = cache.get(key)
  if (!p) cache.set(key, (p = draw(g)))
  node.style.background = '#000'
  void p.then((url) => {
    if (url) node.style.background = `#000 url(${url}) center / 100% 100% no-repeat`
  })
}
