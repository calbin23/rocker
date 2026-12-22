<!-- A range as a grid to paint on, and as text. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { aborted, api, reason } from '../lib/api';
  import { cellName, classCombos, gridClasses } from '../lib/cards';
  import { decimal, percent } from '../lib/format';

  interface Props {
    text: string;
    onchange: (text: string) => void;
  }

  let { text, onchange }: Props = $props();

  const cells = gridClasses();
  let weights = $state.raw<number[]>(Array(1326).fill(0));
  let typed = $state(untrack(() => text));
  let problem = $state('');
  let brush = $state(100);
  /** Weight that is being painted while the button is held down. */
  let painting: number | null = null;

  const mean = (cls: number) =>
    classCombos[cls].reduce((sum, c) => sum + weights[c], 0) / classCombos[cls].length;
  const combos = $derived(weights.reduce((a, b) => a + b, 0));

  // The text was changed by hand: read it.
  let reading: AbortController | null = null;
  async function read(value: string) {
    reading?.abort();
    reading = new AbortController();
    try {
      weights = (await api.rangeFromText(value, reading.signal)).weights;
      problem = '';
      onchange(value);
    } catch (e) {
      if (!aborted(e)) problem = reason(e);
    }
  }
  void read(untrack(() => text));

  // The grid was changed: write it down.
  let writing = 0;
  function paint(cls: number, weight: number) {
    const next = [...weights];
    for (const c of classCombos[cls]) next[c] = weight;
    set(next);
  }

  function set(next: number[]) {
    weights = next;
    clearTimeout(writing);
    writing = window.setTimeout(async () => {
      try {
        typed = (await api.rangeFromWeights(next)).text;
        problem = '';
        onchange(typed);
      } catch (e) {
        problem = reason(e);
      }
    }, 60);
  }

  function begin(cls: number) {
    const weight = brush / 100;
    painting = Math.abs(mean(cls) - weight) < 1e-6 ? 0 : weight;
    paint(cls, painting);
  }

  const every = (test: (row: number, col: number) => boolean) => {
    const next = [...weights];
    cells.forEach(
      (cls, i) =>
        test(Math.floor(i / 13), i % 13) && classCombos[cls].forEach((c) => (next[c] = brush / 100)),
    );
    set(next);
  };
</script>

<svelte:window onpointerup={() => (painting = null)} />

<div class="editor">
  <div
    class="grid"
    role="group"
    aria-label="Hands"
    onpointermove={(e) => {
      if (painting === null) return;
      const under = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-class]');
      const cls = Number(under?.dataset.class ?? -1);
      if (cls >= 0 && Math.abs(mean(cls) - painting) > 1e-6) paint(cls, painting);
    }}
  >
    {#each cells as cls, i (cls)}
      {const weight = $derived(mean(cls))}
      {const name = $derived(cellName(Math.floor(i / 13), i % 13))}
      <button
        type="button"
        data-class={cls}
        aria-label="{name} {percent(weight, 0)}"
        aria-pressed={weight > 0}
        onpointerdown={(e) => {
          e.currentTarget.releasePointerCapture(e.pointerId);
          begin(cls);
        }}
        onkeydown={(e) => {
          if (e.key !== 'Enter' && e.key !== ' ') return;
          e.preventDefault();
          begin(cls);
          painting = null;
        }}
      >
        <span class="fill" style:height="{weight * 100}%"></span>
        <span class="name">{name}</span>
      </button>
    {/each}
  </div>
  <div class="side">
    <label>
      Weight to paint
      <span class="row">
        <input type="range" min="5" max="100" step="5" bind:value={brush} /><b class="nums">{brush}%</b>
      </span>
    </label>
    <div class="quick">
      <button type="button" class="button small" onclick={() => set(Array(1326).fill(brush / 100))}>
        All
      </button>
      <button type="button" class="button small" onclick={() => set(Array(1326).fill(0))}>None</button>
      <button type="button" class="button small" onclick={() => every((r, c) => r === c)}>Pairs</button>
      <button type="button" class="button small" onclick={() => every((r, c) => r < 5 && c < 5)}>
        Broadways
      </button>
      <button type="button" class="button small" onclick={() => every((r, c) => r === 0 && c > 0)}>
        Suited aces
      </button>
      <button type="button" class="button small" onclick={() => every((r, c) => c === r + 1 && r > 2)}>
        Suited connectors
      </button>
    </div>
    <p class="nums"><b>{decimal(combos, 1)}</b> combos, {percent(combos / 1326)} of all hands</p>
    <label class="text">
      As text
      <textarea
        rows="6"
        spellcheck="false"
        value={typed}
        aria-invalid={problem !== ''}
        oninput={(e) => {
          typed = e.currentTarget.value;
          void read(typed);
        }}></textarea>
    </label>
    {#if problem}
      <p class="problem" role="alert">{problem}</p>
    {:else}
      <p class="muted small">For example 77+, ATs+, KQo:0.5, T9s-65s, AhKh</p>
    {/if}
  </div>
</div>

<style>
  .editor {
    display: grid;
    grid-template-columns: minmax(0, 1.5fr) minmax(200px, 1fr);
    gap: 16px;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(13, minmax(0, 1fr));
    gap: 2px;
    align-content: start;
    touch-action: none;
    user-select: none;
  }

  .grid button {
    position: relative;
    aspect-ratio: 1;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: 3px;
    background: var(--cell);
    color: #fff;
    font-size: min(11px, 2.4vw);
    font-weight: 600;
    text-shadow: 0 0 2px rgb(0 0 0 / 85%);
  }

  .grid button:focus-visible {
    z-index: 1;
  }

  .fill {
    position: absolute;
    inset: auto 0 0;
    background: var(--player-1);
  }

  .name {
    position: relative;
  }

  .side {
    display: grid;
    align-content: start;
    gap: 12px;
  }

  .side label {
    display: grid;
    gap: 5px;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .row input {
    flex: 1;
    min-width: 0;
  }

  .row b {
    min-width: 3em;
    text-align: right;
  }

  .quick {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  textarea {
    font-size: 13px;
    resize: vertical;
  }

  .small {
    font-size: 13px;
  }

  @media (max-width: 640px) {
    .editor {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
