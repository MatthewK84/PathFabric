import tables from "./calibration.json" with { type: "json" };
import type { Params } from "./params";

/** Path counts to report, with the conformal quantile calibrated for each. */
export interface Checkpoints {
  readonly paths: readonly number[];
  readonly quantiles: readonly number[];
  /** Quantiles for delta, gamma and vega at the largest path count. */
  readonly greekQuantiles: readonly number[];
}

export const LEVELS: readonly number[] = tables.levels;
export const PATH_COUNTS: readonly number[] = tables.paths;
export const BOX = tables.box;
export const MIN_PRICE_SHARE = tables.minPriceShare;

/** How unlikely the event is that decides a contract's price. */
export type Group = "common" | "uncommon" | "rare";

export function isGroup(value: string): value is Group {
  return value === "common" || value === "uncommon" || value === "rare";
}

type Method = "plain" | "antithetic" | "control" | "both";

function methodOf(params: Params): Method {
  if (params.antithetic && params.control) {
    return "both";
  }
  if (params.control) {
    return "control";
  }
  return params.antithetic ? "antithetic" : "plain";
}

function lookUp(table: readonly (readonly number[])[], count: number, level: number): number {
  const quantile = table[PATH_COUNTS.indexOf(count)]?.[LEVELS.indexOf(level)];
  if (quantile === undefined) {
    throw new Error(`No calibration for ${String(count)} paths at level ${String(level)}`);
  }
  return quantile;
}

/** Look up every calibrated path count up to the one the user picked. */
export function checkpointsFor(params: Params, group: Group): Checkpoints {
  const table = tables.tables[params.family][methodOf(params)][group];
  const greeks = tables.greeks[params.family][params.antithetic ? "antithetic" : "plain"];
  const paths = PATH_COUNTS.filter((count) => count <= params.paths);
  return {
    paths,
    quantiles: paths.map((count) => lookUp(table, count, params.level)),
    greekQuantiles: [greeks.delta, greeks.gamma, greeks.vega].map((groups) =>
      lookUp(groups[group], params.paths, params.level),
    ),
  };
}
