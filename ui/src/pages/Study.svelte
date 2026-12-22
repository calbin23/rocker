<!-- Looking around in a solve: who does what at any point of the hand. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { ApiError, aborted, api, reason } from '../lib/api';
  import { IMPOSSIBLE, STREETS, splitCards } from '../lib/cards';
  import { actionColors } from '../lib/colors';
  import { draft, freeName } from '../lib/draft.svelte';
  import { count, engineName, exploitable, percent, stepName, value } from '../lib/format';
  import { go, href, router } from '../lib/route.svelte';
  import { byClass, type Filter } from '../lib/stats';
  import { watch } from '../lib/status.svelte';
  import type { Details, Offer, Report, View } from '../lib/types';
  import { hasValues, recall, remember } from '../lib/views';
  import ActionStrip from '../components/ActionStrip.svelte';
  import ActionTiles from '../components/ActionTiles.svelte';
  import Breakdown, { type Pick } from '../components/Breakdown.svelte';
  import CardPicker from '../components/CardPicker.svelte';
  import Dialog from '../components/Dialog.svelte';
  import EquityChart from '../components/EquityChart.svelte';
  import Flops from '../components/Flops.svelte';
  import Hands from '../components/Hands.svelte';
  import Matrix, { type Mode } from '../components/Matrix.svelte';
  import NextCards from '../components/NextCards.svelte';
  import TableView from '../components/TableView.svelte';

  /** How long hand values are estimated where they are not known exactly. */
  const EFFORT = 1500;

  const name = $derived(router.route.path[1] ?? '');
  const node = $derived(Number(router.route.query.get('node') ?? 0) || 0);
  /** Cards of this line, perhaps more than are on the table by now. */
  const board = $derived(splitCards(router.route.query.get('board') ?? ''));

  let details = $state.raw<Details | null>(null);
  let view = $state.raw<View | null>(null);
  let problem = $state('');
  let loading = $state(false);
  let estimating = $state(false);

  let player = $state<number | null>(null);
  let mode = $state<Mode>('strategy');
  let values = $state(false);
  let selected = $state<number | null>(null);
  let pointed = $state<number | null>(null);
  let only = $state<number | null>(null);
  let picked = $state<Pick | null>(null);
  let tab = $state<'hands' | 'breakdown' | 'equity' | 'next' | 'flops'>('hands');
  let dealing = $state<{ street: number; to: Offer | null } | null>(null);
  let dealt = $state<string[]>([]);
  let notice = $state('');

  // The solve itself: read again when it has been worked on.
  $effect(() => {
    const wanted = name;
    void watch.changes;
    // Nothing of another solve may be seen under this name.
    if (untrack(() => details?.name) !== wanted) {
      details = null;
      view = null;
      problem = '';
    }
    api.details(wanted).then(
      (d) => {
        if (wanted !== name) return;
        details = d;
        // Without a place in the address, begin where the solve begins.
        if (!router.route.query.has('board') && d.config?.spot) {
          go(href(['study', wanted], { board: splitCards(d.config.spot.board).join('') }), true);
        }
      },
      (e) => wanted === name && (problem = reason(e)),
    );
  });

  const given = $derived(splitCards(details?.config?.spot?.board ?? '').length);
  const job = $derived(watch.status?.jobs.find((j) => j.name === name)?.job);
  const live = $derived(job?.phase === 'solving');
  const sampling = $derived(details?.engine === 'sampling');
  const steps = $derived((live && job?.steps) || (view?.steps ?? details?.steps ?? 0));
  const exploitability = $derived(job?.exploitability ?? details?.exploitability ?? null);
  /** The solve as it is stored now. */
  const edition = $derived([name, details?.saved, details?.steps].join('/'));

  /** The place that the view belongs to. */
  let shownAt = '';

  async function load(at: { name: string; node: number; board: string }, signal: AbortSignal) {
    const [here, state] = [[at.name, at.node, at.board].join('/'), edition];
    // While the solve goes on, what is remembered is outdated.
    const old = live ? undefined : recall(state, at.node, at.board);
    if (old) [view, shownAt] = [old, here];
    problem = '';
    loading = estimating = false;
    if (old && hasValues(old)) return;
    const ask = async (effort: number) => {
      const answer = await api.view(at.name, at.node, at.board, effort, signal);
      signal.throwIfAborted();
      [view, shownAt] = [answer, here];
      if (answer.steps === details?.steps) remember(state, at.board, answer);
    };
    // Newer numbers for the same place replace the older ones all at once.
    const newer = here === shownAt && view !== null && hasValues(view);
    try {
      if (!old && !newer) {
        loading = true;
        await ask(0);
        loading = false;
      }
      if (newer || !hasValues(view!)) {
        estimating = !newer;
        await ask(EFFORT);
      }
    } catch (e) {
      if (aborted(e)) return;
      problem = reason(e);
      // What was shown belongs to another place, unless only the connection is gone.
      if (!(e instanceof ApiError && e.status === 0)) view = null;
    }
    loading = estimating = false;
  }

  /** An earlier decision of this line, without values that would have to be estimated. */
  async function peek(at: number, signal: AbortSignal): Promise<View> {
    const [state, cards] = [edition, board.join('')];
    const old = live ? undefined : recall(state, at, cards);
    if (old) return old;
    const answer = await api.view(name, at, cards, 0, signal);
    signal.throwIfAborted();
    if (answer.steps === details?.steps) remember(state, cards, answer);
    return answer;
  }

  let refresh = $state(0);
  $effect(() => {
    if (!live) return;
    const timer = setInterval(() => !document.hidden && (refresh += 1), 8000);
    return () => clearInterval(timer);
  });

  $effect(() => {
    const at = { name, node, board: board.join('') };
    void refresh;
    if (!details || details.name !== name || (details.config?.spot && board.length === 0)) return;
    const controller = new AbortController();
    untrack(() => void load(at, controller.signal));
    return () => controller.abort();
  });

  // A place of its own shows the player to act again.
  $effect(() => {
    void node;
    void name;
    player = null;
    only = null;
    picked = null;
  });

  const shown = $derived.by(() => {
    if (!view) return 0;
    if (player !== null && !view.seats[player]?.folded) return player;
    return view.player ?? view.seats.findIndex((s) => !s.folded);
  });
  const acting = $derived(view !== null && view.player === shown);
  const playing = $derived(view?.seats.filter((s) => !s.folded).length ?? 0);
  const colors = $derived(actionColors(view?.choices ?? []));
  const filter = $derived.by((): Filter => {
    if (!view || !picked || view[picked.of].length === 0) return null;
    const [where, id] = [view[picked.of], picked.id];
    return (combo) => where[combo] === id;
  });
  const groups = $derived(view ? byClass(view, shown, filter) : []);
  const known = $derived(view !== null && view.seats[shown].ev !== null);
  /** Somebody who would have to be here with some hand, but has none. */
  const absent = $derived(view?.seats.find((s) => !s.folded && s.combos === 0));
  const look = $derived<Mode>(
    !acting && mode === 'strategy'
      ? 'range'
      : mode === 'ev' && !known
        ? acting
          ? 'strategy'
          : 'range'
        : mode,
  );

  const modes = $derived([
    ...(acting ? [{ id: 'strategy' as const, name: 'Strategy' }] : []),
    { id: 'range' as const, name: 'Range' },
    { id: 'ev' as const, name: 'EV' },
    { id: 'equity' as const, name: 'Equity' },
  ]);
  const tabs = $derived([
    { id: 'hands' as const, name: 'Hands' },
    ...(view && view.street > 0 ? [{ id: 'breakdown' as const, name: 'Made hands & draws' }] : []),
    { id: 'equity' as const, name: 'Equity' },
    ...(view?.player !== null && view && view.board.length > Math.max(given, 3)
      ? [{ id: 'next' as const, name: `${STREETS[view.street]} cards` }]
      : []),
    ...(view?.player !== null && view?.street === 1 && given === 0
      ? [{ id: 'flops' as const, name: 'All flops' }]
      : []),
  ]);
  const open = $derived(tabs.some((t) => t.id === tab) ? tab : 'hands');

  function place(to: number, cards: string[], replace = false) {
    go(href(['study', name], { node: to || undefined, board: cards.join('') }), replace);
  }

  function take(offer: Offer) {
    if (offer.cards > board.length) deal(offer.cards - 2, offer);
    else place(offer.node, board);
  }

  function deal(street: number, to: Offer | null) {
    dealt = [];
    dealing = { street, to };
  }

  const first = $derived(dealing ? (dealing.street === 1 ? 0 : dealing.street + 1) : 0);
  const wanted = $derived(dealing?.street === 1 ? 3 : 1);

  function choose(cards: string[]) {
    dealt = cards;
    if (cards.length < wanted || !dealing) return;
    // Later cards stay unless they have been used now.
    const later = board.slice(first + wanted);
    const rest = later.some((c) => cards.includes(c)) ? [] : later;
    const to = dealing.to?.node ?? node;
    const next = [...board.slice(0, first), ...cards, ...rest];
    const needed = dealing.to?.cards ?? view?.board.length ?? 0;
    dealing = null;
    // Another flop may leave the line without a turn card.
    if (next.length >= needed) place(to, next);
    else place(0, next);
  }

  function back() {
    const step = view?.history.at(-1);
    if (step) place(step.node, board);
  }

  // Reports are made when they are looked at. An older one stays until the newer one is there.
  let report = $state.raw<{ place: string; key: string; data: Report } | null>(null);
  const reportPlace = $derived.by(() => {
    if (!view || (open !== 'next' && open !== 'flops')) return '';
    return [open, name, view.node, open === 'next' ? view.board.slice(0, -1).join('') : ''].join('/');
  });
  const reportKey = $derived(reportPlace && [reportPlace, edition, view?.steps].join('/'));
  $effect(() => {
    const key = reportKey;
    if (!key || untrack(() => report?.key) === key) return;
    const place = untrack(() => reportPlace);
    const controller = new AbortController();
    const at = untrack(() => ({ kind: open, node: view!.node, board: view!.board.join('') }));
    const ask =
      at.kind === 'next'
        ? api.runouts(name, at.node, at.board, controller.signal)
        : api.flops(name, at.node, controller.signal);
    ask.then((data) => (report = { place, key, data })).catch((e) => !aborted(e) && (problem = reason(e)));
    return () => controller.abort();
  });

  let noticeTimer = 0;
  function tell(text: string) {
    notice = text;
    clearTimeout(noticeTimer);
    noticeTimer = window.setTimeout(() => (notice = ''), 4000);
  }

  async function copyRange() {
    if (!view) return;
    const reach = view.seats[shown].reach;
    const top = Math.max(...reach, 1e-12);
    try {
      const { text } = await api.rangeFromWeights(reach.map((r) => Math.min(r / top, 1)));
      await navigator.clipboard.writeText(text);
      tell(`Copied the range of ${view.seats[shown].name}.`);
    } catch (e) {
      tell(reason(e));
    }
  }

  async function refine() {
    if (!view) return;
    try {
      const { config } = await api.spot(name, view.node, view.board.join(''));
      const taken = (await api.solves()).map((s) => s.name);
      draft.set(freeName(`${name} ${view.board.join('')}`, taken), config);
      go(href(['new']));
    } catch (e) {
      tell(reason(e));
    }
  }

  function key(event: KeyboardEvent) {
    const target = event.target as HTMLElement;
    if (event.ctrlKey || event.metaKey || event.altKey || dealing || !view) return;
    if (target.closest('input, select, textarea')) return;
    if (event.key === 'ArrowLeft' || event.key === 'Backspace') {
      event.preventDefault();
      back();
    } else if (/^[1-9]$/.test(event.key)) {
      const offer = [...view.choices].reverse()[Number(event.key) - 1];
      if (offer) take(offer);
    } else if (event.key === 'Escape') {
      selected = null;
      picked = null;
    }
  }

  const valueNote = $derived(
    view?.unit === 'prize'
      ? 'Change in prize money since the start of the hand'
      : 'Big blinds won from here on; folding is worth 0',
  );
  const possible = $derived(view ? view.made.length === 0 || view.made.some((m) => m !== IMPOSSIBLE) : false);
