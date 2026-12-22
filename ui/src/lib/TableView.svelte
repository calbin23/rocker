<script lang="ts">
  import Felt from './Felt.svelte';
  import Term from './Term.svelte';
  import { evText, fmtBytes, fmtIters, num, pct } from './poker';
  import type { NodeResponse, StatusResponse } from './types';

  interface Props {
    node: NodeResponse;
    status: StatusResponse | null;
  }
  let { node, status }: Props = $props();

  type Tab = 'overview' | 'table' | 'equity';
  let tab = $state<Tab>('table');

  const live = $derived(node.players.filter((p) => !p.folded));
  const none = $derived(node.pending ? '…' : '–'); // on its way, or unknown
  const fmtSigned = (x: number | null | undefined) => (x == null ? none : evText(x, node.unit));
</script>

<section class="panel">
  <div class="tabs">
    <button class:on={tab === 'overview'} onclick={() => (tab = 'overview')}>Overview</button>
    <button class:on={tab === 'table'} onclick={() => (tab = 'table')}>Table</button>
    <button class:on={tab === 'equity'} onclick={() => (tab = 'equity')}>Equity chart</button>
  </div>

  {#if tab === 'table'}
    <div class="split">
      <Felt {node} />

      <div class="stats" data-beside>
        {#each live as p}
          <div class="stat" class:actor={p.isActor}>
            <div class="shead"><Term id="positions">{p.position}</Term>{#if p.isActor}<span class="tag">to act</span>{/if}</div>
            <div class="kv">
              <span><Term id="ev" seat={p.seat}>EV</Term></span><b class="num">{fmtSigned(p.ev)}</b>
              <span><Term id="equity" seat={p.seat}>Equity</Term></span><b class="num">{p.equity == null ? none : pct(p.equity)}</b>
              <span><Term id="eqr" seat={p.seat}>EQR</Term></span><b class="num">{p.eqr == null ? none : pct(p.eqr, 0)}</b>
              <span><Term id="combos" seat={p.seat}>Combos</Term></span><b class="num teal">{num(p.rangeCombos, 1)}</b>
            </div>
          </div>
        {/each}
      </div>
    </div>
  {:else if tab === 'overview'}
    <div class="overview">
      <div><span>Node</span><b>{node.type} · {node.streetName}</b></div>
      <div><span>Pot</span><b class="num">{num(node.pot)} bb</b></div>
      {#if status?.tree}
        <div><span><Term id="cfr">Algorithm</Term></span><b>{status.tree.algorithm}</b></div>
        <div><span><Term id="buckets" side="above">Abstraction</Term></span><b>{status.tree.abstraction}</b></div>
        <div><span><Term id="tree">Tree</Term></span><b class="num">{status.tree.nodes} nodes{#if status.tree.decisionNodes !== null}{` · ${status.tree.decisionNodes} decisions`}{/if}</b></div>
      {/if}
      {#if status}
        <div><span><Term id="iterations" side="above">Iterations</Term></span><b class="num">{fmtIters(status.iteration)}{#if status.state === 'running'}{` · ${pct(status.progress, 0)} done`}{/if}</b></div>
        <div><span>Solve time</span><b class="num">{(status.elapsedMs / 1000).toFixed(1)} s · {Math.round(status.itersPerSec)} it/s</b></div>
        {#if status.memoryMB !== null}<div><span>Memory</span><b class="num">{fmtBytes(status.memoryMB * 2 ** 20)}</b></div>{/if}
      {/if}
    </div>
  {:else}
    <div class="placeholder muted">Equity distribution chart: planned (see roadmap).</div>
  {/if}
</section>

<style>
  .panel { background: var(--panel); border: 1px solid var(--border); border-radius: 6px; display: flex; flex-direction: column; min-height: 0; }
  .tabs { display: flex; gap: 2px; padding: 5px 6px; border-bottom: 1px solid var(--border); }
  .tabs button { border: none; background: transparent; font-size: 12px; padding: 4px 10px; color: var(--muted); font-weight: 600; }
  .tabs button.on { background: var(--panel-3); color: var(--text); }
  .split { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr) 190px; gap: 8px; padding: 8px; }

  .stats { display: flex; flex-direction: column; gap: 6px; overflow-y: auto; min-height: 0; }
  .stat { background: #17171b; border: 1px solid var(--border-soft); border-radius: 5px; padding: 6px 8px; }
  .stat.actor { border-color: var(--teal); }
  .shead { font-weight: 700; font-size: 12px; margin-bottom: 3px; display: flex; gap: 6px; align-items: center; }
  .tag { font-size: 9px; background: var(--teal); color: #062b28; padding: 0 5px; border-radius: 3px; }
  .kv { display: grid; grid-template-columns: auto 1fr auto 1fr; gap: 1px 8px; font-size: 11px; }
  .kv span { color: var(--muted); }
  .kv b { text-align: right; }
  .teal { color: var(--teal); }

  .overview { padding: 10px 12px; display: grid; grid-template-columns: 1fr 1fr; gap: 8px 16px; font-size: 12px; }
  .overview div { display: flex; flex-direction: column; gap: 2px; }
  .overview span { color: var(--muted); font-size: 11px; }
  .placeholder { padding: 40px; text-align: center; }
</style>
