# kit (qwen-kit) and MCP servers
Owner: Claude · Last verified: 2026-12-12 · Sources: qwen-kit `src\` (main, agents, bionic, extras, files, sys, web, godot, http, bionic_panel.js, images.rs entrypoints), `dist\README.md`, `bionic.md`, ng-mcp.json (structure only), mcp-management SKILL.md, TICKETS-for-Claude.md, live process list
Citations `file:line` are in `C:\Users\Huntress\.claude\mod-sources\qwen-kit\src\` (kit.exe built 2026-12-11 22:39; source newer than that is not covered).

TL;DR
- kit = one dependency-free Rust exe: an MCP server giving Qwen 10 tools (11 with `--run`), the helper-agent engine, the Bionic window patcher (Agents panel, Mods loader, ask_user card) and the Images server (`--images`).
- Bionic's window can't call localhost, so kit talks to it through small JS files it writes (live.js, ask.js, _index.js) that the patched page loads as script tags.
- Trap: kit re-applies the patch on every start, so `--unpatch-bionic` does not stick; and a running `kit.exe --images` locks the exe, so close Bionic and stop it before swapping `bin\kit.exe`.

## Where
| Path | What |
|---|---|
| `C:\Users\Huntress\.claude\mod-sources\qwen-kit\bin\kit.exe` | Deployed binary, 1,226,240 B, same SHA-256 as `target\release\kit.exe` (M). `bin\kit.old-222241.exe` = previous build kept aside |
| `C:\Users\Huntress\.claude\mod-sources\qwen-kit\src\` | Source of truth: main, agents, bionic, extras, files, sys, web, godot, http, json, calc, images (.rs) + bionic_panel.js, logo.b64, mods_readme.md, mods_example.js |
| `C:\Users\Huntress\.claude\mod-sources\qwen-kit\dist\` | `README.md` = newest kit docs. `dist\kit\` = OLD snapshot (kit.exe 992 KB, 19:04; its `source\src` differs from `src\` in 7 files). Never build or ship from it (M) |
| `%LOCALAPPDATA%\qwen-kit\` | Data dir (main.rs:47): `notes.txt`, `backups\` (newest 200), `agents\`, `ask.js` (only after ask_user ran), `bionic-csp.txt` (patch stamp) |
| `%LOCALAPPDATA%\qwen-kit\agents\` | `live.js` (panel feed) + one folder per run `yyyymmdd-hhmmss\` with `agent-N.md` and `summary.md` (agents.rs:541,773,785,860). Holds Qwen's task text: structure only |
| `C:\Users\Huntress\AppData\Local\Programs\Bionic\resources\app\.webpack-bionic\renderer\` | Patched: `index.html` (+1 script tag), `index.html.kit-backup`, `kit-agents.js` (45,326 B) (M) |
| `C:\Users\Huntress\AppData\Local\Programs\Bionic\resources\app\.webpack-bionic\main\app.js` | Bionic main bundle, 23.7 MB; kit edits its Content-Security-Policy (M) |
| `C:\Users\Huntress\.lmstudio\apps\bionic\.internal\app-install-location.json` | Where kit finds Bionic.exe, then the renderer dir (bionic.rs:22) |
| `C:\Users\Huntress\.lmstudio\apps\bionic\Bionic's Mods\` | Mods folder; `_index.js` = load list written by kit |
| `C:\Users\Huntress\.lmstudio\apps\bionic\.internal\ng-mcp.json` | MCP server registry |
| `C:\Users\Huntress\.lmstudio\skills\` | Global skills; helpers read `SKILL.md` from here (extras.rs:26) |

## How it works
1. Modes (main.rs:160-186, checked in this order): `--godot` = separate MCP server, 4 tools (godot.rs:215). `--images` = HTTP server on 127.0.0.1:7860 plus on-demand `sd-server` on 7861; new auth token written to `image-gen\token.js` every start; silently exits if 7860 is taken (images.rs:27-28,1331-1347); see `atlas/images.md`. `--patch-bionic` / `--unpatch-bionic` print a result, exit 1 on error. Anything else = MCP server on stdin/stdout (main.rs:203-289); `--run` adds the `run` tool (main.rs:186-191). No other flags exist. Env: `KIT_LLM_PORT`, `KIT_GODOT`, `KIT_DEBUG=<folder>` (saves every helper request body = full conversation; keep off).
2. On every MCP start kit spawns a thread: `bionic::patch()` then `agents::clear_stale_run()` (main.rs:181-185). The tool list is built once at start (main.rs:187-202); tool servers and skills named in the `agents` description are read then, so new servers appear only after kit restarts.
3. A panic inside a tool becomes an error reply, not a dead server (main.rs:268; release profile keeps unwinding, Cargo.toml).
4. `agents` / `agents_wait` stream MCP `notifications/progress` if the client sent a progressToken (main.rs:233-258).
5. `--patch-bionic` (bionic.rs:115-145): find renderer dir (path from app-install-location.json, else `%LOCALAPPDATA%\Programs\Bionic`) > create Mods folder with README + `example-clock.off.js` + `_index.js` > write `kit-agents.js` (placeholders for live.js, ask.js, Mods URLs and logo filled in) only if content changed > insert `<script defer="defer" src="kit-agents.js"></script>` before `</head>`, saving `index.html.kit-backup` once > patch `main\app.js` (below) > make `agents\`.
6. CSP patch (bionic.rs:79-112): adds `frame-src 'self' data: blob: http://127.0.0.1:7860` to Bionic's Content-Security-Policy so the Images iframe can load. Skipped if `bionic-csp.txt` still matches app.js size+mtime; writes temp file then renames; errors if the policy text is not found (a Bionic update changed it). Takes effect on next Bionic start.
7. `--unpatch-bionic` (bionic.rs:148-169): removes the tag, deletes `kit-agents.js`, cuts the frame-src text from app.js (plain overwrite, not atomic), deletes `bionic-csp.txt`. Keeps `index.html.kit-backup` and the Mods folder.
8. File channel (bionic_panel.js): the page adds `<script src=file:///...live.js?t=now>`; poll 1 s while the panel is open or a run is active, else 4 s (:265). `ask.js` poll 1.5 s, a card shows only if asked within 30 min and not already answered (:604-605). `live.js` is rewritten atomically (temp + rename) with a heartbeat every 5 s (agents.rs:596,611-615); the panel calls a run dead after 20 s of silence (:89). Ping button reloads live.js and says alive / interrupted / finished (:241-255).
9. Mods loader (bionic_panel.js:326-339): load `_index.js` (sets `window.__bionicMods`), then each listed file as a script. Only at window load: user presses Ctrl+R (kit adds Ctrl+R / F5 = reload, :611-613). `_index.js` is rewritten by `write_mod_index` (name order, `.off.js` and `_index.js` skipped; bionic.rs:48-57) when kit patches, or when kit's own `write` creates or edits a file under the Mods folder (files.rs:395,440). Files written by other tools (Claude, `run`) do NOT refresh it.
10. Effort relabel (bionic_panel.js:277-322): Bionic's Off / Low / High / Extra high become Off / Low / Medium / High every 500 ms, only in the effort menu or when a Qwen model is selected.
11. Helper agents (agents.rs): `agents` validates and returns at once; one thread per task talks to the local API (`/v1/chat/completions`, streaming) on the model already loaded; `agents_wait` blocks up to its limit then returns reports or "still working". Only one run at a time (agents.rs:677-679). Logs go to the run folder.
12. Model + server (agents.rs:86-132,141-148): port = `KIT_LLM_PORT`, else `http-server-config.json` (Bionic, then LM Studio), else 1234. Model = first loaded non-embedding model whose id contains "qwen", else first loaded. If the server is off kit runs `lms server start` ONLY when Bionic.exe or LM Studio.exe is running (tasklist check); otherwise it errors.
13. Helper tool access (agents.rs:165-169,463): read, find, web, pc, calc, `ask_lead`; with `edit=true` also write and run. Never notes, ask_user, agents, agents_wait. Other MCP servers appear as `server__tool` only if the task text names the server as a whole word, or it is in `use` (agents.rs:199-210). Servers come from ng-mcp.json (enabled, stdio only, minus `kit` and `good-enough`; extras.rs:17,71-90; `hideFromAgentUnlessMentioned` is not read), else `.lmstudio\mcp.json`. Skills: SKILL.md body, first 6,000 + last 1,500 chars, put in the system prompt (extras.rs:60).
14. `ask_lead`: the helper ends with status `question` and report `QUESTION for the lead: ...` (agents.rs:454-457,481-486). There is no resume: the coordinator starts a new `agents` call with the answer in the task.

