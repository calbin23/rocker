// How far the solver is.

import type { JobInfo } from './types';

export function phaseName(job: JobInfo): string {
  return {
    queued: 'waiting',
    preparing: 'preparing',
    solving: 'solving',
    testing: 'testing',
    saving: 'storing',
  }[job.phase];
}

/** Part of the way to whichever limit comes first, if there is a way to tell. */
export function completion(job: JobInfo): number | null {
  if (job.phase !== 'solving') return null;
  const parts: number[] = [];
  if (job.time_limit) parts.push(job.seconds / job.time_limit);
  if (job.step_limit && job.engine === 'sampling') parts.push(job.steps / job.step_limit);
  if (job.target && job.exploitability) {
    // Exploitability falls roughly with the power of 1.5 of the iterations, from about 100% of
    // the pot; this turns it into something that grows evenly with time.
    const way = (percent: number) => (100 / Math.max(percent, 1e-6)) ** (1 / 1.5);
    parts.push(way(job.exploitability) / way(job.target));
  }
  return parts.length > 0 ? Math.min(Math.max(...parts, 0), 1) : null;
}
