<script lang="ts">
  // My hand: a table, your two cards and what everybody did so far. The page says what to do next.
  import { untrack } from 'svelte';
  import ActionLine from './ActionLine.svelte';
  import Blinds from './Blinds.svelte';
  import CardBadge from './CardBadge.svelte';
  import CardGrid from './CardGrid.svelte';
  import ChancePicker from './ChancePicker.svelte';
  import Choices from './Choices.svelte';
  import Felt from './Felt.svelte';
  import MatrixPanel from './MatrixPanel.svelte';
  import SolveProgress from './SolveProgress.svelte';
  import Term from './Term.svelte';
  import { advise, mix, notes, reasons, replyTo, wellKnown, words, type Advice } from './advice';
  import { api } from './api';
  import { isTable, tableSettings, tableSolves } from './hand';
  import { help } from './help.svelte';
  import { HANDS, actionColor, fmtIters, newTable, num, pct, positionLabels, resizeSeats, solveName, stackInChips, tableForm } from './poker';
  import { NotReady, ask, lookDue, solveTable, solver, working, type Look } from './solver.svelte';
  import type { LibraryEntry, NodeResponse, TableForm } from './types';

  interface Props {
    active: boolean; // on screen
    onStudy: (solve: string, path: string[], cls: number | null) => void;
  }
  let { active, onStudy }: Props = $props();

  // ---- The table, the seat and the cards ----
  let form = $state<TableForm>(newTable(6, 100));
  let solves = $state.raw<LibraryEntry[]>([]); // saved solves of whole tables
  let table = $state(''); // the one that answers here
  let seatName = $state('BTN');
  let cards = $state<string[]>([]);

  const labels = $derived(positionLabels(form.players));
  const seat = $derived(labels.includes(seatName) ? labels.indexOf(seatName) : Math.max(0, form.players - 3));
  const entry = $derived(solves.find((s) => s.id === table));

  // ---- The hand ----
  let path = $state<string[]>([]);
  let node = $state.raw<NodeResponse | null>(null);
  let advice = $state.raw<Advice | null>(null);
  let why = $state.raw<string[]>([]);

  let started = $state(false); // the library has been read
  let starting = $state(false); // a solve is being set up
  let problem = $state('');
  let blocked = $state(false); // the solve has not begun yet: goes on when it has

  const running = $derived(solver.status?.state === 'running' && solver.status.spotId === table);

  /** A point of the hand. Without `values` it is there at once. */
  function load(at: string[], values = true): Promise<NodeResponse> {
    const hand = cards.length === 2 ? cards.join('') : '';
    return ask(table, at, { hand, seat: hand ? seat : null, values, signal: values ? asking.signal : undefined });
  }

  let request = 0;
  let asking = new AbortController(); // about this point of the hand
  let looked: Look = { at: 0, took: 0 }; // when the point of a running solve was refreshed
  let shown = ''; // solve and iteration of what is on screen
  async function go(at: string[]) {
    if (!table) return;
    const id = ++request, begun = Date.now(), moved = node?.path.join() !== at.join();
    path = at;
    looked = { at: Infinity, took: 0 }; // not while this one is on its way
    if (moved) {
      asking.abort();
      asking = new AbortController();
    }
    try {
      let n = await load(at, !moved);
      if (id !== request) return;
      if (n.pending) {
        // What everybody did shows at once. The advice needs what the hand is worth.
        node = n;
        advice = null;
        why = [];
        problem = '';
        blocked = false;
        n = await load(at);
      }
      const mine = n.type === 'decision' && n.actor === seat && n.hand ? advise(n, n.hand) : null;
      const reply = mine && (await replyTo(load, n, mine.best));
      if (id !== request) return;
      node = n;
      advice = mine;
      why = mine ? reasons(n, n.hand!, mine, reply, n.street < 3) : [];
      shown = `${table}@${n.iteration}`;
      problem = '';
      blocked = false;
    } catch (e) {
      if (id === request) fail(e);
    } finally {
      if (id === request) looked = { at: Date.now(), took: Date.now() - begun };
    }
  }

  function fail(e: unknown) {
    problem = (e as Error).message;
    blocked = e instanceof NotReady;
  }

  function clearActions() {
    node = null;
    advice = null;
    problem = '';
    go([]);
  }

  function newHand() {
    cards = [];
    clearActions();
  }

  // ---- Which solve answers ----
  async function listSolves() {
    solves = (await api.library()).solves.filter((s) => !s.error && s.config && isTable(s.config));
  }

  /** The table in the form has changed: is it solved? */
  function lookUp() {
    resizeSeats(form);
    table = tableSolves(solves, form)[0]?.id ?? '';
    clearActions();
  }

  function pickSolve(id: string) {
    const found = solves.find((s) => s.id === id)!;
    form = tableForm(found.config!, form);
    table = id;
    clearActions();
  }

  // The library can have changed since the last visit. The first time, the page takes the table of
  // the active solve, or the newest one.
  async function enter() {
    try {
      const s = await api.status();
      await listSolves();
      if (!started && solves.length)
        pickSolve((solves.find((x) => x.id === s.spotId) ?? [...solves].sort((a, b) => b.updatedAt - a.updatedAt)[0]).id);
      else if (!table && tableSolves(solves, form).length) lookUp();
      started = true;
    } catch (e) {
      fail(e);
    }
  }
  $effect(() => {
    if (active) untrack(enter);
  });

  // Follows the solver: the advice gets better while a solve runs.
  $effect(() => {
    const s = solver.status;
    if (!active || !s) return;
    untrack(() => {
      // A solve of this table has been saved.
      if (s.state !== 'running' && s.spotId === table && s.savedIterations && !solves.some((x) => x.id === table)) listSolves().catch(fail);
      const due = s.state !== 'running' || lookDue(looked, !!problem);
      if (table && s.spotId === table && due && shown !== `${table}@${s.iteration}`) go(path);
    });
  });

  /** Solves the table with the first settings whose tree is small enough. */
  async function solveIt() {
    starting = true;
    problem = '';
    try {
      const ways = tableSettings(form);
      for (let i = 0; ; ++i) {
        try {
          table = await solveTable(ways[i]);
          break;
        } catch (e) {
          if (i === ways.length - 1 || !(e as Error).message.includes('nodes')) throw e;
        }
      }
      clearActions();
    } catch (e) {
      fail(e);
    } finally {
      starting = false;
    }
  }

  // ---- The player ----
  function sit(name: string) {
    seatName = name;
    go(path);
  }

  const board = $derived(node?.board ?? []);
  function pickCard(c: string) {
    const before = cards.length;
    cards = cards.includes(c) ? cards.filter((x) => x !== c) : before === 2 ? [c] : [...cards, c];
    if (cards.length === 2 || before === 2) go(path);
  }

  // ---- What is on screen ----
  const me = $derived(node?.players[seat] ?? null);
  const cls = $derived(node?.hand && !me?.folded ? node.hand.cls : null);
  const myTurn = $derived(node?.type === 'decision' && node.actor === seat);
  // The first iterations of a solve are random play.
  const early = $derived(running && !!node && (solver.status?.progress ?? 0) < 0.03);
  const alsoFine = $derived(advice && node?.actions ? node.actions.filter((_, i) => i !== advice!.best && advice!.fine[i]).map((a) => words(a).toLowerCase()) : []);
  const tips = $derived.by(() => {
    if (!advice || !node?.hand) return [];
    return notes(node.hand, advice, wellKnown(node, seat, node.hand.cls));
  });
  const opponents = $derived((node?.players ?? []).filter((p) => !p.folded && p.seat !== seat).map((p) => p.position).join(' and '));

  const bb = (x: number) => `${num(x)} bb`;
  const result = (net: number) => (Math.abs(net) < 0.005 ? 'break even' : `end the hand ${bb(Math.abs(net))} ${net > 0 ? 'up' : 'down'}`);

  /** How the hand ended for the player, if it did. */
  const ending = $derived.by((): { title: string; text: string } | null => {
    if (!node || !me) return null;
    if (me.folded) return { title: 'You folded', text: me.contributed > 0 ? `That is it for this hand. It cost you ${bb(me.contributed)}.` : 'That is it for this hand. It cost you nothing.' };
    if (node.type !== 'terminal') return null;
    const { equity, net } = node.hand ?? {};
    const name = cls === null ? 'Your hand' : HANDS[cls];
    if (node.terminal!.kind === 'fold') return { title: 'You win the pot', text: `Everybody else folded. You ${result(node.terminal!.payoffs[seat].net)}.` };
    const chance = equity == null ? 'Pick your two cards to see how often they win.' : `${name} wins ${pct(equity, 0)} of the time against what ${opponents} can have here.`;
    return { title: 'Showdown', text: net == null ? chance : `${chance} On average you ${result(net)}.` };
  });

  // Before the flop: straight to the player's own turn.
  const canFoldToMe = $derived.by(() => {
    if (node?.type !== 'decision' || node.street > 0 || node.actor === seat || !me || me.folded || me.allin) return false;
    const bet = Math.max(...node.players.map((p) => p.committed));
    return node.actions!.some((a) => a.type === 'fold') && (me.committed < bet - 1e-9 || seat > node.actor!);
  });
  async function foldToMe() {
    try {
      let n = node!;
      while (n.type === 'decision' && n.actor !== seat) {
        const fold = n.actions!.findIndex((a) => a.type === 'fold');
        if (fold < 0) break;
        n = await load([...n.path, String(fold)], false);
      }
      go(n.path);
    } catch (e) {
      fail(e);
    }
  }

  export function onKey(e: KeyboardEvent) {
    const i = Number(e.key) - 1;
    if (/^[1-9]$/.test(e.key) && node?.type === 'decision' && !ending && node.actions![i]) go([...path, String(i)]);
    if ((e.key === 'Backspace' || e.key === 'ArrowLeft') && path.length) go(path.slice(0, -1));
  }

  $effect(() => {
    if (active) help.here = { node, status: solver.status, cell: cls === null ? null : node?.matrix?.[cls] };
  });
