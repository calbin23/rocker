// What the pages show of a configuration, and what tells one from another.
import { actingOrder, num, positionLabels, splitCards } from '../poker';
import { seatNames } from '../settings/setup';
import type { StoredConfig } from '../types';
import type { Config } from './wire';

/** Seats of the pages in the order in which roker lists the players: from the flop on, those of a spot. */
export const seatsOf = (players: number, preflop: boolean): number[] => actingOrder(players, preflop ? 0 : 1);

export const bigBlind = (c: Config): number => c.game?.blinds[1] ?? c.spot!.big_blind;

/** What is in the middle when the first player acts, in big blinds. */
export function firstPot(c: Config): number {
  if (c.spot) return c.spot.pot / c.spot.big_blind;
  const { blinds, ante, bb_ante, stacks } = c.game!;
  return (blinds[0] + blinds[1] + ante * stacks.length + bb_ante) / blinds[1];
}

/**
 * How exploitability is told: roker counts in % of the pot, which says little before the flop, where players
 * think in big blinds per 100 hands. `rate`: how many of the unit are 1% of the pot.
 */
export const lossUnit = (c: Config): { unit: string; rate: number } =>
  c.game && !c.icm ? { unit: 'bb/100', rate: firstPot(c) } : { unit: '% of the pot', rate: 1 };

export function describeConfig(c: Config): StoredConfig {
  const bb = bigBlind(c);
  const list = c.game?.stacks ?? c.spot!.stacks;
  const players = list.length;
  const order = seatsOf(players, !!c.game);
  /** From roker's order to the seats. */
  const seated = <T>(xs: T[]): T[] => order.reduce<T[]>((out, seat, i) => ((out[seat] = xs[i]), out), []);
  const extras: string[] = [];
  if (c.rake?.percent) extras.push(`Rake ${num(c.rake.percent)}%${c.rake.cap ? `, at most ${num(c.rake.cap / bb)} bb` : ''}`);
  if (c.game?.empty?.length) extras.push(`Nobody in the ${c.game.empty.join(' and ')}`);
  if (c.game?.bb_ante) extras.push(`BB ante ${num(c.game.bb_ante / bb, 3)}`);
  if (c.icm) extras.push(`ICM, ${c.icm.payouts.length} prize${c.icm.payouts.length === 1 ? '' : 's'}`);
  if (c.icm?.bounties?.some((x) => x > 0)) extras.push('Bounties');
  return {
    players,
    sb: c.game ? c.game.blinds[0] / bb : 0.5,
    bb: 1,
    ante: (c.game?.ante ?? 0) / bb,
    stacks: seated(list.map((x) => x / bb)),
    board: splitCards(c.spot?.board ?? '').join(''),
    pot: (c.spot?.pot ?? 0) / bb,
    firstPot: firstPot(c),
    allowLimp: c.preflop.limp === 'all' ? true : c.game && c.preflop.limp === 'sb' ? 'sb' : false,
    positions: c.spot ? seated(seatNames(c.spot)) : positionLabels(players),
    ...(c.game && c.preflop.only ? { preflopOnly: true } : {}),
    ...(c.game && c.preflop.max_flop_players < players ? { maxFlopPlayers: c.preflop.max_flop_players } : {}),
    ...(extras.length ? { extras } : {}),
  };
}

/** Everything that tells one spot from another; not how long or how exactly it is solved. */
export function spotKey(c: Config): string {
  // A spot that starts after the flop does not use the sizes before it.
  // And one that ends before it does not use what comes after.
  const later = c.game && c.preflop.only ? [] : [c.postflop, c.abstraction];
  return JSON.stringify([c.game, c.spot, c.icm, c.rake, c.played, c.game && c.preflop, ...later]);
}

const sizes = (what: string, list: string[]) => (list.length ? `${what} ${list.join(' & ')}` : '');

/** The bet sizes from the flop on. Streets can have others of their own. */
export const sizesOf = ({ postflop: p }: Config): string[] =>
  [sizes('bets', p.bet) || 'no bets', (p.max_raises > 0 && sizes('raises', p.raise)) || 'no raises'];

const MAX_NAME = 120; // bytes
const bytes = (s: string) => new TextEncoder().encode(s).length;

/** What a solve is called: its settings, the most important ones first, as many as fit. */
export function nameOf(c: Config): string {
  const bb = bigBlind(c), { game, spot, rake, icm, preflop: pre } = c;
  const stacks = (game ?? spot!).stacks.map((s) => num(s / bb)), n = stacks.length;
  const table = `${stacks.every((s) => s === stacks[0]) ? stacks[0] : stacks.join('-')}bb`;
  const parts: string[] = [];
  if (game) {
    parts.push(`${n === 2 ? 'Heads-up' : `${n}-max`} ${table}`);
    if (pre.only) parts.push('preflop only');
    if (game.blinds[0] / bb !== 0.5) parts.push(`SB ${num(game.blinds[0] / bb, 3)}`);
    if (game.ante) parts.push(`ante ${num(game.ante / bb, 3)} each`);
    if (game.bb_ante) parts.push(`BB ante ${num(game.bb_ante / bb, 3)}`);
  } else parts.push(splitCards(spot!.board).join(''), seatNames(spot!).join(' vs '), `pot ${num(spot!.pot / bb)}bb`, `${table} behind`);
  if (rake?.percent) parts.push(`rake ${num(rake.percent)}%${rake.cap === undefined ? '' : ` cap ${num(rake.cap / bb)}bb`}`);
  if (icm) parts.push(`ICM ${icm.payouts.length > 4 ? `${icm.payouts.length} prizes` : icm.payouts.map((x) => num(x)).join('-')}`);
  if (icm?.bounties?.some((x) => x > 0)) parts.push('bounties');
  if (game) {
    parts.push({ none: 'no limps', sb: '', all: 'limps' }[pre.limp], sizes('open', pre.open));
    // The rest of the betting before the flop is what such a solve is about.
    if (pre.only) parts.push(sizes('3-bet', pre['3bet']), sizes('4-bet', pre['4bet']));
    if (n > 2 && pre.max_flop_players < n) parts.push(`${pre.max_flop_players} to the flop`);
  }
  if (!game || !pre.only) parts.push(...sizesOf(c));
  const [first, ...rest] = parts.filter(Boolean);
  let name = first;
  for (const part of rest) {
    const longer = `${name}, ${part}`;
    if (bytes(longer) > MAX_NAME - 5) break; // a number may have to follow
    name = longer;
  }
  return name;
}

/** A name that roker accepts and that is not taken: at most 120 bytes, and without what file names cannot have. */
export function freeName(wanted: string, taken: Set<string>): string {
  const clean = wanted.replace(/[\u0000-\u001f\u007f/\\:*?"<>|]/g, '-').trim().replace(/^\.+/, '').trim() || 'solve';
  for (let i = 1; ; ++i) {
    const end = i === 1 ? '' : ` (${i})`;
    let start = clean;
    while (bytes(start + end) > MAX_NAME) start = [...start].slice(0, -1).join('').trimEnd();
    if (!taken.has(start + end)) return start + end;
  }
}
