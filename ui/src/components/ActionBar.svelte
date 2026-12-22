<!-- A thin bar with the shares of all options. -->
<script lang="ts">
  import { drawOrder } from '../lib/colors';
  import type { Offer } from '../lib/types';

  let { shares, options, colors }: { shares: number[]; options: Offer[]; colors: string[] } = $props();
  const used = $derived(drawOrder(options).filter((a) => shares[a] > 0.0005));
</script>

<span class="bar" aria-hidden="true">
  {#each used as a (a)}
    <span style:flex-grow={shares[a]} style:background={colors[a]}></span>
  {/each}
</span>

<style>
  .bar {
    display: flex;
    gap: 1px;
    height: 10px;
    overflow: hidden;
    border-radius: 3px;
  }

  .bar span {
    flex-basis: 0;
  }
</style>
