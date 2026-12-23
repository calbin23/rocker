import { expect, test } from 'vitest';
import { atTheTable, classOf, decisionsOf, did, judged, moments, pathTo, positionOf, total } from './history';
import { HANDS } from './poker';
import type { Act, PlayedHand, Review } from './roker/wire';
import type { NodeResponse } from './types';

// Under the gun folds, the hijack is all-in with the ante, the cutoff raises, and the small blind calls.
const names = ['Ann', 'Bob', 'me', 'Dan', 'Eve', 'Fay', 'Gus'];
let bets: number[] = [];
const act = (street: number, player: number, what: Act, chips = 0, allIn = false) => {
  if (what !== 'ante') bets[player] = (bets[player] ?? 0) + chips;
  return { street, player, act: what, chips, to: what === 'ante' ? chips : (bets[player] ?? 0), allIn };
};
const streets = (...all: (() => ReturnType<typeof act>[])[]) => all.flatMap((f) => ((bets = []), f()));
const hand: PlayedHand = {
  id: '1', time: 0, level: 1, table: 'T', seats: 8, button: 4, blinds: [100, 200], ante: 25,
  players: names.map((name, i) => ({
    seat: i + 1, name, stack: i === 1 ? 25 : 5000, bounty: null, cards: i === 2 ? 'AsKs' : i === 4 ? 'QdQc' : null, shown: null, won: i === 4 ? 3325 : 0,
  })),
  hero: 2, board: 'Ks7h2d4c4d', pot: 3325, rake: 0, gone: 1,
  actions: streets(
    () => [
      ...[0, 1, 2, 3, 4, 5].map((p) => act(0, p, 'ante', 25, p === 1)), act(0, 4, 'sb', 100), act(0, 5, 'bb', 200),
      act(0, 0, 'fold'), act(0, 2, 'raise', 500), act(0, 3, 'fold'), act(0, 4, 'call', 400), act(0, 5, 'fold'),
    ],
    () => [act(1, 4, 'check'), act(1, 2, 'bet', 400), act(1, 4, 'call', 400)],
    () => [act(2, 4, 'check'), act(2, 2, 'check')],
    () => [act(3, 4, 'bet', 1000), act(3, 2, 'fold')],
  ),
  // Gus has just sat down.
  order: { seats: [0, 1, 2, 3, 4, 5], names: ['UTG', 'HJ', 'CO', 'BTN', 'SB', 'BB'] },
};

const option = (kind: 'fold' | 'check' | 'call' | 'bet' | 'raise', ev?: number, frequency = 0, label = '') => ({ kind, label, amount: 0, frequency, ev });
const review = (street: number, steps: [number, number][], decisions: object[] = [], more: Partial<Review> = {}): Review => ({
  id: '1', name: `street ${street}`, street, engine: 'sampling', steps: 1, size: 1, saved: 1, complete: true, job: null, error: null,
  judged: {
    steps: steps.map(([player, action]) => ({ street, player, action })),
    decisions: decisions.map((d) => ({ node: 1, street, pot: 10, share: 1, others: 1, error: 0, step: 0, played: 0, options: [], ...d })),
  }, ...more,
});

test('a hand goes on step by step', () => {
  const all = moments(hand);
  // 5 + 3 + 2 + 2 actions, three streets, and the end twice: before and after the pot is paid out.
  expect(all.length).toBe(12 + 3 + 2);
  const [first] = all;
  expect(first).toMatchObject({ street: 0, board: [], pot: 450, next: 8, over: false });
  expect(first.stacks).toEqual([4975, 0, 4975, 4975, 4875, 4775, 5000]);
  expect(first.folded).toEqual([false, false, false, false, false, false, true]);
  // Cards come after everybody has acted. The bets are in the pot then.
  const flop = all.findIndex((m) => m.street === 1);
  expect(all[flop - 1]).toMatchObject({ next: null, pot: 1350, bets: [0, 0, 500, 0, 500, 200, 0] });
  expect(all[flop]).toMatchObject({ board: ['Ks', '7h', '2d'], pot: 1350, bets: Array(7).fill(0) });
  expect(all.at(-2)).toMatchObject({ street: 3, pot: 3150, over: false });
  const { stacks, over } = all.at(-1)!;
  expect([over, stacks.reduce((s, x) => s + x)]).toEqual([true, 5000 * 6 + 25 + 3325 - 3150]);
});

test('cards that are left come when everybody is all-in', () => {
  const shove = { ...hand, actions: [...hand.actions.slice(0, 9), { ...hand.actions[9], chips: 4975, to: 4975, allIn: true }] };
  expect(moments(shove).slice(-5).map((m) => m.board.length)).toEqual([0, 3, 4, 5, 5]);
});