</script>

<svelte:window onkeydown={key} />
<svelte:head><title>{name} – Roker</title></svelte:head>

<div class="title">
  <h1>{name}</h1>
  {#if details}
    <p class="muted">
      {details.title}
      {#if details.engine}
        · {engineName(details.engine)} · {count(steps)} {stepName(details.engine)}
      {/if}
      {#if exploitability !== null}· exploitable for {exploitable(exploitability)} of the pot{/if}
      {#if live}· <b>still solving</b>{/if}
    </p>
    <a class="button small" href={href(['solves', name])}>About this solve</a>
  {/if}
</div>

{#if problem}
  <p class="problem" role="alert">
    {problem}
    {#if node !== 0}<a href={href(['study', name], { board: board.slice(0, given).join('') })}>
        Go to the start
      </a>{/if}
  </p>
{/if}

{#if view && details}
  <ActionStrip
    {view}
    {given}
    ontake={take}
    onback={(to) => place(to, board)}
    ondeal={(street) => deal(street, null)}
    onpeek={peek}
  />

  <div class="main">
    <section class="left" aria-label="Range">
      <div class="toolbar">
        <div class={['segments', { tight: playing > 3 }]} role="group" aria-label="Player">
          {#each view.seats as seat, p (p)}
            {#if !seat.folded}
              <button type="button" aria-pressed={p === shown} onclick={() => (player = p)}>
                {seat.name}{p === view.player && playing <= 3 ? ' to act' : ''}
              </button>
            {/if}
          {/each}
        </div>
        <div class="segments" role="group" aria-label="Show">
          {#each modes as m (m.id)}
            <button
              type="button"
              aria-pressed={look === m.id}
              disabled={m.id === 'ev' && !known}
              onclick={() => (mode = m.id)}
            >
              {m.name}
            </button>
          {/each}
        </div>
      </div>

      <Matrix
        {groups}
        options={acting ? view.choices : []}
        {colors}
        mode={look}
        {values}
        {only}
        unit={view.unit}
        {selected}
        onselect={(c) => {
          selected = c;
          if (c !== null) tab = 'hands';
        }}
        onpoint={(c) => (pointed = c)}
        stale={loading}
      />

      <div class="under">
        {#if look === 'strategy'}
          <label class="check">
            <input type="checkbox" bind:checked={values} disabled={!known} /> Values in the grid
          </label>
        {:else if look === 'range'}
          <span class="muted">Numbers: percent of the hand that gets here</span>
        {:else if look === 'ev'}
          <span class="muted">{valueNote}</span>
        {:else}
          <span class="muted">Equity in percent</span>
        {/if}
        {#if picked}
          <button type="button" class="button small" onclick={() => (picked = null)}>Show all hands</button>
        {/if}
        <button type="button" class="link" onclick={copyRange}>Copy range</button>
        {#if view.street > 0 && view.player !== null}
          <button type="button" class="link" onclick={refine}>
            {playing === 2 && sampling ? 'Solve this spot exactly' : 'Solve this spot on its own'}
          </button>
        {/if}
        <span class="muted notice" role="status">{notice}</span>
      </div>
    </section>

    <section class="right" aria-label="Details">
      <TableView {view} {shown} onchoose={(p) => (player = p)} />

      <div class="totals">
        <p class="muted nums">
          <b>{view.seats[shown].name}</b>
          {view.seats[shown].combos.toFixed(1)} combos ·
          <span title={valueNote}>
            EV {view.seats[shown].ev === null && estimating ? '…' : value(view.seats[shown].ev, view.unit)}
          </span>
          {#if view.ev_error && acting}<span title="Typical error of the value of a single hand">
              (hands ± {value(view.ev_error, view.unit)})
            </span>{/if}
          · equity {view.seats[shown].equity === null ? '–' : percent(view.seats[shown].equity ?? 0)}
          · this line: {percent(view.probability, 2)} of hands
        </p>
        {#if absent}
          <p class="muted">{absent.name} never plays like this, so values and equities are unknown here.</p>
        {/if}
      </div>

      {#if view.player !== null}
        <ActionTiles {view} {colors} {estimating} ontake={take} onpoint={(a) => (only = acting ? a : null)} />
      {:else}
        <div class="over panel">
          <span>
            {view.kind === 'folded'
              ? 'Everybody else has folded.'
              : 'The betting is over; the hands are compared once all cards are out.'}
          </span>
          <button type="button" class="button small" onclick={back}>Back</button>
        </div>
      {/if}

      <div class="panel tabs">
        <div class="segments" role="tablist" aria-label="Details">
          {#each tabs as t (t.id)}
            <button type="button" role="tab" aria-selected={open === t.id} onclick={() => (tab = t.id)}>
              {t.name}
            </button>
          {/each}
        </div>
        <div role="tabpanel">
          {#if open === 'hands'}
            <Hands {view} player={shown} cls={pointed ?? selected} {colors} {filter} {estimating} />
          {:else if open === 'breakdown'}
            <Breakdown {view} player={shown} {colors} {picked} onpick={(p) => (picked = p)} />
          {:else if open === 'equity'}
            {#if possible}<EquityChart {view} player={shown} />{/if}
          {:else if report?.place !== reportPlace}
            <p class="muted wait">
              {open === 'flops' ? 'Going through all flops…' : 'Going through all cards…'}
            </p>
          {:else if open === 'next'}
            <NextCards
              {view}
              {colors}
              report={report.data}
              onchoose={(card) =>
                place(node, [
                  ...view!.board.slice(0, -1),
                  card,
                  ...board.slice(view!.board.length).filter((c) => c !== card),
                ])}
            />
          {:else}
            <Flops {view} {colors} report={report.data} onchoose={(cards) => place(node, cards)} />
          {/if}
        </div>
      </div>
    </section>
  </div>
{:else if !problem}
  <p class="muted wait">Reading the solve…</p>
{/if}

{#if dealing}
  <Dialog
    title={wanted === 3 ? 'Choose the flop' : `Choose the ${STREETS[dealing.street].toLowerCase()} card`}
    width={560}
    onclose={() => (dealing = null)}
  >
    <CardPicker count={wanted} dead={board.slice(0, first)} chosen={dealt} onchange={choose} />
  </Dialog>
{/if}

<style>
  .title {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 14px;
    margin-bottom: 10px;
  }

  .title .button {
    margin-left: auto;
  }

  .problem {
    margin-bottom: 10px;
  }

  .main {
    display: grid;
    /* The grid is as large as the window allows without scrolling. */
    grid-template-columns: min(55%, max(460px, 100vh - 344px)) minmax(400px, 1fr);
    gap: 16px;
    align-items: start;
    margin-top: 10px;
  }

  .left {
    display: grid;
    gap: 8px;
    min-width: 0;
  }

  .right {
    display: grid;
    gap: 10px;
    min-width: 0;
  }

  .toolbar,
  .under {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px 16px;
  }

  .under {
    justify-content: start;
    min-height: 26px;
    font-size: 13px;
  }

  .notice {
    margin-left: auto;
  }

  .totals b {
    color: var(--text);
  }

  .over {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 12px;
  }

  .tight button {
    padding: 0 8px;
  }

  .tabs {
    overflow: hidden;
  }

  .tabs > .segments {
    display: flex;
    border: 0;
    border-bottom: 1px solid var(--line);
    border-radius: 0;
  }

  .wait {
    padding: 14px;
  }

  @media (max-width: 1000px) {
    .main {
      grid-template-columns: minmax(0, 1fr);
    }

    .left,
    .right {
      width: 100%;
      max-width: 640px;
      margin: 0 auto;
    }
  }
</style>
