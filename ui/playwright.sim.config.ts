// The live-match simulator (docs/simulation.md): the shipped UI bundle in Chromium, as WebView2 on Windows, driven
// through the user's real captured stages by the whole Rust backend (src-tauri/src/pipeline_tests/sim.rs). One worker,
// one walk-through: the simulated game has one timeline. `npm run sim` (the first run compiles the Rust tests).
import { defineConfig } from "@playwright/test";
import { WEBVIEW2_UA } from "./tests/sim/bridge";

const SIM_PORT = process.env.OPD1_SIM_PORT ?? "4517";

export default defineConfig({
  testDir: "./tests/sim",
  workers: 1,
  fullyParallel: false,
  forbidOnly: !!process.env.CI,
  reporter: [["list"]],
  timeout: 300_000,
  outputDir: "test-results/sim",
  expect: { timeout: 60_000 },
  use: {
    baseURL: "http://127.0.0.1:4181",
    viewport: { width: 700, height: 860 },
    deviceScaleFactor: 1,
    timezoneId: "UTC",
    locale: "en-US",
    userAgent: WEBVIEW2_UA,
  },
  projects: [{ name: "chromium", use: { browserName: "chromium" } }],
  webServer: [
    {
      // The whole backend on the captures, a fresh DB each run.
      command: "cargo test -p opd1-trcker --lib sim_server -- --ignored --nocapture",
      cwd: "..",
      url: `http://127.0.0.1:${SIM_PORT}/health`,
      env: { OPD1_SIM_PORT: SIM_PORT },
      reuseExistingServer: false,
      timeout: 900_000,
      stdout: "ignore",
      stderr: "ignore",
    },
    {
      // The release bundle (`vite build`), the same files the installer ships.
      command: "npm run build && npm run preview -- --port 4181 --strictPort",
      url: "http://127.0.0.1:4181",
      reuseExistingServer: false,
      timeout: 180_000,
    },
  ],
});
