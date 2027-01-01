import { AxeBuilder } from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import { open, settle } from "./page";

for (const colorScheme of ["light", "dark"] as const) {
  test(`no accessibility violations in the ${colorScheme} theme`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    await open(page);
    await page.getByRole("button", { name: "What a control variate does" }).click();
    await settle(page);
    for (const summary of await page.locator("summary").all()) {
      await summary.click();
    }
    const { violations } = await new AxeBuilder({ page }).analyze();
    expect(violations.map((one) => `${one.id}: ${one.nodes[0]?.html ?? ""}`)).toEqual([]);
  });
}

test("every chart offers its data as a table", async ({ page }) => {
  await open(page);
  const panels = await page.locator(".panel").all();
  expect(panels).toHaveLength(5);
  for (const panel of panels) {
    await expect(panel.locator("details").getByRole("table")).toHaveCount(0);
    await panel.getByText("Show as a table").click();
    const rows = panel.locator("details").getByRole("row");
    await expect.poll(() => rows.count()).toBeGreaterThan(5);
    await expect(rows.nth(1).getByRole("cell").first()).toHaveText(/\d/);
  }
});

test("an open table follows the inputs", async ({ page }) => {
  await open(page);
  const panel = page.locator(".panel").first();
  const rows = panel.locator("details").getByRole("row");
  await panel.getByText("Show as a table").click();
  await expect(rows).toHaveCount(8);
  await page.getByRole("slider", { name: "Paths" }).fill("2");
  await settle(page);
  await expect(rows).toHaveCount(4);
});
