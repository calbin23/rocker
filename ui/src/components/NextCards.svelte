<!-- The same decision on every card that may have come last. -->
<script lang="ts">
  import { RANKS, SUITS, SUIT_SIGNS } from '../lib/cards';
  import { drawOrder } from '../lib/colors';
  import { capital, percent, value } from '../lib/format';
  import type { Report, View } from '../lib/types';
  import ActionBar from './ActionBar.svelte';

  interface Props {
    view: View;
    colors: string[];
    report: Report;
    onchoose: (card: string) => void;
  }

  let { view, colors, report, onchoose }: Props = $props();

  const rows = $derived(new Map(report.rows.map((r) => [r.cards[0], r])));
  const current = $derived(view.board.at(-1));
  const order = $derived(drawOrder(view.choices));
  let pointed = $state<string | null>(null);
  const shown = $derived(rows.get(pointed ?? current ?? ''));
  const mean = $derived(
    view.choices.map((_, a) => report.rows.reduce((s, r) => s + r.frequencies[a], 0) / report.rows.length),
  );

  function stripes(shares: number[]): string {
    let at = 0;
    const stops = order.map((a) => {
      const from = at;
      at += shares[a] * 100;
      return `${colors[a]} ${from.toFixed(1)}% ${at.toFixed(1)}%`;
    });
    return `linear-gradient(to right, ${stops.join(', ')})`;
  }

  const name = (card: string) => card[0] + SUIT_SIGNS[card[1]];
</script>

<div class="report">
  <div class="grid" role="group" aria-label="Cards" onmouseleave={() => (pointed = null)}>
    {#each SUITS as suit (suit)}
      {#each RANKS as rank (rank)}
        {const card = $derived(rank + suit)}
        {const row = $derived(rows.get(card))}
        <button
          type="button"
          disabled={!row}
          aria-pressed={card === current}
          aria-label={row
            ? `${name(card)}: ${order.map((a) => `${view.choices[a].label} ${percent(row.frequencies[a])}`).join(', ')}`
            : name(card)}
          onmouseenter={() => (pointed = card)}
          onfocus={() => (pointed = card)}
          onclick={() => onchoose(card)}
        >
          <span class="card">{name(card)}</span>
          <span class="fill" style:background={row ? stripes(row.frequencies) : 'none'}></span>
        </button>
      {/each}
    {/each}
  </div>
  {#if shown}
    <table class="data">
      <thead>
        <tr>
          <th scope="col">Card</th>
          {#each order as a (a)}
            <th scope="col">
              <span class="swatch" style:background={colors[a]}></span>
              {capital(view.choices[a].label.replace(/ \(.*\)$/, ''))}
            </th>
          {/each}
          {#if shown.ev !== null}<th scope="col">EV</th>{/if}
          {#if shown.equity !== null}<th scope="col">Equity</th>{/if}
        </tr>
      </thead>
      <tbody>
        <tr>
          <td>{name(shown.cards[0])}</td>
          {#each order as a (a)}<td>{percent(shown.frequencies[a])}</td>{/each}
          {#if shown.ev !== null}<td>{value(shown.ev, view.unit)}</td>{/if}
          {#if shown.equity !== null}<td>{percent(shown.equity)}</td>{/if}
        </tr>
        <tr>
          <td>All cards<ActionBar shares={mean} options={view.choices} {colors} /></td>
          {#each order as a (a)}<td>{percent(mean[a])}</td>{/each}
          {#if shown.ev !== null}<td></td>{/if}
          {#if shown.equity !== null}<td></td>{/if}
        </tr>
      </tbody>
    </table>
  {/if}
</div>

<style>
  .report {
    display: grid;
    gap: 10px;
    padding: 10px;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(13, minmax(0, 1fr));
    gap: 3px;
  }

  button {
    display: grid;
    gap: 3px;
    padding: 3px 3px 4px;
    border: 1px solid transparent;
    border-radius: 4px;
    background: none;
    font-size: 12.5px;
  }

  button:hover:not(:disabled) {
    background: var(--hover);
  }

  button:disabled {
    opacity: 0.25;
  }

  button[aria-pressed='true'] {
    border-color: var(--strong);
  }

  .fill {
    height: 20px;
    border-radius: 3px;
  }
</style>
