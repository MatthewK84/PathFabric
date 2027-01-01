import type { Band } from "./protocol";

/** Decimals that show about three significant digits of `scale`. */
function decimalsFor(scale: number): number {
  if (!Number.isFinite(scale) || scale <= 0) {
    return 4;
  }
  return Math.min(6, Math.max(2, 2 - Math.floor(Math.log10(scale))));
}

/** Format a value to the precision its error supports. */
export function toPrecision(value: number, error: number): string {
  return value.toFixed(decimalsFor(error));
}

export function band(interval: Band): string {
  const scale = interval.high - interval.low;
  return `${toPrecision(interval.low, scale)} to ${toPrecision(interval.high, scale)}`;
}

export function percent(share: number, decimals = 0): string {
  return `${(100 * share).toFixed(decimals)}%`;
}

export function count(value: number): string {
  return value.toLocaleString("en-US");
}
