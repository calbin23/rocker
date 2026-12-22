// My hand: the solve that answers for a table. It covers the whole hand, from the first action to the river.
import { blindsInBb, fmtStacks, num } from './poker';
import type { Draft } from './roker/wire';
import type { LibraryEntry, StoredConfig, TableForm } from './types';

/** A solve of a whole table: from the first action on, everybody with any two cards. */
export const isTable = (c: Pick<StoredConfig, 'board'>): boolean => !c.board;

const seatStacks = (f: Pick<TableForm, 'players' | 'stackMode' | 'stack' | 'stacks'>): number[] =>
  f.stackMode === 'perSeat' ? f.stacks.slice(0, f.players).map(Number) : Array(f.players).fill(Number(f.stack));

/** Saved solves of the table in the form, the most complete one first. */
export function tableSolves(solves: LibraryEntry[], f: TableForm): LibraryEntry[] {
  const near = (a: number, b: number) => Math.abs(a - b) < 1e-6;
  const stacks = seatStacks(f), { sb, bb, ante } = blindsInBb(f);
  return solves
    .filter(({ error, config: c }) =>
      // With rake, prizes or an ante of the big blind alone it is another table, which the form cannot describe.
      !error && c && isTable(c) && !c.extras && c.players === f.players && near(c.sb, sb) && near(c.bb, bb) && near(c.ante, ante) &&
      stacks.every((s, i) => near(s, c.stacks[i])))
    .sort((a, b) => b.nodes - a.nodes || b.iterations - a.iterations);
}

// Trees up to this size get good in a minute or two. A bigger one is refused, and the next, simpler
// settings are tried. Every solve is saved, and 100,000 nodes take about 300 MB.
const NODES = 200_000;

/** A solve to start: roker fills in what is missing of the settings. */
export interface TableSolve {
  label: string;
  config: Draft;
  maxNodes?: number; // refuse a bigger tree
}

/** Ways to solve a table, best first. */
export function tableSettings(f: TableForm): TableSolve[] {
  const stacks = seatStacks(f), { sb, bb, ante } = blindsInBb(f), n = f.players;
  const label = `${n === 2 ? 'Heads-up' : `${n}-max`} ${fmtStacks(stacks)}${ante ? `, ante ${num(ante * n, 3)}` : ''}`;
  const open = Math.max(...stacks) <= 30 ? '2x' : '2.5x', reraise = ['3x', 'allin'];
  /** `raises` before the flop, bets and raises of a street after it, and the most players who see a flop. */
  const way = (bets: string[], raises: number, street: number, flop: number): TableSolve => {
    const fourBet = raises >= 3 ? ['2.5x', 'allin'] : [];
    return {
      label, maxNodes: NODES,
      config: {
        game: { stacks, blinds: [sb, bb], ante, bb_ante: 0 },
        preflop: {
          limp: 'sb', open: [open, 'allin'], '3bet': reraise, '3bet_oop': reraise, '4bet': fourBet, '4bet_oop': fourBet, '5bet': [],
          allin_threshold: 1, allin_below: 0, max_flop_players: Math.min(flop, n), cold_call_raises: 99,
        },
        postflop: {
          bet: [...bets, 'allin'], raise: street > 1 ? ['2.5x', 'allin'] : [], max_raises: street - 1, allin_threshold: 1, allin_spr: 0,
        },
        solve: { max_deals: n <= 3 ? 4_000_000 : 6_000_000 },
      },
    };
  };
  const ways = [
    // With three on a flop, trees of more players are far too big, and already counting them takes a while.
    ...(n <= 4 ? [way(['33%', '75%'], 3, 2, 3), way(['50%'], 3, 2, 3)] : []),
    way(['50%'], 3, 2, 2), way(['50%'], 3, 1, 2), way(['50%'], 2, 2, 2), way(['50%'], 2, 1, 2),
  ];
  // The last one has to do, however big it is.
  return ways.map((w, i) => (i < ways.length - 1 ? w : { ...w, maxNodes: undefined }));
}
