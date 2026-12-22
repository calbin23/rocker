import { expect, test } from 'vitest';
import { completion } from './jobs';
import type { JobInfo } from './types';

const job = (more: Partial<JobInfo>) =>
  completion({ phase: 'solving', seconds: 10, steps: 100, engine: 'sampling', ...more } as JobInfo);

test('the limit that comes first tells how far a solve is', () => {
  expect(job({ time_limit: 40 })).toBeCloseTo(0.25);
  expect(job({ time_limit: 40, step_limit: 200 })).toBeCloseTo(0.5);
  expect(job({ time_limit: 5 })).toBe(1);
  // More than two thirds of the iterations are left at three times the target.
  expect(job({ engine: 'exact16', target: 0.1, exploitability: 0.3 })).toBeCloseTo(3 ** (-1 / 1.5));
});

test('some solves cannot tell', () => {
  expect(job({})).toBeNull();
  expect(job({ phase: 'preparing', time_limit: 40 })).toBeNull();
});
