import { band, count, percent, toPrecision } from "./format";
import type { Params } from "./params";
import type { Band, Measured, SimulationReport } from "./protocol";

interface Metric {
  readonly label: string;
  readonly value: string;
  readonly note: string;
}

function holds(interval: Band, truth: number): string {
  const inside = interval.low <= truth && truth <= interval.high;
  return inside ? "Contains the true price" : "Misses the true price";
}

function greek(label: string, measured: Measured, level: string): Metric {
  return {
    label,
    value: toPrecision(measured.value, measured.error),
    note: `${level}: ${band(measured.conformal)}`,
  };
}

/** Summaries in reading order. The last checkpoint holds the full run. */
export function metricsOf(params: Params, report: SimulationReport): Metric[] {
  const last = report.series.at(-1);
  if (last === undefined) {
    return [];
  }
  const level = percent(params.level);
  const scale = last.conformal.high - last.conformal.low;
  const gap = last.price - report.reference;
  return [
    {
      label: "Estimated price",
      value: toPrecision(last.price, scale),
      note: `${count(last.paths)} paths, std error ${toPrecision(last.error, last.error)}`,
    },
    {
      label: `Conformal ${level}`,
      value: band(last.conformal),
      note: holds(last.conformal, report.reference),
    },
    {
      label: `Normal ${level}`,
      value: band(last.normal),
      note: holds(last.normal, report.reference),
    },
    {
      label: "True price",
      value: toPrecision(report.reference, scale),
      note: "Closed form or quadrature",
    },
    {
      label: "Estimate minus true price",
      value: toPrecision(gap, scale),
      note: last.error > 0 ? `${(Math.abs(gap) / last.error).toFixed(1)} std errors` : "",
    },
    greek("Delta", report.delta, level),
    greek("Gamma", report.gamma, level),
    greek("Vega, per 1.00 of vol", report.vega, level),
    {
      label: "95% Value at Risk",
      value: report.valueAtRisk.toFixed(2),
      note: "One share held to maturity",
    },
    {
      label: "95% expected shortfall",
      value: report.expectedShortfall.toFixed(2),
      note: "Estimate, no coverage claim",
    },
  ];
}

export function renderMetrics(host: HTMLElement, metrics: readonly Metric[]): void {
  host.replaceChildren(
    ...metrics.map((metric) => {
      const cell = document.createElement("div");
      const label = document.createElement("dt");
      const value = document.createElement("dd");
      const note = document.createElement("dd");
      label.textContent = metric.label;
      value.className = "value";
      value.textContent = metric.value;
      note.className = "note";
      note.textContent = metric.note;
      cell.append(label, value, note);
      return cell;
    }),
  );
}
