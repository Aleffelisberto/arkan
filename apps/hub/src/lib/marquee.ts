// Texto que não cabe (cortado com reticências) passa devagar de um lado para o outro e volta,
// como nos menus dos consoles. Os títulos andam sempre; o resto só no item em foco (o CSS
// decide, por `.mq`). Um observador só para a página: nada a ligar em cada elemento.

// só elementos de uma linha (nowrap): num texto que quebra, o recuo mudaria as quebras e a
// altura da linha, e o item pularia
const SELECTOR = ['.gtitle h1', '.ahead h2', '.lgrid .it p', '.ag b', '.opt .val'].join(',')

function check(el: HTMLElement, force: boolean) {
  // mesmo texto já medido: não mexe (tirar a classe reiniciaria a animação a cada mudança
  // em outro canto da página, como o relógio)
  const text = el.textContent ?? ''
  if (!force && el.dataset.mqt === text) return
  el.dataset.mqt = text
  // mede sem a animação: com ela o recuo do texto muda a conta
  el.classList.remove('mq')
  const over = el.scrollWidth - el.clientWidth
  if (over > 2) {
    el.style.setProperty('--mq', `-${over}px`)
    // ~90 px por segundo, mais as pausas nas pontas (no keyframe)
    el.style.setProperty('--mqd', `${(over / 90 + 1.2).toFixed(1)}s`)
    el.classList.add('mq')
  } else {
    el.style.removeProperty('--mq')
    el.style.removeProperty('--mqd')
  }
}

export function watchMarquee(root: HTMLElement) {
  let pending = 0
  let force = false
  const scan = () => {
    pending = 0
    root.querySelectorAll<HTMLElement>(SELECTOR).forEach((el) => check(el, force))
    force = false
  }
  const later = () => {
    if (!pending) pending = window.setTimeout(scan, 150)
  }
  // larguras mudaram (janela, fonte): mede tudo de novo
  const remeasure = () => {
    force = true
    later()
  }
  const mo = new MutationObserver(later)
  mo.observe(root, { childList: true, subtree: true, characterData: true })
  const ro = new ResizeObserver(remeasure)
  ro.observe(root)
  // a fonte embutida chega depois do primeiro desenho e muda as larguras
  document.fonts?.ready.then(remeasure)
  later()
  return () => {
    mo.disconnect()
    ro.disconnect()
    clearTimeout(pending)
  }
}
