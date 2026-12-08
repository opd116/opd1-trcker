// The Tauri window behind the custom title bar (window `decorations: false`). In the DEV browser there is no Tauri:
// every call is a no-op.
//
// Lightness (R219): the two calls go straight to Tauri's window plugin, exactly as `getCurrentWindow().minimize()` /
// `.close()` do, so `@tauri-apps/api/window` (its Window class carries every window method, with `dpi` and `image`)
// stays out of the startup bundle.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { reportError } from "../../lib/uilog";

/** The app's one window (`src-tauri/tauri.conf.json`). */
export const WINDOW_LABEL = "main";

const run = (cmd: "minimize" | "close") => {
  if (!isTauri()) return;
  invoke(`plugin:window|${cmd}`, { label: WINDOW_LABEL }).catch((err: unknown) => reportError(`window ${cmd}`, err));
};

export const minimize = () => run("minimize");
/** Close: Rust decides between quitting and hiding to the tray (the "Close to tray" setting). */
export const close = () => run("close");
