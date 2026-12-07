<script lang="ts">
  import { slide } from 'svelte/transition'
  import Icon from './Icon.svelte'
  import { t } from './i18n.svelte'
  import { app, cancelJob, javaJob, jobPercent, jobStatus, updateRuntime, type Job } from './store.svelte'

  const list = $derived(app.javaUpdates)
  const playing = $derived(Object.values(app.games).some((g) => g.state === 'running' || g.state === 'preparing'))
  const active = $derived(list.map((u) => javaJob(u.id)).filter((j): j is Job => !!j))
  const busy = $derived(active.length > 0)
  const cancelling = $derived(busy && active.every((j) => j.cancelling))
  const percent = $derived.by(() => {
    const all = active.map(jobPercent)
    if (!all.length || all.some((p) => p === null)) return null
    return Math.round((all as number[]).reduce((a, b) => a + b, 0) / all.length)
  })
  const status = $derived(
    cancelling
      ? t('Cancelling…')
      : active.length === 1
        ? `${active[0].label} · ${jobStatus(active[0])}`
        : `${t('{n} in progress', { n: active.length })}${percent !== null ? ` · ${percent}%` : ''}`,
  )

  const updateAll = () => Promise.all(list.filter((u) => !javaJob(u.id)).map(updateRuntime))
  const cancelAll = () => active.forEach((j) => cancelJob(j.id))
</script>

{#if list.length && !app.javaUpdatesDismissed}
  <div class="banner" role="status" transition:slide={{ duration: 320 }}>
    {#if busy}<div class="line bar" class:indeterminate={percent === null}><div style:width={percent !== null ? `${percent}%` : undefined}></div></div>{/if}
    <span class="ic"><Icon name="cpu" size={18} /></span>
    <div class="txt" aria-live="polite">
      <strong>{t('New Java version available')}</strong>
      <span class="muted">
        {#if busy}
          {status}
        {:else if list.length === 1}
          {t('{name} is out, with better performance and security fixes.', { name: `${list[0].label} ${list[0].latest ?? list[0].major}` })}
        {:else}
          {t('{n} Java versions can be updated, with better performance and security fixes.', { n: list.length })}
        {/if}
      </span>
    </div>
    {#if busy}
      <button onclick={cancelAll} disabled={cancelling}>{t('Cancel')}</button>
    {:else}
      <button class="primary" onclick={updateAll} disabled={playing} title={playing ? t('Close the game before updating Java') : undefined}>{t('Update')}</button>
      <button class="ghost" onclick={() => (app.javaUpdatesDismissed = true)}>{t('Later')}</button>
    {/if}
  </div>
{/if}

<style>
  .banner { position: relative; display: flex; align-items: center; gap: 14px; padding: 10px 24px; border-bottom: 1px solid var(--line); background: var(--surface-2); flex: none; }
  .bar { position: absolute; left: 0; right: 0; bottom: -1px; border-radius: 0; }
  .ic { display: grid; place-items: center; width: 34px; height: 34px; border-radius: 50%; background: var(--inv-bg); color: var(--inv-text); flex: none; animation: spin-in 700ms var(--spring) 400ms both; }
  .txt { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 10px; flex: 1; min-width: 0; }
  @keyframes spin-in { from { transform: rotate(-90deg) scale(0.6); opacity: 0; } }
</style>
