<script lang="ts">
  import CardBadge from './CardBadge.svelte';
  import Term from './Term.svelte';
  import { actionColor, evText, num, pct } from './poker';
  import type { ComboInfo, MatrixCell, NodeAction, Unit } from './types';

  interface Props {
    cell: MatrixCell | null;
    combos: ComboInfo[]; // combos of the selected class still in range
    actions: NodeAction[];
    unit: Unit;
    pending?: boolean; // the EVs are on their way
  }
  let { cell, combos, actions, unit, pending = false }: Props = $props();

  type Tab = 'hands' | 'summary';
  let tab = $state<Tab>('hands');
  const order = $derived(actions.map((_, i) => i).reverse());
  const none = $derived(pending ? '…' : '–');
  const fmt = (x: number | null | undefined) => (x == null ? none : evText(x, unit));
</script>

<section class="panel">
  <div class="tabs">
    <button class:on={tab === 'hands'} onclick={() => (tab = 'hands')}>Hands</button>
    <button class:on={tab === 'summary'} onclick={() => (tab = 'summary')}>Summary</button>
    <button disabled title="Planned">Filters</button>
    <button disabled title="Planned">Blockers</button>
    <span class="spacer"></span>
    {#if cell}<span class="hand">{cell.hand}</span>{/if}
  </div>

  <div class="body">
    {#if !cell}
      <div class="hint muted">Hover or click a hand in the matrix.</div>
    {:else if !combos.length}
      <div class="hint muted">{cell.hand} is not in this player's range here.</div>
    {:else if tab === 'hands'}
      <div class="grid">
        {#each combos as c}
          <div class="combo">
            <div class="stripes">
              {#each order as i}{#if c.freqs[i] > 0.0005}<div style="flex-grow:{c.freqs[i]};background:{actionColor(actions[i])}"></div>{/if}{/each}
            </div>
            <div class="content">
              <div class="ctop">
                <span class="cards"><CardBadge card={c.combo.slice(0, 2)} size="sm" /><CardBadge card={c.combo.slice(2, 4)} size="sm" /></span>
                <span class="evh"><Term id="ev" side="above">EV</Term> {fmt(c.ev)}</span>
              </div>
              {#each order as i}
                <div class="crow">
                  <span>{actions[i].label}</span>
                  <span class="num">{pct(c.freqs[i], 0)}</span>
                  <span class="num">{fmt(c.evs?.[i])}</span>
                </div>
              {/each}
            </div>
          </div>
        {/each}
      </div>
    {:else}
      <table>
        <thead>
          <tr><th>Action</th><th><Term id="frequency" side="above">Freq</Term></th><th><Term id="combos" side="above">Combos</Term></th><th><Term id="ev" side="above">EV</Term></th></tr>
        </thead>
        <tbody>
          {#each order as i}
            {@const w = combos.reduce((s, c) => s + c.weight, 0)}
            <tr>
              <td><span class="dot" style="background:{actionColor(actions[i])}"></span>{actions[i].label}</td>
              <td class="num">{pct(cell.freqs?.[i])}</td>
              <td class="num">{num((cell.freqs?.[i] ?? 0) * w, 2)}</td>
              <td class="num">{fmt(cell.evs?.[i])}</td>
            </tr>
          {/each}
        </tbody>
        <tfoot><tr><td>Total</td><td class="num">{pct(cell.weight, 0)} <Term id="weight" side="above">wt</Term></td><td class="num">{num(combos.reduce((s, c) => s + c.weight, 0), 2)}</td><td class="num">{fmt(cell.ev)}</td></tr></tfoot>
      </table>
    {/if}
  </div>
</section>

<style>
  .panel { background: var(--panel); border: 1px solid var(--border); border-radius: 6px; display: flex; flex-direction: column; min-height: 0; }
  .tabs { display: flex; gap: 2px; padding: 5px 6px; border-bottom: 1px solid var(--border); align-items: center; }
  .tabs button { border: none; background: transparent; font-size: 12px; padding: 4px 10px; color: var(--muted); font-weight: 600; }
  .tabs button.on { background: var(--panel-3); color: var(--text); }
  .spacer { flex: 1; }
  .hand { font-weight: 800; font-size: 14px; padding-right: 6px; }
  .body { flex: 1; min-height: 0; overflow-y: auto; padding: 6px; }
  .hint { padding: 24px; text-align: center; }

  .grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 4px; }
  .combo { position: relative; border-radius: 4px; overflow: hidden; min-height: 96px; }
  .stripes { position: absolute; inset: 0; display: flex; }
  .stripes div { height: 100%; flex-basis: 0; }
  .content { position: relative; padding: 5px 7px; display: flex; flex-direction: column; gap: 1px; color: #fff; text-shadow: 0 1px 2px rgba(0, 0, 0, 0.75); }
  .ctop { display: flex; justify-content: space-between; align-items: center; margin-bottom: 3px; }
  .cards { display: flex; gap: 2px; }
  .evh { font-size: 10.5px; font-weight: 700; }
  .crow { display: grid; grid-template-columns: 1fr 38px 48px; font-size: 12.5px; font-weight: 600; }
  .crow span:nth-child(n + 2) { text-align: right; }

  table { width: 100%; border-collapse: collapse; font-size: 12px; }
  th, td { padding: 5px 6px; text-align: right; border-bottom: 1px solid var(--border-soft); }
  th:first-child, td:first-child { text-align: left; }
  th { color: var(--muted); font-weight: 600; font-size: 11px; }
  tfoot td { font-weight: 700; border-bottom: none; }
  .dot { display: inline-block; width: 9px; height: 9px; border-radius: 2px; margin-right: 6px; }
</style>
