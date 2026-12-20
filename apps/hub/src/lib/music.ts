// Música de fundo do hub, composta na hora (Web Audio): calma, melancólica, com cara de fita
// velha. Nada de arquivo de áudio: acordes fixos e uma melodia sorteada a cada volta, então
// ela nunca se repete igual.
//
// Camadas: pad quente (serras desafinadas num passa-baixa), baixo, arpejo de piano elétrico,
// melodia esparsa de caixinha de música, eco, reverb e um chiado de fita bem baixo. Um LFO
// lento desafina tudo junto ("wow" de fita cassete), que é de onde vem a nostalgia.

import { audioCtx } from './sound'

const BPM = 64
const BEAT = 60 / BPM
const BAR = BEAT * 4
/** cada acorde dura dois compassos */
const BARS_PER_CHORD = 2

interface Chord {
  bass: number
  pad: number[]
  /** notas do arpejo, de baixo para cima */
  arp: number[]
}

// Fmaj7 → Em7 → Am9 → Dm9 (lá menor): desce devagar e volta, sem resolver de vez.
const CHORDS: Chord[] = [
  { bass: 41, pad: [57, 60, 64, 67], arp: [65, 69, 72, 76] },
  { bass: 40, pad: [55, 59, 62, 64], arp: [64, 67, 71, 74] },
  { bass: 45, pad: [60, 64, 67, 71], arp: [69, 72, 76, 79] },
  { bass: 38, pad: [53, 57, 60, 64], arp: [62, 65, 69, 72] },
]
/** pentatônica de lá menor, na região da melodia */
const MELODY = [69, 72, 74, 76, 79, 81, 84]

const mf = (m: number) => 440 * 2 ** ((m - 69) / 12)
const pick = <T>(a: T[]) => a[Math.floor(Math.random() * a.length)]

let ac: AudioContext | null = null
let master: GainNode
let bus: GainNode
let send: GainNode
let wow: GainNode
let timer: ReturnType<typeof setInterval> | null = null
let nextBar = 0
let bar = 0
let lastNote = 76
let playing = false
let stopTimer: ReturnType<typeof setTimeout> | null = null

const VOLUME = 0.1

function build(c: AudioContext) {
  master = c.createGain()
  master.gain.value = 0
  master.connect(c.destination)

  // tudo passa por um passa-baixa: som abafado de fita
  const tape = c.createBiquadFilter()
  tape.type = 'lowpass'
  tape.frequency.value = 3200
  tape.Q.value = 0.3
  tape.connect(master)

  bus = c.createGain()
  bus.connect(tape)

  // reverb: resposta ao impulso de ruído que decai em ~4 s
  const verb = c.createConvolver()
  const len = Math.floor(c.sampleRate * 4)
  const ir = c.createBuffer(2, len, c.sampleRate)
  for (let ch = 0; ch < 2; ch++) {
    const d = ir.getChannelData(ch)
    for (let i = 0; i < len; i++) d[i] = (Math.random() * 2 - 1) * (1 - i / len) ** 3
  }
  verb.buffer = ir
  const wet = c.createGain()
  wet.gain.value = 0.45
  verb.connect(wet)
  wet.connect(tape)
  bus.connect(verb)

  // eco pontuado, cada vez mais escuro (só arpejo e melodia mandam para ele)
  send = c.createGain()
  const delay = c.createDelay(2)
  delay.delayTime.value = BEAT * 0.75
  const fb = c.createGain()
  fb.gain.value = 0.35
  const dark = c.createBiquadFilter()
  dark.type = 'lowpass'
  dark.frequency.value = 1800
  send.connect(delay)
  delay.connect(dark)
  dark.connect(fb)
  fb.connect(delay)
  dark.connect(bus)
  send.connect(bus)

  // wow de fita: desafina tudo junto, bem devagar
  const lfo = c.createOscillator()
  lfo.frequency.value = 0.3
  wow = c.createGain()
  wow.gain.value = 6 // cents
  lfo.connect(wow)
  lfo.start()

  // chiado de fita, quase inaudível
  const n = c.createBuffer(1, c.sampleRate * 2, c.sampleRate)
  const d = n.getChannelData(0)
  for (let i = 0; i < d.length; i++) d[i] = Math.random() * 2 - 1
  const hiss = c.createBufferSource()
  hiss.buffer = n
  hiss.loop = true
  const hf = c.createBiquadFilter()
  hf.type = 'bandpass'
  hf.frequency.value = 5000
  hf.Q.value = 0.4
  const hg = c.createGain()
  hg.gain.value = 0.006
  hiss.connect(hf)
  hf.connect(hg)
  hg.connect(master)
  hiss.start()
}

