<script lang="ts" generics="T extends string | number | null">
  import Icon from './Icon.svelte'
  import { portal } from './actions'

  type Opt = { value: T; label: string; hint?: string }
  let { value = $bindable(), options, label = '', disabled = false, onchange, width = '100%' }: {
    value: T
    options: Opt[]
    label?: string
    disabled?: boolean
    onchange?: (v: T) => void
    width?: string
  } = $props()

  let open = $state(false)
  let up = $state(false)
  let place = $state('')
  let active = $state(0)
  let root: HTMLElement | undefined = $state()
  let list: HTMLElement | undefined = $state()
  const current = $derived(options.find((o) => o.value === value))

  const reveal = () => queueMicrotask(() => list?.querySelector<HTMLElement>('[data-active="true"]')?.scrollIntoView({ block: 'nearest' }))

  function show() {
    if (disabled || !root) return
    const r = root.getBoundingClientRect()
    const need = Math.min(300, options.length * 42 + 16)
    const below = innerHeight - r.bottom - 16
    const above = r.top - 16
    up = below < need && above > below
    const vertical = up ? `bottom:${innerHeight - r.top + 6}px` : `top:${r.bottom + 6}px`
    place = `${vertical};left:${r.left}px;min-width:${r.width}px;max-height:${Math.max(96, Math.min(300, up ? above : below))}px`
    active = Math.max(0, options.findIndex((o) => o.value === value))
    open = true
    reveal()
  }

  function floating(node: HTMLElement) {
    const moved = portal(node)
    const over = node.getBoundingClientRect().right - (innerWidth - 8)
    if (over > 0) node.style.left = `${Math.max(8, parseFloat(node.style.left) - over)}px`
    const hold = (e: WheelEvent) => {
      const atTop = e.deltaY < 0 && node.scrollTop <= 0
      const atEnd = e.deltaY > 0 && node.scrollTop + node.clientHeight >= node.scrollHeight - 1
      if (atTop || atEnd) e.preventDefault()
    }
    const follow = (e: Event) => {
      if (!node.contains(e.target as Node)) open = false
    }
    node.addEventListener('wheel', hold, { passive: false })
    addEventListener('scroll', follow, true)
    addEventListener('resize', follow)
    return {
      destroy() {
        removeEventListener('scroll', follow, true)
        removeEventListener('resize', follow)
        moved.destroy()
      },
    }
  }

  function choose(i: number) {
    const o = options[i]
    if (!o) return
    value = o.value
    open = false
    onchange?.(o.value)
    root?.querySelector<HTMLElement>('.trigger')?.focus()
  }

  function onKey(e: KeyboardEvent) {
    if (!open) {
      if (['ArrowDown', 'ArrowUp', 'Enter', ' '].includes(e.key)) {
        e.preventDefault()
        show()
      }
      return
    }
    const n = options.length
    if (e.key === 'Escape') {
      e.stopPropagation()
      open = false
    } else if (e.key === 'ArrowDown') {
      e.preventDefault()
      active = (active + 1) % n
      reveal()
    } else if (e.key === 'ArrowUp') {
      e.preventDefault()
      active = (active - 1 + n) % n
      reveal()
    } else if (e.key === 'Home' || e.key === 'End') {
      e.preventDefault()
      active = e.key === 'Home' ? 0 : n - 1
      reveal()
    } else if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault()
      choose(active)
    } else if (e.key === 'Tab') {
      open = false
    }
  }
</script>

<svelte:window onpointerdown={(e) => open && root && !root.contains(e.target as Node) && !list?.contains(e.target as Node) && (open = false)} />

<div class="sel" bind:this={root} style:width>
  <button type="button" class="trigger" {disabled} aria-haspopup="listbox" aria-expanded={open} aria-label={label || undefined} onclick={() => (open ? (open = false) : show())} onkeydown={onKey}>
    <span class="cur">{current?.label ?? ''}</span>
    <span class="chev" class:open><Icon name="chevron" size={14} /></span>
  </button>

  {#if open}
    <ul class="menu" class:up role="listbox" bind:this={list} style={place} aria-label={label || undefined} use:floating>
      {#each options as o, i}
        <li role="option" aria-selected={o.value === value} data-active={i === active}>
          <button type="button" tabindex="-1" class="opt" class:on={i === active} onpointerenter={() => (active = i)} onclick={() => choose(i)}>
            <span class="ol">{o.label}{#if o.hint}<span class="oh">{o.hint}</span>{/if}</span>
            {#if o.value === value}<span class="tick"><Icon name="check" size={15} /></span>{/if}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .sel { position: relative; display: inline-block; max-width: 100%; }
  .trigger { display: flex; align-items: center; justify-content: space-between; gap: 12px; width: 100%; padding: 10px 14px 10px 18px; text-align: left; background: var(--surface); border-color: var(--line); color: var(--text); }
  .trigger:hover:not(:disabled) { background: var(--surface-2); border-color: var(--line-strong); }
  .cur { min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .chev { display: inline-grid; flex: none; color: var(--muted); transform: rotate(90deg); transition: transform 220ms var(--spring); }
  .chev.open { transform: rotate(-90deg); }
  .menu { position: fixed; z-index: 320; width: max-content; max-width: min(420px, 90vw); overflow-y: auto; overscroll-behavior: contain; margin: 0; padding: 6px; list-style: none; background: var(--surface); border: 1px solid var(--line-strong); border-radius: 6px; box-shadow: 0 20px 60px rgba(0, 0, 0, 0.5); animation: pop 180ms var(--spring) both; transform-origin: top left; }
  .menu.up { transform-origin: bottom left; }
  .opt { display: flex; align-items: center; justify-content: space-between; gap: 14px; width: 100%; border-color: transparent; border-radius: 5px; padding: 9px 12px; text-align: left; color: var(--text); }
  .opt.on { background: var(--surface-2); border-color: transparent; }
  .opt:hover:not(:disabled) { background: var(--surface-2); border-color: transparent; }
  .ol { display: grid; gap: 1px; min-width: 0; }
  .oh { font-size: 12px; color: var(--muted); }
  .tick { display: inline-grid; flex: none; }
  @keyframes pop { from { opacity: 0; transform: translateY(-6px) scale(0.97); } }
  .menu.up { animation-name: popUp; }
  @keyframes popUp { from { opacity: 0; transform: translateY(6px) scale(0.97); } }
</style>
