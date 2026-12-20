<script lang="ts">
  // Abertura ao ligar: o "A" se desenha, o losango acende e o nome aparece, com um acorde.
  // Dura uns 4 s, com uma saída lenta (o logo esmaece e desfoca enquanto o Arkan aparece por
  // trás). Qualquer botão pula: quem chama decide quando acabar (`ondone`).
  import { onMount } from 'svelte'
  import { snd } from './sound'

  let { ondone }: { ondone: () => void } = $props()
  let out = $state(false)

  onMount(() => {
    snd('boot')
    const a = setTimeout(() => (out = true), 2600)
    const b = setTimeout(ondone, 3800)
    return () => {
      clearTimeout(a)
      clearTimeout(b)
    }
  })
</script>

<div class="boot" class:out aria-hidden="true">
  <svg viewBox="0 0 512 512">
    <defs>
      <clipPath id="boot-feet"><rect x="0" y="0" width="512" height="452" /></clipPath>
    </defs>
    <polyline class="arc" points="96,560 256,84 416,560" clip-path="url(#boot-feet)" />
    <rect class="dia" x="226" y="296" width="60" height="60" transform="rotate(45 256 326)" />
  </svg>
  <p>ARKAN</p>
</div>

<style>
  .boot{position:absolute;inset:0;z-index:40;background:#000;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:26px;transition:opacity 1.2s cubic-bezier(.4,0,.2,1)}
  .boot.out{opacity:0}
  .boot svg,.boot p{transition:transform 1.2s cubic-bezier(.4,0,.2,1),filter 1.2s ease}
  .boot.out svg,.boot.out p{transform:scale(1.08);filter:blur(6px)}
  svg{width:150px;height:150px;overflow:visible;filter:drop-shadow(0 0 18px rgba(255,255,255,.35))}
  .arc{fill:none;stroke:#fff;stroke-width:44;stroke-linejoin:miter;stroke-miterlimit:10;stroke-dasharray:1100;stroke-dashoffset:1100;animation:draw 1.2s cubic-bezier(.6,0,.2,1) .2s forwards}
  .dia{fill:#fff;opacity:0;transform-box:fill-box;transform-origin:center;animation:pop .55s cubic-bezier(.2,1.6,.4,1) 1.3s forwards}
  p{font:400 22px 'Geist Mono';letter-spacing:.9em;margin-right:-.9em;color:#fff;opacity:0;animation:fade .8s ease 1.5s forwards}
  @keyframes draw{to{stroke-dashoffset:0}}
  @keyframes pop{from{opacity:0;transform:rotate(45deg) scale(.2)}to{opacity:1;transform:rotate(45deg) scale(1)}}
  @keyframes fade{from{opacity:0;letter-spacing:1.4em}to{opacity:.85;letter-spacing:.9em}}
</style>
