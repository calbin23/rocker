import { expect, test } from 'vitest';
import { newTable, resizeSeats, tableForm } from '../poker';
import { isTable, tableSettings } from '../hand';
import { streetsOf } from '../quiz';
import { NEW_GAME, NEW_SPOT, setStart, startOf } from '../settings/setup';
import { describeConfig, freeName, lossUnit, nameOf, seatsOf, spotKey } from './settings';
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
  for (const { config: c } of ways) {
    expect(c.game).toEqual({ stacks: Array(6).fill(25), blinds: [0.5, 1], ante: 0.25, bb_ante: 0 });
    expect(c.preflop!['3bet_oop']).toEqual(c.preflop!['3bet']);
  }
  const back = tableForm(describeConfig(config({ game: ways[0].config.game as Config['game'] })), { blindUnit: 'bb', bb: 1, anteMode: 'total' });
  expect(back).toMatchObject({ players: 6, stackMode: 'uniform', stack: 25, ante: 1.5, anteMode: 'total', sb: 0.5 });
});

const sized = (parts: Partial<Config>, only?: boolean) => {
  const c = config(parts);
  Object.assign(c.preflop, { only, open: ['2.5bb'], '3bet': ['3x', 'allin'], '4bet': ['2.3x'] });
  Object.assign(c.postflop, { bet: ['33%', '75%'], raise: ['60%'], max_raises: 1 });
  return c;
};

test('solves are named after their settings', () => {
  expect(nameOf(sized({ game: NEW_GAME }))).toBe('Heads-up 100bb, open 2.5bb, bets 33% & 75%, raises 60%');
  expect(nameOf(sized({ game: NEW_GAME }, true))).toBe('Heads-up 100bb, preflop only, open 2.5bb, 3-bet 3x & allin, 4-bet 2.3x');
  expect(nameOf(sized({ spot: NEW_SPOT }))).toBe('Qs7h2d, BB vs BTN, pot 5.5bb, 97.5bb behind, bets 33% & 75%, raises 60%');
  // Amounts are in big blinds, whatever they were typed in.
  const game = { stacks: [3000, 1500, 1500, 800], blinds: [40, 100] as [number, number], ante: 12.5, bb_ante: 100 };
  expect(nameOf(sized({ game, rake: { percent: 5, cap: 300, no_flop_no_drop: true } }))).toBe(
    '4-max 30-15-15-8bb, SB 0.4, ante 0.125 each, BB ante 1, rake 5% cap 3bb, open 2.5bb, 3 to the flop, bets 33% & 75%');
  const icm = { payouts: [50, 30, 20], others: [], field: [], bounties: [5, 5] };
  const tournament = sized({ game: NEW_GAME, icm }, true);
  tournament.preflop.limp = 'none';
  expect(nameOf(tournament)).toContain('preflop only, ICM 50-30-20, bounties, no limps, open 2.5bb');
  // They can be names of files as they are, also with a number.
  for (const c of [sized({ game }), sized({ spot: NEW_SPOT }), tournament]) {
    expect(freeName(nameOf(c), new Set())).toBe(nameOf(c));
    expect(freeName(nameOf(c), new Set([nameOf(c)]))).toBe(`${nameOf(c)} (2)`);
  }
});

test('a solve can end before the flop', () => {
  const c = sized({ game: { ...NEW_GAME, stacks: [40, 40, 40] } });
  expect(startOf(c)).toBe('hand');
  const whole = spotKey(c);
  setStart(c, 'preflop');
  expect([startOf(c), c.game!.stacks.length]).toEqual(['preflop', 3]);
  expect(spotKey(c)).not.toBe(whole);
  // What comes after the flop makes no difference then.
  const other = structuredClone(c);
  other.postflop.bet = ['100%'];
  expect(spotKey(other)).toBe(spotKey(c));
  const shown = describeConfig(c);
  expect(streetsOf(shown)).toEqual([0]);
  expect(isTable(shown)).toBe(false);
  setStart(c, 'hand');
  expect(spotKey(c)).toBe(whole);
  setStart(c, 'preflop');
  setStart(c, 'spot');
  expect([startOf(c), c.preflop.only]).toEqual(['spot', undefined]);
});

test('names can be names of files', () => {
  expect(freeName('.a/b: "c" ', new Set())).toBe('a-b- -c-');
  expect(freeName('a', new Set(['a', 'a (2)']))).toBe('a (3)');
  const long = freeName('·'.repeat(100), new Set(['·'.repeat(60)]));
  expect(new TextEncoder().encode(long).length).toBeLessThanOrEqual(120);
  expect(long.endsWith(' (2)')).toBe(true);
});

test('exploitability is told in bb/100 for whole hands, else in % of the pot', () => {
  const game = { stacks: [3000, 1500, 1500, 800], blinds: [50, 100] as [number, number], ante: 10, bb_ante: 100 };
  // 1.5 + 0.4 + 1 bb are in the middle. 1% of that per hand is 2.9 bb in 100 hands.
  expect(lossUnit(config({ game }))).toEqual({ unit: 'bb/100', rate: 2.9 });
  expect(lossUnit(config({ game, icm: { payouts: [1], others: [], field: [], bounties: [] } })).rate).toBe(1);
  expect(lossUnit(config({ spot: NEW_SPOT }))).toEqual({ unit: '% of the pot', rate: 1 });
});