## Facts and numbers
Tools (all limits C unless noted):
| Tool | Args | Limits |
|---|---|---|
| `read` | path, from=1, lines=200 | lines clamp 1-1000 (main.rs:83); 20,000 chars/call, 2,000/line, 300 folder entries (files.rs:10-12); UTF-16 LE files decoded up to 64 MB (:112); binary refused (:128); `~` and `%VAR%` expanded (:19) |
| `find` | text, folder, name | 60 result lines, 5/file, skip files over 32 MB, 20 s (files.rs:13-16); skips .git, node_modules, target, __pycache__, .venv, venv, $recycle.bin, system volume information, .cache, the Windows dir and symlinks (:17,266,273); also matches file names; `name` = substring or `*` wildcard |
| `write` | path, text, old, whole | `old` must match exactly once (files.rs:414-420); backup before every edit, newest 200 kept (:361); creating a new file makes no backup (:394); refuses the Windows folder (:379) and non-UTF-8/16 files (:405); keeps BOM / UTF-16 / CRLF (:401-413) |
| `run` | command, folder, seconds=60 | clamp 1-600 (main.rs:86); output first 4,000 + last 8,000 chars (sys.rs:15-16,188); `powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass` (sys.rs:172); exists only with `--run` |
| `web` | query, page=1 | DuckDuckGo HTML, 8 results (web.rs:8,300); a link = page text in 8,000-char parts (web.rs:7); curl.exe, 20 s, 10 MB max (web.rs:21); keeps only the last page (main.rs:43) |
| `pc` | none | date/time, RAM, GPU via nvidia-smi (5 s), fixed disks, top 8 apps by memory (sys.rs:216-310) |
| `calc` | expr | one expression, schema lists functions (main.rs:31) |
| `notes` | add, remove | one per line in notes.txt, max 200 (main.rs:138) |
| `ask_user` | questions[{question, options, multi}] | max 4 questions, question cut 300 chars, up to 6 options of 120 chars (code) though the schema says 2-4 (main.rs:101-111,38); writes `ask.js`, then the model must stop |
| `agents` | tasks[1-4], names, use, edit, minutes=4, effort=low | minutes clamp 1-20 (main.rs:260); effort enum low/medium/high (main.rs:34) |
| `agents_wait` | seconds=240 | clamp 5-270, under Bionic's tool-call limit (main.rs:265) |

