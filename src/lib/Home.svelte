<script lang="ts">
  import Cover from './Cover.svelte'
  import Icon from './Icon.svelte'
  import InstancePicker from './InstancePicker.svelte'
  import NavIcon from './NavIcon.svelte'
  import NewInstanceModal from './NewInstanceModal.svelte'
  import Placeholder from './Placeholder.svelte'
  import SkinViewer from './SkinViewer.svelte'
  import SkinSkeleton from './SkinSkeleton.svelte'
  import { api, type Instance, type ProjectHit, type RecentWorld, type SavedServer } from './api'
  import { ctx } from './contextmenu'
  import { instanceItems } from './instanceMenu'
  import { thumb } from './img'
  import { locale, stageText, t } from './i18n.svelte'
  import { formatDuration, formatMemory, loaderNames, relativeTime } from './meta'
  import { opensWorlds, ping, pingOf } from './serverstatus.svelte'
  import { makeSkin } from './skin'
  import { ensureSkin, skinOf } from './skins.svelte'
  import { activeAccount, app, installProject, instanceJob, isBusy, isInstalled, jobPercent, jobStatus, openInstance, openProject, packBusy, packInstance, photoFor, play, playInfo, playedTodaySecs, selectedInstance, stop } from './store.svelte'

  const account = $derived(activeAccount())
  const ranked = $derived(
    app.instances
      .map((i) => ({ inst: i, ...playInfo(i.id) }))
      .sort((a, b) => b.last - a.last || a.inst.name.localeCompare(b.inst.name)),
  )
  const chosen = $derived(selectedInstance() ?? ranked[0]?.inst ?? null)
  const rows = $derived(ranked.length > 1 ? ranked.filter((r) => r.inst.id !== chosen?.id).slice(0, 3) : ranked)

  function progress(i: Instance) {
    const game = app.games[i.id]
    const job = instanceJob(i.id)
    const preparing = game?.state === 'preparing' ? game : null
    if (!job && !preparing) return null
    const percent = job ? jobPercent(job) : preparing && preparing.total > 0 ? Math.round((preparing.done / preparing.total) * 100) : null
    const label = job ? jobStatus(job) : preparing?.stage ? stageText(preparing.stage) : t('Preparing…')
    return { percent, label }
  }
  const ramOf = (id: string) => (app.games[id]?.state === 'running' ? app.stats[id]?.at(-1) : undefined)

  const compact = (n: number) => new Intl.NumberFormat(locale(), { notation: 'compact' }).format(n)
  const releases = $derived(app.versions.filter((v) => v.kind === 'release').slice(0, 4))
  const latest = $derived(releases[0]?.id)
  const offers = $derived(app.featured.filter((h) => h.bannerUrl && !packInstance(h.projectId)))
  const promoted = $derived(offers.slice(0, 4))
  const packs = $derived(app.featured.filter((h) => app.instances.length || !promoted.includes(h)).slice(0, 6))

  type Slide = { key: string; art: string | null; thumb: string | null; inst?: Instance; last?: number; hit?: ProjectHit; version?: string }
  const slides = $derived.by(() => {
    const out: Slide[] = []
    if (chosen) {
      const art = chosen.bannerUrl ?? photoFor(chosen.mcVersion, chosen.name)
      out.push({ key: chosen.id, art, thumb: art, inst: chosen, last: playInfo(chosen.id).last })
    }
    if (!chosen) for (const hit of promoted) out.push({ key: hit.projectId, art: hit.bannerUrl, thumb: hit.bannerUrl, hit })
    if (!out.length && latest) out.push({ key: latest, art: photoFor(latest, latest), thumb: null, version: latest })
    return out
  })
  let picked = $state(0)
  let hovering = $state(false)
  const current = $derived(slides.length ? Math.min(picked, slides.length - 1) : 0)
  const slide = $derived(slides[current])
  $effect(() => {
    if (slides.length < 2 || hovering) return
    if (document.documentElement.hasAttribute('data-reduce') || matchMedia('(prefers-reduced-motion: reduce)').matches) return
    const id = setTimeout(() => (picked = (current + 1) % slides.length), 8000)
    return () => clearTimeout(id)
  })

  $effect(() => {
    if (account) void ensureSkin(account.name)
  })
  const entry = $derived(account ? skinOf(account.name) : undefined)
  const skin = $derived(entry?.state === 'ready' ? entry.png : makeSkin(account?.name ?? 'Steve'))
  const slim = $derived(entry?.state === 'ready' ? entry.slim : false)
  const pending = $derived(!!account && (!entry || entry.state === 'loading'))

  let creating: string | null = $state(null)

  let worlds: RecentWorld[] = $state([])
  let servers: SavedServer[] = $state([])
  $effect(() => {
    void app.sessions
    void app.instances
    api.recentWorlds(3).then((w) => (worlds = w)).catch(() => (worlds = []))
    api.listServers().then((s) => (servers = s.slice(0, 4))).catch(() => (servers = []))
  })
  $effect(() => {
    for (const s of servers) ping(s.address)
  })
  const instOf = (id: string) => app.instances.find((i) => i.id === id)
  const known = $derived(worlds.filter((w) => instOf(w.instanceId)))
  function resume(w: RecentWorld) {
    const i = instOf(w.instanceId)
    if (!i) return
    void play(i.id, opensWorlds(i.mcVersion) ? { kind: 'world', folder: w.folder } : undefined)
  }
  const join = (s: SavedServer) => (app.joining = { name: s.name, address: s.address, icon: s.icon, instances: s.instances })

  let today = $state(0)
  $effect(() => {
    void app.sessions
    void app.games
    today = playedTodaySecs()
    const id = setInterval(() => (today = playedTodaySecs()), 30_000)
    return () => clearInterval(id)
  })
  const limitSecs = $derived(app.settings.dailyLimitMinutes * 60)
  function openLimits() {
    app.section = 'playtime'
    app.page = 'settings'
  }
