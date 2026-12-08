import { describe, expect, it } from "vitest";
import { MORE_LABEL, MORE_RETRY_LABEL, moreButton } from "./moreInfo";

describe("moreButton (R216)", () => {
  const NOW = 1_000_000;

  it("offers the request when the player was never asked about", () => {
    expect(moreButton(undefined, NOW)).toMatchObject({ label: MORE_LABEL, disabled: false, busy: false });
  });

  it("is busy and takes no click while queued or loading", () => {
    for (const state of ["queued", "loading"] as const) {
      expect(moreButton({ state, retryAtMs: null }, NOW)).toMatchObject({ label: MORE_LABEL, disabled: true, busy: true });
    }
  });

  it("goes away once done (the data is on the page)", () => {
    expect(moreButton({ state: "done", retryAtMs: null }, NOW)).toBeNull();
  });

  it("after a failure takes a click again only once the backoff is over", () => {
    const during = moreButton({ state: "failed", retryAtMs: NOW + 1 }, NOW);
    expect(during).toMatchObject({ label: MORE_RETRY_LABEL, disabled: true, busy: false });
    expect(during?.tip).toContain("in a moment");
    expect(moreButton({ state: "failed", retryAtMs: NOW }, NOW)).toMatchObject({ disabled: false, busy: false });
    // A failed entry with no time (never sent by Rust): retry at once rather than never.
    expect(moreButton({ state: "failed", retryAtMs: null }, NOW)).toMatchObject({ disabled: false });
  });
});
