<!-- All cards of the deck, to choose some. -->
<script lang="ts">
  import { RANKS, SUITS, SUIT_NAMES, SUIT_SIGNS, dealRandom } from '../lib/cards';

  interface Props {
    /** How many cards can be chosen. */
    count: number;
    /** Cards that are not in the deck any more. */
    dead?: string[];
    chosen: string[];
    onchange: (cards: string[]) => void;
  }

  let { count, dead = [], chosen, onchange }: Props = $props();

  function toggle(card: string) {
    if (chosen.includes(card)) onchange(chosen.filter((c) => c !== card));
    else if (chosen.length < count) onchange([...chosen, card]);
    else if (count === 1) onchange([card]);
  }
</script>

<div class="picker">
  {#each SUITS as suit (suit)}
    <div class="row" role="group" aria-label={SUIT_NAMES[suit]}>
      {#each RANKS as rank (rank)}
        {const card = $derived(rank + suit)}
        <button
          type="button"
          style:color="var(--suit-{suit})"
          disabled={dead.includes(card)}
          aria-pressed={chosen.includes(card)}
          aria-label="{rank} of {SUIT_NAMES[suit]}"
          onclick={() => toggle(card)}
        >
          <b>{rank}</b><span>{SUIT_SIGNS[suit]}</span>
        </button>
      {/each}
    </div>
  {/each}
  <div class="tools">
    <button type="button" class="button small" onclick={() => onchange(dealRandom(count, dead))}>
      Random
    </button>
    <button type="button" class="button small" disabled={chosen.length === 0} onclick={() => onchange([])}>
      Clear
    </button>
  </div>
</div>

<style>
  .picker {
    display: grid;
    gap: 4px;
  }

  .row {
    display: grid;
    grid-template-columns: repeat(13, minmax(0, 1fr));
    gap: 4px;
  }

  .row button {
    display: grid;
    justify-items: center;
    padding: 4px 0;
    border: 1px solid var(--line);
    border-radius: 5px;
    background: var(--field);
    font-size: 14px;
    line-height: 1.15;
  }

  .row button:hover:not(:disabled, [aria-pressed='true']) {
    border-color: var(--line-strong);
    background: var(--hover);
  }

  .row button:disabled {
    opacity: 0.22;
  }

  .row button[aria-pressed='true'] {
    border-color: var(--strong);
    background: var(--strong);
    color: var(--on-strong) !important;
  }

  .tools {
    display: flex;
    gap: 8px;
    margin-top: 6px;
  }
</style>
