<script lang="ts">
  import { onMount } from 'svelte'
  import { api, type CrashEntry } from './api'
  import Count from './Count.svelte'
  import Cover from './Cover.svelte'
  import LineChart from './LineChart.svelte'
  import Icon from './Icon.svelte'
  import { causes } from './crashinfo'
  import { locale, t } from './i18n.svelte'
  import { decimal, formatDuration, relativeTime } from './meta'
  import { byHour, byWeekday, byWeekHour, perDay, perInstance, streaks, totals, weekCompare } from './statsmath'
  import { inview } from './actions'
  import { thumb } from './img'
  import Placeholder from './Placeholder.svelte'
  import { app, openInstance, photoFor, refreshStartup, seconds } from './store.svelte'

  let crashes: CrashEntry[] = $state([])
  let now = $state(Date.now())

  onMount(() => {
    api.crashHistory().then((c) => (crashes = c.slice().sort((a, b) => b.atMs - a.atMs))).catch(() => {})
    for (const i of app.instances) refreshStartup(i.id)
    const id = setInterval(() => (now = Date.now()), 60_000)
    return () => clearInterval(id)
  })

  const sum = $derived(totals(app.sessions, now))
  const streak = $derived(streaks(app.sessions, now))
  const days = $derived(perDay(app.sessions, 30, now))
  const peak = $derived(Math.max(1, ...days.map((d) => d.secs)))
  const crashCount = $derived(crashes.reduce((m, c) => m.set(c.instanceId, (m.get(c.instanceId) ?? 0) + 1), new Map<string, number>()))
  const rows = $derived.by(() => {
    const per = perInstance(app.sessions)
    return app.instances
      .map((inst) => ({ inst, ...(per.get(inst.id) ?? { secs: 0, count: 0, last: 0 }), crashes: crashCount.get(inst.id) ?? 0, startup: app.startup[inst.id] }))
      .filter((r) => r.count || r.crashes || r.startup?.lastMs)
      .sort((a, b) => b.secs - a.secs)
  })
  const top = $derived(Math.max(1, ...rows.map((r) => r.secs)))
  const names = $derived(new Map(app.instances.map((i) => [i.id, i.name])))

  const dayLabel = (ms: number, opts: Intl.DateTimeFormatOptions) => new Date(ms).toLocaleDateString(locale(), opts)
  const days_ = (n: number) => (n === 1 ? t('1 day') : t('{n} days', { n }))
  const week = $derived(weekCompare(app.sessions, now))
  const favourite = $derived(rows.find((r) => r.secs > 0) ?? null)
  const share = $derived(favourite && sum.all ? favourite.secs / sum.all : 0)
  const weekdays = $derived(byWeekday(app.sessions))
  const hours = $derived(byHour(app.sessions))
  const weekPeak = $derived(Math.max(1, ...weekdays))
  const hourPeak = $derived(Math.max(1, ...hours))
  const grid = $derived(byWeekHour(app.sessions))
  const cellPeak = $derived(Math.max(1, ...grid.flat()))
  const level = (v: number) => (v ? Math.ceil(Math.min(1, v / cellPeak) * 4) : 0)
  const art = $derived(favourite ? (favourite.inst.bannerUrl ?? photoFor(favourite.inst.mcVersion, favourite.inst.name)) : null)
  const weekdayName = (i: number) => new Date(2024, 0, 1 + i).toLocaleDateString(locale(), { weekday: 'short' }).replace('.', '')
  const favouriteDay = $derived(weekdays.some((v) => v > 0) ? new Date(2024, 0, 1 + weekdays.indexOf(weekPeak)).toLocaleDateString(locale(), { weekday: 'long' }) : '')
  const favouriteHour = $derived(hours.some((v) => v > 0) ? hours.indexOf(hourPeak) : null)

  const palette = ['var(--text)', 'var(--muted)', 'var(--faint)', 'var(--line-strong)']
  const startupSeries = $derived(
    rows
      .filter((r) => (r.startup?.history.length ?? 0) > 1)
      .slice(0, 4)
      .map((r, i) => ({ label: r.inst.name, color: palette[i], values: r.startup!.history.map((ms) => ms / 1000) })),
  )
  const startupLabels = $derived(Array.from({ length: Math.max(0, ...startupSeries.map((s) => s.values.length)) }, (_, i) => t('Launch {n}', { n: i + 1 })))
</script>

