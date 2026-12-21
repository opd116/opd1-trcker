// The live-match simulator's walk-through (docs/simulation.md): the user's real captured evening, played back through
// the whole app. Menus → History, a scoreboard, Competitive → the Deathmatch → the Competitive match In Game (Glance,
// a hidden player's profile and its `Request more information`) → the next Agent Select (a `Hidden Player` profile and
// the scoreboard of one of its encounters with the user).
//
// Every step is a screenshot in test-results/sim/shots/ and a set of checks: no page error, nothing clipped or
// overlapping, the design's type, no unwanted scrollbar on Live, no hidden player's real name anywhere on screen (R96),
// no name-service ask for a player hidden in that stage (R150), every invoke the app made answered by the backend.
import { expect, test, type Page } from "@playwright/test";
import {
  checkAppBox,
  checkFonts,
  checkHiddenIntegrity,
  checkScrolling,
  checkText,
  checkType,
} from "../checks";
import { appLog, installSimBridge, report, setStage, type Stage } from "./bridge";

const SHOTS = "test-results/sim/shots";

/** Nothing under #app waits for data (the request button's own busy state is not page data, as in harness.waitIdle). */
async function idle(page: Page): Promise<void> {
  await page.waitForFunction(() => document.querySelector('#app [aria-busy="true"]:not(button.more)') === null, null, {
    timeout: 120_000,
  });
  await page.evaluate(async () => {
    await document.fonts.ready;
    const wait = (img: HTMLImageElement) =>
      img.complete ? Promise.resolve() : new Promise<void>((r) => {
        img.addEventListener("load", () => r(), { once: true });
        img.addEventListener("error", () => r(), { once: true });
      });
    await Promise.all([...document.images].map(wait));
    await new Promise<void>((r) => requestAnimationFrame(() => requestAnimationFrame(() => r())));
  });
}

/** The scoreboard's Back (its label names where it returns). */
const back = (page: Page) => page.locator("button.back").first();

/**
 * An open profile finishes loading: no skeleton tile left in it (the loadout's skin names arrive from valorant-api
 * after the page, as a `details` event). A page still loading after a minute is a problem, not a wait forever.
 */
async function profileSettled(page: Page, name: string, problems: string[]): Promise<void> {
  try {
    await expect(page.getByRole("dialog").locator('.tile[aria-hidden="true"]')).toHaveCount(0, { timeout: 60_000 });
  } catch {
    problems.push(`${name}: the loadout still shows skeletons after 60 s`);
  }
}

/** The live cards have every field (Rust's own `settle`): no skeleton left on a Live row. */
async function cardsSettled(page: Page): Promise<void> {
  await page.waitForFunction(() => document.querySelector("#app main .skel, #app main [data-row] .sk") === null, null, {
    timeout: 120_000,
  });
}

