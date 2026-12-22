// What the solver is doing with the solve these pages look at. roker answers questions about any solve at any
// time, so each page can keep its own: ask() says which solve a question is about.
import { NotReady, api } from './api';
import type { TableSolve } from './hand';
import type { NodeResponse, StatusResponse } from './types';

export { NotReady };

export const solver = $state({
  status: null as StatusResponse | null, // of the active solve
  error: '', // the server does not answer, or the solve failed
});

/** A solve or an accuracy check is running. */
export const working = (s: StatusResponse | null): boolean => s?.state === 'running' || s?.accuracy?.state === 'running';

let timer: ReturnType<typeof setTimeout> | undefined;
let latest = 0;

/** Reads the status, and goes on reading it while a solve is running. */
export async function refresh(): Promise<void> {
  const mine = ++latest;
  clearTimeout(timer);
  let wait = 0;
  try {
    const status = await api.status();
    if (mine !== latest) return; // a newer one is on its way
    solver.status = status;
    solver.error = status.state === 'error' ? status.error : '';
    // Once more for a tree that is still being counted.
    if (working(status) || (status.tree && status.tree.decisionNodes === null)) wait = 400;
  } catch (e) {
    if (mine !== latest) return;
    solver.error = (e as Error).message;
    wait = 2000;
  }
  if (wait) timer = setTimeout(refresh, wait);
}

/** Solves a table, or opens the saved solve of it. Ends one that was started like this and is still running. Returns its id. */
export async function solveTable(table: TableSolve): Promise<string> {
  const id = await api.solveTable(table);
  await refresh();
  return id;
}

/** Measures how far the active solve is from equilibrium (sampled solves; status.accuracy). */
export async function checkAccuracy(): Promise<void> {
  await api.accuracy(solver.status!.spotId!);
  await refresh();
}

/** Ends the running solve or accuracy check. What it found so far stays. */
export async function stop(): Promise<void> {
  await api.stop();
  await refresh();
}

let turn: Promise<unknown> = Promise.resolve();

/**
 * A node of a solve. See api.node for the rest. One question at a time: estimating what hands are
 * worth takes the whole computer, and two estimates at once would both be worse.
 */
export function ask(solve: string, path: string[], hand = '', seat: number | null = null, values = true): Promise<NodeResponse> {
  const answer = turn.then(() => api.node(solve, path, { hand, seat, values }));
  turn = answer.catch(() => {});
  return answer;
}
