<script lang="ts">
  // The solve that is running: what for, how far it is, how long it still takes.
  import { fmtDuration, pct } from './poker';
  import { solver, stop } from './solver.svelte';

  let { text }: { text: string } = $props();

  const s = $derived(solver.status);
  const done = $derived(s?.progress ?? 0);
  // In steps of 5 seconds, so that it counts down calmly.
  const left = $derived(s?.etaMs == null ? null : Math.ceil(s.etaMs / 5000) * 5000);
</script>

{#if s?.state === 'running'}
  <div class="solving">
    <div class="line">
      <span class="text">{s.note || text}</span>
      <span class="num muted">{pct(done, 0)}{#if left !== null}&nbsp;· about {fmtDuration(left)} left{/if}</span>
      <button onclick={stop}>Stop</button>
    </div>
    <div class="track"><div style="width:{done * 100}%"></div></div>
  </div>
{/if}

<style>
  .solving { display: flex; flex-direction: column; gap: 5px; font-size: 12px; }
  .line { display: flex; align-items: center; gap: 10px; }
  .text { flex: 1; }
  button { font-size: 11.5px; padding: 2px 9px; }
  .track { height: 5px; border-radius: 3px; background: #16161b; overflow: hidden; }
  .track div { height: 100%; background: var(--teal); transition: width 0.3s; }
</style>
