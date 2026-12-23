<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from './api';
  import { fmtBytes, fmtDuration, fmtIters, fmtStacks } from './poker';
  import { lossUnit } from './roker/settings';
  import type { Config } from './roker/wire';
  import { refresh as refreshStatus } from './solver.svelte';
  import type { LibraryEntry } from './types';

  interface Props {
    activeId: string;
    onLoaded: (id: string) => void; // a stored solve became the active one
    onEdit: (config: Config) => void; // copy its settings into the form of a new solve
  }
  let { activeId, onLoaded, onEdit }: Props = $props();

  let entries = $state.raw<LibraryEntry[]>([]);
  let dataDir = $state('');
  let loading = $state(false);
  let busyId = $state('');
  let error = $state('');

  let players = $state<number | 'any'>('any');
  let stack = $state('');
  let query = $state('');

  const shown = $derived(
    entries.filter((e) => {
      if (players !== 'any' && e.players !== players) return false;
      const s = Number(stack);
      if (stack.trim() && Number.isFinite(s) && !e.stacks?.some((x) => Math.abs(x - s) < 1e-9)) return false;
      const q = query.trim().toLowerCase();
      return !q || e.label.toLowerCase().includes(q) || e.board.toLowerCase().includes(q);
    }),
  );
  const playerCounts = $derived([...new Set(entries.map((e) => e.players).filter(Boolean))].sort((a, b) => a - b));

  async function refresh() {
    loading = true;
    error = '';
    try {
      const r = await api.library();
      entries = r.solves;
      dataDir = r.dataDir;
    } catch (e) {
      error = (e as Error).message;
    } finally {
      loading = false;
    }
  }

  async function load(e: LibraryEntry) {
    busyId = e.id;
    error = '';
    try {
      await api.libraryLoad(e.id);
      onLoaded(e.id);
    } catch (err) {
      error = (err as Error).message;
    } finally {
      busyId = '';
    }
  }

  async function remove(e: LibraryEntry) {
    if (!confirm(`Delete the saved solve “${e.label || e.id}”? This removes the file from disk.`)) return;
    busyId = e.id;
    try {
      await api.libraryDelete(e.id);
      entries = entries.filter((x) => x.id !== e.id);
    } catch (err) {
      error = (err as Error).message;
    } finally {
      busyId = '';
    }
  }

  // ---- Going on with a solve ----
  let more = $state(''); // the solve that is asked about
  let minutes = $state(5);
  let target = $state(0.1); // % of the pot, for exact solves
  let by = $state<'time' | 'loss'>('time'); // what ends one with random deals
  let loss = $state(1); // in the unit of the solve
  function ask(e: LibraryEntry) {
    more = more === e.id ? '' : e.id;
    // 1% of the pot is worth having in most cases.
    if (e.settings) loss = Number(lossUnit(e.settings).rate.toFixed(2));
  }
  async function goOn(e: LibraryEntry) {
    busyId = e.id;
    error = '';
    try {
      await api.goOn(e.id, e.exact ? { target: Number(target) }
        : by === 'loss' ? { target: Number(loss) / lossUnit(e.settings!).rate } : { seconds: Number(minutes) * 60 });
      more = '';
      await Promise.all([refresh(), refreshStatus()]);
    } catch (err) {
      error = (err as Error).message;
    } finally {
      busyId = '';
    }
  }

  onMount(refresh);
</script>

