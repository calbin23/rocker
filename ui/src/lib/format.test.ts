import { expect, test } from 'vitest';
import { bytes, count, duration, estimate, exploitable, percent, value, when } from './format';

test('percentages that are not quite nothing or all do not look like it', () => {
  expect(percent(0)).toBe('0%');
  expect(percent(0.0004)).toBe('<0.1%');
  expect(percent(0.123)).toBe('12.3%');
  expect(percent(0.9996)).toBe('>99.9%');
  expect(percent(1)).toBe('100%');
  expect(percent(0.3, 0)).toBe('30%');
});

test('small exploitability gets one more decimal', () => {
  expect([3.84, 0.3, 0.0846, 0.0004].map(exploitable)).toEqual(['3.84%', '0.30%', '0.085%', '<0.001%']);
});

test('values have no negative zero', () => {
  expect(value(-0.001)).toBe('0.00');
  expect(value(-0.01)).toBe('-0.01');
  expect(value(0.1234, 'prize')).toBe('0.123');
  expect(value(12.345, 'prize')).toBe('12.35');
  expect(value(null)).toBe('–');
});

test('estimates have the decimals that their error allows', () => {
  expect(estimate(0.09812, 0.0049)).toEqual(['0.098', '± 0.005']);
  expect(estimate(-1.234, 0.21)).toEqual(['-1.2', '± 0.2']);
  expect(estimate(-0.0001, 0.02)).toEqual(['0.00', '± 0.02']);
  expect(estimate(1.5, 0)).toEqual(['1.50', '']);
});

test('large numbers are short', () => {
  expect([999, 12_345, 2_795_266].map(count)).toEqual(['999', '12.3k', '2.8M']);
  expect([5456, 2_902_926, 1.27 * 1024 ** 3].map(bytes)).toEqual(['5.3 KB', '2.8 MB', '1.27 GB']);
});

test('times are told in two units at most', () => {
  expect([0.25, 59.6, 200, 3900].map(duration)).toEqual(['0.3s', '1m 00s', '3m 20s', '1h 05m']);
  const now = new Date(2026, 5, 15, 12, 0).getTime();
  const ago = (seconds: number) => when(now / 1000 - seconds, now);
  expect(ago(20)).toBe('just now');
  expect(ago(600)).toBe('10 min ago');
  expect(ago(7200)).toBe('today, 10:00');
  expect(ago(86400)).toBe('14 Jun, 12:00');
  expect(ago(86400 * 365)).toBe('15 Jun 2025, 12:00');
});
