// Cards, and the grid of the 169 kinds of starting hands.

import type { Terms } from './types';

export const RANKS = 'AKQJT98765432';
export const SUITS = 'shdc';
export const SUIT_NAMES: Record<string, string> = { s: 'spades', h: 'hearts', d: 'diamonds', c: 'clubs' };
export const SUIT_SIGNS: Record<string, string> = { s: '♠', h: '♥', d: '♦', c: '♣' };
export const STREETS = ['Preflop', 'Flop', 'Turn', 'River'];
/** Marks combos that share a card with the board. */
export const IMPOSSIBLE = 255;

/** Combos and names as the solver numbers them. */
export let terms: Terms = { combos: [], classes: [], combo_class: [], made: [], draws: [] };
/** Combos of every class. */
export let classCombos: number[][] = [];
let classIndex = new Map<string, number>();

export function setTerms(t: Terms): void {
  terms = t;
  classCombos = t.classes.map(() => []);
  t.combo_class.forEach((c, combo) => classCombos[c].push(combo));
  classIndex = new Map(t.classes.map((name, i) => [name, i]));
}

/** Name of the hands in a cell of the grid: pairs on the diagonal, suited hands above it. */
export function cellName(row: number, col: number): string {
  if (row === col) return RANKS[row] + RANKS[row];
  return row < col ? `${RANKS[row]}${RANKS[col]}s` : `${RANKS[col]}${RANKS[row]}o`;
}

/** Classes in the order of the grid, row by row. */
export function gridClasses(): number[] {
  const cells = Array.from({ length: 169 }, (_, i) => cellName(Math.floor(i / 13), i % 13));
  return cells.map((name) => classIndex.get(name)!);
}

/** `Ks7h2d` as a list of cards; anything that is not a card is left out. */
export function splitCards(text: string): string[] {
  const cards = text.match(/[2-9TJQKA][shdc]/gi) ?? [];
  return cards.map((c) => c[0].toUpperCase() + c[1].toLowerCase());
}

/** All 52 cards, suit by suit from the ace down. */
export const DECK: string[] = [...SUITS].flatMap((s) => [...RANKS].map((r) => r + s));

/** Cards of a combo name such as `AhKs`. */
export function comboCards(combo: number): [string, string] {
  const name = terms.combos[combo];
  return [name.slice(0, 2), name.slice(2)];
}

/** Random cards that are not among `dead`. */
export function dealRandom(count: number, dead: string[], random: () => number = Math.random): string[] {
  const left = DECK.filter((c) => !dead.includes(c));
  return Array.from({ length: count }, () => left.splice(Math.floor(random() * left.length), 1)[0]);
}
