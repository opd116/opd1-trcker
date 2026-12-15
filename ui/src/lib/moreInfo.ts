// R216, R222: the profile lock's `Show last 20 matches stats` button, from the player's request state (`moreInfo`
// store). A profile opened from Live (Glance included) shows the player's last 5 with K/D and HS% locked; Riot is asked
// for the act's last 20 (and the rank refresh) only through this button. Pure, so the states are tested without a
// drawer.
import type { MoreInfo } from "./types";

export const MORE_LABEL = "Show last 20 matches stats";
export const MORE_RETRY_LABEL = "Try again";

export interface MoreButton {
  label: string;
  /**
   * No click is taken: the request is queued or loading, or it failed less than its backoff ago. The drawer sets
   * `aria-disabled`, not `disabled`: the button keeps the focus a press gave it, and its tooltip.
   */
  disabled: boolean;
  /** Queued or loading (`aria-busy`, the spinner). */
  busy: boolean;
  tip: string;
}

/**
 * The button for `entry` at `nowMs`, or null when it is not shown: the request is done (the details event brings the
 * data in). No entry: never asked since the last reset (the match with that player ended, a dodge, an account change).
 */
export function moreButton(entry: MoreInfo | undefined, nowMs: number): MoreButton | null {
  switch (entry?.state) {
    case undefined:
      return {
        label: MORE_LABEL,
        disabled: false,
        busy: false,
        tip: "Load this player's last 20 competitive matches this act from Riot",
      };
    case "queued":
      return { label: MORE_LABEL, disabled: true, busy: true, tip: "Waiting for the request before it" };
    case "loading":
      return { label: MORE_LABEL, disabled: true, busy: true, tip: "Loading from Riot…" };
    case "failed": {
      const waiting = entry.retryAtMs !== null && nowMs < entry.retryAtMs;
      return {
        label: MORE_RETRY_LABEL,
        disabled: waiting,
        busy: false,
        tip: waiting ? "Riot did not answer. Try again in a moment" : "Riot did not answer. Ask again",
      };
    }
    case "done":
      return null;
  }
}
