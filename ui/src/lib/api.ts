// What the pages ask for, answered by roker (`roker serve`).
//
// The pages come from another solver, which answered from one "active" solve at a time and knew every solve
// by an id made of its settings. roker has a folder of named solves and a queue. So here the active solve is
// only what this page is looking at, the id of a solve is its name, and a spot that has been solved before is
// found by comparing its settings.
// New solves are named after their settings, with a number if there is one like that already.
import type { TableSolve } from './hand';
import { cardId } from './roker/cards';
import { makeDeck, makeSpot, readNode, type Deck, type Look, type Spot } from './roker/node';
import { bigBlind, describeConfig, freeName, nameOf, seatsOf, spotKey } from './roker/settings';
import { ApiError, roker, type Checked, type Config, type Details, type Entry, type JobInfo, type Limits, type Status, type View } from './roker/wire';
import { setTerms } from './settings/cards';
import type {
  Accuracy, LibraryEntry, LibraryResponse, NodeResponse, PrecomputeJob, PrecomputeRequest, PrecomputeStatus, SolveSource, StatusResponse,
  TreeInfo,
} from './types';

export { ApiError };

/** The solve is waiting for its turn, or being set up: there is nothing to see yet. */
export class NotReady extends Error {}

/** A solve does not fit in memory. It would with fewer sizes in its settings. */
export class TooLarge extends ApiError {
  readonly config: Config;
  constructor(message: string, config: Config) {
    super(message, 422);
    this.config = config;
  }
}

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Kept in the browser, if it lets us. */
function kept<T>(key: string, fallback: T): { get: () => T; set: (x: T) => void } {
  let value = fallback;
  try {
    value = (JSON.parse(localStorage.getItem(key) ?? 'null') as T | null) ?? fallback;
  } catch {
    /* start afresh */
  }
  return {
    get: () => value,
    set: (x) => {
      value = x;
      try {
        localStorage.setItem(key, JSON.stringify(x));
      } catch {
        /* not remembered */
      }
    },
  };
}

// ---- What is known about the solves ----

const seen = new Map<string, string>(); // solves, and what they were like when they were last listed
const stateOf = (e: Entry) => `${e.saved}|${e.size}|${e.job?.task ?? ''}|${e.error ?? ''}`;

async function solves(): Promise<Entry[]> {
  const list = await roker.solves(), now = new Map(list.map((e) => [e.name, stateOf(e)]));
  for (const [name, state] of seen) if (now.get(name) !== state) forget(name);
  now.forEach((state, name) => seen.set(name, state));
  return list;
}

let deck: Promise<Deck> | null = null;

/** How roker numbers the hands. The grids of ranges need it before they can be drawn. */
export function loadTerms(): Promise<Deck> {
  deck ??= roker.terms().then((terms) => {
    setTerms(terms);
    return makeDeck(terms);
  });
  deck.catch(() => (deck = null));
  return deck;
}

const spots = new Map<string, Promise<Spot>>();
const checks = new Map<string, { decisions: number; bytes: number } | null>(); // null: on its way
let views = new Map<string, { view: View; whole: boolean }>(); // whole: with what the hands are worth
let live = ''; // the solve that is being worked on: what is known about it does not last

function forget(name: string): void {
  seen.delete(name);
  spots.delete(name);
  checks.delete(name);
  views = new Map([...views].filter(([key]) => !key.startsWith(`${name}\n`)));
}

const engineOf = (d: Entry): string => (d.engine === 'sampling' ? 'sampling' : d.engine === 'exact32' ? 'exact (32-bit)' : 'exact (16-bit)');

function groupsOf(c: Config, sampled: boolean): string {
  if (!sampled) return 'every hand on its own';
  const { flop, turn, river } = c.abstraction;
  if (c.game && c.preflop.only) return '169 hands';
  if (c.game) return `169 hands, then ${flop ?? 1024}/${turn ?? 512}/${river ?? 256} buckets`;
  const first = c.spot!.board.replace(/\s/g, '').length / 2 - 2; // 1 flop, 2 turn, 3 river
  const later = [flop, turn, river].slice(first).map((n) => n ?? 512);
  return later.length && later.some(Boolean) ? `every hand, then ${later.join('/')} buckets` : 'every hand on its own';
}

