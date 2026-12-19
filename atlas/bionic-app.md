# Bionic app (install, processes, settings, lms, built-in skills, shell reviewer)
Owner: Claude · Last verified: 2026-12-12 · Sources: Programs\Bionic\resources\{app\package.json, app-update.yml, app\.webpack-bionic\{main\bionic-locales\en.json, renderer\main_window.js, renderer\index.html, bundled-skills}}, apps\bionic\.internal\{settings.json, http-server-config.json, http-server.json, ng-mcp.json, backend-preferences-v2.json, skills\*}, Roaming\Bionic\{logs\main.log, Preferences}, HKCU Run (reg query), .lmstudio\bin\lms.exe (file info only, never run). Bionic was CLOSED during this check.

TL;DR: Bionic 1.2.6+2 is a per-user Electron app (code read-only under AppData\Local\Programs\Bionic, state under .lmstudio\apps\bionic). Local models run in a child `llama-server.exe`.
The one trap: any `lms` command while Bionic is closed starts a hidden headless `Bionic.exe --run-as-service`, and then the window "will not open". Read files instead of running `lms`.
Deep manual: `C:\Users\Huntress\.lmstudio\apps\bionic\data\local-ai\bionic.md` (models, load flags, kit, troubleshooting).

## Where
| Path | What |
|---|---|
| C:\Users\Huntress\AppData\Local\Programs\Bionic\Bionic.exe | Main exe, 225.5 MB, built 2026-12-09 13:40. Whole folder 1,489 MB, 5,241 files. Per-user install (no admin) |
| ...\Bionic\resources\app\package.json | name `lm-studio`, productName `Bionic`, desktopName `ai.elementlabs.bionic`, version `1.2.6+2`, main `.webpack-bionic\main\index.js` |
| ...\resources\app\.webpack-bionic\main\ | Main-process bundle (76.8 MB): `app.js` (obfuscated), numbered chunks, `bionic-locales\*.json` (18 languages) |
| ...\.webpack-bionic\renderer\ | UI bundle (89.4 MB): `main_window.js`, `mini_window.js`, `ootb_onboarding.js`, `project_launcher.js`, 7 `*.html`, `monaco-editor\`, `static\`. kit patch lives here |
| ...\.webpack-bionic\lib\ | Worker bundles (70 MB): `asr`, `tts`, `embedding`, `imageprocessing`, `llm`, `mcpoauth`, `systemresources`, `utility`, `liblmstudio` workers; pdfjs; libvips/sharp |
| ...\.webpack-bionic\bin\ | Helper binaries (766 MB): `node.exe`, `deno.exe`, `esbuild.exe`, `rg.exe`, `shfmt.exe`, `wxc-exec.exe`, `sqlite-vector.dll`, `bundled-models\`, `libstardust\`, `liblmstudio\` |
| ...\.webpack-bionic\bundled-skills\ | 14 built-in skills + `skill-manifest.json` (SHA-256 per skill). Copied to `apps\bionic\.internal\skills\` |
| ...\.webpack-bionic\bundled-plugins\ | Tarballs `js-code-sandbox`, `rag-v1` (installed into `.lmstudio\extensions\plugins\lmstudio\`) |
| ...\.webpack-bionic\lms.exe | The `lms` CLI shipped with the app (115 MB). Same MD5 as `.lmstudio\bin\lms.exe` |
| C:\Users\Huntress\AppData\Roaming\Bionic\ | Chromium profile, 44.6 MB: `logs\main.log`, `Crashpad` (33 MB), `node-compile-cache`, `Local Storage`, `Network`, `Preferences` (57 B, only spellcheck), `Local State`, `DevToolsActivePort` |
| C:\Users\Huntress\AppData\Local\lm-studio-updater\ | Updater cache, 868 MB: `installer.exe` + `pending\Bionic-1.2.6-2-win32-x64.exe` (two 434 MB copies of the version already installed) |
| C:\Users\Huntress\.lmstudio\apps\bionic\.internal\settings.json | Bionic settings (agent, localModels, voice, sessions, developer, skills, updates) |
| C:\Users\Huntress\.lmstudio\apps\bionic\.internal\http-server-config.json | Local API server settings |
| C:\Users\Huntress\.lmstudio\apps\bionic\.internal\ng-mcp.json | MCP server list (kit, godot, aseprite, good-enough). Details in `kit-and-mcp.md` |
| C:\Users\Huntress\.lmstudio\apps\bionic\.internal\skills\ | Built-in skills (read-only) |
| C:\Users\Huntress\.lmstudio\bin\lms.exe | The `lms` CLI (on the user PATH). Do not run it |
| C:\Users\Huntress\.lmstudio\extensions\backends\llama.cpp-win-x86_64-nvidia-cuda-avx2-2.86.1\ | Engine in use (826 MB); holds `llama-server.exe` |

## How it works
1. Start: `Bionic.exe` (Electron main) reads `.lmstudio\apps\bionic\.internal\*` and opens the main window from `renderer\index.html` (title tag still says "LM Studio").
2. Process tree when running (M for the service form on 2026-12-11 per bionic.md; the full tree is (E) because Bionic was closed now):
   - `Bionic.exe` main (no `--type`), plus Chromium children `--type=gpu-process`, `renderer`, `utility` (network, audio).
   - Worker utilities for the `lib\*worker.js` bundles (ASR, TTS, embedding, image processing, system-resources observer). main.log shows a separate "system resources observer process" (M).
   - `llama-server.exe` from the selected engine folder: one per loaded model, random internal port, `--api-key` set. Never print its command line unmasked.
   - MCP stdio children from `ng-mcp.json`: `kit.exe --run`, `kit.exe --godot`, `python.exe` (aseprite), `python.exe` (good-enough). `godot` and `aseprite` are hidden until named.
   - Built-in tool runtimes use `node.exe`, `deno.exe`, `rg.exe`, `shfmt.exe`, `esbuild.exe` copied to `apps\bionic\.internal\utils\`.
   - Outside Bionic but related: `kit.exe --images` (image-gen server) runs on its own from the HKCU Run key; it was running (pid 11032) while Bionic was closed (M).
3. `--run-as-service` mode: same exe, about 8 processes, no window. `lms` starts it when no Bionic is running. The string exists in the main bundle (M: found in `main\app.js`).
4. Local API: `http-server-config.json` port 1235, 127.0.0.1 only, not started at launch. `http-server.json` (`host`, `pid`, `port`) is rewritten at start by the app server `lms` talks to; with Bionic closed its pid is dead (M).
5. Updates: feed `bionic-updates.lmstudio.ai`, channel `stable`; `updates.automaticDownloadsEnabled` is true (M main.log, settings.json). After an update the renderer files are replaced and the kit patch disappears.

## Shell approval reviewer
What it is: every agent shell command goes through an approval mode chosen per session.
| Mode (`sessionConfig.shellMode`) | Label in the app | Behaviour |
|---|---|---|
| `off` | "Don't allow shell commands" | Shell tool disabled |
| `manualReview` | "Manual Review" | Asks you before every command |
| `autoReview` (default) | "Auto Review (Recommended)" | Safe-known commands auto-approved; the rest judged by a separate reviewer subagent; you are asked only if it flags a problem |
| `allowAll` | "Allow all" ("Allow the agent to run any command", warning colour) | No review at all |
- (C) enum and default: `renderer\main_window.js` (`shellMode:v.optional().default("autoReview")`, char offset ~1405105). Labels: `bionic-locales\en.json` lines 37281, 35007, 339.
- Chosen with the "Command approval settings" dropdown in the chat box; stored per session (and per new-session draft). There is no `shellMode` key in `.internal\settings.json` (M).
- Custom reviewer instructions: `agent.reviewerPreferenceEnabled` (true) and `agent.reviewerPreference` ("" = empty) in `.internal\settings.json`. UI text: "Custom instructions for Auto Review" / "Tell the reviewer your preference...".
- Result cards carry `approvalType` = `shellJudge` or `autoReviewer`. Messages seen in the UI strings: "A subagent is auto reviewing this command", "Auto review found an issue", "Explicit approval required", "Confirm potentially destructive shell command", "Approval reviewer failed: ...".
- Which model is the reviewer: no separate reviewer-model setting exists in the bundle (M: 0 matches), so it most likely uses the session's model and one of its slots (U).
- Related: `sessions.firstShellWarning` false, `developer.windowsPreferPowerShell` false, `terminal.profiles` empty. The built-in shell tool id is `lmstudio/shell-v1` (C).

## Facts and numbers
- Bionic 1.2.6+2, installed 2026-12-10 19:45 (folder mtime); first logged start 2026-08-17 on 1.0.8; 55 app starts logged; versions seen in the update feed: 1.0.8, 1.1.2, 1.1.8, 1.1.10, 1.2.0, 1.2.1, 1.2.2, 1.2.5, 1.2.6 (M main.log) [volatile].
- Engine selection (`backend-preferences-v2.json`): gguf = `llama.cpp-win-x86_64-nvidia-cuda-avx2` 2.86.1; ASR (`pte`) = `executorch-asr-win-x86_64-nvidia-cuda128-avx2` 0.0.8 (M) [volatile]. `extensions\backends` holds 19 folders, 5,365 MB: 16 llama.cpp builds (CPU avx2, CUDA, CUDA12, CUDA13, Vulkan; versions 2.28.2 to 2.86.1), the ASR build, `xn-ptts` (TTS) and `vendor` (1,753 MB shared libs) (M).
- Settings that matter, `.internal\settings.json` (M, 2026-12-12) [volatile]:
  - `agent.rootModelSpecifier` and `agent.visionSubagentModelSpecifier` = `local/qwen-4-optimal`; `agent.sessionAccess` = "operate"; `webSearchEnabled`, `explorationSubagentEnabled`, `widgetsEnabled` = true.
  - `localModels.autoFitMinContextLength` = 262144 (global default, bites models without their own context); `localModels.modelLoadingGuardrails.mode` = "off" (Bionic will not refuse an oversize load); `omlxPromptCacheMaxSizeGiB` = "auto" (MLX-only, no effect on Windows (E)).
  - `voice.autoLoadModel` = false (Voxtral would take 5.8 GB VRAM). Backup: `settings.json.before-kill-optimizer`.
  - `developer.runtimeLogVerbosityLevel` 3; `developer.betaDangerouslyEnableAgentControlAPI` false; `sessions.browserControlEnabled` false; `browser.storageMode` "memory".
  - `skills.globalSkillOverrides`: only `super-army` listed (enabled).
- `http-server-config.json` (M): port 1235, `networkInterface` 127.0.0.1, `cors` false, `justInTimeModelLoading` true, `autoStartOnLaunch` false, `verbose` true, `logSensitiveData` true (so server-logs hold prompts), `logLinesLimit` 500, `fileLoggingMode` "succinct". JIT idle unload (3,600 s) is `jitModelTTL.ttlSeconds` in `apps\bionic\settings.json` (that file holds tokens: never open it whole).
- lms.exe: 115.2 MB, built on Bun (file description "Bun", 1.3.3 is Bun's version, not lms's) (M). A stale `lms.exe.<uuid>.tmp` of the same size sits beside it (leftover of an update, E).
- Built-in skills (14, `apps\bionic\.internal\skills\`; SKILL.md size; ~tokens = bytes/4 (E)):
  | Skill | SKILL.md B | ~tok | Skill | SKILL.md B | ~tok |
  |---|---|---|---|---|---|
  | introspection | 15,407 | 3,852 | skill-management | 9,200 | 2,300 |
  | gmail | 14,164 | 3,541 | session-control | 7,475 | 1,869 |
  | google-drive | 13,138 | 3,284 | mcp-management | 4,818 | 1,204 |
  | browser-control | 10,051 | 2,513 | lm-link | 3,789 | 947 |
  | google-calendar | 8,145 (+2 files) | 2,036 | documents-presentations-spreadsheets-and-graphics | 2,410 (+9 files, 50 KB) | 602 |
  | models | 2,400 | 600 | file-history | 1,626 | 406 |
  | install-skill | 435 | 109 | create-skill | 423 | 106 |
  - All 14 SKILL.md bodies = 93,481 B, about 23,400 tokens if every one were loaded (E). Only name + description are listed up front: 1,203 chars, about 300 tokens (E). bionic.md says "about 6,600 tokens in every chat (M)": not reproducible from the files (U), keep as an unverified measurement.
- Related autostart entries (read-only `reg query`, 2026-12-12): HKCU Run `QwenKitImages` = `conhost.exe --headless kit.exe --images`; HKCU Run `OptiLoader` = `Opti-Loader\opti-loader.exe`. No Run key, Startup-folder item or scheduled task for Bionic itself (M). `HKCU\Software\Classes\bionic` = `bionic://` handler. Uninstall key `7c1a7243-...` "Bionic 1.2.6+2". 13 other Run entries are unrelated (Discord, Steam, etc.).
- User env var `LLAMA_ARG_FIT_TARGET=512` (M). `C:\Users\Huntress\.lmstudio\bin` is on the user PATH (M).
- main.log noise (M): "Cannot check for updates while not in Idle state: update-downloaded" 195x (stale updater state), "No engine is selected to load 'gguf'..." 93x, notification delivery failed 67x. Harmless unless they change.
- `Roaming\Bionic\DevToolsActivePort` says 9229, written 2026-12-11 22:23 = a launch with a remote-debug port; later launches did not rewrite it, so it is stale (E).

