// Efeitos sonoros sintetizados na hora (Web Audio), como no protótipo.
//
// Os efeitos têm um contexto de áudio só deles, separado da música: o reverb e as notas da
// música pesam no processamento, e um efeito no mesmo contexto podia sair atrasado.

let AC: AudioContext | null = null
let MUSIC: AudioContext | null = null
let out: GainNode
let NOISE: AudioBuffer
let on = localStorage.getItem('arkan-sfx') !== '0'

function init(): boolean {
  if (AC) return true
  try {
    AC = new AudioContext({ latencyHint: 'interactive' })
  } catch {
    return false
  }
  // um passa-baixa suave tira o brilho áspero dos efeitos
  const soft = AC.createBiquadFilter()
  soft.type = 'lowpass'
  soft.frequency.value = 3800
  soft.Q.value = 0.5
  soft.connect(AC.destination)
  out = AC.createGain()
  out.gain.value = 0.8
  out.connect(soft)
  NOISE = AC.createBuffer(1, AC.sampleRate, AC.sampleRate)
  const ch = NOISE.getChannelData(0)
  for (let i = 0; i < ch.length; i++) ch[i] = Math.random() * 2 - 1
  return true
}

const mf = (m: number) => 440 * 2 ** ((m - 69) / 12)

function tone(t: number, f: number, dur: number, { type = 'sine' as OscillatorType, g = 0.1, a = 0.005, f2 = 0 } = {}) {
  const ac = AC!
  const o = ac.createOscillator(), e = ac.createGain()
  o.type = type
  o.frequency.setValueAtTime(f, t)
  if (f2) o.frequency.exponentialRampToValueAtTime(f2, t + dur)
  e.gain.setValueAtTime(0, t)
  e.gain.linearRampToValueAtTime(g, t + a)
  e.gain.exponentialRampToValueAtTime(0.0001, t + Math.max(dur, a + 0.01))
  o.connect(e)
  e.connect(out)
  o.start(t)
  o.stop(t + dur + 0.05)
}

function noise(t: number, dur: number, { g = 0.1, f = 6000, f2 = 0, q = 1 } = {}) {
  const ac = AC!
  const n = ac.createBufferSource(), fl = ac.createBiquadFilter(), e = ac.createGain()
  n.buffer = NOISE
  fl.type = 'bandpass'
  fl.frequency.setValueAtTime(f, t)
  if (f2) fl.frequency.exponentialRampToValueAtTime(f2, t + dur)
  fl.Q.value = q
  e.gain.setValueAtTime(g, t)
  e.gain.exponentialRampToValueAtTime(0.0001, t + dur)
  n.connect(fl)
  fl.connect(e)
  e.connect(out)
  n.start(t, Math.random() * 0.5)
  n.stop(t + dur + 0.05)
}

/** Toque de marimba: fundamental em seno e um parcial alto que some rápido (madeira). */
function pluck(t: number, f: number, g: number, dur = 0.12) {
  tone(t, f, dur, { g, a: 0.003 })
  tone(t, f * 4, dur * 0.25, { g: g * 0.18, a: 0.002 })
}

const SFX = {
  // navegação: um toque curto e grave, macio (antes: triângulo a 1480 Hz, agudo)
  move: (t: number) => pluck(t, mf(74), 0.055, 0.09),
  bump: (t: number) => tone(t, 150, 0.09, { g: 0.1, f2: 90 }),
  ok: (t: number) => { pluck(t, mf(76), 0.06, 0.1); pluck(t + 0.055, mf(83), 0.05, 0.16) },
  back: (t: number) => { pluck(t, mf(79), 0.05, 0.08); pluck(t + 0.055, mf(72), 0.05, 0.14) },
  switch: (t: number) => { noise(t, 0.22, { g: 0.07, f: 700, f2: 5000, q: 2 }); tone(t + 0.05, 1046, 0.12, { g: 0.05 }) },
  launch: (t: number) => { noise(t, 0.5, { g: 0.06, f: 300, f2: 6000, q: 1.5 }); [0, 4, 7, 12].forEach((n, i) => tone(t + 0.08 + i * 0.06, mf(72 + n), 0.5, { type: 'triangle', g: 0.05 })) },
  found: (t: number) => [0, 4, 7, 12].forEach((n, i) => tone(t + i * 0.07, mf(84 + n), 0.35, { g: 0.06 })),
  // abertura: um sopro que sobe e um acorde aberto que fica soando, como um console ligando
  boot: (t: number) => {
    noise(t, 0.9, { g: 0.05, f: 200, f2: 4000, q: 1.2 })
    ;[0, 7, 12, 16, 19].forEach((n, i) => tone(t + 0.35 + i * 0.09, mf(60 + n), 1.8, { g: 0.045, a: 0.02 }))
    tone(t + 0.95, mf(96), 1.2, { g: 0.02, a: 0.01 })
  },
  error: (t: number) => { tone(t, 220, 0.14, { type: 'square', g: 0.04 }); tone(t + 0.12, 180, 0.2, { type: 'square', g: 0.04 }) },
}
export type Sfx = keyof typeof SFX

export function snd(name: Sfx) {
  if (!on || !init()) return
  if (AC!.state === 'suspended') AC!.resume()
  SFX[name](AC!.currentTime + 0.005)
}

/** Contexto de áudio da música de fundo (null se o navegador não tiver). */
export function audioCtx(): AudioContext | null {
  if (!MUSIC) {
    try {
      MUSIC = new AudioContext()
    } catch {
      return null
    }
  }
  return MUSIC
}

/** Destrava os dois contextos (navegador comum: só depois de um gesto). */
export function unlockAudio() {
  if (init() && AC!.state === 'suspended') void AC!.resume()
  const m = audioCtx()
  if (m?.state === 'suspended') void m.resume()
}

export const sfxOn = () => on
export function setSfx(v: boolean) {
  on = v
  localStorage.setItem('arkan-sfx', v ? '1' : '0')
}
