// What the pages work with. roker's own answers look different: src/lib/roker translates.

import type { Config, Unit } from './roker/wire';

export type { Unit };

export type ActionColor = 'fold' | 'check' | 'call' | 'bet-s' | 'bet-m' | 'bet-l' | 'allin';
export type SolveState = 'idle' | 'running' | 'done' | 'stopped' | 'error';
/** Who may enter a preflop pot by calling the big blind: nobody, only the small blind, or everyone. */
export type AllowLimp = false | 'sb' | true;
/** What the ante field holds: the whole table's ante, or what each player posts. */
export type AnteMode = 'total' | 'player';
/** What blinds and antes are typed in. Stacks, pots and everything on screen are in bb. */
export type BlindUnit = 'bb' | 'chips';

export interface NodeAction {
  index: number;
  type: 'fold' | 'check' | 'call' | 'bet' | 'raise' | 'allin';
  label: string;
  amount: number;
  added: number;
  color: ActionColor;
}

export interface HistoryAction {
  kind: 'action';
  pathIndex: number;
  seat: number;
  position: string;
  street: number;
  label: string;
  type: NodeAction['type'];
  color: ActionColor;
  chosen: number; // index of the action taken
  stack: number; // seat's stack when it acted
  actions: ActionRef[]; // every option that was available at this decision
}

export interface ActionRef {
  label: string;
  color: ActionColor;
}

export interface HistoryCard {
  kind: 'card';
  pathIndex: number;
  street: number;
  card: string; // first dealt card
  cards: string[]; // every card dealt at this chance node (3 on the flop)
}

export interface Payoff {
  seat: number;
  position: string;
  contributed: number;
  won: number; // expected chips won from the pot
  net: number; // won - contributed
  folded: boolean;
  equity?: number | null;
  hands?: { category: string; pct: number }[]; // showdown made-hand mix
}

export type HistoryEntry = HistoryAction | HistoryCard;

/** A player still to act on this street, and their options if everybody before them checks, or folds to a bet. */
export interface UpcomingPlayer {
  seat: number;
  position: string;
  stack: number;
  path: string[]; // to their turn
  actions: ActionRef[]; // none for the big blind if everybody folds to it
}

/** Spot-bar hover preview: another decision (hovering a position's name). */
export interface Preview {
  path: string[];
}

export interface PlayerInfo {
  seat: number;
  position: string;
  stack: number;
  committed: number;
  contributed: number;
  folded: boolean;
  allin: boolean;
  isActor: boolean;
  reach: number; // share of the starting range that gets here: how often this player plays like this
  rangeCombos: number;
  equity: number | null; // range-vs-range equity (live seats only)
  ev?: number; // unless it is unknown
  eqr?: number;
}

/** A table to draw: a point of a solve, or a moment of a hand that was played. */
export interface TableTop {
  players: (Pick<PlayerInfo, 'seat' | 'position' | 'stack' | 'committed' | 'folded' | 'allin' | 'isActor'> & {
    name?: string;
    cards?: string[] | null; // open on the table
    won?: string; // what the player gets in the end
  })[];
  pot: number;
  board: string[];
  dealer: number;
  actor?: number;
  places?: number; // seats at the table, if some are empty
}

export interface MatrixCell {
  hand: string;
  weight: number;
  freqs?: number[];
  evs?: number[];
  ev?: number;
  equity?: number; // share of the pot without any more betting
}

export interface ComboInfo {
  combo: string;
  cls: number;
  weight: number;
  freqs: number[];
  evs: number[] | null;
  ev: number | null;
}

/** One exact hand at a node. */
export interface HandInfo {
  combo: string;
  cls: number;
  seat: number; // who holds it
  weight: number; // how much of it that player's range still has here
  equity: number | null; // against the ranges of the others; null once folded
  freqs: number[] | null; // null: another player is to act, or the hand is not in the starting range
  evs: number[] | null;
  ev: number | null;
  net?: number; // at a showdown: what it wins on average
}

export interface NodeResponse {
  type: 'decision' | 'chance' | 'terminal';
  path: string[];
  at: number; // roker's number of this point; where cards are to be dealt, of the decision before
  history: HistoryEntry[];
  street: number;
  streetName: string;
  pot: number;
  board: string[];
  players: PlayerInfo[];
  ranges: number[][]; // per seat, 169 class weights at this node; all 0 for those who have folded
  dealer: number;
  iteration: number;
  sampled: boolean; // the solve deals random hands, so it has seen rare lines only a few times
  unit: Unit; // of all EVs. Pots, stacks and bets are in bb in any case
  perBb: number; // roughly what one bb is worth in that unit: 1, or the prize money behind it
  evError: number; // typical standard error of the EVs of single hands; 0 if they are exact
  // decision
  actor?: number;
  actorPosition?: string;
  toCall?: number;
  actions?: NodeAction[];
  upcoming?: UpcomingPlayer[]; // in the order they act
  matrix?: MatrixCell[];
  combos?: ComboInfo[];
  summary?: { freqs: number[]; evs: number[] | null; ev: number | null; combos: number };
  // chance
  /** What the hands are worth has not been asked for yet: no EVs, and equities only where they are easy to get. */
  pending?: boolean;
  chance?: { street: number; streetName: string; count: number; available: string[] };
  // terminal
  terminal?: {
    kind: 'fold' | 'showdown';
    text: string;
    winners: number[];
    payoffs: Payoff[];
    winningHands?: { category: string; pct: number }[];
    boardComplete?: boolean;
    goesOn?: boolean; // only the solve ends here, before the flop: whoever is left still has chips to bet
  };
  hand?: HandInfo; // if one was asked for
}

