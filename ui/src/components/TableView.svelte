<!-- The table seen from above: who is in, what is in the middle. A click on a seat shows the hands
     of that player. -->
<script lang="ts">
  import { decimal, percent } from '../lib/format';
  import { potOdds } from '../lib/stats';
  import type { View } from '../lib/types';
  import Cards from './Cards.svelte';

  interface Props {
    view: View;
    /** Whose hands are shown. */
    shown: number;
    onchoose: (player: number) => void;
  }

  let { view, shown, onchoose }: Props = $props();

  // Seats go around clockwise, beginning at the bottom.
  const places = $derived(
    view.seats.map((_, i) => {
      const angle = (i / view.seats.length) * 2 * Math.PI + Math.PI / 2;
      const [x, y] = [Math.cos(angle), Math.sin(angle)];
      return { seat: [50 + 41 * x, 50 + 37 * y], bet: [50 + 24 * x, 50 + 21 * y] };
    }),
  );
  const behind = $derived(Math.min(...view.seats.filter((s) => !s.folded).map((s) => s.stack)));
</script>

<figure class="table panel" aria-label="Table">
  <div class="felt"></div>
  <div class="middle">
    <span class="pot nums">Pot <b>{decimal(view.pot)}</b> bb</span>
    {#if view.board.length > 0}
      <Cards cards={view.board} />
    {/if}
    {#if view.choices.some((c) => c.kind === 'call')}
      <span class="muted">
        {#if view.unit === 'bb'}
          call needs {percent(potOdds(view), 0)} equity
        {:else}
          pot odds {percent(potOdds(view), 0)}, in chips
        {/if}
      </span>
    {:else if view.street > 0 && view.player !== null}
      <span class="muted">stack-to-pot {decimal(behind / view.pot, 1)}</span>
    {/if}
  </div>
  {#each view.seats as seat, i (i)}
    <button
      type="button"
      class={['seat', { folded: seat.folded, active: view.player === i, shown: shown === i }]}
      style:left="{places[i].seat[0]}%"
      style:top="{places[i].seat[1]}%"
      disabled={seat.folded}
      aria-pressed={shown === i}
      title={seat.folded ? undefined : `Show the hands of ${seat.name}`}
      onclick={() => onchoose(i)}
    >
      <b>{seat.name}</b>
      <span class="nums">{seat.folded ? 'folded' : decimal(seat.stack)}</span>
    </button>
    {#if seat.bet > 0}
      <span class="bet nums" style:left="{places[i].bet[0]}%" style:top="{places[i].bet[1]}%">
        {decimal(seat.bet)}
      </span>
    {/if}
  {/each}
</figure>

<style>
  .table {
    position: relative;
    height: 230px;
    margin: 0;
  }

  .felt {
    position: absolute;
    inset: 13% 9%;
    border: 1px solid var(--line-strong);
    border-radius: 999px;
    background: var(--raised);
  }

  .middle {
    position: absolute;
    top: 50%;
    left: 50%;
    display: grid;
    justify-items: center;
    gap: 5px;
    font-size: 12px;
    text-align: center;
    transform: translate(-50%, -50%);
  }

  .pot {
    font-size: 14px;
  }

  .seat {
    position: absolute;
    display: grid;
    justify-items: center;
    min-width: 62px;
    padding: 3px 8px;
    border: 1px solid var(--line-strong);
    border-radius: 7px;
    background: var(--panel);
    font-size: 12px;
    line-height: 1.3;
    transform: translate(-50%, -50%);
  }

  .seat:not(:disabled):hover,
  .shown {
    border-color: var(--text);
  }

  .active {
    border-color: var(--strong);
    background: var(--strong);
    color: var(--on-strong);
  }

  .shown.active {
    outline: 1px solid var(--strong);
    outline-offset: 2px;
  }

  .folded {
    border-color: var(--line);
    color: var(--faint);
  }

  .bet {
    position: absolute;
    padding: 0 7px;
    border-radius: 9px;
    background: var(--hover);
    font-size: 12px;
    font-weight: 650;
    transform: translate(-50%, -50%);
  }

  @media (max-width: 480px) {
    .middle .muted {
      font-size: 11px;
    }

    .bet {
      padding: 0 4px;
      font-size: 11px;
    }
  }
</style>
