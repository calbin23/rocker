<script lang="ts">
  import CardBadge from './CardBadge.svelte';
  import Term from './Term.svelte';
  import { num, pct } from './poker';
  import type { NodeResponse } from './types';

  interface Props {
    node: NodeResponse;
    onBack: () => void;
  }
  let { node, onBack }: Props = $props();

  const t = $derived(node.terminal!);
  const showdown = $derived(t.kind === 'showdown');
  const handText = (hs?: { category: string; pct: number }[]) =>
    (hs ?? []).slice(0, 3).map((h) => `${h.category} ${pct(h.pct)}`).join(' · ');
</script>

<div class="terminal">
  <div class="head">
    <div>
      <h2>{showdown ? 'Showdown' : 'Hand over'}</h2>
      <p class="muted">{t.text}</p>
    </div>
    <div class="board">
      {#each node.board as c}<CardBadge card={c} />{/each}
      {#if showdown && !t.boardComplete}<span class="muted small"><Term id="runout" side="above">runout</Term> averaged</span>{/if}
    </div>
  </div>

  <table>
    <thead>
      <tr>
        <th>Seat</th><th>Put in</th><th>Won</th><th>Net</th>
        {#if showdown}<th><Term id="equity" side="above">Equity</Term></th><th>Made hands</th>{/if}
      </tr>
    </thead>
    <tbody>
      {#each t.payoffs as p}
        <tr class:out={p.folded} class:win={p.net > 0}>
          <td>{p.position}{#if p.folded}<span class="tag">folded</span>{/if}</td>
          <td>{num(p.contributed)}</td>
          <td>{num(p.won)}</td>
          <td class="net">{p.net > 0 ? '+' : ''}{num(p.net)}</td>
          {#if showdown}
            <td>{p.equity == null ? '—' : pct(p.equity)}</td>
            <td class="hands">{handText(p.hands)}</td>
          {/if}
        </tr>
      {/each}
    </tbody>
  </table>

  {#if showdown && t.winningHands?.length}
    <p class="small">Winning hands: <span class="muted">{handText(t.winningHands)}</span></p>
  {/if}
  <p class="small muted">
    {showdown
      ? 'Expected results for the ranges that reach this showdown (bb). Won/Net are averaged over hands and any undealt cards.'
      : 'Chips in bb.'}
  </p>
  <button onclick={onBack}>← Back one step</button>
</div>

<style>
  .terminal { background: var(--panel); border: 1px solid var(--border); border-radius: 8px; padding: 20px 24px; min-width: 460px; max-width: 760px; }
  .head { display: flex; justify-content: space-between; gap: 16px; margin-bottom: 12px; }
  h2 { margin: 0 0 4px; font-size: 17px; }
  p { margin: 0 0 10px; }
  .board { display: flex; gap: 4px; align-items: center; }
  table { width: 100%; border-collapse: collapse; font-size: 12.5px; margin-bottom: 12px; }
  th { text-align: left; font-weight: 500; color: var(--muted, #8a8a95); padding: 4px 8px; border-bottom: 1px solid var(--border); }
  td { padding: 6px 8px; border-bottom: 1px solid #26262c; font-variant-numeric: tabular-nums; }
  tr.out td { opacity: 0.5; }
  tr.win .net { color: var(--check); }
  .net { color: #ff9aa8; }
  .hands { color: #b8b8c2; font-size: 11.5px; }
  .tag { margin-left: 6px; font-size: 10px; padding: 1px 5px; border-radius: 3px; background: #2a2a31; }
  .small { font-size: 11.5px; }
</style>