## Traps
1. `lms` while Bionic is closed starts the hidden service. Check: `Get-CimInstance Win32_Process -Filter "Name='Bionic.exe'" | Where-Object { $_.CommandLine -match '--run-as-service' }`. Fix: stop that tree (`taskkill /PID <main pid> /T /F`) with no model loaded.
2. Other `lms` traps (M, from bionic.md): `lms load -c <ctx>` skips auto-fit (13 tok/s); run Bionic as a normal user, not admin, or `lms` cannot reach it; use `model-index-cache.json` instead of `lms ls`.
3. A Bionic update replaces `renderer\` files: the kit patch (`kit-agents.js` + one `<script>` tag in `index.html`) vanishes. It is present now: `index.html` 2,764 B vs `index.html.kit-backup` 2,713 B, `kit-agents.js` 45 KB (M). Only `index.html` is patched, not `mini-window.html`.
4. `allowAll` shell mode removes every guard. Keep `autoReview` unless the user asks.
5. Two 434 MB installers in `lm-studio-updater\` look like a pending update but are the installed version (M). Do not delete without asking.

## How to change it safely
- Settings and `ng-mcp.json`: ask the user to close Bionic first (it rewrites them), back up the file, edit, restart, re-read the file to verify. Prefer Bionic's own `bionic_tool` for MCP and skills.
- Never touch `apps\bionic\settings.json`, `credentials\`, `.internal\lms-key-2`, `cloud-account.json`, `Roaming\Bionic\Local State`.
- Shell reviewer text: change in the app (Settings), not in the file.
- After any Bionic update: re-run `kit.exe --patch-bionic`, restart, check engine version and both hub entries.

## See also
- `atlas/models-and-loading.md`, `atlas/engine-and-cache.md`, `atlas/kit-and-mcp.md`, `atlas/mods-and-ui.md`, `atlas/data-map.md`, `atlas/opti-loader-and-pc.md`
- Deep doc: `C:\Users\Huntress\.lmstudio\apps\bionic\data\local-ai\bionic.md`