<header class="head">
  <h1>{t('Statistics')}</h1>
</header>

{#if !app.sessions.length && !crashes.length}
  <div class="panel empty">
    <Icon name="chart" size={28} />
    <div>
      <div class="et">{t('Nothing to show yet')}</div>
      <p class="muted">{t('Play a game and your playtime, sessions and startup times start appearing here.')}</p>
    </div>
  </div>
{:else}
  <section class="hero">
    <Placeholder big />
    {#if art}<img data-bare use:thumb={{ src: art, w: 1280 }} alt="" decoding="async" />{/if}
    <div class="shade"></div>
    <div class="total">
      <span class="kicker">{t('Total playtime')}</span>
      <div class="hbig"><Count value={sum.all} format={formatDuration} /></div>
      {#if favourite}
        <button class="fav" onclick={() => openInstance(favourite.inst.id)}>{t('Most played')}: <b>{favourite.inst.name}</b> · {Math.round(share * 100)}% {t('of your playtime')}</button>
      {/if}
    </div>
    <dl class="facts">
      <div>
        <dt>{t('Last 7 days')}</dt>
        <dd><Count value={sum.week} format={formatDuration} /></dd>
        {#if week.change !== null}
          <dd class="trend" class:up={week.change > 0} class:down={week.change < 0} title={t('vs the previous week')}>{week.change > 0 ? '↑' : week.change < 0 ? '↓' : '='} {Math.abs(week.change)}%</dd>
        {/if}
      </div>
      <div><dt>{t('Sessions')}</dt><dd><Count value={sum.count} format={(n) => String(Math.round(n))} /></dd></div>
      <div><dt>{t('Average session')}</dt><dd><Count value={sum.average} format={formatDuration} /></dd></div>
      <div>
        <dt>{t('Day streak')}</dt>
        <dd>{days_(streak.current)}</dd>
        {#if streak.longest > streak.current}<dd class="trend">{t('best {n}', { n: streak.longest })}</dd>{/if}
      </div>
    </dl>
  </section>

  {#if rows.length}
    <section class="ranking">
      <h2><Icon name="grid" size={17} />{t('By instance')}</h2>
      {#each rows as r, i (r.inst.id)}
        {@const startup = r.startup?.usualMs ?? r.startup?.lastMs}
        <button class="rank" class:first={i === 0 && r.secs > 0} onclick={() => openInstance(r.inst.id)}>
          <span class="pos">{i + 1}</span>
          <span class="thumb"><Cover inst={r.inst} /></span>
          <span class="mid">
            <span class="line1"><span class="nm">{r.inst.name}</span><span class="hrs">{formatDuration(r.secs)}</span></span>
            <span class="track" use:inview><span class="fill" style:--w="{Math.max(r.secs ? 3 : 0, (r.secs / top) * 100)}%"><Cover inst={r.inst} big /></span></span>
            <span class="line2">
              <span>{t('Sessions')}: {r.count}</span>
              <span>{r.last ? relativeTime(r.last) : t('Never played')}</span>
              {#if startup}<span class:warn={!!r.startup?.slower}>{t('Startup')}: {seconds(startup)}</span>{/if}
              {#if r.crashes}<span class="warn">{t('Crashes')}: {r.crashes}</span>{/if}
            </span>
          </span>
        </button>
      {/each}
    </section>
  {/if}

  <div class="duo">
    <section class="panel">
      <div class="phead"><h2><Icon name="chart" size={17} />{t('Last 30 days')}</h2><span class="muted small">{formatDuration(sum.month)}</span></div>
      <div class="bars" role="img" aria-label={t('Playtime over the last 30 days')} use:inview>
        {#each days as d, i}
          <div class="bcol" title={`${dayLabel(d.day, { weekday: 'long', day: 'numeric', month: 'long' })} · ${d.secs >= 60 ? formatDuration(d.secs) : t('No playtime')}`}>
            <div class="bfill" class:top={d.secs === peak && d.secs > 0} class:none={!d.secs} style:--h="{d.secs ? Math.max(6, (d.secs / peak) * 100) : 0}%" style:--i={i}></div>
          </div>
        {/each}
      </div>
      <div class="axis muted small">
        <span>{dayLabel(days[0].day, { day: 'numeric', month: 'short' })}</span>
        <span>{t('Today')}</span>
      </div>
    </section>

    <section class="panel">
      <div class="phead">
        <h2><Icon name="clock" size={17} />{t('When you play')}</h2>
        {#if favouriteDay && favouriteHour !== null}<span class="muted small">{t('You play most on {day}', { day: favouriteDay })} · {t('Most often around {hour}:00', { hour: favouriteHour })}</span>{/if}
      </div>
      <div class="week" role="img" aria-label={t('When you play')}>
        {#each grid as line, d}
          <span class="dname">{weekdayName(d)}</span>
          {#each line as v, h}
            <span class="cell l{level(v)}" title={`${weekdayName(d)} ${h}:00 · ${v >= 60 ? formatDuration(v) : t('No playtime')}`}></span>
          {/each}
        {/each}
        <span></span>
        {#each [0, 6, 12, 18] as h}<span class="hname">{h}</span>{/each}
      </div>
    </section>
  </div>

  {#if startupSeries.length}
    <section class="panel">
      <div class="phead"><h2><Icon name="cpu" size={17} />{t('Startup times')}</h2><span class="muted small">{t('Time from Play to the main menu, launch after launch')}</span></div>
      <LineChart series={startupSeries} labels={startupLabels} height={170} label={t('Startup times')} format={(v) => `${decimal(v, 1, 1)} s`} />
      <div class="legend">
        {#each startupSeries as s}<span><span class="sw" style:background={s.color}></span>{s.label}</span>{/each}
      </div>
    </section>
  {/if}

  {#if crashes.length}
    <section class="panel">
      <div class="phead"><h2><Icon name="flame" size={17} />{t('Recent crashes')}</h2><span class="muted small">{crashes.length}</span></div>
      <ul class="crashes">
        {#each crashes.slice(0, 12) as c}
          <li>
            <span class="cdot" aria-hidden="true"></span>
            <span class="grow">
              <span class="ct">{t(causes[c.cause]?.[0] ?? 'Unknown cause')}{c.subject ? ` · ${c.subject}` : ''}</span>
              <span class="muted small">{names.get(c.instanceId) ?? c.instanceId} · {relativeTime(c.atMs)}</span>
            </span>
            {#if names.has(c.instanceId)}<button class="ghost sm" onclick={() => openInstance(c.instanceId)}>{t('Open')}</button>{/if}
          </li>
        {/each}
      </ul>
    </section>
  {/if}
{/if}

<style>
  .empty { display: flex; align-items: center; gap: 18px; padding: 26px; }
  .et { font-weight: 600; font-size: 16px; margin-bottom: 4px; }
  h2 { display: flex; align-items: center; gap: 9px; margin: 0; font-size: 15px; font-weight: 700; color: var(--text); }

  .hero { position: relative; display: flex; flex-wrap: wrap; align-items: flex-end; justify-content: space-between; gap: 20px; min-height: 300px; padding: 24px 28px; overflow: hidden; border-radius: 6px; background: #14151a; color: #fff; }
  .hero > img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .shade { position: absolute; inset: 0; background: linear-gradient(to top, rgba(8, 9, 12, 0.96), rgba(8, 9, 12, 0.35)); }
  .total { position: relative; display: grid; justify-items: start; gap: 4px; min-width: 0; }
  .kicker { padding: 3px 9px; font-size: 12px; font-weight: 700; background: rgba(8, 9, 12, 0.7); border-radius: 3px; }
  .hbig { font-size: clamp(52px, 8vw, 92px); font-weight: 800; letter-spacing: -0.03em; line-height: 1; }
  .fav { padding: 0; font-size: 14px; text-align: left; color: rgba(255, 255, 255, 0.86); background: transparent; }
  .fav:hover:not(:disabled) { background: transparent; text-decoration: underline; }
  .facts { position: relative; display: flex; flex-wrap: wrap; gap: 6px; margin: 0; }
  .facts > div { display: grid; align-content: start; gap: 2px; min-width: 108px; padding: 10px 14px; background: rgba(8, 9, 12, 0.72); border-radius: 4px; }
  dt { font-size: 12px; color: rgba(255, 255, 255, 0.72); }
  dd { margin: 0; font-size: 22px; font-weight: 800; }
  .trend { font-size: 12px; font-weight: 600; color: rgba(255, 255, 255, 0.72); }
  .trend.up { color: #6fe06a; }
  .trend.down { color: #ff7b80; }

  .ranking { display: grid; grid-template-columns: minmax(0, 1fr); gap: 8px; }
  .ranking h2 { margin-bottom: 2px; }
  .rank { display: flex; align-items: center; gap: 14px; width: 100%; padding: 12px 16px 12px 12px; text-align: left; background: var(--surface); }
  .rank:hover:not(:disabled) { background: var(--surface-2); }
  .rank:active:not(:disabled) { transform: none; }
  .pos { width: 34px; flex: none; text-align: center; font-size: 24px; font-weight: 800; color: var(--faint); }
  .first .pos { color: var(--inv-bg); }
  .thumb { position: relative; width: 56px; height: 56px; flex: none; overflow: hidden; border-radius: 4px; }
  .mid { display: grid; flex: 1; min-width: 0; gap: 6px; }
  .line1 { display: flex; align-items: baseline; justify-content: space-between; gap: 12px; }
  .nm { font-size: 16px; font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .hrs { flex: none; font-size: 18px; font-weight: 800; }
  .track { display: block; height: 22px; overflow: hidden; background: var(--bg); border-radius: 3px; }
  .fill { position: relative; display: block; width: var(--w); height: 100%; overflow: hidden; border-radius: 3px; transform-origin: left; transform: scaleX(0); transition: transform 700ms var(--spring) 120ms; }
  .track:global(.seen) .fill { transform: none; }
  .line2 { display: flex; flex-wrap: wrap; gap: 2px 16px; font-size: 12.5px; color: var(--muted); }
  .warn { color: #e5a03d; }

  .duo { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 10px; }
  .duo .panel { display: flex; flex-direction: column; min-width: 0; }
  .phead { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-bottom: 14px; flex-wrap: wrap; }
  .bars { display: grid; grid-template-columns: repeat(30, minmax(0, 1fr)); flex: 1; gap: 3px; min-height: 150px; }
  .bcol { display: flex; align-items: flex-end; }
  .bfill { width: 100%; height: var(--h); background: var(--muted); -webkit-mask: repeating-linear-gradient(to top, #000 0 8px, transparent 8px 10px); mask: repeating-linear-gradient(to top, #000 0 8px, transparent 8px 10px); transform-origin: bottom; transform: scaleY(0); transition: transform 700ms var(--spring) calc(var(--i) * 18ms); }
  .bfill.none { height: 8px; background: var(--surface-2); }
  .bars:global(.seen) .bfill { transform: none; }
  .bfill.top { background: var(--inv-bg); }
  .bcol:hover .bfill { background: var(--text); }
  .axis { display: flex; justify-content: space-between; margin-top: 8px; }
  .week { display: grid; grid-template-columns: auto repeat(24, minmax(0, 1fr)); gap: 3px; align-items: center; }
  .dname { padding-right: 6px; font-size: 11px; color: var(--muted); text-transform: capitalize; }
  .cell { aspect-ratio: 1; border-radius: 1px; background: var(--surface-2); }
  .cell.l1 { background: color-mix(in srgb, var(--inv-bg) 35%, var(--surface-2)); }
  .cell.l2 { background: color-mix(in srgb, var(--inv-bg) 58%, var(--surface-2)); }
  .cell.l3 { background: color-mix(in srgb, var(--inv-bg) 80%, var(--surface-2)); }
  .cell.l4 { background: var(--inv-bg); }
  .hname { grid-column: span 6; font-size: 11px; color: var(--muted); }

  .legend { display: flex; flex-wrap: wrap; gap: 8px 18px; margin-top: 12px; font-size: 13px; }
  .legend > span { display: inline-flex; align-items: center; gap: 7px; }
  .sw { width: 10px; height: 10px; border-radius: 2px; flex: none; }
  .crashes { list-style: none; margin: 0; padding: 0; display: grid; }
  .crashes li { display: flex; align-items: center; gap: 12px; padding: 10px 0; border-top: 1px solid var(--line); }
  .crashes li:first-child { border-top: 0; padding-top: 0; }
  .crashes .grow { display: grid; gap: 2px; min-width: 0; }
  .ct { font-weight: 500; }
  .cdot { width: 8px; height: 8px; flex: none; border-radius: 2px; background: #e5484d; }
  .sm { padding: 5px 12px; font-size: 13px; }
  @media (max-width: 1100px) { .duo { grid-template-columns: minmax(0, 1fr); } }
  @media (max-width: 700px) { .pos { display: none; } }
</style>
