import { BOX, LEVELS, PATH_COUNTS } from "./calibration";
import { count, percent } from "./format";
import { DEFAULTS, FAMILIES, barrierOf, isFamily, strikeOf } from "./params";
import type { Params } from "./params";

type NumericKey = "spot" | "strikePct" | "volPct" | "ratePct" | "maturity" | "barrierPct";

interface SliderSpec {
  readonly key: NumericKey;
  readonly label: string;
  readonly min: number;
  readonly max: number;
  readonly step: number;
  readonly show: (params: Params) => string;
}

const hundred = (value: number): number => Math.round(100 * value);

/** Limits equal the calibration box, so every setting has a calibrated table. */
const SLIDERS: readonly SliderSpec[] = [
  { key: "spot", label: "Spot", min: 20, max: 500, step: 1, show: (p) => p.spot.toFixed(0) },
  {
    key: "strikePct",
    label: "Strike, % of spot",
    min: hundred(BOX.moneyness[0] ?? 0.8),
    max: hundred(BOX.moneyness[1] ?? 1.5),
    step: 1,
    show: (p) => `${p.strikePct.toFixed(0)}% (${strikeOf(p).toFixed(2)})`,
  },
  {
    key: "barrierPct",
    label: "Barrier, % above spot or strike",
    min: hundred((BOX.barrier[0] ?? 1.05) - 1),
    max: hundred((BOX.barrier[1] ?? 1.8) - 1),
    step: 1,
    show: (p) => `${p.barrierPct.toFixed(0)}% (${barrierOf(p).toFixed(2)})`,
  },
  {
    key: "volPct",
    label: "Volatility",
    min: hundred(BOX.vol[0] ?? 0.1),
    max: hundred(BOX.vol[1] ?? 0.5),
    step: 1,
    show: (p) => `${p.volPct.toFixed(0)}%`,
  },
  {
    key: "ratePct",
    label: "Rate",
    min: hundred(BOX.rate[0] ?? 0),
    max: hundred(BOX.rate[1] ?? 0.08),
    step: 0.25,
    show: (p) => `${p.ratePct.toFixed(2)}%`,
  },
  {
    key: "maturity",
    label: "Maturity, years",
    min: BOX.maturity[0] ?? 0.1,
    max: BOX.maturity[1] ?? 2,
    step: 0.05,
    show: (p) => p.maturity.toFixed(2),
  },
];

function element<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  properties: Partial<HTMLElementTagNameMap[K]> = {},
): HTMLElementTagNameMap[K] {
  return Object.assign(document.createElement(tag), properties);
}

/** Owns the input form. Calls `changed` with a fresh `Params` on every edit. */
export class Controls {
  private params: Params = DEFAULTS;
  private readonly refreshers: ((params: Params) => void)[] = [];

  constructor(
    form: HTMLFormElement,
    private readonly changed: (params: Params) => void,
  ) {
    form.addEventListener("submit", (event) => {
      event.preventDefault();
    });
    form.append(
      this.familyField(),
      ...SLIDERS.map((spec) => this.slider(spec)),
      this.pathsField(),
      this.levelField(),
      this.varianceField(),
      this.seedField(),
    );
    this.refresh();
  }

  get current(): Params {
    return this.params;
  }

  private update(change: Partial<Params>): void {
    this.params = { ...this.params, ...change };
    this.refresh();
    this.changed(this.params);
  }

  private refresh(): void {
    for (const refresher of this.refreshers) {
      refresher(this.params);
    }
  }

  private field(
    id: string,
    label: string,
    input: HTMLElement,
    show?: (params: Params) => string,
  ): HTMLElement {
    input.id = id;
    const wrapper = element("div", { className: "field" });
    wrapper.append(element("label", { htmlFor: id, textContent: label }));
    if (show !== undefined) {
      const output = element("output");
      output.htmlFor.add(id);
      wrapper.append(output);
      this.refreshers.push((params) => {
        output.textContent = show(params);
        input.setAttribute("aria-valuetext", show(params));
      });
    }
    wrapper.append(input);
    return wrapper;
  }

  private familyField(): HTMLElement {
    const select = element("select");
    select.append(
      ...FAMILIES.map((f) => new Option(f.label, f.id, false, f.id === DEFAULTS.family)),
    );
    select.addEventListener("change", () => {
      if (isFamily(select.value)) {
        this.update({ family: select.value });
      }
    });
    return this.field("family", "Payoff", select);
  }

  private slider(spec: SliderSpec): HTMLElement {
    const input = element("input", { type: "range" });
    input.min = String(spec.min);
    input.max = String(spec.max);
    input.step = String(spec.step);
    input.value = String(DEFAULTS[spec.key]);
    input.addEventListener("input", () => {
      this.update({ [spec.key]: input.valueAsNumber });
    });
    const field = this.field(spec.key, spec.label, input, spec.show);
    if (spec.key === "barrierPct") {
      this.refreshers.push((params) => {
        field.hidden = params.family !== "up_and_out_call";
      });
    }
    return field;
  }

  private pathsField(): HTMLElement {
    const input = element("input", { type: "range", min: "0", step: "1" });
    input.max = String(PATH_COUNTS.length - 1);
    input.value = String(PATH_COUNTS.indexOf(DEFAULTS.paths));
    input.addEventListener("input", () => {
      this.update({ paths: PATH_COUNTS[input.valueAsNumber] ?? DEFAULTS.paths });
    });
    return this.field("paths", "Paths", input, (params) => count(params.paths));
  }

  private levelField(): HTMLElement {
    const group = element("fieldset", { className: "group" });
    group.append(element("legend", { textContent: "Target coverage" }));
    for (const level of LEVELS) {
      const input = element("input", { type: "radio", name: "level" });
      input.checked = level === DEFAULTS.level;
      input.addEventListener("change", () => {
        this.update({ level });
      });
      const label = element("label");
      label.append(input, percent(level));
      group.append(label);
    }
    return group;
  }

  private varianceField(): HTMLElement {
    const group = element("fieldset", { className: "group" });
    group.append(element("legend", { textContent: "Variance reduction" }));
    const switches = [
      { key: "antithetic", label: "Antithetic pairs" },
      { key: "control", label: "Control variate" },
    ] as const;
    for (const { key, label: text } of switches) {
      const input = element("input", { type: "checkbox", checked: DEFAULTS[key] });
      input.addEventListener("change", () => {
        this.update({ [key]: input.checked });
      });
      const label = element("label");
      label.append(input, text);
      group.append(label);
    }
    return group;
  }

  private seedField(): HTMLElement {
    const input = element("input", { type: "number", min: "0", max: "4294967295", step: "1" });
    input.value = String(DEFAULTS.seed);
    input.addEventListener("input", () => {
      if (input.value !== "" && input.checkValidity()) {
        this.update({ seed: input.valueAsNumber });
      }
    });
    return this.field("seed", "Random seed", input);
  }
}
