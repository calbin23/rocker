// Questions to `roker serve`.

import { capital } from './format';
import type * as T from './types';

export class ApiError extends Error {
  /** HTTP status; 0 if there was no answer at all. */
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

async function ask<A>(path: string, init: RequestInit = {}): Promise<A> {
  let response: Response;
  try {
    response = await fetch(`/api${path}`, init);
  } catch (e) {
    if (init.signal?.aborted) throw e;
    throw new ApiError(0, 'The solver cannot be reached. Is "roker serve" still running?');
  }
  const body = await response.json().catch(() => null);
  // The answer may have been on its way when nobody wanted it any more.
  init.signal?.throwIfAborted();
  if (response.ok) return body as A;
  // The development server answers for a solver that is not running.
  const silent = response.status >= 502 || (response.status === 500 && !body?.error);
  if (silent) throw new ApiError(0, 'The solver cannot be reached. Is "roker serve" still running?');
  throw new ApiError(response.status, body?.error ?? `The solver answered with status ${response.status}.`);
}

function send<A>(path: string, content: unknown, signal?: AbortSignal): Promise<A> {
  const headers = { 'content-type': 'application/json' };
  return ask<A>(path, { method: 'POST', headers, body: JSON.stringify(content), signal });
}

const solve = (name: string, rest = '') => `/solves/${encodeURIComponent(name)}${rest}`;

function place(node: number, board: string, effort = 0): string {
  return `?${new URLSearchParams({ node: String(node), board, effort: String(effort) })}`;
}

export const api = {
  status: () => ask<T.Status>('/status'),
  terms: () => ask<T.Terms>('/terms'),
  examples: () => ask<T.Example[]>('/examples'),
  check: (draft: { config: T.Config } | { toml: string }, signal?: AbortSignal) =>
    send<T.Checked>('/check', draft, signal),
  rangeFromText: (text: string, signal?: AbortSignal) => send<T.RangeAnswer>('/range', { text }, signal),
  rangeFromWeights: (weights: number[], signal?: AbortSignal) =>
    send<T.RangeAnswer>('/range', { weights }, signal),
  equity: (ranges: string[], board: string, signal?: AbortSignal) =>
    send<T.EquityAnswer>('/equity', { ranges, board }, signal),
  icm: (body: { payouts: number[]; stacks: number[]; others: number[] }, signal?: AbortSignal) =>
    send<T.IcmAnswer>('/icm', body, signal),

  solves: () => ask<T.Entry[]>('/solves'),
  details: (name: string) => ask<T.Details>(solve(name)),
  start: (name: string, config: T.Config, compact: boolean) =>
    send<null>('/solves', { name, config, compact }),
  goOn: (name: string, more: { seconds?: number; target?: number }) =>
    send<null>(solve(name, '/continue'), more),
  test: (name: string, seconds: number) => send<null>(solve(name, '/test'), { seconds }),
  stop: (name: string) => send<null>(solve(name, '/stop'), {}),
  compact: (name: string) => send<null>(solve(name, '/compact'), {}),
  rename: (name: string, to: string) => send<null>(solve(name, '/rename'), { name: to }),
  delete: (name: string) => ask<null>(solve(name), { method: 'DELETE' }),

  view: (name: string, node: number, board: string, effort: number, signal?: AbortSignal) =>
    ask<T.View>(solve(name, '/view') + place(node, board, effort), { signal }),
  runouts: (name: string, node: number, board: string, signal?: AbortSignal) =>
    ask<T.Report>(solve(name, '/runouts') + place(node, board), { signal }),
  flops: (name: string, node: number, signal?: AbortSignal) =>
    ask<T.Report>(solve(name, '/flops') + place(node, ''), { signal }),
  spot: (name: string, node: number, board: string) =>
    ask<{ config: T.Config; toml: string }>(solve(name, '/spot') + place(node, board)),
};

/** What went wrong, in words. */
export function reason(e: unknown): string {
  return capital(e instanceof Error ? e.message : String(e));
}

export function aborted(e: unknown): boolean {
  return e instanceof DOMException && e.name === 'AbortError';
}
