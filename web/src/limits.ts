import { BOX } from "./calibration";

export const NUMERIC_KEYS = [
  "spot",
  "strikePct",
  "volPct",
  "ratePct",
  "maturity",
  "barrierPct",
  "seed",
] as const;

export type NumericKey = (typeof NUMERIC_KEYS)[number];

export interface Limit {
  readonly min: number;
  readonly max: number;
  readonly step: number;
}

const hundred = (value: number): number => Math.round(100 * value);

/** Limits equal the calibration box, so every setting has a calibrated table. */
export const LIMITS: Readonly<Record<NumericKey, Limit>> = {
  spot: { min: 20, max: 500, step: 1 },
  strikePct: {
    min: hundred(BOX.moneyness[0] ?? 0.8),
    max: hundred(BOX.moneyness[1] ?? 1.5),
    step: 1,
  },
  barrierPct: {
    min: hundred((BOX.barrier[0] ?? 1.05) - 1),
    max: hundred((BOX.barrier[1] ?? 1.8) - 1),
    step: 1,
  },
  volPct: { min: hundred(BOX.vol[0] ?? 0.1), max: hundred(BOX.vol[1] ?? 0.5), step: 1 },
  ratePct: { min: hundred(BOX.rate[0] ?? 0), max: hundred(BOX.rate[1] ?? 0.08), step: 0.25 },
  maturity: { min: BOX.maturity[0] ?? 0.1, max: BOX.maturity[1] ?? 2, step: 0.05 },
  seed: { min: 0, max: 4294967295, step: 1 },
};

/** Nearest value that the input allows, or nothing if it is out of range. */
export function snap(key: NumericKey, value: number): number | null {
  const { min, max, step } = LIMITS[key];
  if (!Number.isFinite(value) || value < min || value > max) {
    return null;
  }
  return Number((min + Math.round((value - min) / step) * step).toFixed(4));
}
