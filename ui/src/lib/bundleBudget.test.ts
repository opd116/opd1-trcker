/// <reference types="node" />
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { BUNDLE_BUDGET, budgetErrors, startupFiles, type BudgetAsset, type BundleEntry } from "./bundleBudget";

/** Review L13 (2026-12): lightness is priority #1, so `vite build` fails when the UI's gzipped bytes pass a budget. */
describe("UI bundle byte budget", () => {
  const bundle: Record<string, BundleEntry> = {
    "assets/index.js": { type: "chunk", isEntry: true, imports: ["assets/shared.js"], importedCss: ["assets/index.css"] },
    "assets/shared.js": { type: "chunk", isEntry: false, imports: [], importedCss: ["assets/shared.css"] },
    "assets/History.js": { type: "chunk", isEntry: false, imports: ["assets/shared.js"], importedCss: ["assets/History.css"] },
    "assets/index.css": { type: "asset" },
    "assets/shared.css": { type: "asset" },
    "assets/History.css": { type: "asset" },
    "assets/font.woff2": { type: "asset" },
  };

  it("startup = the entry chunk, its static imports and their CSS; a lazy page is not startup", () => {
    expect([...startupFiles(bundle)].sort()).toEqual(["assets/index.css", "assets/index.js", "assets/shared.css", "assets/shared.js"]);
  });

  const asset = (file: string, gzip: number, startup: boolean): BudgetAsset => ({ file, gzip, startup });

  it("passes when every sum is within its budget", () => {
    const b = { startupJs: 100, startupCss: 50, total: 200 };
    expect(budgetErrors([asset("a.js", 100, true), asset("a.css", 50, true), asset("p.js", 50, false)], b)).toEqual([]);
  });

  it("names each budget a build goes over, with its bytes", () => {
    const b = { startupJs: 100, startupCss: 50, total: 200 };
    const errs = budgetErrors([asset("a.js", 101, true), asset("a.css", 51, true), asset("p.js", 60, false)], b);
    expect(errs).toEqual([
      "startup JS is 101 B gzip, over its 100 B budget",
      "startup CSS is 51 B gzip, over its 50 B budget",
      "all JS and CSS is 212 B gzip, over its 200 B budget",
    ]);
  });

  it("counts only scripts and stylesheets (fonts are fixed files, checked elsewhere)", () => {
    const b = { startupJs: 10, startupCss: 10, total: 10 };
    expect(budgetErrors([asset("f.woff2", 999, true), asset("i.png", 999, false)], b)).toEqual([]);
  });

  it("keeps headroom of at most about 10% over the 2026-12-08 build (59.7 KB JS, 8.5 KB CSS, 138.4 KB in all)", () => {
    expect(BUNDLE_BUDGET.startupJs).toBeLessThanOrEqual(66_000);
    expect(BUNDLE_BUDGET.startupCss).toBeLessThanOrEqual(9_400);
    expect(BUNDLE_BUDGET.total).toBeLessThanOrEqual(152_600);
  });

  it("is enforced by `vite build` (the plugin is registered in vite.config.ts)", () => {
    const cfg = readFileSync(new URL("../../vite.config.ts", import.meta.url), "utf8");
    expect(cfg).toMatch(/plugins:\s*\[[^\]]*bundleBudget\(\)/);
  });
});
