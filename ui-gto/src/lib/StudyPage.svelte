<script lang="ts">
  // Study: walk through a solve and see what every hand does at each decision.
  import { untrack } from 'svelte';
  import ActionCards from './ActionCards.svelte';
  import ChancePicker from './ChancePicker.svelte';
  import ComboBreakdown from './ComboBreakdown.svelte';
  import MatrixPanel, { type GridTab } from './MatrixPanel.svelte';
  import SpotBar from './SpotBar.svelte';
  import TableView from './TableView.svelte';
  import TerminalView from './TerminalView.svelte';
  import { help, openGlossary } from './help.svelte';
  import { NotReady, ask, solver } from './solver.svelte';
  import type { NodeResponse, Preview, StatusResponse } from './types';

  interface Props {
    active: boolean; // on screen
    path: string[]; // the spot on screen, also kept in the address: #0,1,Kh
    onSettings: () => void;
  }
  let { active, path = $bindable(), onSettings }: Props = $props();

  let solve = $state(''); // the solve on this page. Another one can be active while other pages are used.
  let mine = $state<StatusResponse | null>(null); // and its status
  let node = $state<NodeResponse | null>(null);
  let nodeError = $state('');
  let waiting = $state(false); // the solve has not begun yet

  let hovered = $state<number | null>(null);
  let pinned = $state<number | null>(null);
  let filter = $state<number | null>(null);
  let tab = $state<GridTab>('strategy'); // stays the same from one decision to the next, and in previews

  // Hover preview of another decision (hovering a position's name in the spot bar): that player's
  // range and strategy when they acted, or if everybody before them checks, or folds to a bet.
  let preview = $state<Preview | null>(null);
  let previewNode = $state<NodeResponse | null>(null);
  const previewCache = new Map<string, NodeResponse>(); // path -> node, cleared on refresh
  let previewTimer: ReturnType<typeof setTimeout> | undefined;
  function onPreview(p: Preview | null) {
    preview = p;
    clearTimeout(previewTimer);
    if (!p) {
      previewNode = null;
      return;
    }
    const key = p.path.join(',');
    const hit = previewCache.get(key);
    if (hit) {
      previewNode = hit;
      return;
    }
    // Short delay so sweeping the mouse across the bar doesn't fire a request per column.
    previewTimer = setTimeout(async () => {
      try {
        const n = await ask(solve, p.path);
        previewCache.set(key, n);
        if (preview && preview.path.join(',') === key) previewNode = n;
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

  let request = 0;
  let loadedAt = 0;
  let shown = ''; // solve and iteration the node on screen is from
  async function loadNode(p: string[] = path) {
    const id = ++request;
    loadedAt = Date.now();
    try {
      const n = await ask(solve, p);
      if (id !== request) return;
      node = n;
      shown = `${solve}@${n.iteration}`;
      previewCache.clear(); // strategies moved on (solve still running) or a new solve
      nodeError = '';
      waiting = false;
    } catch (e) {
      if (id !== request) return;
      waiting = e instanceof NotReady;
      // A stale deep link (e.g. from an older solve) with nothing on screen: fall back to the root.
      if (p.length && !node && !waiting) return goTo([]);
      nodeError = (e as Error).message;
    }
  }

  export function goTo(p: string[]) {
    onPreview(null);
    path = p;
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
    goTo(at);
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
      const due = s.state !== 'running' || Date.now() - loadedAt > 1500;
      if (s.spotId === solve && due && shown !== `${solve}@${s.iteration}`) loadNode();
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
  onChange={onSettings}
/>

<main class="workspace">
  {#if nodeError && !waiting}<div class="banner">{nodeError}</div>{/if}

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
      <button class="primary" onclick={onSettings}>Open solve settings</button>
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
          <TerminalView {node} onBack={() => goTo(path.slice(0, -1))} />
        </div>
      {/if}
    </section>

    <aside class="right">
      <TableView node={view} status={mine} />
      {#if view.type === 'decision' && view.actions}
        <ActionCards node={view} filter={viewFilter} onFilter={(i) => (filter = i)} />
        <ComboBreakdown cell={focusCell} combos={focusCombos} actions={view.actions} unit={view.unit} />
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
  .center { display: flex; justify-content: center; align-items: flex-start; padding-top: 30px; }
  .empty { grid-column: 1 / -1; text-align: center; padding-top: 12vh; }
  .empty h1 { font-size: 22px; margin-bottom: 6px; }
  .err { color: #ff9aa8; }
  .banner {
    position: absolute; top: 6px; left: 50%; transform: translateX(-50%); z-index: 5;
    background: #3a1820; border: 1px solid #7a2a3a; color: #ffb3bf; padding: 6px 12px; border-radius: 6px;
  }
  @media (max-width: 1100px) {
    .workspace { grid-template-columns: 1fr; overflow-y: auto; }
    .left { height: 80vh; }
  }
</style>