Helper agents (agents.rs):
| Item | Value |
|---|---|
| Slots | MAX_AGENTS 4 (:14); the model has 4 slots and the lead uses one, so 3 is the fast setup (M per bionic.md) |
| Context cap | `cap_for(n)` = (131,072 pool - 40,960 lead reserve) / n, max 65,536, rounded down to 1k (:16-33): n=1 64k, 2 44k, 3 29k, 4 22k |
| Trim / final | past 75% of cap only the last 2 tool results are kept; past 87.5% no more tools, write the report (:29-33,487-499). n=1: 49,152 / 57,344 tokens |
| Rounds | 30 (:21); then wrap-up; report round max_tokens min(cap/4, 6,000); normal rounds min(max(cap-used, 4096), 16,384) (:291) |
| One tool result | 12,000 chars = first 8,000 + last 4,000 (:22,477) |
| Time | `minutes` is a soft limit: wrap-up request at the deadline (:280-289); hard stop 60 s later mid-reply, status `stopped (time limit)` (:313-317,391); one model call may wait up to 900 s (:23) |
| Effort | low>low, medium>high, high or xhigh>xhigh, off or none>none (sent as OpenAI `none`), anything else>low (:754-761). Panel shows none/low/medium/high (bionic_panel.js:199) |
| Statuses | done, wrapped up (round limit / time limit / Nk context), stopped (time limit), question, failed: reason (:287,384,391,482) |
| Not passed to helper servers | the `env` block of ng-mcp.json: kit starts servers with command + args only (extras.rs:63-68,122-129) |
| Panel | always 4 cards, idle ones grey (bionic_panel.js:182-206); feed keeps 12 lines (agents.rs:810) |

