import uPlot from "uplot";
import type { Group } from "./calibration";
import { Chart, token } from "./chart";
import { count, percent } from "./format";
import { barrierOf, strikeOf } from "./params";
import type { Params } from "./params";
import type { RegimePoint, SimulationReport } from "./protocol";
import { thin } from "./table";
import type { TableView } from "./table";

type Outcome = "terminal" | "payoff";

const INTERVAL_KEY = "Shaded: conformal interval. Dashed: standard normal interval.";

const BARRIER_PEERS: Readonly<Record<Group, string>> = {
  common: "barrier under 1 standard deviation away",
  uncommon: "barrier 1 to 2 standard deviations away",
  rare: "barrier over 2 standard deviations away",
};

const STRIKE_PEERS: Readonly<Record<Group, string>> = {
  common: "in the money",
  uncommon: "up to 1 standard deviation out of the money",
  rare: "over 1 standard deviation out of the money",
};

/** Describe the contracts that share a calibration group. */
function peers(params: Params, group: Group): string {
  return params.family === "up_and_out_call" ? BARRIER_PEERS[group] : STRIKE_PEERS[group];
}

/** Sixty columns help nobody, so give the spread of the paths at each date. */
function spread(
  times: readonly number[],
  paths: readonly (readonly number[])[],
  limits: readonly (readonly [string, number])[],
): TableView {
  const rows = times.map((time, i) => {
    const prices = paths.map((path) => path[i] ?? Number.NaN).sort((a, b) => a - b);
    const picks = [prices[0], prices[Math.floor(prices.length / 2)], prices.at(-1)];
    return [
      time.toFixed(2),
      ...picks.map((price) => (price ?? Number.NaN).toFixed(2)),
      ...limits.map(([, value]) => value.toFixed(2)),
    ];
  });
  const head = ["Years", "Lowest path", "Middle", "Highest path", ...limits.map(([name]) => name)];
  return { head, rows: thin(rows) };
}

const SAMPLE_PATHS = 60;
const SHIFT_AT = 600;

function line(label: string, color: string, width = 1.5, dash?: number[]): uPlot.Series {
  // One path count makes no line, so mark the point itself.
  const alone = (plot: uPlot): boolean => plot.data[0].length === 1;
  const base: uPlot.Series = {
    label,
    stroke: token(color),
    width,
    points: { show: alone, size: 7, fill: token(color) },
  };
  return dash === undefined ? base : { ...base, dash };
}

function tint(color: string): string {
  return `color-mix(in srgb, ${token(color)} 20%, transparent)`;
}

const asPercent = (value: number): string => percent(value);

function convergenceChart(parent: HTMLElement): Chart {
  return new Chart(parent, {
    title: "Price estimate as paths are added",
    description: INTERVAL_KEY,
    xLabel: "Paths",
    xValues: (v) => count(Math.round(2 ** v)),
    series: [
      line("Conformal high", "--series-conformal"),
      line("Conformal low", "--series-conformal"),
      line("Normal high", "--series-normal", 1.5, [5, 4]),
      line("Normal low", "--series-normal", 1.5, [5, 4]),
      line("Estimate", "--text-primary", 2),
      line("True price", "--text-muted", 1, [2, 3]),
    ],
    bands: [{ series: [1, 2], fill: tint("--series-conformal") }],
  });
}

function pathsChart(parent: HTMLElement): Chart {
  const paths = Array.from({ length: SAMPLE_PATHS }, (_, i) =>
    line(`Path ${String(i)}`, "--series-path", 0.6),
  );
  return new Chart(parent, {
    title: "Simulated price paths",
    description: "",
    xLabel: "Years",
    legend: false,
    series: [
      ...paths,
      line("Strike", "--text-primary", 1, [2, 3]),
      line("Barrier", "--series-normal", 2),
    ],
  });
}

function histogramChart(parent: HTMLElement): Chart {
  const bars = uPlot.paths.bars?.({ size: [1, Infinity], align: 1, gap: 1 });
  const series: uPlot.Series = {
    label: "Share",
    fill: token("--series-conformal"),
    width: 0,
    points: { show: false },
  };
  return new Chart(parent, {
    title: "Simulated outcomes",
    description: "",
    xLabel: "Value",
    yValues: (v) => percent(v, 1),
    series: [bars === undefined ? series : { ...series, paths: bars }],
  });
}

function coverageSeries(label: string, color: string, dash?: number[]): uPlot.Series {
  return {
    ...line(label, color, 2, dash),
    value: (_plot, v: number | null) => (v === null ? "" : percent(v, 1)),
  };
}

function misspecificationChart(parent: HTMLElement): Chart {
  return new Chart(parent, {
    title: "Coverage if the volatility is wrong",
    description: "",
    xLabel: "Actual volatility",
    xValues: asPercent,
    yValues: asPercent,
    yRange: [0.4, 1.005],
    series: [
      coverageSeries("Measured", "--series-conformal"),
      coverageSeries("Target", "--text-muted", [2, 3]),
    ],
  });
}

