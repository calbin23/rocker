// Numbers for people.

import type { Kind, Unit } from './types';

/** Up to `digits` decimals, without trailing zeros. */
export function decimal(x: number, digits = 2): string {
  return x.toLocaleString('en-US', { maximumFractionDigits: digits, useGrouping: Math.abs(x) >= 10000 });
}

/** A share as a percentage; tiny ones do not look like zero, nor almost everything like all. */
export function percent(x: number, digits = 1): string {
  const p = x * 100;
  const smallest = 10 ** -digits;
  if (p > 0 && p < smallest) return `<${smallest}%`;
  if (p < 100 && p > 100 - smallest) return `>${100 - smallest}%`;
  return `${p.toFixed(p === 100 || p === 0 ? 0 : digits)}%`;
}

/** Exploitability, which is given in percent of the pot already. */
export function exploitable(x: number): string {
  return percent(x / 100, x < 0.1 ? 3 : 2);
}

/** An expected value. */
export function value(x: number | null | undefined, unit: Unit = 'bb'): string {
  if (x === null || x === undefined) return '–';
  const size = Math.abs(x);
  const digits = unit === 'bb' || size >= 1 ? 2 : 3;
  const text = x.toFixed(digits);
  return /^-0\.?0*$/.test(text) ? text.slice(1) : text;
}

/** An estimated value and its error, both with the decimals that the error allows. */
export function estimate(x: number, error: number, unit: Unit = 'bb'): [string, string] {
  if (!(error > 0)) return [value(x, unit), ''];
  const digits = Math.min(Math.max(Math.ceil(-Math.log10(error)), 1), 4);
  return [x.toFixed(digits).replace(/^-(0\.?0*)$/, '$1'), `± ${error.toFixed(digits)}`];
}

export function count(n: number): string {
  if (n < 1e4) return decimal(n, 0);
  if (n < 1e6) return `${decimal(n / 1e3, 1)}k`;
  if (n < 1e9) return `${decimal(n / 1e6, 2)}M`;
  return `${decimal(n / 1e9, 2)}G`;
}

export function bytes(n: number): string {
  if (n < 1024 * 102.4) return `${decimal(n / 1024, n < 10240 ? 1 : 0)} KB`;
  if (n < 1024 ** 3 * 0.1) return `${decimal(n / 1024 ** 2, 1)} MB`;
  return `${decimal(n / 1024 ** 3, 2)} GB`;
}

/** `45s`, `3m 20s`, `1h 05m` */
export function duration(seconds: number): string {
  if (seconds < 10) return `${decimal(seconds, 1)}s`;
  const s = Math.round(seconds);
  if (s < 60) return `${s}s`;
  const pad = (n: number) => String(n).padStart(2, '0');
  if (s < 3600) return `${Math.floor(s / 60)}m ${pad(s % 60)}s`;
  return `${Math.floor(s / 3600)}h ${pad(Math.floor((s % 3600) / 60))}m`;
}

/** When something happened, from seconds since 1970. */
export function when(seconds: number, now = Date.now()): string {
  const ago = now / 1000 - seconds;
  if (ago < 60) return 'just now';
  if (ago < 3600) return `${Math.floor(ago / 60)} min ago`;
  const date = new Date(seconds * 1000);
  const time = date.toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' });
  if (new Date(now).toDateString() === date.toDateString()) return `today, ${time}`;
  const year = new Date(now).getFullYear() === date.getFullYear() ? undefined : 'numeric';
  return `${date.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', year })}, ${time}`;
}

export function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

export function engineName(kind: Kind | null): string {
  if (kind === null) return '';
  return { exact16: 'Exact, 16-bit', exact32: 'Exact, 32-bit', sampling: 'Sampling' }[kind];
}

/** What the engines count. */
export function stepName(kind: Kind | null): string {
  return kind === 'sampling' ? 'deals' : 'iterations';
}