// ---- The solve these pages look at ----

const active = kept('roker-gto.solve.v1', '');
/** The solve that My hand started last: a new one takes its place. */
const started = kept('roker-gto.started.v1', '');
let source: SolveSource = 'library';
let checking = { name: '', since: 0, seconds: 0 };

/** How far a solve is on the way to whichever limit comes first, 0 to 1; null if there is no way to tell. */
function completion(job: JobInfo): number | null {
  if (job.phase === 'queued' || job.phase === 'preparing') return 0;
  const parts: number[] = [];
  if (job.time_limit) parts.push(job.seconds / job.time_limit);
  if (job.step_limit && job.engine === 'sampling') parts.push(job.steps / job.step_limit);
  // Sampled solves are only checked now and then, and say themselves when they expect to be there.
  if (job.expected_end) parts.push(job.seconds / job.expected_end);
  else if (job.target && job.exploitability && job.engine !== 'sampling') {
    // Exploitability falls roughly with the power of 1.5 of the iterations, from about 100% of the pot. This
    // turns it into something that grows evenly with time.
    const way = (percent: number) => (100 / Math.max(percent, 1e-6)) ** (1 / 1.5);
    parts.push(way(job.exploitability) / way(job.target));
  }
  return parts.length ? Math.min(Math.max(...parts, 0), 1) : null;
}

/** Milliseconds until then. A solve that goes on counts the time from its first start, so this holds for it as well. */
function timeLeft(job: JobInfo): number | null {
  const done = completion(job);
  return done && done > 0.01 && job.phase === 'solving' ? (job.seconds * 1000 * (1 - done)) / done : null;
}

/** Time that a solve is meant to take at most, in seconds; 0 for no limit. */
const timeOf = ({ solve: s }: Config, sampled: boolean): number => s.time || (sampled && !s.max_deals && !s.sampling_target ? 300 : 0);

/** Exploitability at which a solve is meant to end, in % of the pot; 0 if nobody looks at it. */
const targetOf = ({ solve: s }: Config, sampled: boolean): number => (sampled ? (s.sampling_target ?? 0) : s.target);

/** Did a solve get as far as these settings ask for? */
function satisfied(d: Entry, c: Config): boolean {
  const { max_deals, max_iterations } = c.solve, sampled = d.engine === 'sampling', time = timeOf(c, sampled), target = targetOf(c, sampled);
  if (time > 0 && d.seconds >= time - 0.5) return true;
  if (d.exploitability !== null && d.exploitability <= target) return true;
  return sampled ? max_deals > 0 && d.steps >= max_deals : d.steps >= max_iterations;
}

/** What is left to do until then. */
function missing(d: Entry, c: Config): Limits {
  const { max_deals, max_iterations } = c.solve, sampled = d.engine === 'sampling', time = timeOf(c, sampled), target = targetOf(c, sampled);
  return {
    ...(time > 0 ? { seconds: time - d.seconds } : {}),
    ...(target > 0 ? { target } : {}),
    ...(sampled ? (max_deals > 0 ? { steps: max_deals } : {}) : { steps: max_iterations }),
  };
}

