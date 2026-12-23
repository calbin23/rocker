// Shared poker/UI helpers: action colours, cards, positions, presets.
import { positions } from './settings/setup';
import type { ActionColor, LibraryEntry, StatusResponse, StoredConfig, TableForm, Unit } from './types';

export const ACTION_COLORS: Record<ActionColor, string> = {
  fold: 'var(--fold)',
  check: 'var(--check)',
  call: 'var(--call)',
  'bet-s': 'var(--bet-s)',
  'bet-m': 'var(--bet-m)',
  'bet-l': 'var(--bet-l)',
  allin: 'var(--allin)',
};

export const actionColor = (a: { color: ActionColor } | null | undefined): string =>
  (a && ACTION_COLORS[a.color]) ?? '#777';

export const STREETS = ['Preflop', 'Flop', 'Turn', 'River'] as const;
export const RANKS = 'AKQJT98765432';
export const SUITS = ['s', 'h', 'd', 'c'] as const;
export type Suit = (typeof SUITS)[number];
export const SUIT_SYMBOL: Record<Suit, string> = { s: '♠', h: '♥', d: '♦', c: '♣' };

/** The 169 starting hands in the order of the grid: AA, AKs, … 22. */
export const HANDS: readonly string[] = Array.from({ length: 169 }, (_, i) => {
  const row = Math.floor(i / 13), col = i % 13;
  return row === col ? RANKS[row] + RANKS[row] : row < col ? RANKS[row] + RANKS[col] + 's' : RANKS[col] + RANKS[row] + 'o';
});

/** Ways to be dealt one of the 169 hands: 6 for a pair, 4 suited, 12 offsuit. */
export const combosOf = (cls: number): number => (cls % 14 === 0 ? 6 : Math.floor(cls / 13) < cls % 13 ? 4 : 12);

/** Seats in the order they act: before the flop by number, after it from the small blind on (heads-up: BB first). */
export const actingOrder = (players: number, street: number): number[] => {
  const seats = [...Array(players).keys()];
  return street === 0 ? seats : players === 2 ? [1, 0] : [players - 2, players - 1, ...seats.slice(0, -2)];
};

export function splitCards(str: string): string[] {
  const s = (str || '').replace(/[\s,]/g, '');
  const out: string[] = [];
  for (let i = 0; i + 1 < s.length; i += 2) out.push(s[i].toUpperCase() + s[i + 1].toLowerCase());
  return out;
}

/** Names of the seats in the order in which they act before the flop, as roker has them. */
export const positionLabels = positions;

export const pct = (x: number | null | undefined, d = 1): string => (x == null ? '–' : (x * 100).toFixed(d) + '%');
/** At most d decimals, without trailing zeros. */
export const num = (x: number | null | undefined, d = 2): string => (x == null ? '–' : String(Number(Number(x).toFixed(d))));
/** Two decimals, and no "-0.00". */
export const cents = (x: number): string => (Math.round(x * 100) / 100 || 0).toFixed(2);
/** An EV. Prizes can be small numbers: below 1 they get one more decimal. */
export const evText = (x: number, unit: Unit): string => {
  if (unit === 'bb' || Math.abs(x) >= 1) return cents(x);
  return (Math.round(x * 1000) / 1000 || 0).toFixed(3);
};
/** A difference between EVs, with its unit. */
export const worth = (x: number, unit: Unit): string => (unit === 'bb' ? `${num(x)} bb` : `${num(x, 3)} in prize money`);
export const ev = (x: number | null | undefined): string => (x == null ? '–' : (x >= 0 ? '+' : '') + x.toFixed(2));

// ---- Blinds and antes: typed in bb or in chips, solved in bb ----

type Blinds = Pick<TableForm, 'blindUnit' | 'sb' | 'bb' | 'ante' | 'anteMode'>;
/** How the user writes blinds and antes; bb is the big blind in chips. */
type BlindUnits = Pick<Blinds, 'blindUnit' | 'bb' | 'anteMode'>;

const round6 = (x: number): number => Math.round(x * 1e6) / 1e6;
const chipsToBb = (x: number, bb: number): number => round6((Number(x) || 0) / bb);

