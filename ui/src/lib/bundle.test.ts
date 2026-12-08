/// <reference types="node" />
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

/** Lightness: the startup bundle holds the shell and Live only. Every other page and the profile drawer load the
 *  first time they open (a dynamic `import()` in App.svelte), so a static import here would pull them back in. */
const APP = readFileSync(new URL("../App.svelte", import.meta.url), "utf8");
const LAZY = ["Saved", "History", "Competitive", "Skins", "Ascii", "About"];

describe("startup bundle", () => {
  it("statically imports Live only, of the screens", () => {
    const statics = [...APP.matchAll(/^\s*import\s+\w+\s+from\s+"\.\/screens\/(\w+)\.svelte";/gm)].map((m) => m[1]);
    expect(statics).toEqual(["Live"]);
  });

  it("loads the other pages and the profile drawer on first open", () => {
    for (const page of LAZY) expect(APP).toContain(`lazy(() => import("./screens/${page}.svelte")`);
    expect(APP).toContain('() => import("./components/profile/ProfileDrawer.svelte")');
    expect(APP).not.toMatch(/^\s*import\s+ProfileDrawer\s+from/m);
  });

  it("renders a loaded page or drawer from state inside its boundary, never from an {#await} branch", () => {
    // A component built in an {#await} branch skips the boundary when its first render throws (lib/lazy.svelte.ts).
    expect(APP).not.toMatch(/\{#await/);
  });
});
