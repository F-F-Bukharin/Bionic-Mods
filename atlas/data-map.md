# Data map (where every kind of state lives under .lmstudio)
Owner: Claude · Last verified: 2026-12-12 · Sources: directory listings and size sums of C:\Users\Huntress\.lmstudio (PowerShell, read-only), read-only sqlite queries (table names and row counts only), apps\bionic\.internal\{projects-registry.json, server-logs-state.json, ng-mcp.json}, archive\*.txt. Bionic was CLOSED during this check.

TL;DR: Bionic state = `C:\Users\Huntress\.lmstudio\apps\bionic\` (settings, caches, per-project sqlite, projects, logs); everything big is models (142 GB), image-gen (102 GB) and kiwix (89 GB).
Chats are NOT in `conversations\` (empty everywhere): they are rows in each project's `.internal\ng-sessions.sqlite`. Private: `credentials\`, projects, sqlite, server-logs, scratchpads.
The trap: sqlite files here keep a 4 MB `-wal` even when Bionic is closed, so read-only row counts must include the WAL (copy db + wal to a scratch folder, never open the live file).

## Privacy legend
PRIVATE = holds the user's text, tokens or identity. Never open, quote or copy. Structure and counts only. Marked below.

## Where (sizes in MB, measured 2026-12-12; decimal point is a dot)
| Path | What | MB (files) |
|---|---|---|
| C:\Users\Huntress\.lmstudio\models\ | GGUF models, `<publisher>\<repo>\*.gguf`, 15 publisher folders (incl. pseudo-publishers `image-gen`, `audio-cpp`). See `models-and-loading.md` | 142,279 (32) |
| C:\Users\Huntress\.lmstudio\image-gen\ | kit image/video server data; `models\` is 99.6 GB. See `images.md` | 102,252 (93) |
| C:\Users\Huntress\.lmstudio\apps\ | only `bionic\` | 89,311 (1,231) |
| C:\Users\Huntress\.lmstudio\extensions\ | `backends\` 5,365 (19 folders: 16 llama.cpp builds, ASR, TTS, `vendor` 1,753), `models\` 4,594 (Voxtral 4,520, Phonon 73), `frameworks\` 637, `plugins\` 6 | 10,602 (7,783) |
| C:\Users\Huntress\.lmstudio\.internal\ | Classic LM Studio runtime state; `utils\` 202 MB of helper exes; `prompt-cache\` EMPTY | 203 (31) |
| C:\Users\Huntress\.lmstudio\bin\ | `lms.exe` + a stale `lms.exe.<uuid>.tmp` (two 115 MB files) | 230 (2) |
| C:\Users\Huntress\.lmstudio\kiwix-tools\ | `kiwix-serve.exe`, `kiwix-search.exe`, ICU dlls (not running now) | 60 (9) |
| C:\Users\Huntress\.lmstudio\scratchpads\ | **PRIVATE** agent scratch folders, 8 subfolders (2-char ids) | 57 (797) |
| C:\Users\Huntress\.lmstudio\skills\ | 15 global skills (agent-reach, bionic-mods, caveman, design-guide, game-bugfix, handoff-to-claude, humanizer, images, improve, local-ai, mod-fix, offline-library, red-team, story-writer, super-army) | 0.08 (25) |
| C:\Users\Huntress\.lmstudio\hub\models\local\ | Hub entries `qwen-4-optimal`, `nanbeige-optimal` (`model.yaml`, `manifest.json`; qwen also has `.bak`, `.bak-shell-fix`) | 0.07 (6) |
| C:\Users\Huntress\.lmstudio\archive\ | `README.txt`, `MOVED.txt` only: nothing archived now | 0 (2) |
| C:\Users\Huntress\.lmstudio\atlas\ | This atlas | 0 |
| C:\Users\Huntress\.lmstudio\credentials\ | **PRIVATE: never open** (not measured) | - |
| C:\Users\Huntress\.lmstudio\{audio,config-presets,good-enough,transcriptions}\ | Empty (0 files) | 0 |
| C:\Users\Huntress\.lmstudio\HANDOFF-for-Gemini.md, TICKETS-for-Claude.md, TICKETS-for-Gemini.md | Claude/Gemini hand-off and ticket notes, all written 2026-12-11 (6.8, 19.8, 11.7 KB). See `collaboration.md` | ~0.04 |

Under `C:\Users\Huntress\.lmstudio\apps\bionic\` (Bionic's own data):
| Path | What | MB (files) |
|---|---|---|
| ...\bionic\.internal\ | Settings, registries, caches, default-project sqlite (map below) | 296 (89) |
| ...\bionic\data\ | Offline knowledge: `kiwix\` 88,944 (108), `design-guide\` 0.5 (14), `local-ai\` 0.1 (6; contains `bionic.md`) | 88,944 (128) |
| ...\bionic\projects\ | **PRIVATE** 4 project folders, one uuid each | 55.5 (237) |
| ...\bionic\server-logs\ | **PRIVATE** engine logs, `YYYY-MM\YYYY-MM-DD.N.log` | 7.4 (13) |
| ...\bionic\Bionic's Mods\ | Window mods (`theme-*.js`, `images.js`, `skill-picker.js`, `skills-list.js`, docs). See `mods-and-ui.md` | 1.6 (39) |
| ...\bionic\extensions\plugins\lmstudio\ | Bundled plugins (js-code-sandbox, rag-v1) | 6.2 (722) |
| ...\bionic\settings.json | **PRIVATE**: classic settings with Hugging Face tokens and `jitModelTTL`. Do not open | 0.003 |
| ...\bionic\external-api-models.json | **PRIVATE-ish**: external API endpoints (may hold keys); not opened | 0.002 |
| ...\bionic\credentials\ | **PRIVATE: never open** | - |
| ...\bionic\{conversations,working-directories,user-files,workspace,bin,config-presets,hub}\ | Empty legacy folders (`hub\skills` only). Nothing lives here | 0 |

## How it works
1. Settings and registries are JSON in `apps\bionic\.internal\`; Bionic rewrites many of them at start (mtimes 2026-12-12 00:47 = last start). Close Bionic before any edit.
2. Projects: `.internal\projects-registry.json` lists 5 entries: 4 real project folders plus `default-project-identifier` whose `path` is `apps\bionic` itself (its sessions live in `apps\bionic\.internal\ng-sessions.sqlite`, currently empty). Each entry has `path`, `projectWorkingDirectoryPath`, optional `fileLinks` and `detached`.
3. A project folder `projects\<uuid>\` holds: `project.json` (keys `name`, `projectType`; all 4 are "regular"), `.internal\ng-sessions.sqlite` (+ `-shm`, `-wal`), `.internal\files\`, plus empty `conversations\`, `working-directories\` and `workspace\` (the agent's working folder, default `projectWorkingDirectoryPath`).
4. A project's working folder can point anywhere: one of the four points at a folder under the user's OneDrive Documents, so its files are NOT under `.lmstudio` (M).
5. `.internal\files\<2-char shard>\<base32 name>` is a content-addressed blob store (no extension): 199 blobs across 3 projects (M); snapshots and attachments that `file_references` and the `global_checkpoint_*` tables point to (E).
6. `workspace\MEMORY.md` exists in 2 of the 4 projects: the agent's memory file (design in `skills-and-prompts.md`). Contents PRIVATE.
7. Server logs: one file per day per run counter `N` (all 1 so far); `.internal\server-logs-state.json` stores the last file and its size. Logs hold prompts and replies because `http-server-config.json` has `logSensitiveData: true` and `verbose: true`. Speed lines for benchmarks are in `engine-and-cache.md`.
8. Model settings: hub entry `model.yaml` `config:` plus saved overrides in `.internal\user-concrete-model-default-config\` (9 files: per-GGUF `<publisher>\<repo>\<file>.gguf.json`, backups `.bak*`, and `local\qwen-4-optimal.json` which holds the hub entry's saved system prompt and `autoFit`). Which wins when they disagree: see `models-and-loading.md`.

## SQLite files (names and counts only; read-only; M 2026-12-12)
| File | Size | Tables and rows |
|---|---|---|
| apps\bionic\.internal\bionic.sqlite | 28 KB | `automations` 0, `migrations` 2, `session_observation_outboxes` 0 |
| apps\bionic\.internal\ng-sessions.sqlite (default project) | 192 KB | 13 tables (below), all empty except `migrations` 29, `global_checkpoint_retention` 1 |
| projects\d49037d8-...\.internal\ng-sessions.sqlite | 12.9 MB | `sessions` 76, `chat_entries` 2,584, `file_references` 145, `global_checkpoint_log` 59, `global_checkpoint_file_states` 24, `processed_user_messages` 5 |
| projects\aea19176-...\.internal\ng-sessions.sqlite | 7.8 MB + 4.2 MB WAL | `sessions` 22, `chat_entries` 2,629 (2,609 without the WAL), `file_references` 131, `global_checkpoint_log` 90, `global_checkpoint_file_states` 26, `processed_user_messages` 7 |
| projects\cdb3e051-...\.internal\ng-sessions.sqlite | 0.5 MB + 4.2 MB WAL | `sessions` 4, `chat_entries` 134 (96 without the WAL), `file_references` 18, `global_checkpoint_log` 18, `global_checkpoint_file_states` 18 |
| projects\635e2fda-...\.internal\ng-sessions.sqlite | 192 KB | empty (13 tables, `migrations` 29) |
| .lmstudio\.internal\local-inference-owner.sqlite | 0 bytes | No tables. A 512-byte `-journal` (2026-12-12 00:47) and an empty `.sqlite.packs` sit beside it. Not opened (opening could replay the journal) |
- The 13 `ng-sessions` tables: `chat_entries`, `cloud_media_receipts`, `file_references`, `global_checkpoint_file_states`, `global_checkpoint_log`, `global_checkpoint_retention`, `migrations`, `processed_user_messages`, `resource_cleanup_queue`, `room_session_references`, `rooms`, `sessions`, `side_chats`. `rooms` and `side_chats` are 0 everywhere (M).
- Method (M): Python `sqlite3` with URI `file:<path>?mode=ro&immutable=1` for files with a 0-byte WAL. For files with a WAL: copy db + `-wal` into a scratch folder, count there, delete the copy. `immutable=1` ignores the WAL and undercounts.

## Caches and loose state in apps\bionic\.internal (M)
| File or folder | What | Size |
|---|---|---|
| model-index-cache.json | Index of all models (keys: models, conflicts, unclassifiedFiles, unresolvedVirtualModels, badModels, errors). Read it instead of `lms ls` | 653 KB |
| gguf-metadata-cache.json | Cached GGUF headers (architecture, layers, context). A stale classic copy (458 KB, 2026-11-18) sits in `.lmstudio\.internal\` | 797 KB |
| internal-engine-index.json, backend-preferences-v2.json | Engine catalogue; selected engine versions | 310 KB, 278 B |
| http-server-config.json, http-server.json | API server settings; live pid/port written at start (stale when closed) | 268 B, 59 B |
| ng-mcp.json (+ `ng-mcp.json.bak-env-fix`) | MCP servers: aseprite, good-enough, kit, godot (all enabled; aseprite and godot hidden until named) | 2.4 KB |
| download-jobs-info.json, single-downloads-info.json | Download history | 1.4 MB, 160 KB |
| ng-cloud-models.json, cloud-account-usage.json, lm-link-account-status-cache.json | Cloud model list and account state | 10.5 KB, 616 B, 205 B |
| cloud-account.json, lms-key-2, local-identity.json, user-profile.json | **PRIVATE** identity and keys. Never open | 11.8 KB, 24 B, 28 B, 1.7 KB |
| settings.json, settings.json.before-kill-optimizer | Bionic settings and the pre-tuning backup (voice autoload) | 3.1 KB, 3.2 KB |
| utils\ | `node.exe`, `deno.exe`, `esbuild.exe`, `rg.exe`, `shfmt.exe`, `wxc-exec.exe` | 211 MB |
| bundled-models\ | `nomic-embed-text-v1.5.Q4_K_M.gguf` (embeddings for RAG) | 80 MB |
| skills\ | 14 built-in skills + `manifest.json` | 0.15 MB |
| temp\ | 10 temporary files | 0.4 MB |
| EMPTY folders | `api-prediction-history`, `cached-rag-pipeline-chunks`, `config-presets-drafts`, `lm-link-state`, `office-document-preview`, `retrieval-sessions`, `staged-updates-app`, `temp-downloads` | 0 |
| prompt-cache (in `.lmstudio\.internal\`) | EMPTY since 2026-11-04. llama.cpp keeps its prompt cache in RAM (`--ctx-checkpoints 32`), nothing is saved to disk (M) | 0 |
Other empty cache folders in `.lmstudio\.internal\`: `parsed-documents-cache`, `files`, `global-hotkeys`.

## Facts and numbers
- Server logs (M): 13 files, 7.4 MB; by month 2026-08 0.02 MB (1 file), 2026-10 0.8 (2), 2026-11 0.06 (3), 2026-12 6.55 (7). Biggest: 2026-12-06.1.log 2.97 MB, 2026-12-11.1.log 1.74 MB. `bionicLocalModelLogsLineLimit` 500, `developer.runtimeLogVerbosityLevel` 3.
- Kiwix (`apps\bionic\data\kiwix\`, M): 88,944 MB in 108 files. Top-level ZIMs: wikipedia_en_all_nopic_2026-06 50,250 MB; wiktionary_en 14,160; ifixit_en 3,405; wikibooks_en 3,380; mdwiki_en 2,196; wikivoyage_en 1,022; zimgit-post-disaster 615; appropedia_en 555; zimgit food/medicine/knots/water 93, 67, 27, 20; freecodecamp_en 11. Subfolders `devdocs\` (32 ZIMs, 93 MB) and `stack_exchange\` (8 ZIMs, 13,051 MB). Each ZIM has a `.sha256`; plus `library.xml`, `urls.txt`. No partial `.p0` files (M). `kiwix-serve` is not running.
- Scratchpads (M, PRIVATE): `4q` 17.6 MB (112 files), `ja` 33.9 (22), `kp` 0.2 (2), `o8` 0.1 (15), `q8` 0.2 (1), `tj` 0 (1), `w4` 0.4 (42), `x8` 4.3 (602, newest, 2026-12-12). File types: 222 .md, 198 .py, 157 .json, 151 .png, 12 .ps1, 12 .js. Bionic tells agents to stage skills here before `skill.install` (C, bionic.md).
- Archive: `MOVED.txt` lists two GPT4chan folders that were moved back to `models\` on 2026-12-11; nothing is archived (M).
- Biggest reclaimable items (E, ask first): llama.cpp builds older than 2.86.1 in `extensions\backends` (about 2.2 GB; keep the one in `backend-preferences-v2.json`), `lm-studio-updater` installers 868 MB (outside `.lmstudio`), stale `lms.exe.<uuid>.tmp` 115 MB.

## Traps
1. Looking for chats in `conversations\`: empty. They are in sqlite. Do not open or dump them; counts only.
2. Reading a WAL-mode db with `immutable=1` undercounts and opening the live file writes `-shm`. Use a scratch copy of db + `-wal`.
3. `apps\bionic\settings.json` and `external-api-models.json` look like harmless settings but hold tokens or endpoints.
4. `workspace\` of a project is agent work product (may be a user's private project). Do not list its file names in shared notes.
5. Bionic re-saves `.internal\*.json` on exit and overwrites edits made while it runs.
6. `http-server.json` and `llmster-pid.lock` look like live status but are stale when Bionic is closed.

## How to change it safely
- Read-only by default. Writes only to files you own, never to `credentials\`, sqlite, `projects\`, `server-logs\`.
- Settings or registries: user closes Bionic, back up, edit, restart, re-read to verify.
- Deleting caches or old engines needs the user's yes in the current message; Bionic must be closed; keep the engine named in `backend-preferences-v2.json`.
- Sizes: `Get-ChildItem <dir> -Recurse -Force -File | Measure-Object Length -Sum` (skip `credentials`).

## See also
- `atlas/bionic-app.md` (app, settings, processes), `atlas/models-and-loading.md`, `atlas/engine-and-cache.md`, `atlas/images.md`, `atlas/kit-and-mcp.md`, `atlas/skills-and-prompts.md`, `atlas/collaboration.md`
- Deep doc: `C:\Users\Huntress\.lmstudio\apps\bionic\data\local-ai\bionic.md` (folder layout section)
