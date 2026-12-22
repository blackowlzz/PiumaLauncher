<script lang="ts">
  import Cover from './Cover.svelte'
  import Icon from './Icon.svelte'
  import { t } from './i18n.svelte'
  import { loaderNames } from './meta'
  import { app, selectedInstance } from './store.svelte'

  let open = $state(false)
  let root: HTMLElement | undefined = $state()
  const current = $derived(selectedInstance())

  function choose(id: string) {
    app.selectedId = id
    open = false
  }
  function dropdown(node: HTMLElement) {
    const anchor = root!.getBoundingClientRect()
    const below = innerHeight - anchor.bottom - 14
    const above = anchor.top - 60
    const up = below < 240 && above > below
    node.classList.toggle('up', up)
    node.style.maxHeight = `${Math.max(120, Math.min(320, up ? above : below))}px`
    const hold = (e: WheelEvent) => {
      const atTop = e.deltaY < 0 && node.scrollTop <= 0
      const atEnd = e.deltaY > 0 && node.scrollTop + node.clientHeight >= node.scrollHeight - 1
      if (atTop || atEnd) e.preventDefault()
    }
    node.addEventListener('wheel', hold, { passive: false })
    return { destroy: () => node.removeEventListener('wheel', hold) }
  }
  const onWindowClick = (e: MouseEvent) => {
    if (open && root && !root.contains(e.target as Node)) open = false
  }
</script>

<svelte:window onclick={onWindowClick} onkeydown={(e) => e.key === 'Escape' && (open = false)} />

<div class="picker" bind:this={root}>
  <button class="toggle" onclick={() => (open = !open)} aria-haspopup="listbox" aria-expanded={open}>
    <Icon name="layout" size={17} />{t('Change instance')}<span class="chev" class:up={open}><Icon name="chevron" size={14} /></span>
  </button>
  {#if open}
    <ul class="choices" role="listbox" aria-label={t('Instances')} use:dropdown>
      {#each app.instances as i (i.id)}
        <li role="option" aria-selected={i.id === current?.id}>
          <button class="choice" class:chosen={i.id === current?.id} onclick={() => choose(i.id)}>
            <span class="pic"><Cover inst={i} /></span>
            <span class="txt"><span class="n">{i.name}</span><span class="v">{loaderNames[i.loader]} {i.mcVersion}</span></span>
            {#if i.id === current?.id}<Icon name="check" size={15} />{/if}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .picker { position: relative; display: flex; }
  .toggle { display: inline-flex; align-items: center; gap: 9px; height: 56px; padding: 0 18px; font-size: 14px; font-weight: 700; background: rgba(8, 9, 12, 0.72); color: #fff; }
  .toggle:hover:not(:disabled) { background: rgba(8, 9, 12, 0.95); }
  .chev { display: inline-grid; transform: rotate(90deg); }
  .chev.up { transform: rotate(-90deg); }
  .choices { position: absolute; top: calc(100% + 6px); left: 0; z-index: 30; width: 300px; overflow: auto; overscroll-behavior: contain; margin: 0; padding: 6px; list-style: none; background: var(--surface); color: var(--text); border: 1px solid var(--line-strong); border-radius: 6px; box-shadow: 0 20px 60px rgba(0, 0, 0, 0.5); animation: pop 180ms ease both; }
  .choices:global(.up) { top: auto; bottom: calc(100% + 6px); }
  .choice { display: flex; align-items: center; gap: 10px; width: 100%; padding: 6px 8px; text-align: left; }
  .choice:hover:not(:disabled), .choice.chosen { background: var(--surface-2); }
  .pic { position: relative; width: 36px; height: 36px; flex: none; overflow: hidden; border-radius: 4px; }
  .txt { display: grid; flex: 1; min-width: 0; }
  .n { font-size: 13.5px; font-weight: 700; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .v { font-size: 12px; color: var(--muted); }
  @keyframes pop { from { opacity: 0; transform: translateY(-6px); } }
</style>
