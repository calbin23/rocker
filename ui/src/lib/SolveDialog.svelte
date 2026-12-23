<script module lang="ts">
  export type SettingsTab = 'solve' | 'library' | 'queue';
</script>

<script lang="ts">
  import LibraryPanel from './LibraryPanel.svelte';
  import PrecomputePanel from './PrecomputePanel.svelte';
  import Term from './Term.svelte';
  import { help, openGlossary } from './help.svelte';
  import { accuracyText, exploitText, lossText, fmtBytes, fmtDuration, fmtIters, pct } from './poker';
  import SolveForm from './settings/SolveForm.svelte';
  import { draft } from './settings/draft.svelte';
  import { checkAccuracy, stop } from './solver.svelte';
  import type { StatusResponse } from './types';

  interface Props {
    open: boolean;
    status: StatusResponse | null; // of the solve on the pages behind
    error: string;
    onClose: () => void;
    onOpen: (id: string) => void; // show a solve in Study
    tab: SettingsTab;
  }
  let { open, status, error, onClose, onOpen, tab = $bindable() }: Props = $props();

  let message = $state('');

  function onStarted(name: string, queued: boolean) {
    if (!queued) return onOpen(name);
    message = `“${name}” starts when the solves before it are done.`;
    tab = 'queue';
  }

  // ---- The solve on the pages behind ----
  const running = $derived(status?.state === 'running');
  const exploit = $derived(exploitText(status));
  const goal = $derived(running ? lossText(status?.target, status) : '');
  // A solve with random deals does not know how good it is, but it can be checked once it is done.
  const accuracy = $derived(status?.accuracy ?? null);
  const checking = $derived(accuracy?.state === 'running');
  const checked = $derived(accuracyText(status));
  const checkable = $derived(!running && !!status?.tree && status.state !== 'error' && status.iteration > 0 && !status.tree.algorithm.startsWith('exact'));
  let problem = $state('');
  async function act(work: () => Promise<void>) {
    problem = '';
    try {
      await work();
    } catch (e) {
      problem = (e as Error).message;
    }
  }

  // The popup takes the keyboard while it is open, then gives it back.
  let dialog = $state<HTMLElement>();
  $effect(() => {
    if (!open) return;
    message = '';
    const before = document.activeElement as HTMLElement | null;
    dialog?.focus();
    return () => before?.focus();
  });
</script>

