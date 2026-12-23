import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { TooLarge, api } from './api';
import type { TableSolve } from './hand';
import { nameOf } from './roker/settings';
import { roker, type Checked, type Config, type Entry, type Status } from './roker/wire';
import type { NodeResponse } from './types';

const sizes = { flop: {}, turn: {}, river: {}, multiway: {} };
const config = (players = 2, postflop = {}): Config => ({
  spot: {
    board: 'Ks 7h 2d', pot: 5.5, stacks: Array<number>(players).fill(97.5), big_blind: 1,
    ranges: Array<string>(players).fill('22+'), names: ['BB', 'CO', 'BTN'].slice(0, players),
  },
  preflop: {} as Config['preflop'],
  postflop: { bet: ['33%'], raise: ['60%'], max_raises: 1, allin_threshold: 0.67, allin_spr: 1.5, ...sizes, ...postflop },
  abstraction: {},
  solve: { engine: 'auto', target: 0.3, sampling_target: 0, max_iterations: 1000, max_deals: 0, time: 1800, threads: 0, checkpoint: 300, max_memory: 0, seed: 1 },
});

// Raise, call, a flop, check, and the other player has to act.
const node = {
  at: 7, path: ['1', '2', 'Ks7h2d', '0'], board: ['Ks', '7h', '2d'],
  history: [{ kind: 'action', pathIndex: 0 }, { kind: 'action', pathIndex: 1 }, { kind: 'card', pathIndex: 2 }, { kind: 'action', pathIndex: 3 }],
} as NodeResponse;

const entry = (name: string, c: Config, more: Partial<Entry> = {}): Entry => ({
  name, title: '', players: [], unit: 'bb', engine: 'exact16', resumable: false, steps: 100, seconds: 10, saved: 1, size: 1, nodes: 1,
  exploitability: 0.29, gains: null, job: null, error: null, warning: null, config: c, ...more,
});

let stored: Entry[], queue: string[], fits: boolean;
const start = vi.spyOn(roker, 'start'), goOn = vi.spyOn(roker, 'goOn'), spot = vi.spyOn(roker, 'spot');
beforeEach(() => {
  [stored, queue, fits] = [[], [], true];
  spot.mockResolvedValue({ config: config() });
  start.mockImplementation(async (name) => (queue.push(name), null));
  goOn.mockImplementation(async (name) => (queue.push(name), null));
  vi.spyOn(roker, 'solves').mockImplementation(async () => stored);
  vi.spyOn(roker, 'status').mockImplementation(async () => ({ threads: 1, folder: '', jobs: queue.map((name) => ({ name })) }) as Status);
  vi.spyOn(roker, 'check').mockImplementation(async () => ({ forecast: { fits, decisions: [1, 1, 1, 1], table_bytes: 24 * 2 ** 30, limit_bytes: 8 * 2 ** 30 } }) as Checked);
});
afterEach(() => vi.clearAllMocks());

test('a spot is solved exactly, and only its strategies are kept', async () => {
  expect(await api.spot('hand', node)).toMatchObject({ stored: false, problem: '' });
  const answer = await api.solveSpot('hand', node);
  expect(answer).toEqual({ name: nameOf(config()), path: ['0'], queued: false });
  expect(spot).toHaveBeenLastCalledWith('hand', 7, node.board);
  const [, sent, compact] = start.mock.lastCall!;
  // The time was meant for random deals.
  expect([sent.solve.engine, sent.solve.time, sent.solve.target, compact]).toEqual(['exact', 0, 0.3, true]);
});

test('what is solved already is opened', async () => {
  stored = [entry('rough', config(), { engine: 'sampling', steps: 1e9, seconds: 1e9 }), entry('mine', config())];
  expect((await api.spot('hand', node)).stored).toBe(true);
  expect(await api.solveSpot('hand', node)).toEqual({ name: 'mine', path: ['0'], queued: false });
  expect(start).not.toHaveBeenCalled();
  // Other ranges make another spot.
  spot.mockResolvedValue({ config: { ...config(), spot: { ...config().spot!, ranges: ['22+', '33+'] } } });
  expect((await api.spot('hand', node)).stored).toBe(false);
});

test('one that was stopped goes on', async () => {
  stored = [entry('mine', config(), { exploitability: 2, resumable: true })];
  expect((await api.spot('hand', node)).stored).toBe(false);
  expect((await api.solveSpot('hand', node)).name).toBe('mine');
  expect(goOn).toHaveBeenCalledWith('mine', { target: 0.3, steps: 1000 });
});