function osc(c: AudioContext, type: OscillatorType, f: number, t: number, end: number, detune = 0) {
  const o = c.createOscillator()
  o.type = type
  o.frequency.value = f
  o.detune.value = detune
  wow.connect(o.detune)
  o.start(t)
  o.stop(end)
  o.onended = () => wow.disconnect(o.detune)
  return o
}

function pad(c: AudioContext, notes: number[], t: number, dur: number) {
  const f = c.createBiquadFilter()
  f.type = 'lowpass'
  f.frequency.setValueAtTime(500, t)
  f.frequency.linearRampToValueAtTime(1100, t + dur * 0.5)
  f.frequency.linearRampToValueAtTime(600, t + dur + 3)
  const g = c.createGain()
  g.gain.setValueAtTime(0, t)
  g.gain.linearRampToValueAtTime(0.05, t + 2.5)
  g.gain.setValueAtTime(0.05, t + dur)
  g.gain.linearRampToValueAtTime(0, t + dur + 3)
  f.connect(g)
  g.connect(bus)
  for (const m of notes) {
    for (const det of [-7, 7]) osc(c, 'sawtooth', mf(m), t, t + dur + 3.1, det).connect(f)
  }
}

function bass(c: AudioContext, m: number, t: number, dur: number) {
  const g = c.createGain()
  g.gain.setValueAtTime(0, t)
  g.gain.linearRampToValueAtTime(0.16, t + 1.2)
  g.gain.setValueAtTime(0.16, t + dur - 0.5)
  g.gain.linearRampToValueAtTime(0, t + dur + 1.5)
  g.connect(bus)
  osc(c, 'sine', mf(m), t, t + dur + 1.6).connect(g)
}

/** piano elétrico: fundamental com um pouco da oitava, ataque macio e decaimento longo */
function keys(c: AudioContext, m: number, t: number, vel: number) {
  const g = c.createGain()
  g.gain.setValueAtTime(0, t)
  g.gain.linearRampToValueAtTime(vel, t + 0.012)
  g.gain.exponentialRampToValueAtTime(0.0001, t + 2.4)
  g.connect(bus)
  g.connect(send)
  osc(c, 'sine', mf(m), t, t + 2.5).connect(g)
  const h = c.createGain()
  h.gain.value = 0.25
  h.connect(g)
  osc(c, 'sine', mf(m) * 2, t, t + 2.5).connect(h)
}

/** caixinha de música: triângulo agudo com um brilho que some rápido */
function bell(c: AudioContext, m: number, t: number, vel: number) {
  const g = c.createGain()
  g.gain.setValueAtTime(0, t)
  g.gain.linearRampToValueAtTime(vel, t + 0.006)
  g.gain.exponentialRampToValueAtTime(0.0001, t + 3.2)
  g.connect(bus)
  g.connect(send)
  osc(c, 'triangle', mf(m), t, t + 3.3).connect(g)
  const sh = c.createGain()
  sh.gain.setValueAtTime(vel * 0.5, t)
  sh.gain.exponentialRampToValueAtTime(0.0001, t + 0.4)
  sh.connect(bus)
  osc(c, 'sine', mf(m) * 3, t, t + 0.5).connect(sh)
}

/** um atraso de até 30 ms, como quem toca de verdade (só para frente: nunca antes do agora) */
const human = () => Math.random() * 0.03

