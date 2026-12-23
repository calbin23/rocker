// Questions to `roker serve`, and the shapes of its answers: see src/server/api.rs, src/view.rs and
// src/config.rs. Only what this interface uses is listed. Players are numbered as roker does it: in
// the order of acting before the flop in a [game], and from the flop on in a [spot].

export interface GameConfig {
  stacks: number[];
  blinds: [number, number];
  ante: number;
  bb_ante: number;
}

export interface SpotConfig {
  board: string;
  pot: number;
  stacks: number[];
  ranges: string[];
  names?: string[];
  big_blind: number;
}

export interface IcmConfig {
  payouts: number[];
  others: number[];
  field: [number, number][];
  bounties?: number[];
}

export interface RakeConfig {
  percent: number;
  /** Left out if there is no limit. */
  cap?: number;
  no_flop_no_drop: boolean;
}

export type Limp = 'none' | 'sb' | 'all';

export interface PreflopConfig {
  /** The hand ends with the betting before the flop. */
  only?: boolean;
  limp: Limp;
  open: string[];
  open_by_position?: Record<string, string[]>;
  '3bet': string[];
  '3bet_oop'?: string[];
  '4bet': string[];
  '4bet_oop'?: string[];
  '5bet': string[];
  allin_threshold: number;
  allin_below: number;
  max_flop_players: number;
  cold_call_raises: number;
}

export interface StreetSizes {
  bet?: string[];
  raise?: string[];
  donk?: string[];
  max_raises?: number;
}

export interface PostflopConfig {
  bet: string[];
  raise: string[];
  donk?: string[];
  max_raises: number;
  allin_threshold: number;
  allin_spr: number;
  flop: StreetSizes;
  turn: StreetSizes;
  river: StreetSizes;
  multiway: StreetSizes;
}

export type Engine = 'auto' | 'exact' | 'sampling';

export interface SolveConfig {
  engine: Engine;
  target: number; // % of the pot, for the exact engine
  sampling_target: number; // the same for the sampling engine; 0: do not look
  max_iterations: number;
  max_deals: number;
  time: number;
  threads: number;
  compress?: boolean;
  checkpoint: number;
  max_memory: number;
  seed: number;
}

export interface Config {
  game?: GameConfig;
  spot?: SpotConfig;
  icm?: IcmConfig;
  rake?: RakeConfig;
  preflop: PreflopConfig;
  postflop: PostflopConfig;
  abstraction: { flop?: number; turn?: number; river?: number };
  solve: SolveConfig;
}

/** What has to be sent: roker fills in the rest. */
export type Draft = { [K in keyof Config]?: Partial<Config[K]> };

export interface Checked {
  config: Config; // complete
  toml: string;
  title: string;
  players: string[];
  forecast: {
    engine: string;
    notes: string[]; // why it is this engine
    nodes: number;
    decisions: [number, number, number, number];
    table_bytes: number;
    limit_bytes: number | null;
    fits: boolean;
  };
}

export interface Example {
  name: string;
  about: string;
  config: Config;
}

/** What values are in: big blinds, or the money of the prizes. */
export type Unit = 'bb' | 'prize';

export type Kind = 'exact16' | 'exact32' | 'sampling';

export interface JobInfo {
  task: 'new' | 'continue' | 'test';
  phase: 'queued' | 'preparing' | 'solving' | 'testing' | 'saving';
  note: string;
  seconds: number;
  steps: number;
  rate: number;
  time_limit: number | null;
  step_limit: number | null;
  target: number | null; // % of the pot
  exploitability: number | null;
  expected_end: number | null; // seconds at which a sampled solve will probably reach its target
  engine: Kind | null;
  nodes: number | null;
  table_bytes: number | null;
}

export interface Gains {
  steps: number;
  gain: number[];
  gain_error: number[];
  pot?: number; // what it is worth at the start, in the unit of the gains
}

export interface Entry {
  name: string;
  title: string;
  players: string[];
  unit: Unit;
  engine: Kind | null;
  resumable: boolean;
  steps: number;
  seconds: number;
  saved: number | null; // unix seconds; null while there is no file
  size: number;
  nodes: number | null;
  exploitability: number | null; // % of the pot
  gains: Gains | null;
  job: JobInfo | null;
  error: string | null;
  warning: string | null; // why it could not be checked or go on; what is saved is as good as before
  config: Config | null; // null: the file cannot be read
}

export interface Details extends Entry {
  result: { steps: number } | null; // measured when the solve last stopped
}

export interface Status {
  threads: number;
  folder: string;
  jobs: { name: string; job: JobInfo }[]; // the first one is being worked on
}

export type ActionKind = 'fold' | 'check' | 'call' | 'bet' | 'raise' | 'allin';

export interface Offer {
  node: number;
  cards: number; // on the table at that node: there may be some to deal first
  kind: ActionKind;
  label: string; // "raise 7.5bb (60%)": the total bet of the street, except for a call
  amount: number; // chips it adds
}

/** A value per combo; null where it is unknown. */
export type PerCombo = (number | null)[];

export interface Choice extends Offer {
  frequency: number;
  ev: number | null;
  strategy: number[];
  hand_ev: PerCombo; // empty if it was not asked for
}

export interface Step {
  node: number;
  player: number;
  street: number;
  pot: number;
  stack: number;
  options: Offer[];
  chosen: number;
}

