import { expect, test } from 'vitest';
import { actionColors, drawOrder } from './colors';
import type { ActionKind } from './types';

const options = (...kinds: ActionKind[]) => kinds.map((kind) => ({ kind }));
const light = (hex: string) => [1, 3, 5].reduce((sum, i) => sum + parseInt(hex.slice(i, i + 2), 16), 0);

test('larger bets are darker, whatever else can be done', () => {
  for (let n = 1; n <= 6; n++) {
    const raises = Array<ActionKind>(n).fill('raise');
    const [fold, call, ...reds] = actionColors(options('fold', 'call', ...raises));
    expect([fold, call]).toEqual(['var(--fold)', 'var(--call)']);
    expect(reds).toHaveLength(n);
    for (let i = 1; i < n; i++) expect(light(reds[i])).toBeLessThan(light(reds[i - 1]));
  }
});

test('the largest bet is drawn first', () => {
  expect(drawOrder(options('fold', 'call', 'raise', 'allin'))).toEqual([3, 2, 1, 0]);
});