test("a real evening, played back through the whole app", async ({ page }) => {
  const problems: string[] = [];
  page.on("pageerror", (e) => problems.push(`page error: ${e.message}`));
  page.on("console", (m) => {
    if (m.type() === "error") problems.push(`console error: ${m.text()}`);
  });

  let n = 0;
  const shot = async (name: string, opts: { live?: boolean } = {}) => {
    await idle(page);
    const file = `${SHOTS}/${String(++n).padStart(2, "0")}-${name}.png`;
    await page.screenshot({ path: file });
    const hidden = (await report()).hiddenNames;
    const text = await checkText(page);
    const found = [
      ...(await checkAppBox(page)).map((p) => `app: ${p}`),
      ...(await checkScrolling(page, opts.live)).map((p) => `scroll: ${p}`),
      ...text.clip.map((p) => `clip: ${p}`),
      ...text.overlap.map((p) => `overlap: ${p}`),
      ...(await checkType(page)).map((p) => `type: ${p}`),
      ...(await checkFonts(page)).map((p) => `fonts: ${p}`),
      ...(await checkHiddenIntegrity(page, hidden)).map((p) => `hidden: ${p}`),
    ];
    problems.push(...found.map((p) => `${name}: ${p}`));
  };

  /** The game moves on; the page's clock jumps to the capture's moment as the app's does. */
  const stage = async (s: Stage) => {
    const at = await setStage(s);
    await page.clock.setSystemTime(at);
  };

  await installSimBridge(page);
  await page.clock.install({ time: await setStage("1-menus") });
  await page.goto("/");
  const rows = page.locator("main [data-row]");

  // ── 1. The menus (17:53): the lobby, the user's own records ──
  await expect(page.getByText("In the lobby")).toBeVisible();
  await shot("menus-lobby", { live: true });

  const nav = page.getByRole("navigation", { name: "Screens" });
  await nav.getByRole("button", { name: /^Records/ }).click();
  await nav.getByRole("button", { name: "History", exact: true }).click();
  await expect(page.locator("main .row[data-row]").first()).toBeVisible();
  // A day's RR is how far the rank moved (R225): the captured Tuesday went from Ascendant 1 77 RR to 80 RR (+3), while
  // Riot's per-match changes sum to -10 (a -22 loss held at Ascendant 2's 0 RR).
  await expect(page.locator(".day", { hasText: "Tuesday, Dec 1" }).locator(".rrpill")).toHaveText("▲3 RR");
  await shot("history");
  await page.locator("main .row[data-row]").first().click();
  await expect(back(page)).toBeVisible();
  await shot("history-scoreboard");
  await back(page).click();

  await nav.getByRole("button", { name: /^Records/ }).click();
  await nav.getByRole("button", { name: "Competitive", exact: true }).click();
  // Net RR is how far the rank moved (Ascendant 1 74 RR before the act's first match, 80 RR now), not the sum of
  // Riot's per-match changes (-21: losses at a tier's floor report more than they take).
  await expect(page.locator("section.card .cell", { hasText: "Net RR" }).locator(".val")).toHaveText("+6");
  await shot("competitive");
  await nav.getByRole("button", { name: "Live", exact: true }).click();

  // ── 2. The Deathmatch (17:56): shown as the lobby (R41) ──
  await stage("2-deathmatch");
  await page.waitForTimeout(3_000);
  await shot("deathmatch", { live: true });

  // ── 3. The Competitive match In Game (18:31) ──
  await stage("3-competitive");
  await expect(rows).toHaveCount(10);
  await cardsSettled(page);
  // Party marks may follow the cards (CLAUDE.md): the two enemy duos.
  await page.waitForTimeout(3_000);
  await shot("ingame", { live: true });

  await page.getByRole("button", { name: "Open glance mode" }).click();
  await page.setViewportSize({ width: 420, height: 420 });
  await expect(page.locator(".glance-body [data-row]")).toHaveCount(10);
  await shot("ingame-glance");
  await page.locator(".glance .exit, button.exit").first().click();
  await page.setViewportSize({ width: 700, height: 860 });
  await expect(rows).toHaveCount(10);

  // A hidden enemy's profile (R216: from Live it asks Riot nothing until the button).
  const hiddenEnemy = rows.filter({ has: page.locator(".hidden, .hid") }).last();
  await hiddenEnemy.click();
  const dialog = page.getByRole("dialog");
  await expect(dialog).toBeVisible();
  await profileSettled(page, "ingame-profile", problems);
  await shot("ingame-profile");
  const more = dialog.locator("button.more");
  await expect(more).toHaveCount(1);
  await more.click();
  await expect(dialog.locator("button.more[aria-busy='true']")).toHaveCount(0, { timeout: 120_000 });
  await shot("ingame-profile-after-request");
  // R227: one of that player's Recent matches opens the small match window over the profile (Live's rows with K, D
  // and A, parties as on Live); Escape closes it and leaves the profile open.
  await dialog.locator(".rm .row.link").first().click();
  const mini = page.getByRole("dialog", { name: "Match" });
  await expect(mini).toHaveAttribute("aria-busy", "false");
  await expect(mini.locator(".mteam")).toHaveCount(2);
  await shot("ingame-recent-match");
  // Both teams fit the window without scrolling (the profile behind it may scroll).
  const overflow = await mini.evaluate((el) => el.scrollHeight - el.clientHeight);
  if (overflow > 0) problems.push(`ingame-recent-match: the match window scrolls (${overflow}px)`);
  await page.keyboard.press("Escape");
  await expect(mini).toHaveCount(0);
  await expect(dialog).toBeVisible();

  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);

  // ── 4. The next Agent Select (18:46) ──
  await stage("4-agentselect");
  await expect(rows).toHaveCount(5);
  await cardsSettled(page);
  await shot("agentselect", { live: true });
  // The captured Agent Select has two teammates still hidden before locking.
  await expect(rows.filter({ hasText: "Hidden Player" })).toHaveCount(2);
  await rows.filter({ hasText: "Hidden Player" }).first().click();
  await expect(dialog).toBeVisible();
  await profileSettled(page, "agentselect-profile", problems);
  await shot("agentselect-profile");
  // That teammate played 5 competitive matches with the user: an encounter opens its scoreboard (hidden names apply
  // inside it, R18); Back returns to the profile.
  await dialog.locator('[aria-label="Encounters"] [data-row]').first().click();
  await expect(back(page)).toBeVisible();
  await shot("agentselect-encounter-scoreboard");
  await back(page).click();
  await expect(dialog).toBeVisible();
  await page.keyboard.press("Escape");

  // ── The backend's side ──
  const r = await report();
  for (const leak of r.nameLeaks) problems.push(`R150: name-service asked for hidden ${leak.puuids.join(", ")} in ${leak.stage}`);
  for (const i of r.ignored) if (i.cmd !== "set_glance") problems.push(`invoke ${i.cmd} not served`);
  const calls: Record<string, number> = {};
  for (const c of r.riotCalls) {
    const key = c.path.split("/").slice(1, 3).join("/");
    calls[key] = (calls[key] ?? 0) + 1;
  }
  console.log(`Riot calls in the whole evening (${r.riotCalls.length}):`, JSON.stringify(calls));
  await test.info().attach("app-log.txt", { body: await appLog(), contentType: "text/plain" });

  expect(problems, problems.join("\n")).toEqual([]);
});