function accuracyOf(d: Details): Accuracy | null {
  const none = { error: '', gain: null, margin: null, seats: [] };
  if (d.job?.task === 'test') {
    if (checking.name !== d.name) checking = { name: d.name, since: Date.now(), seconds: checkSeconds(d.players.length) };
    return { ...none, state: 'running', progress: Math.min(0.99, (Date.now() - checking.since) / 1000 / checking.seconds) };
  }
  if (d.warning) return { ...none, state: 'error', error: d.warning, progress: 0 };
  // A check of an earlier state of the solve says nothing about it now.
  if (d.engine !== 'sampling' || !d.gains || d.gains.steps !== d.steps || !d.config) return null;
  const { gain, gain_error: error } = d.gains, n = gain.length;
  const names = positionsOf(d);
  const seats = seatsOf(n, !!d.config.game).map((seat, p) => ({ seat, position: names[seat], gain: Math.max(gain[p], 0), margin: error[p] }));
  return {
    ...none, state: 'done', progress: 1, gain: gain.reduce((s, x) => s + Math.max(x, 0), 0) / n, margin: Math.hypot(...error) / n,
    seats: seats.sort((a, b) => a.seat - b.seat), pot: d.gains.pot,
  };
}

const positionsOf = (d: Details): string[] => describeConfig(d.config!).positions;
/** With more players there are more ways to do better. */
const checkSeconds = (players: number): number => 10 * players;

/** Counts the decisions of a tree, once. The answer is there the next time somebody asks. */
function measure(name: string, config: Config): { decisions: number; bytes: number } | null {
  if (!checks.has(name)) {
    checks.set(name, null);
    roker.check({ config }).then(
      ({ forecast: f }) => checks.set(name, { decisions: f.decisions.reduce((s, x) => s + x, 0), bytes: f.table_bytes }),
      () => {},
    );
  }
  return checks.get(name) ?? null;
}

function treeOf(d: Details): TreeInfo | null {
  if (!d.nodes || !d.engine) return null;
  return {
    nodes: d.nodes, decisionNodes: measure(d.name, d.config!)?.decisions ?? null, players: d.players.length, positions: positionsOf(d),
    algorithm: engineOf(d), abstraction: groupsOf(d.config!, d.engine === 'sampling'),
  };
}

const IDLE: StatusResponse = {
  state: 'idle', iteration: 0, progress: 0, etaMs: null, elapsedMs: 0, itersPerSec: 0, memoryMB: null, threads: 0, note: '', error: '', tree: null,
  config: null, unit: 'bb',
};

function noteOf(d: Details, server: Status): string {
  const { job } = d;
  if (!job) return '';
  const before = server.jobs.findIndex((j) => j.name === d.name);
  if (before > 0) return `Waiting for ${before === 1 ? 'another solve' : `${before} other solves`} to end`;
  if (job.note) return job.note[0].toUpperCase() + job.note.slice(1);
  return { queued: 'Waiting', preparing: 'Setting up', solving: '', testing: '', saving: 'Saving' }[job.phase];
}

/** Half the exploitability of a sampled solve takes about four times as long. */
function expectedEnd(d: Details, sampled: boolean): number | null {
  const target = targetOf(d.config!, sampled);
  return sampled && target && d.exploitability ? d.seconds * Math.max(d.exploitability / target, 1) ** 2 : null;
}

/** A solve that nobody works on, as if somebody did: with the limits of its settings. */
function asJob(d: Details): JobInfo {
  const { max_deals, max_iterations } = d.config!.solve, sampled = d.engine === 'sampling';
  return {
    task: 'continue', phase: 'solving', note: '', seconds: d.seconds, steps: d.steps, rate: 0, engine: d.engine, exploitability: d.exploitability,
    time_limit: timeOf(d.config!, sampled) || null, step_limit: (sampled ? max_deals : max_iterations) || null, target: targetOf(d.config!, sampled) || null,
    expected_end: expectedEnd(d, sampled), nodes: d.nodes, table_bytes: null,
  };
}

