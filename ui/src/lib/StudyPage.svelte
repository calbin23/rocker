<script lang="ts">
  // Study: walk through a solve and see what every hand does at each decision.
  import { untrack } from 'svelte';
  import ActionCards from './ActionCards.svelte';
  import ChancePicker from './ChancePicker.svelte';
  import ComboBreakdown from './ComboBreakdown.svelte';
  import FlopPicker from './FlopPicker.svelte';
  import MatrixPanel, { type GridTab } from './MatrixPanel.svelte';
  import SpotBar from './SpotBar.svelte';
  import TableView from './TableView.svelte';
  import TerminalView from './TerminalView.svelte';
  import { help, openGlossary } from './help.svelte';
  import { api, type SpotState } from './api';
  import { aborted, type Config } from './roker/wire';
  import { draft } from './settings/draft.svelte';
  import type { SettingsTab } from './SolveDialog.svelte';
  import { NotReady, TooLarge, ask, lookDue, open, solveSpot, solver, type Look } from './solver.svelte';
  import type { NodeResponse, Preview, StatusResponse } from './types';

  interface Props {
    active: boolean; // on screen
    path: string[]; // the spot on screen, also kept in the address: #0,1,Kh
    onSettings: (tab?: SettingsTab) => void;
  }
  let { active, path = $bindable(), onSettings }: Props = $props();

  let solve = $state(''); // the solve on this page. Another one can be active while other pages are used.
  let mine = $state<StatusResponse | null>(null); // and its status
  let node = $state.raw<NodeResponse | null>(null);
  let nodeError = $state('');
  let waiting = $state(false); // the solve has not begun yet

  let hovered = $state<number | null>(null);
  let pinned = $state<number | null>(null);
  let filter = $state<number | null>(null);
  let tab = $state<GridTab>('strategy'); // stays the same from one decision to the next, and in previews

  // Hover preview of another decision (hovering a position's name in the spot bar): that player's
  // range and strategy when they acted, or if everybody before them checks, or folds to a bet.
  let preview = $state.raw<Preview | null>(null);
  let previewNode = $state.raw<NodeResponse | null>(null);
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  function endPreview() {
    clearTimeout(previewTimer);
    preview = previewNode = null;
  }
  function onPreview(p: Preview | null) {
    endPreview();
    // What was being estimated for the spot on screen had to make way for the preview.
    if (!p) return node?.pending ? void loadNode() : undefined;
    preview = p;
    // Short delay so sweeping the mouse across the bar doesn't fire a request per column.
    previewTimer = setTimeout(async () => {
      try {
        const quick = await ask(solve, p.path, { values: false });
        if (preview === p) previewNode = quick;
        if (preview !== p || !quick.pending) return;
        const whole = await estimate(p.path);
        if (preview === p) previewNode = whole;
      } catch {
        /* preview is best-effort */
      }
    }, 60);
  }
  const previewing = $derived(!!preview && !!previewNode && previewNode.type === 'decision');
  const view = $derived(previewing ? previewNode : node);
  const viewFilter = $derived(previewing ? null : filter);

  // Hand shown in the breakdown: hovered > pinned > first hand in range.
  const defaultCls = $derived(view?.matrix ? view.matrix.findIndex((c) => !!c.freqs) : -1);
  const focus = $derived(hovered ?? pinned ?? (defaultCls >= 0 ? defaultCls : null));
  const focusCell = $derived(focus !== null && view?.matrix ? view.matrix[focus] : null);
  const focusCombos = $derived(focus !== null && view?.combos ? view.combos.filter((c) => c.cls === focus) : []);

  $effect(() => {
    if (active) help.here = { node: view, status: mine, cell: focusCell };
  });

  // Estimating what the hands of a spot are worth takes a moment. Nobody waits for it once another spot is asked about.
  let estimating = { at: '', stop: new AbortController(), answer: null as Promise<NodeResponse> | null };
  function estimate(p: string[]): Promise<NodeResponse> {
    leaveFor(p);
    const mine = estimating;
    mine.answer ??= ask(solve, p, { signal: mine.stop.signal }).finally(() => (mine.answer = null));
    return mine.answer;
  }
  function leaveFor(p: string[]) {
    const at = `${solve}\n${p}`;
    if (estimating.at === at) return;
    estimating.stop.abort();
    estimating = { at, stop: new AbortController(), answer: null };
  }

  let request = 0;
  let looked: Look = { at: 0, took: 0 }; // when the node of a running solve was refreshed
  let shown = ''; // solve and iteration the node on screen is from
  async function loadNode(p: string[] = path) {
    const id = ++request, begun = Date.now();
    looked = { at: Infinity, took: 0 }; // not while this one is on its way
    try {
      // The strategy comes first, what the hands are worth follows. A spot that is on screen already keeps
      // what it shows until all of it is new.
      const there = node?.path.join() === p.join();
      if (!there) leaveFor(p);
      let n = there ? await estimate(p) : await ask(solve, p, { values: false });
      if (id !== request) return;
      node = n;
      nodeError = '';
      waiting = false;
      if (n.pending) {
        n = await estimate(p);
        if (id !== request) return;
        node = n;
      }
      shown = `${solve}@${n.iteration}`;
    } catch (e) {
      if (id !== request || aborted(e)) return;
      waiting = e instanceof NotReady;
      // A stale deep link (e.g. from an older solve) with nothing on screen: fall back to the root.
      if (p.length && !node && !waiting) return goTo([]);
      nodeError = (e as Error).message;
    } finally {
      if (id === request) looked = { at: Date.now(), took: Date.now() - begun };
    }
  }

  export function goTo(p: string[]) {
    endPreview();
    path = p;
    notice = null;
    flop = [];
    history.replaceState(null, '', p.length ? '#' + p.join(',') : location.pathname);
    filter = null;
    loadNode(p);
  }

  /** Another solve, or one spot of it with a hand to look at. */
  export function show(id: string, at: string[] = [], cls: number | null = null) {
    solve = id;
    mine = solver.status?.spotId === id ? solver.status : null;
    node = null;
    shown = '';
    pinned = cls;
    origin = null;
    goTo(at);
  }

  // ---- The spot on screen, on its own ----
  // Solves of whole hands group similar hands, so a single flop in them is only roughly right.
  const refinable = $derived(node?.type === 'decision' && node.sampled && node.street > 0);
  let flop = $state.raw<string[]>([]); // to go on with, where a solve ends before it
  const wanted = $derived(refinable || (node?.terminal?.goesOn && flop.length === 3) ? `${solve}\n${node!.path}\n${flop}` : '');
  let known = $state.raw<SpotState | null>(null); // what there is of it; null: not known yet
  let starting = $state(false);
  let notice = $state.raw<{ text: string; button: string; act: () => void } | null>(null);
  interface Origin { solve: string; path: string[]; flop: string[]; cls: number | null; text: string; before: Origin | null }
  let origin = $state.raw<Origin | null>(null); // where it was asked for

  $effect(() => {
    known = null;
    if (!wanted) return;
    let gone = false;
    untrack(() => api.spot(solve, node!, flop)).then((x) => gone || (known = x), () => {}); // the button says it as well
    return () => (gone = true);
  });

  function edit(config: Config) {
    draft.set(config);
    onSettings('solve');
  }

  async function goOn() {
    const { board, preflopOnly } = mine?.config ?? {};
    const from: Origin = { solve, path, flop, cls: pinned, text: board ? 'Back' : preflopOnly ? 'Preflop' : 'Whole hand', before: origin };
    starting = true;
    notice = null;
    try {
      const { name, path: at, queued } = await solveSpot(solve, node!, flop);
      if (queued) {
        notice = { text: `The solve of this ${flop.length ? 'flop' : 'spot'} starts when the solves before it are done.`, button: 'Show the queue', act: () => onSettings('queue') };
        return;
      }
      show(name, at, from.cls);
      origin = from;
    } catch (e) {
      const { message } = e as Error;
      nodeError = e instanceof TooLarge ? '' : message;
      if (e instanceof TooLarge) {
        const { config } = e;
        notice = { text: message, button: 'Choose fewer sizes', act: () => edit(config) };
      }
    } finally {
      starting = false;
    }
  }

  async function goBack() {
    const to = origin!;
    try {
      await open(to.solve);
      show(to.solve, to.path, to.cls);
      flop = to.flop;
      origin = to.before;
    } catch (e) {
      nodeError = (e as Error).message;
    }
  }

  $effect(() => {
    if (solver.status?.spotId === solve) mine = solver.status;
  });

  // Shows the active solve if there is none yet. While a solve is running, refreshes the
  // displayed node periodically so the strategy visibly converges.
  $effect(() => {
    const s = solver.status;
    if (!active || !s || s.state === 'idle') return;
    untrack(() => {
      solve ||= s.spotId!;
      const due = s.state !== 'running' || lookDue(looked, !!nodeError);
      if (s.spotId === solve && due && !preview && shown !== `${solve}@${s.iteration}`) loadNode();
    });
  });

  export function onKey(e: KeyboardEvent) {
    if ((e.key === 'Backspace' || e.key === 'ArrowLeft') && path.length) goTo(path.slice(0, -1));
    if (e.key === 'Escape') {
      pinned = null;
      filter = null;
    }
  }