</script>

<main class="hand">
  <aside class="setup">
    <section>
      <h2>The table</h2>
      <select
        class="which"
        value={entry ? table : ''}
        onchange={(e) => pickSolve(e.currentTarget.value)}
        disabled={!solves.length}
        title={entry ? solveName(entry, solves) : 'Tables you have solved'}
        aria-label="Solved tables"
      >
        {#if !entry}<option value="">{running ? 'This table is being solved' : 'Pick a solved table…'}</option>{/if}
        {#each solves as s (s.id)}<option value={s.id}>{solveName(s, solves)}</option>{/each}
      </select>
      <form onchange={lookUp} onsubmit={(e) => e.preventDefault()}>
        <div class="row three">
          <label>Players
            <select bind:value={form.players}>{#each [2, 3, 4, 5, 6, 7, 8, 9] as n}<option value={n}>{n}</option>{/each}</select>
          </label>
          <label>{form.stackMode === 'perSeat' ? 'Stacks (bb)' : 'Stacks'}
            <select bind:value={form.stackMode} onchange={() => (form.stacks = Array(form.players).fill(form.stack))}>
              <option value="uniform">All the same</option>
              <option value="perSeat">Per seat</option>
            </select>
          </label>
          {#if form.stackMode === 'uniform'}
            <label><Term id="stack" side="right">Stack (bb)</Term><input type="number" min="1" bind:value={form.stack} />
              {#if stackInChips(form.stack, form)}<span class="hint">{stackInChips(form.stack, form)}</span>{/if}
            </label>
          {/if}
        </div>
        {#if form.stackMode === 'perSeat'}
          <div class="row seats">
            {#each labels as l, i}<label>{l}<input type="number" min="1" bind:value={form.stacks[i]} /></label>{/each}
          </div>
        {/if}
        <Blinds bind:config={form} small />
      </form>
      {#if entry}
        <p class="small muted">
          Solved for the whole hand ({fmtIters(entry.iterations)} <Term id="iterations" side="right">iterations</Term>).
          {#if entry.config?.maxFlopPlayers}Calls that would bring more than {entry.config.maxFlopPlayers} players to the flop are left out.{/if}
          {#if entry.config?.extras}With {entry.config.extras.join(' and ')}.{/if}
        </p>
      {/if}
    </section>

    <section>
      <h2>Your seat</h2>
      <div class="pills">
        {#each labels as l, i}<button class:on={seat === i} onclick={() => sit(l)}>{l}</button>{/each}
      </div>
    </section>

    <section>
      <h2>Your cards
        <span class="slots">
          {#each [0, 1] as i}{#if cards[i]}<CardBadge card={cards[i]} />{:else}<span class="slot"></span>{/if}{/each}
        </span>
      </h2>
      <CardGrid picked={cards} open={(c) => !board.includes(c)} onPick={pickCard} small />
    </section>

    <button class="new" onclick={newHand} disabled={!table}>New hand</button>
  </aside>

  {#if node && table}
    <div class="line"><ActionLine {node} hero={seat} onGo={go} /></div>
  {/if}

  <section class="play" class:wide={!node?.matrix || !table} class:alone={!node || !table}>
    {#if problem}
      <div class="problem">
        <p>{problem}</p>
        {#if blocked}<SolveProgress text={solver.status?.label ?? 'Solving'} />
        {:else}<button onclick={() => (started ? go(path) : enter())}>Try again</button>{/if}
      </div>
    {/if}

    {#if started && !table}
      <div class="center">
        <h1>This table is not solved yet</h1>
        <p class="muted">
          The solver works out the whole hand, from the first action to the river. That takes a minute or two, once.
          The first advice comes after a few seconds.
        </p>
        <button class="primary" onclick={solveIt} disabled={starting}>Solve this table</button>
        <p class="small muted">To use other bet sizes, solve the table in Study. It then shows up here.</p>
      </div>
    {:else if node && table}
      {#if running}<SolveProgress text={early ? 'Solving. The first advice comes in a moment.' : 'Still solving: the advice gets better until it is done.'} />{/if}
      {#if node.type === 'chance' && node.chance && !me?.folded}
        <ChancePicker
          streetName={node.chance.streetName}
          count={node.chance.count}
          available={node.chance.available.filter((c) => !cards.includes(c))}
          board={node.board}
          onPick={(card) => go([...path, card])}
        />
      {:else}
        <div class="turn">
          {#if ending}
            <h1>{ending.title}</h1>
            <p>{ending.text}</p>
            <div class="buttons">
              <button class="primary" onclick={newHand}>New hand</button>
              {#if path.length}<button onclick={() => go(path.slice(0, -1))}>← Back one step</button>{/if}
            </div>
          {:else if myTurn && cards.length === 2 && (node.pending || (advice && early))}
            <h1>It is your turn</h1>
            <p class="muted">Working on it…</p>
            <Choices actions={node.actions!} onPick={(i) => go([...path, String(i)])} />
          {:else if myTurn && !advice}
            <h1>It is your turn</h1>
            <p>{cards.length < 2 ? 'Pick your two cards on the left to see what to do with them.' : 'The solve has no answer for this hand here.'} This is what {node.actorPosition} does with all hands together:</p>
            <Choices actions={node.actions!} freqs={node.summary!.freqs} onPick={(i) => go([...path, String(i)])} />
          {:else if myTurn && advice}
            <div class="best" style="--c:{actionColor(node.actions![advice.best])}">
              <span class="muted">Best move</span>
              <b>{words(node.actions![advice.best])}</b>
              {#if alsoFine.length}<span>Also fine: {alsoFine.join(', ')}</span>{/if}
            </div>
            {#if advice.inRange}<p>{mix(node, advice, node.hand!.cls)}</p>{/if}
            {#each why as reason}<p>{reason}</p>{/each}
            {#each tips as tip}<p class="note">{tip}</p>{/each}
            <h3>What did you do?</h3>
            <Choices actions={node.actions!} freqs={advice.inRange ? advice.freqs : null} costs={advice.costs} unit={node.unit} best={advice.best} onPick={(i) => go([...path, String(i)])} />
          {:else}
            <div class="question">
              <h1>What did {node.actorPosition} do?</h1>
              {#if canFoldToMe}<button onclick={foldToMe}>Everybody folds to me</button>{/if}
            </div>
            <Choices actions={node.actions!} freqs={early ? null : node.summary!.freqs} onPick={(i) => go([...path, String(i)])} />
            <p class="small muted">
              {#if !early}The percentages show how often the solver does it in this seat.{/if}
              {#if node.actions!.some((a) => a.type === 'bet' || a.type === 'raise')}If the size you saw is not there, take the closest one.{/if}
            </p>
          {/if}
        </div>
        <div class="felt"><Felt {node} anchor={seat} {cards} /></div>
        {#if !ending}
          <button class="study" onclick={() => onStudy(table, path, cls)}>See this spot in Study</button>
        {/if}
      {/if}
    {:else if !problem}
      <p class="center muted">{table ? 'Opening the table…' : 'Looking for solved tables…'}</p>
    {/if}
  </section>

  {#if node?.matrix && table}
    <section class="range">
      <MatrixPanel {node} filter={null} focus={null} pinned={myTurn ? cls : null} onHover={() => {}} onPin={() => {}} />
    </section>
  {/if}
</main>

<style>
  .hand {
    flex: 1; min-height: 0; padding: 8px; display: grid; gap: 8px;
    grid-template-columns: 346px minmax(0, 1fr) minmax(0, 1fr); grid-template-rows: auto minmax(0, 1fr);
  }
  .setup {
    grid-row: 1 / 3; min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 14px; padding: 10px 12px;
    background: var(--panel); border: 1px solid var(--border); border-radius: 6px;
  }
  .setup section, form { display: flex; flex-direction: column; gap: 8px; }
  h2 { margin: 0; font-size: 13px; display: flex; align-items: center; justify-content: space-between; min-height: 20px; }
  .which { width: 100%; text-overflow: ellipsis; }
  .row { display: grid; gap: 8px; align-items: start; }
  .three { grid-template-columns: 60px minmax(0, 1fr) 90px; }
  .seats { grid-template-columns: repeat(4, minmax(0, 1fr)); }
  label { display: flex; flex-direction: column; gap: 3px; font-size: 11.5px; color: var(--muted); min-width: 0; }
  label input, label select { width: 100%; min-width: 0; height: 28px; padding: 3px 6px; }
  .hint { color: var(--faint); font-size: 11px; }
  .small { font-size: 11.5px; line-height: 1.4; }
  .pills { display: flex; flex-wrap: wrap; gap: 4px; }
  .pills button { font-size: 12px; padding: 3px 10px; border-radius: 12px; }
  .pills button.on { border-color: var(--teal); box-shadow: 0 0 0 1px var(--teal) inset; }
  .slots { display: flex; gap: 4px; }
  .slot { width: 26px; height: 30px; border: 1px dashed #4a4a55; border-radius: 4px; }
  .new { align-self: flex-start; }

  .line { grid-column: 2 / 4; min-width: 0; display: flex; min-height: 88px; }
  .play {
    min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 10px; padding: 10px 14px;
    background: var(--panel); border: 1px solid var(--border); border-radius: 6px; line-height: 1.45;
  }
  .play.wide { grid-column: 2 / 4; align-items: center; }
  .play.alone { grid-row: 1 / 3; }
  .play.wide > :global(*) { width: 100%; max-width: 760px; }
  .play p { margin: 0; }
  .felt { flex: 1 1 200px; min-height: 215px; max-height: 330px; display: grid; }
  .turn { display: flex; flex-direction: column; gap: 8px; }
  h1 { margin: 0; font-size: 17px; }
  h3 { margin: 4px 0 2px; font-size: 13px; }
  .best { display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 12px; padding: 8px 12px; border-left: 4px solid var(--c); border-radius: 0 6px 6px 0; background: color-mix(in srgb, var(--c) 16%, transparent); }
  .best b { font-size: 21px; }
  .note { font-size: 12px; color: #d8c08a; }
  .buttons { display: flex; gap: 8px; }
  .question { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px 12px; min-height: 30px; }
  .study { align-self: flex-start; font-size: 12px; padding: 3px 10px; }
  .range { min-height: 0; }
  .problem { padding: 8px 12px; border: 1px solid #7a2a3a; border-radius: 6px; background: #2c1a1f; }
  .problem p { margin-bottom: 6px; }
  .center { margin: 8vh auto 0; max-width: 520px; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 12px; }

  @container (max-width: 1130px) {
    .hand { grid-template-columns: 346px minmax(0, 1fr); grid-template-rows: none; grid-auto-rows: max-content; overflow-y: auto; }
    .setup { grid-row: 1 / 4; align-self: start; }
    .line, .play, .play.wide, .range { grid-column: 2; }
    .play { overflow: visible; }
    .range { height: 78vh; }
  }
  @container (max-width: 800px) {
    .hand { grid-template-columns: minmax(0, 1fr); }
    .setup, .line, .play, .play.wide, .range { grid-column: 1; grid-row: auto; }
  }
</style>
