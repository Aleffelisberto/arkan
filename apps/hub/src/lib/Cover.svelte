<script lang="ts" module>
  // capas que já falharam: o card aparece direto com a arte, sem tentar e piscar de novo
  const bad = new Set<string>()
</script>

<script lang="ts">
  import { thumb, type Game, type ThumbKind } from './api'
  import { placeholder } from './placeholder'

  // fit="box": capa inteira sobre uma cópia desfocada dela mesma (capas não são quadradas).
  // fit="fill": a imagem cobre tudo (fundos e capturas de tela).
  let {
    game,
    kind = 'Named_Boxarts',
    fit = 'box',
    w = 300,
    h = 300,
  }: { game: Game; kind?: ThumbKind; fit?: 'box' | 'fill'; w?: number; h?: number } = $props()

  let failed = $state(false)
  let loaded = $state(false)
  const src = $derived(thumb(game, kind))
  // mesma capa gerada sempre para o mesmo jogo: atualizar o estado não redesenha nem pisca
  const fallback = $derived(failed ? placeholder(game, kind === 'Named_Boxarts', w, h) : '')

  $effect(() => {
    failed = bad.has(src)
    loaded = false
  })
  function fail() {
    bad.add(src)
    failed = true
  }
</script>

<div class="cv {fit}" class:pixel={kind !== 'Named_Boxarts'}>
  {#if failed}
    {@html fallback}
  {:else}
    {#if fit === 'box'}<img class="blur" class:on={loaded} {src} alt="" draggable="false" loading="lazy" decoding="async" />{/if}
    <img class="main" loading="lazy" decoding="async" class:on={loaded} {src} alt="" draggable="false" onload={() => (loaded = true)} onerror={fail} />
  {/if}
</div>

<style>
  .cv { position: absolute; inset: 0; overflow: hidden; background: #0d0d10 }
  .cv :global(svg) { width: 100%; height: 100%; animation: fade .4s ease both }
  img { position: absolute; inset: 0; width: 100%; height: 100%; opacity: 0; transition: opacity .35s ease; user-select: none }
  img.on { opacity: 1 }
  .fill img { object-fit: cover }
  .box .main { object-fit: contain; filter: drop-shadow(0 6px 14px rgba(0,0,0,.6)) }
  .box .blur { object-fit: cover; filter: blur(16px) brightness(.55) saturate(1.3); transform: scale(1.25) }
  .pixel img { image-rendering: pixelated }
  @keyframes fade { from { opacity: 0 } }
</style>
