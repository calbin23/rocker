<!-- The 169 kinds of starting hands: how they are played, or what they are worth. -->
<script module lang="ts">
  export type Mode = 'strategy' | 'ev' | 'equity' | 'range';
</script>

<script lang="ts">
  import { cellName, gridClasses } from '../lib/cards';
  import { drawOrder } from '../lib/colors';
  import { percent, value } from '../lib/format';
  import type { Group } from '../lib/stats';
  import type { Offer, Unit } from '../lib/types';

  interface Props {
    /** One per class, in the order of the solver. */
    groups: Group[];
    options: Offer[];
    colors: string[];
    mode: Mode;
    /** Write the value of every hand into its cell. */
    values?: boolean;
    /** Show only one of the options. */
    only?: number | null;
    unit: Unit;
    selected: number | null;
    onselect: (cls: number | null) => void;
    onpoint: (cls: number | null) => void;
    /** Older numbers are shown while new ones are on their way. */
    stale?: boolean;
  }

  let {
    groups,
    options,
    colors,
    mode,
    values = false,
    only = null,
    unit,
    selected,
    onselect,
    onpoint,
    stale = false,
  }: Props = $props();

  const cells = gridClasses();
  let grid: HTMLDivElement;
  /** The cell that the keyboard gets to first. */
  let focused = $state(0);

  const most = $derived(Math.max(...groups.map((g) => g.reach), 1e-9));
  const highest = $derived(Math.max(...groups.map((g) => Math.abs(g.ev ?? 0)), 1e-9));
  const order = $derived(drawOrder(options));

  /** Colored stripes, one per option, as wide as it is frequent. */
  function stripes(group: Group): string {
    const stops: string[] = [];
    let at = 0;
    for (const a of order) {
      if (only !== null && a !== only) continue;
      const end = at + group.actions[a] * 100;
      stops.push(`${colors[a]} ${at.toFixed(1)}% ${end.toFixed(1)}%`);
      at = end;
    }
    if (at < 99.9) stops.push(`transparent ${at.toFixed(1)}%`);
    return `linear-gradient(to right, ${stops.join(', ')})`;
  }

  function heat(group: Group): { fill: string; strong: boolean } {
    const x = mode === 'ev' ? group.ev : group.equity;
    if (x === null) return { fill: 'transparent', strong: false };
    // Differences between small values matter as much as those between large ones.
    const t = mode === 'ev' ? Math.sqrt(Math.abs(x) / highest) : x;
    const end = x < 0 ? 'var(--cold)' : 'var(--heat-high)';
    // Where dark text begins to be easier to read than light text on these colors.
    const bright = x < 0 ? 0.9 : 0.62;
    return {
      fill: `color-mix(in oklab, ${end} ${(t * 100).toFixed(0)}%, var(--heat-low))`,
      strong: t > bright,
    };
  }

  function note(group: Group): string {
    if (group.combos === 0) return '';
    if (mode === 'equity') return group.equity === null ? '' : (group.equity * 100).toFixed(0);
    if (mode === 'range') return group.reach < 0.995 ? (group.reach * 100).toFixed(0) : '';
    if (mode !== 'ev' && !values) return '';
    if (group.ev === null) return '';
    return Math.abs(group.ev) >= 100 ? group.ev.toFixed(0) : value(group.ev, unit);
  }

  function describe(cls: number, name: string): string {
    const g = groups[cls];
    if (g.combos === 0) return `${name}: not in the range`;
    const actions = order
      .filter((a) => g.actions[a] > 0)
      .map((a) => `${options[a].label} ${percent(g.actions[a])}`);
    return `${name}: ${actions.join(', ') || `in the range ${percent(g.reach)}`}`;
  }

  function move(event: KeyboardEvent) {
    const steps: Record<string, number> = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -13, ArrowDown: 13 };
    const step = steps[event.key];
    if (step === undefined) return;
    // Arrow keys belong to the grid while it has the focus.
    event.preventDefault();
    event.stopPropagation();
    const next = focused + step;
    const sameRow = Math.floor(next / 13) === Math.floor(focused / 13);
    if (next < 0 || next > 168 || (Math.abs(step) === 1 && !sameRow)) return;
    focused = next;
    (grid.children[next] as HTMLElement).focus();
    if (selected !== null) onselect(cells[next]);
  }
</script>

<div
  class={['matrix', { stale }]}
  role="group"
  aria-label="Starting hands"
  bind:this={grid}
  onmouseleave={() => onpoint(null)}
>
  {#each cells as cls, i (cls)}
    {const name = $derived(cellName(Math.floor(i / 13), i % 13))}
    {const group = $derived(groups[cls])}
    {const off = $derived(group.combos === 0)}
    {const look = $derived(mode === 'ev' || mode === 'equity' ? heat(group) : null)}
    <button
      type="button"
      class={{ off, heat: look !== null, strong: look?.strong }}
      aria-label={describe(cls, name)}
      aria-pressed={selected === cls}
      tabindex={i === focused ? 0 : -1}
      onmouseenter={() => onpoint(cls)}
      onfocus={() => {
        focused = i;
        onpoint(cls);
      }}
      onkeydown={move}
      onclick={() => onselect(selected === cls ? null : cls)}
    >
      {#if !off}
        <span
          class="fill"
          style:height="{look ? 100 : Math.max((group.reach / most) * 100, 4)}%"
          style:background={look ? look.fill : mode === 'range' ? 'var(--range)' : stripes(group)}
        ></span>
      {/if}
      <span class="name">{name}</span>
      <span class="note">{note(group)}</span>
    </button>
  {/each}
</div>

<style>
  .matrix {
    display: grid;
    grid-template-columns: repeat(13, minmax(0, 1fr));
    gap: 2px;
    container-type: inline-size;
    user-select: none;
  }

  .stale {
    opacity: 0.55;
  }

  button {
    position: relative;
    display: block;
    aspect-ratio: 1;
    padding: 0;
    overflow: hidden;
    border: 0;
    border-radius: 3px;
    background: var(--cell);
    color: #fff;
    line-height: 1.1;
    text-shadow:
      0 0 2px rgb(0 0 0 / 85%),
      0 1px 1px rgb(0 0 0 / 70%);
  }

  button.off {
    background: var(--cell-off);
    color: var(--cell-off-text);
    text-shadow: none;
  }

  button.heat:not(.off) {
    color: var(--heat-text);
    text-shadow: none;
  }

  button.heat.strong {
    color: #0c0a05;
  }

  button:hover {
    box-shadow: inset 0 0 0 1.5px var(--strong);
  }

  button:hover .fill {
    opacity: 0.9;
  }

  button[aria-pressed='true'],
  button:focus-visible {
    z-index: 1;
    outline: 2px solid var(--strong);
    outline-offset: 0;
  }

  .fill {
    position: absolute;
    inset: auto 0 0;
  }

  .name,
  .note {
    position: absolute;
    pointer-events: none;
  }

  .name {
    top: 6%;
    left: 8%;
    font-size: clamp(9px, 2.05cqw, 14px);
    font-weight: 650;
  }

  .note {
    right: 7%;
    bottom: 6%;
    font-size: clamp(8px, 1.65cqw, 11.5px);
    font-variant-numeric: tabular-nums;
  }
</style>
