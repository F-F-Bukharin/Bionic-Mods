# Bionic's Mods, themes, pickers and the Agents panel
Owner: Claude · Last verified: 2026-12-12 · Sources: Mods folder (README, DESIGN, DESIGN-attachment, every .js head, _index.js), kit src bionic.rs + bionic_panel.js, renderer\index.html (+ .kit-backup), main\app.js (CSP string only), d5-build scratch, reg query, node sandbox count

TL;DR: Bionic's Mods = plain .js files that kit's patch loads into Bionic's page on every window load (Ctrl+R reloads). They hold the Images sidebar, `/` skill picker, `/theme` picker and the backdrop theme engine (Aurora style is the default since 2026-12-12). The Agents panel is not a mod file: it is kit's own script (`kit-agents.js`), which also loads the mods.
The trap: mods run in a CSP sandbox (no fetch, no Node, no file reads) and Bionic is React, so anything you add gets wiped unless a timer re-attaches it. Close Bionic before editing renderer files; Bionic updates can drop the patch (kit re-applies it).

## Where
| Path | What |
|---|---|
| `C:\Users\Huntress\.lmstudio\apps\bionic\Bionic's Mods\` | The mods folder (outside the program folder, survives updates) |
| `...\Bionic's Mods\README.md` | Rules for writing a mod (kit writes it once; source `qwen-kit\src\mods_readme.md`) |
| `...\Bionic's Mods\DESIGN.md` (38 KB, Stitch-style) and `DESIGN-attachment-LM-Studio.md` | Design system of Bionic + mods (`--bio-*` tokens, palettes, z-ladder 45-92) and LM Studio's visual history. Read before styling anything |
| `...\Bionic's Mods\_index.js` | `window.__bionicMods = [...]`, written by kit. Never edit |
| `...\Bionic's Mods\example-clock.off.js` | Sample mod, off (15 lines). Rename to `example-clock.js` to try |
| `...\images.js` (664 lines) | Images sidebar section + iframe overlay + chat-model filter. See `atlas/images.md` |
| `...\skill-picker.js`, `skills-list.js` | `/` skill popover; `window.__kitSkills` list (hand-generated) |
| `...\theme-engine.js` (940 lines) | Paints the backdrop, makes panels slabs/glass. API `window.__bionicTheme` |
| `...\theme-picker.js` (344), `theme-pixel.js` (149), `theme-scenes.js` (830 KB), `theme-shaders.js` (530 KB) | `/theme` card; 4 pixel scenes; 38 SVG/shader scenes ported from Claude Code; WebGL2 shader programs (all minified) |
| `...\theme-pixel-src\` | Aseprite sources + PNGs of the 4 pixel scenes (sprite sheets `*-butterfly`, `*-petal`, `*-flies`, `*-shimmer`, `*-boat`, `*-glint`, `*-gull`, `*-star`, `*-train`) |
| `C:\Users\Huntress\AppData\Local\Programs\Bionic\resources\app\.webpack-bionic\renderer\index.html` | Patched: one extra `<script defer src="kit-agents.js">` after `main_window.js` |
| `...\renderer\index.html.kit-backup` | Pristine copy (2713 B vs 2764 B patched; the only difference is that tag) |
| `...\renderer\kit-agents.js` (45 KB) | Copy of kit's `bionic_panel.js` with placeholders filled (`__LIVE_URL__`, `__MODS_URL__`) |
| `...\.webpack-bionic\main\app.js` (23.7 MB, patched 2026-12-11 22:18) | CSP gets `frame-src ... http://127.0.0.1:7860` so the Images page can sit in an iframe. No backup file; kit's unpatch removes the addition (bionic.rs:156) |
| `C:\Users\Huntress\.claude\mod-sources\qwen-kit\src\bionic.rs`, `bionic_panel.js` (619 lines) | Patcher, `write_mod_index`, Agents panel source |
| `C:\Users\Huntress\AppData\Local\qwen-kit\agents\live.js` | Data the Agents panel polls (kit writes it; also `ask.js` for questionnaires) |
| `C:\Users\Huntress\.lmstudio\skills\bionic-mods\SKILL.md` | Qwen's skill for writing mods (28 lines, matches README) |
| `C:\Users\Huntress\AppData\Local\Temp\claude\s\156078826145\scratchpad\d5-build\` | D5 Aurora scratch + backups (volatile temp folder) |

## How it works
1. `kit --patch-bionic` (and kit itself after a Bionic update) adds the `kit-agents.js` tag to `index.html` and the CSP addition to `main\app.js` (bionic.rs:79-160) (C).
2. `kit-agents.js` inserts `<script src=_index.js?t=now>`; on load it inserts one `<script>` per name in `window.__bionicMods` (bionic_panel.js:324-340) (C). A load error only logs `[Bionic's Mods] could not load <file>`.
3. `write_mod_index()` lists `*.js`, drops `*.off.js` and `_index.js`, sorts by name (bionic.rs:47-57), and runs from `ensure_mods_dir()` (bionic.rs:119) when kit patches. A mod added by hand while kit is idle may not be listed until kit next runs (E). Live list: images, skill-picker, skills-list, theme-engine, theme-picker, theme-pixel, theme-scenes, theme-shaders (M).
4. Inserted scripts are async by default, so execution order is not guaranteed (E). The theme mods are built for that: the engine listens for events `bionic-theme-scenes` and `bionic-theme-shaders`, and the picker looks up `window.__bionicTheme` at call time. New mods must not assume another mod loaded first.
5. Each mod guards double-run (`window.__thing`), prefixes ids/classes (`kit-`, `im-`, `sp-`, `tp-`, `bionic-theme-`), and re-attaches on a timer or edge events.
6. Off switch: rename to `name.off.js`, Ctrl+R. An error in one mod does not stop the others (README).
7. Mods read files only through `<script src=file:///...>` that kit writes (images.js: `token.js`, `sessions.js`, `chat-models.js`), and talk to servers only through an iframe (`frame-src`), never `fetch`.

### Skill picker (`skill-picker.js`, `skills-list.js`)
- Type `/` in the chat box: two-pane popover (list + description). Up/Down, Enter/Tab insert `/skill-name `, Esc closes. Enter is swallowed so the message is not sent.
- Built-ins listed first: `/theme` (only if theme-picker loaded). Skills come from `window.__kitSkills` in `skills-list.js`.
- Qwen's master prompt tells it to load the skill named after a `/`.

### Theme system (`/theme`)
- Commands, caught on Enter or Send when the box holds exactly a `/theme` command: `/theme` (grid card grouped by light/dark window), `/theme list`, `/theme <name>` (id or title, any case, nearest match for typos), `/theme off`, `/theme motion still|on`. A toast confirms.
- 42 themes (M, loaded in a node sandbox): 38 from theme-scenes.js + 4 pixel (`pixel-night-line`, `pixel-firefly-marsh`, `pixel-blossom-orchard`, `pixel-harbor-morning`, 480x270 PNG + stepped sprite sheets). By kind: 24 SVG (8 light-window, 16 dark-window; includes the 4 pixel) and 18 WebGL2 shader scenes (9 light, 9 dark; 9 programs, day/night twins).
- Engine paints the scene in a shadow root on `<html>` (`#bionic-theme-backdrop`, fixed, z-index -1), outside React. Events out: `bionic-theme-ready`, `bionic-theme-change` (images.js forwards it to the Images iframe). localStorage keys: `bionicTheme` (id), `bionicThemeMotion` (`on`|`still`), `bionicThemeFps` (default 15, `native` = display rate), `bionicThemeFollowWindow` (`off` keeps the user's palette), `bionicThemeStyle` (`aurora` default | `glass`), `bionicThemeSidebarBlur` (`12` = blur on the sidebar only, Aurora, motion mode). After setting a key in the console: `__bionicTheme.apply(__bionicTheme.current())`.
- Aurora style (default; theme-engine.js:355-378): opaque slabs tinted from the scene's two dominant OKLab hues (still rasterized once at 80x50), no `backdrop-filter`, scene label with a pause button next to Settings. Opacities dark side 0.94 / slab 0.97 / menu 0.98, light 0.96 / 0.98 / 0.99. Text contrast solved to 4.6:1 against a pure white/black pixel bleeding through.
- Glass style (`bionicThemeStyle=glass`): the older tier model in DESIGN.md "Theme & Glass Layer" (GLASS, VEIL, INNER, CARD, BAND, CHAT, FLOAT, DARKFLOAT). Mods with hard-coded dark UI must be listed in the engine's `DARKFLOAT` array (`#kit-agents-panel`, `#kit-ask`, `#sp-pop`, `#tp-card`, `#tp-toast`).
- A light-window theme switches Bionic's palette to Light, a dark one to Dark, and restores it on clear (the one sanctioned edit of Bionic's own settings).

### Agents panel (kit's `bionic_panel.js`, not a mod file)
- An "Agents" button beside the right-panel button (floating at top-right if the anchor is missing; the logo spins while agents work, a violet dot means an agent has a question) opens a side panel on kit's helper agents.
- Header: state (idle, N working, finished, interrupted, not responding), total tok/s, a Ping button, the model and its reasoning effort, stat boxes (Working n/4, Context total k, Time).
- Four fixed cards (Agent 1-4, "Offline" when unused). Each shows name, task title, status pill (Working, Done, Stopped, Failed, Question, Offline), rounds, context `k / cap` (default cap 65536), elapsed time, tok/s, tools used, a progress bar, the current action, and the last 320 characters of the model's reasoning. Click a card for the full reasoning, step feed and final report.
- Also from the same script: `#kit-ask` questionnaire card above the chat box (kit's `ask_user` tool writes `ask.js`; the answer returns as the user's next chat message; `localStorage kitAskDone` remembers answered ones) and a "draft saved, Restore draft / Copy" chip. Details of the data kit writes: `atlas/kit-and-mcp.md`.

## Facts and numbers
- Bionic version 1.2.6+2; `main_window.js` untouched (Dec 9, 8.5 MB); only index.html, kit-agents.js and main\app.js differ from the install (M).
- GPU: this PC has an RTX 5080 and an AMD Radeon(TM) Graphics iGPU (M, Win32_VideoController). Windows per-app preference `HKCU\Software\Microsoft\DirectX\UserGpuPreferences`: `Bionic.exe` = `GpuPreference=1;` (power saving, the iGPU) (M). Shader themes also request `powerPreference:"low-power"` on their WebGL2 context (theme-shaders.js line 8) (C). Effect: Bionic's window and shader scenes render on the iGPU and leave the 5080 to llama-server, sd-server and games; deep manual quotes about 1% of the 5080 (bionic.md:388) (U, not re-measured).
- Frame governor: SVG scene animations are paused and stepped by the engine at `bionicThemeFps` (default 15). The engine comment records 145-160% of a core and a saturated GPU 3D engine at 60 fps before the governor (M, earlier session). Shaders cap at 30 fps (`__bionicTheme.shaderFps`), dpr clamped to 1, heavy scenes at 0.5-0.75 scale (C, DESIGN.md:437). DESIGN.md:436 says this PC's fps setting is `native`; it lives in localStorage and was not re-read (U). Cheapest look: still mode of a light SVG scene.
- Aurora palette solve costs 0.31 ms per theme change, mean of 100 (M, offline test, 2026-12-12).
- Skills: the folder holds 15 skills, `skills-list.js` lists 11 (M). Missing from the `/` list: `humanizer`, `images`, `offline-library`, `red-team`.

### D5 Aurora build (status, honest)
- Status: APPLIED to the live files, not recorded as finished. There is no `REPORT.md`.
- Changed live: `theme-engine.js` (25,976 B to 45,939 B, saved 10:18 on 2026-12-12), `image-gen\ui\app.css` (10:20) and `app.js` (10:19), which now carry Aurora styling. Unchanged: `images.js`, `theme-picker.js`, `image-gen\ui\index.html` (same size/time as the backups) (M).
- Backups (pre-Aurora, taken 10:15): `d5-build\backup\mods\{images.js, theme-engine.js, theme-picker.js}` and `d5-build\backup\image-gen-ui\{app.css, app.js, index.html}`. Durable copy (M, 2026-12-12): `C:\Users\Huntress\.lmstudio\archive\d5-aurora-pre-backup-2026-12-12\{mods,image-gen-ui}\`. Roll back = close Bionic, copy those files back over the live ones, Ctrl+R.
- Scratch tests in `d5-build\`: `test-palette.js` (palette math + CSS balance), `smoke-engine.js` (engine against a fake DOM), `aurora-sample.css` (6.6 KB output).
- Re-run by me against the live engine: smoke test all `ok` (one expected "no raster" warning from the fake DOM), palette test all `ok` for 6 scene types x dark/light x blur 0/12, CSS balanced, no blur in default CSS (M, offline).
- Not verified: how it looks in a running Bionic (closed; no screenshot recorded) (U). DESIGN.md has not been updated for Aurora.

## Traps
- [volatile] PENDING Ctrl+R: images.js, theme-engine.js, theme-shaders.js and the Agents panel source were optimized (switch: localStorage `bionicPerfLegacy=1`). See `PENDING-DEPLOY-2026-12-12.md`.
- `Ctrl+R` reloads mods; changing `index.html`/`app.js` needs Bionic closed first. A Bionic update replaces `renderer\` and `main\app.js`: kit re-patches, but if the Agents button and mods vanish, run kit's patch and check `index.html` for the tag.
- Do not touch `_index.js`. Do not put `fetch`, Node or file reads in a mod; use a script tag on a file kit writes, or an iframe.
- A new floating mod surface with hard-coded dark colors must be added to `DARKFLOAT` or it turns illegible under a light theme (DESIGN.md).
- `skills-list.js` is not regenerated by kit (no generator found in kit source): new skills do not show in `/` until someone rebuilds it (M).
- Never run `lms` or launch Bionic to test a mod; do not type into its chat box.
- Do not stack glass on glass, blur the main pane, or exceed 20 px blur. Stay inside z-index 45-92.

## How to change it safely
- Who: Claude owns mod code and engine files; Gemini/Qwen may write small mods per the `bionic-mods` skill. Palette or theme tuning is Claude's.
- Close Bionic, copy the file to a dated backup beside it (or to `atlas`-adjacent scratch), edit, then ask the user to open Bionic and press Ctrl+R. Rename the newest mod to `.off.js` if it misbehaves.
- Verify without Bionic: node sandbox like `d5-build\smoke-engine.js` (read-only), then ask the user for a screenshot.
- Regenerate `skills-list.js` from `C:\Users\Huntress\.lmstudio\skills\*\SKILL.md` (name, display-name, description) when skills change; ask Claude.

## See also
`atlas/images.md` (Images section and servers), `atlas/kit-and-mcp.md` (kit, renderer patch, helper agents), `atlas/bionic-app.md`, `atlas/skills-and-prompts.md`. Deep docs: `...\Bionic's Mods\DESIGN.md`, `DESIGN-attachment-LM-Studio.md`, `...\apps\bionic\data\local-ai\bionic.md` (sections "Bionic's Mods", "Backdrop Themes").
