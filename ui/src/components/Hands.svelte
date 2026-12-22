<!-- The single combos of one kind of hand. -->
<script lang="ts">
  import { classCombos, comboCards, terms } from '../lib/cards';
  import { capital, percent, value } from '../lib/format';
  import { sumUp, type Filter } from '../lib/stats';
  import type { View } from '../lib/types';
  import ActionBar from './ActionBar.svelte';
  import Cards from './Cards.svelte';

  interface Props {
    view: View;
    player: number;
    cls: number | null;
    colors: string[];
    filter: Filter;
    estimating: boolean;
  }

  let { view, player, cls, colors, filter, estimating }: Props = $props();

  const options = $derived(view.player === player ? view.choices : []);
  const order = $derived([...options.keys()].reverse());
  const all = $derived(cls === null ? [] : classCombos[cls].filter((c) => !filter || filter(c)));
  // Before the flop, suits make no difference.
  const rows = $derived.by(() => {
    if (cls === null || view.street === 0) return [];
    const single = all.map((c) => ({ combo: c, group: sumUp(view, player, [c]) }));
    return single
      .filter((r) => r.group.combos > 0)
      .sort((a, b) => (b.group.equity ?? 0) - (a.group.equity ?? 0));
  });
  const total = $derived(cls === null ? null : sumUp(view, player, all));
  const what = (combo: number) => {
    const [made, draw] = [terms.made[view.made[combo]], terms.draws[view.draws[combo]]];
    return view.street === 3 || draw === 'no draw' ? made : `${made}, ${draw}`;
  };
  const unknown = $derived(estimating ? '…' : '–');
  const worth = (x: number | null) => (x === null ? unknown : value(x, view.unit));
</script>

{#if cls === null || !total}
  <p class="muted hint">Point at a hand in the grid to see how it is played, or click it to keep it here.</p>
{:else if total.combos === 0}
  <p class="muted hint"><b>{terms.classes[cls]}</b> is not in this range.</p>
{:else}
  <div class="scroll">
    <table class="data">
      <thead>
        <tr>
          <th scope="col">Hand</th>
          <th scope="col">In range</th>
          {#each order as a (a)}
            <th scope="col">
              <span class="swatch" style:background={colors[a]}></span>
              {capital(options[a].label.replace(/ \(.*\)$/, ''))}
            </th>
          {/each}
          <th scope="col">EV</th>
          <th scope="col">Equity</th>
        </tr>
      </thead>
      <tbody>
        {#snippet cells(group: typeof total)}
          <td>{percent(group.reach)}</td>
          {#each order as a (a)}
            <td>
              <span class={{ muted: group.actions[a] < 0.0005 }}>{percent(group.actions[a])}</span>
              <small>{worth(group.actionValues[a])}</small>
            </td>
          {/each}
          <td>{worth(group.ev)}</td>
          <td>{group.equity === null ? '–' : percent(group.equity)}</td>
        {/snippet}
        <tr class="total">
          <td>
            <b>{terms.classes[cls]}</b>
            {#if options.length > 0}
              <ActionBar shares={total.actions} {options} {colors} />
            {/if}
          </td>
          {@render cells(total)}
        </tr>
        {#each rows as { combo, group } (combo)}
          <tr>
            <td><Cards cards={comboCards(combo)} /><small class="what">{what(combo)}</small></td>
            {@render cells(group)}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  {#if options.length > 0}
    <p class="muted foot">
      Below each frequency: what the option is worth in {view.unit === 'bb' ? 'big blinds' : 'prize money'}.
    </p>
  {/if}
{/if}

<style>
  .hint {
    padding: 14px;
  }

  .scroll {
    overflow-x: auto;
  }

  td small {
    display: block;
    color: var(--muted);
    font-size: 11.5px;
  }

  td:first-child {
    min-width: 86px;
  }

  td .what {
    max-width: 15em;
  }

  .total td {
    background: var(--raised);
  }

  .foot {
    padding: 8px 10px;
    border-top: 1px solid var(--line);
    font-size: 12px;
  }
</style>
