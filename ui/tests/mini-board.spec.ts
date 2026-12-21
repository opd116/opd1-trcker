// R227 (user, 2026-12-21): another player's Recent matches open the match as the small board laid out like the Live
// match: the map box, result and score, then one panel per team with Kills, Deaths and Assists in their own columns.
// Both teams fit the window without scrolling; the user's own rows keep the full scoreboard; Back reopens the drawer.
import { expect, test, type Page } from "@playwright/test";
import { PUUID } from "../src/lib/demo/cdv8";
import { checkClipping, checkOverlap, checkScrolling } from "./checks";
import { gotoApp, routeMedia, screenNav } from "./harness";

const MARA = PUUID.mara!;
const FAHAD = PUUID.fahad!;
const dialog = (page: Page) => page.getByRole("dialog");

async function openRecent(page: Page, puuid: string): Promise<void> {
  await routeMedia(page);
  await gotoApp(page, `/?scene=ingame&profile=${puuid}`);
  await expect(dialog(page)).toHaveAttribute("aria-busy", "false");
  await dialog(page).locator(".rm .row.link").first().click();
  await expect(screenNav(page, "History")).toHaveClass(/active/);
  await expect(page.locator('main .match[aria-busy="false"]')).toHaveCount(1);
}

for (const [w, h] of [
  [700, 860],
  [680, 760],
] as const) {
  test(`another player's recent match opens the small board at ${w}×${h}`, async ({ page }) => {
    await page.setViewportSize({ width: w, height: h });
    await openRecent(page, MARA);
    const teams = page.locator("main .mteam");
    await expect(teams).toHaveCount(2);
    await expect(page.locator("main .hero")).toHaveCount(0);
    await expect(page.locator("main .mrow")).toHaveCount(10);
    for (const t of await teams.all()) {
      for (const label of ["Rank", "K", "D", "A", "K/D", "ACS"]) await expect(t.locator(".mhead").getByText(label, { exact: true })).toBeVisible();
    }
    // The profiled player's row carries the mark.
    await expect(page.locator("main .mrow.mark")).toHaveCount(1);
    await expect(page.locator("main .match .back")).toHaveText("Mara");
    expect(await checkClipping(page)).toEqual([]);
    expect(await checkOverlap(page)).toEqual([]);
    // At the app's window both teams fit without scrolling.
    expect(await checkScrolling(page, w === 700)).toEqual([]);
    if (w === 700) await page.screenshot({ path: "test-results/mini-board/mini-700.png" });
    // Back reopens Mara's drawer.
    await page.locator("main .match .back").click();
    await expect(dialog(page)).toHaveAttribute("aria-label", "Mara profile");
  });
}

test("the user's own recent match keeps the full scoreboard", async ({ page }) => {
  await openRecent(page, FAHAD);
  await expect(page.locator("main .hero")).toHaveCount(1);
  await expect(page.locator("main .mteam")).toHaveCount(0);
});
