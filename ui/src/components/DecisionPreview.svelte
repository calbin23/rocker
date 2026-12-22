<!-- What a player held at an earlier decision and did with it, next to the name that is pointed at. -->
<script lang="ts">
  import { aborted, reason } from '../lib/api';
  import { actionColors, drawOrder } from '../lib/colors';
  import { capital, percent } from '../lib/format';
  import { byClass } from '../lib/stats';
  import type { Step, View } from '../lib/types';
  import Matrix from './Matrix.svelte';

  interface Props {
    step: Step;
    name: string;
    /** What it belongs to, in the window. */
    anchor: DOMRect;
    load: (node: number, signal: AbortSignal) => Promise<View>;
  }

  let { step, name, anchor, load }: Props = $props();

  /** Moving across the names does not ask for all of them. */
  const DELAY = 120;
  const GAP = 6;
  const EDGE = 8;

  let view = $state.raw<View | null>(null);
  let problem = $state('');
  let [width, height] = $state([0, 0]);
  let [innerWidth, innerHeight] = $state([0, 0]);

  const node = $derived(step.node);
  $effect(() => {
    const wanted = node;
    const controller = new AbortController();
    view = null;
    problem = '';
    const timer = setTimeout(() => {
      load(wanted, controller.signal).then(
        (v) => !controller.signal.aborted && (view = v),
        (e) => !aborted(e) && !controller.signal.aborted && (problem = reason(e)),
      );
    }, DELAY);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  });

  const left = $derived(Math.max(Math.min(anchor.left, innerWidth - width - EDGE), EDGE));
  const top = $derived(Math.max(Math.min(anchor.bottom + GAP, innerHeight - height - EDGE), EDGE));
  const colors = $derived(actionColors(step.options));
  const groups = $derived(view ? byClass(view, step.player) : []);
</script>

<svelte:window bind:innerWidth bind:innerHeight />

<div
  class="preview"
  role="tooltip"
  style:left="{left}px"
  style:top="{top}px"
  bind:offsetWidth={width}
  bind:offsetHeight={height}
>
  <div class="head">
    <b>Range of {name}</b>
    {#if view}<span class="muted nums">{view.seats[step.player].combos.toFixed(1)} combos</span>{/if}
  </div>
  <div class="grid">
    {#if view}
      <div inert>
        <Matrix
          {groups}
          options={view.choices}
          {colors}
          mode="strategy"
          unit={view.unit}
          selected={null}
          onselect={() => {}}
          onpoint={() => {}}
        />
      </div>
    {:else}
      <p class="muted">{problem || 'Reading the range…'}</p>
    {/if}
  </div>
  <div class="options">
    {#each drawOrder(step.options) as a (a)}
      <span class={{ chosen: a === step.chosen }}>
        <span class="swatch" style:background={colors[a]}></span>
        {capital(step.options[a].label)}
        <span class="nums">{view ? percent(view.choices[a].frequency) : '–'}</span>
      </span>
    {/each}
  </div>
</div>

<style>
  .preview {
    position: fixed;
    z-index: 10;
    display: grid;
    gap: 8px;
    width: min(380px, calc(100vw - 16px));
    padding: 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--panel);
    box-shadow: var(--shadow);
    /* It never gets in the way of what is below. */
    pointer-events: none;
  }

  .head {
    display: flex;
    justify-content: space-between;
    gap: 12px;
  }

  .grid {
    aspect-ratio: 1;
  }

  .options {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 14px;
    color: var(--muted);
    font-size: 13px;
  }

  .chosen {
    color: var(--text);
    font-weight: 650;
  }
</style>
