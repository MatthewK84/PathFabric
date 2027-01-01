import { readFile } from "node:fs/promises";
import { expect, test } from "@playwright/test";
import type { Locator, Page } from "@playwright/test";
import { Family, Request, initSync, simulate } from "../src/wasm/pathfabric_wasm";

function metric(page: Page, label: string): Locator {
  const cell = page
    .locator(".metrics > div")
    .filter({ has: page.getByText(label, { exact: true }) });
  return cell.locator(".value");
}

async function settle(page: Page): Promise<void> {
  await expect(page.locator("main")).toHaveAttribute("aria-busy", "false");
}

async function slide(page: Page, label: string, value: number): Promise<void> {
  await page.getByRole("slider", { name: label }).fill(String(value));
  await settle(page);
}

test("Wasm matches the native golden values", async () => {
  initSync({ module: await readFile("src/wasm/pathfabric_wasm_bg.wasm") });
  const request = new Request();
  request.family = Family.UpAndOutCall;
  request.control = true;
  const report = simulate(
    request,
    Uint32Array.of(8192),
    Float64Array.of(1.7),
    Float64Array.of(2, 2, 2),
  );
  // The same constants are pinned in crates/pathfabric/tests/golden.rs.
  expect(report.series[0]).toBeCloseTo(3.78684153, 9);
  expect(report.series[1]).toBeCloseTo(0.0593021531, 9);
  expect(report.reference).toBeCloseTo(3.8218857565, 8);
});

test("Wasm matches the native batched values", async () => {
  initSync({ module: await readFile("src/wasm/pathfabric_wasm_bg.wasm") });
  const request = new Request();
  request.family = Family.AsianArithmeticCall;
  request.control = true;
  const report = simulate(
    request,
    Uint32Array.of(8192),
    Float64Array.of(1.7),
    Float64Array.of(2, 2, 2),
  );
  // The same constants are pinned in crates/pathfabric/tests/golden.rs.
  expect(report.series[0]).toBeCloseTo(5.8583119987, 9);
  expect(report.series[1]).toBeCloseTo(0.0025121751, 9);
});

test("bad engine inputs throw a readable error", async () => {
  initSync({ module: await readFile("src/wasm/pathfabric_wasm_bg.wasm") });
  const request = new Request();
  request.vol = Number.NaN;
  expect(() =>
    simulate(request, Uint32Array.of(128), Float64Array.of(1), Float64Array.of(1, 1, 1)),
  ).toThrow(/vol is NaN/);
});

test("every payoff and method renders without errors", async ({ page }) => {
  const problems: string[] = [];
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (message) => {
    if (message.type() === "error") {
      problems.push(message.text());
    }
  });
  await page.goto("/");
  await settle(page);
  const payoffs = await page.getByLabel("Payoff", { exact: true }).locator("option").all();
  expect(payoffs).toHaveLength(5);
  for (const option of payoffs) {
    await page
      .getByLabel("Payoff", { exact: true })
      .selectOption(await option.getAttribute("value"));
    for (const level of ["80%", "99%"]) {
      await page.getByLabel(level, { exact: true }).check();
      await page.getByLabel("Antithetic pairs").click();
      await settle(page);
      await expect(metric(page, "Estimated price")).toHaveText(/^\d+\.\d+$/);
    }
  }
  await expect(page.locator("#problem")).toBeHidden();
  expect(problems).toEqual([]);
});

test("a seed reproduces its result and a new seed changes it", async ({ page }) => {
  await page.goto("/");
  await settle(page);
  const price = metric(page, "Estimated price");
  const first = await price.innerText();
  await page.getByLabel("Random seed").fill("8");
  await expect(price).not.toHaveText(first);
  await page.getByLabel("Random seed").fill("7");
  await expect(price).toHaveText(first);
});

test("the control variate narrows an arithmetic Asian interval", async ({ page }) => {
  await page.goto("/");
  await settle(page);
  await page.getByLabel("Payoff", { exact: true }).selectOption("asian_arithmetic_call");
  await settle(page);
  const width = async (): Promise<number> => {
    const [low = Number.NaN, high = Number.NaN] = (await metric(page, "Conformal 90%").innerText())
      .split(" to ")
      .map(Number);
    return high - low;
  };
  const narrow = await width();
  await page.getByLabel("Control variate").uncheck();
  await expect.poll(width).toBeGreaterThan(10 * narrow);
});

test("the page names the contracts used for calibration", async ({ page }) => {
  await page.goto("/");
  await settle(page);
  const caption = page.locator(".panel p").first();
  await expect(caption).toContainText("barrier 1 to 2 standard deviations away");
  await slide(page, "Barrier, % above spot or strike", 80);
  await expect(caption).toContainText("barrier over 2 standard deviations away");
  await page.getByLabel("Payoff", { exact: true }).selectOption("european_put");
  await slide(page, "Strike, % of spot", 130);
  await expect(caption).toContainText("in the money");
});

test("each Greek shows a calibrated interval around its value", async ({ page }) => {
  await page.goto("/");
  await settle(page);
  for (const name of ["Delta", "Gamma", "Vega, per 1.00 of vol"]) {
    const cell = page.locator(".metrics > div").filter({ hasText: name });
    const value = Number(await cell.locator(".value").innerText());
    const note = await cell.locator(".note").innerText();
    const ends = /^90%: (-?[\d.]+) to (-?[\d.]+)$/.exec(note);
    expect(ends, note).not.toBeNull();
    expect(Number(ends?.[1])).toBeLessThan(value);
    expect(Number(ends?.[2])).toBeGreaterThan(value);
  }
});

test("nearly worthless contracts drop the coverage claim", async ({ page }) => {
  await page.goto("/");
  await settle(page);
  await page.getByLabel("Payoff", { exact: true }).selectOption("european_call");
  await slide(page, "Volatility", 10);
  await slide(page, "Maturity, years", 0.1);
  await slide(page, "Strike, % of spot", 150);
  await expect(page.locator("#problem")).toContainText("outside the calibrated range");
});

test("a missing engine shows an error with a retry", async ({ page }) => {
  await page.route("**/*.wasm", (route) => route.abort());
  await page.goto("/");
  await expect(page.locator("#problem")).toContainText("The engine stopped");
  await page.unroute("**/*.wasm");
  await page.getByRole("button", { name: "Try again" }).click();
  await settle(page);
  await expect(page.locator("#problem")).toBeHidden();
});

for (const width of [360, 768, 1280]) {
  test(`no sideways scroll at ${String(width)}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 800 });
    await page.goto("/");
    await settle(page);
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect(overflow).toBe(0);
  });
}
