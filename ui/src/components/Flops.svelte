<!-- The same decision on all flops, by the look of the flop. -->
<script lang="ts">
  import { drawOrder } from '../lib/colors';
  import { capital, percent } from '../lib/format';
  import { HIGH_CARDS, TEXTURES, compareFlops, flopHigh, flopTextures, sortFlop } from '../lib/flops';
  import type { Report, View } from '../lib/types';
  import ActionBar from './ActionBar.svelte';
  import Cards from './Cards.svelte';

  interface Props {
    view: View;
    colors: string[];
    report: Report;
    onchoose: (cards: string[]) => void;
  }

  let { view, colors, report, onchoose }: Props = $props();

  const order = $derived(drawOrder(view.choices));
  let texture = $state('');
  let high = $state('');
  let sorted = $state<number | null>(null);
  let descending = $state(true);
  let limit = $state(50);

  const rows = $derived(
    report.rows
      .map((r) => ({
        ...r,
        cards: sortFlop(r.cards),
        textures: flopTextures(r.cards),
        high: flopHigh(r.cards),
      }))
      .sort((a, b) => compareFlops(a.cards, b.cards)),
  );
  const found = $derived(
    rows.filter((r) => (!texture || r.textures.includes(texture)) && (!high || r.high === high)),
  );
  const list = $derived.by(() => {
    if (sorted === null) return found;
    const [by, sign] = [sorted, descending ? -1 : 1];
    return [...found].sort((a, b) => sign * (a.frequencies[by] - b.frequencies[by]));
  });
  const mean = $derived.by(() => {
    const total = found.reduce((s, r) => s + r.weight, 0);
    return view.choices.map((_, a) =>
      total > 0 ? found.reduce((s, r) => s + r.weight * r.frequencies[a], 0) / total : 0,
    );
  });

  function sortBy(a: number) {
    descending = sorted === a ? !descending : true;
    sorted = a;
    limit = 50;
  }
</script>

<div class="filters">
  <label>
    <span class="hidden">Texture</span>
    <select bind:value={texture}>
      <option value="">All textures</option>
      {#each TEXTURES as t (t)}<option value={t}>{t}</option>{/each}
    </select>
  </label>
  <label>
    <span class="hidden">Highest card</span>
    <select bind:value={high}>
      <option value="">Any highest card</option>
      {#each HIGH_CARDS as h (h)}<option value={h}>{h}</option>{/each}
    </select>
  </label>
  <span class="muted">{found.length} different flops</span>
</div>
<div class="scroll">
  <table class="data">
    <thead>
      <tr>
        <th scope="col">Flop</th>
        <th scope="col" class="wide"><span class="hidden">Actions</span></th>
        {#each order as a (a)}
          <th scope="col" aria-sort={sorted === a ? (descending ? 'descending' : 'ascending') : undefined}>
            <button type="button" onclick={() => sortBy(a)}>
              <span class="swatch" style:background={colors[a]}></span>
              {capital(view.choices[a].label.replace(/ \(.*\)$/, ''))}{sorted === a
                ? descending
                  ? ' ↓'
                  : ' ↑'
                : ''}
            </button>
          </th>
        {/each}
      </tr>
    </thead>
    <tbody>
      {#if found.length > 0}
        <tr class="total">
          <td><b>Average</b></td>
          <td class="wide"><ActionBar shares={mean} options={view.choices} {colors} /></td>
          {#each order as a (a)}<td>{percent(mean[a])}</td>{/each}
        </tr>
      {/if}
      {#each list.slice(0, limit) as row (row.cards.join(''))}
        <tr>
          <td>
            <button type="button" title="Look at this flop" onclick={() => onchoose(row.cards)}>
              <Cards cards={row.cards} />
            </button>
          </td>
          <td class="wide"><ActionBar shares={row.frequencies} options={view.choices} {colors} /></td>
          {#each order as a (a)}<td>{percent(row.frequencies[a])}</td>{/each}
        </tr>
      {/each}
    </tbody>
  </table>
</div>
{#if list.length > limit}
  <p class="more">
    <button type="button" class="button small" onclick={() => (limit += 200)}>Show more</button>
  </p>
{/if}

<style>
  .filters {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 10px;
  }

  .filters select {
    width: auto;
  }

  .scroll {
    max-height: 420px;
    overflow: auto;
    border-top: 1px solid var(--line);
  }

  .wide {
    min-width: 90px;
    width: 34%;
  }

  th {
    position: sticky;
    top: 0;
    background: var(--panel);
  }

  th button,
  td button {
    padding: 0;
    border: 0;
    background: none;
  }

  tr:hover {
    background: var(--hover);
  }

  .total td {
    background: var(--raised);
  }

  .more {
    padding: 10px;
    text-align: center;
  }
</style>
