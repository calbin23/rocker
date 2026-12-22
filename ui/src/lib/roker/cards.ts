// Hands compared card by card: what two cards make, and what everybody wins at a showdown on average.
// roker knows the equities; this adds what it does not report: made hands and side pots.

const RANKS = '23456789TJQKA';
const SUITS = 'cdhs';

/** 0 (2c) to 51 (As), as roker numbers them. */
export const cardId = (card: string): number => RANKS.indexOf(card[0]) * 4 + SUITS.indexOf(card[1]);

export const CATEGORIES = ['High card', 'Pair', 'Two pair', 'Trips', 'Straight', 'Flush', 'Full house', 'Quads', 'Straight flush'];

/** Highest rank of a straight, or -1. */
function straight(mask: number): number {
  for (let high = 12; high >= 4; --high) if (((mask >> (high - 4)) & 31) === 31) return high;
  return (mask & 0b1000000001111) === 0b1000000001111 ? 3 : -1;
}

const counts = new Uint8Array(13), suits = new Uint16Array(4), ofSuit = new Uint8Array(4);

/** Strength of the best five of 5 to 7 cards: the category, then up to five ranks, four bits each. */
export function strength(cards: ArrayLike<number>): number {
  counts.fill(0);
  suits.fill(0);
  ofSuit.fill(0);
  let mask = 0;
  for (let i = 0; i < cards.length; ++i) {
    const rank = cards[i] >> 2, suit = cards[i] & 3;
    ++counts[rank];
    ++ofSuit[suit];
    suits[suit] |= 1 << rank;
    mask |= 1 << rank;
  }
  let value = 0, left = 0;
  const start = (category: number) => ((value = category), (left = 5));
  const add = (rank: number) => ((value = value * 16 + rank), --left);
  /** The highest ranks of a mask, without those named. */
  const fill = (from: number, n: number, not = -1, nor = -1) => {
    for (let r = 12; r >= 0 && n > 0; --r) if ((from >> r) & 1 && r !== not && r !== nor) add(r), --n;
  };
  const done = () => value * 16 ** left;

  const flush = [0, 1, 2, 3].find((s) => ofSuit[s] >= 5);
  if (flush !== undefined) {
    const high = straight(suits[flush]);
    if (high >= 0) return start(8), add(high), done();
  }
  let four = -1, three = -1, pair = -1, second = -1;
  for (let r = 12; r >= 0; --r) {
    if (counts[r] === 4) four = Math.max(four, r);
    else if (counts[r] === 3 && three < 0) three = r;
    else if (counts[r] >= 2) pair < 0 ? (pair = r) : second < 0 && (second = r);
  }
  if (four >= 0) return start(7), add(four), fill(mask, 1, four), done();
  if (three >= 0 && pair >= 0) return start(6), add(three), add(pair), done();
  if (flush !== undefined) return start(5), fill(suits[flush], 5), done();
  const high = straight(mask);
  if (high >= 0) return start(4), add(high), done();
  if (three >= 0) return start(3), add(three), fill(mask, 2, three), done();
  if (second >= 0) return start(2), add(pair), add(second), fill(mask, 1, pair, second), done();
  if (pair >= 0) return start(1), add(pair), fill(mask, 3, pair), done();
  return start(0), fill(mask, 5), done();
}

export const category = (value: number): number => Math.floor(value / 16 ** 5);

/** A part of the pot, and the players who can win it. */
export interface Layer {
  amount: number;
  players: number[];
}

/**
 * Main pot and side pots. `live`: what each player has put in towards the bets; `dead`: antes and
 * what was in the pot before. A part that only one player can win is what nobody called.
 */
export function layers(live: number[], folded: boolean[], dead: number): Layer[] {
  const levels = [...new Set(live.filter((_, p) => !folded[p]).map((x) => Math.round(x * 1e6) / 1e6))].sort((a, b) => a - b);
  let before = 0;
  return levels.map((level, i) => {
    const amount = live.reduce((sum, x) => sum + Math.min(x, level) - Math.min(x, before), i ? 0 : dead);
    before = level;
    return { amount, players: live.flatMap((x, p) => (!folded[p] && x > level - 1e-6 ? [p] : [])) };
  });
}

export interface Showdown {
  equity: number[]; // of the pot as if there were only one
  won: number[]; // chips, side pots included
  made: number[][]; // [player][category]: how often
  winning: number[]; // [category]
}

/** The same numbers every time for the same question. */
function generator(seed: number): () => number {
  let a = seed;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
  };
}

const DEALS = 10_000;

/**
 * Deals the hands and the rest of the board at random. `reach`: the weight of every combo per player,
 * null for those who have folded. Null if the hands cannot be dealt together.
 */
export function showdown(reach: (ArrayLike<number> | null)[], combos: [number, number][], board: number[], pots: Layer[]): Showdown | null {
  const n = reach.length;
  const random = generator(0x5eed);
  const live = reach.flatMap((r, p) => (r ? [p] : []));
  const onBoard = new Set(board);
  const pools = live.map((p) => {
    const hands: number[] = [], upTo: number[] = [];
    let sum = 0;
    for (let c = 0; c < combos.length; ++c) {
      if (!(reach[p]![c] > 0) || onBoard.has(combos[c][0]) || onBoard.has(combos[c][1])) continue;
      hands.push(c);
      upTo.push((sum += reach[p]![c]));
    }
    return { hands, upTo, sum };
  });
  if (pools.some((x) => !x.hands.length)) return null;
  const out: Showdown = {
    equity: Array(n).fill(0), won: Array(n).fill(0), made: Array.from({ length: n }, () => Array(9).fill(0)), winning: Array(9).fill(0),
  };
  const used = new Uint8Array(52), full = new Uint8Array(7), value = Array<number>(n).fill(-1);
  const share = (players: number[], amount: number, to: number[]) => {
    let best = -1, ways = 0;
    for (const p of players) {
      if (value[p] > best) (best = value[p]), (ways = 1);
      else if (value[p] === best) ++ways;
    }
    for (const p of players) if (value[p] === best) to[p] += amount / ways;
    return best;
  };
  let done = 0;
  for (let tries = 0; tries < DEALS * 20 && done < DEALS; ++tries) {
    used.fill(0);
    for (const c of board) used[c] = 1;
    const dealt: number[] = [];
    for (const { hands, upTo, sum } of pools) {
      const u = random() * sum;
      let lo = 0, hi = hands.length - 1;
      while (lo < hi) {
        const mid = (lo + hi) >> 1;
        if (upTo[mid] > u) hi = mid;
        else lo = mid + 1;
      }
      const [a, b] = combos[hands[lo]];
      if (used[a] || used[b]) break;
      used[a] = used[b] = 1;
      dealt.push(hands[lo]);
    }
    if (dealt.length < live.length) continue;
    for (let i = 0; i < 5; ++i) {
      let card = board[i];
      if (card === undefined) {
        do card = Math.floor(random() * 52);
        while (used[card]);
        used[card] = 1;
      }
      full[i] = card;
    }
    live.forEach((p, i) => {
      [full[5], full[6]] = combos[dealt[i]];
      value[p] = strength(full);
      ++out.made[p][category(value[p])];
    });
    ++out.winning[category(share(live, 1, out.equity))];
    for (const pot of pots) share(pot.players, pot.amount, out.won);
    ++done;
  }
  if (!done) return null;
  const mean = (xs: number[]) => xs.map((x) => x / done);
  return { equity: mean(out.equity), won: mean(out.won), made: out.made.map(mean), winning: mean(out.winning) };
}
