// Colors of actions, players and values. Folding is blue, checking and calling green, and bets and
// raises get darker reds the larger they are; they are always drawn in that order, too.

import type { ActionKind } from './types';

type Rgb = [number, number, number];

const read = (hex: string): Rgb => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as Rgb;
const write = (rgb: Rgb) => `#${rgb.map((x) => Math.round(x).toString(16).padStart(2, '0')).join('')}`;

function mix(a: string, b: string, t: number): string {
  const [x, y] = [read(a), read(b)];
  return write(x.map((v, i) => v + (y[i] - v) * t) as Rgb);
}

const SMALL = '#dd5a52';
const MIDDLE = '#bd383c';
const LARGE = '#962331';

/** Reds for `n` sizes from small to large. */
function reds(n: number): string[] {
  if (n === 1) return ['#cf4a47'];
  if (n === 2) return ['#d9544e', '#a32a35'];
  return Array.from({ length: n }, (_, i) => {
    const t = (2 * i) / (n - 1);
    return t <= 1 ? mix(SMALL, MIDDLE, t) : mix(MIDDLE, LARGE, t - 1);
  });
}

export function isAggressive(kind: ActionKind): boolean {
  return kind === 'bet' || kind === 'raise' || kind === 'allin';
}

/** A color for each option of a decision. Options are listed from the smallest size up. */
export function actionColors(options: { kind: ActionKind }[]): string[] {
  const ramp = reds(options.filter((o) => isAggressive(o.kind)).length);
  let next = 0;
  return options.map((o) => {
    if (o.kind === 'fold') return 'var(--fold)';
    return isAggressive(o.kind) ? ramp[next++] : 'var(--call)';
  });
}

/** Order in which options are drawn: the largest bet first, folding last. */
export function drawOrder(options: { kind: ActionKind }[]): number[] {
  return options.map((_, i) => i).reverse();
}

/** Lines of up to three players. */
export const PLAYER_COLORS = ['var(--player-1)', 'var(--player-2)', 'var(--player-3)'];
