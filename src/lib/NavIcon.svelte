<script lang="ts">
  type NavIconName = 'home' | 'play' | 'grid' | 'compass' | 'user' | 'shirt' | 'chart' | 'bolt' | 'settings' | 'stack' | 'puzzle' | 'palette' | 'sun' | 'clock' | 'sync' | 'cup' | 'shield' | 'folder' | 'wrench' | 'trash' | 'sparkle' | 'gpu' | 'rocket' | 'memory' | 'window' | 'feather' | 'lock' | 'cloud' | 'route'
  let { name, active = false, dot = false, bare = false, size = 18 }: { name: NavIconName; active?: boolean; dot?: boolean; bare?: boolean; size?: number } = $props()
</script>

<span class="ni" class:active class:bare>
  <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
    {#if name === 'home'}
      <path d="M10.6 3.5a2.2 2.2 0 0 1 2.8 0l6.8 5.6c.5.4.8 1 .8 1.7V19a2 2 0 0 1-2 2h-3.5a1 1 0 0 1-1-1v-4.2a1.3 1.3 0 0 0-1.3-1.3h-2.4a1.3 1.3 0 0 0-1.3 1.3V20a1 1 0 0 1-1 1H5a2 2 0 0 1-2-2v-8.2c0-.7.3-1.3.8-1.7z" />
    {:else if name === 'play'}
      <path d="M6.5 5.2c0-1.6 1.7-2.5 3-1.7l10.2 6.8c1.2.8 1.2 2.6 0 3.4L9.5 20.5c-1.3.8-3-.1-3-1.7z" />
    {:else if name === 'grid'}
      <rect x="3" y="3" width="8" height="8" rx="2.6" /><rect x="13" y="3" width="8" height="8" rx="2.6" />
      <rect x="3" y="13" width="8" height="8" rx="2.6" /><rect x="13" y="13" width="8" height="8" rx="2.6" />
    {:else if name === 'compass'}
      <path fill-rule="evenodd" d="M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20zm3.6 5.2c.6-.2 1.2.4 1 1l-1.9 5.1a2.4 2.4 0 0 1-1.4 1.4l-5.1 1.9c-.6.2-1.2-.4-1-1l1.9-5.1a2.4 2.4 0 0 1 1.4-1.4z" />
    {:else if name === 'user'}
      <circle cx="12" cy="7.5" r="4.5" /><path d="M3.5 19.2C3.5 15.8 7.3 13.5 12 13.5s8.5 2.3 8.5 5.7a1.8 1.8 0 0 1-1.8 1.8H5.3a1.8 1.8 0 0 1-1.8-1.8z" />
    {:else if name === 'shirt'}
      <path d="M8.7 3.2a.8.8 0 0 1 1 .5 2.4 2.4 0 0 0 4.6 0 .8.8 0 0 1 1-.5l4.6 1.8c.8.3 1.2 1.2.9 2l-1.1 3a1.2 1.2 0 0 1-1.6.7l-1.1-.5V19a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2v-8.8l-1.1.5a1.2 1.2 0 0 1-1.6-.7l-1.1-3c-.3-.8.1-1.7.9-2z" />
    {:else if name === 'chart'}
      <rect x="3" y="12" width="5" height="9" rx="2" /><rect x="9.5" y="3" width="5" height="18" rx="2" /><rect x="16" y="8" width="5" height="13" rx="2" />
    {:else if name === 'bolt'}
      <path d="M13.4 2.4c.7-.8 2-.2 1.8.9l-.9 6.2h4.4c1 0 1.6 1.2.9 2l-9 10.1c-.7.8-2 .2-1.8-.9l.9-6.2H5.3c-1 0-1.6-1.2-.9-2z" />
    {:else if name === 'stack'}
      <path d="M11.1 2.7a2 2 0 0 1 1.8 0l7.4 3.7c.9.4.9 1.7 0 2.1l-7.4 3.7a2 2 0 0 1-1.8 0L3.7 8.5c-.9-.4-.9-1.7 0-2.1z" />
      <path d="M3.4 12.1c.3-.5.9-.7 1.4-.4l6.3 3.1a2 2 0 0 0 1.8 0l6.3-3.1c.5-.3 1.1-.1 1.4.4.3.5.1 1.2-.5 1.4l-6.4 3.2a3 3 0 0 1-2.6 0l-6.4-3.2c-.6-.2-.8-.9-.5-1.4z" />
      <path d="M3.4 16.4c.3-.5.9-.7 1.4-.4l6.3 3.1a2 2 0 0 0 1.8 0l6.3-3.1c.5-.3 1.1-.1 1.4.4.3.5.1 1.2-.5 1.4l-6.4 3.2a3 3 0 0 1-2.6 0l-6.4-3.2c-.6-.2-.8-.9-.5-1.4z" />
    {:else if name === 'puzzle'}
      <path transform="translate(-1.6 0.6)" d="M7 5h3a2.5 2.5 0 0 1 5 0h3a2 2 0 0 1 2 2v3a2.5 2.5 0 0 1 0 5v3a2 2 0 0 1-2 2h-3a2.5 2.5 0 0 0-5 0H7a2 2 0 0 1-2-2v-3a2.5 2.5 0 0 0 0-5V7a2 2 0 0 1 2-2z" />
    {:else if name === 'palette'}
      <path fill-rule="evenodd" d="M12 3a9 9 0 1 0 0 18c1.1 0 1.8-.8 1.8-1.7 0-.5-.2-.9-.5-1.2-.3-.3-.5-.7-.5-1.2 0-.9.8-1.7 1.7-1.7H16a5 5 0 0 0 5-5c0-4-4-7.2-9-7.2zM5.95 11.2a1.45 1.45 0 1 0 2.9 0 1.45 1.45 0 1 0-2.9 0zM8.450000000000001 7.2a1.45 1.45 0 1 0 2.9 0 1.45 1.45 0 1 0-2.9 0zM13.15 7.1a1.45 1.45 0 1 0 2.9 0 1.45 1.45 0 1 0-2.9 0z" />
    {:else if name === 'sun'}
      <circle cx="12" cy="12" r="4.6" />
      <path stroke="currentColor" stroke-width="2.3" stroke-linecap="round" d="M12 2.6v1.6M12 19.8v1.6M2.6 12h1.6M19.8 12h1.6M5.4 5.4l1.1 1.1M17.5 17.5l1.1 1.1M5.4 18.6l1.1-1.1M17.5 6.5l1.1-1.1" />
    {:else if name === 'clock'}
      <path fill-rule="evenodd" d="M2 12a10 10 0 1 0 20 0 10 10 0 1 0-20 0zM11 6.8a1 1 0 0 1 2 0v4.8l3.1 1.8a1 1 0 0 1-1 1.7l-3.6-2.1a1.1 1.1 0 0 1-.5-.9z" />
    {:else if name === 'sync'}
      <path fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" d="M19.4 11.2a7.5 7.5 0 0 0-13.1-4.4M4.6 12.8a7.5 7.5 0 0 0 13.1 4.4" /><path stroke="currentColor" stroke-width="1.4" stroke-linejoin="round" d="M5.2 3.6v4.6h4.6zM18.8 20.4v-4.6h-4.6z" />
    {:else if name === 'cup'}
      <path fill-rule="evenodd" d="M4 10.5A1.5 1.5 0 0 1 5.5 9h10a1.5 1.5 0 0 1 1.5 1.5v.5h1a3 3 0 0 1 0 6h-1.4a6 6 0 0 1-5.6 4h-1a6 6 0 0 1-6-6zM17 13v2h1a1 1 0 0 0 0-2z" /><path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" d="M8 2.8c-.9 1-.9 2.2 0 3.2M11.5 2.8c-.9 1-.9 2.2 0 3.2" />
    {:else if name === 'shield'}
      <path fill-rule="evenodd" d="M11.3 2.3a2 2 0 0 1 1.4 0l6.5 2.4c.8.3 1.3 1 1.3 1.9v4.9c0 4.6-3.1 8.5-7.6 10.1a2.6 2.6 0 0 1-1.8 0C6.6 20 3.5 16.1 3.5 11.5V6.6c0-.9.5-1.6 1.3-1.9zM12 8a2 2 0 0 0-1 3.7V14a1 1 0 0 0 2 0v-2.3A2 2 0 0 0 12 8z" />
    {:else if name === 'cloud'}
      <path d="M7.2 19.5a5 5 0 0 1-.7-9.95 6.5 6.5 0 0 1 12.45 1.2 4.4 4.4 0 0 1-.6 8.75z" />
    {:else if name === 'route'}
      <circle cx="6" cy="6" r="3" /><circle cx="18" cy="18" r="3" /><path fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" d="M9.5 6h5a3.5 3.5 0 0 1 0 7h-5a3.5 3.5 0 0 0 0 7h5" />
    {:else if name === 'lock'}
      <path fill-rule="evenodd" d="M7 9V7.5a5 5 0 0 1 10 0V9h.5A2.5 2.5 0 0 1 20 11.5v7a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 4 18.5v-7A2.5 2.5 0 0 1 6.5 9zm2.4 0h5.2V7.5a2.6 2.6 0 0 0-5.2 0zM12 13a1.6 1.6 0 0 0-1 2.85V17a1 1 0 0 0 2 0v-1.15A1.6 1.6 0 0 0 12 13z" />
    {:else if name === 'folder'}
      <path d="M3 6.5A2.5 2.5 0 0 1 5.5 4h3.6c.6 0 1.2.3 1.6.7L12 6h6.5A2.5 2.5 0 0 1 21 8.5v9a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 17.5z" />
    {:else if name === 'wrench'}
      <path fill-rule="evenodd" d="M14.8 3a5.6 5.6 0 0 0-5.4 7.2l-5.6 5.6a2.5 2.5 0 0 0 3.5 3.5l5.6-5.6A5.6 5.6 0 0 0 20.1 8c.1-.6-.6-.9-1-.5l-2.2 2.2a1.6 1.6 0 0 1-2.2 0l-.5-.5a1.6 1.6 0 0 1 0-2.2l2.2-2.2c.4-.4.1-1.1-.5-1zM4.55 18.3a1.05 1.05 0 1 0 2.1 0 1.05 1.05 0 1 0-2.1 0z" />
    {:else if name === 'trash'}
      <path d="M9.5 2.5h5a1.5 1.5 0 0 1 1.5 1.5v.5h3.8a1.1 1.1 0 0 1 0 2.2H4.2a1.1 1.1 0 0 1 0-2.2H8V4a1.5 1.5 0 0 1 1.5-1.5z" /><path d="M5.3 8.6h13.4l-.9 10.6a2 2 0 0 1-2 1.8H8.2a2 2 0 0 1-2-1.8z" />
    {:else if name === 'sparkle'}
      <path d="M10 3.6c.4 0 .7.3.8.6l1 3.4a4 4 0 0 0 2.7 2.7l3.4 1c.8.2.8 1.4 0 1.6l-3.4 1a4 4 0 0 0-2.7 2.7l-1 3.4c-.2.8-1.4.8-1.6 0l-1-3.4a4 4 0 0 0-2.7-2.7l-3.4-1c-.8-.2-.8-1.4 0-1.6l3.4-1a4 4 0 0 0 2.7-2.7l1-3.4c.1-.3.4-.6.8-.6z" /><path d="M18.6 1.8c.3 0 .5.2.6.4l.4 1.3c.1.4.4.7.8.8l1.3.4c.5.2.5.9 0 1.1l-1.3.4c-.4.1-.7.4-.8.8l-.4 1.3c-.2.5-.9.5-1.1 0l-.4-1.3c-.1-.4-.4-.7-.8-.8l-1.3-.4c-.5-.2-.5-.9 0-1.1l1.3-.4c.4-.1.7-.4.8-.8l.4-1.3c.1-.2.3-.4.5-.4z" />
    {:else if name === 'gpu'}
      <path fill-rule="evenodd" d="M2 6.6c0-.6.4-1.1 1-1.1h16.5A2.5 2.5 0 0 1 22 8v7.5a2.5 2.5 0 0 1-2.5 2.5H6.5v1.5a1 1 0 0 1-2 0V7.7H3a1 1 0 0 1-1-1.1zM10.6 11.75a3.6 3.6 0 1 0 7.2 0 3.6 3.6 0 1 0-7.2 0zM12.899999999999999 11.75a1.3 1.3 0 1 0 2.6 0 1.3 1.3 0 1 0-2.6 0zM8.2 9.5h1.6v4.5H8.2z" />
    {:else if name === 'rocket'}
      <g transform="rotate(45 12 12)">
        <path fill-rule="evenodd" d="M12 1.8c2.9 2.2 4.4 5.5 4.4 9.4v3.9a1 1 0 0 1-1 1H8.6a1 1 0 0 1-1-1v-3.9c0-3.9 1.5-7.2 4.4-9.4zM10 9a2 2 0 1 0 4 0 2 2 0 1 0-4 0z" />
        <path d="M7.2 11.6 5 13.9c-.4.4-.6.9-.6 1.4v2.6c0 .6.7.9 1.1.5l2.1-2.1zM16.8 11.6l2.2 2.3c.4.4.6.9.6 1.4v2.6c0 .6-.7.9-1.1.5l-2.1-2.1z" />
        <path d="M9.8 17.2h4.4l-.7 2.8c-.3 1.3-.9 2.1-1.5 2.1s-1.2-.8-1.5-2.1z" />
      </g>
    {:else if name === 'memory'}
      <path fill-rule="evenodd" d="M2.5 7.5A1.5 1.5 0 0 1 4 6h16a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 20 17H4a1.5 1.5 0 0 1-1.5-1.5zM5.5 9h3v5h-3zM10.5 9h3v5h-3zM15.5 9h3v5h-3z" /><rect x="5" y="18" width="2" height="3" rx=".7" /><rect x="9" y="18" width="2" height="3" rx=".7" /><rect x="13" y="18" width="2" height="3" rx=".7" /><rect x="17" y="18" width="2" height="3" rx=".7" />
    {:else if name === 'window'}
      <path fill-rule="evenodd" d="M3 6.5A2.5 2.5 0 0 1 5.5 4h13A2.5 2.5 0 0 1 21 6.5v11a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 17.5zM5.5 8.5v8.5c0 .3.2.5.5.5h12c.3 0 .5-.2.5-.5V8.5zM10.4 10.6c0-.6.6-.9 1.1-.6l3.3 2.1c.4.3.4.9 0 1.2l-3.3 2.1c-.5.3-1.1 0-1.1-.6z" />
    {:else if name === 'feather'}
      <path d="M20.5 3.5c-6 0-10.6 2.6-13 7l-1.3 2.4c-.2.4-.2.9 0 1.3L7.7 16H11l2.6-1.5c4.6-2.6 6.9-6.6 6.9-11z" /><path fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" d="M3.5 20.5 14 10" />
    {:else if name === 'settings'}
      <path fill-rule="evenodd" d="M9.70 3.19L9.80 1.85Q9.86 1.01 10.71 1.01L13.29 1.01Q14.14 1.01 14.20 1.85L14.30 3.19Q14.36 4.04 15.09 4.34L15.23 4.40Q15.96 4.71 16.60 4.15L17.62 3.27Q18.26 2.71 18.86 3.32L20.68 5.14Q21.29 5.74 20.73 6.38L19.85 7.40Q19.29 8.04 19.60 8.77L19.66 8.91Q19.96 9.64 20.81 9.70L22.15 9.80Q22.99 9.86 22.99 10.71L22.99 13.29Q22.99 14.14 22.15 14.20L20.81 14.30Q19.96 14.36 19.66 15.09L19.60 15.23Q19.29 15.96 19.85 16.60L20.73 17.62Q21.29 18.26 20.68 18.86L18.86 20.68Q18.26 21.29 17.62 20.73L16.60 19.85Q15.96 19.29 15.23 19.60L15.09 19.66Q14.36 19.96 14.30 20.81L14.20 22.15Q14.14 22.99 13.29 22.99L10.71 22.99Q9.86 22.99 9.80 22.15L9.70 20.81Q9.64 19.96 8.91 19.66L8.77 19.60Q8.04 19.29 7.40 19.85L6.38 20.73Q5.74 21.29 5.14 20.68L3.32 18.86Q2.71 18.26 3.27 17.62L4.15 16.60Q4.71 15.96 4.40 15.23L4.34 15.09Q4.04 14.36 3.19 14.30L1.85 14.20Q1.01 14.14 1.01 13.29L1.01 10.71Q1.01 9.86 1.85 9.80L3.19 9.70Q4.04 9.64 4.34 8.91L4.40 8.77Q4.71 8.04 4.15 7.40L3.27 6.38Q2.71 5.74 3.32 5.14L5.14 3.32Q5.74 2.71 6.38 3.27L7.40 4.15Q8.04 4.71 8.77 4.40L8.91 4.34Q9.64 4.04 9.70 3.19ZM12 8.7a3.3 3.3 0 1 0 0 6.6 3.3 3.3 0 0 0 0-6.6z" />
    {/if}
  </svg>
  {#if dot}<span class="dot"></span>{/if}
</span>

<style>
  .ni { position: relative; display: grid; place-items: center; width: 30px; height: 30px; flex: none; color: inherit; transition: transform 360ms var(--spring), filter 320ms ease; }
  .ni.bare { width: auto; height: auto; }
  .ni.active { filter: drop-shadow(0 0 6px rgba(var(--glow), 0.35)); transform: scale(1.08); }
  .dot { position: absolute; top: 2px; right: 1px; width: 8px; height: 8px; border-radius: 50%; background: var(--text); box-shadow: 0 0 0 2px var(--bg); animation: dotin 420ms var(--spring) both; }
  @keyframes dotin { from { transform: scale(0); } }
</style>
