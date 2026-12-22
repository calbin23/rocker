// Kinds of flops.

import { RANKS, SUITS } from './cards';

export const TEXTURES = ['Rainbow', 'Two-tone', 'Monotone', 'Paired', 'Trips', 'Connected'];
export const HIGH_CARDS = ['Ace', 'King', 'Queen', 'Jack', 'Ten', 'Nine or lower'];

const height = (card: string) => 14 - RANKS.indexOf(card[0]);

/** The highest card first. */
export function sortFlop(cards: string[]): string[] {
  return [...cards].sort((a, b) => height(b) - height(a) || SUITS.indexOf(a[1]) - SUITS.indexOf(b[1]));
}

/** Compares flops whose cards are sorted, high ones first. */
export function compareFlops(a: string[], b: string[]): number {
  for (let i = 0; i < 3; i++) if (a[i][0] !== b[i][0]) return height(b[i]) - height(a[i]);
  return 0;
}

export function flopHigh(cards: string[]): string {
  const top = Math.max(...cards.map(height));
  return HIGH_CARDS[Math.min(14 - top, 5)];
}

/** Everything that is true of a flop. */
export function flopTextures(cards: string[]): string[] {
  const suits = new Set(cards.map((c) => c[1])).size;
  const ranks = [...new Set(cards.map(height))].sort((a, b) => b - a);
  const kinds = [['Monotone', 'Two-tone', 'Rainbow'][suits - 1]];
  if (ranks.length === 2) kinds.push('Paired');
  if (ranks.length === 1) kinds.push('Trips');
  // A straight is possible with two cards from the hand; the ace also counts below the two.
  const low = ranks.map((r) => (r === 14 ? 1 : r));
  const spread = (list: number[]) => Math.max(...list) - Math.min(...list);
  if (ranks.length === 3 && Math.min(spread(ranks), spread(low)) <= 4) kinds.push('Connected');
  return kinds;
}