async function readStatus(): Promise<StatusResponse> {
  const server = await roker.status();
  live = server.jobs[0]?.name ?? '';
  // The first visit starts with what the solver is doing, unless it judges a hand: that has a page of its own.
  if (!active.get() && live && !server.jobs[0].played) active.set(live);
  const name = active.get();
  if (!name) return { ...IDLE, threads: server.threads };
  let d: Details;
  try {
    d = await roker.details(name);
  } catch (e) {
    if (!(e instanceof ApiError) || e.status !== 404) throw e;
    // Deleted or renamed, or stopped before there was anything to save.
    if (active.get() === name) active.set('');
    forget(name);
    return { ...IDLE, threads: server.threads };
  }
  const base = { ...IDLE, threads: d.config?.solve.threads || server.threads, spotId: name, label: name };
  if (!d.config) return { ...base, state: 'error', error: d.error ?? 'This solve cannot be read' };
  const { job } = d, solving = !!job && job.task !== 'test';
  const config = describeConfig(d.config), done = satisfied(d, d.config);
  return {
    ...base,
    state: d.error && !job ? 'error' : solving ? 'running' : done ? 'done' : 'stopped',
    error: job ? '' : (d.error ?? ''),
    iteration: d.steps,
    // One that was stopped shows how far it had got.
    progress: solving ? (completion(job) ?? 0) : done ? 1 : (completion(asJob(d)) ?? 0),
    etaMs: solving ? timeLeft(job) : null,
    elapsedMs: d.seconds * 1000,
    itersPerSec: solving ? job.rate : d.seconds > 0 ? d.steps / d.seconds : 0,
    memoryMB: (job?.table_bytes ?? checks.get(name)?.bytes ?? 0) / 2 ** 20 || null,
    exploitability: d.exploitability,
    target: (job ? job.target : targetOf(d.config, d.engine === 'sampling')) || null,
    accuracy: accuracyOf(d),
    note: noteOf(d, server),
    tree: treeOf(d),
    config,
    unit: d.unit,
    source: solving && job.task === 'continue' ? 'resumed' : source,
    savedIterations: d.saved === null ? 0 : solving ? (d.result?.steps ?? 0) : d.steps,
  };
}

// ---- Starting solves ----

type Plan =
  | { kind: 'saved' | 'running'; name: string }
  | { kind: 'continue'; name: string; from: number; limits: Limits }
  | { kind: 'new'; name: string; config: Config };

const gb = (x: number) => `${(x / 2 ** 30).toFixed(1)} GB`;

/** Refuses what does not fit in memory. */
function checkSize({ forecast: f }: Checked): void {
  if (!f.fits)
    throw new ApiError(
      `This solve needs ${gb(f.table_bytes)} of memory, and ${gb(f.limit_bytes ?? 0)} are free. Use fewer sizes, fewer raises or fewer players on the flop`, 422);
}

/** What there is to do for a spot: nothing if it is solved, or the rest. `taken`: names that must not be used. */
function plan(config: Config, all: Entry[], taken: Set<string>, force = false): Plan {
  if (!force) {
    const key = spotKey(config), { engine } = config.solve;
    const same = all.filter((d) => d.config && !(d.error && !d.job) && spotKey(d.config) === key)
      .filter((d) => engine === 'auto' || !d.engine || (d.engine === 'sampling') === (engine === 'sampling'))
      .sort((a, b) => b.steps - a.steps);
    const busy = same.find((d) => d.job && d.job.task !== 'test');
    if (busy) return { kind: 'running', name: busy.name };
    for (const d of same) {
      if (satisfied(d, config)) return { kind: 'saved', name: d.name };
      if (d.resumable && !d.job) return { kind: 'continue', name: d.name, from: d.steps, limits: missing(d, config) };
    }
  }
  const name = freeName(nameOf(config), taken);
  taken.add(name);
  return { kind: 'new', name, config };
}

async function carryOut(p: Plan, compact = false): Promise<void> {
  if (p.kind === 'new') await roker.start(p.name, p.config, compact);
  if (p.kind === 'continue') await roker.goOn(p.name, p.limits);
}

/** The pages look at this solve from now on. */
function lookOn(p: Plan): void {
  forget(p.name);
  active.set(p.name);
  source = ({ saved: 'cache', running: 'new', continue: 'resumed', new: 'new' } as const)[p.kind];
}

const namesOf = (all: Entry[]) => new Set(all.map((d) => d.name));