test('it waits for other solves', async () => {
  queue = ['another'];
  expect((await api.solveSpot('hand', node)).queued).toBe(true);
});

test('what cannot be solved says why', async () => {
  fits = false;
  const refused = await api.solveSpot('hand', node).catch((e: unknown) => e);
  expect(refused).toBeInstanceOf(TooLarge);
  expect((refused as TooLarge).message).toContain('24.0 GB');
  expect((refused as TooLarge).config.solve.engine).toBe('exact');
  spot.mockResolvedValue({ config: config(3) });
  expect((await api.spot('hand', node)).problem).toContain('two players');
  await expect(api.solveSpot('hand', node)).rejects.toThrow('two players');
  expect(start).not.toHaveBeenCalled();
});

test('with sizes for betting into the last aggressor it opens at the start of the street', async () => {
  spot.mockResolvedValue({ config: config(2, { donk: [] }) });
  expect((await api.solveSpot('hand', node)).path).toEqual([]);
});

// Raise and call, and the solve ends before the flop.
const end = { at: 3, path: ['1', '1'], board: [] as string[], history: node.history.slice(0, 2) } as NodeResponse;

test('a solve that ends before the flop goes on from any flop', async () => {
  expect(await api.solveSpot('pre', end, ['2d', 'Ks', '7h'])).toEqual({ name: nameOf(config()), path: [], queued: false });
  // Whichever order the cards were picked in, it is the same flop.
  expect(spot).toHaveBeenLastCalledWith('pre', 3, ['Ks', '7h', '2d']);
  const [, sent, compact] = start.mock.lastCall!;
  expect([sent.solve.engine, sent.solve.time, compact]).toEqual(['exact', 0, true]);
});

test('a flop with three players is solved with random deals', async () => {
  const rough = config(3);
  rough.solve.max_deals = 1000;
  spot.mockResolvedValue({ config: rough });
  expect((await api.spot('pre', end, ['Ks', '7h', '2d'])).problem).toBe('');
  await api.solveSpot('pre', end, ['Ks', '7h', '2d']);
  const [, sent, compact] = start.mock.lastCall!;
  // The limits were for the solve before the flop. This one can go on later, so all of it is kept.
  expect([sent.solve.engine, sent.solve.time, sent.solve.max_deals, compact]).toEqual(['sampling', 0, 0, false]);
});

test('a check that did not work out leaves the solve as it is', async () => {
  const solved = entry('hand', config(3), { engine: 'sampling', steps: 1e9, seconds: 1e9, warning: 'no room' });
  vi.spyOn(roker, 'details').mockResolvedValue({ ...solved, result: null });
  await api.libraryLoad('hand');
  const status = await api.status();
  expect([status.state, status.error]).toEqual(['done', '']);
  expect(status.accuracy).toMatchObject({ state: 'error', error: 'no room', gain: null });
});

test('sampled solves go on to the target of their settings', async () => {
  const wanted = { ...config(3), solve: { ...config().solve, engine: 'sampling' as const, sampling_target: 1, time: 0 } };
  const have = (exploitability: number | null) => (stored = [entry('mine', wanted, { engine: 'sampling', resumable: true, seconds: 400, exploitability })]);
  vi.spyOn(roker, 'check').mockResolvedValue({ config: wanted, forecast: { fits, decisions: [1, 1, 1, 1] } } as Checked);
  have(2);
  expect(await api.solveTable({ config: wanted } as TableSolve)).toBe('mine');
  // Without a time limit: five minutes are only the default where nothing else ends a solve.
  expect(goOn).toHaveBeenCalledWith('mine', { target: 1 });
  goOn.mockClear();
  queue = [];
  have(0.9);
  expect(await api.solveTable({ config: wanted } as TableSolve)).toBe('mine');
  expect(goOn).not.toHaveBeenCalled();
});

test('the status tells how far it is to the target', async () => {
  const c = config(3);
  Object.assign(c.solve, { engine: 'sampling', sampling_target: 1, time: 0 });
  vi.spyOn(roker, 'details').mockResolvedValue({ ...entry('hand', c, { engine: 'sampling', seconds: 100, exploitability: 2 }), result: null });
  await api.libraryLoad('hand');
  // Half of it takes four times as long.
  expect(await api.status()).toMatchObject({ state: 'stopped', exploitability: 2, target: 1, progress: 0.25 });
});
