import { expect, test } from "@playwright/test";
import type { Page } from "@playwright/test";
import { fromQuery, toQuery } from "../src/link";
import { DEFAULTS } from "../src/params";
import type { Params } from "../src/params";
import { ends, metric, open, settle } from "./page";

const EVERY_INPUT: Params = {
  family: "asian_geometric_call",
  spot: 250,
  strikePct: 111,
  volPct: 33,
  ratePct: 2.75,
  maturity: 1.35,
  barrierPct: 44,
  paths: 2048,
  level: 0.95,
  seed: 4294967295,
  antithetic: true,
  control: false,
};

test("a link carries every input", () => {
  expect(fromQuery(toQuery(EVERY_INPUT))).toEqual(EVERY_INPUT);
  expect(toQuery(DEFAULTS)).toBe("");
});

test("invalid values in a link fall back one by one", () => {
  const bad = [
    "payoff=swap&spot=-5&strike=9999&vol=abc&rate=1e1&maturity=&barrier=0x1F",
    "paths=100&level=50&seed=1.5e3&antithetic=yes&control=2&other=1",
  ];
  expect(fromQuery(bad.join("&"))).toEqual(DEFAULTS);
  expect(fromQuery("spot=1&vol=35")).toEqual({ ...DEFAULTS, volPct: 35 });
  // Values between two steps move to the nearest one.
  expect(fromQuery("rate=3.3&maturity=0.52&seed=2.4")).toEqual({
    ...DEFAULTS,
    ratePct: 3.25,
    maturity: 0.5,
    seed: 2,
  });
});

test("opening a shared link restores the view", async ({ page }) => {
  await open(page);
  await page.getByLabel("Payoff", { exact: true }).selectOption("asian_geometric_call");
  await page.getByLabel("Random seed").fill("12345");
  await page.getByRole("slider", { name: "Volatility" }).fill("33");
  await page.getByLabel("95%", { exact: true }).check();
  await page.getByLabel("Antithetic pairs").check();
  await settle(page);
  await expect(page).toHaveURL(/seed=12345/);
  await expect(page).toHaveURL(/antithetic=1/);
  const price = await metric(page, "Estimated price").innerText();

  const copy = await page.context().newPage();
  await open(copy, new URL(page.url()).search);
  await expect(metric(copy, "Estimated price")).toHaveText(price);
  await expect(copy.getByLabel("Payoff", { exact: true })).toHaveValue("asian_geometric_call");
  await expect(copy.getByLabel("Random seed")).toHaveValue("12345");
  await expect(copy.getByRole("slider", { name: "Volatility" })).toHaveValue("33");
  await expect(copy.getByLabel("95%", { exact: true })).toBeChecked();
  await expect(copy.getByLabel("Antithetic pairs")).toBeChecked();
});

test("a broken link still opens the page", async ({ page }) => {
  await open(page, "?payoff=swap&spot=-5&seed=%00&paths=7");
  await expect(page.locator("#problem")).toBeHidden();
  await expect(page.getByLabel("Random seed")).toHaveValue("7");
});

test("the copy button says what it did", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "Copy link" }).click();
  await expect(page.locator("#status")).toHaveText(/Link copied|Copy this link: http/);
});

async function example(page: Page, name: string): Promise<void> {
  await open(page);
  await page.getByRole("button", { name }).click();
  await settle(page);
}

test("the first example shows a normal interval that misses", async ({ page }) => {
  await example(page, "A misleading error bar");
  const truth = Number(await metric(page, "True price").innerText());
  const [low, high] = await ends(page, "Normal 90%");
  expect(truth < low || truth > high).toBe(true);
  const [wideLow, wideHigh] = await ends(page, "Conformal 90%");
  expect(truth).toBeGreaterThan(wideLow);
  expect(truth).toBeLessThan(wideHigh);
});

test("the second example shows the noise a control variate removes", async ({ page }) => {
  await example(page, "What a control variate does");
  const width = async (): Promise<number> => {
    const [low, high] = await ends(page, "Normal 90%");
    return high - low;
  };
  const narrow = await width();
  await page.getByLabel("Control variate").uncheck();
  await expect.poll(async () => Math.round((await width()) / narrow)).toBeGreaterThan(30);
  await expect(page.locator(".point")).toBeHidden();
});

test("the third example shows coverage under a wrong volatility", async ({ page }) => {
  await example(page, "A wrong model");
  const panel = page.locator(".panel").filter({ hasText: "Coverage if the volatility is wrong" });
  await panel.getByText("Show as a table").click();
  const row = panel.getByRole("row").filter({ has: page.getByRole("rowheader", { name: "30%" }) });
  await expect(row.getByRole("cell").first()).toHaveText(/^7[0-4]%$/);
});
