<!-- How exploitable the strategies were over time, on a logarithmic scale. -->
<script lang="ts">
  import { count, decimal, duration, exploitable } from '../lib/format';
  import type { Progress } from '../lib/types';

  let { history, target }: { history: Progress[]; target: number | null } = $props();

  /** The chart is drawn as wide as its place, so that text and lines keep their size. */
  let width = $state(560);
  const HEIGHT = 220;
  const [LEFT, RIGHT, TOP, BOTTOM] = [46, 14, 12, 26];

  const points = $derived(
    history
      .filter((p) => p.exploitability !== undefined)
      .map((p) => ({ ...p, e: Math.max(p.exploitability!, 1e-4) })),
  );
  const end = $derived(Math.max(points.at(-1)?.seconds ?? 1, 1e-3));
  const aim = $derived(target && target > 0 ? target : null);
  const scale = $derived.by(() => {
    const all = [...points.map((p) => p.e), ...(aim ? [aim] : [])];
    const low = Math.floor(Math.log10(Math.min(...all)) + 1e-9);
    const high = Math.ceil(Math.log10(Math.max(...all)) - 1e-9);
    return { low, high: Math.max(high, low + 1) };
  });
  const x = (seconds: number) => LEFT + (seconds / end) * (width - LEFT - RIGHT);
  const y = (e: number) =>
    TOP + ((scale.high - Math.log10(e)) / (scale.high - scale.low)) * (HEIGHT - TOP - BOTTOM);
  const ticks = $derived(Array.from({ length: scale.high - scale.low + 1 }, (_, i) => 10 ** (scale.low + i)));

  let nearest = $state<number | null>(null);
  const shown = $derived(nearest === null ? null : (points[nearest] ?? null));

  function point(event: PointerEvent) {
    const box = (event.currentTarget as SVGElement).getBoundingClientRect();
    const seconds = ((event.clientX - box.left - LEFT) / (width - LEFT - RIGHT)) * end;
    let best = 0;
    points.forEach(
      (p, i) => Math.abs(p.seconds - seconds) < Math.abs(points[best].seconds - seconds) && (best = i),
    );
    nearest = best;
  }
</script>

{#if points.length > 1}
  <figure>
    <figcaption>
      <h3>Exploitability, percent of the pot</h3>
    </figcaption>
    <div class="plot" bind:clientWidth={width}>
      <svg
        {width}
        height={HEIGHT}
        role="img"
        aria-label="Exploitability over time"
        onpointermove={point}
        onpointerleave={() => (nearest = null)}
      >
        {#each ticks as t (t)}
          <line class="grid" x1={LEFT} x2={width - RIGHT} y1={y(t)} y2={y(t)} />
          <text class="tick" x={LEFT - 7} y={y(t) + 4} text-anchor="end">{decimal(t, 4)}%</text>
        {/each}
        {#each [0, 0.5, 1] as part (part)}
          <text
            class="tick"
            x={x(end * part)}
            y={HEIGHT - 8}
            text-anchor={part === 0 ? 'start' : part === 1 ? 'end' : 'middle'}
          >
            {part === 0 ? '0' : duration(end * part)}
          </text>
        {/each}
        {#if aim}
          <line class="target" x1={LEFT} x2={width - RIGHT} y1={y(aim)} y2={y(aim)} />
          <text class="tick" x={LEFT + 6} y={y(aim) - 6}>target {decimal(aim, 3)}%</text>
        {/if}
        <polyline points={points.map((p) => `${x(p.seconds).toFixed(1)},${y(p.e).toFixed(1)}`).join(' ')} />
        {#if shown}
          <line class="cross" x1={x(shown.seconds)} x2={x(shown.seconds)} y1={TOP} y2={HEIGHT - BOTTOM} />
          <circle cx={x(shown.seconds)} cy={y(shown.e)} r="4.5" />
        {/if}
      </svg>
      {#if shown}
        <div class={['tip', { left: shown.seconds > end * 0.55 }]} style:left="{x(shown.seconds)}px">
          <b class="nums">{exploitable(shown.e)}</b>
          <div class="muted">after {duration(shown.seconds)}, {count(shown.steps)} iterations</div>
        </div>
      {/if}
    </div>
    <details>
      <summary>As a table</summary>
      <div class="scroll">
        <table class="data">
          <thead>
            <tr>
              <th scope="col">Time</th><th scope="col">Iterations</th><th scope="col">Exploitability</th>
            </tr>
          </thead>
          <tbody>
            {#each points as p (p.steps)}
              <tr><td>{duration(p.seconds)}</td><td>{count(p.steps)}</td><td>{exploitable(p.e)}</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
    </details>
  </figure>
{/if}

<style>
  figure {
    margin: 0;
  }

  .plot {
    position: relative;
    margin-top: 6px;
  }

  svg {
    display: block;
    touch-action: pan-y;
  }

  .grid {
    stroke: var(--line);
    stroke-width: 1;
  }

  .target {
    stroke: var(--muted);
    stroke-dasharray: 5 4;
    stroke-width: 1.5;
  }

  .cross {
    stroke: var(--muted);
    stroke-width: 1;
  }

  .tick {
    fill: var(--muted);
    font-size: 11.5px;
    font-variant-numeric: tabular-nums;
  }

  polyline {
    fill: none;
    stroke: var(--player-1);
    stroke-linejoin: round;
    stroke-width: 2;
  }

  circle {
    fill: var(--player-1);
    stroke: var(--panel);
    stroke-width: 2;
  }

  .tip {
    position: absolute;
    top: 8px;
    margin-left: 12px;
    padding: 7px 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--panel);
    font-size: 12.5px;
    pointer-events: none;
    white-space: nowrap;
  }

  .tip.left {
    margin-left: -12px;
    transform: translateX(-100%);
  }

  details {
    margin-top: 4px;
    font-size: 13px;
  }

  summary {
    color: var(--muted);
    cursor: pointer;
  }

  .scroll {
    max-height: 240px;
    overflow: auto;
  }
</style>