/** The roundest number of chips that is this many bb: 0.083333 bb are 25 at 150/300, not 24.9999. */
function bbToChips(x: number, bb: number): number {
  let chips = 0;
  for (let digits = 0; digits <= 12; ++digits) {
    chips = Number((x * bb).toFixed(digits));
    if (chipsToBb(chips, bb) === x) break;
  }
  return chips;
}

/** Writes blinds and ante in the other unit. `bb` is the big blind in chips. */
export function switchBlindUnit(c: Blinds, bb: number): void {
  const toChips = c.blindUnit === 'bb';
  const other = (x: number) => (toChips ? bbToChips(round6(Number(x) || 0), bb) : chipsToBb(x, bb));
  Object.assign(c, { blindUnit: toChips ? 'chips' : 'bb', sb: other(c.sb), bb: toChips ? bb : 1, ante: other(c.ante) });
}

const antePerPlayer = (c: Pick<TableForm, 'ante' | 'anteMode' | 'players'>): number =>
  (Number(c.ante) || 0) / (c.anteMode === 'total' ? c.players : 1);

/** Blinds and what each player posts as ante, in bb. All 0 without a big blind: roker refuses that. */
export function blindsInBb(c: Blinds & Pick<TableForm, 'players'>): { sb: number; bb: number; ante: number } {
  if (c.blindUnit === 'bb') return { sb: Number(c.sb) || 0, bb: 1, ante: antePerPlayer(c) };
  if (!(Number(c.bb) > 0)) return { sb: 0, bb: 0, ante: 0 };
  return { sb: chipsToBb(c.sb, c.bb), bb: 1, ante: antePerPlayer({ ...c, ante: chipsToBb(c.ante, c.bb) }) };
}

/** A stack in chips, for those who write the blinds like that: "25 000 chips". Empty for the others. */
export function stackInChips(stack: number, c: Pick<Blinds, 'blindUnit' | 'bb'>): string {
  const chips = Number(stack) * Number(c.bb);
  return c.blindUnit === 'chips' && chips > 0 ? `${chips.toLocaleString('en-US').replaceAll(',', '\u00a0')} chips` : '';
}

/**
 * Form fields for blinds and a per-player ante in bb, the way the user writes them. An amount that
 * cannot be written exactly like that (1bb shared by 3 players) is written the other way: a rounded
 * ante is another spot, and its saved solve would not be found.
 */
function blindFields(sb: number, perPlayer: number, players: number, units: BlindUnits): Blinds {
  const total = round6(perPlayer * players);
  const asTotal = total / players === perPlayer && (units.anteMode === 'total' || round6(perPlayer) !== perPlayer);
  const inBb: Blinds = { blindUnit: 'bb', sb, bb: 1, ante: asTotal ? total : perPlayer, anteMode: asTotal ? 'total' : 'player' };
  if (units.blindUnit === 'bb') return inBb;
  const inChips = { ...inBb };
  switchBlindUnit(inChips, Number(units.bb));
  const back = blindsInBb({ ...inChips, players });
  return back.sb === sb && back.ante === perPlayer ? inChips : inBb;
}

/** A table with the same stack for everybody. */
export const newTable = (players: number, stack: number): TableForm => ({
  players, stackMode: 'uniform', stack, stacks: Array(players).fill(stack), blindUnit: 'bb', sb: 0.5, bb: 1, ante: 0, anteMode: 'total',
});

/** Grows the list of stacks when the player count changes. */
export function resizeSeats(c: TableForm): void {
  while (c.stacks.length < c.players) c.stacks.push(c.stack);
}

/** Below this share of the strongest weight a hand counts as out of range (sampling dust). */
export const RANGE_EPS = 0.01;

/**
 * Range weights rescaled for display. Postflop reach probabilities are small
 * (e.g. a 30% preflop call), so absolute heights would leave every bar short.
 * Weights are divided by the 90th percentile of the in-range weights (a single
 * noisy outlier must not shrink everything else) and capped at 1, so postflop
 * grids read like preflop ones. Hands under RANGE_EPS of the max count as out of range.
 */
export function relativeWeights(ws: number[]): number[] {
  const max = Math.max(0, ...ws);
  if (max <= 0) return ws.map(() => 0);
  const live = ws.filter((w) => w / max >= RANGE_EPS).sort((x, y) => x - y);
  const scale = live[Math.min(live.length - 1, Math.floor(live.length * 0.9))] || max;
  return ws.map((w) => (w / max < RANGE_EPS ? 0 : Math.min(1, w / scale)));
}

