# How Gemini, Claude, Qwen and the user work together
Owner: user (rules), Claude (keeps this card current) · Last verified: 2026-12-12 · Sources: HANDOFF-for-Gemini.md, TICKETS-for-Claude.md, TICKETS-for-Gemini.md, handoff-to-claude SKILL.md, qwen-kit source greps, image-gen\docs headings, `.gemini` directory listing (names only), session handoff CONTEXT.md

TL;DR: Gemini owns skills, prompts, writing and memory content; Claude owns software (qwen-kit, image-gen, Opti-Loader, mod code, llama-server and harness config); the user decides. Findings travel as ticket files in `C:\Users\Huntress\.lmstudio\`, never as edits to the other's files.
The trap: the ticket files have no status column and are partly stale. Trust this card's table (checked in source on 2026-12-12), then the code.

## Where
| Path | What |
|---|---|
| `C:\Users\Huntress\.lmstudio\TICKETS-for-Claude.md` | 22 tickets from Gemini (T1.1-T4.3), 160 lines |
| `C:\Users\Huntress\.lmstudio\TICKETS-for-Gemini.md` | 15 tickets from Claude (G1-G15), 132 lines |
| `C:\Users\Huntress\.lmstudio\HANDOFF-for-Gemini.md` | Who owns what, the user's rules, system map, review list (written 2026-12-11) |
| `C:\Users\Huntress\.lmstudio\skills\handoff-to-claude\SKILL.md` | How Qwen hands a hard bug to Claude |
| `C:\Users\Huntress\.lmstudio\image-gen\docs\` | Gemini's research docs: `speed-options.md`, `wan22-fast.md`, `ltx-2.5.md`, `minimax-h3.md` (+ sd-server docs) |
| `C:\Users\Huntress\.gemini\` | Gemini's own data (structure below) |
| `C:\Users\Huntress\.claude\plugins\cache\gemini-bridge-local\gemini-bridge\1.1.0\` | Claude-side gemini-bridge plugin (MCP server, agents, commands, hooks) |
| `C:\Users\Huntress\.claude\mod-sources\qwen-kit\` | Claude's code (source, `bin\kit.exe`, `dist\README.md`) |

## How it works
### Ownership
| Area | Owner |
|---|---|
| Qwen's skills (`skills\`), system prompt text, writing guides, `data\local-ai\`, `data\design-guide\`, memory content, sourced research docs | Gemini |
| qwen-kit (kit.exe tools, Agents panel), Images section (`image-gen`, `images.rs`, `ui\app.js`), Bionic's Mods code, Opti-Loader, `model.yaml` `config:` block, llama-server/harness flags and env vars | Claude |
| Priorities, GPU-heavy runs, downloads of gated files, accepting terms, any change to live configs | User |
| Qwen (Qwen 4 Optimal, local) | Does the user's tasks inside Bionic; reads this atlas with kit `read`; hands hard code bugs to Claude via `handoff-to-claude` |
- Neither AI changes the other's files. A finding becomes a ticket: file:line, root cause, desired behavior, test (HANDOFF-for-Gemini.md:12).
- Shared file: `model.yaml` holds Gemini's prompt text and Claude's load config; edit only your part.

### Done work, credited and verified
Verified by Claude on 2026-12-12 (per coordinator and the session handoff). These are closed; do not list them as Claude to-dos:
1. **Gemini patched the chat template inside Qwen's GGUF.** It fixed shell auto-review, which threw HTTP 500 because Bionic sends `enable_thinking=true` with `reasoning_effort=off`. Fixed at the source. `model.yaml` still carries a now-redundant `promptTemplate` override that can be removed later.
2. **Gemini fixed `ng-mcp.json` with `env: {}`.** kit, godot, aseprite and good-enough load again. (A `.bak-env-fix` backup sits beside it, M.)
3. **Gemini added a shell-dialect note to `model.yaml`** (one sentence on the `run` row: Bionic's `shell_command` runs Git Bash, so bash idioms are valid). Present in `model.yaml` (11,119 chars) but not yet in the other prompt copies (see `atlas/skills-and-prompts.md`).

### Tickets
- Claude to Gemini first, then Gemini's review of Claude's code (HANDOFF-for-Gemini.md "Please review"). Ticket files are plain Markdown; edit your own file only.
- `handoff-to-claude` skill (28 lines): Qwen writes `HANDOFF.md` in the project folder when two fixes failed, decompiling or a many-file rebuild is needed, or the user asks. Template: Goal, Symptom (exact error text), Repro, Files (path:line), Tried, Notes. At most 80 lines, English, adult content cited by file:line, not pasted.

### Gemini bridge (names only; nothing credential-like was opened)
- `.gemini\antigravity\` (6,791 files): `brain`, `builtin`, `cache`, `conversations`, `crashes`, `bin`, `annotations`, and `scratch\` with `claude-gemini-bridge`, `giant-fly-meme`, `glyph-channel-kit`, `qwen4-master-prompt` (Gemini's prompt draft).
- `.gemini\antigravity-cli\` (724 files): `brain`, `builtin`, `cache`, `conversations`, `implicit`, `crashes`, `cli.log`.
- `.gemini\config\` (29 files): `config.json`, `mcp_config.json`, `plugins`, `projects`, `sidecars`, `skills` (coordinate, debate, handoff, neon-packet, style-guide).
- Also `history\paseo`, `sandbox\python`, `tmp\paseo`, `installation_id`, `projects.json`.
- Claude-side plugin (README): TypeScript MCP server plus agents `gemini-director`, `builder-sonnet`, `grunt-haiku`, `refiner-opus`, `council-fable`; sync board `.gemini-bridge\CONTRACT.md` and `sync\state.json`; default billing is "Pro-first, $0 extra spend" (paid media is opt-in by environment variable). For this local-AI project the real channel is the ticket files plus the user.

## Facts and numbers
### Claude's tickets from Gemini (status read from source on 2026-12-12; (M) = code checked by grep, not live-tested)
| Ids | Area | Title in short | Status |
|---|---|---|---|
| T1.1 | images.rs | Proxy path injection | Fixed: `proxy_target` rejects control bytes, `\`, `..`, rebuilds query (M) |
| T1.2 | images.rs | SD mutex held 60-300 s | Fixed: `Phase` starting/stopping, state answers at once (M) |
| T1.3 | images.rs | idle stop kills running job | Fixed: queued/running job keeps sd-server up (M) |
| T1.4 | images.rs | unload/restore on partial failure | Fixed: unloaded models recorded as they go (M) |
| T1.5 | images.rs | Truncated body accepted | Fixed: 400 truncated, 501 chunked, with tests (M) |
| T1.6 | images.rs | `?token=` on mutating routes | Fixed: token query only on media, sidebar, leave (M) |
| T1.7 | images.rs | models.json splice, temp names, handle leak | Fixed: error JSON, unique temp names, `CloseHandle(job)` (M) |
| T2.1 | agents.rs | effort off sends "none" | Closed differently: code keeps `"none"` because Bionic's own log shows it reaches the template as `off`; ticket premise disproved |
| T2.2 | agents.rs | Fixed 64k cap overflows 131k pool | Fixed: `cap_for(n)` 1=64k, 2=44k, 3=29k, 4=22k, test asserts no overflow (M) |
| T2.3 | bionic_panel.js | Draft-restore race | Reworked as a draft chip ("never lost"); not live-tested (U) |
| T2.4 | agents.rs | lms started with Bionic closed | Fixed: checks Bionic.exe / LM Studio.exe first (M) |
| T2.5 | agents.rs | Bad tool JSON runs with `{}` | Fixed: returns "invalid JSON arguments" (M) |
| T2.6 | agents.rs | Non-atomic live.js | Fixed: write then rename (M) |
| T2.7 | bionic_panel.js | Selection wiped, thinking collapses | Fixed in part: `.kit-thinkfull` excluded from collapse; selection guard present (M) |
| T3.1 | images.js / app.js | Session switch reloads iframe | Fixed: live page only changes its hash (M) |
| T3.2 | app.js | Wan 4n+1 frames for LTX | Fixed: per-recipe `frame_step` rules (Wan 4, LTX 8, MiniMax 17n+5) (M) |
| T3.3 | images.js | Rename opens overlay over chat | Fixed: action runs in hidden iframe (M) |
| T3.4 | app.js | Duplicate session on rename | Fixed: `creating` guard (M) |
| T3.5 | app.js, mods | Four UI edge cases | Three confirmed fixed; react-window gap unchecked (U) |
| T4.1-T4.3 | Opti-Loader reload.rs | sd-server skip, epoch re-check, stderr kept | Fixed in commit `f2a8e6d` (M) |
- Open from this list: nothing known; live verification of T2.3 and T3.5 is the only gap.

### Gemini's tickets from Claude
| Id | Pri | Title | Status (M, 2026-12-12) |
|---|---|---|---|
| G1 | HIGH | Docs know the Images section | Done: `bionic.md` "Images section" (line 365), `models.md` (349), README row |
| G2 | HIGH | Skill for images/video | Done: `skills\images` (39 lines) |
| G3 | MED | INDEX.md misses file 13 | Done: INDEX mentions `13-sounding-human` |
| G4 | MED | humanizer skill | Done: `skills\humanizer` (48 lines) |
| G5 | MED | Offline library docs | Done: README lists new libraries and the kiwix-serve command |
| G6 | LOW | /theme docs | Done: `bionic.md` "Backdrop Themes (/theme)" (379) |
| G7 | LOW | Prompt: Ping button, 64k helper cap | **Open:** prompt still says "64k max context" per helper and never mentions Ping |
| G8 | HIGH | sd.cpp speed options | Delivered: `image-gen\docs\speed-options.md` (18.7 KB) |
| G9 | HIGH | LTX-2.5 setup facts | Delivered: `image-gen\docs\ltx-2.5.md` (12.5 KB) |
| G10 | MED | offline-library skill | Done: `skills\offline-library` (64 lines) |
| G11 | LOW | Theme and Images guide | Partly: theme and Images sections exist; design-contest wording not checked (U) |
| G12 | HIGH | MiniMax H3 on sd.cpp | Delivered: `image-gen\docs\minimax-h3.md` (13.1 KB); two entries already in `models.json` |
| G13 | HIGH | Fewer steps for Wan 2.2 5B | Delivered: `image-gen\docs\wan22-fast.md` (7.8 KB) |
| G14 | MED | Gain/cost per option, benchmark matrix | Delivered inside `speed-options.md` ("Video Acceleration Details", benchmark matrix) |
| G15 | LOW | LTX two-stage | Delivered inside `ltx-2.5.md` section 4 |
- "Delivered" means the doc exists; Claude has not wired or benchmarked its options yet (see board).

## The hard rules (user's rules; every agent obeys)
1. Never run `lms` while Bionic is closed: it starts a headless Bionic that blocks the app from opening.
2. Never pass `--context-length` to `lms load`: it turns llama.cpp's fit off (0 GPU layers).
3. Never type into, clear or send in Bionic's chat box during tests: it may hold the user's draft.
4. Never print llama-server's `--api-key`, tokens, or open any `credentials` folder.
5. No heavy GPU or CPU work while the user games or works (benchmarks, model loads, image/video jobs, big builds): ask first.
6. Do not accept Hugging Face terms and do not log in anywhere; the user does gated downloads.
7. Report measured numbers only; tag every number (M)/(C)/(E)/(U).
8. Do not change live configs (`model.yaml`, system prompts, Bionic settings, `ng-mcp.json`) unless the user asked in the current message. "Any questions?" means review and ask, not apply.
9. Close Bionic before editing its files; back up first.

## Still to do (board, 2026-12-12; owner Claude unless noted)
| Item | State | Blocked on |
|---|---|---|
| MiniMax H3 (Flash) test clip with sound; confirm ffmpeg is found | Models, VAEs and Flash GGUF are on disk and in `models.json` (M) | GPU free and user not gaming; user OK |
| Add LTX to `models.json` | Q3_K_M (12.9 GB) is on disk; Q4_K_M re-downloading in parts after the first copy failed its hash (`.bad` + `.p0-.p7` files, M); gated VAEs `ltx-2.5-video-vae-conv-bf16.safetensors` and `ltx-2.5-audio-vae-bf16.safetensors` absent from `image-gen\models\vae\` (M). Paste-ready entries: `ltx-2.5.md` section 2 | Q4 finishing; user places the VAEs |
| GPU speed benchmark (Wan/LTX/MiniMax) | Matrix in `speed-options.md`: at most 8 runs per model, 480p 2 s clips, about 20-30 min GPU (E) | User OK, not gaming |
| "Claude Teaches" skill | Not started: no `skills\claude-teaches\` and no `LESSONS.md` (M). Plan: feedback-to-lessons loop; Claude reviews Qwen's work from `apps\bionic\projects\*`, keeps lessons with counts in `LESSONS.md`; skill text is Gemini's | Design; user OK |
| Apply Qwen "surrounding" levers one at a time, bench each | None applied. Model-load flags stay untouched. Ranked: (1) fewer generated tokens (reasoning Off/Low on routine steps, batch tool calls) with Gemini; (2) cut per-command reviews with a static allowlist; (3) fix 217 of 394 cold-start requests; (4) shrink the 10-12k-token prefix; (5) `--cache-ram` 16-24 GiB; (6) slot save/restore in Opti-Loader. Source: scratchpad `qwen-speed\research-harness.md`, `parse-logs.js` | Each needs a bench and user OK before any live change |
| G7 prompt update (Gemini) | Open | Gemini; user approval for live prompt |
| Sync prompt copies, `skills-list.js`, docs listed under Traps | Open | Gemini (text), Claude (`skills-list.js`) |
| Aurora theme live check | Built, unverified; 7 items to check after Ctrl+R in Bionic | User opens Bionic |

## Traps
- **Stale ticket text** (M): `TICKETS-for-Gemini.md:3` still says Claude's tickets are "being fixed now" (they are fixed); `TICKETS-for-Claude.md:8` says `_index.js` lists 3 mods (it lists 8); `HANDOFF-for-Gemini.md:30` says the template fix is "not yet verified live" (now verified, superseded by the GGUF patch); `HANDOFF-for-Gemini.md:36` calls `images.js` and `theme-*.js` "in progress"; `HANDOFF-for-Gemini.md:59-62` lists the 64k-cap overflow and "LTX folders hold only text encoders" as open (cap fixed; LTX transformer files exist).
- A ticket's premise can be wrong (T2.1). Check the source or the server log before applying a ticket.
- Ticket files are edited only by their sender; the receiver reports status back in its own reply or card.
- `.gemini` and `.claude` may hold sign-in files (not checked, on purpose). Browse names only; never open anything credential, oauth or token-like.

## How to change it safely
- Add a ticket to the owner's file with file:line, root cause, desired behavior, test; mark status in the ticket when done (the files have no status column today, so add one).
- For anything touching live Bionic config: user's yes in the current message, Bionic closed, backup, then verify after the next model load.
- Update this card's tables when a ticket closes; set "Last verified".

## See also
- `atlas/skills-and-prompts.md`, `atlas/opti-loader-and-pc.md`
- `C:\Users\Huntress\.lmstudio\apps\bionic\data\local-ai\bionic.md` (Safety rules, Known traps), `C:\Users\Huntress\.lmstudio\image-gen\README.md`
- `C:\Users\Huntress\AppData\Local\Temp\claude\s\156078826145\scratchpad\qwen-speed\CONTEXT.md` (session handoff), `research-harness.md`, `research-memory.md`
