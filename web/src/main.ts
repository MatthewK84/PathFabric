// Operator: a quant or engineer reviewing the method for ten minutes, on a laptop
// or phone, comparing intervals as inputs change.
import "uplot/dist/uPlot.min.css";
import "./styles/tokens.css";
import "./styles/app.css";
import { MIN_PRICE_SHARE } from "./calibration";
import { Controls } from "./controls";
import { Dashboard } from "./dashboard";
import { Engine } from "./engine";
import { Address, fromQuery } from "./link";
import { metricsOf, renderMetrics } from "./metrics";
import type { Params } from "./params";
import type { RegimePoint, SimulationReport } from "./protocol";

function find<T extends Element>(selector: string, type: new () => T): T {
  const match = document.querySelector(selector);
  if (!(match instanceof type)) {
    throw new Error(`Page is missing ${selector}`);
  }
  return match;
}

/** Inline notice above the results. */
class Notice {
  constructor(private readonly host: HTMLElement) {}

  hide(): void {
    this.host.hidden = true;
  }

  show(tone: "critical" | "caution", text: string, retry?: () => void): void {
    this.host.dataset.tone = tone;
    this.host.replaceChildren(document.createTextNode(text));
    if (retry !== undefined) {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = "Try again";
      button.addEventListener("click", retry);
      this.host.append(button);
    }
    this.host.hidden = false;
  }
}

const WORTHLESS =
  "This contract is almost worthless, so it falls outside the calibrated range. " +
  "The coverage target does not apply.";

/** Shows results, progress and failures. */
class Page {
  private readonly shell = find("main", HTMLElement);
  private readonly status = find("#status", HTMLElement);
  private readonly metrics = find("#metrics", HTMLElement);
  private readonly notice = new Notice(find("#problem", HTMLElement));
  private readonly dashboard = new Dashboard(find("#charts", HTMLElement));

  busy(): void {
    this.shell.setAttribute("aria-busy", "true");
  }

  clear(): void {
    this.notice.hide();
  }

  report(params: Params, result: SimulationReport): void {
    renderMetrics(this.metrics, metricsOf(params, result));
    this.dashboard.draw(params, result);
    this.shell.setAttribute("aria-busy", "false");
    this.status.textContent = `Ran in your browser in ${result.milliseconds.toFixed(0)} ms`;
    if (result.reference < MIN_PRICE_SHARE * params.spot) {
      this.notice.show("caution", WORTHLESS);
      return;
    }
    this.notice.hide();
  }

  regime(points: readonly RegimePoint[], level: number): void {
    this.dashboard.drawRegime(points, level);
  }

  say(text: string): void {
    this.status.textContent = text;
  }

  fail(message: string, retry: () => void): void {
    this.status.textContent = "Simulation failed";
    this.notice.show("critical", `The engine stopped: ${message}.`, retry);
  }
}

function start(): void {
  const light = matchMedia("(prefers-color-scheme: light)").matches;
  document.documentElement.dataset.theme = light ? "light" : "dark";

  const page = new Page();
  const address = new Address();
  let regimeKey = "";
  const changed = (params: Params): void => {
    page.busy();
    address.follow(params);
    engine.request(params);
    const key = `${String(params.level)}:${String(params.seed)}`;
    if (key !== regimeKey) {
      regimeKey = key;
      engine.requestRegime(params.level, params.seed);
    }
  };
  const controls = new Controls(
    find("#controls", HTMLFormElement),
    fromQuery(location.search),
    changed,
  );
  const restart = (): void => {
    page.clear();
    regimeKey = "";
    engine.restart();
    changed(controls.current);
  };
  const engine = new Engine((message): void => {
    if (message.kind === "report") {
      page.report(message.params, message.report);
    } else if (message.kind === "regime") {
      page.regime(message.points, message.level);
    } else if (message.kind === "error") {
      page.fail(message.message, restart);
    }
  });
  find("#share", HTMLButtonElement).addEventListener("click", () => {
    void share(Address.to(controls.current), page);
  });
  changed(controls.current);
}

/** Copy a link to this view, or show it if the clipboard is closed to us. */
async function share(path: string, page: Page): Promise<void> {
  const link = new URL(path, location.href).href;
  try {
    await navigator.clipboard.writeText(link);
    page.say("Link copied");
  } catch {
    page.say(`Copy this link: ${link}`);
  }
}

start();
