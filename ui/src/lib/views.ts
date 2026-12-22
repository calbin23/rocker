// Views that have been looked at lately, so that going back and forth does not ask again.

import type { View } from './types';

const LIMIT = 150;
const known = new Map<string, View>();

/** `edition` names a solve as it was stored at some time: another one may get the same name later. */
const key = (edition: string, node: number, board: string) => `${edition}\n${node}\n${board}`;

export function remember(edition: string, board: string, view: View): void {
  const k = key(edition, view.node, board);
  known.delete(k);
  known.set(k, view);
  if (known.size > LIMIT) known.delete(known.keys().next().value!);
}

export function recall(edition: string, node: number, board: string): View | undefined {
  return known.get(key(edition, node, board));
}

export function hasValues(view: View): boolean {
  return view.player === null || view.seats[view.player].hand_ev.length > 0;
}
