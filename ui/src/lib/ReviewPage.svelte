<script lang="ts">
  // Review: hands that were played, from the files of the poker client. They can be replayed, and the solver judges
  // the decisions in them.
  import { tick, untrack } from 'svelte';
  import Choices from './Choices.svelte';
  import HandList, { type Shown } from './HandList.svelte';
  import MatrixPanel from './MatrixPanel.svelte';
  import Replay from './Replay.svelte';
  import Term from './Term.svelte';
  import { GRADES, notes, reasons, replyTo, verdict } from './advice';
  import { api } from './api';
  import { help } from './help.svelte';
  import { atTheTable, classOf, decisionsOf, did, judged, moments, pathTo, positionOf, total, type Judgement } from './history';
  import { STREETS, fmtBytes, num, pct } from './poker';
  import { aborted, reason, roker, type HandsAnswer, type PlayedHand, type Review } from './roker/wire';
  import { ask } from './solver.svelte';
  import type { NodeResponse } from './types';

  interface Props {
    active: boolean; // on screen
    open: string; // number of the hand in the address, if there is one
    onStudy: (solve: string, path: string[], cls: number | null) => void;
  }
  let { active, open, onStudy }: Props = $props();

  // ---- What there is ----
  const FOLDER = 'roker-gto.hands.v1', PACE = 'roker-gto.pace.v1';
  const remembered = (key: string) => {
    try {
      return localStorage.getItem(key) ?? '';
    } catch {
      return '';
    }
  };
  const remember = (key: string, value: string) => {
    try {
      localStorage.setItem(key, value);
    } catch {
      /* only until the page is closed */
    }
  };

  let folder = $state(remembered(FOLDER)); // '' takes the one that is found
  let typed = $state('');
  let asking = $state(false); // for the folder
  let found = $state.raw<HandsAnswer | null>(null);
  let problem = $state('');
  let loading = $state(false);

  let reviews = $state.raw<Review[]>([]);
  const byHand = $derived(reviews.reduce((m, r) => m.set(r.id, [...(m.get(r.id) ?? []), r]), new Map<string, Review[]>()));
  const busy = $derived(reviews.some((r) => r.job));

  async function list(at = folder) {
    loading = true;
    try {
      const answer = await roker.hands(at);
      const before = session?.hands.length;
      found = answer;
      folder = at;
      remember(FOLDER, at);
      problem = '';
      asking = false;
      // The client goes on writing while one plays.
      if (file && before !== session?.hands.length) hands = await roker.session(folder, file);
    } catch (e) {
      problem = reason(e);
    } finally {
      loading = false;
    }
  }

  /** Reads what is new, or everything. There can be thousands, and they are read every second while the solver works. */
  async function readReviews(whole = false) {
    try {
      const since = whole ? 0 : Math.max(0, ...reviews.map((r) => r.saved ?? 0));
      const fresh = await roker.reviews(since), names = new Set(fresh.map((r) => r.name));
      // What was being worked on and is not there any more has been stopped.
      reviews = whole ? fresh : [...reviews.filter((r) => !names.has(r.name) && !r.job), ...fresh];
    } catch (e) {
      problem = reason(e);
    }
  }

  async function enter() {
    await Promise.all([list(), readReviews(true)]);
    if (hand || !found) return;
    const wanted = open && found.sessions.find((s) => s.hands.some((h) => h.id === open));
    const newest = found.sessions.find((s) => s.hands.some((h) => h.played)) ?? found.sessions[0];
    if (wanted) pick(wanted.file, open);
    else if (newest) pick(newest.file, (newest.hands.find((h) => h.played) ?? newest.hands[0]).id);
  }
  $effect(() => {
    if (active) untrack(enter);
  });
  // Somebody comes back from playing.
  const back = () => active && !document.hidden && !loading && enter();

  // Follows the solver while it works on hands.
  $effect(() => {
    if (!active || !busy) return;
    void reviews;
    const timer = setTimeout(() => readReviews(), 1000);
    return () => clearTimeout(timer);
  });

  // ---- The hand on screen ----
  let file = $state('');
  let hands = $state.raw<PlayedHand[]>([]); // of its session
  let id = $state('');
  let at = $state(0); // the moment
  let shown = $state<Shown>('played');
  let listed = $state<HandList>();
  let replay = $state<Replay>();

  const session = $derived(found?.sessions.find((s) => s.file === file));
  const row = $derived(session?.hands.find((h) => h.id === id));
  const hand = $derived(hands.find((h) => h.id === id) ?? null);
  const all = $derived(hand ? moments(hand) : []);
  const now = $derived(all[Math.min(at, all.length - 1)]);
  const own = $derived(byHand.get(id) ?? []);
  const decisions = $derived(hand ? decisionsOf(hand) : []);
  const said = $derived(hand ? judged(hand, own) : []);
  const grades = $derived(new Map(decisions.map((i, k) => [i, said[k]])));
  const how = $derived(total(own, decisions.length));

  async function pick(where: string, which: string) {
    try {
      if (where !== file) {
        const read = await roker.session(folder, where);
        [hands, file] = [read, where];
      }
      id = which;
      refused = '';
      if (active) history.replaceState(null, '', `#/review/${which}`);
      await tick();
      // It starts with the first thing to decide.
      const first = all.findIndex((m) => m.next !== null && m.next === decisions[0]);
      at = Math.max(0, first);
    } catch (e) {
      problem = reason(e);
    }
  }
  const goTo = (action: number) => replay?.go(all.findIndex((m) => m.next === action));

  // ---- Judging ----
  const PACES = { quick: 6, normal: 15, thorough: 45 } as const; // seconds for each of the first two streets; big trees take up to three times as long
  type Pace = keyof typeof PACES;
  const TYPICAL: Record<Pace, number> = { quick: 20, normal: 45, thorough: 130 }; // seconds for a whole hand, on average
  const lastPace = remembered(PACE);
  let pace = $state<Pace>(lastPace in PACES ? (lastPace as Pace) : 'normal');
  let starting = $state(false);
  let refused = $state('');

  async function judgeHands(where: string, ids: string[], again = false) {
    starting = true;
    refused = '';
    try {
      if (again) own.forEach((r) => api.forget(r.name));
      const answer = await roker.review({ folder, file: where, ids, seconds: PACES[pace], again });
      if (answer.refused.length)
        refused = ids.length === 1 ? answer.refused[0][1] : `${answer.refused.length} of them cannot be judged: ${answer.refused[0][1]}`;
      await readReviews(true);
    } catch (e) {
      refused = reason(e);
    } finally {
      starting = false;
    }
  }

  /** Ends the work on hands. What was judged before stays; those that are stopped are forgotten. */
  async function stopAll(only = reviews) {
    const jobs = only.filter((r) => r.job);
    // The one that is worked on comes last, so that no other begins meanwhile.
    for (const r of jobs.sort((a, b) => Number(a.job!.phase !== 'queued') - Number(b.job!.phase !== 'queued')))
      await roker.stop(r.name).catch(() => {});
    await readReviews();
  }

  const space = $derived(reviews.reduce((s, r) => s + r.size, 0));
  async function freeSpace() {
    if (!confirm('This keeps the results of all hands that were judged, but not the grids and ranges behind them. To see those of a hand again, it has to be judged again.')) return;
    try {
      reviews.forEach((r) => api.forget(r.name));
      await roker.stripReviews();
      await readReviews(true);
    } catch (e) {
      problem = reason(e);
    }
  }

  /** How far the solver is with a hand, 0 to 1. */
  const progress = $derived.by(() => {
    if (!hand) return 0;
    const streets = [...new Set([0, ...decisions.map((i) => hand.actions[i].street)])];
    const part = (r: Review | undefined) => (!r ? 0 : !r.job ? 1 : r.job.time_limit ? Math.min(1, r.job.seconds / r.job.time_limit) : 0);
    return streets.reduce((s, street) => s + part(own.find((r) => r.street === street)), 0) / streets.length;
  });
  /** Hands wait, but the solver works on something else. */
  const blocked = $derived(busy && !reviews.some((r) => r.job && r.job.phase !== 'queued'));
  const waiting = $derived(new Set(reviews.filter((r) => r.job?.phase === 'queued').map((r) => r.id)).size);

  // ---- What the solver says at this moment ----
  const action = $derived(now?.next ?? null);
  const judgement = $derived<Judgement | null>(action === null ? null : (grades.get(action) ?? null));
  const cards = $derived(hand && hand.hero !== null ? (hand.players[hand.hero].cards ?? '') : '');
  const cls = $derived(cards ? classOf(cards) : null);
  const mine = $derived(action !== null && hand?.actions[action].player === hand?.hero);

  let node = $state.raw<NodeResponse | null>(null);
  let why = $state.raw<string[]>([]);
  let looking = new AbortController();
  /** Which point of which solve is shown, as a text, so that nothing is asked again while a review goes on. */
  const place = $derived.by(() => {
    if (!hand || action === null) return '';
    const review = own.find((r) => r.street === hand.actions[action].street && !r.job && r.complete);
    const path = review && pathTo(hand, review, action);
    return path ? JSON.stringify([review.name, path, review.steps]) : '';
  });
  $effect(() => {
    const wanted = place, on = active;
    untrack(() => {
      looking.abort();
      node = null;
      why = [];
      if (!wanted || !on || !hand) return;
      const [solve, path] = JSON.parse(wanted) as [string, string[]];
      looking = new AbortController();
      look(solve, path, hand, judgement, looking.signal).catch((e) => !aborted(e) && place === wanted && (problem = reason(e)));
    });
  });

  async function look(solve: string, path: string[], of: PlayedHand, about: Judgement | null, signal: AbortSignal) {
    const get = async (p: string[], values: boolean) => {
      signal.throwIfAborted();
      return atTheTable(await ask(solve, p, { hand: about ? cards : '', seat, values, signal }), of);
    };
    let seat: number | null = null;
    const quick = await get(path, false);
    seat = quick.actor ?? null; // whose cards these are, also after the action
    signal.throwIfAborted();
    node = quick;
    const whole = quick.pending ? await get(path, true) : quick;
    signal.throwIfAborted();
    node = whole;
    if (!about?.advice || !whole.hand) return;
    const reply = await replyTo(get, whole, about.advice.best);
    signal.throwIfAborted();
    why = reasons(whole, whole.hand, about.advice, reply, whole.street < 3);
  }

  const tips = $derived.by(() => {
    if (!judgement?.advice || cls === null) return [];
    const { advice, decision } = judgement;
    const out = notes({ cls } as Parameters<typeof notes>[0], advice, true);
    if (decision.others < 0.003)
      out.push('Good players hardly ever play like the others did here. The solver takes them to hold what loses the least that way, so read this as a rough guide.');
    return out;
  });
  const amount = (x: number) => `${num(x / hand!.blinds[1])} bb`;

  export function onKey(e: KeyboardEvent) {
    if (e.key === 'ArrowLeft') replay?.go(at - 1);
    else if (e.key === 'ArrowRight') replay?.go(at + 1);
    else if (e.key === 'Home') replay?.go(0);
    else if (e.key === 'End') replay?.go(all.length - 1);
    else if (e.key === ' ' && !(e.target instanceof HTMLButtonElement)) replay?.toggle();
    else if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
      const next = listed?.neighbour(e.key === 'ArrowUp' ? -1 : 1);
      if (next) pick(next.file, next.id);
    } else return;
    e.preventDefault();
  }

  $effect(() => {
    if (active) help.here = { node, status: null, cell: cls === null || !mine ? null : node?.matrix?.[cls] };
  });
