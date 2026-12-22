// Modules that touch the browser when they are loaded.

import { beforeAll, expect, test, vi } from 'vitest';

beforeAll(() => {
  vi.stubGlobal('location', { hash: '' });
  vi.stubGlobal('window', { addEventListener() {} });
  vi.stubGlobal('localStorage', { getItem: () => '{"config": {}}', setItem() {} });
});

test('addresses keep names as they are', async () => {
  const { href, parseRoute } = await import('./route.svelte');
  for (const name of ['heads-up', '100% BTN vs BB', 'a#b?c&d=e', 'Ä 1']) {
    const route = parseRoute(href(['study', name], { node: 3, board: 'Qs7h2d', effort: undefined }));
    expect(route.path).toEqual(['study', name]);
    expect(Object.fromEntries(route.query)).toEqual({ node: '3', board: 'Qs7h2d' });
  }
  expect(parseRoute('').path).toEqual([]);
  expect(parseRoute('#/solves/100%').path).toEqual(['solves', '100%']);
});

test('names that are taken get a number, and damaged drafts are forgotten', async () => {
  const { draft, freeName } = await import('./draft.svelte');
  expect(draft.current).toBeNull();
  expect(freeName('a', ['b'])).toBe('a');
  expect(freeName('a', ['a', 'a 2'])).toBe('a 3');
  expect(freeName('a 2', ['a', 'a 2'])).toBe('a 3');
});
