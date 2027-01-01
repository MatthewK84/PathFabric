import init, { Family, Request, regime_shift, simulate } from "./wasm/mc_conformal_wasm";
import type { Report } from "./wasm/mc_conformal_wasm";
import { checkpointsFor, isGroup } from "./calibration";
import type { Checkpoints, Group } from "./calibration";
import { barrierOf, strikeOf } from "./params";
import type { FamilyId, Params } from "./params";
import type {
  FromWorker,
  Histogram,
  Measured,
  RegimePoint,
  SeriesPoint,
  SimulationReport,
  ToWorker,
} from "./protocol";

const FAMILY: Readonly<Record<FamilyId, Family>> = {
  european_call: Family.EuropeanCall,
  european_put: Family.EuropeanPut,
  asian_arithmetic_call: Family.AsianArithmeticCall,
  asian_geometric_call: Family.AsianGeometricCall,
  up_and_out_call: Family.UpAndOutCall,
};

/** Read a flat result, treating a missing entry as a broken contract. */
function at(values: Float64Array, index: number): number {
  const value = values[index];
  if (value === undefined) {
    throw new Error(`Engine result is missing entry ${String(index)}`);
  }
  return value;
}

function rows(values: Float64Array, width: number): Float64Array[] {
  const count = values.length / width;
  return Array.from({ length: count }, (_, i) => values.subarray(i * width, (i + 1) * width));
}

function toRequest(params: Params): Request {
  const request = new Request();
  request.family = FAMILY[params.family];
  request.spot = params.spot;
  request.strike = strikeOf(params);
  request.vol = params.volPct / 100;
  request.rate = params.ratePct / 100;
  request.maturity = params.maturity;
  request.barrier = barrierOf(params);
  request.level = params.level;
  request.seed = params.seed;
  request.antithetic = params.antithetic;
  request.control = params.control;
  return request;
}

function toHistogram(flat: Float64Array): Histogram {
  return { low: at(flat, 0), width: at(flat, 1), shares: Array.from(flat.subarray(2)) };
}

function toSeries(report: Report, checkpoints: Checkpoints): SeriesPoint[] {
  return rows(report.series, 6).map((row, i) => ({
    paths: checkpoints.paths[i] ?? 0,
    price: at(row, 0),
    error: at(row, 1),
    conformal: { low: at(row, 2), high: at(row, 3) },
    normal: { low: at(row, 4), high: at(row, 5) },
  }));
}

function groupOf(request: Request): Group {
  const group = request.group();
  if (!isGroup(group)) {
    throw new Error(`Unknown calibration group ${group}`);
  }
  return group;
}

function toReport(
  raw: Report,
  group: Group,
  checkpoints: Checkpoints,
  started: number,
): SimulationReport {
  const greeks = raw.greeks;
  const measured = (row: number): Measured => ({
    value: at(greeks, 4 * row),
    error: at(greeks, 4 * row + 1),
    conformal: { low: at(greeks, 4 * row + 2), high: at(greeks, 4 * row + 3) },
  });
  const band = raw.terminal_interval;
  const risk = raw.risk;
  return {
    group,
    reference: raw.reference,
    series: toSeries(raw, checkpoints),
    delta: measured(0),
    gamma: measured(1),
    vega: measured(2),
    samplePaths: rows(raw.paths, raw.steps + 1).map((row) => Array.from(row)),
    terminalBand: { low: at(band, 0), high: at(band, 1) },
    terminalHistogram: toHistogram(raw.terminal_histogram),
    payoffHistogram: toHistogram(raw.payoff_histogram),
    valueAtRisk: at(risk, 0),
    expectedShortfall: at(risk, 1),
    misspecification: rows(raw.misspecification, 2).map((row) => ({
      vol: at(row, 0),
      coverage: at(row, 1),
    })),
    milliseconds: performance.now() - started,
  };
}

function runSimulation(params: Params): FromWorker {
  const started = performance.now();
  const request = toRequest(params);
  try {
    const group = groupOf(request);
    const checkpoints = checkpointsFor(params, group);
    const paths = Uint32Array.from(checkpoints.paths);
    const raw = simulate(
      request,
      paths,
      Float64Array.from(checkpoints.quantiles),
      Float64Array.from(checkpoints.greekQuantiles),
    );
    const report = toReport(raw, group, checkpoints, started);
    raw.free();
    return { kind: "report", params, report };
  } finally {
    request.free();
  }
}

function runRegime(level: number, seed: number): FromWorker {
  const points: RegimePoint[] = rows(regime_shift(level, seed), 3).map((row) => ({
    time: at(row, 0),
    equal: at(row, 1),
    recent: at(row, 2),
  }));
  return { kind: "regime", level, points };
}

function post(message: FromWorker): void {
  self.postMessage(message);
}

function describe(error: unknown): FromWorker {
  return { kind: "error", message: error instanceof Error ? error.message : String(error) };
}

function handle(message: ToWorker): FromWorker {
  try {
    return message.kind === "simulate"
      ? runSimulation(message.params)
      : runRegime(message.level, message.seed);
  } catch (error: unknown) {
    return describe(error);
  }
}

async function start(): Promise<void> {
  try {
    await init();
    self.addEventListener("message", (event: MessageEvent<ToWorker>) => {
      post(handle(event.data));
    });
    post({ kind: "ready" });
  } catch (error: unknown) {
    post(describe(error));
  }
}

void start();
