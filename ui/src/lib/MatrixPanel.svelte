<script module lang="ts">
  export type GridTab = 'strategy' | 'ev' | 'equity' | 'ranges' | 'breakdown';
  let values = $state(false); // EVs in the grid of strategies: for all pages
</script>

<script lang="ts">
  import StrategyMatrix from './StrategyMatrix.svelte';
  import Term from './Term.svelte';
  import { help } from './help.svelte';
  import { actionColor, num, pct, relativeWeights } from './poker';
  import type { NodeResponse } from './types';

  interface Props {
    node: NodeResponse; // decision node
    filter: number | null;
    focus: number | null;
    pinned: number | null;
    tab?: GridTab;
    onHover: (cls: number | null) => void;
    onPin: (cls: number) => void;
  }
  let { node, filter, focus, pinned, tab = $bindable('strategy'), onHover, onPin }: Props = $props();

  let rangeSeat = $state<number | null>(null);

  const actions = $derived(node.actions ?? []);
  const matrix = $derived(node.matrix ?? []);
  // On a line that is hardly ever played there may be no EVs or equities. The tab comes back with them.
  const known = $derived(node.pending || matrix.some((c) => c.ev != null));
  const compared = $derived(node.pending || matrix.some((c) => c.equity != null));
  const open = $derived((tab === 'ev' && !known) || (tab === 'equity' && !compared) ? 'strategy' : tab);
  const HELP = { strategy: 'grid', ev: 'evGrid', equity: 'equityGrid', ranges: 'weight', breakdown: 'frequency' } as const;
  const liveSeats = $derived(node.players.filter((p) => !p.folded));
  const seat = $derived(rangeSeat !== null && liveSeats.some((p) => p.seat === rangeSeat) ? rangeSeat : (node.actor ?? 0));
  const names = $derived(matrix.map((c) => c.hand));
  const rel = $derived(relativeWeights(matrix.map((c) => (c.freqs ? c.weight : 0))));
  const rangeRel = $derived(relativeWeights(node.ranges[seat] ?? []));
</script>

