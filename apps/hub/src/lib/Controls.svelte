<script lang="ts">
  // Tela de controles: cada botão do console com a tecla e o botão do controle que o
  // acionam. Escolher uma célula e apertar a tecla/botão troca; se ela já era de outro
  // botão, os dois trocam de lugar (nada fica sem tecla).
  import { hubPad, type Controls } from './api'
  import { snd } from './sound'

  let {
    controls,
    usingPad = false,
    capturing = $bindable(false),
    onsave,
    onreset,
  }: {
    controls: Controls
    usingPad?: boolean
    capturing?: boolean
    onsave: (c: Controls) => void
    onreset: () => void
  } = $props()

  const BUTTONS: [string, string][] = [
    ['up', 'Cima'], ['down', 'Baixo'], ['left', 'Esquerda'], ['right', 'Direita'],
    ['b', 'B · ✕ · A do N64'], ['a', 'A · ○'], ['y', 'Y · □ · B do N64'], ['x', 'X · △'],
    ['l', 'L · L1'], ['r', 'R · R1'], ['l2', 'L2 · Z do N64'], ['r2', 'R2'],
    ['l3', 'L3'], ['r3', 'R3'], ['start', 'Start'], ['select', 'Select'],
  ]

  // Gamepad API (mapeamento "standard") → nomes do gilrs, que o runtime usa
  const PAD = ['South', 'East', 'West', 'North', 'LeftTrigger', 'RightTrigger', 'LeftTrigger2', 'RightTrigger2',
    'Select', 'Start', 'LeftThumb', 'RightThumb', 'DPadUp', 'DPadDown', 'DPadLeft', 'DPadRight']
  const PAD_LABEL: Record<string, string> = {
    South: 'A / ✕ (embaixo)', East: 'B / ○ (direita)', West: 'X / □ (esquerda)', North: 'Y / △ (em cima)',
    LeftTrigger: 'LB / L1', RightTrigger: 'RB / R1', LeftTrigger2: 'LT / L2', RightTrigger2: 'RT / R2',
    LeftThumb: 'L3', RightThumb: 'R3', Start: 'Start', Select: 'Select',
    DPadUp: 'Direcional ↑', DPadDown: 'Direcional ↓', DPadLeft: 'Direcional ←', DPadRight: 'Direcional →',
  }

  function keyLabel(code: string) {
    if (!code) return '—'
    const arrows: Record<string, string> = { ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→' }
    if (arrows[code]) return arrows[code]
    if (/^Key[A-Z]$/.test(code)) return code.slice(3)
    if (/^Digit\d$/.test(code)) return code.slice(5)
    if (/^Numpad/.test(code)) return 'Num ' + code.slice(6)
    return code.replace(/Left$/, ' esq.').replace(/Right$/, ' dir.').replace('Backspace', '⌫ Backspace').replace('Enter', '⏎ Enter')
  }

  // teclas que o Arkan usa (menu, salvar/carregar, tela cheia) e não podem virar botão
  const RESERVED = /^(Escape|F\d{1,2}|Meta.*|Tab)$/

  let wait = $state<{ btn: string; dev: 'keyboard' | 'gamepad' } | null>(null)

  function assign(dev: 'keyboard' | 'gamepad', btn: string, value: string) {
    const map = { ...controls[dev] }
    const old = map[btn]
    const other = Object.keys(map).find((k) => k !== btn && map[k] === value)
    if (other && old) map[other] = old
    map[btn] = value
    onsave({ ...controls, [dev]: map })
    snd('found')
  }

  function stop() {
    wait = null
    // solta a captura depois que o evento atual termina (a tecla não vira navegação)
    setTimeout(() => (capturing = false), 150)
  }

  function start(btn: string, dev: 'keyboard' | 'gamepad') {
    snd('ok')
    wait = { btn, dev }
    capturing = true
    if (dev === 'gamepad') waitPad()
  }

  function onKey(e: KeyboardEvent) {
    if (!wait) return
    e.preventDefault()
    e.stopPropagation()
    if (e.code === 'Escape') {
      snd('back')
      return stop()
    }
    if (wait.dev !== 'keyboard') return
    if (RESERVED.test(e.code) || !e.code) {
      snd('bump')
      return
    }
    assign('keyboard', wait.btn, e.code)
    stop()
  }

  // espera todos os botões soltarem e então pega o próximo apertado
  function waitPad() {
    let released = false
    const t0 = performance.now()
    const step = () => {
      if (!wait || wait.dev !== 'gamepad') return
      const pads = [...(navigator.getGamepads?.() ?? [])].filter(Boolean) as Gamepad[]
      const pressed = pads.flatMap((p) => p.buttons.map((b, i) => (b.pressed ? i : -1)).filter((i) => i >= 0))
      // o controle lido pelo hub já vem com os nomes do jogo: tem prioridade sobre a numeração do Chrome
      const named = hubPad.pressed
      if (!released) released = pressed.length === 0 && named.length === 0
      else if (named.length) {
        if (named.includes('Mode')) {
          snd('back')
          return stop()
        }
        const n = named.find((x) => PAD.includes(x))
        if (n) {
          assign('gamepad', wait.btn, n)
          return stop()
        }
      } else if (pressed.length) {
        const i = pressed[0]
        if (i === 16) {
          // botão central: reservado para o menu; cancela
          snd('back')
          return stop()
        }
        if (PAD[i]) {
          assign('gamepad', wait.btn, PAD[i])
          return stop()
        }
      }
      if (performance.now() - t0 > 8000) {
        snd('bump')
        return stop()
      }
      requestAnimationFrame(step)
    }
    requestAnimationFrame(step)
  }
</script>

<svelte:window onkeydowncapture={onKey} />

<div class="ctl">
  <div class="hd"><span>Botão</span><span>Teclado</span><span>Controle</span></div>
  {#each BUTTONS as [id, label] (id)}
    <div class="r">
      <span class="lab">{label}</span>
      <button class="cell" class:wait={wait?.btn === id && wait.dev === 'keyboard'} data-f onclick={() => start(id, 'keyboard')} aria-label="Tecla de {label}">
        {wait?.btn === id && wait.dev === 'keyboard' ? 'aperte uma tecla…' : keyLabel(controls.keyboard[id])}
      </button>
      <button class="cell" class:wait={wait?.btn === id && wait.dev === 'gamepad'} data-f onclick={() => start(id, 'gamepad')} aria-label="Botão do controle de {label}">
        {wait?.btn === id && wait.dev === 'gamepad' ? 'aperte um botão…' : (PAD_LABEL[controls.gamepad[id]] ?? controls.gamepad[id] ?? '—')}
      </button>
    </div>
  {/each}
  <div class="r">
    <span class="lab dim">I J K L · analógico direito (C do N64), se não usadas acima</span>
    <button class="cell reset" data-f onclick={() => (snd('back'), onreset())}>Voltar ao padrão</button>
    <span class="dim">{usingPad ? 'Esc / botão central: cancelar' : 'Esc cancela'}</span>
  </div>
</div>

<style>
  .ctl { display: flex; flex-direction: column; gap: 4px }
  .hd, .r { display: grid; grid-template-columns: 1.2fr 1fr 1fr; gap: 8px; align-items: center }
  .hd { font-size: 12px; color: var(--dim); padding: 0 4px 4px; text-transform: uppercase; letter-spacing: .08em }
  .lab { font-size: 14px }
  .dim { font-size: 12px; color: var(--dim) }
  .cell { height: 36px; border-radius: 10px; background: rgba(255,255,255,.05); box-shadow: inset 0 0 0 1px var(--line); font-size: 13.5px; text-align: left; padding: 0 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis }
  .cell:focus { box-shadow: 0 0 0 3px #fff; outline: none; background: rgba(255,255,255,.12) }
  .cell.wait { background: #fff; color: #000; animation: pulse 1s ease infinite }
  .cell.reset { text-align: center }
  @keyframes pulse { 50% { opacity: .7 } }
</style>
