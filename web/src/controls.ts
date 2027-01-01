import { LEVELS, PATH_COUNTS } from "./calibration";
import { EXAMPLES } from "./examples";
import { count, percent } from "./format";
import { LIMITS } from "./limits";
import type { NumericKey } from "./limits";
import { DEFAULTS, FAMILIES, barrierOf, isFamily, strikeOf } from "./params";
import type { Params } from "./params";

interface SliderSpec {
  readonly key: Exclude<NumericKey, "seed">;
  readonly label: string;
  readonly show: (params: Params) => string;
}

const SLIDERS: readonly SliderSpec[] = [
  { key: "spot", label: "Spot", show: (p) => p.spot.toFixed(0) },
  {
    key: "strikePct",
    label: "Strike, % of spot",
    show: (p) => `${p.strikePct.toFixed(0)}% (${strikeOf(p).toFixed(2)})`,
  },
  {
    key: "barrierPct",
    label: "Barrier, % above spot or strike",
    show: (p) => `${p.barrierPct.toFixed(0)}% (${barrierOf(p).toFixed(2)})`,
  },
  { key: "volPct", label: "Volatility", show: (p) => `${p.volPct.toFixed(0)}%` },
  { key: "ratePct", label: "Rate", show: (p) => `${p.ratePct.toFixed(2)}%` },
  { key: "maturity", label: "Maturity, years", show: (p) => p.maturity.toFixed(2) },
];

function element<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  properties: Partial<HTMLElementTagNameMap[K]> = {},
): HTMLElementTagNameMap[K] {
  return Object.assign(document.createElement(tag), properties);
}

/** Owns the input form. Calls `changed` with a fresh `Params` on every edit. */
export class Controls {
  private readonly point = element("p", { className: "point", hidden: true });
  private readonly refreshers: ((params: Params) => void)[] = [];

  constructor(
    form: HTMLFormElement,
    private params: Params,
    private readonly changed: (params: Params) => void,
  ) {
    form.addEventListener("submit", (event) => {
      event.preventDefault();
    });
    form.append(
      this.exampleField(),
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

  private update(change: Partial<Params>, point = ""): void {
    this.params = { ...this.params, ...change };
    this.point.textContent = point;
    this.point.hidden = point === "";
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

  /** Buttons that fill in every input and say what to look at. */
  private exampleField(): HTMLElement {
    const group = element("fieldset", { className: "group examples" });
    group.append(element("legend", { textContent: "Examples" }));
    for (const example of EXAMPLES) {
      const button = element("button", { type: "button", textContent: example.name });
      button.addEventListener("click", () => {
        this.update(example.params, example.point);
      });
      group.append(button);
    }
    this.point.setAttribute("role", "status");
    group.append(this.point);
    return group;
  }

  private familyField(): HTMLElement {
    const select = element("select");
    select.append(...FAMILIES.map((f) => new Option(f.label, f.id)));
    this.refreshers.push((params) => {
      select.value = params.family;
    });
    select.addEventListener("change", () => {
      if (isFamily(select.value)) {
        this.update({ family: select.value });
      }
    });
    return this.field("family", "Payoff", select);
  }

  private slider(spec: SliderSpec): HTMLElement {
    const input = element("input", { type: "range" });
    const limit = LIMITS[spec.key];
    input.min = String(limit.min);
    input.max = String(limit.max);
    input.step = String(limit.step);
    this.refreshers.push((params) => {
      input.value = String(params[spec.key]);
    });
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
    this.refreshers.push((params) => {
      input.value = String(PATH_COUNTS.indexOf(params.paths));
    });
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
      this.refreshers.push((params) => {
        input.checked = level === params.level;
      });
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
      const input = element("input", { type: "checkbox" });
      this.refreshers.push((params) => {
        input.checked = params[key];
      });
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
    const input = element("input", { type: "number", min: "0", step: "1" });
    input.max = String(LIMITS.seed.max);
    this.refreshers.push((params) => {
      // Leave the text alone while someone types the same number.
      if (input.valueAsNumber !== params.seed) {
        input.value = String(params.seed);
      }
    });
    input.addEventListener("input", () => {
      if (input.value !== "" && input.checkValidity()) {
        this.update({ seed: input.valueAsNumber });
      }
    });
    return this.field("seed", "Random seed", input);
  }
}
