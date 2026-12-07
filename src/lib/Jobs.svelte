<script lang="ts">
  import Icon from './Icon.svelte'
  import { t } from './i18n.svelte'
  import { cancelJob, jobPercent, jobStatus, visibleJobs } from './store.svelte'

  let open = $state(false)
  let root: HTMLElement | undefined = $state()
  const jobs = $derived(visibleJobs())

  const onWindowClick = (e: MouseEvent) => {
    if (open && root && !root.contains(e.target as Node)) open = false
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={(e) => e.key === 'Escape' && (open = false)} />

<div class="wrap" bind:this={root}>
  <button class="ghost trigger" onclick={() => (open = !open)} aria-haspopup="dialog" aria-expanded={open}>
    {t('{n} in progress', { n: jobs.length })}
    <span class="chev" class:up={open}><Icon name="chevron" size={12} /></span>
  </button>
  {#if open}
    <div class="menu" role="dialog" aria-label={t('{n} in progress', { n: jobs.length })}>
      {#each jobs as job, n (job.id)}
        {@const percent = jobPercent(job)}
        <div class="job" style:--n={n}>
          <div class="txt">
            <span class="n">{job.label}</span>
            <span class="muted small">{job.cancelling ? t('Cancelling…') : jobStatus(job)}</span>
            <div class="line" class:indeterminate={percent === null}><div style:width={percent !== null ? `${percent}%` : undefined}></div></div>
          </div>
          {#if job.cancellable}
            <button class="ghost x" onclick={() => cancelJob(job.id)} disabled={job.cancelling} aria-label={t('Cancel')} title={t('Cancel')}><Icon name="x" size={14} /></button>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .wrap { position: relative; flex: none; }
  .trigger { display: flex; align-items: center; gap: 6px; padding: 6px 12px; font-size: 13px; animation: swapin 260ms var(--spring) backwards; }
  .chev { display: inline-grid; color: var(--muted); transform: rotate(-90deg); transition: transform 250ms var(--spring); }
  .chev.up { transform: rotate(90deg); }
  .menu { position: absolute; left: 0; bottom: calc(100% + 18px); z-index: 30; width: 320px; max-height: 60vh; overflow-y: auto; padding: 6px; display: grid; gap: 2px; background: var(--surface); border: 1px solid var(--line-strong); border-radius: 20px; box-shadow: 0 20px 60px rgba(0, 0, 0, 0.5); animation: pop 220ms var(--spring) both; transform-origin: bottom left; }
  .job { display: flex; align-items: center; gap: 10px; padding: 10px 8px 10px 12px; border-radius: 12px; animation: item 260ms var(--spring) both; animation-delay: calc(var(--n, 0) * 30ms); }
  .job + .job { border-top: 1px solid var(--line); border-radius: 0; }
  .txt { display: grid; gap: 4px; flex: 1; min-width: 0; }
  .n { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .small { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .line { margin-top: 2px; }
  .x { display: grid; place-items: center; padding: 6px; flex: none; }
  @keyframes pop { from { opacity: 0; transform: translateY(8px) scale(0.96); } }
  @keyframes item { from { opacity: 0; transform: translateY(6px); } }
</style>
