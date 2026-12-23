<script module lang="ts">
  type Saved = { type: string; query: string; sort: string; mcVersion: string; loaders: string[]; categories: string[]; view: 'grid' | 'list' }
  let saved: Saved | null = null
  const cache = new Map<string, { at: number; res: SearchResult }>()
  const CACHE_MS = 5 * 60_000
</script>

<script lang="ts">
  import { thumb } from './img'
  import { onMount } from 'svelte'
  import { modrinth, type InstalledProject, type ModFile, type ProjectHit, type ProjectType, type SearchResult, type Tags } from './api'
  import { locale, stageText, t } from './i18n.svelte'
  import { app, cancelJob, installProject, jobPercent, notify, openProject, packBusy, packHasUpdate, packInstance, projectJob, updateInstalled, visibleJobs } from './store.svelte'
  import Icon from './Icon.svelte'
  import NavIcon from './NavIcon.svelte'
  import ProjectCard from './ProjectCard.svelte'
  import Select from './Select.svelte'
  import { categoryName, contentKindOf, formatBytes } from './meta'

  const types: { id: ProjectType; label: string; icon: 'stack' | 'puzzle' | 'palette' | 'sun' }[] = [
    { id: 'modpack', label: 'Modpack', icon: 'stack' },
    { id: 'mod', label: 'Mod', icon: 'puzzle' },
    { id: 'resourcepack', label: 'Resource pack', icon: 'palette' },
    { id: 'shader', label: 'Shader', icon: 'sun' },
  ]
  const loaderChoices = ['fabric', 'quilt', 'forge', 'neoforge']

  const restore = !app.exploreIntent ? saved : null
  let first = !!restore
  let type: ProjectType = $state(app.exploreIntent?.kind ?? (restore?.type as ProjectType) ?? 'modpack')
  let targetId = $state(app.exploreIntent?.targetId ?? '')
  let query = $state(restore?.query ?? '')
  let sort = $state(restore?.sort ?? 'downloads')
  let mcVersion = $state(restore?.mcVersion ?? '')
  let loaders: string[] = $state(restore?.loaders ?? [])
  let categories: string[] = $state(restore?.categories ?? [])
  let view: 'grid' | 'list' = $state(restore?.view ?? 'grid')
  let showFilters = $state(false)

  function fitFilters(node: HTMLElement) {
    const scroller = node.closest('main')
    if (!scroller) return
    const fit = () => {
      const pad = parseFloat(getComputedStyle(scroller).paddingBottom) || 0
      node.style.setProperty('--fmax', `${Math.max(200, scroller.clientHeight - pad)}px`)
    }
    const ro = new ResizeObserver(fit)
    ro.observe(scroller)
    fit()
    return { destroy: () => ro.disconnect() }
  }
  let expanded = $state<Record<string, boolean>>({})
  let hits: ProjectHit[] = $state([])
  let total = $state(0)
  let loading = $state(false)
  let catalog: Partial<Record<ProjectType, Tags>> = $state({})
  let installed: ModFile[] = $state([])
  let installedMap: Map<string, InstalledProject> = $state(new Map())

  onMount(() => (app.exploreIntent = null))

  const releases = $derived(app.versions.filter((v) => v.kind === 'release').slice(0, 80))
  const targets = $derived(type === 'mod' ? app.instances.filter((i) => i.loader !== 'vanilla') : app.instances)
  const target = $derived(targets.find((i) => i.id === targetId) ?? targets[0] ?? null)
  const groups = $derived.by(() => {
    const out: { header: string; tags: Tags['categories'] }[] = []
    for (const c of catalog[type]?.categories ?? []) {
      const g = out.find((x) => x.header === c.header)
      if (g) g.tags.push(c)
      else out.push({ header: c.header, tags: [c] })
    }
    return out
  })
  const loaderIcons = $derived(new Map((catalog[type]?.loaders ?? []).map((l) => [l.name, l.icon])))
  const headerName = (h: string) => ({ categories: t('Categories'), features: t('Features'), resolutions: t('Resolutions'), 'performance impact': t('Performance impact') })[h] ?? h
  const mask = (svg: string | undefined) => {
    if (!svg) return undefined
    const full = svg.includes('xmlns=') ? svg : svg.replace('<svg', '<svg xmlns="http://www.w3.org/2000/svg"')
    return `url("data:image/svg+xml;utf8,${encodeURIComponent(full)}")`
  }
  const LIMIT = 6
  const quickVersions = $derived([...new Set([releases[0]?.id, '1.21.1', '1.20.1', '1.19.2', '1.12.2'])].filter((v): v is string => !!v && releases.some((r) => r.id === v)).slice(0, 5))
  const active = $derived((mcVersion ? 1 : 0) + loaders.length + categories.length)
  const cantInstall = $derived(type !== 'modpack' && !target)

  $effect(() => {
    if (target && targetId !== target.id) targetId = target.id
  })

  $effect(() => {
    const ty = type
    const inst = target
    if (first) {
      first = false
      return
    }
    categories = []
    if (ty === 'modpack' || !inst) {
      mcVersion = ty === 'modpack' ? '' : mcVersion
      loaders = []
      return
    }
    mcVersion = inst.mcVersion
    loaders = ty === 'mod' ? (inst.loader === 'quilt' ? ['quilt', 'fabric'] : [inst.loader]) : []
  })

  $effect(() => {
    const ty = type
    if (!catalog[ty]) modrinth.tags(ty).then((c) => (catalog[ty] = c)).catch(() => {})
  })

  let requestSeq = 0
  let timer: ReturnType<typeof setTimeout> | undefined

  async function load(reset: boolean) {
    const seq = ++requestSeq
    const args = {
      query,
      projectType: type,
      mcVersion: mcVersion || undefined,
      loaders: [...loaders],
      categories: [...categories],
      sort,
      offset: reset ? 0 : hits.length,
    }
    const key = JSON.stringify(args)
    const hit = cache.get(key)
    if (hit && Date.now() - hit.at < CACHE_MS) {
      hits = reset ? hit.res.hits : [...hits, ...hit.res.hits]
      total = hit.res.total
      loading = false
      return
    }
    loading = true
    try {
      const res = await modrinth.search(args)
      cache.set(key, { at: Date.now(), res })
      if (cache.size > 40) cache.delete(cache.keys().next().value!)
      if (seq !== requestSeq) return
      hits = reset ? res.hits : [...hits, ...res.hits]
      total = res.total
    } catch (e) {
      if (seq === requestSeq) notify(e)
    } finally {
      if (seq === requestSeq) loading = false
    }
  }

  $effect(() => {
    saved = { type, query, sort, mcVersion, loaders: [...loaders], categories: [...categories], view }
  })

  $effect(() => {
    void [query, sort, type, mcVersion, loaders.join(), categories.join()]
    clearTimeout(timer)
    timer = setTimeout(() => load(true), 350)
    return () => clearTimeout(timer)
  })

  let refreshSeq = 0
  async function refreshInstalled() {
    const seq = ++refreshSeq
    const inst = target
    if (type === 'modpack' || !inst) {
      installed = []
      installedMap = new Map()
      return
    }
    const kind = contentKindOf(type)
    const files = modrinth.listContent(inst.id, kind).catch(() => [])
    const ids = modrinth.installedProjects(inst.id, kind, true).catch((): InstalledProject[] => [])
    const list = await files
    if (seq !== refreshSeq) return
    installed = list
    const found = await ids
    if (seq === refreshSeq) installedMap = new Map(found.map((p) => [p.projectId, p]))
  }
  $effect(() => {
    void [type, target?.id, app.contentRev]
    refreshInstalled()
  })

  function act(h: ProjectHit) {
    const entry = installedMap.get(h.projectId)
    if (entry?.update && target) void updateInstalled(target.id, type, entry.fileName, h.projectId)
    else void installProject(h, type)
  }
  const isInstalled = (h: ProjectHit) => (type === 'modpack' ? !!packInstance(h.projectId) : installedMap.has(h.projectId))
  const hasUpdate = (h: ProjectHit) => (type === 'modpack' ? packHasUpdate(h.projectId) : !!installedMap.get(h.projectId)?.update)
  const isBusy = (h: ProjectHit) => (type === 'modpack' ? packBusy(h.projectId) : !!projectJob(h.projectId))
  const label = (h: ProjectHit) =>
    isBusy(h) ? t('Installing…') : hasUpdate(h) ? t('Update') : isInstalled(h) ? t('Installed') : t('Install')

  const remove = async (f: ModFile) => {
    if (!target) return
    try {
      await modrinth.removeContent(target.id, contentKindOf(type), f.fileName)
      await refreshInstalled()
    } catch (e) {
      notify(e)
    }
  }

  const toggle = (list: string[], v: string) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v])
  const fmt = (n: number) => new Intl.NumberFormat(locale(), { notation: 'compact' }).format(n)
  const projectJobs = $derived(visibleJobs().filter((j) => j.id.startsWith('pack:') || j.id.startsWith('content:')))

  function reset() {
    query = ''
    categories = []
    if (type === 'modpack') {
      mcVersion = ''
      loaders = []
    }
  }
