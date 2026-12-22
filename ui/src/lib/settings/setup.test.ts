import { expect, test } from 'vitest';
import {
  NEW_GAME,
  NEW_SPOT,
  addSeat,
  complete,
  payoff,
  positions,
  readNumbers,
  readSizes,
  removeSeat,
  setPayoff,
  setPlayers,
  setStart,
  writeSizes,
} from './setup';
import type { Config } from '../roker/wire';

const game = (stacks: number[]) =>
  ({ game: { ...NEW_GAME, stacks }, preflop: {}, postflop: {}, solve: {} }) as unknown as Config;
const spot = () =>
  ({ spot: structuredClone(NEW_SPOT), preflop: {}, postflop: {}, solve: {} }) as unknown as Config;

test('positions have the names that the solver uses', () => {
  const names = [
    'SB BB',
    'BTN SB BB',
    'CO BTN SB BB',
    'HJ CO BTN SB BB',
    'UTG HJ CO BTN SB BB',
    'UTG LJ HJ CO BTN SB BB',
    'UTG UTG1 LJ HJ CO BTN SB BB',
    'UTG UTG1 UTG2 LJ HJ CO BTN SB BB',
  ];
  names.forEach((list, i) => expect(positions(i + 2).join(' ')).toBe(list));
});

test('players come and go in early position', () => {
  const config = game([10, 20, 30, 40]);
  config.icm = { payouts: [2, 1], others: [], field: [], bounties: [1, 2, 3, 4] };
  config.preflop.open_by_position = { CO: ['3bb'], SB: ['4bb'] };
  setPlayers(config, 3);
  expect(config.game!.stacks).toEqual([20, 30, 40]);
  expect(config.icm.bounties).toEqual([2, 3, 4]);
  expect(config.preflop.open_by_position).toEqual({ SB: ['4bb'] });
  setPlayers(config, 5);
  expect(config.game!.stacks).toEqual([20, 20, 20, 30, 40]);
  expect(config.icm.bounties).toEqual([2, 2, 2, 3, 4]);
  config.preflop.open_by_position = { UTG: ['2bb'] };
  setPlayers(config, 3);
  expect(config.preflop.open_by_position).toBeUndefined();
});

test('nothing is left behind that only suits the other kind of start', () => {
  const config = game([10, 20, 30, 40]);
  config.icm = { payouts: [2, 1], others: [], field: [], bounties: [1, 2, 3, 4] };
  config.preflop.open_by_position = { CO: ['3bb'], SB: ['4bb'] };
  setStart(config, 'spot');
  expect([config.game, config.spot!.stacks.length, config.icm.bounties]).toEqual([undefined, 2, [0, 0]]);
  config.solve.engine = 'exact';
  addSeat(config);
  expect(config.solve.engine).toBe('auto');
  setStart(config, 'hand');
  expect([config.spot, config.game!.stacks]).toEqual([undefined, [100, 100]]);
  expect(config.preflop.open_by_position).toEqual({ SB: ['4bb'] });
});

test('a spot has a name, a stack and a range for every seat', () => {
  const config = spot();
  addSeat(config);
  expect(config.spot!.names).toEqual(['BB', 'CO', 'BTN']);
  addSeat(config);
  expect(config.spot!.names).toEqual(['SB', 'BB', 'CO', 'BTN']);
  removeSeat(config, 1);
  const { names, stacks, ranges } = config.spot!;
  expect(names).toEqual(['SB', 'CO', 'BTN']);
  expect([stacks.length, ranges.length]).toEqual([3, 3]);
  for (let i = 0; i < 9; i++) addSeat(config);
  expect(config.spot!.names).toEqual(['SB', 'BB', 'UTG', 'UTG1', 'UTG2', 'LJ', 'HJ', 'CO', 'BTN']);
});

test('seats with names of their own are followed by numbered ones', () => {
  const config = spot();
  config.spot!.names = ['P3', 'me'];
  addSeat(config);
  addSeat(config);
  expect(config.spot!.names).toEqual(['P3', 'me', 'P4', 'P5']);
  config.spot!.names = undefined;
  config.spot!.stacks.length = 2;
  addSeat(config);
  expect(config.spot!.names).toEqual(['OOP', 'IP', 'P3']);
});

test('chips, rake and prizes exclude each other', () => {
  const config = game([10, 10]);
  for (const to of ['icm', 'rake', 'chips'] as const) {
    setPayoff(config, to);
    expect(payoff(config)).toBe(to);
    expect([!!config.icm, !!config.rake]).toEqual([to === 'icm', to === 'rake']);
  }
});

test('sizes are written as they are read', () => {
  expect(readSizes('33%, 75%;1.5x  allin', false)).toEqual(['33%', '75%', '1.5x', 'allin']);
  expect(readSizes('None', true)).toEqual([]);
  expect(readSizes(' ', true)).toBeUndefined();
  expect(readSizes('', false)).toEqual([]);
  for (const sizes of [undefined, [], ['33%'], ['33%', '75%']]) {
    expect(readSizes(writeSizes(sizes), true)).toEqual(sizes);
  }
});

test('lists of numbers contain nothing else', () => {
  expect(readNumbers('50, 30 20')).toEqual([50, 30, 20]);
  expect(readNumbers('')).toEqual([]);
  expect(readNumbers('50, x')).toBeNull();
  expect(readNumbers('-1')).toBeNull();
});

test('re-raises out of position are as in position if nothing else is said', () => {
  const config = game([10, 10]);
  config.preflop['3bet'] = ['3x'];
  expect(complete(config).preflop['3bet_oop']).toEqual(['3x']);
  config.preflop['3bet_oop'] = [];
  expect(complete(config).preflop['3bet_oop']).toEqual([]);
});