async function stopJob(name: string): Promise<void> {
  try {
    await roker.stop(name);
  } catch (e) {
    if (!(e instanceof ApiError) || e.status !== 409) throw e; // it has just ended
  }
}

// ---- One spot of a solve, on its own ----

/** What there is of a spot. */
export interface SpotState {
  stored: boolean; // it is solved, or being solved
  problem: string; // why it cannot be
  config: Config | null; // null: there is a problem
}

/**
 * The street of a decision as a solve of its own, with the ranges that the players have at its start. Or a
 * `flop` to go on with, at the end of a solve that stops before it.
 */
async function spotConfig(solve: string, node: NodeResponse, flop: string[]): Promise<Config> {
  // The order of the cards makes no other spot.
  const board = [...node.board, ...[...flop].sort((a, b) => cardId(b) - cardId(a))];
  const { config } = await roker.spot(solve, node.at, board), players = config.spot!.stacks.length;
  // There is nothing about this flop yet, so a rough answer is worth having. The limits were for the preflop solve.
  if (players > 2 && flop.length) return { ...config, solve: { ...config.solve, engine: 'sampling', time: 0, max_deals: 0, sampling_target: 0 } };
  if (players > 2) throw new ApiError(`Only spots between two players can be solved exactly, and ${players} are in at the start of this street`, 422);
  // The limit of time was for random deals. The exact engine knows when it has reached its target.
  return { ...config, solve: { ...config.solve, engine: 'exact', time: 0 } };
}

/** The way to a decision from the start of its street, which is where its spot starts. */
function pathInSpot(node: NodeResponse, { postflop: p }: Config): string[] {
  // A spot does not know who bet last on the street before. Sizes of their own for betting into that player do
  // not exist in it, so the actions can be others.
  if ([p, p.flop, p.turn, p.river, p.multiway].some((s) => s.donk)) return [];
  const dealt = node.history.findLast((h) => h.kind === 'card');
  return node.path.slice(dealt ? dealt.pathIndex + 1 : 0);
}

// ---- Batches ----

interface BatchJob {
  id: number;
  label: string;
  name: string;
  state: PrecomputeJob['state'];
  startIteration: number;
  iteration: number;
  elapsedMs: number;
  error: string;
}
/** What was put into the queue here. roker only keeps what is waiting. */
const batch = kept<BatchJob[]>('roker-gto.batch.v1', []);
/** Adds something that has been put into the queue, unless it is in there already. */
function list(job: Pick<BatchJob, 'label' | 'name'> & Partial<BatchJob>): void {
  if (batch.get().some((j) => j.name === job.name && waiting(j))) return;
  const id = Math.max(0, ...batch.get().map((j) => j.id)) + 1;
  batch.set([...batch.get().filter((j) => j.name !== job.name), { id, state: 'queued', startIteration: 0, iteration: 0, elapsedMs: 0, error: '', ...job }]);
}
const waiting = (j: BatchJob) => j.state === 'queued' || j.state === 'running';

