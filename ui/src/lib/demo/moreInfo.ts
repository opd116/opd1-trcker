// DEV-only (R216): `request_more_info`, `more_info` and the `"moreInfo"` event answered in the browser, with no Rust.
// Loaded through api.ts's DEV-guarded dynamic import, so `vite build` drops it. A request is queued, then loading, then
// done, a moment each; done pushes the open profile's act-20 page, as the real app's details event does (R222).
//   ?more=queued|loading|done|failed   every demo player starts in that state (failed: still backing off)
//   ?fail=more:N                       the first N requests fail
import type { MoreInfoMap, MoreInfoState } from "../types";
import { PUUID } from "./cdv8";
import { failNow } from "./scenes";

/** How long a demo request waits queued, then loads. */
export const DEMO_QUEUED_MS = 150;
export const DEMO_LOADING_MS = 700;
/** Rust's first backoff (`more_info::BACKOFF_FIRST`). */
export const DEMO_BACKOFF_MS = 15_000;

type Listener = (m: MoreInfoMap) => void;
const listeners = new Set<Listener>();
let states: MoreInfoMap | null = null;

function initial(): MoreInfoMap {
  const preset = new URLSearchParams(location.search).get("more") as MoreInfoState | null;
  const out: MoreInfoMap = {};
  if (preset && ["queued", "loading", "done", "failed"].includes(preset)) {
    for (const puuid of Object.values(PUUID)) {
      out[puuid] = { state: preset, retryAtMs: preset === "failed" ? Date.now() + DEMO_BACKOFF_MS : null };
    }
  }
  return out;
}

const current = (): MoreInfoMap => (states ??= initial());

function set(puuid: string, state: MoreInfoState, retryAtMs: number | null = null): void {
  states = { ...current(), [puuid]: { state, retryAtMs } };
  for (const l of listeners) l(states);
}

/** As Rust's worker does once a request is done: the open profile is rebuilt on the act's last 20 (a details event). */
async function pushAct20(puuid: string): Promise<void> {
  const [{ resolveDetails }, { openDetails }] = await Promise.all([import("./scenes"), import("../stores")]);
  const scene = new URLSearchParams(location.search).get("scene");
  openDetails.event(await resolveDetails(scene, puuid, true));
}

export function demoMoreInfo(): MoreInfoMap {
  return current();
}

export function listenMoreInfo(cb: Listener): () => void {
  listeners.add(cb);
  return () => listeners.delete(cb);
}

export function demoRequestMoreInfo(puuid: string): void {
  const e = current()[puuid];
  if (e && !(e.state === "failed" && e.retryAtMs !== null && Date.now() >= e.retryAtMs)) return;
  set(puuid, "queued");
  setTimeout(() => {
    set(puuid, "loading");
    setTimeout(() => {
      if (failNow("more")) set(puuid, "failed", Date.now() + DEMO_BACKOFF_MS);
      else {
        set(puuid, "done");
        void pushAct20(puuid);
      }
    }, DEMO_LOADING_MS);
  }, DEMO_QUEUED_MS);
}
