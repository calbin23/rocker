<script lang="ts">
  // The end of a hand in a solve that stops before the flop: pick one, and go on from there.
  import CardBadge from './CardBadge.svelte';
  import CardGrid from './CardGrid.svelte';
  import type { SpotState } from './api';
  import { sizesOf } from './roker/settings';
  import { dealRandom } from './settings/cards';

  interface Props {
    flop: string[]; // up to three cards
    positions: string[]; // who is still in
    spot: SpotState | null; // what there is of this flop; null: not known yet
    starting: boolean;
    onSolve: () => void;
    onSizes: () => void; // other bet sizes than these
  }
  let { flop = $bindable(), positions, spot, starting, onSolve, onSizes }: Props = $props();

  const full = $derived(flop.length === 3), exact = $derived(positions.length === 2);
  const names = $derived(`${positions.slice(0, -1).join(', ')} and ${positions.at(-1)}`);

  function toggle(c: string) {
    if (flop.includes(c)) flop = flop.filter((x) => x !== c);
    else if (!full) flop = [...flop, c];
  }
  function random() {
    const kept = full ? [] : flop;
    flop = [...kept, ...dealRandom(3 - kept.length, kept)];
  }
</script>

<div class="picker">
  <div class="head">
    <div>
      <h2>Go on from a flop</h2>
      <p class="muted">
        Pick three cards to solve the betting after them, with the ranges that {names} have here.
        {exact ? 'Between two players it is solved exactly, in seconds to a few minutes.' : 'With more than two players it is solved with random deals for 5 minutes, so it is only roughly right.'}
      </p>
    </div>
    <div class="board">
      {#each flop as c (c)}<CardBadge card={c} />{/each}
      {#each Array(3 - flop.length) as _}<span class="slot-empty"></span>{/each}
    </div>
  </div>

  <CardGrid picked={flop} open={(c) => !full || flop.includes(c)} onPick={toggle} />

  <div class="actions">
    <span class="sizes muted">
      {#if full && spot?.problem}{spot.problem}
      {:else if full && spot?.config}
        With {sizesOf(spot.config).join(', ')}
        <button class="small" onclick={onSizes} title="Opens the settings with this flop and these ranges">Change</button>
      {/if}
    </span>
    <button onclick={random}>{flop.length && !full ? 'Fill at random' : 'Random flop'}</button>
    <button onclick={() => (flop = [])} disabled={!flop.length}>Clear</button>
    <button class="primary" disabled={!full || starting || !!spot?.problem} onclick={onSolve}>
      {starting ? 'Starting…' : full && spot?.stored ? 'Open the solve of this flop' : exact ? 'Solve this flop exactly' : 'Solve this flop'}
    </button>
  </div>
</div>

<style>
  .picker { background: var(--panel); border: 1px solid var(--border); border-radius: 8px; padding: 18px; max-width: 760px; width: 100%; }
  .head { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; margin-bottom: 14px; }
  h2 { margin: 0 0 4px; font-size: 17px; }
  p { margin: 0; font-size: 12px; }
  .board { display: flex; gap: 4px; align-items: center; }
  .slot-empty { width: 26px; height: 30px; border: 1px dashed #4a4a55; border-radius: 4px; }
  .actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; justify-content: flex-end; margin-top: 14px; }
  .sizes { flex: 1; min-width: 180px; font-size: 12px; }
  .small { font-size: 11px; padding: 1px 8px; margin-left: 4px; }
</style>
