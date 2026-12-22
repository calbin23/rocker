<script lang="ts">
  import type { Snippet } from 'svelte';
  import Term from './Term.svelte';
  import { actionColor, evText, num } from './poker';
  import type { NodeResponse } from './types';

  interface Props {
    node: NodeResponse; // decision node
    filter: number | null;
    onFilter: (index: number | null) => void;
    children?: Snippet; // something to do with this spot
  }
  let { node, filter, onFilter, children }: Props = $props();

  const actions = $derived(node.actions ?? []);
  const freqs = $derived(node.summary?.freqs ?? []);
  const total = $derived(node.summary?.combos ?? 0);
  // Aggressive actions first (all-in … fold), like the reference layout.
  const order = $derived(actions.map((_, i) => i).reverse());
</script>

<section class="panel">
  <div class="head">
    <span class="title">Actions</span>
    {@render children?.()}
    <span class="muted num">
      {node.actorPosition} · {num(total, 1)} <Term id="combos" side="above">combos</Term>
      {#if node.pending || node.summary?.ev != null}· <Term id="ev" side="above">EV</Term> {node.summary?.ev == null ? '…' : evText(node.summary.ev, node.unit)}{#if node.unit === 'prize'}{' in prize money'}{/if}{/if}
    </span>
  </div>
  <div class="cards">
    {#each order as i}
      {@const a = actions[i]}
      <button
        class="card"
        class:off={filter !== null && filter !== i}
        class:on={filter === i}
        style="--c:{actionColor(a)}"
        onclick={() => onFilter(filter === i ? null : i)}
        title="Highlight hands that {a.label.toLowerCase()}"
      >
        <span class="name">{a.label}</span>
        <span class="bottom">
          <span class="pct num">{((freqs[i] ?? 0) * 100).toFixed(1)}%</span>
          <span class="combos num">{num((freqs[i] ?? 0) * total, 2)}<br /><small>combos</small></span>
        </span>
      </button>
    {/each}
  </div>
  <div class="dist">
    {#each order as i}
      {#if (freqs[i] ?? 0) > 0.0005}<div style="flex-grow:{freqs[i]};background:{actionColor(actions[i])}"></div>{/if}
    {/each}
  </div>
</section>

<style>
  .panel { background: var(--panel); border: 1px solid var(--border); border-radius: 6px; padding: 6px 8px 8px; display: flex; flex-direction: column; gap: 6px; }
  .head { display: flex; flex-wrap: wrap; align-items: center; gap: 4px 8px; min-height: 22px; font-size: 11px; }
  .head .muted { margin-left: auto; }
  .title { font-weight: 700; font-size: 12px; background: var(--panel-3); padding: 2px 8px; border-radius: 4px; }
  .cards { display: grid; grid-auto-columns: minmax(0, 1fr); grid-auto-flow: column; gap: 4px; }
  .card {
    background: var(--c); border: 2px solid transparent; border-radius: 4px; padding: 6px 8px; height: 84px;
    display: flex; flex-direction: column; justify-content: space-between; text-align: left; color: #fff; min-width: 0;
  }
  .card:hover:not(:disabled) { background: var(--c); filter: brightness(1.1); border-color: transparent; }
  .card.on { border-color: #fff; }
  .card.off { opacity: 0.4; }
  .name { font-weight: 700; font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .bottom { display: flex; justify-content: space-between; align-items: flex-end; }
  .pct { font-size: 20px; font-weight: 700; }
  .combos { font-size: 11px; text-align: right; line-height: 1.1; }
  .combos small { opacity: 0.8; font-size: 9px; }
  .dist { display: flex; height: 6px; border-radius: 3px; overflow: hidden; background: #16161b; }
  .dist div { height: 100%; flex-basis: 0; }
</style>