function scheduleBar(c: AudioContext, t: number) {
  const chord = CHORDS[Math.floor(bar / BARS_PER_CHORD) % CHORDS.length]
  const first = bar % BARS_PER_CHORD === 0
  if (first) {
    pad(c, chord.pad, t, BAR * BARS_PER_CHORD)
    bass(c, chord.bass, t, BAR * BARS_PER_CHORD)
  }
  // arpejo em colcheias que sobe e desce, com notas faltando de vez em quando
  const order = [0, 1, 2, 3, 2, 1, 2, 3]
  // as primeiras voltas só têm pad e arpejo; a melodia entra depois
  const density = bar < 4 ? 0.45 : 0.7
  order.forEach((i, k) => {
    if (k > 0 && Math.random() > density) return
    keys(c, chord.arp[i], t + k * (BEAT / 2) + human(), 0.035 + Math.random() * 0.02)
  })
  // melodia: frases curtas e esparsas, andando por grau perto da nota anterior
  if (bar >= 4 && Math.random() < 0.6) {
    let beat = pick([0, 1, 2])
    while (beat < 4) {
      const near = MELODY.filter((m) => Math.abs(m - lastNote) <= 5 && m !== lastNote)
      // prefere as notas do acorde (soam "resolvidas"); as outras dão a melancolia
      const chordy = near.filter((m) => chord.arp.some((a) => (a - m) % 12 === 0))
      lastNote = Math.random() < 0.6 && chordy.length ? pick(chordy) : pick(near.length ? near : MELODY)
      bell(c, lastNote, t + beat * BEAT + human(), 0.05 + Math.random() * 0.02)
      beat += pick([1, 1.5, 2, 2])
    }
  }
}

function tick() {
  if (!ac || !playing) return
  // Com a janela de lado, o navegador segura os timers. Ao voltar, a música recomeça do agora:
  // recuperar os compassos perdidos agendaria centenas de notas de uma vez e entupiria o áudio,
  // atrasando também os sons do menu (que usam o mesmo contexto).
  if (nextBar < ac.currentTime) nextBar = ac.currentTime + 0.1
  while (nextBar < ac.currentTime + 1.5) {
    scheduleBar(ac, nextBar)
    nextBar += BAR
    bar++
  }
}

/** Toca (ou continua) a música, entrando devagar. */
export function startMusic() {
  if (playing) return
  const c = audioCtx()
  if (!c) return
  if (!ac) {
    ac = c
    build(c)
  }
  if (c.state === 'suspended') void c.resume()
  if (stopTimer) {
    clearTimeout(stopTimer)
    stopTimer = null
  }
  playing = true
  const now = c.currentTime
  master.gain.cancelScheduledValues(now)
  master.gain.setValueAtTime(master.gain.value, now)
  master.gain.linearRampToValueAtTime(VOLUME, now + 4)
  // volta do começo da progressão se tinha parado de vez
  if (nextBar < now + 0.05) {
    nextBar = now + 0.1
    bar = 0
  }
  tick()
  timer ??= setInterval(tick, 250)
}

/** Some devagar (o que já estava agendado termina no silêncio). */
export function stopMusic(fade = 1.5) {
  if (!playing || !ac) return
  playing = false
  const now = ac.currentTime
  master.gain.cancelScheduledValues(now)
  master.gain.setValueAtTime(master.gain.value, now)
  master.gain.linearRampToValueAtTime(0, now + fade)
  if (timer) clearInterval(timer)
  timer = null
  stopTimer = setTimeout(() => {
    // depois do fade, recomeça do início na próxima vez
    nextBar = 0
  }, fade * 1000 + 100)
}

/** O contexto de áudio ainda espera um gesto do usuário (política de autoplay). */
export const musicBlocked = () => playing && ac?.state === 'suspended'

let on = localStorage.getItem('arkan-music') !== '0'
export const musicOn = () => on
export function setMusic(v: boolean) {
  on = v
  localStorage.setItem('arkan-music', v ? '1' : '0')
}
