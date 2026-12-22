<!-- The cards on the table. -->
<script lang="ts">
  import { splitCards } from '../lib/cards';
  import Cards from './Cards.svelte';
  import CardPicker from './CardPicker.svelte';
  import Dialog from './Dialog.svelte';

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
</script>

<div class="field">
  {#if cards.length > 0}<Cards {cards} size="large" />{/if}
  <div>
    <button type="button" class="button small" onclick={() => (choosing = true)}>Choose the board</button>
    <p class="muted">{street || 'A board has 3 to 5 cards'}</p>
  </div>
</div>

{#if choosing}
  <Dialog title="Board" width={560} onclose={() => (choosing = false)}>
    <p class="muted">
      Choose {empty ? 'none, or ' : ''}three cards for the flop, one more for the turn and another one for the
      river.
    </p>
    <Cards {cards} size="large" />
    <CardPicker
      count={5}
      chosen={cards}
      onchange={(c) => onchange(c.length > 3 && cards.length === 0 ? c.slice(0, 3).join(' ') : c.join(' '))}
    />
    <button
      type="button"
      class="button strong"
      disabled={!empty && cards.length < 3}
      onclick={() => (choosing = false)}
    >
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
    font-size: 13px;
  }
</style>
