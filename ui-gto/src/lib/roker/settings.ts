// What the pages show of a configuration, and what tells one from another.
import { actingOrder, num, positionLabels, splitCards } from '../poker';
import { seatNames } from '../settings/setup';
import type { StoredConfig } from '../types';
import type { Config } from './wire';

/** Seats of the pages in the order in which roker lists the players: from the flop on, those of a spot. */
export const seatsOf = (players: number, preflop: boolean): number[] => actingOrder(players, preflop ? 0 : 1);

export const bigBlind = (c: Config): number => c.game?.blinds[1] ?? c.spot!.big_blind;

export function describeConfig(c: Config): StoredConfig {
  const bb = bigBlind(c);
  const list = c.game?.stacks ?? c.spot!.stacks;
  const players = list.length;
  const order = seatsOf(players, !!c.game);
  /** From roker's order to the seats. */
  const seated = <T>(xs: T[]): T[] => order.reduce<T[]>((out, seat, i) => ((out[seat] = xs[i]), out), []);
  const extras: string[] = [];
  if (c.rake?.percent) extras.push(`Rake ${num(c.rake.percent)}%${c.rake.cap ? `, at most ${num(c.rake.cap / bb)} bb` : ''}`);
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
    allowLimp: c.preflop.limp === 'all' ? true : c.game && c.preflop.limp === 'sb' ? 'sb' : false,
    positions: c.spot ? seated(seatNames(c.spot)) : positionLabels(players),
    ...(c.game && c.preflop.max_flop_players < players ? { maxFlopPlayers: c.preflop.max_flop_players } : {}),
    ...(extras.length ? { extras } : {}),
  };
}

/** Everything that tells one spot from another; not how long or how exactly it is solved. */
export function spotKey(c: Config): string {
  // A spot that starts after the flop does not use the sizes before it.
  return JSON.stringify([c.game, c.spot, c.icm, c.rake, c.game && c.preflop, c.postflop, c.abstraction]);
}

const bytes = (s: string) => new TextEncoder().encode(s).length;

/** A name that roker accepts and that is not taken: at most 120 bytes, and without what file names cannot have. */
export function freeName(wanted: string, taken: Set<string>): string {
  const clean = wanted.replace(/[\u0000-\u001f\u007f/\\:*?"<>|]/g, '-').trim().replace(/^\.+/, '').trim() || 'solve';
  for (let i = 1; ; ++i) {
    const end = i === 1 ? '' : ` ${i}`;
    let start = clean;
    while (bytes(start + end) > 120) start = [...start].slice(0, -1).join('').trimEnd();
    if (!taken.has(start + end)) return start + end;
  }
}
