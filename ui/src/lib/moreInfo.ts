// R216: the profile drawer's `Request more information` button, from the player's request state (`moreInfo` store).
// A profile opened from Live (Glance included) shows what is stored; Riot is asked for the rest (up to 20 matches this
// act, the rank refresh) only through this button. Pure, so the states are tested without a drawer.
import type { MoreInfo } from "./types";

export const MORE_LABEL = "Request more information";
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
 * The button for `entry` at `nowMs`, or null when it is not shown: the request is done (the details event has
 * brought the data in). No entry: never asked since the last reset (an account change, a new match).
 */
export function moreButton(entry: MoreInfo | undefined, nowMs: number): MoreButton | null {
  switch (entry?.state) {
    case undefined:
      return {
        label: MORE_LABEL,
        disabled: false,
        busy: false,
        tip: "Load this player's recent competitive matches from Riot (up to 20 this act)",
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
