import { expect, test } from 'vitest';
import { newTable, resizeSeats, tableForm } from '../poker';
import { tableSettings } from '../hand';
import { NEW_SPOT } from '../settings/setup';
import { describeConfig, freeName, seatsOf, spotKey } from './settings';
import type { Config } from './wire';

const base = { preflop: { limp: 'sb', max_flop_players: 3 }, postflop: {}, abstraction: {}, solve: { time: 60 } };
const config = (parts: Partial<Config>) => ({ ...structuredClone(base), ...parts }) as unknown as Config;

test('players of a spot are seated at the table', () => {
  expect(seatsOf(2, true)).toEqual([0, 1]);
  expect(seatsOf(2, false)).toEqual([1, 0]);
  expect(seatsOf(4, false)).toEqual([2, 3, 0, 1]);
  // roker lists them in the order of acting, the pages from early position to the big blind.
  const spot = { ...NEW_SPOT, names: ['SB', 'BB', 'BTN'], stacks: [20, 30, 10], ranges: ['KK', 'QQ', 'AA'] };
  expect(describeConfig(config({ spot }))).toMatchObject({ positions: ['BTN', 'SB', 'BB'], stacks: [10, 20, 30], board: 'Qs7h2d', allowLimp: false });
  const nameless = { ...NEW_SPOT, names: undefined };
  expect(describeConfig(config({ spot: nameless })).positions).toEqual(['IP', 'OOP']);
});

test('amounts are in big blinds, and what is special is said', () => {
  const game = { stacks: [3000, 1500, 1500, 800], blinds: [50, 100] as [number, number], ante: 10, bb_ante: 100 };
  const rake = { percent: 5, cap: 300, no_flop_no_drop: true };
  expect(describeConfig(config({ game, rake }))).toMatchObject({
    stacks: [30, 15, 15, 8], sb: 0.5, bb: 1, ante: 0.1, positions: ['CO', 'BTN', 'SB', 'BB'], maxFlopPlayers: 3, extras: ['Rake 5%, at most 3 bb', 'BB ante 1'],
  });
  const icm = { payouts: [50, 30], others: [], field: [], bounties: [0, 5, 0, 0] };
  expect(describeConfig(config({ game: { ...game, bb_ante: 0 }, icm })).extras).toEqual(['ICM, 2 prizes', 'Bounties']);
});

test('a spot is the same however long it is solved', () => {
  const a = config({ spot: NEW_SPOT }), b = structuredClone(a);
  Object.assign(b.solve, { time: 5 });
  b.preflop.limp = 'all';
  expect(spotKey(a)).toBe(spotKey(b));
  b.postflop.bet = ['33%'];
  expect(spotKey(a)).not.toBe(spotKey(b));
});

test('tables of My hand', () => {
  const form = newTable(3, 25);
  form.players = 6;
  resizeSeats(form);
  expect(form.stacks).toEqual(Array(6).fill(25));
  Object.assign(form, { ante: 1.5 });
  const ways = tableSettings(form);
  expect(ways.at(-1)!.maxNodes).toBeUndefined();
  for (const { config: c, label } of ways) {
    expect(label).toBe('6-max 25bb, ante 1.5');
    expect(c.game).toEqual({ stacks: Array(6).fill(25), blinds: [0.5, 1], ante: 0.25, bb_ante: 0 });
    expect(c.preflop!['3bet_oop']).toEqual(c.preflop!['3bet']);
  }
  const back = tableForm(describeConfig(config({ game: ways[0].config.game as Config['game'] })), { blindUnit: 'bb', bb: 1, anteMode: 'total' });
  expect(back).toMatchObject({ players: 6, stackMode: 'uniform', stack: 25, ante: 1.5, anteMode: 'total', sb: 0.5 });
});

test('names can be names of files', () => {
  expect(freeName('.a/b: "c" ', new Set())).toBe('a-b- -c-');
  expect(freeName('a', new Set(['a', 'a 2']))).toBe('a 3');
  const long = freeName('·'.repeat(100), new Set(['·'.repeat(60)]));
  expect(new TextEncoder().encode(long).length).toBeLessThanOrEqual(120);
  expect(long.endsWith(' 2')).toBe(true);
});
