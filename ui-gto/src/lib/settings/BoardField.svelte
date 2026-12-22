<!-- The cards on the table. -->
<script lang="ts">
  import CardBadge from '../CardBadge.svelte';
  import CardGrid from '../CardGrid.svelte';
  import Dialog from './Dialog.svelte';
  import { dealRandom, splitCards } from './cards';

  interface Props {
    value: string;
    onchange: (value: string) => void;
    /** Whether no cards at all are fine, too. */
    empty?: boolean;
  }

  let { value, onchange, empty = false }: Props = $props();
  let choosing = $state(false);
  const cards = $derived(splitCards(value));
  const street = $derived(['No cards', '', '', 'Flop', 'Turn', 'River'][cards.length]);
  const next = $derived(cards.length < 3 ? 3 : cards.length + 1);

  const set = (list: string[]) => onchange(list.join(' '));
  function toggle(card: string) {
    if (cards.includes(card)) set(cards.filter((c) => c !== card));
    else if (cards.length < 5) set([...cards, card]);
  }
</script>

{#snippet shown()}
  <span class="cards">{#each cards as card (card)}<CardBadge {card} />{/each}</span>
{/snippet}

<div class="field">
  {#if cards.length > 0}{@render shown()}{/if}
  <div>
    <button type="button" class="button small" onclick={() => (choosing = true)}>Choose the board</button>
    <p class="muted">{street || 'A board has 3 to 5 cards'}</p>
  </div>
</div>

{#if choosing}
  <Dialog title="Board" width={600} onclose={() => (choosing = false)}>
    <p class="muted">
      Choose {empty ? 'none, or ' : ''}three cards for the flop, one more for the turn and another one for the
      river.
    </p>
    <CardGrid picked={cards} open={(c) => cards.length < 5 || cards.includes(c)} onPick={toggle} />
    <div class="tools">
      {@render shown()}
      <button
        type="button" class="button small" disabled={cards.length === 5}
        onclick={() => set([...cards, ...dealRandom(next - cards.length, cards)])}
      >
        Random {['flop', 'turn', 'river'][Math.min(next, 5) - 3]}
      </button>
      <button type="button" class="button small" disabled={cards.length === 0} onclick={() => set([])}>Clear</button>
    </div>
    <button type="button" class="button strong" disabled={!empty && cards.length < 3} onclick={() => (choosing = false)}>
      Done
    </button>
  </Dialog>
{/if}

<style>
  .field {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
  }

  .field p {
    margin-top: 3px;
    font-size: 12px;
  }

  .cards {
    display: inline-flex;
    gap: 3px;
  }

  .tools {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
  }

  .tools .cards {
    flex: 1;
  }
</style>