/** The table of a solve as a form. Its big blind is 1, or the form counts in it. */
export function tableForm(c: StoredConfig, units: BlindUnits): TableForm {
  const uniform = c.stacks.every((x) => x === c.stacks[0]);
  return {
    players: c.players, stackMode: uniform ? 'uniform' : 'perSeat', stack: c.stacks[0], stacks: [...c.stacks],
    ...blindFields(c.sb, c.ante, c.players, units),
  };
}

/** Whole hands for chips are measured in bb per 100 hands: so many are 1% of the pot. null: % of the pot it is. */
const per100 = (status: StatusResponse | null): number | null =>
  status?.config && status.unit !== 'prize' && !status.config.pot ? status.config.firstPot : null;

/** Distance to the equilibrium, from % of the starting pot: that, or before the flop bb per 100 hands. '' if it is not known. */
export function lossText(percent: number | null | undefined, status: StatusResponse | null, digits = 3): string {
  if (percent == null) return '';
  const rate = per100(status), value = percent * (rate ?? 1);
  return `${value < 10 ** -digits ? `< ${10 ** -digits}` : num(value, digits)}${rate === null ? '% of the pot' : ' bb/100'}`;
}

const sampled = (status: StatusResponse | null): boolean => !!status?.tree && !status.tree.algorithm.startsWith('exact');

/** How far the strategies of a solve were from equilibrium when that was last measured. Random deals only give a lower bound. */
export function exploitText(status: StatusResponse | null): string {
  const text = lossText(status?.exploitability, status, sampled(status) ? 2 : 3);
  return text && sampled(status) ? `at least ${text}` : text;
}

/** The same for a sampled solve that was checked: the average over the seats, and each of them. null before there are numbers. */
export function accuracyText(status: StatusResponse | null): { average: string; seats: string } | null {
  const a = status?.accuracy;
  if (!a || a.gain == null) return null;
  // Prize money compares with what the pot is worth in it. Older checks did not note that.
  const prizes = status!.unit === 'prize' && !a.pot, pot = status!.unit === 'prize' ? (a.pot ?? 0) : (status!.config?.pot ?? 0);
  const unit = prizes ? ' of prize money in 100 hands' : pot > 0 ? '% of the pot' : ' bb/100';
  const value = (x: number) => (pot > 0 ? (x / pot) * 100 : x * 100);
  const text = (x: number) => (value(x) < 0.01 ? '< 0.01' : num(value(x), 2));
  return {
    average: text(a.gain) + unit,
    seats: a.seats.map((s) => `${s.position} ${text(s.gain)}`).join(' · '),
  };
}

/** "25bb", or "15–100bb" if they differ. */
export const fmtStacks = (stacks: number[]): string => {
  const lo = Math.min(...stacks), hi = Math.max(...stacks);
  return lo === hi ? `${num(lo)}bb` : `${num(lo)}–${num(hi)}bb`;
};

/** 500000 -> "500k", 1500 -> "1.5k". */
export const fmtIters = (n: number): string =>
  n >= 1e6 ? `${num(n / 1e6, 2)}M` : n >= 1000 ? `${num(n / 1000, 1)}k` : String(n);

/** What a list calls a saved solve: its label, and what tells it apart from others with the same one. */
export function solveName(s: LibraryEntry, all: LibraryEntry[]): string {
  const others = all.filter((x) => x.id !== s.id && x.label === s.label);
  const tells: ((x: LibraryEntry) => string)[] = [
    (x) => `${fmtIters(x.iterations)} it`,
    (x) => x.algorithm,
    (x) => `saved ${new Date(x.updatedAt * 1000).toLocaleString()}`,
  ];
  const tell = tells.find((f) => others.every((x) => f(x) !== f(s))) ?? tells[2];
  return others.length ? `${s.label} · ${tell(s)}` : s.label;
}

export const fmtBytes = (n: number): string =>
  n >= 1 << 30 ? `${num(n / (1 << 30), 2)} GB` : n >= 1 << 20 ? `${num(n / (1 << 20), 1)} MB` : `${num(n / 1024, 0)} KB`;

export const fmtDuration = (ms: number): string => {
  const s = Math.round(ms / 1000);
  return s < 60 ? `${s}s` : s < 3600 ? `${Math.floor(s / 60)}m ${s % 60}s` : `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
};
