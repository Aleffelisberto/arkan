<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { api, ago, playtime, type Game, type State, type Suggestion } from './lib/api'
  import Cover from './lib/Cover.svelte'
  import { snd, sfxOn, setSfx } from './lib/sound'

  type Scr = 'home' | 'lib' | 'add' | 'set'
  const CONS = ['Todos', 'SNES', 'PS1', 'N64', 'GBA'] as const
  type Con = (typeof CONS)[number]
  type Item = { kind: 'game'; g: Game } | { kind: 'add' } | { kind: 'all' }
  const ROWMAX = 10
  const TILE = 208 + 14

  let st = $state<State | null>(null)
  let stack = $state<Scr[]>(['home'])
  const top = $derived(stack[stack.length - 1])
  let con = $state<Con>('Todos')
  let idx = $state(0)
  let toast = $state<{ msg: string; err: boolean; id: number } | null>(null)
  let launching = $state<string | null>(null)
  let clock = $state('')
  let scale = $state(1)
  let sound = $state(sfxOn())

  // tela "ajustes"
  const CATS = ['Biblioteca', 'Vídeo', 'Som', 'RetroAchievements', 'Controles', 'Sobre'] as const
  type Cat = (typeof CATS)[number]
  let cat = $state<Cat>('Biblioteca')
  let confirmClear = $state(false)
  let raUser = $state('')
  let raPass = $state('')
  let raBusy = $state(false)

  // tela "adicionar jogos"
  let sugg = $state<Suggestion[] | null>(null)
  let pathInput = $state('')
  let busy = $state(false)
  let added = $state<{ label: string; found: number; fresh: Game[] } | null>(null)

  const games = $derived(st?.games ?? [])
  const byCon = (c: Con) => (c === 'Todos' ? games : games.filter((g) => g.console === c))
  const filtered = $derived(byCon(con))
  const recent = $derived([...filtered].sort((a, b) => b.last - a.last || a.title.localeCompare(b.title)))
  const row = $derived<Item[]>([
    ...recent.slice(0, ROWMAX).map((g) => ({ kind: 'game' as const, g })),
    ...(filtered.length > ROWMAX ? [{ kind: 'all' as const }] : []),
    { kind: 'add' as const },
  ])
  const sel = $derived(row[Math.min(idx, row.length - 1)])
  const selGame = $derived(sel?.kind === 'game' ? sel.g : null)
  const libList = $derived([...filtered].sort((a, b) => a.title.localeCompare(b.title)))
  const playingGame = $derived(st?.playing ? games.find((g) => g.id === st!.playing!.id) ?? null : null)

  // ---------------------------------------------------------------- estado
  let lastErr: string | null = null
  let wasPlaying: { id: string; title: string } | null = null
  let addedSeq: number | null = null

  function say(msg: string, err = false) {
    const id = Date.now()
    toast = { msg, err, id }
    setTimeout(() => toast?.id === id && (toast = null), err ? 7000 : 4200)
  }

  async function refresh() {
    try {
      const s = await api.state()
      if (wasPlaying && !s.playing) {
        const g = s.games.find((x) => x.id === wasPlaying!.id)
        if (!s.error) say(`${wasPlaying.title} · progresso salvo${g ? ` · ${fmtPlay(g.seconds)} no total` : ''}`)
        refocus()
      }
      if (s.error && s.error !== lastErr) {
        snd('error')
        say(s.error, true)
      }
      lastErr = s.error
      if (addedSeq !== null && s.added.seq !== addedSeq && s.added.titles.length) {
        const t = s.added.titles
        snd('ok')
        say(t.length === 1 ? `Novo jogo na biblioteca: ${t[0]}` : `${t.length} jogos novos: ${t.slice(0, 2).join(', ')}${t.length > 2 ? '…' : ''}`)
      }
      addedSeq = s.added.seq
      wasPlaying = s.playing
      st = s
    } catch {
      // servidor fora do ar: a próxima rodada tenta de novo
    }
  }

  function fmtPlay(s: number) {
    const p = playtime(s)
    return `${p.big} ${p.unit}`
  }

  function poll() {
    refresh().finally(() => setTimeout(poll, st?.playing ? 1000 : 3000))
  }

  // ---------------------------------------------------------------- navegação entre telas
  function root(): HTMLElement | null {
    return document.getElementById('s-' + top)
  }

  async function refocus() {
    await tick()
    const r = root()
    if (!r) return
    const el =
      (top === 'home' ? r.querySelector<HTMLElement>(`[data-tile="${Math.min(idx, row.length - 1)}"]`) : null) ??
      (top === 'set' ? r.querySelector<HTMLElement>('[data-cat].on') : null) ??
      r.querySelector<HTMLElement>('[data-f]')
    el?.focus({ preventScroll: true })
  }

  function push(s: Scr) {
    snd('ok')
    if (s === 'add') {
      sugg = null
      added = null
      pathInput = ''
      api.suggest().then((x) => (sugg = x)).catch(() => (sugg = []))
    }
    stack = [...stack, s]
    setTimeout(refocus, 60)
  }

  function back() {
    if (document.activeElement instanceof HTMLInputElement) {
      document.activeElement.blur()
      refocus()
      return
    }
    if (stack.length < 2) return snd('bump')
    snd('back')
    stack = stack.slice(0, -1)
    refocus()
  }

  function setCon(c: Con) {
    if (c === con) return
    snd('switch')
    con = c
    idx = 0
    refocus()
  }
  const cycle = (d: number) => setCon(CONS[(CONS.indexOf(con) + d + CONS.length) % CONS.length])

  // ---------------------------------------------------------------- ações
  async function launch(g: Game) {
    if (st?.playing) return say('Já tem um jogo aberto.', true)
    snd('launch')
    launching = st?.cores?.[g.console]
      ? 'Abrindo…'
      : `Baixando o emulador de ${g.console} (só na primeira vez)…`
    try {
      const s = await api.launch(g.id)
      lastErr = s.error
      if (addedSeq !== null && s.added.seq !== addedSeq && s.added.titles.length) {
        const t = s.added.titles
        snd('ok')
        say(t.length === 1 ? `Novo jogo na biblioteca: ${t[0]}` : `${t.length} jogos novos: ${t.slice(0, 2).join(', ')}${t.length > 2 ? '…' : ''}`)
      }
      addedSeq = s.added.seq
      wasPlaying = s.playing
      st = s
    } catch (e) {
      snd('error')
      say((e as Error).message, true)
      await refresh()
      lastErr = st?.error ?? null
    } finally {
      setTimeout(() => (launching = null), 500)
    }
  }

  function activate(it: Item) {
    if (it.kind === 'game') return launch(it.g)
    if (it.kind === 'add') return push('add')
    push('lib')
  }

  let preSel = -1
  function tileClick(e: MouseEvent, i: number) {
    // com o mouse, o primeiro clique seleciona e o segundo abre (como no controle)
    if (e.detail > 0 && preSel !== i) {
      idx = i
      snd('move')
      return
    }
    activate(row[i])
  }

  async function addFolder(path: string, label = path) {
    if (!path.trim() || busy) return
    busy = true
    try {
      const r = await api.addFolder(path)
      st = r.state
      const fresh = r.new.map((id) => r.state.games.find((g) => g.id === id)).filter(Boolean) as Game[]
      added = { label, found: r.found, fresh }
      snd(r.found ? 'found' : 'bump')
      pathInput = ''
      sugg = await api.suggest()
      await tick()
      document.querySelector<HTMLElement>('#s-add [data-done]')?.focus()
    } catch (e) {
      snd('error')
      say((e as Error).message, true)
    } finally {
      busy = false
    }
  }

  async function removeFolder(path: string) {
    snd('back')
    st = await api.removeFolder(path)
    sugg = await api.suggest()
    refocus()
  }

  async function rescan() {
    snd('ok')
    st = await api.rescan()
    say(`${st.games.length} ${st.games.length == 1 ? 'jogo' : 'jogos'} na biblioteca`)
  }

  async function setVideo(v: Partial<import('./lib/api').Video>) {
    snd('ok')
    try {
      st = await api.setVideo(v)
    } catch (e) {
      snd('error')
      say((e as Error).message, true)
    }
  }

  async function raLogin(e?: Event) {
    e?.preventDefault()
    if (raBusy || !raUser.trim() || !raPass) return
    raBusy = true
    try {
      st = await api.raLogin(raUser.trim(), raPass)
      raPass = ''
      snd('found')
      say(`Conectado ao RetroAchievements como ${st.ra?.username}`)
      await tick()
      refocus()
    } catch (err) {
      snd('error')
      say((err as Error).message, true)
    } finally {
      raBusy = false
    }
  }

  async function raLogout() {
    snd('back')
    st = await api.raLogout()
    await tick()
    refocus()
  }

  async function clearLib() {
    if (!confirmClear) {
      snd('bump')
      confirmClear = true
      return
    }
    snd('back')
    confirmClear = false
    st = await api.clearLibrary()
    idx = 0
    say('Biblioteca esvaziada. Seus arquivos e saves continuam no disco.')
  }

  const home = (p: string) => p.replace(/^\/(home|Users)\/[^/]+/, '~')

  function toggleSound() {
    sound = !sound
    setSfx(sound)
    snd('ok')
  }

  // ---------------------------------------------------------------- foco espacial
  const visible = (e: HTMLElement) => {
    const r = e.getBoundingClientRect()
    return r.width > 0 && r.height > 0
  }

  function move(dir: 'l' | 'r' | 'u' | 'd') {
    const r0 = root()
    if (!r0) return
    const els = [...r0.querySelectorAll<HTMLElement>('[data-f]')].filter(visible)
    const a = document.activeElement as HTMLElement
    if (!els.includes(a)) return refocus()
    const r = a.getBoundingClientRect(),
      cx = r.left + r.width / 2,
      cy = r.top + r.height / 2
    let best: HTMLElement | null = null,
      bs = 1e9
    for (const e of els) {
      if (e === a) continue
      const q = e.getBoundingClientRect(),
        dx = q.left + q.width / 2 - cx,
        dy = q.top + q.height / 2 - cy
      let m = 0,
        c = 0
      if (dir == 'r') { if (q.left < r.right - 6) continue; m = dx; c = dy }
      if (dir == 'l') { if (q.right > r.left + 6) continue; m = -dx; c = dy }
      if (dir == 'd') { if (q.top < r.bottom - 6) continue; m = dy; c = dx }
      if (dir == 'u') { if (q.bottom > r.top + 6) continue; m = -dy; c = dx }
      const s = m + Math.abs(c) * 2.4
      if (s < bs) { bs = s; best = e }
    }
    if (!best) return snd('bump')
    snd('move')
    // entrar na fileira de jogos sempre cai no jogo selecionado
    if (best.dataset.tile != null && a.dataset.tile == null)
      best = r0.querySelector<HTMLElement>(`[data-tile="${idx}"]`) ?? best
    if (best.dataset.cat != null && a.dataset.cat == null)
      best = r0.querySelector<HTMLElement>('[data-cat].on') ?? best
    best.focus({ preventScroll: true })
    if (best.dataset.tile == null) best.scrollIntoView({ block: 'nearest', behavior: 'smooth' })
  }

  function press() {
    const a = document.activeElement as HTMLElement | null
    if (a && a !== document.body && root()?.contains(a)) a.click()
    else refocus()
  }

  function onKey(e: KeyboardEvent) {
    if (st?.playing || launching) return
    const inInput = e.target instanceof HTMLInputElement
    const k = e.key
    if (inInput) {
      if (k === 'Enter') {
        e.preventDefault()
        const form = (e.target as HTMLElement).closest('form')
        if (form) form.requestSubmit()
        else addFolder(pathInput)
      }
      else if (k === 'Escape') back()
      else if (k === 'ArrowUp') { e.preventDefault(); move('u') }
      else if (k === 'ArrowDown') { e.preventDefault(); move('d') }
      return
    }
    const map: Record<string, () => void> = {
      ArrowLeft: () => move('l'), ArrowRight: () => move('r'), ArrowUp: () => move('u'), ArrowDown: () => move('d'),
      Enter: press, ' ': press, Escape: back, Backspace: back,
      q: () => cycle(-1), e: () => cycle(1), PageUp: () => cycle(-1), PageDown: () => cycle(1),
    }
    const f = map[k]
    if (f) { e.preventDefault(); f() }
  }

  // controle (Gamepad API): A abre, B volta, LB/RB troca de console
  function padLoop() {
    const held = new Map<string, number>()
    const step = (t: number) => {
      const pads = navigator.getGamepads?.() ?? []
      const down = new Set<string>()
      for (const p of pads) {
        if (!p) continue
        const b = (i: number) => !!p.buttons[i]?.pressed
        const ax = p.axes[0] ?? 0, ay = p.axes[1] ?? 0
        if (b(14) || ax < -0.5) down.add('l')
        if (b(15) || ax > 0.5) down.add('r')
        if (b(12) || ay < -0.5) down.add('u')
        if (b(13) || ay > 0.5) down.add('d')
        if (b(0)) down.add('a')
        if (b(1)) down.add('b')
        if (b(4)) down.add('lb')
        if (b(5)) down.add('rb')
      }
      for (const k of [...held.keys()]) if (!down.has(k)) held.delete(k)
      for (const k of down) {
        const since = held.get(k)
        const repeat = 'lrud'.includes(k) && since != null && t - since > 380
        if (since == null || repeat) {
          held.set(k, since == null ? t : t - 270)
          if (st?.playing || launching || !document.hasFocus()) continue
          if (k === 'a') press()
          else if (k === 'b') back()
          else if (k === 'lb') cycle(-1)
          else if (k === 'rb') cycle(1)
          else move(k as 'l' | 'r' | 'u' | 'd')
        }
      }
      requestAnimationFrame(step)
    }
    requestAnimationFrame(step)
  }

  onMount(() => {
    const fit = () => (scale = Math.min(innerWidth / 1280, innerHeight / 720))
    fit()
    addEventListener('resize', fit)
    const tickClock = () => (clock = new Date().toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' }))
    tickClock()
    const ci = setInterval(tickClock, 10000)
    addEventListener('focus', refresh)
    refresh().then(() => {
      if (!games.length) idx = 0
      // atalho de desenvolvimento: /#ajustes, /#Vídeo... abre direto na tela
      const h = decodeURIComponent(location.hash.slice(1))
      if (h === 'ajustes' || CATS.includes(h as Cat)) {
        stack = ['home', 'set']
        if (h !== 'ajustes') cat = h as Cat
      }
      refocus()
      poll()
    })
    padLoop()
    return () => {
      removeEventListener('resize', fit)
      clearInterval(ci)
    }
  })

  const hints = $derived(
    top === 'home'
      ? [{ b: 'Q E', t: 'Console', f: () => cycle(1) }, { b: 'A', t: selGame ? 'Jogar' : 'Abrir', f: press }]
      : top === 'lib'
        ? [{ b: 'Q E', t: 'Console', f: () => cycle(1) }, { b: 'B', t: 'Voltar', f: back }, { b: 'A', t: 'Jogar', f: press }]
        : [{ b: 'B', t: 'Voltar', f: back }, { b: 'A', t: 'Escolher', f: press }],
  )
</script>

<svelte:window onkeydown={onKey} />

{#snippet pills()}
  <div class="pills">
    <button class="sh" onclick={() => cycle(-1)} tabindex="-1">Q</button>
    {#each CONS as c}
      <button class="pill" class:on={con === c} onclick={() => setCon(c)} tabindex="-1">{c}<small>{byCon(c).length}</small></button>
    {/each}
    <button class="sh" onclick={() => cycle(1)} tabindex="-1">E</button>
  </div>
{/snippet}

{#snippet hintbar()}
  <div class="hints">
    {#each hints as h}
      <button class="hint" onclick={h.f} tabindex="-1"><b>{h.b}</b>{h.t}</button>
    {/each}
  </div>
{/snippet}

{#snippet addTile(big = false)}
  <div class="plus"><svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14" /></svg></div>
  <div>Adicionar jogos<small>{big ? 'escolha uma pasta' : 'pasta ou arquivo'}</small></div>
{/snippet}

<div id="stage">
  <div id="app" style="transform:scale({scale})">
    <!-- ======================================================= INÍCIO -->
    <section class="scr" class:on={top === 'home'} class:under={top !== 'home'} id="s-home">
      <div class="bg">
        {#if selGame}
          {#key selGame.id}
            <div class="layer"><Cover game={selGame} kind="Named_Snaps" fit="fill" w={1280} h={720} /></div>
          {/key}
        {/if}
      </div>
      <div class="shade" style="background:linear-gradient(rgba(0,0,0,.5),rgba(0,0,0,.15) 22%,rgba(0,0,0,.2) 30%,rgba(0,0,0,.6) 58%,rgba(0,0,0,.94) 80%)"></div>

      <div class="top">
        <div class="logo"><i></i>ARKAN</div>
        <div class="sys">
          <button class="ib" data-f onclick={() => push('lib')}><svg viewBox="0 0 24 24"><rect x="3" y="3" width="7" height="7" rx="1.5" /><rect x="14" y="3" width="7" height="7" rx="1.5" /><rect x="3" y="14" width="7" height="7" rx="1.5" /><rect x="14" y="14" width="7" height="7" rx="1.5" /></svg><span class="tip">Biblioteca</span></button>
          <button class="ib" data-f onclick={() => push('add')}><svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14" /></svg><span class="tip">Adicionar jogos</span></button>
          <button class="ib" data-f onclick={rescan}><svg viewBox="0 0 24 24"><path d="M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7" /></svg><span class="tip">Procurar de novo</span></button>
          <button class="ib" data-f onclick={() => push('set')}><svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="3" /><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z" /></svg><span class="tip">Ajustes</span></button>
        </div>
        <div class="st">
          <small><i class:off={!st?.core_ready}></i>{st?.core_ready ? 'pronto para jogar' : 'emulador baixa no 1º jogo'}</small>
          <span>{clock}</span>
        </div>
      </div>

      <div class="hpills">{@render pills()}</div>

      <div class="rowwrap">
        <div class="track" style="transform:translateX({96 - Math.min(idx, row.length - 1) * TILE}px)">
          {#each row as it, i (it.kind === 'game' ? it.g.id : it.kind)}
            <button
              class="tile"
              class:sel={i === idx}
              class:add={it.kind === 'add'}
              class:all={it.kind === 'all'}
              class:soon={it.kind === 'game' && !it.g.playable}
              data-f
              data-tile={i}
              onfocus={() => (idx = i)}
              onpointerdown={() => (preSel = idx === i ? i : -1)}
              onclick={(e) => tileClick(e, i)}
            >
              {#if it.kind === 'game'}
                <Cover game={it.g} />
                <span class="badge">{it.g.console}</span>
              {:else if it.kind === 'add'}
                {@render addTile(!games.length)}
              {:else}
                <div><svg viewBox="0 0 24 24"><rect x="3" y="3" width="7" height="7" rx="1.5" /><rect x="14" y="3" width="7" height="7" rx="1.5" /><rect x="3" y="14" width="7" height="7" rx="1.5" /><rect x="14" y="14" width="7" height="7" rx="1.5" /></svg>Ver todos · {filtered.length}</div>
              {/if}
            </button>
          {/each}
        </div>
      </div>

      {#if selGame}
        <div class="gtitle">
          <h1>{selGame.title}</h1>
          <span class="tag">{selGame.console}</span>
          {#if selGame.region}<span class="tag o">{selGame.region}</span>{/if}
          {#if !selGame.playable}<span class="tag o">em breve</span>{/if}
        </div>
        {#key selGame.id}
          <div class="cards">
            <button class="card act" data-f onclick={() => launch(selGame!)}>
              <h3>{selGame.last ? 'Continuar' : 'Jogar'}</h3>
              <div class="shot">
                <Cover game={selGame} kind="Named_Titles" fit="fill" w={320} h={200} />
                <div class="ov">
                  <span class="play"><svg viewBox="0 0 12 12"><path d="M2 1l9 5-9 5z" /></svg>{selGame.playable ? (selGame.last ? 'Continuar' : 'Jogar agora') : 'PS1 em breve'}</span>
                  <span class="mono">A</span>
                </div>
              </div>
            </button>
            <div class="card">
              <h3>Tempo de jogo</h3>
              <div class="big">{playtime(selGame.seconds).big}<small>{playtime(selGame.seconds).unit}</small></div>
              <div class="sub">{ago(selGame.last)}</div>
            </div>
            <div class="card">
              <h3>Progresso</h3>
              <div class="chk"><span>Save do jogo</span><span class:ok={selGame.has_save}>{selGame.has_save ? 'salvo' : '—'}</span></div>
              <div class="chk"><span>Save state</span><span class:ok={selGame.has_state}>{selGame.has_state ? 'slot 1' : '—'}</span></div>
              <div class="sub" style="margin-top:auto">salve e carregue pelo menu do jogo (Esc)</div>
            </div>
          </div>
        {/key}
      {:else if sel?.kind === 'add'}
        <div class="gtitle"><h1>{games.length ? 'Adicionar mais jogos' : 'Sua biblioteca está vazia'}</h1></div>
        <p class="lead2">
          Aponte uma pasta com seus jogos. O Arkan reconhece jogos de SNES, PS1, N64 e GBA (também dentro de <b>.zip</b>), busca as capas e guarda o tempo de jogo.
        </p>
      {:else if sel?.kind === 'all'}
        <div class="gtitle"><h1>Ver a biblioteca inteira</h1></div>
      {/if}

      {@render hintbar()}
    </section>

    <!-- ======================================================= BIBLIOTECA -->
    <section class="scr" class:on={top === 'lib'} class:under={top === 'add' && stack.includes('lib')} id="s-lib">
      <div class="shade" style="background:radial-gradient(ellipse at 30% 0%,#1a1a22,#000 70%)"></div>
      <div class="lhead">
        <h1>Biblioteca</h1>
        <span class="tag o">{filtered.length} {filtered.length == 1 ? 'jogo' : 'jogos'}</span>
        {@render pills()}
      </div>
      <div class="lgrid">
        {#each libList as g (g.id)}
          <div class="it">
            <button class="tile" class:soon={!g.playable} data-f onclick={() => launch(g)}>
              <Cover game={g} />
              <span class="badge">{g.console}</span>
            </button>
            <p>{g.title}</p>
            <span>{g.region ?? g.console} · {g.seconds ? fmtPlay(g.seconds) : 'novo'}</span>
          </div>
        {:else}
          <div class="lempty">
            <h2>{games.length ? `Nenhum jogo de ${con}` : 'Nenhum jogo ainda'}</h2>
            <p>Adicione uma pasta com seus arquivos de jogo.</p>
            <div class="btns"><button class="btn p" data-f onclick={() => push('add')}>Adicionar jogos</button></div>
          </div>
        {/each}
      </div>
      {@render hintbar()}
    </section>

    <!-- ======================================================= ADICIONAR -->
    <section class="scr" class:on={top === 'add'} id="s-add">
      <div class="shade" style="background:radial-gradient(ellipse at 50% 0%,#1a1a22,#000 70%)"></div>
      <div class="aw">
        <h1>Adicionar jogos</h1>
        <p class="lead">Escolha uma pasta. O Arkan procura jogos dentro dela (e em até 4 subpastas) e identifica cada um pelo conteúdo do arquivo.</p>

        {#if added}
          <div class="li">
            <span>{added.label}</span>
            <span class="v" class:ok={added.found > 0} class:no={!added.found}>{added.found ? `${added.found} ${added.found == 1 ? 'jogo' : 'jogos'}` : 'nenhum jogo'}</span>
          </div>
          {#if added.fresh.length}
            <div class="minis">
              {#each added.fresh.slice(0, 20) as g, i (g.id)}
                <div style="animation-delay:{i * 60}ms"><Cover game={g} /></div>
              {/each}
            </div>
            <p class="result"><b>{added.fresh.length} {added.fresh.length == 1 ? 'novo' : 'novos'}</b> · {added.fresh.map((g) => g.title).slice(0, 3).join(', ')}{added.fresh.length > 3 ? '…' : ''}</p>
          {:else if added.found}
            <p class="result">Esses jogos já estavam na biblioteca.</p>
          {/if}
          <div class="btns">
            <button class="btn p" data-f data-done onclick={back}>Pronto</button>
            <button class="btn" data-f onclick={() => { snd('back'); added = null; setTimeout(refocus, 30) }}>Outra pasta</button>
          </div>
        {:else}
          <h3>Pastas encontradas neste computador</h3>
          {#if sugg === null}
            <div class="li"><span>procurando…</span></div>
          {:else if !sugg.length}
            <div class="li"><span>Nenhuma pasta comum encontrada. Digite o caminho abaixo.</span></div>
          {:else}
            {#each sugg as s (s.path)}
              <button class="li src" data-f disabled={busy} onclick={() => (s.added ? removeFolder(s.path) : addFolder(s.path, s.label))}>
                <span><b>{s.label}</b>{s.titles.length ? s.titles.slice(0, 3).join(' · ') : 'nenhum jogo encontrado'}</span>
                <span class="v" class:ok={s.added}>{s.added ? 'na biblioteca · remover' : `${s.count} ${s.count == 1 ? 'jogo' : 'jogos'}`}</span>
              </button>
            {/each}
          {/if}

          <h3>Ou digite o caminho</h3>
          <div class="li path">
            <input data-f bind:value={pathInput} placeholder="~/Jogos/SNES" spellcheck="false" />
            <button class="btn sm p" onclick={() => addFolder(pathInput)} disabled={busy || !pathInput.trim()} tabindex="-1">{busy ? 'lendo…' : 'Adicionar'}</button>
          </div>

          {#if st?.folders.length}
            <h3>Pastas na biblioteca</h3>
            {#each st.folders as f (f)}
              <button class="li" data-f onclick={() => removeFolder(f)}>
                <span class="mono" style="font-size:12.5px">{f}</span><span class="v">remover</span>
              </button>
            {/each}
          {/if}
          <p class="fmt">SNES · .sfc .smc &nbsp;&nbsp; PS1 · .cue .chd .pbp &nbsp;&nbsp; N64 · .z64 .n64 .v64 &nbsp;&nbsp; GBA · .gba &nbsp;&nbsp; e .zip</p>
        {/if}
      </div>
      {@render hintbar()}
    </section>

    <!-- ======================================================= AJUSTES -->
    <section class="scr" class:on={top === 'set'} class:under={top === 'add' && stack.includes('set')} id="s-set">
      <div class="shade" style="background:radial-gradient(ellipse at 20% 0%,#1a1a22,#000 70%)"></div>
      <div class="swrap">
        <div class="scat">
          <h1 class="stitle">Ajustes</h1>
          {#each CATS as c}
            <button class="si" class:on={cat === c} data-f data-cat={c} onfocus={() => { if (cat !== c) { cat = c; confirmClear = false } }} onclick={() => (cat = c)}>{c}</button>
          {/each}
        </div>
        <div class="spanel">
          {#if cat === 'Biblioteca'}
            <h2>Biblioteca</h2>
            {#each st?.folders ?? [] as f (f)}
              <button class="opt" data-f onclick={() => removeFolder(f)}>
                <div><b class="mono">{home(f)}</b>pasta de jogos</div><span class="val dimv">remover</span>
              </button>
            {/each}
            <button class="opt" data-f onclick={() => push('add')}>
              <div><b>Adicionar pasta</b>procura jogos de SNES, PS1, N64 e GBA dentro dela</div><span class="val">+</span>
            </button>
            <button class="opt" data-f onclick={rescan}>
              <div><b>Procurar jogos de novo</b>o Arkan já olha as pastas sozinho; use se algo não aparecer</div><span class="val">{games.length} {games.length == 1 ? 'jogo' : 'jogos'}</span>
            </button>
            <button class="opt" class:danger={confirmClear} data-f onclick={clearLib} onblur={() => (confirmClear = false)}>
              <div><b>Esvaziar biblioteca</b>esquece as pastas; arquivos, saves e tempo de jogo ficam no disco</div>
              <span class="val">{confirmClear ? 'aperte de novo para confirmar' : ''}</span>
            </button>
          {:else if cat === 'Vídeo'}
            <h2>Vídeo</h2>
            <button class="opt" data-f onclick={() => setVideo({ scanlines: !st?.video.scanlines })}>
              <div><b>Scanlines</b>linhas finas como numa TV de tubo</div><span class="tg" class:on={st?.video.scanlines}></span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ fullscreen: !st?.video.fullscreen })}>
              <div><b>Abrir em tela cheia</b>o jogo já começa ocupando a tela toda</div><span class="tg" class:on={st?.video.fullscreen}></span>
            </button>
            <button class="opt" data-f onclick={() => setVideo({ scale: (st?.video.scale ?? 3) >= 5 ? 2 : (st?.video.scale ?? 3) + 1 })}>
              <div><b>Tamanho da janela</b>em múltiplos da resolução original · 256×224 no SNES</div><span class="val">{st?.video.scale ?? 3}×</span>
            </button>
            <p class="snote">Scanlines e tela cheia também mudam pelo menu do jogo (Esc), e o que você mudar lá fica salvo aqui.</p>
          {:else if cat === 'Som'}
            <h2>Som</h2>
            <button class="opt" data-f onclick={toggleSound}>
              <div><b>Efeitos sonoros do hub</b>sons ao navegar, abrir e voltar</div><span class="tg" class:on={sound}></span>
            </button>
          {:else if cat === 'RetroAchievements'}
            <h2>RetroAchievements</h2>
            {#if st?.ra}
              <div class="opt ro"><div><b>{st.ra.username}</b>conectado · {st.ra.score} pontos</div><span class="val okv">modo casual</span></div>
              <button class="opt" data-f onclick={raLogout}><div><b>Sair da conta</b>o Arkan esquece o token de acesso</div><span class="val dimv">sair</span></button>
              <p class="snote">As conquistas aparecem durante o jogo e vão para o seu perfil em retroachievements.org.</p>
            {:else}
              <form class="raform" onsubmit={raLogin}>
                <label class="li path"><span class="lab">Usuário</span><input data-f bind:value={raUser} autocomplete="username" spellcheck="false" /></label>
                <label class="li path"><span class="lab">Senha</span><input data-f type="password" bind:value={raPass} autocomplete="current-password" /></label>
                <div class="btns" style="margin-top:6px"><button class="btn p" data-f type="submit" disabled={raBusy}>{raBusy ? 'Entrando…' : 'Entrar'}</button></div>
              </form>
              <p class="snote">O Arkan guarda só o token de acesso, nunca a senha. Não tem conta? Crie em retroachievements.org.</p>
            {/if}
            <p class="snote">Modo casual: as conquistas contam no seu perfil, fora do ranking hardcore. O hardcore chega quando o Arkan for aprovado pelo RetroAchievements.</p>
          {:else if cat === 'Controles'}
            <h2>Controles</h2>
            <div class="keys">
              <div>
                <h3>Teclado</h3>
                {#each [['Setas', 'Direcional'], ['Z · X', 'B · A'], ['A · S', 'Y · X'], ['Q · W', 'L · R'], ['E · R', 'L2 · R2 (Z do N64)'], ['I J K L', 'analógico direito (C do N64)'], ['Enter', 'Start'], ['Backspace', 'Select'], ['Esc', 'Menu do Arkan']] as [k, v]}
                  <div class="kr"><span class="kb">{k}</span><span>{v}</span></div>
                {/each}
              </div>
              <div>
                <h3>Controle</h3>
                {#each [['Direcional', 'Direcional'], ['Botões da face', 'na mesma posição do SNES'], ['LB · RB', 'L · R'], ['LT · RT', 'L2 · R2 (Z do N64)'], ['Analógicos', 'analógicos (C do N64 no direito)'], ['Start · Select', 'Start · Select'], ['Botão central', 'Menu do Arkan'], ['Start + Select', 'Menu do Arkan']] as [k, v]}
                  <div class="kr"><span class="kb">{k}</span><span>{v}</span></div>
                {/each}
              </div>
            </div>
            <p class="snote">No N64 as setas e o analógico esquerdo movem o analógico do console; A do N64 fica no Z, B no A. Controles são detectados sozinhos. Trocar botões vem numa próxima versão.</p>
          {:else}
            <h2>Sobre</h2>
            <div class="opt ro"><div><b>Arkan</b>hub de emuladores livre e de código aberto</div><span class="val">{st?.version}</span></div>
            <div class="opt ro"><div><b>SNES</b>emulador bsnes (libretro)</div><span class="val" class:okv={st?.core_ready}>{st?.core_ready ? 'instalado' : 'baixa no primeiro jogo'}</span></div>
            <div class="opt ro"><div><b>PS1</b>emulador SwanStation (libretro)</div><span class="val" class:okv={st?.cores?.PS1}>{st?.cores?.PS1 ? 'instalado' : 'baixa no primeiro jogo'}</span></div>
            <div class="opt ro"><div><b>N64</b>emulador ParaLLEl N64 (libretro)</div><span class="val" class:okv={st?.cores?.N64}>{st?.cores?.N64 ? 'instalado' : 'baixa no primeiro jogo'}</span></div>
            <div class="opt ro"><div><b>GBA</b>emulador mGBA (libretro)</div><span class="val" class:okv={st?.cores?.GBA}>{st?.cores?.GBA ? 'instalado' : 'baixa no primeiro jogo'}</span></div>
            <div class="opt ro"><div><b>BIOS do PS1</b>copiada das suas pastas de jogos (ex.: SCPH1001.BIN)</div><span class="val" class:okv={!!st?.ps1_bios} class:dimv={!st?.ps1_bios}>{st?.ps1_bios ?? 'não encontrada'}</span></div>
            <div class="opt ro"><div><b>Dados</b>saves, save states e emuladores</div><span class="val dimv mono">{home(st?.data_dir ?? '')}</span></div>
            <div class="opt ro"><div><b>Capas</b>libretro-thumbnails</div><span class="val dimv">sem conta, sem chave</span></div>
          {/if}
        </div>
      </div>
      {@render hintbar()}
    </section>

    <!-- ======================================================= JOGANDO -->
    {#if st?.playing}
      <div class="playing">
        <div class="box">
          {#if playingGame}<div class="pc"><Cover game={playingGame} /></div>{/if}
          <div>
            <div class="eyebrow"><i></i>JOGANDO · {Math.floor(st.playing.for / 60)}:{String(st.playing.for % 60).padStart(2, '0')}</div>
            <h1>{st.playing.title}</h1>
            <p>O jogo abriu numa janela própria. Esc (ou o botão central do controle) abre o menu do Arkan, com salvar, carregar e sair. O progresso do jogo é salvo sozinho ao sair.</p>
          </div>
        </div>
      </div>
    {/if}

    {#if launching}
      <div class="launching"><div></div><p style="position:absolute;bottom:80px;color:var(--dim)">{launching}</p></div>
    {/if}

    {#if toast}
      {#key toast.id}
        <div class="toast" class:err={toast.err}><i>{toast.err ? '!' : '✓'}</i>{toast.msg}</div>
      {/key}
    {/if}
  </div>
</div>
