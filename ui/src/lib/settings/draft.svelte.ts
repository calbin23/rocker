// The solve that is being set up. It survives going to another page and closing the window.

import type { Config } from '../roker/wire';

const PLACE = 'draft';

export interface Draft {
  config: Config;
  /** Keep only the strategies once the solve has finished. */
  compact: boolean;
}

function stored(): Draft | null {
  try {
    const draft = JSON.parse(localStorage.getItem(PLACE) ?? 'null');
    return draft?.config?.solve ? draft : null;
  } catch {
    return null;
  }
}

class Desk {
  current = $state<Draft | null>(stored());

  set(config: Config): void {
    this.current = { config, compact: !config.game };
    this.keep();
  }

  keep(): void {
    if (this.current) localStorage.setItem(PLACE, JSON.stringify(this.current));
  }
}

export const draft = new Desk();
