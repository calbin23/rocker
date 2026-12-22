<!-- How strong the ranges are: the equity of all hands, from the best to the worst. -->
<script lang="ts">
  import { PLAYER_COLORS } from '../lib/colors';
  import { percent } from '../lib/format';
  import { buckets, distribution, equityAt } from '../lib/stats';
  import type { View } from '../lib/types';

  let { view, player }: { view: View; player: number } = $props();

  /** The chart is drawn as wide as its place, so that text and lines keep their size. */
  let width = $state(520);
  const HEIGHT = 230;
  const LEFT = 48;
  const TOP = 12;
  const RIGHT = 14;
  const BOTTOM = 30;
  const x = (share: number) => LEFT + share * (width - LEFT - RIGHT);
  const y = (equity: number) => TOP + (1 - equity) * (HEIGHT - TOP - BOTTOM);

  // Colors stay with the players; the one that is looked at is always among those shown.
  const lines = $derived.by(() => {
    const left = view.seats
      .map((s, p) => ({ seat: s, p }))
      .filter(({ seat }) => !seat.folded && seat.equity !== null);
    const others = left.filter((l) => l.p !== player).slice(0, 2);
    const shown = left.filter((l) => l.p === player || others.includes(l));
    return shown.map(({ seat, p }, i) => ({
      p,
      name: seat.name,
      color: PLAYER_COLORS[i],
      points: distribution(seat.reach, seat.hand_equity),
      parts: buckets(seat.reach, seat.hand_equity),
      mean: seat.equity,
    }));
  });
  const missing = $derived(view.seats.filter((s) => !s.folded).length - lines.length);

  let at = $state<number | null>(null);

  function point(event: PointerEvent) {
    const box = (event.currentTarget as SVGElement).getBoundingClientRect();
    const share = (event.clientX - box.left - LEFT) / (width - LEFT - RIGHT);
    at = Math.min(Math.max(share, 0), 1);
  }

  const NAMES = ['80–100%', '60–80%', '40–60%', '20–40%', '0–20%'];
</script>

{#if lines.length < 2}
  <p class="muted hint">Equities are not known here.</p>
{:else}
  <div class="legend">
    {#each lines as line (line.p)}
      <span>
        <span class="key" style:background={line.color}></span>{line.name}
        <b class="nums">{percent(line.mean ?? 0)}</b>
      </span>
    {/each}
    {#if missing > 0}<span class="muted">{missing} more not shown</span>{/if}
  </div>
  <div class="plot" bind:clientWidth={width}>
    <svg
      {width}
      height={HEIGHT}
      role="img"
      aria-label="Equity of the hands of each range, best to worst"
      onpointermove={point}
      onpointerleave={() => (at = null)}
    >
      {#each [0, 0.25, 0.5, 0.75, 1] as e (e)}
        <line class="grid" x1={LEFT} x2={width - RIGHT} y1={y(e)} y2={y(e)} />
        <text class="tick" x={LEFT - 7} y={y(e) + 4} text-anchor="end">{e * 100}%</text>
      {/each}
      {#each [0, 0.25, 0.5, 0.75, 1] as s (s)}
        <text
          class="tick"
          x={x(s)}
          y={HEIGHT - 12}
          text-anchor={s === 0 ? 'start' : s === 1 ? 'end' : 'middle'}
        >
          {s === 0 ? 'best hands' : s === 1 ? 'worst' : `${s * 100}%`}
        </text>
      {/each}
      {#each lines as line (line.p)}
        <polyline
          points={line.points.map((q) => `${x(q.share).toFixed(1)},${y(q.equity).toFixed(1)}`).join(' ')}
          style:stroke={line.color}
        />
      {/each}
      {#if at !== null}
        <line class="cross" x1={x(at)} x2={x(at)} y1={TOP} y2={HEIGHT - BOTTOM} />
        {#each lines as line (line.p)}
          {const e = $derived(equityAt(line.points, at))}
          {#if e !== null}<circle cx={x(at)} cy={y(e)} r="4.5" style:fill={line.color} />{/if}
        {/each}
      {/if}
    </svg>
    {#if at !== null}
      <div class={['tip', { left: at > 0.55 }]} style:left="{x(at)}px">
        {#each lines as line (line.p)}
          <div>
            <b class="nums">{percent(equityAt(line.points, at) ?? 0)}</b>
            <span class="key" style:background={line.color}></span>{line.name}
          </div>
        {/each}
        <div class="muted">top {percent(at, 0)} of the range</div>
      </div>
    {/if}
  </div>
  <table class="data">
    <thead>
      <tr>
        <th scope="col">Hands with equity of</th>
        {#each lines as line (line.p)}<th scope="col">{line.name}</th>{/each}
      </tr>
    </thead>
    <tbody>
      {#each NAMES as name, i (name)}
        <tr>
          <td>{name}</td>
          {#each lines as line (line.p)}<td>{percent(line.parts[i])}</td>{/each}
        </tr>
      {/each}
    </tbody>
  </table>
{/if}

<style>
  .hint {
    padding: 14px;
  }

  .legend {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 18px;
    padding: 10px 12px 2px;
  }

  .key {
    display: inline-block;
    width: 14px;
    height: 3px;
    margin-right: 6px;
    border-radius: 2px;
    vertical-align: middle;
  }

  .plot {
    position: relative;
  }

  svg {
    display: block;
    touch-action: pan-y;
  }

  .grid {
    stroke: var(--line);
    stroke-width: 1;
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
    stroke-linejoin: round;
    stroke-width: 2;
  }

  circle {
    stroke: var(--panel);
    stroke-width: 2;
  }

  .tip {
    position: absolute;
    top: 10px;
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

  .tip .key {
    margin: 0 4px 0 6px;
  }
</style>