</script>

<div class="home">
  <div class="main">
    <section class="hero" aria-label={slide?.inst?.name ?? t('Popular modpacks')} onpointerenter={() => (hovering = true)} onpointerleave={() => (hovering = false)}>
      {#if slide}
        {#key slide.key}
          <div class="art">
            <Placeholder big />
            {#if slide.art}<img data-bare use:thumb={{ src: slide.art, w: 1280 }} alt="" decoding="async" />{/if}
          </div>
        {/key}
      {:else}
        <div class="art"><Placeholder big /></div>
      {/if}
      <div class="shade"></div>

      <div class="info" use:ctx={() => (slide?.inst ? instanceItems(slide.inst) : [])}>
        {#if slide?.inst}
          {@const i = slide.inst}
          {@const state = app.games[i.id]?.state}
          {@const work = progress(i)}
          <span class="kicker">{slide.last ? `${t('Last played')} · ${relativeTime(slide.last)}` : loaderNames[i.loader]}</span>
          <h1>{i.name}</h1>
          <p>{work ? `${work.label}${work.percent !== null ? ` · ${work.percent}%` : ''}` : `${loaderNames[i.loader]} ${i.mcVersion}`}</p>
          <div class="acts">
            {#if state === 'running'}
              <button class="big stop" onclick={() => stop(i.id)}>{t('Stop')}</button>
            {:else}
              <button class="primary big" onclick={() => play(i.id)} disabled={isBusy(i.id) || !account}>
                {#if state === 'preparing'}{t('Preparing…')}{:else}<Icon name="playfill" size={20} />{t('Play')}{/if}
              </button>
            {/if}
            {#if app.instances.length > 1}<InstancePicker />{/if}
            <button class="big glass" onclick={() => openInstance(i.id)} title={t('Manage instance')} aria-label={t('Manage instance')}><Icon name="settings" size={20} /></button>
            {#if app.packUpdates[i.id]}
              <button class="big glass" onclick={() => openInstance(i.id)} title={app.packUpdates[i.id].versionNumber}><Icon name="download" size={18} />{t('Update available')}</button>
            {/if}
          </div>
        {:else if slide?.hit}
          {@const h = slide.hit}
          <span class="kicker">{t('Popular modpacks')} · {t('{n} downloads', { n: compact(h.downloads) })}</span>
          <h1>{h.title}</h1>
          <p>{h.description}</p>
          <div class="acts">
            <button class="primary big" onclick={() => installProject(h, 'modpack')} disabled={packBusy(h.projectId)}>
              {#if packBusy(h.projectId)}{t('Installing…')}{:else}<Icon name="download" size={19} />{t('Install')}{/if}
            </button>
            <button class="big glass" onclick={() => openProject(h)}>{t('Details')}</button>
          </div>
        {:else}
          <h1>{slide?.version ? `Minecraft ${slide.version}` : t('No instances yet.')}</h1>
          <p>{t('Create an instance or install a modpack: the launcher downloads the right Java for you.')}</p>
          <div class="acts">
            <button class="primary big" onclick={() => (creating = slide?.version ?? '')}>{t('Create an instance')}</button>
            <button class="big glass" onclick={() => (app.page = 'explore')}>{t('Browse modpacks')}</button>
          </div>
        {/if}
      </div>

      {#if slides.length > 1}
        <div class="picks">
          {#each slides as s, n (s.key)}
            {@const name = s.hit?.title ?? ''}
            <button class="pick" class:on={n === current} onclick={() => (picked = n)} title={name} aria-label={name} aria-pressed={n === current}>
              {#if s.thumb}<img data-bare use:thumb={{ src: s.thumb, w: 160 }} alt="" decoding="async" />{/if}
            </button>
          {/each}
        </div>
      {/if}
    </section>

    {#if rows.length}
      <header class="bar">
        <h2><Icon name="clock" size={17} />{t('Last played')}</h2>
        {#if limitSecs > 0}<button class="limit" onclick={openLimits}>{t('Today')}: {formatDuration(today)} / {formatDuration(limitSecs)}</button>{/if}
        <button class="small" onclick={() => (app.page = 'library')}><Icon name="layout" size={14} />{t('Library')}</button>
        <button class="small" onclick={() => (creating = '')}><Icon name="plus" size={14} />{t('New instance')}</button>
      </header>

      <div class="list">
        {#each rows as { inst: i, last } (i.id)}
          {@const state = app.games[i.id]?.state}
          {@const work = progress(i)}
          {@const ram = ramOf(i.id)}
          <div class="row" class:running={state === 'running'} use:ctx={() => instanceItems(i)}>
            <button class="open" onclick={() => openInstance(i.id)} aria-label={t('Open {name}', { name: i.name })}>
              <span class="icon"><Cover inst={i} /></span>
              <span class="txt">
                <span class="name">{i.name}</span>
                <span class="meta">
                  {#if work}
                    {work.label}{work.percent !== null ? ` · ${work.percent}%` : ''}
                  {:else}
                    {loaderNames[i.loader]} {i.mcVersion} · {state === 'running' ? t('Running') : !isInstalled(i.mcVersion) ? t('To install') : last ? relativeTime(last) : t('Never played')}{#if ram !== undefined} · {t('RAM in use: {ram}', { ram: formatMemory(ram) })}{/if}
                  {/if}
                </span>
              </span>
            </button>
            {#if app.packUpdates[i.id]}
              <button class="upd" onclick={() => openInstance(i.id)} title="{t('Update available')}: {app.packUpdates[i.id].versionNumber}"><Icon name="download" size={14} /><span>{t('Update available')}</span></button>
            {/if}
            {#if state === 'running'}
              <button class="playbtn stop" onclick={() => stop(i.id)}>{t('Stop')}</button>
            {:else}
              <button class="primary playbtn" onclick={() => play(i.id)} disabled={isBusy(i.id) || !account}>
                {#if state === 'preparing'}{t('Preparing…')}{:else}<Icon name="playfill" size={16} />{t('Play')}{/if}
              </button>
            {/if}
            <button class="gear" onclick={() => openInstance(i.id)} title={t('Manage instance')} aria-label={t('Manage instance')}><Icon name="settings" size={18} /></button>
            {#if work}<div class="line" class:indeterminate={work.percent === null}><div style:width={work.percent !== null ? `${work.percent}%` : undefined}></div></div>{/if}
          </div>
        {/each}
      </div>
    {/if}

    {#if app.featuredPending}
      <header class="bar">
        <h2><Icon name="layout" size={17} />{t('Popular modpacks')}</h2>
      </header>
      <div class="packs" role="status" aria-label={t('Loading…')}>
        {#each Array(3) as _}
          <div class="pack">
            <span class="skel sk-cover"></span>
            <div class="pinfo">
              <span class="skel sk-icon"></span>
              <span class="txt"><span class="skel sk-line"></span><span class="skel sk-line short"></span></span>
              <span class="skel sk-get"></span>
            </div>
          </div>
        {/each}
      </div>
    {:else if packs.length}
      <header class="bar">
        <h2><Icon name="layout" size={17} />{t('Popular modpacks')}</h2>
        <button class="small" onclick={() => (app.page = 'explore')}>{t('Browse modpacks')}</button>
      </header>
      <div class="packs">
        {#each packs as h (h.projectId)}
          {@const mine = packInstance(h.projectId)}
          {@const busy = packBusy(h.projectId)}
          <article class="pack">
            <button class="cover" onclick={() => openProject(h)} aria-label={t('Open {name}', { name: h.title })}>
              <Placeholder />
              {#if h.bannerUrl ?? h.iconUrl}<img data-bare use:thumb={{ src: (h.bannerUrl ?? h.iconUrl)!, w: 480 }} alt="" decoding="async" />{/if}
            </button>
            <div class="pinfo">
              <span class="picon">{#if h.iconUrl}<img data-bare use:thumb={{ src: h.iconUrl, w: 96 }} alt="" decoding="async" />{:else}<Placeholder />{/if}</span>
              <span class="txt"><span class="n">{h.title}</span><span class="meta">{t('{n} downloads', { n: compact(h.downloads) })}</span></span>
              <button class="get" class:primary={!mine} onclick={() => installProject(h, 'modpack')} disabled={busy} title={busy ? t('Installing…') : mine ? t('Installed') : t('Install')} aria-label={busy ? t('Installing…') : mine ? t('Installed') : t('Install')}>
                <Icon name={mine ? 'check' : 'download'} size={17} />
              </button>
            </div>
          </article>
        {/each}
      </div>
    {/if}

    {#if releases.length}
      <header class="bar"><h2><Icon name="map" size={17} />{t('Minecraft versions')}</h2></header>
      <div class="versions">
        {#each releases as v (v.id)}
          {@const art = photoFor(v.id, v.id)}
          <button class="ver" onclick={() => (creating = v.id)} title={t('New instance')}>
            {#if art}<img data-bare use:thumb={{ src: art, w: 480 }} alt="" decoding="async" />{/if}
            <span class="vtxt"><span class="vn">{v.id}</span><span class="va"><Icon name="plus" size={13} />{t('New instance')}</span></span>
          </button>
        {/each}
      </div>
    {/if}
  </div>

  <aside class="side">
    <section class="panel player">
      {#if pending}
        <SkinSkeleton size={220} />
      {:else}
        <SkinViewer {skin} {slim} size={220} arrive={false} calm />
      {/if}
      <span class="pname">{account?.name ?? 'Steve'}</span>
      <button class="wide" onclick={() => (app.page = 'wardrobe')}><NavIcon name="shirt" size={15} bare />{t('Wardrobe')}</button>
    </section>

    <section class="panel">
      <header><h2><Icon name="server" size={16} />{t('Servers')}</h2></header>
      {#each servers as s (s.address)}
        {@const p = pingOf(s.address)}
        {@const st = p?.state === 'online' ? p.status : null}
        <button class="item" onclick={() => join(s)} disabled={!app.instances.length || !account} title={t('Join')}>
          <span class="pic">{#if st?.favicon ?? s.icon}<img src={st?.favicon ?? s.icon} alt="" />{:else}<Placeholder />{/if}</span>
          <span class="txt"><span class="n">{s.name}</span><span class="meta">{#if st}<span class="dot"></span>{st.online.toLocaleString(locale())} / {st.max.toLocaleString(locale())}{:else if p?.state === 'offline'}{t('Offline or unreachable')}{:else}{s.address}{/if}</span></span>
          <span class="go"><Icon name="playfill" size={12} /></span>
        </button>
      {/each}
      <button class="wide" onclick={() => (app.page = 'servers')}><Icon name="plus" size={14} />{t('Add a server')}</button>
    </section>

    {#if known.length}
      <section class="panel">
        <header><h2><Icon name="map" size={16} />{t('Worlds')}</h2></header>
        {#each known as w (w.instanceId + w.folder)}
          {@const i = instOf(w.instanceId)!}
          <button class="item" onclick={() => resume(w)} disabled={isBusy(w.instanceId) || !account} title={t('Play')}>
            <span class="pic">{#if w.icon}<img src={w.icon} alt="" />{:else}<Cover inst={i} />{/if}</span>
            <span class="txt"><span class="n">{w.name}</span><span class="meta">{i.name} · {relativeTime(w.modifiedMs)}</span></span>
            <span class="go"><Icon name="playfill" size={12} /></span>
          </button>
        {/each}
      </section>
    {/if}
  </aside>
</div>

{#if creating !== null}<NewInstanceModal initial={creating} onClose={() => (creating = null)} />{/if}

<style>
  .home { display: grid; grid-template-columns: minmax(0, 1fr) 296px; gap: 12px; align-items: start; padding: 4px 12px 16px 4px; }
  .main { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; min-width: 0; container: homemain / inline-size; }

  .hero { position: relative; display: flex; align-items: flex-end; justify-content: space-between; gap: 16px; height: clamp(280px, 54cqh, 440px); padding: 24px 28px; border-radius: 6px; background: #14151a; color: #fff; }
  .art { position: absolute; inset: 0; overflow: hidden; border-radius: 6px; animation: fade 420ms ease backwards; }
  @keyframes fade { from { opacity: 0; } }
  .art img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .shade { position: absolute; inset: 0; border-radius: 6px; background: linear-gradient(to top, rgba(8, 9, 12, 0.94), rgba(8, 9, 12, 0.25) 62%, rgba(8, 9, 12, 0.05)), linear-gradient(to right, rgba(8, 9, 12, 0.65), transparent 65%); }
  .info { position: relative; display: grid; justify-items: start; gap: 6px; max-width: 540px; min-width: 0; }
  .kicker { padding: 3px 9px; font-size: 12px; font-weight: 700; background: rgba(8, 9, 12, 0.7); border-radius: 3px; }
  h1 { margin: 0; max-width: 100%; font-size: clamp(30px, 4.2vw, 50px); font-weight: 800; letter-spacing: -0.02em; line-height: 1.08; color: #fff; overflow-wrap: anywhere; }
  .info p { margin: 0; font-size: 14.5px; line-height: 1.45; color: rgba(255, 255, 255, 0.86); display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .acts { display: flex; flex-wrap: wrap; gap: 8px; margin-top: 8px; }
  .big { display: inline-flex; align-items: center; justify-content: center; gap: 9px; min-width: 150px; height: 56px; padding: 0 22px; font-size: 17px; font-weight: 800; }
  .glass { min-width: 56px; padding: 0 18px; font-size: 14px; font-weight: 700; background: rgba(8, 9, 12, 0.72); color: #fff; }
  .glass:hover:not(:disabled) { background: rgba(8, 9, 12, 0.95); }
  .picks { position: relative; display: flex; flex: none; gap: 6px; }
  .pick { position: relative; width: 66px; height: 42px; padding: 0; overflow: hidden; border: 2px solid rgba(255, 255, 255, 0.22); border-radius: 4px; background: #14151a; }
  .pick img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; opacity: 0.6; }
  .pick.on { border-color: #fff; }
  .pick.on img, .pick:hover img { opacity: 1; }

  .bar { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; margin-top: 8px; }
  h2 { display: flex; align-items: center; gap: 8px; margin: 0; font-size: 15px; font-weight: 700; color: var(--text); }
  .bar h2 { margin-right: auto; }
  .small { display: inline-flex; align-items: center; gap: 7px; height: 32px; padding: 0 12px; font-size: 13px; font-weight: 600; }
  .limit { padding: 4px 8px; font-size: 12.5px; color: var(--muted); background: transparent; }

  .list { display: grid; gap: 8px; }
  .row { position: relative; display: flex; align-items: center; gap: 8px; padding: 10px 12px 10px 10px; overflow: hidden; background: var(--surface); border: 2px solid transparent; border-radius: 6px; }
  .row.running { border-color: var(--inv-bg); }
  .open { display: flex; flex: 1; min-width: 0; align-items: center; gap: 14px; padding: 0; text-align: left; background: transparent; }
  .open:hover:not(:disabled) { background: transparent; }
  .open:hover .name { text-decoration: underline; }
  .open:active:not(:disabled) { transform: none; }
  .icon { position: relative; width: 52px; height: 52px; flex: none; overflow: hidden; border-radius: 4px; }
  .txt { display: grid; gap: 2px; flex: 1; min-width: 0; text-align: left; }
  .name { font-size: 16px; font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .meta { font-size: 12.5px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .upd { display: inline-flex; align-items: center; gap: 6px; height: 40px; padding: 0 12px; font-size: 12.5px; font-weight: 600; }
  .playbtn { display: inline-flex; flex: none; align-items: center; justify-content: center; gap: 8px; min-width: 124px; height: 44px; font-size: 15px; font-weight: 700; }
  .stop { background: #c2373c; color: #fff; box-shadow: inset 0 -4px 0 rgba(0, 0, 0, 0.28); }
  .stop:hover:not(:disabled) { background: #cf454a; }
  .gear { display: grid; place-items: center; flex: none; width: 44px; height: 44px; padding: 0; }
  .row .line { position: absolute; left: 0; right: 0; bottom: 0; }

  .packs { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 10px; }
  .pack { display: grid; grid-template-columns: minmax(0, 1fr); overflow: hidden; background: var(--surface); border-radius: 6px; }
  .cover { position: relative; display: block; width: 100%; aspect-ratio: 16 / 9; padding: 0; overflow: hidden; border: 0; border-radius: 0; }
  .cover img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .cover:hover img { filter: brightness(1.15); }
  .pinfo { display: flex; align-items: center; gap: 10px; min-width: 0; padding: 10px; }
  .picon { position: relative; width: 38px; height: 38px; flex: none; overflow: hidden; border-radius: 4px; }
  .picon img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .sk-cover { aspect-ratio: 16 / 9; border-radius: 0; }
  .sk-icon { width: 38px; height: 38px; flex: none; }
  .sk-line { width: 80%; height: 11px; margin: 3px 0; }
  .sk-line.short { width: 45%; }
  .sk-get { width: 40px; height: 40px; flex: none; }
  .get { display: grid; place-items: center; flex: none; width: 40px; height: 40px; padding: 0; }

  .versions { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 10px; }
  .ver, .ver:hover:not(:disabled) { background: #14151a; color: #fff; }
  .ver { position: relative; display: flex; align-items: flex-end; height: 120px; padding: 10px 12px; overflow: hidden; text-align: left; }
  .ver img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .ver:hover img { filter: brightness(1.15); }
  .ver::after { content: ''; position: absolute; inset: 0; background: linear-gradient(to top, rgba(8, 9, 12, 0.9), rgba(8, 9, 12, 0) 85%); }
  .vtxt { position: relative; z-index: 1; display: grid; gap: 2px; min-width: 0; }
  .vn { font-size: 19px; font-weight: 800; }
  .va { display: inline-flex; align-items: center; gap: 5px; font-size: 12px; }

  .side { display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; align-content: start; min-width: 0; }
  .panel { display: grid; grid-template-columns: minmax(0, 1fr); gap: 4px; padding: 12px 10px 10px; background: var(--surface); border-radius: 6px; }
  .panel header { padding: 0 4px 6px; }
  .player { justify-items: center; }
  .pname { max-width: 100%; font-size: 17px; font-weight: 800; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .player .wide { justify-self: stretch; }
  .item { display: flex; align-items: center; gap: 10px; min-width: 0; padding: 6px; text-align: left; background: transparent; }
  .item:disabled { color: var(--text); }
  .item:hover:not(:disabled) { background: var(--surface-2); }
  .pic { position: relative; width: 38px; height: 38px; flex: none; overflow: hidden; border-radius: 4px; }
  .pic img { width: 100%; height: 100%; object-fit: cover; display: block; image-rendering: pixelated; }
  .n { font-size: 13.5px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .dot { display: inline-block; width: 7px; height: 7px; margin-right: 6px; border-radius: 1px; background: #4ec752; }
  .go { display: grid; place-items: center; width: 30px; height: 30px; flex: none; border-radius: 4px; background: var(--surface-2); }
  .item:hover:not(:disabled) .go { background: var(--inv-bg); color: var(--inv-text); }
  .wide { display: flex; align-items: center; justify-content: center; gap: 7px; margin-top: 4px; font-size: 13px; font-weight: 600; }

  @container homemain (max-width: 560px) {
    .versions { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }

  @container homemain (max-width: 760px) {
    .packs { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .hero { flex-direction: column; align-items: flex-start; justify-content: flex-end; padding: 16px; }
    .picks { position: absolute; top: 12px; right: 12px; }
    .pick { width: 46px; height: 30px; }
  }

  @media (max-width: 1040px) {
    .home { grid-template-columns: minmax(0, 1fr); }
    .side { grid-template-columns: repeat(auto-fit, minmax(240px, 1fr)); }
    .player { display: none; }
    .upd span { display: none; }
  }
</style>