test('actions in words', () => {
  const say = (i: number, you = false) => did(hand.actions[i], (x) => String(x / 200), you);
  expect([say(8), say(9, true), say(11), say(14, true)]).toEqual(['folds', 'raise to 2.5', 'calls 2', 'bet 2']);
  expect(did({ ...hand.actions[9], allIn: true }, String)).toBe('goes all-in for 500');
  expect([positionOf(hand, 2), positionOf(hand, 6), positionOf(hand, null)]).toEqual(['CO', '', '']);
});

test('hands have a place in the grid', () => {
  expect(['AsAd', '2h2c', 'KsAs', 'AdKh', '7c2d'].map((x) => HANDS[classOf(x)])).toEqual(['AA', '22', 'AKs', 'AKo', '72o']);
});

test('decisions get their judgement', () => {
  expect(decisionsOf(hand)).toEqual([9, 14, 17, 19]);
  const reviews = [
    review(1, [[0, 0], [1, 1], [0, 1]], [{ step: 1, played: 1, options: [option('check', 5, 0.9), option('bet', 3.5, 0.1, 'bet 2bb')] }]),
    review(0, [[0, 1], [1, 2], [2, 0], [3, 1], [4, 0]], [{ step: 1, played: 1, options: [option('fold', 0), option('raise', 2, 1, 'raise 2.5bb')] }]),
  ];
  const all = judged(hand, reviews);
  expect(all.map((j) => j?.grade ?? null)).toEqual(['best', 'mistake', null, null]);
  expect([all[1]!.lost, all[1]!.path, all[1]!.solve]).toEqual([1.5, ['0'], 'street 1']);
  expect(all[0]!.situation.actions!.map((a) => a.label)).toEqual(['Fold', 'Raise 2.5']);
  expect(total(reviews, 4)).toMatchObject({ state: 'failed', count: 2, worst: 'mistake', lost: 1.5 });
  expect(total(reviews, 2).state).toBe('done');
  expect(total([], 2)).toMatchObject({ state: 'none', worst: null, lost: 0 });
  const job = { phase: 'queued' } as Review['job'];
  expect(total([review(0, [], [], { job, judged: null })], 2).state).toBe('waiting');
  // A small difference can be chance, unless the solve was exact.
  const close = (engine: Review['engine']) => review(0, [[1, 0]], [{ played: 1, options: [option('fold', 0, 0.95), option('raise', -0.35, 0.05)] }], { engine });
  expect(['sampling', 'exact16'].map((e) => judged(hand, [close(e as Review['engine'])])[0]!.grade)).toEqual(['fine', 'small']);
  // Without values there is no grade.
  const unknown = review(0, [[1, 0]], [{ options: [option('fold'), option('raise', 2)] }]);
  expect(judged(hand, [unknown])[0]).toMatchObject({ advice: null, grade: null, lost: 0 });
});

test('steps of a solve are those of the hand', () => {
  // The hijack was all-in with the ante, which the solver plays as a call.
  const first = review(0, [[0, 1], [1, 2], [2, 0], [3, 1], [4, 0]]);
  expect([8, 9, 10, 11].map((i) => pathTo(hand, first, i))).toEqual([null, ['1'], ['1', '2'], ['1', '2', '0']]);
  // After the flop the blinds act first; those who folded are not in it.
  const flop = review(1, [[0, 0], [2, 1], [0, 1]]);
  expect([13, 14, 15].map((i) => pathTo(hand, flop, i))).toEqual([[], ['0'], ['0', '1']]);
});

test('players keep the names of their seats', () => {
  // Five are left in the solve, in which the first is the hijack anyway. Of four, the first would be the cutoff.
  const node = { players: ['HJ', 'CO', 'BTN', 'SB', 'BB'].map((position) => ({ position })), history: [], actorPosition: 'HJ' } as unknown as NodeResponse;
  expect(atTheTable(node, hand).players.map((p) => p.position)).toEqual(['HJ', 'CO', 'BTN', 'SB', 'BB']);
  const seven = { ...hand, gone: 1, order: { seats: [0, 1, 2, 3, 4, 5, 6], names: ['UTG', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'] } };
  const six = { players: ['UTG', 'HJ'].map((position) => ({ position })), history: [], actorPosition: 'UTG' } as unknown as NodeResponse;
  expect(atTheTable(six, seven)).toMatchObject({ actorPosition: 'LJ', players: [{ position: 'LJ' }, { position: 'HJ' }] });
});
