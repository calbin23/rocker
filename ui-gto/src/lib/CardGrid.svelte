<script lang="ts">
  // The 52 cards, to pick some from.
  import CardBadge from './CardBadge.svelte';
  import { RANKS, SUITS } from './poker';

  interface Props {
    picked: string[];
    open: (card: string) => boolean; // can it be picked?
    onPick: (card: string) => void;
    small?: boolean;
  }
  let { picked, open, onPick, small = false }: Props = $props();
</script>

<div class="grid" class:small>
  {#each SUITS as s}
    {#each RANKS as r}
      {@const c = r + s}
      <button class="slot" class:sel={picked.includes(c)} disabled={!open(c)} onclick={() => onPick(c)} aria-label="Card {c}"
        ><CardBadge card={c} size={small ? 'sm' : 'md'} /></button>
    {/each}
  {/each}
</div>

<style>
  .grid { display: grid; grid-template-columns: repeat(13, 1fr); gap: 5px; }
  .slot { padding: 3px; background: transparent; border: 1px solid transparent; display: flex; justify-content: center; }
  .slot:hover:not(:disabled) { border-color: var(--teal); background: transparent; }
  .slot.sel { border-color: var(--teal); background: rgba(46, 196, 182, 0.15); }
  .slot:disabled { opacity: 0.15; }
  .small { gap: 2px; grid-template-columns: repeat(13, minmax(0, 1fr)); }
  .small .slot { padding: 0; border-radius: 4px; }
  .small .slot :global(.card) { width: 100%; min-width: 0; height: 24px; padding: 0; letter-spacing: -0.4px; }
</style>