<section class="panel" data-beside>
  <div class="tabs">
    <button class:on={open === 'strategy'} onclick={() => (tab = 'strategy')}>Strategy</button>
    <button class:on={open === 'ev'} disabled={!known} title={known ? undefined : 'The solve has no EVs here'} onclick={() => (tab = 'ev')}>EV</button>
    <button class:on={open === 'equity'} disabled={!compared} title={compared ? undefined : 'Somebody has no hands here'} onclick={() => (tab = 'equity')}>Equity</button>
    <button class:on={open === 'ranges'} onclick={() => (tab = 'ranges')}>Ranges</button>
    <button class:on={open === 'breakdown'} onclick={() => (tab = 'breakdown')}>Breakdown</button>
    <span class="spacer"></span>
    {#if open === 'strategy'}
      <label class="muted small"><input type="checkbox" bind:checked={values} disabled={!known} /> EV in the grid</label>
    {/if}
    {#if help.explain}
      <span class="muted small"><Term id={HELP[open]} side="right">How to read this</Term></span>
    {/if}
    <span class="muted num small"><Term id="iterations" side="right">it</Term> {node.iteration}</span>
  </div>

  <div class="body">
    {#if open === 'strategy' || open === 'ev' || open === 'equity'}
      <StrategyMatrix {matrix} {actions} mode={open} {values} unit={node.unit} {filter} {focus} {pinned} {onHover} {onPin} />
    {:else if open === 'ranges'}
      <div class="range-wrap">
        <div class="seat-pills">
          {#each liveSeats as p}
            <button class:on={p.seat === seat} onclick={() => (rangeSeat = p.seat)}>
              {p.position} <span class="muted num">{num(p.rangeCombos, 0)}</span>
            </button>
          {/each}
        </div>
        <div class="grid13">
          {#each node.ranges[seat] as w, i}
            <div class="rcell" title="{names[i]} {pct(w, 0)}">
              <div class="rfill" style="height:{rangeRel[i] * 100}%"></div>
              <span class="label">{names[i]}</span>
              {#if rangeRel[i] > 0}<span class="val num">{(w * 100).toFixed(0)}</span>{/if}
            </div>
          {/each}
        </div>
      </div>
    {:else}
      <div class="multiples" style="--n:{Math.min(actions.length, 3)}">
        {#each actions as a, ai}
          <div class="mult">
            <div class="mhead">
              <span class="dot" style="background:{actionColor(a)}"></span>
              <b>{a.label}</b>
              <span class="muted num">{pct(node.summary?.freqs[ai])}</span>
            </div>
            <div class="grid13 mini">
              {#each matrix as cell, i}
                {@const f = cell.freqs ? cell.freqs[ai] : 0}
                <button class="mcell" onmouseenter={() => onHover(i)} onclick={() => onPin(i)} title="{cell.hand} {pct(f)}">
                  <div class="mfill" style="background:{actionColor(a)};opacity:{rel[i] > 0 ? f * Math.max(rel[i], 0.15) : 0}"></div>
                </button>
              {/each}
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</section>

<style>
  .panel { display: flex; flex-direction: column; min-height: 0; height: 100%; background: var(--panel); border: 1px solid var(--border); border-radius: 6px; }
  .tabs { display: flex; flex-wrap: wrap; gap: 2px; padding: 5px 6px; border-bottom: 1px solid var(--border); align-items: center; }
  .tabs button { border: none; background: transparent; font-size: 12px; padding: 4px 10px; color: var(--muted); font-weight: 600; }
  .tabs button.on { background: var(--panel-3); color: var(--text); }
  .tabs label { display: flex; align-items: center; gap: 5px; cursor: pointer; }
  .tabs label input { margin: 0; }
  .spacer { flex: 1; }
  .small { font-size: 11px; padding-right: 6px; }
  .body { flex: 1; min-height: 0; padding: 6px; }

  .range-wrap { display: flex; flex-direction: column; gap: 6px; height: 100%; }
  .seat-pills { display: flex; gap: 4px; flex-wrap: wrap; }
  .seat-pills button { font-size: 11px; padding: 3px 9px; border-radius: 12px; }
  .seat-pills button.on { border-color: var(--teal); box-shadow: 0 0 0 1px var(--teal) inset; }
  .grid13 {
    flex: 1; min-height: 0; display: grid; gap: 1px; background: #0d0d0f;
    grid-template-columns: repeat(13, minmax(0, 1fr)); grid-template-rows: repeat(13, minmax(0, 1fr));
  }
  .rcell { position: relative; background: #1d1d22; overflow: hidden; }
  .rfill { position: absolute; left: 0; right: 0; bottom: 0; background: linear-gradient(#2ec4b6, #1d8f85); }
  .label { position: absolute; top: 2px; left: 4px; font-size: clamp(9px, 0.95vw, 13px); font-weight: 700; text-shadow: 0 1px 2px #000; }
  .val { position: absolute; bottom: 2px; right: 4px; font-size: clamp(7px, 0.72vw, 10.5px); text-shadow: 0 1px 2px #000; }

  .multiples { display: grid; grid-template-columns: repeat(var(--n), minmax(0, 1fr)); gap: 10px; height: 100%; overflow-y: auto; align-content: start; }
  .mult { display: flex; flex-direction: column; gap: 4px; }
  .mhead { display: flex; align-items: center; gap: 6px; font-size: 12px; }
  .dot { width: 9px; height: 9px; border-radius: 2px; }
  .mini { aspect-ratio: 1.15; flex: none; }
  .mcell { position: relative; padding: 0; border: none; border-radius: 0; background: #1d1d22; min-width: 0; min-height: 0; }
  .mcell:hover:not(:disabled) { background: #33333c; border: none; }
  .mfill { position: absolute; inset: 0; }
</style>
