import { describe, expect, it, vi } from "vitest";
import { lazy } from "./lazy.svelte";

const tick = () => new Promise((r) => setTimeout(r, 0));

describe("lazy", () => {
  it("starts one load, returns null until it lands, then the component at once", async () => {
    const C = () => {};
    const load = vi.fn(() => Promise.resolve({ default: C }));
    const l = lazy(load, () => {});
    expect(load).not.toHaveBeenCalled(); // nothing loads before it is shown
    expect(l.get()).toBeNull();
    expect(l.get()).toBeNull();
    expect(load).toHaveBeenCalledTimes(1);
    await tick();
    expect(l.get()).toBe(C);
    expect(l.failed).toBe(false);
    expect(load).toHaveBeenCalledTimes(1);
  });

  it("reports a failed load once and tries again on the next get", async () => {
    const C = () => {};
    const load = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValueOnce({ default: C });
    const onError = vi.fn();
    const l = lazy(load, onError);
    expect(l.get()).toBeNull();
    await tick();
    expect(l.failed).toBe(true);
    expect(onError).toHaveBeenCalledTimes(1);
    expect(l.get()).toBeNull();
    await tick();
    expect(l.get()).toBe(C);
    expect(l.failed).toBe(false);
    expect(load).toHaveBeenCalledTimes(2);
  });
});
