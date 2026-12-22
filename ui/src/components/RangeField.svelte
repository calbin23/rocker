<!-- A range in a form: a picture of it, the text, and a way to the editor. -->
<script lang="ts">
  import { aborted, api, reason } from '../lib/api';
  import { classCombos, gridClasses } from '../lib/cards';
  import { decimal, percent } from '../lib/format';
  import Dialog from './Dialog.svelte';
  import RangeEditor from './RangeEditor.svelte';

  interface Props {
    label: string;
    value: string;
    onchange: (value: string) => void;
  }

  let { label, value, onchange }: Props = $props();

  const id = $props.id();
  const cells = gridClasses();
  let weights = $state.raw<number[] | null>(null);
  let problem = $state('');
  let editing = $state(false);

  $effect(() => {
    const text = value;
    const controller = new AbortController();
    const timer = setTimeout(() => {
      api.rangeFromText(text, controller.signal).then(
        (a) => {
          weights = a.weights;
          problem = '';
        },
        (e) => {
          if (!aborted(e)) problem = reason(e);
        },
      );
    }, 120);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  });

  const combos = $derived(weights?.reduce((a, b) => a + b, 0) ?? 0);
  const mean = (cls: number, w: number[]) =>
    classCombos[cls].reduce((sum, c) => sum + w[c], 0) / classCombos[cls].length;
</script>

<div class="field">
  <button
    type="button"
    class="picture"
    aria-label="Edit the range of {label}"
    onclick={() => (editing = true)}
  >
    {#each cells as cls (cls)}
      <span style:opacity={weights ? 0.12 + 0.88 * mean(cls, weights) : 0.12}></span>
    {/each}
  </button>
  <div class="text">
    <label for={id} class="hidden">Range of {label}</label>
    <input
      {id}
      type="text"
      spellcheck="false"
      autocomplete="off"
      {value}
      aria-invalid={problem !== ''}
      oninput={(e) => onchange(e.currentTarget.value)}
    />
    {#if problem}
      <small class="problem" role="alert">{problem}</small>
    {:else}
      <small class="muted nums">{decimal(combos, 1)} combos, {percent(combos / 1326)} of all hands</small>
    {/if}
  </div>
  <button type="button" class="button small" onclick={() => (editing = true)}>Edit</button>
</div>

{#if editing}
  <Dialog title="Range of {label}" width={860} onclose={() => (editing = false)}>
    <RangeEditor text={value} {onchange} />
  </Dialog>
{/if}

<style>
  .field {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .picture {
    display: grid;
    flex: none;
    grid-template-columns: repeat(13, 4px);
    gap: 0;
    padding: 1px;
    overflow: hidden;
    border: 1px solid var(--line-strong);
    border-radius: 4px;
    background: var(--field);
  }

  .picture span {
    height: 4px;
    background: var(--player-1);
  }

  .text {
    display: grid;
    flex: 1;
    gap: 3px;
    min-width: 0;
  }
</style>
