import { expect, test } from 'vitest';
import { cardId, category, layers, showdown, strength } from './cards';

const value = (cards: string) => strength(cards.match(/../g)!.map(cardId));

test('better hands are stronger', () => {
  const order = [
    'KsQd9h7c5s3d2h', // king high
    '2s2dAhKcQs9d8h', '3s3d4h5c7s9dJh', 'AsAd4h5c7s9dJh', 'AsAdKh5c7s9dJh', // pairs, then the kicker
    '2s2d3h3cAs9d8h', 'AsAd3h3cKsKd8h', // two pair; of three pairs the best two count
    '2s2d2hAcKs9d8h', 'As2d3h4c5s9dKh', '2s3d4h5c6s9dKh', 'TsJdQhKcAs2d2h', // trips, straights from the wheel on
    '2s4s6s8sTsAdAh', '3s4s6s8sTsAdAh', '2s2d2h3c3s9dKh', 'AsAdAhKcKsKd2h', // flushes, full houses
    '2s2d2h2cAsKdQh', '2s2d2h2cAsAd3h', 'As2s3s4s5sKdKh', 'TsJsQsKsAs2d2h', // quads, straight flushes
  ].map(value);
  // The two quads of twos are played with the same ace.
  expect(order[15]).toBe(order[16]);
  const all = order.filter((_, i) => i !== 16);
  expect(all).toEqual([...all].sort((a, b) => a - b));
  expect(new Set(all).size).toBe(all.length);
  expect(['KsQd9h7c5s3d2h', 'TsJsQsKsAs2d2h'].map((c) => category(value(c)))).toEqual([0, 8]);
});

test('side pots go to those who paid for them', () => {
  // Seat 3 has folded after putting in 4, there is 1 from antes, and seat 2 has 10 that nobody matched.
  const pots = layers([5, 20, 30, 4], [false, false, false, true], 1);
  expect(pots).toEqual([{ amount: 20, players: [0, 1, 2] }, { amount: 30, players: [1, 2] }, { amount: 10, players: [2] }]);

  const combos = ['AsAh', 'KsKh', '7d2c'].map((h) => h.match(/../g)!.map(cardId) as [number, number]);
  const only = (i: number) => combos.map((_, c) => (c === i ? 1 : 0));
  const board = ['Qd', 'Js', '8c', '4h', '3d'].map(cardId);
  const end = showdown([only(0), only(1), only(2), null], combos, board, pots)!;
  expect(end.equity).toEqual([1, 0, 0, 0]);
  expect(end.won).toEqual([20, 30, 10, 0]);
  expect(end.made[1][1]).toBe(1);
  // The same card twice cannot be dealt.
  expect(showdown([only(0), only(0)], combos, board, [])).toBeNull();
});

test('random boards come close to the exact equity', () => {
  const combos = ['AsKs', 'QdQc'].map((h) => h.match(/../g)!.map(cardId) as [number, number]);
  const { equity } = showdown([[1, 0], [0, 1]], combos, [], [])!;
  expect(Math.abs(equity[0] - 0.4621)).toBeLessThan(0.02);
  expect(equity[0] + equity[1]).toBeCloseTo(1, 9);
});
