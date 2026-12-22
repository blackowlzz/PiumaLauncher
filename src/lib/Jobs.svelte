<script lang="ts">
  import Icon from './Icon.svelte'
  import { stageText, t } from './i18n.svelte'
  import { app, cancelJob, jobPercent, jobStatus, stop, visibleJobs, type Job } from './store.svelte'

  type Entry = { id: string; label: string; status: string; percent: number | null; busy: boolean; job?: Job; game?: string }

  let open = $state(false)
  let root: HTMLElement | undefined = $state()

  const entries = $derived.by(() => {
    const jobs = visibleJobs()
    const covered = new Set(jobs.flatMap((j) => [...j.instances, j.id.replace(/^instance:/, '')]))
    const list: Entry[] = jobs.map((j) => ({ id: j.id, label: j.label, status: j.cancelling ? t('Cancelling…') : jobStatus(j), percent: jobPercent(j), busy: true, job: j }))
    for (const [id, g] of Object.entries(app.games)) {
      if (covered.has(id) || (g.state !== 'preparing' && g.state !== 'running')) continue
      const name = app.instances.find((i) => i.id === id)?.name
      if (!name) continue
      const preparing = g.state === 'preparing'
      list.push({
        id,
        label: name,
        status: preparing ? (g.stage ? stageText(g.stage) : t('Preparing…')) : t('Running'),
        percent: preparing && g.total > 0 ? Math.round((g.done / g.total) * 100) : null,
        busy: preparing,
        game: id,
      })
    }
    return list
  })
  const first = $derived(entries[0])

  const onWindowClick = (e: MouseEvent) => {
    if (open && root && !root.contains(e.target as Node)) open = false
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={(e) => e.key === 'Escape' && (open = false)} />

{#if first}
  <div class="wrap" bind:this={root}>
    <button class="trigger" onclick={() => (open = !open)} aria-haspopup="dialog" aria-expanded={open}>
      {#if !first.busy}<span class="dot"></span>{/if}
      <span class="lab">{first.label}</span>
      <span class="st" aria-live="polite">{first.percent !== null ? `${first.percent}%` : first.status}</span>
      {#if entries.length > 1}<span class="more">+{entries.length - 1}</span>{/if}
      {#if first.busy}
        <span class="line" class:indeterminate={first.percent === null}><span style:width={first.percent !== null ? `${first.percent}%` : undefined}></span></span>
      {/if}
    </button>
    {#if open}
      <div class="menu" role="dialog" aria-label={t('{n} in progress', { n: entries.length })}>
        {#each entries as e (e.id)}
          <div class="job">
            <div class="txt">
              <span class="n">{e.label}</span>
              <span class="muted small">{e.status}{e.percent !== null ? ` · ${e.percent}%` : ''}</span>
              {#if e.busy}<div class="line" class:indeterminate={e.percent === null}><div style:width={e.percent !== null ? `${e.percent}%` : undefined}></div></div>{/if}
            </div>
            {#if e.job?.cancellable}
              <button class="ghost x" onclick={() => cancelJob(e.id)} disabled={e.job.cancelling} aria-label={t('Cancel')} title={t('Cancel')}><Icon name="x" size={14} /></button>
            {:else if e.game && !e.busy}
              <button onclick={() => e.game && stop(e.game)}>{t('Stop')}</button>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .wrap { position: relative; flex: none; }
  .trigger { display: flex; align-items: center; gap: 8px; height: 30px; max-width: 260px; padding: 0 10px; font-size: 12.5px; animation: swapin 220ms ease backwards; }
  .lab { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
  .st { flex: none; max-width: 110px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--muted); }
  .more { flex: none; color: var(--muted); }
  .dot { flex: none; width: 6px; height: 6px; border-radius: 50%; background: var(--text); animation: pulse 1.4s infinite; }
  @keyframes pulse { 50% { opacity: 0.25; } }
  .trigger > .line { position: absolute; left: 0; right: 0; bottom: 0; border-radius: 0; }
  .trigger > .line > span { display: block; height: 100%; background: var(--text); transition: width 200ms; }
  .trigger > .line.indeterminate > span { width: 30%; animation: slide 1.1s infinite ease-in-out; }
  .menu { position: absolute; right: 0; top: calc(100% + 8px); z-index: 30; width: 320px; max-height: 60vh; overflow-y: auto; padding: 6px; display: grid; gap: 2px; background: var(--surface); border: 1px solid var(--line-strong); border-radius: 6px; box-shadow: 0 16px 40px rgba(0, 0, 0, var(--shade)); animation: pop 160ms ease both; }
  .job { display: flex; align-items: center; gap: 10px; padding: 10px; }
  .job + .job { border-top: 1px solid var(--line); }
  .txt { display: grid; gap: 4px; flex: 1; min-width: 0; }
  .n { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .small { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .x { display: grid; place-items: center; padding: 6px; flex: none; }
  @media (max-width: 1000px) { .trigger > .lab { display: none; } }
  @keyframes pop { from { opacity: 0; transform: translateY(-4px); } }
</style>
