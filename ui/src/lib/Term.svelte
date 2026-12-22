<script lang="ts">
  // A word of the glossary on screen: underlined, and explained when the mouse rests on it.
  // It leaves clicks alone, so it can sit in a form label. The glossary panel has every text
  // too, for those who do not use a mouse.
  import { onDestroy, type Snippet } from 'svelte';
  import { TERMS, type TermId } from './glossary';
  import { closeTip, help, leaveTip, showTip, type Side } from './help.svelte';

  interface Props {
    id: TermId;
    seat?: number | null; // the player this number belongs to
    side?: Side; // where the popover goes if there is room
    children: Snippet;
  }
  let { id, seat = null, side = 'left', children }: Props = $props();

  let over = false;
  onDestroy(() => {
    if (over) closeTip();
  });
</script>

{#if help.explain}
  <span
    class="term"
    role="term"
    onmouseenter={(e) => {
      over = true;
      showTip(id, seat, side, e.currentTarget);
    }}
    onmouseleave={() => {
      over = false;
      leaveTip();
    }}>{@render children()}</span>
{:else}
  <span class="plain" title={TERMS[id].short}>{@render children()}</span>
{/if}

<style>
  /* fit-content: in a form's column only the word reacts, not the whole row */
  .term, .plain { width: fit-content; }
  .term {
    cursor: help; text-underline-offset: 3px;
    text-decoration: underline dotted 1px; /* without a thickness, Chrome leaves the dots behind when the text moves */
    text-decoration-color: color-mix(in srgb, currentColor 55%, transparent);
  }
  .term:hover { text-decoration-color: var(--teal); }
</style>
