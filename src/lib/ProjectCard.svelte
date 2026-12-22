<script lang="ts">
  import { thumb } from './img'
  import type { ProjectHit } from './api'
  import Placeholder from './Placeholder.svelte'
  import Icon from './Icon.svelte'
  import { locale, t } from './i18n.svelte'
  import { api } from './api'
  import { copyText, ctx, type MenuItem } from './contextmenu'
  import { notify, photoFor } from './store.svelte'
  import { categoryName } from './meta'

  let { hit, busy = false, disabled = false, installed = false, update = false, index, onInstall, onOpen }: {
    hit: ProjectHit
    busy?: boolean
    disabled?: boolean
    installed?: boolean
    update?: boolean
    index?: number
    onInstall: () => void
    onOpen?: () => void
  } = $props()

  const photo = $derived(hit.iconUrl ?? hit.bannerUrl ?? photoFor(hit.latestMc ?? undefined, hit.title))
  const fmt = (n: number) => new Intl.NumberFormat(locale(), { notation: 'compact' }).format(n)
  const tags = $derived(hit.categories.slice(0, 3))
  const link = $derived(`https://modrinth.com/project/${hit.slug}`)
  const menu = (): MenuItem[] => [
    ...(onOpen ? [{ label: t('Details'), icon: 'list' as const, onclick: onOpen }] : []),
    { label: t('Install'), icon: 'download', onclick: onInstall, disabled: busy || disabled },
    'sep',
    { label: t('Open on Modrinth'), icon: 'globe', onclick: () => void api.openUrl(link).catch(notify) },
    { label: t('Copy Modrinth link'), icon: 'copy', onclick: () => void copyText(link).then((ok) => ok && notify(t('Copied'))) },
  ]
</script>

<article class="card" use:ctx={menu} class:rise={index !== undefined} style:--d="{(index ?? 0) * 20}ms">
  {#if onOpen}<button class="open" onclick={onOpen} aria-label={t('Open {name}', { name: hit.title })}></button>{/if}

  <div class="media">
    {#if photo}
      <img class="photo" use:thumb={{ src: photo, w: 160 }} alt="" decoding="async" />
    {:else}
      <Placeholder />
    {/if}
  </div>

  <div class="body">
    <div class="title">{hit.title}</div>
    <p class="desc">{hit.description}</p>
    <div class="meta">
      <span class="dl"><Icon name="download" size={12} />{fmt(hit.downloads)}</span>
      {#if hit.latestMc}<span>{hit.latestMc}</span>{/if}
      <span class="cats">{tags.map(categoryName).join(' · ')}</span>
    </div>
  </div>

  <button class="act" class:primary={!installed || update} onclick={onInstall} {disabled}>
    {#if installed && !update && !busy}<Icon name="check" size={13} />{/if}{busy ? t('Installing…') : update ? t('Update') : installed ? t('Installed') : t('Install')}
  </button>
</article>

<style>
  .card { position: relative; contain: paint; display: grid; grid-template-columns: 56px minmax(0, 1fr); grid-template-rows: 1fr auto; gap: 8px 12px; height: 100%; padding: 12px; border-radius: 6px; border: 1px solid transparent; background: var(--surface); transition: border-color var(--ease), background var(--ease); }
  .card.rise { animation: rise 240ms ease backwards var(--d); }
  @keyframes rise { from { opacity: 0; } }
  .card:hover { border-color: var(--line-strong); }
  .media { position: relative; width: 56px; height: 56px; overflow: hidden; border-radius: 5px; background: var(--surface-2); }
  .photo { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .open { position: absolute; inset: 0; width: 100%; height: 100%; padding: 0; border: 0; border-radius: 0; background: transparent; cursor: pointer; }
  .open:hover:not(:disabled) { background: transparent; }
  .open:active:not(:disabled) { transform: none; }
  .open:focus-visible { outline: 2px solid var(--text); outline-offset: -3px; }
  .body { display: grid; align-content: start; gap: 3px; min-width: 0; pointer-events: none; }
  .title { font-size: 14.5px; font-weight: 650; letter-spacing: -0.015em; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .desc { font-size: 12.5px; line-height: 1.4; color: var(--muted); margin: 0; display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; min-height: 2.8em; }
  .meta { display: flex; align-items: center; gap: 10px; min-width: 0; margin-top: 2px; font-size: 12px; color: var(--muted); white-space: nowrap; }
  .dl { display: inline-flex; align-items: center; gap: 4px; }
  .cats { overflow: hidden; text-overflow: ellipsis; }
  .act { grid-column: 2; justify-self: start; display: inline-flex; align-items: center; gap: 6px; padding: 5px 16px; font-size: 13px; }
</style>
