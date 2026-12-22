// Sums over hands: by kind of starting hand, by what they have on the board, and by equity.

import { IMPOSSIBLE, classCombos, terms } from './cards';
import type { PerCombo, View } from './types';

/** Hands that are looked at together. */
export interface Group {
  /** Combos held, each counted by how often it gets here. */
  combos: number;
  /** Mean reach of the combos that the board leaves possible. */
  reach: number;
  /** How often each action is taken. Empty for players who do not act. */
  actions: number[];
  /** Value of each action; null if unknown. */
  actionValues: (number | null)[];
  ev: number | null;
  equity: number | null;
}

class Mean {
  private sum = 0;
  private weight = 0;

  add(value: number | null | undefined, weight: number): void {
    if (value === null || value === undefined) return;
    this.sum += value * weight;
    this.weight += weight;
  }

  get(): number | null {
    return this.weight > 0 ? this.sum / this.weight : null;
  }
}

/** Sums up some combos of a player, weighted by how often they get here. */
export function sumUp(view: View, player: number, combos: number[]): Group {
  const seat = view.seats[player];
  const choices = view.player === player ? view.choices : [];
  const actions = choices.map(() => new Mean());
  const values = choices.map(() => new Mean());
  const [ev, equity] = [new Mean(), new Mean()];
  let [held, possible] = [0, 0];
  for (const c of combos) {
    if (view.made[c] === IMPOSSIBLE) continue;
    possible += 1;
    const reach = seat.reach[c] ?? 0;
    if (reach === 0) continue;
    held += reach;
    choices.forEach((choice, a) => {
      actions[a].add(choice.strategy[c], reach);
      values[a].add(choice.hand_ev[c], reach);
    });
    ev.add(seat.hand_ev[c], reach);
    equity.add(seat.hand_equity[c], reach);
  }
  return {
    combos: held,
    reach: possible > 0 ? held / possible : 0,
    actions: actions.map((m) => m.get() ?? 0),
    actionValues: values.map((m) => m.get()),
    ev: ev.get(),
    equity: equity.get(),
  };
}

export type Filter = ((combo: number) => boolean) | null;

/** One group per kind of starting hand. */
export function byClass(view: View, player: number, filter: Filter = null): Group[] {
  return classCombos.map((combos) => sumUp(view, player, filter ? combos.filter(filter) : combos));
}

export interface Category {
  id: number;
  name: string;
  group: Group;
  /** Part of the player's range. */
  share: number;
}

/** Hands by what they have on the board. Empty before the flop. */
export function byCategory(view: View, player: number, of: 'made' | 'draws'): Category[] {
  const where = view[of];
  if (where.length === 0) return [];
  const members: number[][] = terms[of].map(() => []);
  where.forEach((id, combo) => id !== IMPOSSIBLE && members[id].push(combo));
  const all = members.map((combos) => sumUp(view, player, combos));
  const total = all.reduce((sum, g) => sum + g.combos, 0);
  return all
    .map((group, id) => ({ id, name: terms[of][id], group, share: total > 0 ? group.combos / total : 0 }))
    .filter((c) => c.group.combos > 1e-6);
}

/** Part of the pot that a call has to win to pay for itself. */
export function potOdds(view: View): number {
  const own = view.seats[view.player!].bet + view.to_call;
  // What a short stack cannot match is not at stake for it.
  const beyond = view.seats.reduce((sum, s) => sum + Math.max(s.bet - own, 0), 0);
  return view.to_call / (view.pot + view.to_call - beyond);
}

export interface Point {
  /** Part of the range that has at least this equity. */
  share: number;
  equity: number;
}

/** Equity of a player's hands from the best to the worst. */
export function distribution(reach: number[], equity: PerCombo): Point[] {
  const hands: [number, number][] = [];
  equity.forEach((e, c) => e !== null && reach[c] > 0 && hands.push([e, reach[c]]));
  hands.sort((a, b) => b[0] - a[0]);
  const total = hands.reduce((sum, h) => sum + h[1], 0);
  let before = 0;
  return hands.map(([e, weight]) => {
    // In the middle of the part that this hand takes up.
    const share = (before + weight / 2) / total;
    before += weight;
    return { share, equity: e };
  });
}

/** Equity of the hand at some place of a distribution. */
export function equityAt(points: Point[], share: number): number | null {
  if (points.length === 0) return null;
  let [low, high] = [0, points.length - 1];
  while (low < high) {
    const middle = (low + high) >> 1;
    if (points[middle].share < share) low = middle + 1;
    else high = middle;
  }
  const [b, a] = [points[low], points[Math.max(low - 1, 0)]];
  if (b.share === a.share) return b.equity;
  const t = Math.min(Math.max((share - a.share) / (b.share - a.share), 0), 1);
  return a.equity + (b.equity - a.equity) * t;
}

/** Parts of a range by equity, for a table: at least 80%, 60 to 80%, and so on. */
export function buckets(reach: number[], equity: PerCombo): number[] {
  const parts = [0, 0, 0, 0, 0];
  let total = 0;
  equity.forEach((e, c) => {
    if (e === null || !(reach[c] > 0)) return;
    parts[4 - Math.min(Math.floor(e * 5), 4)] += reach[c];
    total += reach[c];
  });
  return parts.map((p) => (total > 0 ? p / total : 0));
}
