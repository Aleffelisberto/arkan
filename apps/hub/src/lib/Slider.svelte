<script lang="ts">
  // Só a barra (0 a 100), para controle, teclado e mouse. Focada, ◀ ▶ levam para trás ou para
  // frente: o `move` da navegação espacial manda o evento "slide" em vez de trocar o foco. Com o
  // mouse, clicar ou arrastar na barra.
  let {
    value,
    step = 5,
    label,
    format = (v: number) => (v === 0 ? 'mudo' : `${v}%`),
    compact = false,
    onchange,
  }: {
    value: number
    step?: number
    label: string
    format?: (v: number) => string
    /** barra mais curta (menu rápido) */
    compact?: boolean
    onchange: (v: number) => void
  } = $props()

  let box: HTMLDivElement
  let track: HTMLDivElement
  let dragging = $state(false)

  const clamp = (v: number) => Math.max(0, Math.min(100, Math.round(v / step) * step))
  const at = (x: number) => {
    const r = track.getBoundingClientRect()
    return clamp(((x - r.left) / r.width) * 100)
  }
  function set(v: number) {
    if (v !== value) onchange(v)
  }

  $effect(() => {
    const slide = (e: Event) => {
      const d = (e as CustomEvent<number>).detail
      // valor fora da grade (ex.: 37 vindo do sistema) anda até o próximo passo
      const next = d > 0 ? Math.floor(value / step + 1) * step : Math.ceil(value / step) * step - step
      set(clamp(next))
    }
    box.addEventListener('slide', slide)
    return () => box.removeEventListener('slide', slide)
  })

  function down(e: PointerEvent) {
    box.focus({ preventScroll: true })
    dragging = true
    box.setPointerCapture(e.pointerId)
    set(at(e.clientX))
  }
  function drag(e: PointerEvent) {
    if (dragging) set(at(e.clientX))
  }
  function up(e: PointerEvent) {
    dragging = false
    if (box.hasPointerCapture(e.pointerId)) box.releasePointerCapture(e.pointerId)
  }
</script>

<div
  class="sl"
  class:drag={dragging}
  class:compact
  bind:this={box}
  data-f
  data-slider
  tabindex="0"
  role="slider"
  aria-label={label}
  aria-valuemin="0"
  aria-valuemax="100"
  aria-valuenow={value}
  aria-valuetext={format(value)}
  onpointerdown={down}
  onpointermove={drag}
  onpointerup={up}
  onpointercancel={up}
>
  <div class="tr" bind:this={track}>
    <div class="fi" style:width="{value}%"></div>
    <div class="th" style:left="{value}%"></div>
  </div>
</div>

<style>
  .sl {
    display: flex;
    align-items: center;
    flex-shrink: 0;
    padding: 10px 14px;
    border-radius: 999px;
    cursor: pointer;
    touch-action: none;
    outline: none;
    transition: background 0.15s;
  }
  .sl:focus,
  .sl:hover {
    background: rgba(255, 255, 255, 0.08);
  }
  .sl:focus {
    box-shadow: 0 0 0 2px #fff;
  }
  .tr {
    position: relative;
    width: 180px;
    height: 6px;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.14);
  }
  .compact .tr {
    width: 110px;
  }
  .compact {
    padding: 7px 10px;
  }
  .fi {
    position: absolute;
    inset: 0 auto 0 0;
    border-radius: 3px;
    background: rgba(255, 255, 255, 0.75);
  }
  .sl:focus .fi {
    background: #fff;
  }
  .th {
    position: absolute;
    top: 50%;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    transform: translate(-50%, -50%);
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.5);
    transition: transform 0.15s;
  }
  .sl:focus .th,
  .sl.drag .th {
    transform: translate(-50%, -50%) scale(1.2);
  }
</style>
