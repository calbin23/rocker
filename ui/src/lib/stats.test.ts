import { beforeEach, expect, test } from 'vitest';
import { IMPOSSIBLE, setTerms } from './cards';
import { buckets, byCategory, byClass, distribution, equityAt, potOdds, sumUp } from './stats';
import type { Choice, View } from './types';

const option = (strategy: number[], hand_ev: (number | null)[]): Choice => ({
  node: 1,
  cards: 3,
  kind: 'bet',
  label: 'bet',
  amount: 1,
  share: null,
  frequency: 0,
  ev: null,
  strategy,
  hand_ev,
});

// Two combos of aces, one of which the board takes away, and two of kings.
const view = {
  street: 1,
  player: 0,
  seats: [{ reach: [1, 0, 0.5, 0.25], hand_ev: [4, 0, 1, null], hand_equity: [0.9, 0, 0.5, 0.2] }],
  choices: [option([0.25, 0, 1, 0], [3, 0, 1, null]), option([0.75, 0, 0, 1], [5, 0, 2, 7])],
  made: [0, IMPOSSIBLE, 1, 1],
  draws: [1, IMPOSSIBLE, 0, 1],
} as unknown as View;

beforeEach(() =>
  setTerms({
    combos: ['AhAs', 'AdAc', 'KhKs', 'KdKc'],
    classes: ['AA', 'KK'],
    combo_class: [0, 0, 1, 1],
    made: ['set', 'pair'],
    draws: ['flush draw', 'no draw'],
  }),
);

test('a call has to win what it can win', () => {
  const facing = (pot: number, to_call: number, bets: number[]) =>
    potOdds({ pot, to_call, player: 1, seats: bets.map((bet) => ({ bet })) } as unknown as View);
  // A pot of 6 and a bet of 3.
  expect(facing(9, 3, [3, 0])).toBeCloseTo(3 / 12);
  // The last 25 against an all-in of 40 after a bet of 6 into 12: 15 of the 40 go back.
  expect(facing(58, 25, [40, 0, 6])).toBeCloseTo(25 / (12 + 25 + 25 + 6));
  // Chips that have been bet already count as matched.
  expect(facing(58, 19, [0, 6, 40])).toBeCloseTo(19 / (12 + 25 + 25));
});

test('hands count by how often they get here', () => {
  const all = sumUp(view, 0, [0, 1, 2, 3]);
  expect(all.combos).toBeCloseTo(1.75);
  expect(all.reach).toBeCloseTo(1.75 / 3);
  expect(all.actions[0]).toBeCloseTo((0.25 + 0.5) / 1.75);
  expect(all.actions[0] + all.actions[1]).toBeCloseTo(1);
  expect(all.equity).toBeCloseTo((0.9 + 0.25 + 0.05) / 1.75);
});

test('unknown values are left out of means', () => {
  const all = sumUp(view, 0, [0, 1, 2, 3]);
  expect(all.ev).toBeCloseTo((4 + 0.5) / 1.5);
  expect(all.actionValues[0]).toBeCloseTo((3 + 0.5) / 1.5);
  expect(sumUp(view, 0, [3]).ev).toBeNull();
});

test('hands are grouped by class and can be filtered', () => {
  const [aces, kings] = byClass(view, 0);
  expect(aces).toMatchObject({ combos: 1, reach: 1 });
  expect(kings.combos).toBeCloseTo(0.75);
  const drawing = byClass(view, 0, (c) => view.draws[c] === 0);
  expect(drawing.map((g) => g.combos)).toEqual([0, 0.5]);
});

test('made hands and draws each make up the whole range', () => {
  for (const of of ['made', 'draws'] as const) {
    const parts = byCategory(view, 0, of);
    expect(parts).toHaveLength(2);
    expect(parts.reduce((sum, p) => sum + p.share, 0)).toBeCloseTo(1);
  }
  expect(byCategory({ ...view, made: [] }, 0, 'made')).toEqual([]);
});

test('the equity curve falls and is read between its points', () => {
  const points = distribution(view.seats[0].reach, view.seats[0].hand_equity);
  expect(points.map((p) => p.equity)).toEqual([0.9, 0.5, 0.2]);
  expect(points[0].share).toBeCloseTo(0.5 / 1.75);
  expect(equityAt(points, 0)).toBeCloseTo(0.9);
  expect(equityAt(points, 1)).toBeCloseTo(0.2);
  expect(equityAt(points, (points[0].share + points[1].share) / 2)).toBeCloseTo(0.7);
  expect(equityAt([], 0.5)).toBeNull();
});

test('equities fall into fifths', () => {
  expect(buckets([1, 1, 1, 1, 0], [1, 0.8, 0.2, 0, 0.5])).toEqual([0.5, 0, 0, 0.25, 0.25]);
  expect(buckets([], [])).toEqual([0, 0, 0, 0, 0]);
});
