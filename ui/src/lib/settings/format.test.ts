import { expect, test } from 'vitest';
import { bytes, count, percent } from './format';

test('percentages that are not quite nothing or all do not look like it', () => {
  expect(percent(0)).toBe('0%');
  expect(percent(0.0004)).toBe('<0.1%');
  expect(percent(0.123)).toBe('12.3%');
  expect(percent(0.9996)).toBe('>99.9%');
  expect(percent(1)).toBe('100%');
  expect(percent(0.3, 0)).toBe('30%');
});

test('large numbers are short', () => {
  expect([999, 12_345, 2_795_266].map(count)).toEqual(['999', '12.3k', '2.8M']);
  expect([5456, 2_902_926, 1.27 * 1024 ** 3].map(bytes)).toEqual(['5.3 KB', '2.8 MB', '1.27 GB']);
});
