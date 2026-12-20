<script lang="ts">
  // Navegador de pastas do próprio Arkan: anda com o direcional, A entra na pasta, B sobe.
  // Existe porque o seletor do sistema (Finder) não funciona com controle.
  import { api, tilde, type Browse } from './api'
  import { snd } from './sound'

  let { onpick, onmoved }: { onpick: (path: string) => void; onmoved: () => void } = $props()

  let cur = $state<Browse | null>(null)
  let err = $state('')
  // de onde veio: B volta para lá antes de fechar
  let trail: string[] = []

  async function open(path: string, push = true) {
    try {
      const b = await api.browse(path)
      if (push && cur) trail.push(cur.path)
      cur = b
      err = ''
      onmoved()
    } catch (e) {
      err = (e as Error).message
    }
  }

  /** B: volta à pasta anterior; retorna false quando não tem mais para onde voltar. */
  export function up(): boolean {
    const prev = trail.pop()
    if (prev == null) return false
    snd('back')
    void open(prev, false)
    return true
  }

  void open('', false)
</script>

<div class="fb" id="browse">
  <div class="fbh">
    <h1>Escolher pasta</h1>
    <p class="mono">{cur ? tilde(cur.path) : '…'}</p>
  </div>
  {#if cur}
    <div class="fbcols">
      <div class="places">
        {#each cur.places as p (p.path)}
          <button class="pl" class:on={cur.path === p.path} data-f onclick={() => { snd('move'); open(p.path) }}>{p.label}</button>
        {/each}
      </div>
      <div class="list">
        <button class="use" data-f onclick={() => onpick(cur!.path)}>
          <b>Usar esta pasta</b>
          <span>{cur.games ? `${cur.games} ${cur.games === 1 ? 'arquivo de jogo' : 'arquivos de jogo'} aqui, e o Arkan olha as pastas dentro dela também` : 'o Arkan também olha as pastas dentro dela'}</span>
        </button>
        {#if cur.parent}
          <button class="li dir" data-f onclick={() => { snd('back'); open(cur!.parent!) }}><span>‹ Pasta de cima</span></button>
        {/if}
        {#each cur.dirs as d (d.path)}
          <button class="li dir" data-f onclick={() => { snd('move'); open(d.path) }}>
            <span><svg viewBox="0 0 24 24"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" /></svg>{d.name}</span><span class="v">›</span>
          </button>
        {:else}
          <p class="empty">Nenhuma pasta aqui dentro.</p>
        {/each}
      </div>
    </div>
  {/if}
  {#if err}<p class="empty">{err}</p>{/if}
</div>

<style>
  .fb{position:absolute;inset:0;z-index:20;background:radial-gradient(ellipse at 50% 0%,rgb(26,26,34),rgb(6,6,7) 45%,#000 75%);padding:70px 96px 70px;display:flex;flex-direction:column;animation:bgin .25s ease both}
  .fbh h1{font:500 28px Figtree;letter-spacing:-.02em}
  .fbh p{color:var(--dim);font-size:13px;margin-top:6px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
  .fbcols{display:grid;grid-template-columns:220px 1fr;gap:24px;margin-top:22px;min-height:0;flex:1}
  .places{display:flex;flex-direction:column;gap:4px;overflow-y:auto;scrollbar-width:none;padding:4px}
  .pl{text-align:left;padding:11px 14px;border-radius:10px;color:var(--dim);font-size:14px}
  .pl.on{color:var(--fg);background:rgba(255,255,255,.06)}
  .pl:focus{box-shadow:0 0 0 3px #fff;color:var(--fg)}
  .list{overflow-y:auto;scrollbar-width:none;padding:4px}
  .use{display:flex;flex-direction:column;gap:3px;width:100%;text-align:left;padding:16px 18px;border-radius:12px;background:#fff;color:#000;margin-bottom:12px}
  .use b{font-size:15px;font-weight:600}
  .use span{font-size:12.5px;color:rgba(0,0,0,.6)}
  .use:focus{box-shadow:0 0 0 3px #000,0 0 0 6px #fff}
  .dir span:first-child{display:flex;align-items:center;gap:12px;font-size:14px}
  .dir svg{width:18px;height:18px;stroke:var(--dim);stroke-width:1.8;fill:none;flex-shrink:0}
  .empty{color:var(--dim);font-size:13px;padding:14px 4px}
</style>
