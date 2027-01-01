import uPlot from "uplot";
import { DataTable, thin } from "./table";
import type { TableView } from "./table";

/** A vertical marker with a short label. */
export interface Mark {
  readonly x: number;
  readonly label: string;
  /** Put the label at the foot of the chart, where the curves leave room. */
  readonly low?: boolean;
}

export interface ChartSpec {
  readonly title: string;
  readonly description: string;
  readonly xLabel: string;
  readonly series: readonly uPlot.Series[];
  readonly bands?: uPlot.Band[];
  readonly legend?: boolean;
  readonly yRange?: uPlot.Range.MinMax;
  readonly xValues?: (value: number) => string;
  readonly yValues?: (value: number) => string;
}

function plain(value: number): string {
  return String(Number(value.toPrecision(5)));
}

/** Read a design token, so charts and page share one palette. */
export function token(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

function axis(label: string, format: ((value: number) => string) | undefined): uPlot.Axis {
  const base: uPlot.Axis = {
    stroke: token("--text-muted"),
    font: `11px ${token("--font-ui")}`,
    labelFont: `11px ${token("--font-ui")}`,
    grid: { stroke: token("--border-subtle"), width: 1 },
    ticks: { stroke: token("--border"), width: 1, size: 4 },
  };
  const values: uPlot.Axis =
    format === undefined
      ? {}
      : {
          values: (_plot, splits) =>
            splits.map((v: number | null) => (v === null ? "" : format(v))),
        };
  return label === ""
    ? { ...base, ...values }
    : { ...base, ...values, label, labelSize: 16, size: 28 };
}

/** One titled panel around a uPlot chart that redraws in place. */
export class Chart {
  readonly head: HTMLElement;
  private readonly note: HTMLElement;
  private readonly plot: uPlot;
  private readonly table: DataTable;
  private marks: readonly Mark[] = [];

  constructor(
    parent: HTMLElement,
    private readonly spec: ChartSpec,
  ) {
    const panel = document.createElement("section");
    panel.className = "panel";
    this.head = document.createElement("div");
    this.head.className = "panel-head";
    const title = document.createElement("h2");
    title.textContent = spec.title;
    this.head.append(title);
    this.note = document.createElement("p");
    this.note.textContent = spec.description;
    const host = document.createElement("div");
    host.className = "plot";
    this.table = new DataTable(spec.title);
    panel.append(this.head, this.note, host, this.table.root);
    parent.append(panel);
    this.plot = new uPlot(this.options(spec), [[], ...spec.series.map(() => [])], host);
    this.plot.root.setAttribute("role", "img");
    this.plot.root.setAttribute("aria-label", `${spec.title}. ${spec.description}`);
    this.follow(host);
  }

  /**
   * Swap in new data, and optionally new markers, a new caption and a table.
   * Without a table of its own, a chart lists its series.
   */
  draw(
    data: uPlot.AlignedData,
    marks: readonly Mark[] = [],
    caption?: string,
    view: () => TableView = () => this.listSeries(data),
  ): void {
    this.marks = marks;
    if (caption !== undefined) {
      this.note.textContent = caption;
    }
    this.plot.setData(data);
    this.table.update(view);
  }

  private listSeries(data: uPlot.AlignedData): TableView {
    const { xLabel, xValues = plain, yValues = plain, series } = this.spec;
    const [x, ...columns] = data;
    const rows = Array.from(x, (value, i) => [
      xValues(value),
      ...columns.map((column) => {
        const entry = column[i];
        return entry === undefined || entry === null ? "" : yValues(entry);
      }),
    ]);
    return {
      head: [xLabel, ...series.map((one) => (typeof one.label === "string" ? one.label : ""))],
      rows: thin(rows),
    };
  }

  private follow(host: HTMLElement): void {
    const observer = new ResizeObserver(() => {
      const legend = this.plot.root.querySelector(".u-legend");
      const used = legend === null ? 0 : legend.getBoundingClientRect().height;
      const height = Math.max(120, host.clientHeight - used);
      this.plot.setSize({ width: host.clientWidth, height });
    });
    observer.observe(host);
  }

  private options(spec: ChartSpec): uPlot.Options {
    const { xValues } = spec;
    const x: uPlot.Series = { label: spec.xLabel };
    const format = (_plot: uPlot, value: number | null): string =>
      value === null || xValues === undefined ? "" : xValues(value);
    return {
      width: 320,
      height: 200,
      legend: { show: spec.legend !== false },
      cursor: { drag: { x: false, y: false }, points: { show: spec.legend !== false } },
      scales: { x: { time: false }, y: spec.yRange === undefined ? {} : { range: spec.yRange } },
      axes: [axis(spec.xLabel, spec.xValues), { ...axis("", spec.yValues), size: 46 }],
      series: [xValues === undefined ? x : { ...x, value: format }, ...spec.series],
      ...(spec.bands === undefined ? {} : { bands: spec.bands }),
      hooks: {
        draw: [
          (plot) => {
            this.drawMarks(plot);
          },
        ],
      },
    };
  }

  private drawMarks(plot: uPlot): void {
    const { ctx, bbox } = plot;
    const ratio = devicePixelRatio;
    ctx.save();
    ctx.strokeStyle = token("--text-secondary");
    ctx.fillStyle = token("--text-secondary");
    ctx.lineWidth = ratio;
    ctx.font = `${String(11 * ratio)}px ${token("--font-ui")}`;
    for (const mark of this.marks) {
      const x = Math.round(plot.valToPos(mark.x, "x", true));
      const right = x > bbox.left + bbox.width * 0.6;
      ctx.beginPath();
      ctx.moveTo(x, bbox.top);
      ctx.lineTo(x, bbox.top + bbox.height);
      ctx.stroke();
      ctx.textAlign = right ? "right" : "left";
      const y = mark.low === true ? bbox.top + bbox.height - 6 * ratio : bbox.top + 11 * ratio;
      ctx.fillText(mark.label, x + (right ? -4 : 4) * ratio, y);
    }
    ctx.restore();
  }
}