</script>

<svelte:window onfocus={back} />

{#snippet folderForm()}
  <form
    class="folder"
    onsubmit={(e) => {
      e.preventDefault();
      list(typed.trim());
    }}
  >
    {#if found && found.accounts.length > 1}
      <label>Found on this computer
        <select value={found.folder} onchange={(e) => list(e.currentTarget.value)}>
          {#each found.accounts as a}<option value={a.folder}>{a.name}</option>{/each}
        </select>
      </label>
    {/if}
    <label>Folder with your hand histories
      <input type="text" bind:value={typed} placeholder="C:\Users\you\AppData\Roaming\winamax\documents\accounts\you" spellcheck="false" />
    </label>
    <div class="buttons">
      <button class="primary" disabled={loading}>{typed.trim() ? 'Open' : 'Find it'}</button>
      {#if found?.sessions.length}<button type="button" onclick={() => (asking = false)}>Cancel</button>{/if}
    </div>
  </form>
{/snippet}

<main class="review">
  <aside class="hands">
    {#if found?.sessions.length && !asking}
      <div class="head">
        <span class="muted" title={found.folder ?? ''}>{found.sessions.reduce((n, s) => n + s.hands.length, 0)} hands{#if found.accounts.some((a) => a.folder === found!.folder)}&nbsp;of {found.accounts.find((a) => a.folder === found!.folder)!.name}{/if}</span>
        <button onclick={() => ((typed = folder), (asking = true))}>Other folder</button>
      </div>
      <HandList bind:this={listed} bind:shown sessions={found.sessions} reviews={byHand} current={id} pace={TYPICAL[pace]} onPick={pick} onJudge={(where, ids) => judgeHands(where, ids)} />
      <div class="foot">
        <label>How closely
          <select bind:value={pace} onchange={() => remember(PACE, pace)}>
            <option value="quick">Quick, 10 to 50 s a hand</option>
            <option value="normal">Normal, 20 s to 2 min</option>
            <option value="thorough">Thorough, 1 to 5 min</option>
          </select>
        </label>
        {#if busy}
          <span class="muted">{blocked ? 'Another solve is running' : waiting ? `${waiting} more ${waiting === 1 ? 'hand waits' : 'hands wait'}` : 'The last one is being judged'}</span>
          <button onclick={() => stopAll()}>Stop</button>
        {:else if reviews.length}
          <span class="muted num">{byHand.size} judged, {fmtBytes(space)}</span>
          {#if space > 1e8}<button onclick={freeSpace}>Free the space</button>{/if}
        {/if}
      </div>
    {:else if found && !loading}
      <h2>{found.folder && !asking ? 'No hands there' : 'Where are your hands?'}</h2>
      <p class="muted">
        {#if asking}Paste a folder, or leave it empty to look for Winamax on this computer.
        {:else}Winamax writes every hand you play into a folder of its own. {found.folder ? 'There are no hold’em hands in this one.' : 'It was not found on this computer, so paste its path here.'}{/if}
      </p>
      {@render folderForm()}
    {:else if !problem}<p class="muted">Looking for your hands…</p>
    {:else}{@render folderForm()}{/if}
    {#if problem}<p class="problem">{problem}</p>{/if}
  </aside>

  {#if hand && now}
    <section class="play">
      <header>
        <b>{session?.name}</b>
        <span class="muted">hand {(session?.hands.findIndex((h) => h.id === id) ?? 0) + 1} of {session?.hands.length}</span>
        <span class="muted num">{hand.blinds[0]}/{hand.blinds[1]}{hand.ante ? ` ante ${hand.ante}` : ''}</span>
        <span class="muted">{new Date(hand.time * 1000).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })}</span>
      </header>
      {#key id}<Replay bind:this={replay} bind:at {hand} moments={all} {grades} />{/key}
    </section>

    <section class="judge">
      {#if decisions.length}
        <div class="decisions">
          {#each decisions as i, k}
            {@const j = said[k]}
            <button class:on={i === action} style={j?.grade ? `--c:${GRADES[j.grade].color}` : ''} onclick={() => goTo(i)}>
              <span class="muted">{STREETS[hand.actions[i].street]}</span>
              <b>{did(hand.actions[i], amount, true)}</b>
              <span class="grade">{j?.grade ? GRADES[j.grade].name : j ? 'No answer' : '…'}{#if j && j.lost > 0}&nbsp;<span class="num">−{num(j.lost)} bb</span>{/if}</span>
            </button>
          {/each}
        </div>
      {/if}

      {#if refused}<p class="problem">{refused}</p>{/if}

      {#if !decisions.length}
        <div class="center"><p class="muted">There was nothing to decide in this hand.</p></div>
      {:else if how.state === 'none' || (how.state === 'failed' && !how.count)}
        <div class="center">
          <h1>{how.state === 'none' ? 'How well did you play it?' : 'This hand was not judged'}</h1>
          {#if how.problem}<p class="problem">{how.problem}</p>{/if}
          <p class="muted">
            The solver <Term id="judging" side="left">works out this very hand</Term>: the same stacks and antes, the bet sizes that were used, and the
            cards that came. Then it tells for each of your decisions what was best, and what the others cost.
          </p>
          <button class="primary" disabled={starting} onclick={() => judgeHands(file, [id], how.state === 'failed')}>Judge this hand</button>
          <p class="faint small">It counts chips. Prizes, bounties, rake and what you know about the others are left out.</p>
        </div>
      {:else}
        {#if how.state === 'working' || how.state === 'waiting'}
          <div class="solving">
            <span>
              {#if blocked}Waiting for another solve to end. You can stop that one in Study, under Change, and let it go on later.
              {:else}{how.state === 'waiting' && !how.count ? 'Waiting for other hands' : 'Judging your hand, one street after the other'}{/if}
            </span>
            <span class="muted num">{pct(progress, 0)}</span>
            <button onclick={() => stopAll(own)}>Stop</button>
            <div class="track"><div style="width:{progress * 100}%"></div></div>
          </div>
        {/if}
        {#if judgement && cls !== null}
          {@const { advice, situation, decision, grade } = judgement}
          {#if advice && grade}
            <div class="verdict" style="--c:{GRADES[grade].color}" aria-live="polite">
              <p><b>{GRADES[grade].name}.</b> {verdict(situation, advice, decision.played, cls)}</p>
              {#each why as text}<p class="why">{text}</p>{/each}
              {#each tips as text}<p class="note">{text}</p>{/each}
            </div>
            <Choices actions={situation.actions!} freqs={advice.freqs} costs={advice.costs} best={advice.best} picked={decision.played} />
          {:else}<p class="muted">The solver has no numbers for this hand here.</p>{/if}
        {:else if action !== null && node}
          <p class="who">
            <b>{positionOf(hand, hand.actions[action].player)} {did(hand.actions[action], amount)}.</b>
            <span class="muted">This is what the solver would do in that seat with every hand.</span>
          </p>
        {:else if now.over || action === null}
          <div class="sum">
            <h2>{now.over ? 'The hand is over' : 'Cards are dealt'}</h2>
            <p>
              {#if row && now.over}You {row.net > 0.05 ? `won ${num(row.net, 1)} bb` : row.net < -0.05 ? `lost ${num(-row.net, 1)} bb` : 'broke even'}.{/if}
              {#if how.state === 'done'}
                {how.lost >= 0.05 ? `Compared with the best play, your decisions cost ${num(how.lost)} bb on average, whatever cards came.` : 'Your decisions were as good as the best ones.'}
              {/if}
            </p>
          </div>
        {/if}

        {#if node?.matrix}
          <div class="grid"><MatrixPanel {node} filter={null} focus={null} pinned={mine ? cls : null} onHover={() => {}} onPin={() => {}} /></div>
        {/if}
        <div class="buttons">
          {#if judgement && !place && how.state === 'done'}<span class="muted small">Only the results were kept of this hand. Judge it again to see the ranges.</span>{/if}
          {#if place}
            <button onclick={() => { const [solve, path] = JSON.parse(place); onStudy(solve, path, mine ? cls : null); }} title="Open this spot with everything around it">See this spot in Study</button>
          {/if}
          {#if how.state === 'done' || how.state === 'failed'}
            <button disabled={starting} onclick={() => judgeHands(file, [id], true)}>Judge it again</button>
            {#if how.state === 'failed'}<span class="muted small">{how.problem || 'Not every decision is judged.'}</span>{/if}
          {/if}
        </div>
      {/if}
    </section>
  {:else if !loading && !found?.sessions.length}
    <section class="alone center">
      <h1>Your own hands</h1>
      <p class="muted">Replay what you have played, and see which decisions were good and what the others cost.</p>
    </section>
  {/if}
</main>

<style>
  .review { flex: 1; min-height: 0; padding: 8px; display: grid; gap: 8px; grid-template-columns: 336px minmax(0, 1fr) minmax(0, 1fr); }
  .hands, .play, .judge {
    min-height: 0; display: flex; flex-direction: column; gap: 9px; padding: 10px 12px; background: var(--panel); border: 1px solid var(--border); border-radius: 6px;
  }
  .judge { overflow-y: auto; line-height: 1.45; }
  .judge p, .hands p { margin: 0; }
  .alone { grid-column: 2 / 4; }
  .head, .foot { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 6px 8px; font-size: 12px; }
  .head button, .foot button { font-size: 11.5px; padding: 2px 9px; }
  .foot label { display: flex; align-items: center; gap: 6px; color: var(--muted); }
  .foot select { padding: 2px 5px; font-size: 12px; }
  h1 { margin: 0; font-size: 18px; }
  h2 { margin: 0; font-size: 14px; }
  .folder { display: flex; flex-direction: column; gap: 9px; }
  .folder label { display: flex; flex-direction: column; gap: 4px; font-size: 12px; color: var(--muted); }
  .buttons { display: flex; flex-wrap: wrap; align-items: center; gap: 7px; }
  .buttons button { font-size: 12px; padding: 4px 11px; }

  .play header { display: flex; flex-wrap: wrap; align-items: baseline; gap: 2px 12px; font-size: 12px; }
  .play header b { font-size: 13.5px; }

  .decisions { display: flex; flex-wrap: wrap; gap: 5px; }
  .decisions button {
    flex: 1 1 84px; max-width: 190px; display: flex; flex-direction: column; gap: 1px; padding: 6px 8px; text-align: left; font-size: 12px;
    border-left: 4px solid var(--c, #4a4a55);
  }
  .decisions button.on { background: color-mix(in srgb, var(--c, #4a4a55) 20%, var(--panel-3)); border-color: var(--c, var(--teal)); }
  .decisions .muted { font-size: 11px; }
  .grade { color: var(--c, var(--faint)); font-weight: 700; font-size: 11.5px; }

  .verdict { padding: 9px 14px; border: 1px solid var(--border); border-left: 4px solid var(--c); border-radius: 6px; background: color-mix(in srgb, var(--c) 11%, var(--panel)); }
  .verdict b { color: var(--c); font-size: 14.5px; }
  .verdict .why { margin-top: 4px; font-size: 12.5px; color: #c6c6d0; }
  .note { margin-top: 4px !important; font-size: 12px; color: #d8c08a; }
  .grid { flex: 1 0 auto; height: min(62vh, 560px); }
  .center { margin: auto; max-width: 440px; padding: 20px 10px; text-align: center; display: flex; flex-direction: column; align-items: center; gap: 12px; }
  .small { font-size: 11.5px; }
  .problem { padding: 7px 10px; border: 1px solid #7a2a3a; border-radius: 6px; background: #2c1a1f; color: #ffb3bf; font-size: 12px; overflow-wrap: anywhere; }
  .solving { display: grid; grid-template-columns: minmax(0, 1fr) auto auto; align-items: center; gap: 5px 10px; font-size: 12px; }
  .solving button { font-size: 11.5px; padding: 2px 9px; }
  .track { grid-column: 1 / -1; height: 5px; border-radius: 3px; background: #16161b; overflow: hidden; }
  .track div { height: 100%; background: var(--teal); transition: width 0.9s linear; }

  @container (max-width: 1180px) {
    .review { grid-template-columns: 300px minmax(0, 1fr); grid-template-rows: none; grid-auto-rows: max-content; overflow-y: auto; }
    .hands { grid-row: 1 / 3; position: sticky; top: 0; height: calc(100vh - var(--header) - 16px); }
    .play, .judge, .alone { grid-column: 2; overflow: visible; }
  }
  @container (max-width: 760px) {
    .review { grid-template-columns: minmax(0, 1fr); }
    .hands { position: static; grid-row: auto; height: 60vh; }
    .play, .judge, .alone { grid-column: 1; }
  }
</style>
