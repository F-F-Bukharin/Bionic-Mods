# Pending deploy: features and optimization round (2026-12-12)

Owner: Claude · Last verified: 2026-12-12 (source, tests and review only; nothing measured live)

TL;DR: kit, Opti-Loader, Bionic's Mods, the Images page and good-enough were optimized in source while the user gamed.
Every change sits behind a default-ON switch whose OFF path is the old code. Nothing is built or deployed except two
files read live from disk (see "Already live"). Three independent reviews ran; their real findings were fixed.

## Already live (read from disk, no build)
- `image-gen\ui\app.js` (the Images page): served by kit from disk on every page open. Safe with the OLD kit.exe: the
  lean poll query (`?brief=1&since=`) is sent only after kit answers `POST /api/job`, which the old kit 404s.
  Rollback: localStorage `kit-images.lean` = `0` in the Images iframe.
- `Bionic's Mods\images.js`, `theme-engine.js`, `theme-shaders.js`: on disk, take effect at the next Ctrl+R in Bionic.
  Rollback: localStorage `bionicPerfLegacy` = `1`, then Ctrl+R.

## Waiting for a build (user's OK, game closed)
| Piece | Where | Switches (OFF = old code) |
|---|---|---|
| kit helpers, threading, find/write | `qwen-kit\src\agents.rs, main.rs, files.rs, calc.rs` | `KIT_HELPER_MAXTOK=0`, `KIT_WRAP_KEEP_TOOLS=0`, `KIT_SERIAL=1`, `KIT_FIND_OLD=1`, `KIT_WRITE_OLD=1`, `KIT_HELPER_READ_OLD=1` |
| kit Images server | `qwen-kit\src\images.rs` | `KIT_IMAGES_AUTOSAVE=0`, `KIT_IMAGES_OLD_AGE=1`, `KIT_IMAGES_GAMECHECK=0`, `KIT_IMAGES_TOOLHELP=0`, `KIT_IMAGES_ELIDE=0`, `KIT_IMAGES_ACCEPT=0` |
| Agents panel (renderer patch) | `qwen-kit\src\bionic_panel.js` -> kit-agents.js via `--patch-bionic` | localStorage `bionicPerfLegacy=1` |
| Opti-Loader tick | `Kill-Optimizer\src\` (uncommitted; new `tick.rs`, `trace.rs`) | `OPTI_LEGACY_TICK=1`; timing: `OPTI_TRACE=1` |
| good-enough MCP | `mod-sources\good-enough\server_lite.py` | one line in `ng-mcp.json` (args[0] `server.py` -> `server_lite.py`) |

## What changed, in one line each
- kit helpers: token caps 4096 read-only / 8192 edit (a cut reply gets a note and another round; two cuts in a row wrap
  up); report round 2000 tokens, effort none, retried without tools if it returns only calls; one thread per tool
  call with serialized stdout; stdin EOF waits up to 5 s for running calls; busy text points at `agents_wait`
  (uncollected reports lock new runs for 60 s); find prints a path once with a ±100-char window; write errors name the
  match lines and accept a unique whitespace/CRLF-loose match; helper reads capped at 9,500 chars on whole lines;
  calc depth 200; run folders pruned to the newest 50.
- kit Images: a finished job is saved by kit when the page is gone (`POST /api/job`, dedupe by job id + sd-server
  run); the 20-min job cap became 10 min without progress / 90 min ceiling (silent polls count only against the
  ceiling); the chat model is not reloaded while a fullscreen game or app runs (SHQueryUserNotificationState 2/3/4);
  process list via Toolhelp32 instead of tasklist.exe; polls trim the unchanged preview and the finished result
  (measured, debug build: 0.16 ms on a 2 MB poll, 8.1 ms on a 28 MB answer); accept loop capped at 32 connections.
- Images page: clips load within 600 px, drop their decoder beyond 1200 px, autoplay only while on screen and the
  page is visible.
- Agents panel: timers stop while Bionic is unfocused, with a catch-up on return; ask.js polling backs off to 3 s in
  front / 12 s away; anchor and chat-box lookups cached (about 10x fewer whole-page scans, sandbox count); a body
  observer replaces the 500 ms relabel poll.
- Mods: images.js and theme label timers focus-gated; images.js skips redraws when the list is unchanged; per-scene SVG
  step rate (3-8 fps for 11 slow scenes, 15 for the rest; an explicit `bionicThemeFps` wins); shader program cache
  2 -> 10 min.
- Opti-Loader: one process snapshot per tick instead of 3; path facts memoized per (pid, create time); GPU half of
  evacuate runs on mode entry, every 90 s, or while a young app exists; one audio render walk plus a Bluetooth-only
  capture walk (was 3 walks); in-call list cached 5 s for the tick (the kill sweep reads it fresh); DXGI LUID cached
  10 min; Aggressive skips its worker sweep when an exact pre-check finds nothing to close. Estimate: about half of a
  15-30 ms tick.
- good-enough: stdlib-only server (measured: startup 814 -> 104 ms, CPU 0.69 -> 0.09 s, memory 43.2 -> 9.5 MiB; exits on
  EOF in about 10 ms). Accepts JSON-string arguments and ignores cancelled calls like FastMCP. 90/90 equivalence checks.

## Verification so far
- kit: cargo check clean; 62 tests pass (1 bench ignored). Sandbox suite 103/103 (mods + panel).
- Opti-Loader: cargo check clean; 41 tests incl. one live read-only detect equivalence on this PC.
- good-enough: `test_lite.py` 90/90. Images page: `node --check`; review traced old-kit degradation.
- Not verified live: anything needing Bionic reloaded, the model, sd-server or the agent running.

## Known trades (user-visible)
- A fullscreen browser or video also delays the chat-model reload after images (no timeout; `KIT_IMAGES_GAMECHECK=0`).
- Opti-Loader: an app crossing 180 s age gets its iGPU preference up to 90 s later (applies at its next start anyway).
- Mods: an ask_user card can show up to 3 s late in front / 12 s away; logo spin and question dot can lag 10 s while
  unfocused; slow SVG scenes step at 3-8 fps (about 1.5 px per step at 1920 px).
- Shader GL contexts are held 10 min instead of 2 (browsing 16+ shader themes in 10 min drops the oldest, stopped one).

## Deploy order (after the user is done gaming)
1. Images page idle. Build: `cargo build --release` in qwen-kit (stop kit --images PID first, or rename bin\kit.exe
   aside); close Bionic; replace kit.exe; run `kit --patch-bionic`; start Bionic; restart kit --images.
2. Opti-Loader: build release; quit the tray app; replace; start. Measure: run 10 min with `OPTI_TRACE=1`, then 10 min
   with `OPTI_TRACE=1 OPTI_LEGACY_TICK=1`; compare `trace` lines in `%LOCALAPPDATA%\Kill-Optimizer\agent.log`.
3. good-enough: change ng-mcp.json args[0] (back it up first), with Bionic closed.
4. Ctrl+R in Bionic for the mods.

## Not done / proposals
- OL-5 (hold Bluetooth audio): DROPPED, Bluetooth audio is non-negotiable (user, 2026-12-12). OL-9 (Widgets): user's call.
- Shader fps 30 -> 20, shader scale, lazy theme loading, mean-speed SVG seeds (aurora/paper-garden 8 -> 4 fps),
  seed scaled with window width.
- `http.rs` `request_with`: drop two of three copies of a 28 MB body (about 56 MB transient, estimate).
- Opti-Loader drift guards: `young_prefilter` and `Pre::any_candidate` are hand copies of the loops they predict;
  have the loops call them, or log a dry-run diff under `OPTI_TRACE`.
- Opti-Loader: retry the GPU half in 15 s (not 90 s) after a failed GPU read (Opti-Loader review nit).
