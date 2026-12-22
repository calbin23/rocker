import { afterEach, expect, test, vi } from 'vitest';
import { ApiError, aborted, api, reason } from './api';

afterEach(() => vi.unstubAllGlobals());

const answer = (status: number, body: string) =>
  vi.stubGlobal('fetch', async () => new Response(body, { status }));
const failure = (work: Promise<unknown>) =>
  work.then(
    () => null,
    (e: unknown) => e,
  );

test('mistakes are told in the words of the solver', async () => {
  answer(422, '{"error":"unknown rank"}');
  const e = await failure(api.rangeFromText('XX'));
  expect([(e as ApiError).status, reason(e)]).toEqual([422, 'Unknown rank']);
});

test('a solver that is gone is told from one that refuses', async () => {
  answer(502, 'Bad gateway');
  expect(((await failure(api.solves())) as ApiError).status).toBe(0);
  vi.stubGlobal('fetch', () => Promise.reject(new TypeError('Failed to fetch')));
  expect(reason(await failure(api.solves()))).toMatch(/cannot be reached/);
});

test('an answer that is cancelled on its way is no answer', async () => {
  const controller = new AbortController();
  const body = () => {
    controller.abort();
    return Promise.reject(new DOMException('', 'AbortError'));
  };
  vi.stubGlobal('fetch', async () => ({ ok: true, status: 200, json: body }));
  expect(aborted(await failure(api.rangeFromText('AA', controller.signal)))).toBe(true);
});
