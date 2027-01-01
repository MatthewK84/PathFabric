import { DEFAULTS } from "./params";
import type { Params } from "./params";

export interface Example {
  readonly name: string;
  /** At most two sentences. */
  readonly point: string;
  readonly params: Params;
}

export const EXAMPLES: readonly Example[] = [
  {
    name: "A misleading error bar",
    point:
      "The normal interval misses the true price, and the calibrated one holds it. " +
      "On unlikely payoffs like this, 128 paths give a normal 90% interval that is right only 63% of the time.",
    params: {
      ...DEFAULTS,
      family: "asian_arithmetic_call",
      strikePct: 125,
      paths: 128,
      seed: 9,
    },
  },
  {
    name: "What a control variate does",
    point:
      "This run uses a control variate, which cancels most of the noise. " +
      "Switch it off, and the same paths give an error about 36 times larger.",
    params: { ...DEFAULTS, family: "asian_arithmetic_call" },
  },
  {
    name: "A wrong model",
    point:
      "See the chart of coverage if the volatility is wrong: a 90% range built for 20% volatility holds under 75% of outcomes at 30%. " +
      "More paths do not help, because the model is wrong and not the arithmetic.",
    params: { ...DEFAULTS, family: "european_call" },
  },
];
