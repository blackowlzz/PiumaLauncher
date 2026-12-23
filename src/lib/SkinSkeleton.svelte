<script lang="ts">
  let { size = 400 }: { size?: number } = $props()

  const BLOCKS = [
    [-4, 4, 8, 8],
    [-4, 12.3, 8, 11.7],
    [-8, 12.3, 3.7, 11.7],
    [4.3, 12.3, 3.7, 11.7],
    [-4, 24.3, 3.85, 11.7],
    [0.15, 24.3, 3.85, 11.7],
  ]
</script>

<div class="fig" style:width="{size * 0.82}px" style:height="{size}px" aria-hidden="true">
  {#each BLOCKS as [x, y, w, h]}
    <span class="skel" style:left="{((16.4 + x) / 32.8) * 100}%" style:top="{(y / 40) * 100}%" style:width="{(w / 32.8) * 100}%" style:height="{(h / 40) * 100}%"></span>
  {/each}
</div>

<style>
  .fig { position: relative; }
  .fig span { position: absolute; }
</style>
