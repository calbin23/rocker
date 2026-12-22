// What the solver is doing, asked for again and again: often while it works, rarely otherwise.

import { ApiError, api, reason } from './api';
import type { Status } from './types';

class Watch {
  status = $state.raw<Status | null>(null);
  /** Set while the solver does not answer. */
  problem = $state('');
  /** Counts the jobs that have ended or begun, so that lists know when to look again. */
  changes = $state(0);
  private timer = 0;

  start(): () => void {
    const look = () => void this.look();
    document.addEventListener('visibilitychange', look);
    look();
    return () => {
      clearTimeout(this.timer);
      document.removeEventListener('visibilitychange', look);
    };
  }

  async look(): Promise<void> {
    clearTimeout(this.timer);
    if (document.hidden) return;
    try {
      const status = await api.status();
      const names = (s: Status | null) => s?.jobs.map((j) => `${j.name} ${j.job.phase}`).join('\n');
      if (names(status) !== names(this.status) || this.problem) this.changes += 1;
      this.status = status;
      this.problem = '';
    } catch (e) {
      if (e instanceof ApiError && e.status !== 0) console.error(e);
      this.problem = reason(e);
    }
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => void this.look(), this.status?.jobs.length ? 700 : 4000);
  }
}

export const watch = new Watch();
