// The solve that is being set up. It survives going to another page and closing the window, and roker's other
// interface goes on with the same one.

import type { Config } from '../roker/wire';

const PLACE = 'draft';

export interface Draft {
  name: string;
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

  set(name: string, config: Config): void {
    this.current = { name, config, compact: !config.game };
    this.keep();
  }

  keep(): void {
    localStorage.setItem(PLACE, JSON.stringify(this.current));
  }
}

export const draft = new Desk();

/** A name like the given one that is not taken yet. */
export function freeName(wanted: string, taken: string[]): string {
  if (!taken.includes(wanted)) return wanted;
  const base = wanted.replace(/ \d+$/, '');
  for (let i = 2; ; i++) {
    if (!taken.includes(`${base} ${i}`)) return `${base} ${i}`;
  }
}