{#if open}
  <button class="scrim" tabindex="-1" aria-label="Close settings" onclick={onClose}></button>
{/if}
<div class="dialog" class:open class:beside={help.panel} role="dialog" aria-label="Solve settings" tabindex="-1" bind:this={dialog}>
  <div class="dhead">
    <div class="tabs">
      <button class:on={tab === 'solve'} onclick={() => (tab = 'solve')}>New solve</button>
      <button class:on={tab === 'library'} onclick={() => (tab = 'library')}>Library</button>
      <button class:on={tab === 'queue'} onclick={() => (tab = 'queue')}>Queue and batches</button>
    </div>
    <button class:on={help.panel} onclick={() => (help.panel ? (help.panel = false) : openGlossary())}>? Glossary</button>
    <button class="x" onclick={onClose} aria-label="Close">✕</button>
  </div>

  <!-- What is set up is kept outside (draft), so that nothing has to go on in a closed popup. -->
  <div class="body">
    {#if open && tab === 'solve'}
      <div class="plain"><SolveForm {onStarted} /></div>
    {:else if open && tab === 'library'}
      <div class="narrow">
        <LibraryPanel
          activeId={status?.spotId ?? ''}
          onLoaded={onOpen}
          onEdit={(config) => {
            draft.set($state.snapshot(config));
            tab = 'solve';
          }}
        />
      </div>
    {:else if open}
      <div class="narrow">
        {#if message}<p class="message">{message}</p>{/if}
        <PrecomputePanel {onOpen} />
      </div>
    {/if}
  </div>

  {#if error || (status && status.state !== 'idle')}
    <div class="foot">
      {#if error}<div class="error">{error}</div>{/if}
      {#if status && status.state !== 'idle'}
        <div class="line">
          <b class="label" title={status.label}>{status.label}</b>
          <span class="muted">{status.note || status.state}</span>
          {#if running || checking}<button class="small" onclick={() => act(stop)}>Stop</button>{/if}
        </div>
        <div class="pbar"><div style="width:{status.progress * 100}%"></div></div>
        <div class="pinfo num muted">
          <span>{fmtIters(status.iteration)} <Term id="iterations" side="above">it</Term> in {fmtDuration(status.elapsedMs)}</span>
          {#if running && status.etaMs !== null}<span>about {fmtDuration(status.etaMs)} left</span>{/if}
          <span>{Math.round(status.itersPerSec)} it/s</span>
          {#if status.memoryMB !== null}<span>{fmtBytes(status.memoryMB * 2 ** 20)}</span>{/if}
          {#if status.tree}
            <span>{status.tree.nodes} <Term id="tree" side="above">nodes</Term></span>
            <span><Term id="cfr" side="above">{status.tree.algorithm}</Term>, <Term id="buckets" side="above">{status.tree.abstraction}</Term></span>
          {/if}
          {#if exploit || goal || checkable}
            <span title={checked ? 'What each player could win more if the others went on playing this solve' : ''}>
              <Term id="exploitability" side="above">Exploitability</Term>:
              {#if checking}checking {pct(accuracy!.progress, 0)}
              {:else if checked}at least <b>{checked.average}</b> ({checked.seats})
              {:else}{exploit || 'not measured'}{/if}{#if goal}, ends at {goal}{/if}
            </span>
          {/if}
          {#if checkable && !checking}
            <button class="small" onclick={() => act(checkAccuracy)} title="Measures how far this solve is from equilibrium. Takes ten seconds per player.">
              {checked || exploit ? 'Check again' : 'Check accuracy'}
            </button>
          {/if}
        </div>
        {#if problem || accuracy?.error}<div class="error">{problem || accuracy?.error}</div>{/if}
      {/if}
    </div>
  {/if}
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgba(0, 0, 0, 0.55); border: none; border-radius: 0; padding: 0; z-index: 20; cursor: default; }
  .scrim:hover:not(:disabled) { background: rgba(0, 0, 0, 0.55); }
  /* One size for every tab: the tabs stay where they are when switching. */
  .dialog {
    position: fixed; inset: 0; margin: auto; width: 1240px; max-width: calc(100vw - 32px); height: 940px; max-height: calc(100vh - 32px);
    background: var(--bg); border: 1px solid var(--border); border-radius: 10px; box-shadow: 0 24px 70px rgba(0, 0, 0, 0.6);
    z-index: 21; display: none; flex-direction: column; outline: none;
  }
  .dialog.open { display: flex; }
  /* Centred in what the glossary leaves of the page, unless that is too narrow. */
  @media (min-width: 900px) {
    .dialog.beside { left: var(--glossary-width); max-width: calc(100vw - var(--glossary-width) - 32px); }
  }
  @media (prefers-reduced-motion: no-preference) {
    .scrim { animation: appear 0.14s ease-out; }
    .dialog.open { animation: appear 0.14s ease-out, rise 0.14s ease-out; }
  }
  @keyframes appear { from { opacity: 0; } }
  @keyframes rise { from { transform: translateY(10px); } }
  .dhead { display: flex; align-items: center; gap: 8px; padding: 10px 16px; background: var(--panel); border-bottom: 1px solid var(--border); border-radius: 10px 10px 0 0; }
  .dhead > button { font-size: 12px; padding: 4px 10px; }
  .dhead > button.on { border-color: var(--teal); box-shadow: 0 0 0 1px var(--teal) inset; }
  .tabs { flex: 1; display: flex; gap: 2px; }
  .tabs button { border: none; background: transparent; font-size: 13px; padding: 5px 10px; color: var(--muted); font-weight: 600; border-radius: 5px; }
  .tabs button.on { background: var(--panel-3); color: var(--text); }
  .dhead .x { background: transparent; border: none; font-size: 16px; }
  /* The summary next to the settings stays in view and is as high as this (cqh). */
  .body { flex: 1; min-height: 0; overflow-y: auto; scrollbar-gutter: stable; padding: 16px 7px 16px 16px; container-type: size; }
  .narrow { max-width: 760px; margin: 0 auto; display: flex; flex-direction: column; gap: 12px; }
  .message { margin: 0; color: var(--teal); }
  .foot { border-top: 1px solid var(--border); background: var(--panel); border-radius: 0 0 10px 10px; padding: 9px 16px; display: flex; flex-direction: column; gap: 6px; }
  .error { background: #3a1820; border: 1px solid #7a2a3a; color: #ffb3bf; padding: 7px 10px; border-radius: 6px; font-size: 12px; }
  .line { display: flex; align-items: center; gap: 10px; font-size: 12px; min-height: 22px; }
  .label { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .line button { margin-left: auto; }
  .pbar { height: 5px; background: #16161b; border-radius: 3px; overflow: hidden; }
  .pbar div { height: 100%; background: linear-gradient(90deg, #3b6af0, #7aa2ff); transition: width 0.3s; }
  .pinfo { display: flex; align-items: center; gap: 4px 14px; font-size: 11px; flex-wrap: wrap; }
  .pinfo b { color: var(--text); }
  .small { font-size: 11px; padding: 2px 9px; }
</style>