</script>

<header class="head">
  <h1>{t('Explore')}</h1>
</header>

<div class="layout">
  <section class="results">
    <div class="kinds" role="tablist" aria-label={t('Type')}>
      {#each types as ty}
        <button class="kind" role="tab" aria-selected={type === ty.id} onclick={() => (type = ty.id)}><NavIcon name={ty.icon} size={15} bare />{ty.label}</button>
      {/each}
    </div>

    <div class="toolbar">
      <label class="search grow">
        <span class="sr">{t('Search Modrinth')}</span>
        <span class="field"><Icon name="search" size={16} /><input type="search" bind:value={query} placeholder={t('Search {type}…', { type: (types.find((x) => x.id === type)?.label ?? '').toLowerCase() })} /></span>
      </label>
      <Select
        bind:value={sort}
        width="auto"
        label={t('Sort by')}
        options={[
          { value: 'downloads', label: t('Most downloaded') },
          { value: 'relevance', label: t('Relevance') },
          { value: 'newest', label: t('Newest') },
          { value: 'updated', label: t('Recently updated') },
        ]}
      />
      <div class="seg" role="group" aria-label={t('View')}>
        <button class="iconbtn" aria-pressed={view === 'grid'} aria-label={t('Grid')} onclick={() => (view = 'grid')}><Icon name="layout" size={16} /></button>
        <button class="iconbtn" aria-pressed={view === 'list'} aria-label={t('List')} onclick={() => (view = 'list')}><Icon name="list" size={16} /></button>
      </div>
      <button class="fbtn" onclick={() => (showFilters = !showFilters)} aria-expanded={showFilters}><Icon name="filter" size={16} /> {t('Filters')}</button>
    </div>

    {#each projectJobs as job (job.id)}
      {@const percent = jobPercent(job)}
      <div class="progress">
        <div class="row small">
          <span class="grow">{job.label} · {job.cancelling ? t('Cancelling…') : job.progress ? stageText(job.progress.stage) : t('Installing…')}</span>
          <span class="muted">{percent !== null ? `${percent}%` : ''}</span>
          <button class="ghost jx" onclick={() => cancelJob(job.id)} disabled={job.cancelling}>{t('Cancel')}</button>
        </div>
        <div class="line" class:indeterminate={percent === null}><div style:width={percent !== null ? `${percent}%` : undefined}></div></div>
      </div>
    {/each}


    {#if cantInstall}
      <p class="muted note">{type === 'mod' ? t('To install mods you need a Fabric or Quilt instance: create one from the Library.') : t('To install this you need an instance: create one from the Library.')}</p>
    {/if}

    <p class="muted small count" aria-live="polite">{loading ? t('Searching…') : t('{n} results', { n: new Intl.NumberFormat(locale()).format(total) })}</p>

    {#if view === 'grid'}
      <div class="cards" aria-busy={loading}>
        {#each hits as h, n (h.projectId)}
          <ProjectCard index={n % 20} hit={h} busy={isBusy(h)} disabled={isBusy(h)} installed={isInstalled(h)} update={hasUpdate(h)} onInstall={() => act(h)} onOpen={() => openProject(h, type)} />
        {/each}
        {#if loading && !hits.length}
          {#each Array(8) as _}<span class="skel sk"></span>{/each}
        {/if}
      </div>
    {:else}
      <div class="list" aria-busy={loading}>
        {#if loading && !hits.length}
          {#each Array(6) as _}
            <div class="item row">
              <span class="skel ph"></span>
              <div class="grow"><span class="skel sk-line t"></span><span class="skel sk-line"></span><span class="skel sk-line s"></span></div>
            </div>
          {/each}
        {/if}
        {#each hits as h, n (h.projectId)}
          <div class="item row rise" style:--d="{(n % 20) * 30}ms">
            {#if h.iconUrl}<img use:thumb={{ src: h.iconUrl, w: 96 }} alt="" width="48" height="48" decoding="async" />{:else}<div class="ph"></div>{/if}
            <div class="grow">
              <div>{h.title} <span class="muted small">· {h.author}</span></div>
              <p class="muted desc">{h.description}</p>
              <div class="muted small">{t('{n} downloads', { n: fmt(h.downloads) })}{h.latestMc ? ` · ${t('up to {version}', { version: h.latestMc })}` : ''}</div>
            </div>
            <button onclick={() => openProject(h, type)}>{t('Details')}</button>
            <button class:primary={!isInstalled(h) || hasUpdate(h)} onclick={() => act(h)} disabled={isBusy(h)}>{label(h)}</button>
          </div>
        {/each}
      </div>
    {/if}

    {#if !loading && !hits.length}<p class="muted">{t('No results with these filters.')}</p>{/if}

    {#if hits.length < total}
      <button class="more" onclick={() => load(false)} disabled={loading}>{loading ? t('Loading…') : t('Show more ({n})', { n: total - hits.length })}</button>
    {/if}

    {#if type !== 'modpack' && target}
      <h2>{t('In "{name}"', { name: target.name })} · {installed.length}</h2>
      <div class="list">
        {#each installed as f (f.fileName)}
          <div class="item row">
            <span class="grow nm">{f.fileName.replace(/\.disabled$/, '')}</span>
            <span class="muted small">{formatBytes(f.size)}</span>
            <button class="ghost" onclick={() => remove(f)}>{t('Remove')}</button>
          </div>
        {:else}
          <p class="muted">{t('Nothing installed.')}</p>
        {/each}
      </div>
    {/if}
  </section>

  <aside class="filters" class:open={showFilters} aria-label={t('Filters')} use:fitFilters>
    <div class="fhead">
      <span class="ft">{t('Filters')}{#if active}<span class="badge">{active}</span>{/if}</span>
      {#if active || query}<button class="ghost small reset" onclick={reset}>{t('Reset')}</button>{/if}
    </div>

    {#if type !== 'modpack'}
      <div class="fsec">
        <h3>{t('Install into')}</h3>
        <Select bind:value={targetId} disabled={!targets.length} label={t('Target instance')} options={targets.map((i) => ({ value: i.id, label: `${i.name} · ${i.mcVersion}` }))} />
      </div>
    {/if}

    <div class="fsec">
      <h3>{t('Game version')}</h3>
      <Select bind:value={mcVersion} label={t('Game version')} options={[{ value: '', label: t('All versions') }, ...releases.map((v) => ({ value: v.id, label: v.id }))]} />
      {#if quickVersions.length}
        <div class="chips">
          {#each quickVersions as v}
            <button class="chip" aria-pressed={mcVersion === v} onclick={() => (mcVersion = mcVersion === v ? '' : v)}>{v}</button>
          {/each}
        </div>
      {/if}
    </div>

    {#if type === 'modpack' || type === 'mod'}
      <div class="fsec">
        <h3>{t('Loader')}</h3>
        <div class="opts">
          {#each loaderChoices as l}
            {@const on = loaders.includes(l)}
            <button class="opt" aria-pressed={on} onclick={() => (loaders = toggle(loaders, l))}>
              <span class="ico" style:--icon={mask(loaderIcons.get(l))}></span>
              <span class="on">{l === 'neoforge' ? 'NeoForge' : l[0].toUpperCase() + l.slice(1)}</span>
              <span class="box">{#if on}<Icon name="check" size={11} />{/if}</span>
            </button>
          {/each}
        </div>
      </div>
    {/if}

    {#each groups as g (g.header)}
      {@const open = expanded[g.header] || g.tags.length <= LIMIT + 1}
      {@const shown = open ? g.tags : g.tags.filter((c, i) => i < LIMIT || categories.includes(c.name))}
      <div class="fsec">
        <h3>{headerName(g.header)}</h3>
        <div class="opts">
          {#each shown as c (c.name)}
            {@const on = categories.includes(c.name)}
            <button class="opt" aria-pressed={on} onclick={() => (categories = toggle(categories, c.name))}>
              <span class="ico" style:--icon={mask(c.icon)}></span>
              <span class="on">{categoryName(c.name)}</span>
              <span class="box">{#if on}<Icon name="check" size={11} />{/if}</span>
            </button>
          {/each}
        </div>
        {#if g.tags.length > LIMIT + 1}
          <button class="ghost small showall" onclick={() => (expanded[g.header] = !expanded[g.header])}>{expanded[g.header] ? t('Show less') : t('Show more ({n})', { n: g.tags.length - shown.length })}</button>
        {/if}
      </div>
    {/each}
  </aside>
</div>

<style>
  .head { display: grid; gap: 6px; }
  .layout { display: grid; grid-template-columns: minmax(0, 1fr) 280px; gap: 28px; align-items: start; }
  .results { display: grid; gap: 14px; min-width: 0; }
  .toolbar { display: flex; flex-wrap: wrap; gap: 12px; align-items: center; }
  .search { min-width: 200px; }
  .field { position: relative; display: block; }
  .field :global(svg) { position: absolute; left: 11px; top: 50%; transform: translateY(-50%); color: var(--faint); pointer-events: none; }
  .field input { padding-left: 34px; }
  .sr { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .fbtn { display: none; align-items: center; gap: 6px; }
  .count, .note { margin: 0; }
  .progress { display: grid; gap: 8px; max-width: 560px; }
  .jx { padding: 4px 10px; font-size: 12px; }
  .cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 320px), 1fr)); gap: 10px; }
  .sk { height: 122px; border-radius: 6px; background: var(--surface); }
  .sk-line { width: min(520px, 80%); height: 11px; margin: 5px 0; }
  .sk-line.t { width: 180px; height: 13px; }
  .sk-line.s { width: 120px; height: 9px; }
  .rise { animation: rowrise 450ms var(--spring) backwards var(--d); }
  @keyframes rowrise { from { opacity: 0; transform: translateY(10px); } }
  .list > .item { content-visibility: auto; contain-intrinsic-size: auto 96px; }
  .item img, .ph { width: 48px; height: 48px; border-radius: 6px; flex: none; background: var(--surface-2); object-fit: cover; }
  .desc { margin: 2px 0 6px; font-size: 13px; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .nm { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .more { justify-self: center; }

  .kinds { display: flex; flex-wrap: wrap; gap: 4px; padding: 4px; justify-self: start; border: 1px solid transparent; border-radius: 6px; }
  .kind { display: inline-flex; align-items: center; gap: 8px; padding: 7px 16px; border: 0; background: transparent; color: var(--muted); font-size: 13.5px; }
  .kind:hover:not(:disabled) { color: var(--text); background: var(--surface-2); }
  .kind[aria-selected='true'], .kind[aria-selected='true']:hover:not(:disabled) { color: var(--text); background: var(--surface-2); }

  .filters { position: sticky; top: 0; display: grid; grid-template-columns: minmax(0, 1fr); align-content: start; gap: 26px; margin: 0 -10px; padding: 0 10px; max-height: var(--fmax, calc(100vh - 170px)); overflow: auto; scrollbar-width: none; }
  .fhead { display: flex; align-items: center; justify-content: space-between; min-height: 30px; }
  .ft { display: inline-flex; align-items: center; gap: 8px; font-size: 16px; font-weight: 600; letter-spacing: -0.02em; }
  .badge { display: inline-grid; place-items: center; min-width: 20px; height: 20px; padding: 0 6px; border-radius: 6px; font-size: 11.5px; font-weight: 600; color: var(--inv-text); background: var(--inv-bg); }
  .reset { padding: 4px 10px; }
  .fsec { display: grid; gap: 8px; }
  .fsec h3 { margin: 0 0 2px; font-size: 12.5px; font-weight: 500; color: var(--muted); }
  .opts { display: grid; gap: 1px; margin: 0 -10px; }
  .opt { display: flex; align-items: center; gap: 11px; width: 100%; padding: 7px 10px; border: 0; border-radius: 5px; background: transparent; font-size: 13.5px; color: var(--muted); text-align: left; }
  .opt:hover:not(:disabled) { color: var(--text); background: var(--surface-2); }
  .opt[aria-pressed='true'] { color: var(--text); }
  .ico { width: 16px; height: 16px; flex: none; background: currentColor; -webkit-mask: var(--icon) center / contain no-repeat; mask: var(--icon) center / contain no-repeat; }
  .on { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .box { display: grid; place-items: center; width: 16px; height: 16px; flex: none; border: 1.5px solid var(--line-strong); border-radius: 5px; color: var(--inv-text); transition: background var(--ease), border-color var(--ease); }
  .opt[aria-pressed='true'] .box { background: var(--inv-bg); border-color: var(--inv-bg); }
  .chip { text-transform: none; }
  .showall { justify-self: start; padding: 2px 0; font-size: 12.5px; }
  .showall:hover:not(:disabled) { background: transparent; }

  @media (max-width: 1050px) {
    .layout { grid-template-columns: minmax(0, 1fr); }
    .fbtn { display: inline-flex; }
    .filters { display: none; position: static; max-height: none; margin: 0; padding: 18px; border: 1px solid transparent; border-radius: 6px; }
    .filters.open { display: grid; order: -1; }
  }
</style>