function regimeChart(parent: HTMLElement): Chart {
  return new Chart(parent, {
    title: "Coverage after volatility doubles",
    description: "Weighting recent scores more brings coverage back. Equal weights lag.",
    xLabel: "Observation",
    yValues: asPercent,
    yRange: [0.4, 1.005],
    series: [
      coverageSeries("Recent weighted", "--series-conformal"),
      coverageSeries("Equal weights", "--series-normal"),
      coverageSeries("Target", "--text-muted", [2, 3]),
    ],
  });
}

/** Draws every chart from a report. */
export class Dashboard {
  private readonly convergence: Chart;
  private readonly paths: Chart;
  private readonly histogram: Chart;
  private readonly misspecification: Chart;
  private readonly regime: Chart;
  private outcome: Outcome = "terminal";
  private latest: { params: Params; report: SimulationReport } | null = null;

  constructor(parent: HTMLElement) {
    this.convergence = convergenceChart(parent);
    this.paths = pathsChart(parent);
    this.histogram = histogramChart(parent);
    this.misspecification = misspecificationChart(parent);
    this.regime = regimeChart(parent);
    this.addOutcomeSwitch();
  }

  draw(params: Params, report: SimulationReport): void {
    this.latest = { params, report };
    this.drawConvergence(params, report);
    this.drawPaths(params, report);
    this.drawHistogram(params, report);
    const curve = report.misspecification;
    this.misspecification.draw(
      [curve.map((p) => p.vol), curve.map((p) => p.coverage), curve.map(() => params.level)],
      [{ x: params.volPct / 100, label: "Calibrated here", low: true }],
      `Terminal-price interval, calibrated at ${params.volPct.toFixed(0)}% volatility.`,
    );
  }

  drawRegime(points: readonly RegimePoint[], level: number): void {
    this.regime.draw(
      [
        points.map((p) => p.time),
        points.map((p) => p.recent),
        points.map((p) => p.equal),
        points.map(() => level),
      ],
      [{ x: SHIFT_AT, label: "Volatility doubles", low: true }],
    );
  }

  private drawConvergence(params: Params, report: SimulationReport): void {
    const s = report.series;
    this.convergence.draw(
      [
        s.map((p) => Math.log2(p.paths)),
        s.map((p) => p.conformal.high),
        s.map((p) => p.conformal.low),
        s.map((p) => p.normal.high),
        s.map((p) => p.normal.low),
        s.map((p) => p.price),
        s.map(() => report.reference),
      ],
      [],
      `${INTERVAL_KEY} Conformal is calibrated on contracts like this one: ${peers(params, report.group)}.`,
    );
  }

  private drawPaths(params: Params, report: SimulationReport): void {
    const first = report.samplePaths[0] ?? [];
    const times = first.map((_, i) => (params.maturity * i) / (first.length - 1));
    const capped = params.family === "up_and_out_call";
    const barrier = first.map(() => (capped ? barrierOf(params) : null));
    const shown = report.samplePaths.map((path) => [...path]);
    const limits: [string, number][] = [["Strike", strikeOf(params)]];
    if (capped) {
      limits.push(["Barrier", barrierOf(params)]);
    }
    this.paths.draw(
      [times, ...shown, first.map(() => strikeOf(params)), barrier],
      [],
      `${count(shown.length)} sample paths. Dotted line: strike.${capped ? " Solid orange line: barrier." : ""}`,
      () => spread(times, report.samplePaths, limits),
    );
  }

  private drawHistogram(params: Params, report: SimulationReport): void {
    const terminal = this.outcome === "terminal";
    const bins = terminal ? report.terminalHistogram : report.payoffHistogram;
    const { low, high } = report.terminalBand;
    const level = percent(params.level);
    const zero = percent(bins.shares[0] ?? 0);
    this.histogram.draw(
      [bins.shares.map((_, i) => bins.low + i * bins.width), [...bins.shares]],
      terminal
        ? [
            { x: low, label: low.toFixed(1) },
            { x: high, label: high.toFixed(1) },
          ]
        : [],
      terminal
        ? `Terminal price. Lines mark the ${level} conformal prediction interval.`
        : `Discounted payoff. The first bar, near zero, holds ${zero} of paths.`,
    );
  }

  private addOutcomeSwitch(): void {
    const button = document.createElement("button");
    button.type = "button";
    const label = (): string =>
      this.outcome === "terminal" ? "Show payoffs" : "Show terminal prices";
    button.textContent = label();
    button.addEventListener("click", () => {
      this.outcome = this.outcome === "terminal" ? "payoff" : "terminal";
      button.textContent = label();
      if (this.latest !== null) {
        this.drawHistogram(this.latest.params, this.latest.report);
      }
    });
    this.histogram.head.append(button);
  }
}
