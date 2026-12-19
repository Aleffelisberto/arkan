<script lang="ts">
  // Teclado na tela, para digitar com o controle (caminho de pasta, login do RetroAchievements).
  // As teclas são botões com data-f: a navegação espacial do hub anda por elas como em
  // qualquer tela. No controle, A digita, X apaga, Y põe espaço, Start confirma e B fecha.
  import { untrack } from 'svelte'
  import { snd } from './sound'

  let {
    target,
    press = $bindable(),
    ondone,
    onclose,
  }: { target: HTMLInputElement; press?: (k: string) => void; ondone: () => void; onclose: () => void } = $props()

  let shift = $state(false)
  // o hub recria o teclado para cada campo, então o valor inicial basta
  let value = $state(untrack(() => target.value))
  const secret = untrack(() => target.type === 'password')

  const ROWS = [
    ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0', '-'],
    ['q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p', '_'],
    ['a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l', '/', '~'],
    ['z', 'x', 'c', 'v', 'b', 'n', 'm', '.', '@', '(', ')'],
  ]

  function type(k: string) {
    if (k === '⌫') value = value.slice(0, -1)
    else value += k
    // atualiza o campo de verdade (e o bind:value de quem o usa)
    target.value = value
    target.dispatchEvent(new Event('input', { bubbles: true }))
    snd('move')
  }
  press = (k: string) => type(k)

  const key = (k: string) => (shift ? k.toUpperCase() : k)
</script>

<!-- clicar fora fecha -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<div class="oskwrap" role="dialog" aria-label="Teclado na tela" tabindex="-1" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="osk" id="osk">
    <div class="field mono">{secret ? '•'.repeat(value.length) : value}<i></i></div>
    {#each ROWS as row, r (r)}
      <div class="row">
        {#each row as k (k)}
          <button class="k" data-f onclick={() => type(key(k))}>{key(k)}</button>
        {/each}
      </div>
    {/each}
    <div class="row">
      <button class="k w" class:on={shift} data-f onclick={() => ((shift = !shift), snd('switch'))}>⇧ Maiúsc.</button>
      <button class="k xw" data-f onclick={() => type(' ')}>espaço <small>Y</small></button>
      <button class="k w" data-f onclick={() => type('⌫')}>⌫ <small>X</small></button>
      <button class="k w ok" data-f onclick={ondone}>OK <small>Start</small></button>
    </div>
    <p>B fecha · o texto fica no campo</p>
  </div>
</div>

<style>
  .oskwrap { position: absolute; inset: 0; z-index: 60; display: flex; align-items: flex-end; justify-content: center; background: rgba(0,0,0,.45); padding-bottom: 70px }
  .osk { background: rgba(16,16,22,.96); border-radius: 22px; padding: 18px; box-shadow: inset 0 0 0 1px var(--line), 0 20px 60px rgba(0,0,0,.6); animation: up .2s ease both }
  .field { height: 44px; display: flex; align-items: center; padding: 0 14px; margin-bottom: 12px; border-radius: 12px; background: #000; font-size: 16px; box-shadow: inset 0 0 0 1px var(--line); overflow: hidden; white-space: nowrap }
  .field i { width: 2px; height: 20px; background: #fff; margin-left: 2px; animation: blink 1s steps(1) infinite }
  .row { display: flex; gap: 6px; margin-top: 6px }
  .k { width: 52px; height: 46px; border-radius: 10px; background: rgba(255,255,255,.06); font-size: 17px; box-shadow: inset 0 0 0 1px var(--line) }
  .k small { font-size: 10px; color: var(--dim); margin-left: 4px }
  .k.w { width: 128px; font-size: 14px }
  .k.xw { flex: 1; font-size: 14px }
  .k.on { background: rgba(255,255,255,.2) }
  .k.ok { background: #fff; color: #000 }
  .k.ok small { color: #555 }
  .k:focus { box-shadow: 0 0 0 3px #fff; background: rgba(255,255,255,.16); outline: none }
  .k.ok:focus { box-shadow: 0 0 0 3px #000, 0 0 0 6px #fff }
  p { margin: 12px 0 0; font-size: 12px; color: var(--dim); text-align: center }
  @keyframes up { from { transform: translateY(20px); opacity: 0 } }
  @keyframes blink { 50% { opacity: 0 } }
</style>
