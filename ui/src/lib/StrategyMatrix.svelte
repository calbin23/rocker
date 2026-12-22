<script lang="ts">
  // The 169 starting hands: how each one is played, what it is worth, or how often it would win.
  import { actionColor, evText, relativeWeights } from './poker';
  import type { MatrixCell, NodeAction, Unit } from './types';

  interface Props {
    matrix: MatrixCell[]; // 169 cells, row-major, AA top-left
    actions: NodeAction[];
    unit: Unit;
    filter?: number | null; // isolate one action
    focus?: number | null; // hovered / selected cell
    pinned?: number | null;
    mode?: 'strategy' | 'ev' | 'equity';
    values?: boolean; // write the EVs into the grid of strategies as well
    onHover: (cls: number | null) => void;
    onPin: (cls: number) => void;
  }
  let { matrix, actions, unit, filter = null, focus = null, pinned = null, mode = 'strategy', values = false, onHover, onPin }: Props = $props();

  // Aggressive actions on the left, fold on the right (actions arrive fold-first).
  const order = $derived(actions.map((_, i) => i).reverse());
  // Height relative to the most-reached class, as on preflop; near-zero hands render empty.
  const rel = $derived(relativeWeights(matrix.map((c) => (c.freqs ? c.weight : 0))));
  // The scale of the EVs: the largest one of a hand that is really there. Equities go from 0 to 1 in any case.
  const highest = $derived(Math.max(1e-9, ...matrix.map((c, i) => (rel[i] > 0 ? Math.abs(c.ev ?? 0) : 0))));
  function heat(cell: MatrixCell): { fill: string; strong: boolean } | null {
    const x = mode === 'equity' ? cell.equity : cell.ev;
    if (mode === 'strategy' || x == null) return null;
    // Differences between small EVs matter as much as those between large ones.
    const t = mode === 'equity' ? x : Math.min(1, Math.sqrt(Math.abs(x) / highest));
    return {
      fill: `color-mix(in oklab, var(${x < 0 ? '--cold' : '--heat-high'}) ${(t * 100).toFixed(0)}%, var(--heat-low))`,
      strong: t > (x < 0 ? 0.9 : 0.62), // from here on dark letters are easier to read than light ones
    };
  }
  /** The small number of a hand. */
  function note(cell: MatrixCell): string {
    if (mode === 'equity') return cell.equity == null ? '' : (cell.equity * 100).toFixed(0);
    if (cell.ev == null || (mode === 'strategy' && !values)) return '';
    return Math.abs(cell.ev) >= 100 ? cell.ev.toFixed(0) : evText(cell.ev, unit);
  }
</script>

<div class="matrix" role="presentation" onmouseleave={() => onHover(null)}>
  {#each matrix as cell, i (i)}
    {@const inRange = !!cell.freqs && rel[i] > 0}
    {@const dim = !inRange || (filter !== null && (cell.freqs?.[filter] ?? 0) < 0.005)}
    {@const warmth = inRange ? heat(cell) : null}
    {@const value = inRange ? note(cell) : ''}
    <button
      class="cell"
      class:strong={warmth?.strong && !dim}
      class:empty={!inRange}
      class:dim
      class:focus={focus === i}
      class:pinned={pinned === i}
      onmouseenter={() => onHover(i)}
      onclick={() => onPin(i)}
    >
      {#if warmth}
        <div class="fill" style="height:100%;background:{warmth.fill}"></div>
      {:else if mode === 'strategy' && inRange && cell.freqs}
        <!-- Vertical stripes: width = action frequency, height = weight relative to the strongest class -->
        <div class="fill" style="height:{Math.max(rel[i], 0.08) * 100}%">
          {#each order as a}
            {@const f = cell.freqs[a] ?? 0}
            {#if f > 0.0005}
              <div class="seg" style="flex-grow:{f};background:{filter === null || filter === a ? actionColor(actions[a]) : '#2d2d35'}"></div>
            {/if}
          {/each}
        </div>
      {/if}
      <span class="label">{cell.hand}</span>
      {#if value}<span class="ev num">{value}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .matrix {
    display: grid;
    grid-template-columns: repeat(13, minmax(0, 1fr));
    grid-template-rows: repeat(13, minmax(0, 1fr));
    gap: 1px;
    width: 100%;
    height: 100%;
    background: #0d0d0f;
    border: 1px solid #0d0d0f;
    user-select: none;
  }
  .cell {
    position: relative; padding: 0; border: none; border-radius: 0; background: #26262d;
    overflow: hidden; cursor: pointer; min-width: 0; min-height: 0;
  }
  .cell:hover:not(:disabled) { background: #26262d; border: none; }
  .cell.empty { background: #1a1a1f; }
  .cell.dim .fill { opacity: 0.25; }
  .cell.focus::after, .cell.pinned::after {
    content: ''; position: absolute; inset: 0; pointer-events: none; z-index: 2;
  }
  .cell.focus::after { box-shadow: inset 0 0 0 2px rgba(255, 255, 255, 0.85); }
  .cell.pinned::after { box-shadow: inset 0 0 0 2px var(--teal); }
  .fill { position: absolute; left: 0; right: 0; bottom: 0; display: flex; }
  .seg { height: 100%; flex-basis: 0; }
  .label {
    position: absolute; top: 2px; left: 4px; font-size: clamp(9px, 0.95vw, 13px); font-weight: 700; color: #fff;
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.7); pointer-events: none; z-index: 1;
  }
  .ev {
    position: absolute; bottom: 2px; right: 4px; font-size: clamp(7px, 0.72vw, 10.5px); color: #fff;
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.8); pointer-events: none; z-index: 1; opacity: 0.92;
  }
  .cell.strong :is(.label, .ev) { color: #0c0a05; text-shadow: none; opacity: 1; }
  .cell.empty .label { color: #4a4a55; text-shadow: none; }
</style>