export interface Seat {
  name: string;
  stack: number;
  bet: number; // on this street
  invested: number; // in the whole hand, antes included
  folded: boolean;
  combos: number;
  ev: number | null; // from here on: folding is worth 0. With prizes, what the hand changes in them
  equity: number | null;
  reach: number[]; // empty once folded
  hand_ev: PerCombo; // these two are empty if they were not asked for
  hand_equity: PerCombo;
}

export interface View {
  steps: number;
  node: number;
  kind: 'decision' | 'folded' | 'showdown';
  street: number;
  board: string[];
  pot: number;
  player: number | null;
  to_call: number;
  seats: Seat[];
  choices: Choice[];
  history: Step[];
  ahead: Step[]; // if everybody checks, or folds to a bet
  ev_error: number | null; // typical standard error of hand_ev, if it was estimated
}

export interface Terms {
  combos: string[];
  classes: string[];
  combo_class: number[];
}

export interface EquityAnswer {
  share: number[];
  error: number[]; // 0: everything was counted
}

export interface IcmAnswer {
  equities: number[];
  /** Bubble factor of the player in the row when all-in against the one in the column. */
  factors: (number | null)[][];
}

export interface RangeAnswer {
  text: string;
  weights: number[];
}

/** The server refused a request. */
export class ApiError extends Error {
  readonly status: number; // 404 nothing there, 409 something is in the way, 422 a mistake in the request
  constructor(message: string, status: number) {
    super(message[0].toUpperCase() + message.slice(1));
    this.status = status;
  }
}

const UNREACHABLE = 'Cannot reach the solver. Is "roker serve" still running?';

async function request<T>(method: 'GET' | 'POST' | 'DELETE', path: string, body?: unknown, signal?: AbortSignal): Promise<T> {
  let res: Response;
  try {
    res = await fetch(`/api${path}`, {
      method,
      headers: body === undefined ? {} : { 'Content-Type': 'application/json' },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal,
    });
  } catch (e) {
    if (signal?.aborted) throw e;
    throw new Error(UNREACHABLE);
  }
  const data = (await res.json().catch(() => null)) as (T & { error?: string }) | null;
  // The answer may have been on its way when nobody wanted it any more.
  signal?.throwIfAborted();
  if (res.ok) return data as T;
  // The development server answers for a solver that is not running.
  if (!data?.error && res.status >= 500) throw new Error(UNREACHABLE);
  throw new ApiError(data?.error || `HTTP ${res.status}`, res.status);
}

/** How far a stored solve goes on: for more seconds, to a target in % of the pot, or to a number of steps in all. */
export interface Limits {
  seconds?: number;
  target?: number;
  steps?: number;
}

const solve = (name: string, rest = '') => `/solves/${encodeURIComponent(name)}${rest}`;

/** What went wrong, in words. */
export const reason = (e: unknown): string => (e instanceof Error ? e.message : String(e));

export const aborted = (e: unknown): boolean => e instanceof DOMException && e.name === 'AbortError';

export const roker = {
  status: () => request<Status>('GET', '/status'),
  terms: () => request<Terms>('GET', '/terms'),
  examples: () => request<Example[]>('GET', '/examples'),
  check: (draft: { config: Draft | Config } | { toml: string }, signal?: AbortSignal) => request<Checked>('POST', '/check', draft, signal),
  rangeFromText: (text: string, signal?: AbortSignal) => request<RangeAnswer>('POST', '/range', { text }, signal),
  rangeFromWeights: (weights: number[]) => request<RangeAnswer>('POST', '/range', { weights }),
  equity: (ranges: string[], board: string, signal?: AbortSignal) => request<EquityAnswer>('POST', '/equity', { ranges, board }, signal),
  icm: (body: { payouts: number[]; stacks: number[]; others: number[] }, signal?: AbortSignal) => request<IcmAnswer>('POST', '/icm', body, signal),
  solves: () => request<Entry[]>('GET', '/solves'),
  details: (name: string) => request<Details>('GET', solve(name)),
  /** `compact`: only the strategies are kept at the end. */
  start: (name: string, config: Config, compact = false) => request<null>('POST', '/solves', { name, config, compact }),
  goOn: (name: string, limits: Limits) => request<null>('POST', solve(name, '/continue'), limits),
  test: (name: string, seconds: number) => request<null>('POST', solve(name, '/test'), { seconds }),
  stop: (name: string) => request<null>('POST', solve(name, '/stop'), {}),
  delete: (name: string) => request<null>('DELETE', solve(name)),
  /**
   * The street of a decision as a spot of its own, with the ranges that the players have at its start. Where a
   * solve ends before the flop, `board` is the one to go on with.
   */
  spot: (name: string, node: number, board: string[]) => request<{ config: Config }>('GET', solve(name, `/spot?node=${node}&board=${board.join('')}`)),
  /** `effort`: milliseconds for estimating what hands are worth, where the solve does not know it. null: only the strategy, which is there at once. */
  view: (name: string, node: number, board: string[], effort: number | null, signal?: AbortSignal) =>
    request<View>('GET', solve(name, `/view?node=${node}&board=${board.join('')}&${effort === null ? 'brief=true' : `effort=${effort}`}`), undefined, signal),
};