async function batchStatus(): Promise<PrecomputeStatus> {
  const { jobs: queue } = await roker.status();
  let current: PrecomputeJob | null = null;
  const jobs = await Promise.all(
    batch.get().map(async (j): Promise<BatchJob> => {
      if (!waiting(j)) return j;
      const at = queue.findIndex((q) => q.name === j.name);
      if (at > 0) return { ...j, state: 'queued' };
      if (at === 0) {
        const { job } = queue[0];
        const now = { ...j, state: 'running' as const, iteration: job.steps, elapsedMs: job.seconds * 1000 };
        current = { ...now, spotId: j.name, itersPerSec: job.rate, etaMs: timeLeft(job), progress: completion(job) ?? 0 };
        return now;
      }
      try {
        const d = await roker.details(j.name);
        const done = { iteration: d.steps, elapsedMs: d.seconds * 1000 };
        if (d.job) return j; // it has come back in the meantime
        const trouble = d.error ?? d.warning;
        return trouble ? { ...j, ...done, state: 'failed', error: trouble } : { ...j, ...done, state: 'done' };
      } catch (e) {
        if (e instanceof ApiError && e.status === 404) return { ...j, state: 'cancelled' };
        throw e;
      }
    }),
  );
  // Something may have been added or cancelled while this was asked for.
  batch.set(batch.get().map((j) => (waiting(j) ? (jobs.find((x) => x.id === j.id) ?? j) : j)));
  const all = batch.get(), count = (...states: string[]) => all.filter((j) => states.includes(j.state)).length;
  return {
    state: current ? 'running' : count('queued', 'running') ? 'waiting' : 'idle',
    current, queued: count('queued'), completed: count('done', 'cached'), failed: count('failed'), cancelled: count('cancelled'),
    others: queue.filter((q) => !all.some((j) => j.name === q.name && waiting(j))).length,
    jobs: all.map((j) => ({ ...j, spotId: j.name })),
  };
}

// ---- Points of a solve ----

/** How long hand values are estimated where the solve does not know them, in ms (sampled solves). */
const EFFORT = 400;

async function spotOf(name: string): Promise<Spot> {
  const d = await roker.details(name);
  if (!d.config) throw new ApiError(d.error ?? 'This solve cannot be read', 422);
  if (!d.engine) throw new NotReady('This solve is being set up.');
  const [root, perBb] = await Promise.all([
    d.config.spot ? roker.view(name, 0, [d.config.spot.board.replace(/\s/g, '')], null) : null,
    d.unit === 'prize' ? prizePerBb(d.config) : null,
  ]);
  return makeSpot(d.config, d.engine === 'sampling', root, perBb);
}

/** What a big blind is worth in prize money, on average over the players at the table. */
async function prizePerBb(c: Config): Promise<number> {
  const { payouts, others, field } = c.icm!, stacks = (c.game ?? c.spot!).stacks;
  const elsewhere = [...others, ...field.flatMap(([count, stack]) => Array<number>(count).fill(stack))];
  const { equities } = await roker.icm({ payouts, stacks, others: elsewhere });
  const sum = (xs: number[]) => xs.reduce((s, x) => s + x, 0);
  return (sum(equities) / sum(stacks)) * bigBlind(c);
}

/** Remembers what it is told, unless it goes wrong. */
function once<T>(map: Map<string, Promise<T>>, key: string, ask: () => Promise<T>): Promise<T> {
  const old = map.get(key);
  if (old) return old;
  const answer = ask();
  map.set(key, answer);
  answer.catch(() => map.get(key) === answer && map.delete(key));
  return answer;
}

function lookAt(name: string, signal?: AbortSignal): Look {
  return async (node, board, values) => {
    const key = `${name}\n${node}\n${board.join('')}`, known = views, old = known.get(key);
    // More than was asked for does no harm.
    if (old && (old.whole || !values)) return old.view;
    const view = await roker.view(name, node, board, values ? EFFORT : null, signal);
    // A solve that is being worked on changes all the time.
    if (name !== live && (values || !known.has(key))) {
      if (known.size > 200) known.delete(known.keys().next().value!);
      known.set(key, { view, whole: values });
    }
    return view;
  };
}

export interface Question {
  hand?: string;
  seat?: number | null;
  values?: boolean;
  signal?: AbortSignal; // nobody waits for the answer any more
}

