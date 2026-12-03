# Third-party notices

OPD1 TRCKER is proprietary (see `LICENSE`). The components below are used under their own licences. Rust crates and npm packages that are compiled or bundled into the app keep the licences published with them in their registries.

## Fonts: Barlow Semi Condensed, Barlow, Geist Mono, Cascadia Mono

The UI bundles latin-subset woff2 files of four typefaces, at the weights it uses: Barlow Semi Condensed (500, 600, 700), Barlow (400, 500, 600, 700, and 500 italic), Geist Mono (400, 500, 600) and Cascadia Mono (400, plus its box-drawing and block-element subset, for the ASCII studio). Each one is licensed under the SIL Open Font License, Version 1.1 (OFL). Barlow Semi Condensed is subset from the Barlow project's TrueType files (https://github.com/jpt/barlow); the others come from the `@fontsource/barlow`, `@fontsource/geist-mono` and `@fontsource/cascadia-mono` npm packages (5.3.0). The full licence texts, with each font's copyright line, are in `OFL.txt`, installed next to this file (`ui/src/assets/fonts/OFL.txt` in the source).

| Typeface | Licence |
|---|---|
| Barlow Semi Condensed | SIL OFL 1.1 (part of the Barlow project) |
| Barlow | SIL OFL 1.1 |
| Geist Mono | SIL OFL 1.1 |
| Cascadia Mono | SIL OFL 1.1 (Reserved Font Name "Cascadia Code") |

The fonts are bundled as latin subsets and are not sold on their own.

## Rust crates added with R189 (tray, launch with Windows, notifications)

Tauri's `tray-icon` feature, the official notification plugin, and `auto-launch` (the crate behind the official autostart plugin, used directly so the entry is per-user), approved by the user on 2026-10-22, plus the crates they pull into the Windows build:

| Crate | Version | Licence |
|---|---|---|
| tauri-plugin-notification | 2.7.0 | Apache-2.0 OR MIT |
| auto-launch | 0.6.0 | MIT |
| notify-rust | 4.18.2 | MIT OR Apache-2.0 |
| tauri-winrt-notification | 0.8.1 | MIT OR Apache-2.0 |
| windows-registry | 0.6.1 | MIT OR Apache-2.0 |
| os_info | 3.15.0 | MIT |
| dirs | 7.0.0 | MIT OR Apache-2.0 |
| rand, rand_chacha, rand_core | 0.9.x | MIT OR Apache-2.0 |
| ppv-lite86 | 0.2.21 | MIT OR Apache-2.0 |
| zerocopy | 0.8.63 | BSD-2-Clause OR Apache-2.0 OR MIT |
