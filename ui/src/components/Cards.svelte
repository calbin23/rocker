<!-- Playing cards in a row. -->
<script lang="ts">
  import { SUIT_NAMES, SUIT_SIGNS } from '../lib/cards';

  interface Props {
    cards: string[];
    size?: 'text' | 'small' | 'large';
  }

  let { cards, size = 'small' }: Props = $props();
  const name = (c: string) => `${c[0]} of ${SUIT_NAMES[c[1]]}`;
</script>

<span class="cards {size}" role="img" aria-label={cards.map(name).join(', ')}>
  {#each cards as card, i (i)}
    <span class="card" style:color="var(--suit-{card[1]})"><b>{card[0]}</b>{SUIT_SIGNS[card[1]]}</span>
  {/each}
</span>

<style>
  .cards {
    display: inline-flex;
    gap: 3px;
    line-height: 1;
  }

  .card {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    white-space: nowrap;
  }

  b {
    font-weight: 650;
  }

  .text {
    gap: 2px;
  }

  .small .card,
  .large .card {
    border: 1px solid var(--line-strong);
    border-radius: 4px;
    background: var(--field);
  }

  .small .card {
    min-width: 27px;
    height: 23px;
    font-size: 13px;
  }

  .large .card {
    flex-direction: column;
    gap: 2px;
    width: 31px;
    height: 42px;
    border-radius: 5px;
    font-size: 16px;
  }
</style>