</script>

<SpotBar
  {node}
  config={mine?.config ?? null}
  status={mine}
  previewPath={previewing ? preview?.path ?? null : null}
  onGo={goTo}
  {onPreview}
  onChange={() => onSettings()}
  back={origin && { text: origin.text, title: `Back to “${origin.solve}”, where this spot comes from`, go: goBack }}
/>

<main class="workspace">
  {#if nodeError && !waiting}<div class="banner">{nodeError}</div>
  {:else if notice}<div class="banner note" role="status">{notice.text} <button onclick={notice.act}>{notice.button}</button></div>{/if}

  {#if !node && waiting}
    <div class="empty">
      <h1>Getting ready</h1>
      <p class="muted">{mine?.note || nodeError}</p>
    </div>
  {:else if !node}
    <div class="empty">
      <h1>No solution loaded</h1>
      <p class="muted">Start from an example or set up a spot of your own, then press <b>Start solving</b>.</p>
      {#if solver.error}<p class="err">{solver.error}</p>{/if}
      <button class="primary" onclick={() => onSettings()}>Open solve settings</button>
      <button onclick={() => openGlossary()}>New to solvers? Open the glossary</button>
    </div>
  {:else if view}
    <section class="left">
      {#if previewing && previewNode?.matrix}
        <!-- Overlay, so a half-picked flop in the ChancePicker underneath survives the hover. -->
        <div class="preview-layer">
          <MatrixPanel
            node={previewNode}
            filter={viewFilter}
            {focus}
            {pinned}
            bind:tab
            onHover={(i) => (hovered = i)}
            onPin={(i) => (pinned = pinned === i ? null : i)}
          />
          <div class="preview-tag">
            Preview · <b>{previewNode.actorPosition}</b>'s decision
            <span class="muted">· click to open</span>
          </div>
        </div>
      {/if}
      {#if node.type === 'decision' && node.matrix}
        <MatrixPanel
          {node}
          {filter}
          {focus}
          {pinned}
          bind:tab
          onHover={(i) => (hovered = i)}
          onPin={(i) => (pinned = pinned === i ? null : i)}
        />
      {:else if node.type === 'chance' && node.chance}
        <div class="center">
          <ChancePicker
            streetName={node.chance.streetName}
            count={node.chance.count}
            available={node.chance.available}
            board={node.board}
            onPick={(c) => goTo([...path, c])}
          />
        </div>
      {:else if node.terminal}
        <div class="center">
          {#if node.terminal.goesOn}
            <FlopPicker
              bind:flop
              positions={node.players.filter((p) => !p.folded).map((p) => p.position)}
              spot={known}
              {starting}
              onSolve={goOn}
              onSizes={() => edit(known!.config!)}
            />
          {/if}
          <TerminalView {node} onBack={() => goTo(path.slice(0, -1))} />
        </div>
      {/if}
    </section>

    <aside class="right">
      <TableView node={view} status={mine} />
      {#if view.type === 'decision' && view.actions}
        <ActionCards node={view} filter={viewFilter} onFilter={(i) => (filter = i)}>
          {#if refinable && !previewing}
            <button
              class="exact"
              disabled={starting || !!known?.problem}
              onclick={goOn}
              title={known?.problem || 'This street on its own, with the ranges that both players have at its start and without grouping hands. It takes seconds to a few minutes, and is kept.'}
            >{starting ? 'Starting…' : known?.stored ? 'Open the exact solve' : 'Solve this spot exactly'}</button>
          {/if}
        </ActionCards>
        <ComboBreakdown cell={focusCell} combos={focusCombos} actions={view.actions} unit={view.unit} pending={view.pending} />
      {/if}
    </aside>
  {/if}
</main>

<style>
  .workspace {
    flex: 1; min-width: 0; min-height: 0; display: grid; grid-template-columns: minmax(0, 1.12fr) minmax(440px, 1fr);
    gap: 8px; padding: 8px; position: relative;
  }
  .left { min-width: 0; min-height: 0; position: relative; }
  .preview-layer { position: absolute; inset: 0; z-index: 4; background: var(--bg); }
  .preview-tag {
    position: absolute; top: 5px; left: 50%; transform: translateX(-50%); z-index: 5; pointer-events: none;
    background: #10302d; border: 1px solid var(--teal); color: var(--text); padding: 3px 10px; border-radius: 5px;
    font-size: 12px; white-space: nowrap;
  }
  .right { display: grid; grid-template-rows: minmax(250px, 0.9fr) auto minmax(220px, 1fr); gap: 8px; min-height: 0; }
  .center { display: flex; flex-direction: column; align-items: center; gap: 12px; height: 100%; overflow-y: auto; padding-top: 30px; }
  .empty { grid-column: 1 / -1; text-align: center; padding-top: 12vh; }
  .empty h1 { font-size: 22px; margin-bottom: 6px; }
  .err { color: #ff9aa8; }
  .banner {
    position: absolute; top: 6px; left: 50%; transform: translateX(-50%); z-index: 5;
    background: #3a1820; border: 1px solid #7a2a3a; color: #ffb3bf; padding: 6px 12px; border-radius: 6px;
  }
  .banner.note { background: #10302d; border-color: var(--teal); color: var(--text); white-space: nowrap; }
  .banner button { margin-left: 8px; font-size: 12px; padding: 2px 9px; }
  .exact { font-size: 11px; padding: 1px 9px; }
  @media (max-width: 1100px) {
    .workspace { grid-template-columns: 1fr; overflow-y: auto; }
    .left { height: 80vh; }
  }
</style>
