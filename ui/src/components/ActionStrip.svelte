<!-- The hand so far: one column per decision and the cards in between. Every option can be chosen,
     which goes back to that point and on from there. -->
<script lang="ts">
  import { STREETS } from '../lib/cards';
  import { actionColors } from '../lib/colors';
  import { capital, decimal } from '../lib/format';
  import type { Offer, View } from '../lib/types';
  import Cards from './Cards.svelte';

  interface Props {
    view: View;
    /** Cards that were on the table at the start of the solve. */
    given: number;
    ontake: (offer: Offer) => void;
    onback: (node: number) => void;
    /** Change the cards of a street. */
    ondeal: (street: number) => void;
  }

  let { view, given, ontake, onback, ondeal }: Props = $props();

  type Item =
    | { type: 'street'; street: number; cards: string[]; fixed: boolean }
    | { type: 'decision'; node: number; name: string; stack: number; options: Offer[]; chosen: number | null }
    | { type: 'end'; title: string; text: string };

  const items = $derived.by(() => {
    const list: Item[] = [];
    let street = 0;
    const reach = (next: number) => {
      while (street < next) {
        street += 1;
        const cards = street === 1 ? view.board.slice(0, 3) : view.board.slice(street + 1, street + 2);
        list.push({ type: 'street', street, cards, fixed: street + 2 <= given });
      }
    };
    for (const step of view.history) {
      reach(step.street);
      const { node, stack, options, chosen } = step;
      list.push({ type: 'decision', node, name: view.seats[step.player].name, stack, options, chosen });
    }
    reach(view.street);
    if (view.player !== null) {
      const seat = view.seats[view.player];
      list.push({
        type: 'decision',
        node: view.node,
        name: seat.name,
        stack: seat.stack,
        options: view.choices,
        chosen: null,
      });
    } else {
      const left = view.seats.filter((s) => !s.folded).map((s) => s.name);
      const over = view.kind === 'folded';
      const title = over ? `${left[0]} wins` : 'Showdown';
      list.push({ type: 'end', title, text: `Pot ${decimal(view.pot)}bb` });
    }
    return list;
  });

  let strip: HTMLElement;
  // Keep the current decision in sight.
  $effect(() => {
    void items;
    strip.scrollTo({ left: strip.scrollWidth });
  });
</script>

<section class="strip" aria-label="Hand so far" bind:this={strip}>
  {#each items as item, i (i)}
    {#if item.type === 'street'}
      <div class="item street">
        <span class="who">{STREETS[item.street]}</span>
        <Cards cards={item.cards} size="large" />
        {#if !item.fixed}
          <button type="button" class="link" onclick={() => ondeal(item.street)}>Change</button>
        {/if}
      </div>
    {:else if item.type === 'decision'}
      {const colors = $derived(actionColors(item.options))}
      {const current = $derived(item.chosen === null)}
      <div class={['item', 'decision', { current }]}>
        <button
          type="button"
          class="who"
          disabled={current}
          title={current ? undefined : 'Go back to this decision'}
          onclick={() => onback(item.node)}
        >
          <span>{item.name}</span><span class="muted nums">{decimal(item.stack)}</span>
        </button>
        <div class="options">
          {#each [...item.options.keys()].reverse() as a (a)}
            <button
              type="button"
              class={['option', { chosen: item.chosen === a, other: !current && item.chosen !== a }]}
              onclick={() => ontake(item.options[a])}
            >
              <span class="swatch" style:background={colors[a]}></span>
              <span class="label">{capital(item.options[a].label)}</span>
            </button>
          {/each}
        </div>
      </div>
    {:else}
      <div class="item end">
        <span class="who">{item.title}</span>
        <span class="muted">{item.text}</span>
      </div>
    {/if}
  {/each}
</section>

<style>
  .strip {
    display: flex;
    gap: 6px;
    overflow-x: auto;
    padding-bottom: 4px;
    scrollbar-width: thin;
  }

  .item {
    display: flex;
    flex: none;
    flex-direction: column;
    min-width: 124px;
    height: 138px;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--panel);
  }

  .current {
    border-color: var(--strong);
  }

  .street {
    align-items: center;
    gap: 10px;
    min-width: 0;
    padding: 8px 12px;
    border-style: dashed;
    background: none;
  }

  .street .link {
    margin-top: auto;
    font-size: 12px;
  }

  .end {
    gap: 4px;
    justify-content: center;
    padding: 0 16px;
  }

  .who {
    display: flex;
    flex: none;
    justify-content: space-between;
    gap: 12px;
    font-weight: 650;
  }

  .who .muted {
    font-weight: 400;
  }

  button.who {
    padding: 6px 10px;
    border: 0;
    border-bottom: 1px solid var(--line);
    background: none;
    text-align: left;
  }

  button.who:hover:not(:disabled) {
    background: var(--hover);
  }

  button.who:focus-visible,
  .option:focus-visible {
    outline-offset: -2px;
  }

  .options {
    display: grid;
    align-content: start;
    overflow-y: auto;
    padding: 3px;
    scrollbar-width: thin;
  }

  .option {
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 24px;
    padding: 1px 7px;
    border: 0;
    border-radius: 4px;
    background: none;
    text-align: left;
    white-space: nowrap;
  }

  .option:hover {
    background: var(--hover);
  }

  .chosen {
    background: var(--hover);
    font-weight: 650;
  }

  .other {
    color: var(--muted);
  }

  .other .swatch {
    opacity: 0.45;
  }
</style>
