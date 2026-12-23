// What the solver is doing with the solve these pages look at. roker answers questions about any solve at any
// time, so each page can keep its own: ask() says which solve a question is about.
import { NotReady, TooLarge, api, type Question } from './api';
import type { TableSolve } from './hand';
import type { NodeResponse, StatusResponse } from './types';

export { NotReady, TooLarge };

const KEY = 'roker-gto.fast.v1';

function load(): boolean {
  try {
    return localStorage.getItem(KEY) === 'on';
  } catch {
    return false;
  }
}

export const solver = $state({
  fast: load(), // fast mode: what is on screen is refreshed rarely, which leaves the solver more time
  status: null as StatusResponse | null, // of the active solve
  error: '', // the server does not answer, or the solve failed
});

export function setFast(on: boolean): void {
  solver.fast = on;
  try {
    localStorage.setItem(KEY, on ? 'on' : 'off');
  } catch {
    /* not remembered */
  }
}

/** A solve or an accuracy check is running. */
export const working = (s: StatusResponse | null): boolean => s?.state === 'running' || s?.accuracy?.state === 'running';

let timer: ReturnType<typeof setTimeout> | undefined;
let latest = 0;

/** Reads the status, and goes on reading it while a solve is running and somebody can see it. */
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
  if (wait && !document.hidden) timer = setTimeout(refresh, wait);
}
document.addEventListener('visibilitychange', () => !document.hidden && refresh());

/** Solves a table, or opens the saved solve of it. Ends one that was started like this and is still running. Returns its id. */
export async function solveTable(table: TableSolve): Promise<string> {
  const id = await api.solveTable(table);
  await refresh();
  return id;
}

/** Solves the spot of a decision, or a flop to go on with, or opens the solve of it that there is. See api.solveSpot. */
export async function solveSpot(solve: string, node: NodeResponse, flop: string[]): ReturnType<typeof api.solveSpot> {
  const answer = await api.solveSpot(solve, node, flop);
  await refresh();
  return answer;
}

/** Makes a stored solve the active one. */
export async function open(id: string): Promise<void> {
  await api.libraryLoad(id);
  await refresh();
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
 * A node of a solve. See api.node for the rest. Estimating what hands are worth takes the whole computer, and
 * two estimates at once would both be worse, so these wait for each other. Without `values` nothing has to wait.
 */
export function ask(solve: string, path: string[], about: Question = {}): Promise<NodeResponse> {
  if (about.values === false) return api.node(solve, path, about);
  const answer = turn.then(() => {
    about.signal?.throwIfAborted();
    return api.node(solve, path, about);
  });
  turn = answer.catch(() => {});
  return answer;
}

/** The last look at a running solve: when it ended, and how many ms it took. */
export interface Look {
  at: number;
  took: number;
}

/**
 * Whether to look at a running solve again. The solver has to wait meanwhile, so that must not take more than
 * about a tenth of its time, or a fiftieth in fast mode. Switching that on or off counts at once. If the last
 * look `failed`, perhaps because the solve had not begun, fast mode does not make anybody wait for the next.
 */
export const lookDue = ({ at, took }: Look, failed: boolean): boolean =>
  Date.now() > at + (solver.fast && !failed ? Math.max(30_000, 49 * took) : Math.max(1500, 9 * took));
