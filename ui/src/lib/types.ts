// Shapes of the server's answers; see src/view.rs, src/config.rs and src/server/api.rs.

export type Size = string;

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
  limp: Limp;
  open: Size[];
  open_by_position?: Record<string, Size[]>;
  '3bet': Size[];
  '3bet_oop'?: Size[];
  '4bet': Size[];
  '4bet_oop'?: Size[];
  '5bet': Size[];
  allin_threshold: number;
  allin_below: number;
  max_flop_players: number;
  cold_call_raises: number;
}

export interface StreetSizes {
  bet?: Size[];
  raise?: Size[];
  donk?: Size[];
  max_raises?: number;
}

export interface PostflopConfig {
  bet: Size[];
  raise: Size[];
  donk?: Size[];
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
  target: number;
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

export interface Forecast {
  engine: string;
  nodes: number;
  decisions: [number, number, number, number];
  table_bytes: number;
  limit_bytes: number | null;
  fits: boolean;
  notes: string[];
}

export interface Checked {
  toml: string;
  title: string;
  players: string[];
  config: Config;
  forecast: Forecast;
}

export interface Example {
  name: string;
  about: string;
  title: string;
  config: Config;
  toml: string;
}

export type Kind = 'exact16' | 'exact32' | 'sampling';
export type Phase = 'queued' | 'preparing' | 'solving' | 'testing' | 'saving';

export interface JobInfo {
  task: 'new' | 'continue' | 'test';
  phase: Phase;
  note: string;
  seconds: number;
  steps: number;
  rate: number;
  time_limit: number | null;
  step_limit: number | null;
  target: number | null;
  exploitability: number | null;
  engine: Kind | null;
  nodes: number | null;
  table_bytes: number | null;
}

export interface Progress {
  seconds: number;
  steps: number;
  ev: number[];
  error: number[];
  exploitability?: number;
}

export interface Gains {
  steps: number;
  ev: number[];
  ev_error: number[];
  gain: number[];
  gain_error: number[];
}

export type Unit = 'bb' | 'prize';

export interface Entry {
  name: string;
  title: string;
  players: string[];
  street: number;
  unit: Unit;
  engine: Kind | null;
  resumable: boolean;
  steps: number;
  seconds: number;
  saved: number | null;
  size: number;
  nodes: number | null;
  exploitability: number | null;
  gains: Gains | null;
  job: JobInfo | null;
  error: string | null;
}

export interface Details extends Entry {
  config: Config | null;
  toml: string | null;
  /** Why it did not get the engine that suits it best. */
  compromise: string | null;
  history: Progress[];
  result: Progress | null;
}

export interface Status {
  version: string;
  threads: number;
  folder: string;
  jobs: { name: string; job: JobInfo }[];
}

export type ActionKind = 'fold' | 'check' | 'call' | 'bet' | 'raise' | 'allin';

export interface Offer {
  node: number;
  /** Cards on the table at that node. */
  cards: number;
  kind: ActionKind;
  label: string;
  amount: number;
  share: number | null;
}

/** A value per combo; null where it is unknown. */
export type PerCombo = (number | null)[];

export interface Choice extends Offer {
  frequency: number;
  ev: number | null;
  strategy: number[];
  hand_ev: PerCombo;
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
  bet: number;
  invested: number;
  folded: boolean;
  combos: number;
  ev: number | null;
  equity: number | null;
  reach: number[];
  hand_ev: PerCombo;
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
  probability: number;
  seats: Seat[];
  choices: Choice[];
  history: Step[];
  unit: Unit;
  ev_error: number | null;
  /** Position in the lists of made hands and draws; 255 for impossible combos. */
  made: number[];
  draws: number[];
}

export interface Runout {
  cards: string[];
  weight: number;
  frequencies: number[];
  ev: number | null;
  equity: number | null;
}

export interface Report {
  steps: number;
  rows: Runout[];
}

export interface Terms {
  combos: string[];
  classes: string[];
  combo_class: number[];
  made: string[];
  draws: string[];
}

export interface RangeAnswer {
  text: string;
  combos: number;
  weights: number[];
}

export interface EquityAnswer {
  share: number[];
  error: number[];
  combos: number[];
}

export interface IcmAnswer {
  equities: number[];
  /** Bubble factor of the player in the row when all-in against the one in the column. */
  factors: (number | null)[][];
}
