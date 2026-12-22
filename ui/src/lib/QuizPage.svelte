<script lang="ts">
  // Quiz: a random spot of a solve and a hand to play there. The solve says how good the choice was.
  import { untrack } from 'svelte';
  import CardBadge from './CardBadge.svelte';
  import Choices from './Choices.svelte';
  import Felt from './Felt.svelte';
  import MatrixPanel from './MatrixPanel.svelte';
  import SolveProgress from './SolveProgress.svelte';
  import Term from './Term.svelte';
  import { GRADES, gradeOf, reasons, replyTo, story, verdict, type Grade } from './advice';
  import { api } from './api';
  import { help } from './help.svelte';
  import { HANDS, STREETS, num, pct, positionLabels, solveName } from './poker';
  import { NO_SCORE, addAnswer, loadScore, makeQuestion, saveScore, streetsOf, type Question } from './quiz';
  import { NotReady, ask, solver, working } from './solver.svelte';
  import type { LibraryEntry } from './types';

  interface Props {
    active: boolean; // on screen
    onStudy: (solve: string, path: string[], cls: number) => void;
    onSettings: () => void;
  }
  let { active, onStudy, onSettings }: Props = $props();

  // ---- The solve and what is asked about ----
  let solves = $state.raw<LibraryEntry[]>([]); // saved ones that can be opened
  let solve = $state('');
  let street = $state<number | null>(null);
  let seat = $state<number | null>(null);

  const entry = $derived(solves.find((s) => s.id === solve));
  const streets = $derived(entry?.config ? streetsOf(entry.config) : []);
  const seats = $derived(entry ? (entry.config?.positions ?? positionLabels(entry.players)) : []);

  /** A question with everything its answer needs, so that it shows at once. */
  interface Ready extends Question {
    solve: string;
    cls: number;
    why: string[];
  }
  let question = $state.raw<Ready | null>(null);
  let picked = $state<number | null>(null);
  let ahead: Promise<Ready | null> | null = null; // the next one, made while the player thinks
  let series = 0; // another solve or filter starts a new one; what was being made for the last one is dropped
  let asked: string[] = []; // lately, so that they do not come back at once

  let loading = $state(false);
  let started = $state(false); // the library has been read
  let problem = $state('');
  let blocked = $state(false); // nothing is solved yet, but it will be: goes on by itself

  const keyOf = (q: Question) => `${q.node.path}|${HANDS[q.hand.cls]}`;

  async function make(): Promise<Ready | null> {
    const id = solve, all = streets, mine = series;
    // A question that was dropped asks nothing more: it would open its solve again under the next one.
    const get = async (path: string[], combo = '', player: number | null = null, values = true) => {
      if (mine !== series) throw new Error('dropped');
      return ask(id, path, { hand: combo, seat: player, values });
    };
    const q = await makeQuestion((path, values) => get(path, '', null, values), all, { street, seat }, (x) => asked.includes(keyOf(x)));
    if (!q) return null;
    const withHand = (path: string[], values: boolean) => get(path, q.hand.combo, q.node.actor, values);
    const { hand } = await withHand(q.node.path, true);
    const reply = await replyTo(withHand, q.node, q.advice.best);
    return { ...q, solve: id, cls: q.hand.cls, why: reasons(q.node, hand!, q.advice, reply, q.node.street < all.at(-1)!) };
  }

  async function next() {
    const mine = series;
    const coming = ahead ?? make();
    ahead = null;
    review = null;
    loading = true;
    problem = '';
    blocked = false;
    try {
      const q = await coming;
      if (mine !== series) return;
      question = q;
      picked = null;
      if (!q) problem = `This solve has no clear decision to ask about${street === null && seat === null ? '. Solve it for longer, or pick another one.' : ' there. Pick another street or seat.'}`;
      else {
        asked = [keyOf(q), ...asked].slice(0, 60);
        ahead = make();
        ahead.catch(() => {}); // shown when it is asked for
      }
    } catch (e) {
      if (mine !== series) return;
      problem = (e as Error).message;
      blocked = e instanceof NotReady;
    } finally {
      if (mine === series) loading = false;
    }
  }

  function restart() {
    ++series;
    ahead = null;
    question = null;
    next();
  }

  function pickSolve(id: string) {
    solve = id;
    if (street !== null && !streets.includes(street)) street = null;
    if (seat !== null && seat >= seats.length) seat = null;
    restart();
  }

  // The library can have changed since the last visit. The first time, the quiz takes the active
  // solve, or the newest one.
  async function enter() {
    try {
      const s = await api.status();
      solves = (await api.library()).solves.filter((x) => !x.error);
      if (!solves.length && s.state === 'running') {
        blocked = true;
        problem = 'A solve is running. The quiz starts with it when it is done.';
        return;
      }
      problem = '';
      if (!entry && solves.length)
        pickSolve((solves.find((x) => x.id === s.spotId) ?? [...solves].sort((a, b) => b.updatedAt - a.updatedAt)[0]).id);
      else if (!question && !loading && entry) next();
    } catch (e) {
      problem = (e as Error).message;
    } finally {
      started = true;
    }
  }
  $effect(() => {
    if (active) untrack(enter);
  });
  $effect(() => {
    if (active && blocked && !working(solver.status))
      untrack(() => {
        blocked = false;
        if (solve) next();
        else enter();
      });
  });

  // ---- Answers ----
  interface Answer {
    question: Ready;
    picked: number;
    grade: Grade;
  }
  let score = $state(loadScore());
  let recent = $state.raw<Answer[]>([]);
  let review = $state.raw<Answer | null>(null); // an earlier one, shown again
  let nextButton = $state<HTMLButtonElement>();

  function answer(i: number) {
    if (!question || picked !== null || review || loading || i >= question.node.actions!.length) return;
    const { advice, node } = question;
    picked = i;
    score = addAnswer(score, advice.fine[i], advice.costs[i] / node.perBb);
    saveScore(score);
    recent = [{ question, picked: i, grade: gradeOf(advice, i, node) }, ...recent].slice(0, 14);
  }

  function resetScore() {
    if (!confirm('Start again from zero?')) return;
    score = { ...NO_SCORE };
    saveScore(score);
    recent = [];
    review = null;
  }

  export function onKey(e: KeyboardEvent) {
    if (/^[1-9]$/.test(e.key)) answer(Number(e.key) - 1);
    if (e.key === 'Escape') review = null;
  }

  // ---- What is on screen: the question, or an earlier answer ----
  const shown = $derived(review?.question ?? question);
  const choice = $derived(review?.picked ?? picked);
  const grade = $derived(shown && choice !== null ? gradeOf(shown.advice, choice, shown.node) : null);
  const hero = $derived(shown?.node.players[shown.node.actor!]);
  const cards = $derived(shown ? [shown.hand.combo.slice(0, 2), shown.hand.combo.slice(2)] : []);

  // After an answer, Enter and Space go on. Also when the page was left in between.
  $effect(() => {
    if (active && choice !== null) nextButton?.focus({ preventScroll: true });
  });

  // The glossary's examples would give the answer away.
  $effect(() => {
    if (active)
      help.here = {
        node: choice === null ? null : (shown?.node ?? null),
        cell: choice === null ? null : shown?.node.matrix?.[shown.cls],
        status: solver.status,
      };
  });
