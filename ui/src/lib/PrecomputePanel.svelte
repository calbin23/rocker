<script lang="ts">
  import { onMount } from 'svelte';
  import { api } from './api';
  import { fmtDuration, fmtIters } from './poker';
  import { nameOf } from './roker/settings';
  import { roker, type Config, type Example } from './roker/wire';
  import { draft } from './settings/draft.svelte';
  import { loadSavedPresets } from './settings/saved';
  import { complete, setPlayers } from './settings/setup';
  import type { PrecomputeJob, PrecomputeRequest, PrecomputeStatus } from './types';

  let { onOpen }: { onOpen: (id: string) => void } = $props(); // show a solve in Study

  // ---- Job builder ----
  let examples = $state.raw<Example[]>([]);
  onMount(() => {
    roker.examples().then((list) => (examples = list), (e: Error) => (error = e.message));
  });
  interface Source {
    key: string;
    name: string;
    config: Config;
  }
  const sources = $derived<Source[]>([
    ...(draft.current ? [{ key: 'form', name: `New solve: ${nameOf(draft.current.config)}`, config: $state.snapshot(draft.current.config) }] : []),
    ...loadSavedPresets().map((p) => ({ key: `s:${p.name}`, name: p.name, config: p.config })),
    ...examples.map((e) => ({ key: `e:${e.name}`, name: `Example: ${e.name}`, config: e.config })),
  ]);
  let picked = $state<Record<string, boolean>>({});
  let playersText = $state('');
  let stacksText = $state('');
  let minutesText = $state('');
  let targetText = $state('');
  let force = $state(false);
  let message = $state('');
  let error = $state('');

  const parseList = (text: string, ok: (x: number) => boolean) =>
    text.split(/[\s,;]+/).filter(Boolean).map(Number).filter((x) => Number.isFinite(x) && ok(x));
  const playerList = $derived([...new Set(parseList(playersText, (x) => Number.isInteger(x) && x >= 2 && x <= 9))]);
  const stackList = $derived([...new Set(parseList(stacksText, (x) => x > 0 && x <= 100000))]);
  const minutes = $derived(Number(minutesText) > 0 ? Number(minutesText) : null);
  const target = $derived(Number(targetText) > 0 ? Number(targetText) : null);

  // Expanded here, to show what will be solved.
  const jobs = $derived.by(() => {
    const out: PrecomputeRequest['jobs'] = [];
    for (const s of sources) {
      if (!picked[s.key]) continue;
      // The players of a postflop spot come with their ranges: only whole hands have more or fewer.
      const counts = playerList.length && s.config.game ? playerList : [null];
      for (const players of counts) {
        for (const stack of stackList.length ? stackList : [null]) {
          const config = structuredClone(s.config);
          if (players !== null) setPlayers(config, players);
          if (stack !== null) {
            const bb = config.game?.blinds[1] ?? config.spot!.big_blind, table = (config.game ?? config.spot)!;
            table.stacks = table.stacks.map(() => stack * bb);
          }
          if (minutes) config.solve.time = minutes * 60;
          if (target) config.solve.target = config.solve.sampling_target = target;
          out.push({ label: nameOf(config), config: complete(config), force });
        }
      }
    }
    return out;
  });

  async function enqueue() {
    error = '';
    message = '';
    try {
      const r = await api.precompute({ jobs });
      status = r.status;
      message = `Added ${r.count} job${r.count === 1 ? '' : 's'}.`;
      picked = {};
    } catch (e) {
      error = (e as Error).message;
    }
  }

  // ---- Queue monitor ----
  let status = $state<PrecomputeStatus | null>(null);
  async function poll() {
    try {
      status = await api.precomputeStatus();
    } catch (e) {
      error = (e as Error).message;
    }
  }
  async function control(action: 'cancel' | 'clear') {
    if (action === 'cancel' && !confirm('Stop the current job (its progress is saved) and drop every queued job of this list?')) return;
    try {
      status = await api.precomputeControl(action);
    } catch (e) {
      error = (e as Error).message;
    }
  }
  onMount(() => {
    poll();
    const t = setInterval(poll, 1000);
    return () => clearInterval(t);
  });

  const cur = $derived(status?.current ?? null);
  const finishedCount = $derived(status ? status.completed + status.failed + status.cancelled : 0);
  const stateText: Record<PrecomputeJob['state'], string> = {
    queued: 'queued',
    running: 'running',
    done: 'done',
    cached: 'already saved',
    failed: 'failed',
    cancelled: 'cancelled',
  };
  // Running first, then queued in FIFO order, then finished (newest first).
  const ordered = $derived.by(() => {
    const js = status?.jobs ?? [];
    const rank = (j: PrecomputeJob) => (j.state === 'running' ? 0 : j.state === 'queued' ? 1 : 2);
    return [...js].sort((a, b) => rank(a) - rank(b) || (rank(a) === 2 ? b.id - a.id : a.id - b.id));
  });
