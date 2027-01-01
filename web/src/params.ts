/** Inputs that the page controls. Percentages are whole numbers, such as 20. */
export interface Params {
  readonly family: FamilyId;
  readonly spot: number;
  readonly strikePct: number;
  readonly volPct: number;
  readonly ratePct: number;
  readonly maturity: number;
  readonly barrierPct: number;
  readonly paths: number;
  readonly level: number;
  readonly seed: number;
  readonly antithetic: boolean;
  readonly control: boolean;
}

export const FAMILIES = [
  { id: "european_call", label: "European call" },
  { id: "european_put", label: "European put" },
  { id: "asian_arithmetic_call", label: "Asian call, arithmetic" },
  { id: "asian_geometric_call", label: "Asian call, geometric" },
  { id: "up_and_out_call", label: "Up-and-out call" },
] as const;

export type FamilyId = (typeof FAMILIES)[number]["id"];

export const DEFAULTS: Params = {
  family: "up_and_out_call",
  spot: 100,
  strikePct: 100,
  volPct: 20,
  ratePct: 5,
  maturity: 1,
  barrierPct: 30,
  paths: 8192,
  level: 0.9,
  seed: 7,
  antithetic: false,
  control: true,
};

export function isFamily(value: string): value is FamilyId {
  return FAMILIES.some((family) => family.id === value);
}

export function strikeOf(params: Params): number {
  return (params.spot * params.strikePct) / 100;
}

/** Barrier level. It sits above the larger of spot and strike. */
export function barrierOf(params: Params): number {
  return Math.max(params.spot, strikeOf(params)) * (1 + params.barrierPct / 100);
}
