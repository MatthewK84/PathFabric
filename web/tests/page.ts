import { expect } from "@playwright/test";
import type { Locator, Page } from "@playwright/test";

/** The large number beside a label in the results. */
export function metric(page: Page, label: string): Locator {
  const cell = page
    .locator(".metrics > div")
    .filter({ has: page.getByText(label, { exact: true }) });
  return cell.locator(".value");
}

/** Wait for the results that belong to the current inputs. */
export async function settle(page: Page): Promise<void> {
  await expect(page.locator("main")).toHaveAttribute("aria-busy", "false");
}

export async function open(page: Page, query = ""): Promise<void> {
  await page.goto(`/${query}`);
  await settle(page);
}

/** Both ends of an interval such as "1.2 to 3.4". */
export async function ends(page: Page, label: string): Promise<[number, number]> {
  const [low = Number.NaN, high = Number.NaN] = (await metric(page, label).innerText())
    .split(" to ")
    .map(Number);
  return [low, high];
}