</script>

<div class="pre">
  <div class="sub">1 · Solve several spots</div>
  <div class="sources">
    {#each sources as s (s.key)}
      <label class="src"><input type="checkbox" bind:checked={picked[s.key]} /> {s.name}</label>
    {/each}
  </div>

  <div class="sub">2 · Variations <span class="hint">(optional, comma separated)</span></div>
  <div class="grid4">
    <label>Players, of whole hands <input bind:value={playersText} placeholder="e.g. 2, 3, 6" /></label>
    <label>Stacks (bb) <input bind:value={stacksText} placeholder="e.g. 12, 15, 20" /></label>
    <label>Time limit (minutes) <input bind:value={minutesText} placeholder="as they are" /></label>
    <label>Stop when exploitable for (% of the pot) <input bind:value={targetText} placeholder="as they are" /></label>
  </div>
  <label class="check"><input type="checkbox" bind:checked={force} /> Solve again <span class="hint">what is already solved, instead of taking or continuing the saved solve</span></label>

  <div class="queue-row">
    <span class="muted small">{jobs.length ? `${jobs.length} job${jobs.length === 1 ? '' : 's'}: ${jobs.slice(0, 3).map((j) => j.label).join(' · ')}${jobs.length > 3 ? ' · …' : ''}` : 'Pick at least one spot.'}</span>
    <button class="primary" onclick={enqueue} disabled={!jobs.length}>Add to queue</button>
  </div>
  {#if message}<div class="ok small">{message}</div>{/if}
  {#if error}<div class="error">{error}</div>{/if}

  <div class="sub">3 · Queue</div>
  {#if status}
    <div class="qhead">
      <span class="state s-{status.state}">{status.state}</span>
      <span class="muted small num qcount">{status.queued} queued · {status.completed} saved · {status.failed} failed</span>
      <span class="spacer"></span>
      <button onclick={() => control('cancel')} disabled={!cur && !status.queued}>Cancel</button>
      <button onclick={() => control('clear')} disabled={!finishedCount}>Clear finished</button>
    </div>

    {#if cur}
      <div class="current">
        <div class="ctop"><b>{cur.label}</b><button onclick={() => onOpen(cur.spotId)}>Open</button></div>
        <div class="pbar"><div style="width:{(cur.progress ?? 0) * 100}%"></div></div>
        <div class="muted small num">
          {fmtIters(cur.iteration)} it · {Math.round(cur.itersPerSec ?? 0)} it/s · {fmtDuration(cur.elapsedMs)} elapsed
          {#if cur.etaMs != null} · ~{fmtDuration(cur.etaMs)} left{/if}
          {#if cur.startIteration} · resumed from {fmtIters(cur.startIteration)}{/if}
        </div>
      </div>
    {/if}

    <div class="jobs">
      {#each ordered as j (j.id)}
        <div class="job j-{j.state}">
          <span class="jstate">{stateText[j.state]}</span>
          <span class="jlabel" title={j.label}>{j.label}</span>
          <span class="muted num small">
            {#if j.state === 'queued'}{#if j.iteration}{fmtIters(j.iteration)} it saved{/if}
            {:else if j.state !== 'running'}{#if j.iteration}{fmtIters(j.iteration)} it{/if}{#if j.elapsedMs}{` · ${fmtDuration(j.elapsedMs)}`}{/if}{/if}
            {#if j.state === 'done' || j.state === 'cached'}<button onclick={() => onOpen(j.spotId)}>Open</button>{/if}
          </span>
          {#if j.error}<div class="jerr small">{j.error}</div>{/if}
        </div>
      {/each}
      {#if !ordered.length}<div class="muted small">The queue is empty.</div>{/if}
    </div>
    {#if status.others}<div class="muted small">{status.others} other solve{status.others === 1 ? '' : 's'} in the queue, started elsewhere.</div>{/if}
    <div class="faint small">
      Solves run one at a time, in the order in which they were started, and go on with this page closed. Stopping roker saves the solve that is running and drops those that wait.
    </div>
  {/if}
</div>

<style>
  .pre { display: flex; flex-direction: column; gap: 10px; }
  .sub { font-size: 11px; text-transform: uppercase; letter-spacing: 0.5px; color: var(--faint); margin-bottom: -4px; }
  .sub .hint { text-transform: none; letter-spacing: 0; }
  .hint { color: var(--faint); font-size: 11px; }
  .sources { display: grid; grid-template-columns: 1fr 1fr; gap: 4px 10px; }
  .src { display: flex; flex-direction: row; align-items: center; gap: 6px; font-size: 12px; color: var(--text); }
  .src input, label.check input { width: auto; margin: 0; }
  label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
  label.check { flex-direction: row; align-items: center; gap: 6px; color: var(--text); }
  .grid4 { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 10px; align-items: end; }
  .grid4 input { min-width: 0; width: 100%; box-sizing: border-box; }
  .queue-row { display: flex; align-items: center; gap: 10px; justify-content: space-between; }
  .queue-row button { white-space: nowrap; flex-shrink: 0; }
  .small { font-size: 11px; }
  .faint { color: var(--faint); }
  .ok { color: var(--teal); }
  .error { background: #3a1820; border: 1px solid #7a2a3a; color: #ffb3bf; padding: 8px 10px; border-radius: 6px; font-size: 12px; }
  .qhead { display: flex; align-items: center; gap: 8px; }
  .qhead button { font-size: 11.5px; padding: 3px 8px; white-space: nowrap; }
  .spacer { flex: 1; }
  .qcount { white-space: nowrap; }
  .state { font-size: 10.5px; font-weight: 700; text-transform: uppercase; padding: 1px 7px; border-radius: 8px; background: #2a2a31; }
  .s-running { background: var(--teal); color: #08211f; }
  .s-waiting { background: #5a4a1a; color: #ffe08a; }
  .current { border: 1px solid var(--teal); border-radius: 6px; padding: 8px 10px; display: flex; flex-direction: column; gap: 5px; }
  .ctop { display: flex; justify-content: space-between; gap: 8px; font-size: 12px; }
  .pbar { height: 6px; background: #16161b; border-radius: 3px; overflow: hidden; }
  .pbar div { height: 100%; background: var(--teal); transition: width 0.4s; }
  .jobs { display: flex; flex-direction: column; gap: 2px; max-height: 260px; overflow-y: auto; overflow-x: hidden; }
  .job { display: grid; grid-template-columns: 84px minmax(0, 1fr) auto; gap: 8px; align-items: center; font-size: 12px; padding: 3px 4px; border-radius: 4px; }
  .job:nth-child(odd) { background: #1f1f25; }
  .job button, .ctop button { font-size: 11px; padding: 1px 8px; margin-left: 8px; }
  .jlabel { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .jstate { font-size: 10.5px; font-weight: 700; color: var(--muted); }
  .j-running .jstate { color: var(--teal); }
  .j-done .jstate, .j-cached .jstate { color: var(--check); }
  .j-failed .jstate { color: #ff9aa8; }
  .j-cancelled .jstate { color: var(--faint); }
  .jerr { grid-column: 2 / -1; color: #ff9aa8; }
</style>
