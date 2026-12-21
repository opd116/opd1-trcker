// R227 (user, 2026-12-21): another player's Recent matches open the match as a small window over the profile,
// laid out like the Live match: Live's team strip and rows (party spine, portrait, name, agent, rank) plus Kills,
// Deaths and Assists only. The profile's owner stands out; Close / the backdrop / Escape return to the profile; the
// user's own recent matches keep the full scoreboard.
import { expect, test, type Page } from "@playwright/test";
import { PUUID } from "../src/lib/demo/cdv8";
import { checkClipping, checkOverlap, checkScrolling } from "./checks";
import { gotoApp, routeMedia, screenNav } from "./harness";

const MARA = PUUID.mara!;
const FAHAD = PUUID.fahad!;
const drawer = (page: Page) => page.getByRole("dialog", { name: /profile$/ });
const mini = (page: Page) => page.getByRole("dialog", { name: "Match" });

async function openRecent(page: Page, puuid: string): Promise<void> {
  await routeMedia(page);
  await gotoApp(page, `/?scene=ingame&profile=${puuid}`);
  await expect(drawer(page)).toHaveAttribute("aria-busy", "false");
  await drawer(page).locator(".rm .row.link").first().click();
}

for (const [w, h] of [
  [700, 860],
  [680, 760],
] as const) {
  test(`another player's recent match opens the small window at ${w}×${h}`, async ({ page }) => {
    await page.setViewportSize({ width: w, height: h });
    await openRecent(page, MARA);
    const m = mini(page);
    await expect(m).toHaveAttribute("aria-busy", "false");
    // The profile stays where it was, under the window.
    await expect(screenNav(page, "Live")).toHaveClass(/active/);
    await expect(drawer(page)).toBeVisible();
    await expect(m.locator(".mteam")).toHaveCount(2);
    await expect(m.locator(".mrow")).toHaveCount(10);
    for (const t of await m.locator(".mteam").all()) {
      const heads = (await t.locator(".mhead > *").allTextContents()).map((s) => s.trim()).filter(Boolean);
      expect(heads.slice(1)).toEqual(["Rank", "K", "D", "A"]);
    }
    // Only K, D and A: no K/D, ACS, ADR, HS% or halves.
    for (const gone of ["K/D", "ACS", "ADR", "HS%"]) await expect(m.getByText(gone, { exact: true })).toHaveCount(0);
    await expect(m.getByText(/First half|overtime/)).toHaveCount(0);
    // The owner stands out; parties draw Live's spine (the demo: a duo with the owner, a trio on the other team).
    await expect(m.locator(".mrow.owner")).toHaveCount(1);
    await expect(m.locator(".mrow.owner .brk")).toHaveCount(4);
    await expect(m.locator(".mrow.owner .owner-name")).toHaveCount(1);
    // Players of the user's current match (the demo's In Game roster) have their names marked too.
    expect(await m.locator(".now-name").count()).toBeGreaterThan(0);
    await expect(m.locator(".mrow .party-link")).toHaveCount(5);
    expect(await checkClipping(page)).toEqual([]);
    expect(await checkOverlap(page)).toEqual([]);
    expect(await checkScrolling(page)).toEqual([]);
    // At the app's window (fixed 700×860, R212) both teams fit the small window without scrolling.
    if (w === 700) expect(await m.evaluate((el) => el.scrollHeight - el.clientHeight)).toBeLessThanOrEqual(0);
    if (w === 700) await page.screenshot({ path: "test-results/mini-board/mini-700.png" });
    // Escape closes the window only; the profile is still open.
    await page.keyboard.press("Escape");
    await expect(mini(page)).toHaveCount(0);
    await expect(drawer(page)).toBeVisible();
    // The close button and the backdrop do the same.
    await drawer(page).locator(".rm .row.link").first().click();
    await mini(page).getByRole("button", { name: "Close" }).click();
    await expect(mini(page)).toHaveCount(0);
    await drawer(page).locator(".rm .row.link").first().click();
    await page.mouse.click(5, h - 5);
    await expect(mini(page)).toHaveCount(0);
    await expect(drawer(page)).toBeVisible();
  });
}

test("the user's own recent match keeps the full scoreboard", async ({ page }) => {
  await openRecent(page, FAHAD);
  await expect(screenNav(page, "History")).toHaveClass(/active/);
  await expect(page.locator("main .hero")).toHaveCount(1);
  await expect(mini(page)).toHaveCount(0);
});
