/// <reference types="node" />
import { readFileSync } from "node:fs";
import { afterEach, describe, expect, it, vi } from "vitest";
import { close, minimize, WINDOW_LABEL } from "./appWindow";

afterEach(() => vi.unstubAllGlobals());

function fakeTauri() {
  const invoke = vi.fn((_cmd: string, _args: unknown, _options?: unknown) => Promise.resolve());
  vi.stubGlobal("isTauri", true);
  vi.stubGlobal("window", { __TAURI_INTERNALS__: { invoke } });
  return invoke;
}

describe("title bar window calls", () => {
  it("minimize and close call the window plugin on the app's window, as getCurrentWindow() would", () => {
    const invoke = fakeTauri();
    minimize();
    close();
    expect(invoke.mock.calls.map(([cmd, args]) => [cmd, args])).toEqual([
      ["plugin:window|minimize", { label: "main" }],
      ["plugin:window|close", { label: "main" }],
    ]);
  });

  it("do nothing outside Tauri (the DEV browser)", () => {
    const invoke = vi.fn();
    vi.stubGlobal("window", { __TAURI_INTERNALS__: { invoke } });
    minimize();
    close();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("name the window tauri.conf.json creates, and the capability allows both calls", () => {
    const conf = JSON.parse(readFileSync(new URL("../../../../src-tauri/tauri.conf.json", import.meta.url), "utf8")) as {
      app: { windows: { label: string }[] };
    };
    expect(conf.app.windows.map((w) => w.label)).toEqual([WINDOW_LABEL]);
    const cap = readFileSync(new URL("../../../../src-tauri/capabilities/default.json", import.meta.url), "utf8");
    for (const p of ["core:window:allow-minimize", "core:window:allow-close"]) expect(cap).toContain(`"${p}"`);
  });
});
