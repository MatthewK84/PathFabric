import { LEVELS, PATH_COUNTS } from "./calibration";
import { NUMERIC_KEYS, snap } from "./limits";
import type { NumericKey } from "./limits";
import { DEFAULTS, isFamily } from "./params";
import type { Params } from "./params";

/** Names in the address, by input. */
const NUMBERS: Readonly<Record<NumericKey, string>> = {
  spot: "spot",
  strikePct: "strike",
  volPct: "vol",
  ratePct: "rate",
  maturity: "maturity",
  barrierPct: "barrier",
  seed: "seed",
};

const SWITCHES = ["antithetic", "control"] as const;

function numberIn(query: URLSearchParams, name: string): number {
  const text = query.get(name) ?? "";
  // Number() also takes an empty string, hexadecimal and spaces.
  return /^\d{1,10}(\.\d{1,6})?$/.test(text) ? Number(text) : Number.NaN;
}

function numbersFrom(query: URLSearchParams): Pick<Params, NumericKey> {
  const read = (key: NumericKey): number =>
    snap(key, numberIn(query, NUMBERS[key])) ?? DEFAULTS[key];
  return {
    spot: read("spot"),
    strikePct: read("strikePct"),
    volPct: read("volPct"),
    ratePct: read("ratePct"),
    maturity: read("maturity"),
    barrierPct: read("barrierPct"),
    seed: read("seed"),
  };
}

function switchIn(query: URLSearchParams, name: (typeof SWITCHES)[number]): boolean {
  const text = query.get(name);
  return text === "1" || text === "0" ? text === "1" : DEFAULTS[name];
}

/** Read inputs from an address. Anything missing or invalid keeps its default. */
export function fromQuery(search: string): Params {
  const query = new URLSearchParams(search);
  const family = query.get("payoff") ?? "";
  const paths = numberIn(query, "paths");
  const level = numberIn(query, "level") / 100;
  return {
    ...numbersFrom(query),
    family: isFamily(family) ? family : DEFAULTS.family,
    paths: PATH_COUNTS.includes(paths) ? paths : DEFAULTS.paths,
    level: LEVELS.includes(level) ? level : DEFAULTS.level,
    antithetic: switchIn(query, "antithetic"),
    control: switchIn(query, "control"),
  };
}

/** Write every input that differs from its default. */
export function toQuery(params: Params): string {
  const query = new URLSearchParams();
  const add = (name: string, value: string, usual: string): void => {
    if (value !== usual) {
      query.set(name, value);
    }
  };
  const level = (value: number): string => String(Math.round(100 * value));
  add("payoff", params.family, DEFAULTS.family);
  for (const key of NUMERIC_KEYS) {
    add(NUMBERS[key], String(params[key]), String(DEFAULTS[key]));
  }
  add("paths", String(params.paths), String(DEFAULTS.paths));
  add("level", level(params.level), level(DEFAULTS.level));
  for (const name of SWITCHES) {
    add(name, params[name] ? "1" : "0", DEFAULTS[name] ? "1" : "0");
  }
  return query.toString();
}

const PAUSE_MS = 400;

/** Keeps the address in step with the inputs. */
export class Address {
  private timer = 0;

  /** Browsers limit how often the address may change, so wait for a pause. */
  follow(params: Params): void {
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => {
      history.replaceState(null, "", Address.to(params));
    }, PAUSE_MS);
  }

  static to(params: Params): string {
    const query = toQuery(params);
    return query === "" ? location.pathname : `${location.pathname}?${query}`;
  }
}