</script>

<main class="quiz">
  <header class="bar">
    {#if solves.length}
      <label class="which">Questions from
        <select value={solve} onchange={(e) => pickSolve(e.currentTarget.value)} title={entry && solveName(entry, solves)}>
          {#each solves as s (s.id)}<option value={s.id}>{solveName(s, solves)}</option>{/each}
        </select>
      </label>
    {/if}
    {#if streets.length > 1}
      <label>Street
        <select bind:value={street} onchange={restart}>
          <option value={null}>Any</option>
          {#each streets as s}<option value={s}>{STREETS[s]}</option>{/each}
        </select>
      </label>
    {/if}
    {#if seats.length}
      <label><Term id="positions">Your seat</Term>
        <select bind:value={seat} onchange={restart}>
          <option value={null}>Any</option>
          {#each seats as s, i}<option value={i}>{s}</option>{/each}
        </select>
      </label>
    {/if}
    <div class="score num">
      {#if score.asked}
        <span><b>{score.right}</b> of {score.asked} right <span class="muted">({pct(score.right / score.asked, 0)})</span></span>
        <span>Streak <b>{score.streak}</b> <span class="muted">(best {score.best})</span></span>
        <span><Term id="evLoss">Lost</Term> <b>{num(score.lost / score.asked)} bb</b> <span class="muted">per question</span></span>
        <button onclick={resetScore}>Reset</button>
      {:else}<span class="muted">Your score appears here.</span>{/if}
    </div>
  </header>

  {#if problem}
    <div class="problem">
      <p>{problem}</p>
      {#if blocked}<SolveProgress text={solver.status?.label ?? 'Solving'} />
      {:else if entry}<button onclick={restart}>Try again</button>{/if}
    </div>
  {/if}

  {#if shown && hero}
    <div class="cols">
      <section class="play">
        <div class="felt"><Felt node={shown.node} anchor={hero.seat} {cards} /></div>

        <ul class="story">
          {#each story(shown.node, hero.seat) as line}
            <li>
              <b>{STREETS[line.street]}</b>
              {#each line.cards as c}<CardBadge card={c} size="sm" />{/each}
              <span>{line.text}</span>
            </li>
          {/each}
        </ul>

        <div class="ask">
          <h2>
            You are <span class="seat">{hero.position}</span> with
            <span class="hand">{#each cards as c}<CardBadge card={c} />{/each}</span>
            <span>What do you do?</span>
          </h2>
          <Choices
            actions={shown.node.actions!}
            freqs={choice === null ? null : shown.advice.freqs}
            costs={shown.advice.costs}
            unit={shown.node.unit}
            best={choice === null ? null : shown.advice.best}
            picked={choice}
            keys
            onPick={choice === null ? answer : null}
          />
        </div>

        <div class="go">
          {#if choice === null}<span class="muted">Click your choice, or press its number.</span>
          {:else}
            {#if review}<button class="primary" bind:this={nextButton} onclick={() => (review = null)}>Back to the quiz</button>
            {:else}<button class="primary" bind:this={nextButton} onclick={next} disabled={loading}>Next question</button>{/if}
            <button onclick={() => onStudy(shown.solve, shown.node.path, shown.cls)} title="Open this spot in Study, with the whole range">See it in Study</button>
          {/if}
        </div>
      </section>

      <section class="answer">
        {#if choice === null || !grade}
          <div class="cover">
            <p>After your answer, this side shows what the solver does with every hand here, and how good your choice was:</p>
            <ul>
              {#each Object.values(GRADES) as g}<li style="--c:{g.color}"><b>{g.name}</b><span>{g.means}</span></li>{/each}
            </ul>
          </div>
        {:else}
          <div class="verdict" style="--c:{GRADES[grade].color}" aria-live="polite">
            <p><b>{GRADES[grade].name}.</b> {verdict(shown.node, shown.advice, choice, shown.cls)}</p>
            {#each shown.why as reason}<p class="why">{reason}</p>{/each}
          </div>
          <div class="grid">
            <MatrixPanel node={shown.node} filter={null} focus={null} pinned={shown.cls} onHover={() => {}} onPin={() => {}} />
          </div>
        {/if}
      </section>
    </div>

    <footer class="recent">
      <span class="muted">Your last answers</span>
      {#each recent as a}
        <button
          class:on={review ? review === a : a.question === question}
          style="--c:{GRADES[a.grade].color}"
          title="{a.question.node.actorPosition}, {a.question.node.streetName.toLowerCase()}: {GRADES[a.grade].name.toLowerCase()}"
          onclick={() => (review = a.question === question ? null : a)}
        ><i></i>{HANDS[a.question.cls]}</button>
      {:else}<span class="faint">none yet</span>{/each}
    </footer>
  {:else if loading}
    <p class="center muted">Looking for a question…</p>
  {:else if started && !solves.length && !problem}
    <div class="center">
      <h1>Nothing to ask about yet</h1>
      <p class="muted">The quiz takes its questions from a solved spot, and nothing is solved yet.</p>
      <button class="primary" onclick={onSettings}>Solve a spot</button>
    </div>
  {/if}
</main>

<style>
  .quiz { flex: 1; min-height: 0; padding: 8px; display: flex; flex-direction: column; gap: 8px; }
  .bar {
    display: flex; flex-wrap: wrap; align-items: center; gap: 6px 14px; padding: 7px 10px; font-size: 12px;
    background: var(--panel); border: 1px solid var(--border); border-radius: 6px;
  }
  .bar label { display: flex; align-items: center; gap: 6px; color: var(--muted); }
  .bar select { padding: 3px 6px; }
  .which { flex: 0 1 430px; min-width: 200px; white-space: nowrap; }
  .which select { flex: 1; min-width: 0; text-overflow: ellipsis; }
  .score { margin-left: auto; display: flex; flex-wrap: wrap; align-items: center; gap: 4px 16px; }
  .score button { font-size: 11.5px; padding: 2px 8px; }

  .problem { padding: 10px 14px; background: var(--panel); border: 1px solid var(--border); border-radius: 6px; }
  .problem p { margin: 0 0 8px; }

  .cols { flex: 1; min-height: 0; display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 8px; }
  .play {
    min-height: 0; overflow-y: auto; display: flex; flex-direction: column; gap: 10px; padding: 10px 14px;
    background: var(--panel); border: 1px solid var(--border); border-radius: 6px;
  }
  .felt { flex: 1 1 230px; min-height: 225px; max-height: 360px; display: grid; }
  .story { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; line-height: 20px; }
  .story :global(.card) { margin-right: 2px; }
  .story b { display: inline-block; min-width: 50px; color: var(--muted); font-size: 12px; }

  h2 { margin: 0 0 12px; font-size: 16px; font-weight: 600; display: flex; flex-wrap: wrap; align-items: center; gap: 4px 7px; }
  .seat { font-weight: 800; color: var(--teal); }
  .hand { display: inline-flex; gap: 3px; margin-right: 8px; }

  .go { display: flex; align-items: center; gap: 8px; min-height: 38px; } /* always there, so that nothing moves */
  .go .primary { padding: 8px 18px; }

  .answer { min-height: 0; display: flex; flex-direction: column; gap: 8px; line-height: 1.45; }
  .answer p { margin: 0; }
  .grid { flex: 1; min-height: 0; }
  .verdict { padding: 9px 14px; border: 1px solid var(--border); border-left: 4px solid var(--c); border-radius: 6px; background: color-mix(in srgb, var(--c) 11%, var(--panel)); }
  .verdict b { color: var(--c); font-size: 14.5px; }
  .verdict .why { margin-top: 4px; font-size: 12.5px; color: #c6c6d0; }
  .cover {
    flex: 1; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 16px; padding: 24px; color: var(--muted);
    background: var(--panel); border: 1px dashed var(--border); border-radius: 6px;
  }
  .cover p { max-width: 400px; text-align: center; }
  .cover ul { list-style: none; margin: 0; padding: 0; display: grid; gap: 5px; font-size: 12.5px; }
  .cover li { display: grid; grid-template-columns: 110px auto; }
  .cover b { color: var(--c); }

  .recent { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; font-size: 12px; min-height: 26px; }
  .recent > span { margin-right: 4px; }
  .recent button { font-size: 11.5px; padding: 2px 8px; border-radius: 11px; display: inline-flex; align-items: center; gap: 5px; }
  .recent button.on { border-color: var(--c); }
  .recent i { width: 8px; height: 8px; border-radius: 50%; background: var(--c); }

  .center { margin: 12vh auto 0; text-align: center; }
  h1 { font-size: 22px; margin-bottom: 6px; }

  @container (max-width: 960px) {
    .quiz { overflow-y: auto; }
    .cols { flex: none; grid-template-columns: 1fr; }
    .play { overflow: visible; }
    .grid { flex: none; height: 80vh; }
    .cover { min-height: 260px; }
  }
</style>
