/// <reference types="vitest/config" />
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { gzipSync } from "node:zlib";
import { defineConfig, type Plugin } from "vite";
import { budgetErrors, startupFiles, type BundleEntry } from "./src/lib/bundleBudget";

// The date formatters read local time. Pin the zone so their tests (and every
// vitest worker, which inherits this) give the same answer on any machine.
process.env.TZ = "UTC";

// Tauri sets this when running `tauri dev` against a LAN host (mobile
// testing). Unused on desktop, harmless to read.
const host = process.env.TAURI_DEV_HOST;

/** Review L13: fail `vite build` when the gzipped UI passes its byte budget (src/lib/bundleBudget.ts). Build only. */
function bundleBudget(): Plugin {
  return {
    name: "opd1-bundle-budget",
    apply: "build",
    generateBundle(_opts, bundle) {
      const entries: Record<string, BundleEntry> = {};
      for (const [file, out] of Object.entries(bundle)) {
        entries[file] =
          out.type === "chunk"
            ? { type: "chunk", isEntry: out.isEntry, imports: out.imports, importedCss: [...(out.viteMetadata?.importedCss ?? [])] }
            : { type: "asset" };
      }
      const startup = startupFiles(entries);
      const assets = Object.entries(bundle).map(([file, out]) => ({
        file,
        gzip: gzipSync(out.type === "chunk" ? out.code : out.source).length,
        startup: startup.has(file),
      }));
      const errs = budgetErrors(assets);
      if (errs.length) this.error(`UI bundle over budget: ${errs.join("; ")}`);
    },
  };
}

// https://vite.dev/config/
export default defineConfig({
  plugins: [svelte(), bundleBudget()],

  // Vite options tailored for Tauri development, applied in `tauri dev` /
  // `tauri build` too since Tauri just shells out to these npm scripts.
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || "127.0.0.1",
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      // Tell Vite to ignore watching `src-tauri`.
      ignored: ["**/src-tauri/**"],
    },
  },

  test: {
    // Unit tests only; Playwright specs under tests/ run with `playwright test`.
    include: ["src/**/*.test.ts"],
    // Type tests (`*.test-d.ts`, Task 16b): `ui/tsconfig.json` only lists references, so name the project.
    typecheck: { enabled: true, include: ["src/**/*.test-d.ts"], tsconfig: "./tsconfig.app.json" },
  },
});
