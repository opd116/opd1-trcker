// Build-time only (review L13, 2026-12): `vite build` fails when the UI grows past these gzipped byte budgets, so a
// heavier UI cannot ship by accident (lightness is priority #1). Pure; the Vite plugin in vite.config.ts measures the
// files and calls it. Nothing here is imported by the app.

/** Gzipped bytes. Set from the 2026-12-08 build (startup JS 59,727, startup CSS 8,520, all JS + CSS 138,440, as zlib measures them) with
 *  ~8% headroom. Raise one only on purpose, and say why in the commit. */
export const BUNDLE_BUDGET = { startupJs: 65_000, startupCss: 9_300, total: 150_000 };

export type Budget = typeof BUNDLE_BUDGET;

/** One Rollup output file, reduced to what the startup set needs. */
export interface BundleEntry {
  type: "chunk" | "asset";
  isEntry?: boolean;
  /** Static imports (a dynamic `import()` is not here, so a lazy page stays out of startup). */
  imports?: string[];
  /** The CSS Vite emits for the chunk (`viteMetadata.importedCss`). */
  importedCss?: string[];
}

export interface BudgetAsset {
  file: string;
  gzip: number;
  /** Loaded at startup: the entry chunk, its static imports and their CSS. */
  startup: boolean;
}

/** The files the window loads before anything is opened. */
export function startupFiles(bundle: Record<string, BundleEntry>): Set<string> {
  const out = new Set<string>();
  const visit = (file: string) => {
    if (out.has(file)) return;
    const e = bundle[file];
    if (!e || e.type !== "chunk") return;
    out.add(file);
    for (const css of e.importedCss ?? []) out.add(css);
    for (const imp of e.imports ?? []) visit(imp);
  };
  for (const [file, e] of Object.entries(bundle)) if (e.type === "chunk" && e.isEntry) visit(file);
  return out;
}

/** One line per budget the build goes over; empty when it fits. Only `.js` and `.css` count. */
export function budgetErrors(assets: BudgetAsset[], budget: Budget = BUNDLE_BUDGET): string[] {
  const sum = (keep: (a: BudgetAsset) => boolean) => assets.filter(keep).reduce((n, a) => n + a.gzip, 0);
  const js = (a: BudgetAsset) => a.file.endsWith(".js");
  const css = (a: BudgetAsset) => a.file.endsWith(".css");
  const checks: [string, number, number][] = [
    ["startup JS", sum((a) => a.startup && js(a)), budget.startupJs],
    ["startup CSS", sum((a) => a.startup && css(a)), budget.startupCss],
    ["all JS and CSS", sum((a) => js(a) || css(a)), budget.total],
  ];
  return checks.filter(([, have, max]) => have > max).map(([what, have, max]) => `${what} is ${have} B gzip, over its ${max} B budget`);
}
