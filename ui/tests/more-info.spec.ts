// R216, R222: a profile opened from Live (Glance included) asks Riot nothing by itself; it shows the player's last 5
// with K/D and HS% under a lock whose button is `Show last 20 matches stats`. A press queues the request (busy, no second press, the focus stays on the button), the
// button goes once it is done, and the state survives a close or another player's profile. A failure waits out its
// backoff before the button takes a press again. Opens from anywhere else, and the user's own page, show no button.
// The DEV demo answers the request (demo/moreInfo.ts); `?fail=more:N` fails the first N, `?more=<state>` presets one.
import { expect, test, type Page } from "@playwright/test";
import { PUUID } from "../src/lib/demo/cdv8";
import { checkText } from "./checks";
import { gotoApp, NOW, routeMedia } from "./harness";

test.use({ viewport: { width: 700, height: 860 } });

const MARA = PUUID.mara!;
/** demo/moreInfo.ts `DEMO_BACKOFF_MS` (Rust's `more_info::BACKOFF_FIRST`). */
const BACKOFF_MS = 15_000;

const dialog = (page: Page) => page.getByRole("dialog");
const more = (page: Page) => dialog(page).getByRole("button", { name: /^(Show last 20 matches stats|Try again)$/ });

/** Opens `name`'s profile from their Live card, as a user would. */
async function openFromCard(page: Page, name: string): Promise<void> {
  await page.locator("main [data-row]").filter({ hasText: name }).first().click();
  await expect(dialog(page)).toHaveAttribute("aria-label", `${name} profile`);
}

test("from a Live card: one press runs the request, the button goes once done and stays gone after a close", async ({ page }) => {
  await routeMedia(page);
  await gotoApp(page, "/?scene=ingame");
  await openFromCard(page, "Sable");
  const b = more(page);
  await expect(b).toHaveText("Show last 20 matches stats");
  // R222: locked, K/D and HS% show no value, only the lock's stand-in.
  const lockedCells = dialog(page).locator(".stat.locked");
  await expect(lockedCells).toHaveCount(2);
  await expect(dialog(page).getByText("K/D and Headshot % are locked")).toBeVisible();
  await expect(b).toHaveAttribute("aria-disabled", "false");
  await expect(b).toHaveAttribute("aria-busy", "false");

  await b.focus();
  await page.keyboard.press("Enter");
  await expect(b).toHaveAttribute("aria-busy", "true");
  await expect(b).toHaveAttribute("aria-disabled", "true");
  // aria-disabled, not disabled: the press keeps its focus (and a second press does nothing).
  await expect(b).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(b).toHaveCount(0);
  // Its focus moves to the dialog, not out of it.
  await expect(dialog(page)).toBeFocused();
  // Unlocked: the act's K/D and HS% are shown.
  await expect(lockedCells).toHaveCount(0);
  await expect(dialog(page).getByText("K/D and Headshot % are locked")).toHaveCount(0);

  // Closed and opened again: done stays done.
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0);
  await openFromCard(page, "Sable");
  await expect(dialog(page)).toHaveAttribute("aria-busy", "false");
  await expect(more(page)).toHaveCount(0);

  // Another player has their own state.
  await page.keyboard.press("Escape");
  await openFromCard(page, "Kilo");
  await expect(more(page)).toHaveText("Show last 20 matches stats");
});

test("a request keeps running while the drawer is closed or shows another player", async ({ page }) => {
  await routeMedia(page);
  await gotoApp(page, "/?scene=ingame");
  await openFromCard(page, "Sable");
  await more(page).click();
  await page.keyboard.press("Escape");
  await openFromCard(page, "Kilo");
  await expect(more(page)).toHaveAttribute("aria-busy", "false");
  await page.keyboard.press("Escape");
  await openFromCard(page, "Sable");
  // Queued (150 ms) then loading (700 ms) in the demo: either it is still busy or it is already done.
  await expect(more(page)).toHaveCount(0);
});

test("a failed request: Try again only after the backoff, then it runs", async ({ page }) => {
  await routeMedia(page);
  await page.clock.install({ time: NOW });
  await gotoApp(page, "/?scene=ingame&fail=more:1");
  await openFromCard(page, "Sable");
  await more(page).click();
  const b = more(page);
  await expect(b).toHaveText("Try again");
  await expect(b).toHaveAttribute("aria-disabled", "true");
  await expect(b).toHaveAttribute("aria-busy", "false");
  // A press inside the backoff asks nothing (forced: Playwright itself waits for an aria-disabled button).
  await b.click({ force: true });
  await page.waitForTimeout(400);
  await expect(b).toHaveText("Try again");
  await expect(b).toHaveAttribute("aria-busy", "false");

  await page.clock.runFor(BACKOFF_MS + 200);
  await expect(b).toHaveAttribute("aria-disabled", "false");
  await b.click();
  await expect(more(page)).toHaveCount(0);
});

test("no button: the user's own page, and a profile opened from another screen or a scoreboard", async ({ page }) => {
  await routeMedia(page);
  await gotoApp(page, "/?scene=ingame");
  await openFromCard(page, "Fahad");
  await expect(dialog(page).getByRole("button", { name: "Competitive stats" })).toBeVisible();
  await expect(more(page)).toHaveCount(0);
  await page.keyboard.press("Escape");

  // Saved players → a saved row.
  await gotoApp(page, `/?scene=ingame&screen=saved&profile=${MARA}`);
  await expect(dialog(page)).toHaveAttribute("aria-busy", "false");
  await expect(more(page)).toHaveCount(0);

  // A profile opened over Live by the demo's own route is a Live profile (the visual references draw it).
  await gotoApp(page, `/?scene=ingame&profile=${MARA}`);
  await expect(more(page)).toHaveCount(1);
});

test("Glance: a row opens the full window's profile, from Live", async ({ page }) => {
  await routeMedia(page);
  await page.setViewportSize({ width: 420, height: 420 });
  await gotoApp(page, "/?scene=ingame&glance=1");
  await page.locator(".glance-body [data-row]").filter({ has: page.locator("img") }).and(page.getByRole("button", { name: /Sable/ })).click();
  await page.setViewportSize({ width: 700, height: 860 });
  await expect(dialog(page)).toHaveAttribute("aria-label", "Sable profile");
  await expect(more(page)).toHaveText("Show last 20 matches stats");
});

test("the button's states fit at both window sizes, with no clipped text", async ({ page }) => {
  await routeMedia(page);
  for (const state of ["", "queued", "loading", "failed"]) {
    for (const [w, h] of [
      [700, 860],
      [680, 760],
    ] as const) {
      await page.setViewportSize({ width: w, height: h });
      await gotoApp(page, `/?scene=ingame&profile=${MARA}${state ? `&more=${state}` : ""}`);
      await expect(dialog(page)).toHaveAttribute("aria-busy", "false");
      const b = more(page);
      await expect(b).toBeVisible();
      const box = (await b.boundingBox())!;
      const body = (await dialog(page).locator(".body").boundingBox())!;
      expect(box.x, `${state || "idle"} ${w}×${h}`).toBeGreaterThanOrEqual(body.x);
      expect(box.x + box.width).toBeLessThanOrEqual(body.x + body.width);
      const report = await checkText(page);
      expect(report.clip.filter((m) => m.includes("button.more")), `${state || "idle"} ${w}×${h}`).toEqual([]);
    }
  }
  // `done`: nothing to request.
  await gotoApp(page, `/?scene=ingame&profile=${MARA}&more=done`);
  await expect(dialog(page)).toHaveAttribute("aria-busy", "false");
  await expect(more(page)).toHaveCount(0);
});
