import type { Group } from "./calibration";
import type { Params } from "./params";

/** One interval. */
export interface Band {
  readonly low: number;
  readonly high: number;
}

/** The price estimate at one path count. */
export interface SeriesPoint {
  readonly paths: number;
  readonly price: number;
  readonly error: number;
  readonly conformal: Band;
  readonly normal: Band;
}

/** An estimate with its standard error and conformal interval. */
export interface Measured {
  readonly value: number;
  readonly error: number;
  readonly conformal: Band;
}

/** Equal-width bins. `shares` are fractions of all outcomes. */
export interface Histogram {
  readonly low: number;
  readonly width: number;
  readonly shares: readonly number[];
}

export interface SimulationReport {
  /** Calibration group that the contract belongs to. */
  readonly group: Group;
  readonly reference: number;
  readonly series: readonly SeriesPoint[];
  readonly delta: Measured;
  readonly gamma: Measured;
  readonly vega: Measured;
  readonly samplePaths: readonly (readonly number[])[];
  readonly terminalBand: Band;
  readonly terminalHistogram: Histogram;
  readonly payoffHistogram: Histogram;
  readonly valueAtRisk: number;
  readonly expectedShortfall: number;
  readonly misspecification: readonly { readonly vol: number; readonly coverage: number }[];
  readonly milliseconds: number;
}

export interface RegimePoint {
  readonly time: number;
  readonly equal: number;
  readonly recent: number;
}

export type ToWorker =
  | { readonly kind: "simulate"; readonly params: Params }
  | { readonly kind: "regime"; readonly level: number; readonly seed: number };

export type FromWorker =
  | { readonly kind: "ready" }
  | { readonly kind: "report"; readonly params: Params; readonly report: SimulationReport }
  | { readonly kind: "regime"; readonly level: number; readonly points: readonly RegimePoint[] }
  | { readonly kind: "error"; readonly message: string };
