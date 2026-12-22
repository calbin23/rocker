<script lang="ts" module>
  let level = 1000; // the last big blind typed in chips, at any table: the one to start from when a table goes to chips
</script>

<script lang="ts">
  // Blinds and ante of a table, typed in big blinds or in chips. The solver gets big blinds either way.
  import Term from './Term.svelte';
  import { blindsInBb, num, switchBlindUnit } from './poker';
  import type { BlindUnit, TableForm } from './types';

  interface Props {
    config: TableForm;
    small?: boolean; // for the narrow column of My hand
  }
  let { config = $bindable(), small = false }: Props = $props();

  const UNITS: BlindUnit[] = ['bb', 'chips'];
  const inChips = $derived(config.blindUnit === 'chips');
  const solved = $derived(blindsInBb(config)); // what the solver gets
  const anteHint = $derived.by(() => {
    const { ante } = solved, total = ante * config.players;
    if (!(ante > 0)) return '';
    if (inChips) return `${num(ante, 3)} × ${config.players} = ${num(total, 3)} bb`;
    return config.anteMode === 'total' ? `${num(ante, 3)} per player` : `${num(total, 3)} in total`;
  });

  const keepLevel = () => {
    if (inChips && config.bb > 0) level = config.bb;
  };
  $effect(keepLevel);

  function switchUnit() {
    keepLevel(); // another table may have set it since
    switchBlindUnit(config, level);
  }
</script>

<div class="blinds" class:small class:chips={inChips}>
  <div class="unit" role="group" aria-label="Unit of the blinds and the ante">
    Blinds and ante in
    {#each UNITS as unit}
      <button
        type="button"
        class:on={config.blindUnit === unit}
        aria-pressed={config.blindUnit === unit}
        onclick={() => config.blindUnit !== unit && switchUnit()}>{unit}</button>
    {/each}
  </div>
  <label>SB<input type="number" min="0" step={inChips ? 'any' : 0.1} bind:value={config.sb} /></label>
  <label>BB<input type="number" min="0" step="any" bind:value={config.bb} disabled={!inChips} /></label>
  <label><Term id="ante" side={small ? 'right' : 'left'}>Ante</Term><input type="number" min="0" step={inChips ? 'any' : 0.125} bind:value={config.ante} /></label>
  <label>&nbsp;
    <select bind:value={config.anteMode} aria-label="Ante in total or per player">
      <option value="total">in total</option>
      <option value="player">per player</option>
    </select>
  </label>
  {#if inChips && solved.bb}<span class="hint">{num(solved.sb, 3)} bb</span>{/if}
  {#if anteHint}<span class="hint ante">{anteHint}</span>{/if}
</div>

<style>
  .blinds { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)) 92px; gap: 4px 10px; align-items: end; font-size: 12px; color: var(--muted); }
  .unit { grid-column: 1 / -1; display: flex; align-items: center; gap: 4px; margin-bottom: 4px; }
  .unit button { font-size: 12px; padding: 3px 10px; border-radius: 12px; color: var(--text); }
  .unit button:first-of-type { margin-left: 4px; }
  .unit button.on { border-color: var(--teal); box-shadow: 0 0 0 1px var(--teal) inset; }
  label { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  input, select { width: 100%; min-width: 0; height: 30px; }
  /* Arrows that add a single chip are of no use: the room is for the digits. */
  .chips input { appearance: textfield; }
  .chips input::-webkit-inner-spin-button { appearance: none; margin: 0; }
  .hint { color: var(--faint); font-size: 11px; }
  .hint.ante { grid-column: 3 / -1; }
  .small { gap: 3px 8px; font-size: 11.5px; }
  .small :is(input, select) { height: 28px; padding: 3px 6px; }
  @media (max-width: 480px) { .blinds { column-gap: 6px; } }
</style>
