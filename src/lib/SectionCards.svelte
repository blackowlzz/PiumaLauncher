<script lang="ts" module>
  import type { ComponentProps } from 'svelte'
  import NavIcon from './NavIcon.svelte'

  export type SectionCard = {
    id: string
    icon: ComponentProps<typeof NavIcon>['name']
    title: string
    sub: string
    tag?: string
    danger?: boolean
  }
</script>

<script lang="ts">
  import Icon from './Icon.svelte'

  let { cards, onselect }: { cards: SectionCard[]; onselect: (id: string) => void } = $props()
</script>

<div class="rows">
  {#each cards as c (c.id)}
    <button class="srow" class:danger={c.danger} onclick={() => onselect(c.id)}>
      <span class="si"><NavIcon name={c.icon} size={20} bare /></span>
      <span class="txt">
        <span class="st">{c.title}{#if c.tag}<span class="tag">{c.tag}</span>{/if}</span>
        <span class="ss">{c.sub}</span>
      </span>
      <span class="go"><Icon name="chevron" size={15} /></span>
    </button>
  {/each}
</div>

<style>
  .rows { display: grid; gap: 1px; max-width: 820px; border-radius: 6px; overflow: hidden; border: 1px solid transparent; background: var(--line); }
  .srow { display: flex; align-items: center; gap: 14px; padding: 12px 16px; text-align: left; border: 0; border-radius: 0; background: var(--surface); }
  .srow:hover:not(:disabled) { background: var(--surface-2); }
  .srow:active:not(:disabled) { transform: none; }
  .srow:focus-visible { outline-offset: -2px; }
  .si { display: grid; place-items: center; width: 34px; height: 34px; flex: none; border-radius: 5px; background: var(--surface-2); }
  .srow:hover .si { background: var(--surface); }
  .txt { display: grid; gap: 1px; flex: 1; min-width: 0; }
  .st { display: flex; align-items: center; flex-wrap: wrap; gap: 8px; font-weight: 600; }
  .st .tag { font-size: 11px; font-weight: 500; color: var(--inv-text); background: var(--inv-bg); border-color: var(--inv-bg); }
  .ss { font-size: 13px; line-height: 1.45; color: var(--muted); }
  .go { flex: none; display: inline-grid; color: var(--faint); transition: transform var(--ease), color var(--ease); }
  .srow:hover .go { color: var(--text); transform: translateX(3px); }
  .srow.danger .si { color: #e5484d; }
</style>
