// The live-match simulator's UI side (docs/simulation.md). Test-only; never shipped.
//
// The real app bundle runs in Chromium with Tauri's IPC replaced by the simulator's HTTP bridge
// (src-tauri/src/pipeline_tests/sim.rs). Nothing in the app is switched to a demo path: `isTauri()` is true, every
// `invoke` and `listen` goes through `@tauri-apps/api` exactly as in the shipped app, and the `img` scheme is the
// Windows one (`http://img.localhost/`, picked by the WebView2 user agent) served by the app's own image cache.
import type { Page } from "@playwright/test";

/** The bridge (OPD1_SIM_PORT, default 4517). */
export const SIM = `http://127.0.0.1:${process.env.OPD1_SIM_PORT ?? "4517"}`;

/** WebView2 on Windows 10/11: the app's `img` URLs and anything else that reads the platform behave as on the PC. */
export const WEBVIEW2_UA =
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";

/** The four captured stages (testdata/captures/2026-12-03), in the order they were played. */
export type Stage = "1-menus" | "2-deathmatch" | "3-competitive" | "4-agentselect";

/** What the simulator reports: the stage, every Riot call, the name-service asks, the calls it did not serve. */
export type Report = {
  stage: Stage;
  /** Riot IDs of the players hidden in the current stage (not shown remembered): no screen may carry them. */
  hiddenNames: string[];
  /** R150: name-service asks that named a player hidden in that stage. */
  nameLeaks: { stage: Stage; puuids: string[] }[];
  riotCalls: { method: string; path: string }[];
  nameAsks: { stage: Stage; puuids: string[] }[];
  ignored: { cmd: string; args: unknown }[];
};

/**
 * Installs the stand-in for Tauri's IPC before any of the app's code runs. Like Tauri's, it delivers only events
 * emitted after the page started listening (the first poll starts at the bridge's newest event). `plugin:*` calls
 * other than the event plugin (the window's Minimize / Close) are recorded in `window.__simPluginCalls`.
 */
export async function installSimBridge(page: Page): Promise<void> {
  await page.route("http://img.localhost/**", async (route) => {
    const url = new URL(route.request().url());
    const res = await fetch(`${SIM}/img${url.pathname}`);
    await route.fulfill({
      status: res.status,
      contentType: res.headers.get("content-type") ?? "application/octet-stream",
      body: Buffer.from(await res.arrayBuffer()),
    });
  });
  await page.addInitScript((base: string) => {
    type Handler = (e: { event: string; id: number; payload: unknown }) => void;
    const w = window as unknown as Record<string, unknown>;
    const callbacks = new Map<number, Handler>();
    const listeners = new Map<number, { event: string; handler: number }>();
    const pluginCalls: { cmd: string; args: unknown }[] = [];
    let nextId = 1;
    // Tauri delivers no event from before `listen`: start after the newest one.
    const head = new XMLHttpRequest();
    head.open("GET", `${base}/events/head`, false);
    head.send();
    let last = Number(JSON.parse(head.responseText).last ?? 0);
    let polling = false;

    const poll = async () => {
      if (polling) return;
      polling = true;
      for (;;) {
        try {
          const res = await fetch(`${base}/events?after=${last}`);
          const events = (await res.json()) as { id: number; event: string; payload: unknown }[];
          for (const e of events) {
            last = Math.max(last, e.id);
            for (const l of [...listeners.values()]) {
              if (l.event === e.event) callbacks.get(l.handler)?.({ event: e.event, id: e.id, payload: e.payload });
            }
          }
        } catch {
          await new Promise((r) => setTimeout(r, 500));
        }
      }
    };

    w.isTauri = true;
    w.__simPluginCalls = pluginCalls;
    w.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: (_event: string, id: number) => listeners.delete(id),
    };
    w.__TAURI_INTERNALS__ = {
      metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
      transformCallback(cb: Handler, once = false) {
        const id = nextId++;
        callbacks.set(id, (e) => {
          if (once) callbacks.delete(id);
          cb(e);
        });
        return id;
      },
      unregisterCallback: (id: number) => callbacks.delete(id),
      convertFileSrc: (p: string) => p,
      async invoke(cmd: string, args: Record<string, unknown> = {}) {
        if (cmd === "plugin:event|listen") {
          const id = nextId++;
          listeners.set(id, { event: String(args.event), handler: Number(args.handler) });
          void poll();
          return id;
        }
        if (cmd === "plugin:event|unlisten") {
          listeners.delete(Number(args.eventId));
          return null;
        }
        if (cmd.startsWith("plugin:")) {
          pluginCalls.push({ cmd, args });
          return null;
        }
        // A plain-text body: a "simple" cross-origin request, no preflight.
        const res = await fetch(`${base}/invoke`, { method: "POST", body: JSON.stringify({ cmd, args }) });
        const answer = (await res.json()) as { ok?: unknown; err?: string };
        if ("err" in answer) throw answer.err;
        return answer.ok;
      },
    };
  }, SIM);
}

/**
 * Moves the simulated game to a captured stage (the poll loop reads its presence at once). Returns the moment the
 * user captured it (ms): the app's clock now runs from there, and the page's should too.
 */
export async function setStage(stage: Stage): Promise<number> {
  const res = await fetch(`${SIM}/stage`, { method: "POST", body: JSON.stringify({ stage }) });
  if (!res.ok) throw new Error(`stage ${stage}: ${await res.text()}`);
  return ((await res.json()) as { capturedAtMs: number }).capturedAtMs;
}

export async function report(): Promise<Report> {
  return (await (await fetch(`${SIM}/report`)).json()) as Report;
}

/** The app's own log (what Ctrl+Shift+L copies). */
export async function appLog(): Promise<string> {
  return (await fetch(`${SIM}/log`)).text();
}
