<script lang="ts">
  import CardBadge from './CardBadge.svelte';
  import CardGrid from './CardGrid.svelte';

  interface Props {
    streetName: string;
    count: number; // cards to deal: 3 on the flop, 1 on the turn/river
    available: string[]; // cards not on the board
    board: string[]; // cards already dealt
    onPick: (token: string) => void; // e.g. "Ks9d4c" or "Kh"
  }
  let { streetName, count, available, board, onPick }: Props = $props();

  const avail = $derived(new Set(available));
  let selected = $state<string[]>([]);

  // Reset the selection whenever a different chance node is shown.
  $effect(() => {
    void streetName;
    void board.length;
    selected = [];
  });

  function toggle(c: string) {
    if (selected.includes(c)) selected = selected.filter((x) => x !== c);
    else if (count === 1) onPick(c); // single card: deal immediately
    else if (selected.length < count) selected = [...selected, c];
  }

  function random() {
    const pool = available.filter((c) => !selected.includes(c));
    const out = [...selected];
    while (out.length < count && pool.length) out.push(pool.splice(Math.floor(Math.random() * pool.length), 1)[0]);
    onPick(out.join(''));
  }
</script>

<div class="picker">
  <div class="head">
    <div>
      <h2>Deal the {streetName}</h2>
      <p class="muted">
        {count === 3 ? 'Pick three cards, or deal a random flop.' : 'Pick a card, or deal one at random.'}
        Each board shows its own strategy.
      </p>
    </div>
    <div class="board">
      {#each board as c}<CardBadge card={c} />{/each}
      {#each selected as c}<span class="new"><CardBadge card={c} /></span>{/each}
      {#each Array(Math.max(0, count - selected.length)) as _}<span class="slot-empty"></span>{/each}
    </div>
  </div>

  <CardGrid picked={selected} open={(c) => avail.has(c)} onPick={toggle} />

  <div class="actions">
    <button onclick={random}>{selected.length ? 'Fill at random' : `Random ${streetName.toLowerCase()}`}</button>
    {#if count > 1}
      <button onclick={() => (selected = [])} disabled={!selected.length}>Clear</button>
      <button class="primary" disabled={selected.length !== count} onclick={() => onPick(selected.join(''))}>
        Deal {streetName.toLowerCase()}
      </button>
    {/if}
  </div>
</div>

<style>
  .picker { background: var(--panel); border: 1px solid var(--border); border-radius: 8px; padding: 18px; max-width: 760px; width: 100%; }
  .head { display: flex; align-items: flex-start; justify-content: space-between; gap: 16px; margin-bottom: 14px; }
  h2 { margin: 0 0 4px; font-size: 17px; }
  p { margin: 0; font-size: 12px; }
  .board { display: flex; gap: 4px; align-items: center; }
  .new :global(.card) { box-shadow: 0 0 0 2px var(--teal); }
  .slot-empty { width: 26px; height: 30px; border: 1px dashed #4a4a55; border-radius: 4px; }
  .actions { display: flex; gap: 8px; justify-content: flex-end; margin-top: 14px; }
</style>