export const api = {
  /** A solve is made anew under the same name: nothing that is known about it holds any more. */
  forget,
  /** Starts a new solve. `queued`: it has to wait for others. */
  start: async (config: Config, compact: boolean): Promise<{ name: string; queued: boolean }> => {
    const [saved, { jobs }] = await Promise.all([roker.solves(), roker.status()]);
    const name = freeName(nameOf(config), new Set(saved.map((e) => e.name)));
    await roker.start(name, config, compact);
    list({ label: name, name });
    if (jobs.length) return { name, queued: true };
    active.set(name);
    source = 'new';
    return { name, queued: false };
  },
  /** Solves a table, or opens the saved solve of it. One that was started here before and is still running makes way. */
  solveTable: async ({ config: draft, maxNodes }: TableSolve): Promise<string> => {
    const checked = await roker.check({ config: draft });
    if (maxNodes && checked.forecast.nodes > maxNodes) throw new ApiError(`This tree has more than ${maxNodes} nodes`, 422);
    checkSize(checked);
    const all = await solves(), todo = plan(checked.config, all, namesOf(all));
    const before = started.get();
    if (before && before !== todo.name && (todo.kind === 'new' || todo.kind === 'continue')) {
      const { jobs } = await roker.status();
      if (jobs.some((j) => j.name === before)) await stopJob(before);
    }
    await carryOut(todo);
    if (todo.kind !== 'saved') started.set(todo.name);
    lookOn(todo);
    return todo.name;
  },
  /** Can the spot of a decision be solved exactly, or a `flop` that a solve has stopped before, and is it already? */
  spot: async (solve: string, node: NodeResponse, flop: string[] = []): Promise<SpotState> => {
    try {
      const [config, all] = await Promise.all([spotConfig(solve, node, flop), solves()]);
      return { stored: ['saved', 'running'].includes(plan(config, all, namesOf(all)).kind), problem: '', config };
    } catch (e) {
      if (e instanceof ApiError && e.status === 422) return { stored: false, problem: e.message, config: null };
      throw e;
    }
  },
  /**
   * Solves the spot of a decision exactly, or opens the solve of it that there is. `path` leads to the same
   * decision there. With a `flop` it goes on from the end of a solve that stops before it: exactly between two
   * players, or else with random deals. `queued`: it has to wait for others, and the pages stay where they are.
   */
  solveSpot: async (solve: string, node: NodeResponse, flop: string[] = []): Promise<{ name: string; path: string[]; queued: boolean }> => {
    const [config, all] = await Promise.all([spotConfig(solve, node, flop), solves()]), exact = config.solve.engine === 'exact';
    const todo = plan(config, all, namesOf(all)), { name } = todo;
    if (todo.kind === 'new' || todo.kind === 'continue') {
      const { forecast: f } = await roker.check({ config });
      if (!f.fits)
        throw new TooLarge(`Solving this ${flop.length ? 'flop' : 'spot'}${exact ? ' exactly' : ''} with ${flop.length ? 'these' : 'the same'} bet sizes needs ${gb(f.table_bytes)} of memory, and ${gb(f.limit_bytes ?? 0)} are free.`, config);
      // The tables of an exact solve take gigabytes, and nobody goes on with one that has reached its target.
      await carryOut(todo, exact);
      list({ label: name, name });
    }
    const queued = (await roker.status()).jobs.findIndex((j) => j.name === name) > 0;
    if (!queued) lookOn(todo);
    return { name, path: flop.length ? [] : pathInSpot(node, config), queued };
  },
  /** Goes on with a saved solve. */
  goOn: async (name: string, limits: Limits): Promise<void> => {
    await roker.goOn(name, limits);
    list({ label: name, name });
    forget(name);
    active.set(name);
    source = 'resumed';
  },
  /** Measures how far a finished sampled solve is from equilibrium. The status has the result; stop() ends it early. */
  accuracy: async (solve: string): Promise<void> => {
    const { players } = await roker.details(solve);
    checking = { name: solve, since: Date.now(), seconds: checkSeconds(players.length) };
    await roker.test(solve, checking.seconds);
  },
  /** Ends the work on the active solve, and waits until it is saved. */
  stop: async (): Promise<void> => {
    const name = active.get();
    await stopJob(name);
    for (let i = 0; i < 150 && (await roker.status()).jobs.some((j) => j.name === name); ++i) await pause(100);
  },
  status: readStatus,
  /**
   * A point of a solve. `hand` ("AhKd") also asks about one exact hand: of the player to act, or of `seat`.
   * Without `values` it is there at once, but if it is `pending`, what the hands are worth is missing.
   */
  node: async (solve: string, path: string[], { hand = '', seat = null, values = true, signal }: Question = {}): Promise<NodeResponse> => {
    try {
      const [cards, spot] = await Promise.all([loadTerms(), once(spots, solve, () => spotOf(solve))]);
      return await readNode(spot, cards, path, lookAt(solve, signal), values, hand, seat);
    } catch (e) {
      if (e instanceof ApiError && e.status === 409) throw new NotReady('This solve is waiting for its turn, or being set up.');
      throw e;
    }
  },

  // Saved solves, the newest first
  library: async (): Promise<LibraryResponse> => {
    const [all, { folder }] = await Promise.all([solves(), roker.status()]);
    const found = all.filter((d) => d.saved !== null || d.error).map((d): LibraryEntry => {
      const base = { id: d.name, label: d.name, iterations: d.steps, updatedAt: d.saved ?? 0, elapsedMs: d.seconds * 1000, nodes: d.nodes ?? 0, fileBytes: d.size };
      const engine = { exact: d.engine !== null && d.engine !== 'sampling', resumable: d.resumable, busy: !!d.job };
      const error = d.error ?? undefined;
      if (!d.config) return { ...base, ...engine, algorithm: '', abstraction: '', config: null, settings: null, players: 0, stacks: [], board: '', error };
      const config = describeConfig(d.config);
      return {
        ...base, ...engine, algorithm: d.engine ? engineOf(d) : '', abstraction: groupsOf(d.config, d.engine === 'sampling'), config,
        settings: d.config, players: config.players, stacks: config.stacks, board: config.board, error,
      };
    });
    return { dataDir: folder, solves: found.sort((a, b) => b.updatedAt - a.updatedAt) };
  },
  libraryLoad: async (id: string): Promise<void> => {
    const { error, job } = await roker.details(id);
    if (error && !job) throw new ApiError(error, 422);
    active.set(id);
    source = 'library';
  },
  libraryDelete: async (id: string): Promise<void> => {
    await roker.delete(id);
    forget(id);
    if (active.get() === id) active.set('');
  },

  // Batches: they go to the end of roker's queue
  precompute: async (req: PrecomputeRequest): Promise<{ count: number; status: PrecomputeStatus }> => {
    const all = await solves(), taken = namesOf(all);
    // All of them are looked at first: a mistake in one starts none.
    const plans: Plan[] = [];
    for (const { config, label, force } of req.jobs) {
      try {
        const checked = await roker.check({ config });
        checkSize(checked);
        plans.push(plan(checked.config, all, taken, force));
      } catch (e) {
        throw e instanceof ApiError ? new ApiError(`${label}: ${e.message}`, e.status) : e;
      }
    }
    for (const p of plans) {
      await carryOut(p);
      const done = p.kind === 'saved' ? all.find((d) => d.name === p.name) : undefined;
      const from = p.kind === 'continue' ? p.from : 0;
      list({ label: p.name, name: p.name, state: done ? 'cached' : 'queued', startIteration: from, iteration: done?.steps ?? from, elapsedMs: (done?.seconds ?? 0) * 1000 });
    }
    return { count: plans.length, status: await batchStatus() };
  },
  precomputeStatus: batchStatus,
  precomputeControl: async (action: 'cancel' | 'clear'): Promise<PrecomputeStatus> => {
    if (action === 'clear') batch.set(batch.get().filter(waiting));
    else {
      const { jobs: queue } = await roker.status();
      // The last ones first, so that none of them starts in between.
      for (const { name } of [...queue].reverse()) {
        if (!batch.get().some((j) => waiting(j) && j.name === name)) continue;
        await stopJob(name);
        batch.set(batch.get().map((j) => (waiting(j) && j.name === name ? { ...j, state: 'cancelled' } : j)));
      }
    }
    return batchStatus();
  },
};