<div class="lib">
  <div class="filters">
    <input class="q" bind:value={query} placeholder="Search label or board…" />
    <select bind:value={players} title="Players">
      <option value="any">Any players</option>
      {#each playerCounts as n}<option value={n}>{n} players</option>{/each}
    </select>
    <input class="stk" bind:value={stack} placeholder="Stack" title="Effective stack in bb" />
    <button onclick={refresh} disabled={loading} title="Reload the list">↻</button>
  </div>
  {#if error}<div class="error">{error}</div>{/if}

  {#if !entries.length && !loading}
    <div class="empty muted">
      No saved solves yet. Every solve that finishes (or is stopped) is saved automatically, and
      <b>Queue and batches</b> solves many spots one after the other.
    </div>
  {/if}

  <div class="list">
    {#each shown as e (e.id)}
      <div class="entry" class:active={e.id === activeId} class:broken={!!e.error}>
        <div class="top">
          <span class="label">{e.label || e.id}</span>
          {#if e.id === activeId}<span class="pill">active</span>{/if}
        </div>
        {#if e.error}
          <div class="err small">{e.error}</div>
        {/if}
        {#if e.config}
          <div class="meta muted small num">
            {e.players}p · {fmtStacks(e.stacks)} · {e.board || 'preflop'}{e.config.preflopOnly ? ' only' : e.board.length === 10 ? '' : ' →river'}{e.config.extras ? ` · ${e.config.extras.join(' · ')}` : ''} ·
            <b>{fmtIters(e.iterations)}</b> it · {fmtBytes(e.fileBytes)} · {fmtDuration(e.elapsedMs)} solving
          </div>
          <div class="meta faint small">
            {e.algorithm} · {e.abstraction} · saved {new Date(e.updatedAt * 1000).toLocaleString()}
          </div>
        {/if}
        <div class="btns">
          {#if !e.error}
            <button class="primary" onclick={() => load(e)} disabled={!!busyId}>{busyId === e.id ? 'Loading…' : 'Load'}</button>
          {/if}
          {#if e.settings}
            {@const settings = e.settings}
            <button onclick={() => onEdit(settings)} title="Copy these settings into a new solve">Edit settings</button>
          {/if}
          {#if e.busy}
            <span class="faint small">being worked on</span>
          {:else if !e.error && e.resumable}
            <button onclick={() => ask(e)} aria-expanded={more === e.id} title="Make this solve better">Continue…</button>
          {:else if !e.error}
            <span class="faint small" title="Only its strategies were kept.">cannot go on</span>
          {/if}
          <span class="spacer"></span>
          <button class="del" onclick={() => remove(e)} disabled={!!busyId || e.busy}>Delete</button>
        </div>
        {#if more === e.id}
          <form class="more" onsubmit={(ev) => { ev.preventDefault(); goOn(e); }}>
            {#if e.exact}
              <label>Until exploitable for <input type="number" min="0.01" step="any" bind:value={target} /> % of the pot</label>
            {:else}
              <select bind:value={by} aria-label="How long it goes on">
                <option value="time">For another</option>
                <option value="loss">Until exploitable for</option>
              </select>
              {#if by === 'time'}
                <label><input type="number" min="0.1" step="any" bind:value={minutes} /> minutes</label>
              {:else}
                <label><input type="number" min="0.001" step="any" bind:value={loss} /> {lossUnit(e.settings!).unit}</label>
              {/if}
            {/if}
            <button class="primary" disabled={!!busyId}>Continue</button>
          </form>
        {/if}
      </div>
    {/each}
  </div>
  {#if entries.length && !shown.length}<div class="muted small">No saved solve matches the filters.</div>{/if}
  {#if dataDir}<div class="faint small">Stored in <code>{dataDir}</code> · {entries.length} solves</div>{/if}
</div>

<style>
  .lib { display: flex; flex-direction: column; gap: 10px; }
  .filters { display: flex; gap: 6px; }
  .filters .q { flex: 1; min-width: 0; }
  .filters .stk { width: 64px; }
  .list { display: flex; flex-direction: column; gap: 8px; }
  .entry { border: 1px solid var(--border); border-radius: 6px; padding: 8px 10px; background: var(--panel-2, #202026); display: flex; flex-direction: column; gap: 3px; }
  .entry.active { border-color: var(--teal); }
  .entry.broken { border-color: #7a2a3a; }
  .top { display: flex; align-items: center; gap: 6px; }
  .label { font-weight: 700; font-size: 12.5px; }
  .pill { font-size: 10px; background: var(--teal); color: #08211f; border-radius: 8px; padding: 0 6px; font-weight: 700; }
  .small { font-size: 11px; }
  .faint { color: var(--faint); }
  .err { color: #ff9aa8; }
  .btns { display: flex; gap: 6px; margin-top: 4px; }
  .btns button { font-size: 11.5px; padding: 3px 9px; }
  .btns > span { align-self: center; }
  .more { display: flex; align-items: center; gap: 10px; margin-top: 4px; font-size: 12px; }
  .more input { width: 70px; padding: 3px 6px; }
  .more select { font-size: 12px; padding: 3px 6px; }
  .more button { font-size: 11.5px; padding: 3px 9px; }
  .spacer { flex: 1; }
  .del:hover:not(:disabled) { color: #ff9aa8; border-color: #7a2a3a; }
  .empty { font-size: 12px; line-height: 1.5; }
  .error { background: #3a1820; border: 1px solid #7a2a3a; color: #ffb3bf; padding: 8px 10px; border-radius: 6px; font-size: 12px; }
  code { font-size: 11px; overflow-wrap: anywhere; }
</style>
