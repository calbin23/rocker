// Settings kept under a name, in the browser.
import type { Config } from '../roker/wire';

const KEY = 'roker-gto.settings.v2';

export interface SavedPreset {
  name: string;
  config: Config;
}

export function loadSavedPresets(): SavedPreset[] {
  try {
    const list = JSON.parse(localStorage.getItem(KEY) ?? '[]') as SavedPreset[];
    return Array.isArray(list) ? list.filter((p) => typeof p?.name === 'string' && p.config?.solve) : [];
  } catch {
    return [];
  }
}

function store(list: SavedPreset[]): SavedPreset[] {
  try {
    localStorage.setItem(KEY, JSON.stringify(list));
  } catch {
    /* only until the page is closed */
  }
  return list;
}

/** Overwrites settings with the same name. Returns the new list. */
export const savePreset = (name: string, config: Config): SavedPreset[] =>
  store([...loadSavedPresets().filter((p) => p.name !== name), { name, config }].sort((a, b) => a.name.localeCompare(b.name)));

export const deletePreset = (name: string): SavedPreset[] => store(loadSavedPresets().filter((p) => p.name !== name));
