// Numbers for people.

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

export function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}