export interface TreeInfo {
  nodes: number;
  decisionNodes: number | null; // null: not counted yet
  players: number;
  positions: string[];
  algorithm: string; // what the solver picked: "exact (16-bit)", "exact (32-bit)" or "sampling"
  abstraction: string;
}

export interface StatusResponse {
  state: SolveState;
  iteration: number;
  progress: number; // 0 to 1, to whichever limit comes first
  etaMs: number | null; // how long it still takes, if there is a way to tell
  elapsedMs: number;
  itersPerSec: number;
  memoryMB: number | null; // of the solver's tables, if known
  threads: number;
  note: string; // what it is doing while it gets ready, or who it waits for
  exploitability?: number | null; // % of the starting pot, when it was last measured
  target?: number | null; // where the solve ends, in the same unit; null if only something else ends it
  accuracy?: Accuracy | null; // sampled solves, once they were checked
  error: string;
  tree: TreeInfo | null;
  config: StoredConfig | null;
  unit: Unit;
  spotId?: string;
  label?: string;
  source?: SolveSource;
  savedIterations?: number; // iterations of the copy on disk (0 = not saved)
}

/**
 * What a check measures on a sampled solve: how much each seat could win more, in bb per hand,
 * if the others went on playing the solve. At least that much: a longer check finds a little more.
 */
export interface Accuracy {
  state: 'running' | 'done' | 'stopped' | 'error';
  error: string;
  progress: number; // 0 to 1
  gain: number | null; // average over the seats; null until there are first numbers
  margin: number | null; // its standard error
  seats: { position: string; gain: number; margin: number }[];
  pot?: number; // what it is worth at the start, in the same unit
}

/** Where the active solve came from: solved now, reused from disk, continued from disk, or opened from the library. */
export type SolveSource = 'new' | 'cache' | 'resumed' | 'library';

/** What the pages show of the settings of a solve. Amounts are in bb, seats in the order of the pages. */
export interface StoredConfig {
  players: number;
  sb: number;
  bb: number;
  ante: number; // of each player
  stacks: number[];
  board: string;
  pot: number; // of a spot; 0 before the flop
  firstPot: number; // what the first player to act sees in the middle
  allowLimp: AllowLimp;
  preflopOnly?: boolean; // the hand ends with the betting before the flop
  maxFlopPlayers?: number; // from preflop on; present when it limits them
  positions: string[]; // names of the seats
  extras?: string[]; // what else makes it another game: "Rake 5%", "BB ante 1", "ICM, 3 prizes"
}

/** A saved solve. */
export interface LibraryEntry {
  id: string;
  label: string;
  iterations: number;
  updatedAt: number; // unix seconds
  elapsedMs: number;
  algorithm: string;
  abstraction: string;
  nodes: number;
  fileBytes: number;
  config: StoredConfig | null; // null: the file cannot be read
  settings: Config | null; // all of them
  players: number;
  stacks: number[];
  board: string;
  exact: boolean; // the engine that counts everything
  resumable: boolean;
  busy: boolean; // being worked on, or waiting for it
  error?: string; // it cannot be shown
}

export interface LibraryResponse {
  dataDir: string;
  solves: LibraryEntry[];
}

export type PrecomputeJobState = 'queued' | 'running' | 'done' | 'cached' | 'failed' | 'cancelled';

export interface PrecomputeJob {
  id: number;
  label: string;
  state: PrecomputeJobState;
  spotId: string;
  error: string;
  iteration: number;
  startIteration: number; // where a saved solve goes on
  elapsedMs: number;
  progress?: number; // current job only
  itersPerSec?: number; // current job only
  etaMs?: number | null;
}

export interface PrecomputeStatus {
  state: 'idle' | 'waiting' | 'running';
  current: PrecomputeJob | null;
  queued: number;
  completed: number;
  failed: number;
  cancelled: number;
  others: number; // solves in the queue that were not started here
  jobs: PrecomputeJob[];
}

/** Solves for the queue. */
export interface PrecomputeRequest {
  jobs: { label: string; config: Config; force?: boolean }[];
}

/** A table of My hand, as it is typed in. */
export interface TableForm {
  players: number;
  stackMode: 'uniform' | 'perSeat';
  stack: number;
  stacks: number[];
  blindUnit: BlindUnit; // of the next three
  sb: number;
  bb: number; // 1, unless blindUnit is chips
  ante: number; // see anteMode
  anteMode: AnteMode;
}