Doc-vs-source mismatches (fix the doc, not the source; row = where the wrong text is):
- `bionic.md:307` "Context per helper 65,536; drop past 50,000; stop past 57,000" is the 1-helper case only; see Context cap / Trim rows above. `dist\kit\README.md:12` still says "own 64k" (stale; `dist\README.md:12` is right).
- `bionic.md:322-326` and `dist\README.md:34` never mention the `main\app.js` CSP edit (bionic.rs:79-112). A Bionic update that changes app.js text makes `--patch-bionic` print an error but the panel still works; only the Images page breaks.
- `bionic.md:324` and `dist\README.md:34` say unpatch then restart Bionic removes the button. Source (main.rs:181-185) re-patches at every kit start, so it comes back unless the `kit` server is disabled (E: Bionic starts enabled stdio servers at launch; not tested).
- `dist\README.md:31` "leave out --run to stop PowerShell": `agents` with `edit=true` still gives helpers `run` (agents.rs:274,463; no gate on `--run` in main.rs:262).
- `bionic.md:259` "The user approves each change", `mcp.setEnabled` applies at once with no prompt (mcp-management SKILL.md:91). The doc also omits `mcp.authenticate` and `mcp.signOut` (SKILL.md:101-111).
- Source comments: main.rs:3 says "8 tools" (real: 10, 11 with run); main.rs:92 lists only 8 names; bionic.rs:80 says "78 MB" (app.js is 23.7 MB, M).

## Traps
- [volatile] PENDING DEPLOY: kit source has new helper caps, threading, find/write and Images changes not in bin\kit.exe yet. See `PENDING-DEPLOY-2026-12-12.md` before trusting any number on this card.
- A running exe cannot be overwritten. Right now (M, 2026-12-12) `kit.exe --images` PID 11032 runs from `bin\kit.exe` while Bionic is closed. Claude started it detached (WMI + `conhost --headless`) on 2026-12-12; `HKCU\...\Run\QwenKitImages` starts it at each sign-in. Stop it first, or rename the exe aside as was done for `kit.old-222241.exe` (the rename of a running exe works on Windows, E).
- Restarting `--images` rewrites `image-gen\token.js`; open Images pages hold the old token and need a reload.
- `_index.js` is refreshed only by kit's own `write`, or when kit starts / patches. A mod file added by any other tool stays hidden until `kit.exe --patch-bionic` runs (safe with Bionic closed) or Bionic restarts kit. Ticket sync note (TICKETS:8) says 3 mods; `_index.js` now lists 8 (images, skill-picker, skills-list, theme-engine, theme-picker, theme-pixel, theme-scenes, theme-shaders) (M).
- Never run `lms` with Bionic closed (headless Bionic blocks the app). kit itself guards this (agents.rs:106-113); you must too.
- Helper agents started aseprite without its env (ASEPRITE_PATH etc.); qwen_lite.py falls back to defaults (`~/qwen-sprites`) so output may land in a different folder than when the lead uses it (C, qwen_lite.py:28).
- Panel/Mods changes need Ctrl+R in Bionic; kit changes need Bionic restart.

## MCP server registry
`ng-mcp.json` shape (M): `{"servers":[{id, name, description, enabled, hideFromAgentUnlessMentioned, connection:{type:"stdio", command, args[], env{}}}]}`. File last written 2026-12-12 01:22. Env values are not recorded here (aseprite and good-enough have some).
| name | command (args) | enabled | hideFromAgentUnlessMentioned | env keys |
|---|---|---|---|---|
| `kit` | `C:\Users\Huntress\.claude\mod-sources\qwen-kit\bin\kit.exe` (`--run`) | true | false | none (`{}`) |
| `godot` | same exe (`--godot`) | true | true | none (`{}`) |
| `aseprite` | `C:\Users\Huntress\.claude\mod-sources\aseprite-mcp\aseprite-mcp-main\.venv\Scripts\python.exe` (`...\aseprite-mcp\qwen_lite.py`) | true | true | ASEPRITE_PATH, ASEPRITE_WORKDIR, ASEPRITE_REVIEWER, MAX_REVIEWS |
| `good-enough` | same python (`...\mod-sources\good-enough\server.py`) | true | false | REVIEWER |
- Every entry carries an `env` object (kit and godot: empty `{}`). That is Gemini's "env:{} fix" (verified by Claude 2026-12-12): before it, kit, godot, aseprite and good-enough did not load. Keep an `env` object on every entry. The pre-fix copy is `ng-mcp.json.bak-env-fix` (M). The exact failure mode was not recorded (U).
- `bionic_tool` commands (mcp-management SKILL.md, C): `mcp.list` (use returned ids), `mcp.install --name X (--url U | --command C) [--arg V]... [--auth] [--description] [--enabled] [--hide-from-agent-unless-mentioned]`, `mcp.update --server-id`, `mcp.uninstall --server-id`, `mcp.setEnabled --server-id --enabled`, `mcp.authenticate`, `mcp.signOut`. Flags only, no JSON. Env vars can only be set in the install form the user sees (SKILL.md:62), so servers that need env were added by hand-editing the file with Bionic closed (E).

