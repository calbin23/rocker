<script lang="ts">
  // The actions to choose from, in the colours of the grid. With the solver's numbers: how often
  // it takes each one, and what each one costs compared with the best.
  import { words } from './advice';
  import { actionColor, num, pct } from './poker';
  import type { NodeAction, Unit } from './types';

  interface Props {
    actions: NodeAction[];
    freqs?: number[] | null;
    costs?: number[] | null; // of one hand; a whole range has no best action
    unit?: Unit; // of the costs
    best?: number | null;
    picked?: number | null;
    keys?: boolean; // show which number key picks which action
    onPick?: ((index: number) => void) | null; // null: only to look at
  }
  let { actions, freqs = null, costs = null, unit = 'bb', best = null, picked = null, keys = false, onPick = null }: Props = $props();

  const cost = (i: number) => (i === best ? '✓ best' : costs![i] < (unit === 'bb' ? 0.005 : 0.0005) ? 'same' : `−${unit === 'bb' ? `${num(costs![i])} bb` : num(costs![i], 3)}`);
</script>

<div class="choices">
  {#each actions as a, i}
    <button
      class="choice"
      class:best={i === best}
      class:off={best !== null && i !== best && i !== picked}
      class:picked={i === picked}
      style="--c:{actionColor(a)}"
      disabled={!onPick}
      onclick={() => onPick?.(i)}
    >
      <span class="name">{words(a)}</span>
      <span class="under num">
        {#if freqs}<b>{pct(freqs[i], 0)}</b>{/if}
        {#if costs && best !== null}<span>{cost(i)}</span>
        {:else if keys}<kbd>{i + 1}</kbd>{/if}
      </span>
      {#if i === picked}<span class="yours">your choice</span>{/if}
      {#if freqs}<span class="bar"><i style="width:{freqs[i] * 100}%"></i></span>{/if}
    </button>
  {/each}
</div>

<style>
  .choices { display: grid; grid-auto-flow: column; grid-auto-columns: minmax(0, 1fr); gap: 6px; }
  .choice {
    position: relative; min-height: 66px; padding: 8px 10px 11px; display: flex; flex-direction: column; justify-content: space-between; gap: 5px;
    text-align: left; color: #fff; background: var(--c); border: 2px solid transparent; border-radius: 6px;
  }
  .choice:hover:not(:disabled) { background: var(--c); border-color: transparent; filter: brightness(1.12); }
  .choice:disabled { opacity: 1; }
  .choice.off { opacity: 0.55; }
  .choice.best { border-color: #fff; }
  .choice.picked { border-color: #fff; border-style: dashed; opacity: 1; }
  .choice.best.picked { border-style: solid; }
  .name { font-weight: 700; font-size: 13px; line-height: 1.2; }
  .under { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: baseline; gap: 0 6px; font-size: 12px; min-height: 18px; }
  .under b { font-size: 15px; }
  kbd { font: inherit; font-size: 10.5px; min-width: 17px; text-align: center; border-radius: 3px; background: rgba(0, 0, 0, 0.25); }
  .bar { position: absolute; left: 0; right: 0; bottom: 0; height: 4px; background: rgba(0, 0, 0, 0.35); border-radius: 0 0 4px 4px; overflow: hidden; }
  .bar i { display: block; height: 100%; background: rgba(255, 255, 255, 0.85); }
  .yours {
    position: absolute; top: -9px; right: 6px; padding: 0 6px; border-radius: 8px; font-size: 10px; font-weight: 700; line-height: 15px;
    background: #fff; color: #17171b;
  }
</style>
