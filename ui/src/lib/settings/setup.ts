// Changes to a configuration that touch more than one setting.

import type { Config, GameConfig, SpotConfig } from '../roker/wire';

/** What is solved: a whole hand, only its betting before the flop, or a spot after it. */
export type Start = 'hand' | 'preflop' | 'spot';

export const startOf = (config: Config): Start => (!config.game ? 'spot' : config.preflop.only ? 'preflop' : 'hand');

export function setStart(config: Config, start: Start): void {
  config.preflop.only = start === 'preflop' || undefined;
  const whole = start !== 'spot';
  // A hand keeps its table when only its end changes.
  if (whole === !!config.game) return;
  config.game = whole ? structuredClone(NEW_GAME) : undefined;
  config.spot = whole ? undefined : structuredClone(NEW_SPOT);
  config.abstraction = {};
  if (config.solve.engine === 'exact') config.solve.engine = 'auto';
  if (config.icm?.bounties) config.icm.bounties = [0, 0];
  if (whole) keepOpenings(config, 2);
}

/** Forgets opening sizes of positions that there are not with so many players. */
function keepOpenings(config: Config, players: number): void {
  const names = positions(players);
  const own = Object.entries(config.preflop.open_by_position ?? {}).filter(([name]) => names.includes(name));
  config.preflop.open_by_position = own.length > 0 ? Object.fromEntries(own) : undefined;
}

/** Names of the seats in the order in which they act before the flop, as the solver has them. */
export function positions(players: number): string[] {
  const names = ['UTG', 'UTG1', 'UTG2', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
  if (players === 2) return ['SB', 'BB'];
  if (players === 6) return ['UTG', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
  if (players === 7) return ['UTG', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
  if (players === 8) return ['UTG', 'UTG1', 'LJ', 'HJ', 'CO', 'BTN', 'SB', 'BB'];
  return names.slice(9 - players);
}

/** Adds or removes players in early position, so that the button and the blinds stay. */
function resized<T>(list: T[], count: number, extra: T): T[] {
  return list.length >= count
    ? list.slice(list.length - count)
    : [...Array<T>(count - list.length).fill(extra), ...list];
}

export function setPlayers(config: Config, count: number): void {
  const game = config.game;
  if (!game) return;
  game.stacks = resized(game.stacks, count, game.stacks[0]);
  if (config.icm?.bounties)
    config.icm.bounties = resized(config.icm.bounties, count, config.icm.bounties[0] ?? 0);
  keepOpenings(config, count);
}

/** Positions in the order in which they act from the flop on. */
const AFTER_FLOP = ['SB', 'BB', 'UTG', 'UTG1', 'UTG2', 'LJ', 'HJ', 'CO', 'BTN'];
/** The same, those first that take part most often. */
const BY_FREQUENCY = ['BTN', 'CO', 'SB', 'BB', 'HJ', 'LJ', 'UTG', 'UTG1', 'UTG2'];

/** Somebody more in a spot: in a free position if the others are named by theirs, else at the end. */
export function addSeat(config: Config): void {
  const spot = config.spot;
  if (!spot || spot.stacks.length >= AFTER_FLOP.length) return;
  const names = seatNames(spot);
  const places = names.map((n) => AFTER_FLOP.indexOf(n));
  const inOrder = places.every((p, i) => p >= 0 && (i === 0 || p > places[i - 1]));
  let name = BY_FREQUENCY.find((n) => !names.includes(n))!;
  let at = places.filter((p) => p < AFTER_FLOP.indexOf(name)).length;
  if (!inOrder) {
    at = names.length;
    for (let i = at + 1; names.includes((name = `P${i}`)); i++);
  }
  names.splice(at, 0, name);
  spot.names = names;
  spot.stacks.splice(at, 0, spot.stacks[at] ?? spot.stacks[at - 1]);
  spot.ranges.splice(at, 0, '22+,A2s+,K9s+,QTs+,JTs,ATo+,KQo');
  config.icm?.bounties?.splice(at, 0, 0);
  // It is only for two.
  if (config.solve.engine === 'exact') config.solve.engine = 'auto';
}

export function removeSeat(config: Config, seat: number): void {
  const spot = config.spot;
  if (!spot) return;
  spot.names = seatNames(spot).filter((_, i) => i !== seat);
  spot.stacks.splice(seat, 1);
  spot.ranges.splice(seat, 1);
  config.icm?.bounties?.splice(seat, 1);
}

export function seatNames(spot: SpotConfig): string[] {
  if (spot.names && spot.names.length === spot.stacks.length) return [...spot.names];
  return spot.stacks.length === 2 ? ['OOP', 'IP'] : spot.stacks.map((_, i) => `P${i + 1}`);
}

export const NEW_GAME: GameConfig = { stacks: [100, 100], blinds: [0.5, 1], ante: 0, bb_ante: 0 };

export const NEW_SPOT: SpotConfig = {
  board: 'Qs 7h 2d',
  pot: 5.5,
  stacks: [97.5, 97.5],
  names: ['BB', 'BTN'],
  ranges: [
    '99-22,AJs-A2s,K9s+,Q9s+,J8s+,T8s+,97s+,86s+,75s+,64s+,54s,AJo-A9o,KTo+,QTo+,JTo',
    '22+,A2s+,K5s+,Q8s+,J8s+,T8s+,97s+,87s,76s,65s,54s,A8o+,KTo+,QTo+,JTo',
  ],
  big_blind: 1,
};

export type Payoff = 'chips' | 'rake' | 'icm';

export function payoff(config: Config): Payoff {
  return config.icm ? 'icm' : config.rake ? 'rake' : 'chips';
}

export function setPayoff(config: Config, to: Payoff): void {
  config.icm = to === 'icm' ? (config.icm ?? { payouts: [50, 30, 20], others: [], field: [] }) : undefined;
  config.rake = to === 'rake' ? (config.rake ?? { percent: 5, cap: 3, no_flop_no_drop: true }) : undefined;
}

/** Sizes as they are typed: `33%, 75%`. Nothing at all can mean "as elsewhere", and `none` no size. */
export function readSizes(text: string, optional: boolean): string[] | undefined {
  const items = text.split(/[,;\s]+/).filter((s) => s !== '');
  if (items.length === 0) return optional ? undefined : [];
  return items.length === 1 && /^(none|-)$/i.test(items[0]) ? [] : items;
}

export function writeSizes(sizes: string[] | undefined): string {
  if (sizes === undefined) return '';
  return sizes.length === 0 ? 'none' : sizes.join(', ');
}

/** `50, 30, 20` as numbers, or null if something else is in it. */
export function readNumbers(text: string): number[] | null {
  const items = text.split(/[,;\s]+/).filter((s) => s !== '');
  const numbers = items.map(Number);
  return numbers.every((n) => Number.isFinite(n) && n >= 0) ? numbers : null;
}

/** What is sent to roker: a re-raise size that is left out for players out of position would become its default. */
export function complete(config: Config): Config {
  const { preflop } = config;
  return { ...config, preflop: { ...preflop, '3bet_oop': preflop['3bet_oop'] ?? preflop['3bet'] } };
}