## How to change it safely
- Source or binary: Claude only (software lane). Build is `cargo build --release` in `C:\Users\Huntress\.claude\mod-sources\qwen-kit\` (cargo at `C:\Users\Huntress\.cargo\bin\cargo.exe`, rustc 1.100.1, no crates; `target\release\kit.exe`). Ask first if the user may be gaming (full LTO build).
- Deploy a new kit.exe: 1) user closes Bionic (not mid-chat). 2) stop any `kit.exe --images`. 3) rename `bin\kit.exe` to `bin\kit.old-<HHMMSS>.exe`, copy `target\release\kit.exe` to `bin\kit.exe`, compare hashes. 4) user starts Bionic: new kit rewrites `kit-agents.js` if the panel changed; Ctrl+R if the window was already open. Do not edit `dist\kit\`.
- Check instances (read-only): `Get-CimInstance Win32_Process -Filter "Name='kit.exe'" | Select ProcessId,ParentProcessId,CreationDate,CommandLine`; redact any key/token in command lines before pasting. Now: one `--images`, no `--run`/`--godot` (Bionic closed) (M).
- Edit `ng-mcp.json` only with Bionic closed (it keeps the file in memory), after a backup; or use `bionic_tool` (user approves). Verify with `mcp.list` after Bionic starts.
- After a Bionic update: run `kit.exe --patch-bionic` (or just start Bionic), restart, check Agents button and the Images page.

## Open tickets touching kit
TICKETS-for-Claude.md (reviewed 2026-12-11, no status field; line refs in it are stale). My check against current source (C; "fixed?" = code for it exists, behaviour not re-tested):
- Images (images.rs): T1.1 proxy path injection HIGH, fixed? (`proxy_target` :987); T1.2 SD mutex held across long ops HIGH, U; T1.3 idle kills sd-server mid-job HIGH, fixed? (`job_active` :598,645); T1.4 unload_llms partial failure MED, U; T1.5 truncated bodies MED, fixed? (400/501 :1049-1064); T1.6 `?token=` on mutating routes LOW, fixed? (`query_token_ok` :971); T1.7 models.json splice / temp collisions / job handle LOW, U.
- Agents and panel: T2.1 effort off sends `none` HIGH, source still sends `none` on purpose, citing a 2026-12-11 22:02 server log (agents.rs:748-753); ticket premise conflicts, needs a live re-test (U); T2.2 static 64k cap HIGH, fixed (`cap_for`); T2.3 draft-restore race HIGH, U; T2.4 `lms server start` unchecked MED, fixed (`app_running`); T2.5 bad tool JSON runs with `{}` MED, fixed (`parse_args` :152); T2.6 non-atomic live.js in wait LOW, fixed (:723-730); T2.7 panel selection LOW, half fixed (bionic_panel.js:129), re-render part U.
- Adjacent, not kit source: T3.1-T3.5 (images.js, app.js, skill-picker, theme-picker), T4.1-T4.3 (Opti-Loader; T4.1 involves sd-server during `--images`).

## See also
- Deep doc: `C:\Users\Huntress\.lmstudio\apps\bionic\data\local-ai\bionic.md` (kit tools :270-326, MCP :246-268, Mods :353-363). kit's own README: `C:\Users\Huntress\.claude\mod-sources\qwen-kit\dist\README.md`.
- Cards: `atlas/images.md` (--images), `atlas/mods-and-ui.md` (Mods, Agents panel), `atlas/engine-and-cache.md` (slots, KV pool), `atlas/bionic-app.md` (install, lms), `atlas/collaboration.md` (tickets).
