<script lang="ts">
  // The short explanation of a term and its example, as shown in the popover and the glossary.
  import { TERMS, example, type Here, type TermId } from './glossary';
  import { ACTION_COLORS } from './poker';
  import type { ActionColor } from './types';

  interface Props {
    id: TermId;
    here: Here;
  }
  let { id, here }: Props = $props();

  const text = $derived(example(id, here));
  const COLOURS: [ActionColor, string][] = [
    ['bet-m', 'Bet or raise (lighter = smaller)'],
    ['allin', 'All-in'],
    ['call', 'Check or call'],
    ['fold', 'Fold'],
  ];
</script>

<p>{TERMS[id].short}</p>
{#if id === 'grid'}
  <ul>
    {#each COLOURS as [color, label]}<li><span class="dot" style="background:{ACTION_COLORS[color]}"></span>{label}</li>{/each}
  </ul>
{/if}
{#if id === 'evGrid'}
  <ul>
    <li><span class="dot" style="background:var(--heat-high)"></span>Gains</li>
    <li><span class="dot" style="background:var(--cold)"></span>Loses</li>
  </ul>
{/if}
{#if text}
  <div class="example"><span class="from">From your solve</span>{text}</div>
{/if}

<style>
  p { margin: 0; }
  ul { list-style: none; margin: 6px 0 0; padding: 0; display: grid; grid-template-columns: auto 1fr; gap: 3px 14px; font-size: 11.5px; }
  .dot { display: inline-block; width: 9px; height: 9px; border-radius: 2px; margin-right: 6px; }
  .example {
    margin-top: 8px; padding: 6px 9px; border-left: 2px solid var(--teal); border-radius: 0 4px 4px 0;
    background: color-mix(in srgb, var(--teal) 10%, transparent); font-variant-numeric: tabular-nums;
  }
  .from { display: block; font-size: 10px; font-weight: 700; color: var(--teal); margin-bottom: 1px; }
</style>
