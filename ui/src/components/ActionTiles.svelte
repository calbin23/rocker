<!-- What the player to act does with the whole range. Pointing at an option singles it out in the
     grid, choosing it goes on with it. -->
<script lang="ts">
  import { drawOrder } from '../lib/colors';
  import { capital, decimal, percent, value } from '../lib/format';
  import type { Offer, View } from '../lib/types';

  interface Props {
    view: View;
    colors: string[];
    estimating: boolean;
    ontake: (offer: Offer) => void;
    onpoint: (option: number | null) => void;
  }

  let { view, colors, estimating, ontake, onpoint }: Props = $props();
  const order = $derived(drawOrder(view.choices));
  const combos = $derived(view.player === null ? 0 : view.seats[view.player].combos);
</script>

<div class="bar" aria-hidden="true">
  {#each order.filter((a) => view.choices[a].frequency > 0) as a (a)}
    <span style:flex-grow={view.choices[a].frequency} style:background={colors[a]}></span>
  {/each}
</div>
<div class="tiles" role="group" aria-label="Options" onmouseleave={() => onpoint(null)}>
  {#each order as a, i (a)}
    {const choice = $derived(view.choices[a])}
    <button
      type="button"
      onclick={() => ontake(choice)}
      onmouseenter={() => onpoint(a)}
      onfocus={() => onpoint(a)}
      onblur={() => onpoint(null)}
      title="Go on with this option (key {i + 1})"
    >
      <span class="head">
        <span class="swatch" style:background={colors[a]}></span>{capital(choice.label)}
      </span>
      <span class="share nums">{percent(choice.frequency)}</span>
      <span class="muted nums">{decimal(choice.frequency * combos, 1)} combos</span>
      <span class="muted nums">
        EV {choice.ev === null && estimating ? '…' : value(choice.ev, view.unit)}
      </span>
    </button>
  {/each}
</div>

<style>
  .bar {
    display: flex;
    gap: 2px;
    height: 10px;
  }

  .bar span {
    flex-basis: 0;
    min-width: 2px;
    border-radius: 1px;
  }

  .bar span:first-child {
    border-radius: 4px 1px 1px 4px;
  }

  .bar span:last-child {
    border-radius: 1px 4px 4px 1px;
  }

  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(112px, 1fr));
    gap: 6px;
  }

  button {
    display: grid;
    gap: 1px;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--panel);
    font-size: 12px;
    text-align: left;
  }

  button:hover {
    border-color: var(--line-strong);
    background: var(--hover);
  }

  .head {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13px;
    font-weight: 600;
  }

  .share {
    font-size: 20px;
    font-weight: 650;
    letter-spacing: -0.01em;
  }
</style>
