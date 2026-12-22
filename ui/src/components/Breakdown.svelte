<!-- What the range has on the board. Choosing a line shows only such hands in the grid. -->
<script module lang="ts">
  export interface Pick {
    of: 'made' | 'draws';
    id: number;
  }
</script>

<script lang="ts">
  import { capital, percent, value } from '../lib/format';
  import { byCategory } from '../lib/stats';
  import type { View } from '../lib/types';
  import ActionBar from './ActionBar.svelte';

  interface Props {
    view: View;
    player: number;
    colors: string[];
    picked: Pick | null;
    onpick: (pick: Pick | null) => void;
  }

  let { view, player, colors, picked, onpick }: Props = $props();

  const options = $derived(view.player === player ? view.choices : []);
  const parts = $derived([
    { of: 'made' as const, name: 'Made hands', rows: byCategory(view, player, 'made') },
    // On the river there is nothing left to draw to.
    ...(view.street < 3
      ? [{ of: 'draws' as const, name: 'Draws', rows: byCategory(view, player, 'draws') }]
      : []),
  ]);
  const chosen = (of: Pick['of'], id: number) => picked?.of === of && picked.id === id;
</script>

<div class="scroll">
  {#each parts as part (part.of)}
    <table class="data">
      <colgroup>
        <col class="name" />
        <col />
        {#if options.length > 0}<col class="wide" />{/if}
        <col />
        <col />
      </colgroup>
      <thead>
        <tr>
          <th scope="col">{part.name}</th>
          <th scope="col">Of range</th>
          {#if options.length > 0}<th scope="col" class="actions">Actions</th>{/if}
          <th scope="col">EV</th>
          <th scope="col">Equity</th>
        </tr>
      </thead>
      <tbody>
        {#each part.rows as row (row.id)}
          <tr class={{ chosen: chosen(part.of, row.id) }}>
            <td>
              <button
                type="button"
                aria-pressed={chosen(part.of, row.id)}
                title={options
                  .map((o, a) => `${capital(o.label)}: ${percent(row.group.actions[a])}`)
                  .reverse()
                  .join('\n') || undefined}
                onclick={() => onpick(chosen(part.of, row.id) ? null : { of: part.of, id: row.id })}
              >
                {capital(row.name)}
              </button>
            </td>
            <td>{percent(row.share)}</td>
            {#if options.length > 0}
              <td class="actions">
                <ActionBar shares={row.group.actions} {options} {colors} />
              </td>
            {/if}
            <td>{value(row.group.ev, view.unit)}</td>
            <td>{row.group.equity === null ? '–' : percent(row.group.equity)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/each}
</div>

<style>
  .scroll {
    overflow-x: auto;
  }

  /* Both tables have the same columns. */
  table {
    min-width: 440px;
    table-layout: fixed;
  }

  .name {
    width: 27%;
  }

  .wide {
    width: 36%;
  }

  .actions {
    text-align: left;
  }

  table + table {
    border-top: 1px solid var(--line);
  }

  tbody tr {
    position: relative;
  }

  td {
    padding-block: 3px;
  }

  button {
    width: 100%;
    min-height: 24px;
    padding: 0;
    border: 0;
    background: none;
    text-align: left;
  }

  /* The whole line belongs to the button. */
  button::after {
    position: absolute;
    inset: 0;
    content: '';
  }

  tbody tr:hover,
  .chosen {
    background: var(--hover);
  }

  .chosen button {
    font-weight: 650;
  }
</style>
