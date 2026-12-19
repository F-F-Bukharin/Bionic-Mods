# Engine and cache (how a request flows through llama-server)
Owner: Claude · Last verified: 2026-12-12 (Bionic closed; logs 2026-12-11 and 2026-12-12 counted, older logs 12-06/07/08 counted for comparison) · Sources: apps\bionic\server-logs\2026-12\*.log (counts and timing lines only), .internal\http-server-config.json, .internal\settings.json, backend-preferences-v2.json, scratchpad qwen-speed\{CONTEXT.md,research-harness.md,research-memory.md,parse-logs.js}, local-ai\{bionic,optimization}.md

TL;DR: Bionic starts `llama-server.exe` (CUDA 2.86.1) with 4 slots sharing ONE KV pool of 131,072 tokens; each request picks a slot, reuses a matching prefix, or spills old chats into a RAM prompt cache.
Time goes to generation (88%), not prefill (12%). The costly events are rare: two ~120k-token chats cannot live in the pool at once, so they ping-pong at ~75 s per re-read.
Logs hold full chat text: count and grep numbers only, never paste lines.

## Where
| Path | What |
|---|---|
| `C:\Users\Huntress\.lmstudio\extensions\backends\llama.cpp-win-x86_64-nvidia-cuda-avx2-2.86.1\llama-server.exe` | The engine. Other builds sit beside it (2.28.2, 2.70.0, cuda12/13, vulkan, avx2) but `backend-preferences-v2.json` selects this one |
| `...\apps\bionic\server-logs\YYYY-MM\YYYY-MM-DD.N.log` | One log per day (`.N` = file index). 2026-12: 06, 07, 08, 10 (220 B), 11, 12 (+ 12-05 7 KB). Newest 12-12.1.log = 299 KB, last line 01:21:25 |
| `...\apps\bionic\.internal\server-logs-state.json` | Which log file Bionic last wrote and its size |
| `...\apps\bionic\.internal\http-server-config.json` | Local API server settings (port 1235) |
| `...\apps\bionic\.internal\http-server.json` | host/pid/port record of a running server (pid 19908, port 50178 at last write; purpose (U)) |
| `...\apps\bionic\.internal\settings.json` | `localModels.*`, `agent.reviewerPreferenceEnabled` (true) |
| `...\apps\bionic\projects\<id>\.internal\ng-sessions.sqlite` | Per-session settings incl. `shellMode` (private text inside; never dump) |
| `C:\Users\Huntress\AppData\Local\Temp\claude\s\156078826145\scratchpad\qwen-speed\` | Last session's research and `parse-logs.js` (session scratchpad: may vanish) |

## How it works (one request)
1. Bionic's window and agents call the loaded model through LM Studio's runtime, which runs `llama-server.exe` on a random localhost port with an API key (12-12 log: `listening on http://127.0.0.1:50184`; the web UI is disabled). Do not call it directly; never print the key.
2. kit's helper agents and any outside tool use Bionic's OpenAI-style API on `127.0.0.1:1235` (`autoStartOnLaunch=false`, JIT model load on, `cors=false`, file logging `succinct`, `verbose=true`, `logSensitiveData=true`). Each helper takes one slot.
3. Slot choice: `selected slot by LCP similarity, f_sim_best = X (> 0.100 thold), f_keep = Y` when some slot already holds a similar prompt; otherwise `selected slot by LRU, n_tokens = N`. Only tokens after the shared prefix are re-read.
4. Unified KV (`kv_unified = 'true'`): the log prints `n_slots = 4, n_ctx_slot = 131072` but 131,072 is the WHOLE pool; slots draw cells from it. Per-token cost about 11 KB at q8_0 (M); a 122k-token chat state saved to RAM is about 1.6 GiB (M: 1,731,843,564 B for 122,046 tokens).
5. Prefill runs in ubatch 512 chunks; progress lines `prompt processing, n_tokens = ..., progress = ...` ramp from about 520 to 1,560 tok/s on a 120k prompt and sit at 1,700-1,900 tok/s mid-size (M, 12-12). Decode then streams; `print_timing` prints per reply `prompt eval time`, `eval time`, `total time`.
6. Qwen4 is hybrid: 3 of 4 layers are Gated DeltaNet (fixed-size recurrent state), so the engine keeps `--ctx-checkpoints 32` per slot to resume after a partial match (flag read live 2026-12-11).
7. When a slot is handed to another chat, its old content is stored in the host prompt cache (RAM, `--cache-ram`, default 8192 MiB (C); not among Bionic's flags). Making room logs `making room for prompt cache entry, removing oldest entry (size = N MiB)`.
8. A new chat landing on an empty slot first tries to load a cached prompt (`slot prompt_load`). If the pool lacks free cells: `state_read_meta: failed to find N available cells in kv cache` -> `failed to load prompt from cache` -> `retrying prompt restore after clearing idle slots`.
9. Reload or Bionic restart kills llama-server: slots and the RAM cache are gone (E, from how the server works). First requests re-read everything.
10. Slot save/restore API (`/slots/{id}?action=save|restore`) needs `--slot-save-path`, which Bionic does not pass; the "restore" messages in the log are the RAM prompt cache, not that API (E).

## Facts and numbers
Counts per log, from `grep -c` (M, 2026-12-12). "Old" = 12-06/07/08, "new" = 12-11/12-12.
| Log | `launch_slot_` (requests) | LCP picks | LRU picks | `failed to find ... cells` | "making room" evictions |
|---|---|---|---|---|---|
| 12-06 (old) | 276 | 183 | 93 | 3 (cells 14,845 / 20,708 / 30,421) | 8 prompt-cache lines |
| 12-07 (old) | 329 | 153 | 176 | 2 | 42 (avg 753 MiB, max 3,633) |
| 12-08 (old) | 238 | 104 | 134 | 0 | 9 prompt-cache lines |
| 12-11 (new, includes the benchmark loads 17:42-20:25) | 247 | 106 | 141 | 0 | 0 |
| 12-12 (new) | 147 | 71 | 76 | 1 (122,046 cells) | 7 (avg 1,378 MiB, 292-2,096) |
- "Forcing full prompt re-processing" (the SWA/hybrid cache bug in llama.cpp #24714/#22450): 0 hits in all five logs (M). That failure mode is NOT what is happening here.
- New logs, `parse-logs.js` re-run (M, 2026-12-12; matches last session): 394 requests; prefill 767 s (11.5%), generation 5,884 s (88.5%); 789,869 prompt tokens evaluated, 274,236 generated. 32 requests re-read >=4k tokens = 529 s = 8.0% of all model time.
- "217/394 started cold" is real but needs care (M): 217 = LRU picks; 211 of them landed on an empty slot (`n_tokens = 0`). Of those 217, 139 evaluated under 200 prompt tokens (cheap) and only 25 re-read >=4k tokens (367 s of the 522 s LRU prefill). 177 LCP picks cost 245 s; 86 of them kept <90% of the cache (43 s). 10 requests were full cache hits (<=1 token).
- Generation per request, log 12-12, requests with >=300 tokens (M): median 53.8 tok/s, p90 71.7, max 80.7 (mixed concurrency). All 394 requests: 43-50 tok/s average by depth.
- Post-reload event, 12-12 (M): model ready 00:47:53; first request re-read 121,815 tokens in 77.0 s. 00:49:41 slot 3 tried to load a 1.73 GB cached prompt (122,046 tokens): `failed to find 122046 available cells` (E: slot 0 held ~122k of the 131,072). After `retrying prompt restore after clearing idle slots`, slot 3 loaded fine (55 tokens evaluated) and slot 0's next request landed on an empty slot (`n_tokens = 0`) and re-read 122,651 tokens in 73.1 s; at 00:52:39 slot 1 re-read 123,820 in 70.7 s. Total 3 re-reads, 220.8 s. Last session's note said "4x"; the log shows 3 (U for a 4th).
- Reading of that event (E): two ~122k-token chats cannot coexist in a 131,072 pool, so each switch evicts the other and re-reads it. It is a pool-size effect, not a reload bug; reload only made the first re-read unavoidable.
- Shell Approval Reviewer (`shellMode: autoReview`, stored per session): one full Qwen inference per shell command, given the whole transcript, plus its own Compaction runs (10 last session). (M from last session's attribution; not re-measured, sessions are private.)
- System prompt about 2,780 tokens (model.yaml 11,119 chars); new chats start at 9k-14k tokens (tool schemas and wrapper make up the rest). `numParallelSessions = 4` but the user runs 5 agents: the 5th waits or evicts a slot. More slots cost single-stream speed (78 vs 86.5 tok/s with 5 slots, M 2026-12-11).
- `.internal\settings.json` also has `localModels.omlxPromptCacheMaxSizeGiB: "auto"`; that is another engine's cache, (U) unused with llama-server.

### Log lines worth grepping (counts and numbers only)
| Looking for | Pattern (PowerShell `Select-String` or `grep -c/-o`) |
|---|---|
| Slots at load | `n_slots = [0-9]*, n_ctx_slot = [0-9]*, kv_unified` |
| Load start / ready | `load_model: loading model`, `server_run_i: model loaded` |
| Requests | `launch_slot_: id` (count) |
| Slot pick | `selected slot by (LCP similarity\|LRU)` ; LRU line ends `n_tokens = N` |
| Speed and tokens | `prompt eval time = ... ms / N tokens` and `eval time = ... ms / N tokens` (lines have no chat text) |
| Pool full | `failed to find [0-9]* available cells` |
| Cache pressure | `removing oldest entry (size = [0-9.]* MiB)` |
| Restore failure | `failed to restore state with size`, `retrying prompt restore` |
| Context left in a slot | `stop processing: n_tokens = N` |
Timestamps `[YYYY-MM-DD HH:MM:SS]` appear only on the first line of each block; continuation lines carry just the engine timer.

## Traps
- **Logs contain private text.** Request/response JSON (benchmark and real chats) sits in the DEBUG output. Use `grep -c` or `grep -o` on numeric patterns; never `grep` a word like "cache" and print whole lines.
- **131,072 is shared.** One 60k lead chat plus three 50k helpers does not fit; two ~120k chats thrash (see event above). Keep helper tasks small, start a fresh chat for big agent jobs.
- **12-11's numbers mix benchmarks with real use** (many reloads at 17:42-20:25 with 1, 2, 4, 5 slots and 262,144 ctx). Compare per-day counts with that in mind.
- **Reload = cold.** After any model reload expect the biggest chat to re-read from zero (about 75 s at 120k).
- **Prefill is not the bottleneck.** Optimizing prefill speed or ubatch again gains little (12% share); see levers.
- **Do not run `lms` while Bionic is closed** (hidden service). Do not load/unload/benchmark without asking; the user may be gaming.
- `preserve_thinking` is already on by default in Qwen's template (log line, M); last session's lever "enable preserve_thinking" is mostly moot unless Bionic sends false (U).

## How to change it safely
Nothing below is applied. Each lever needs: user OK, Bionic closed for config edits, GPU idle, one change at a time, a before/after measurement (`parse-logs.js` for gen share, cold picks, big re-reads; plus a short and an 11k prompt), and a revert plan. Do NOT change model-load flags for the Qwen entry (tuned).
Ranked levers (E for expected gain; from `research-harness.md`, adjusted by this card's counts):
1. **Fewer generated tokens and turns** (88% of model time): effort Off/Low on routine tool steps, step budgets in the system prompt, a batch tool in kit (Anthropic data: -37% tokens). Owners: Gemini (prompt), Claude (kit).
2. **Cut per-call reviews**: static parser and read-only allowlist before the LLM review (ls, cat, rg, git status), cache verdicts per normalized command, reviewer at effort Off with a tiny output cap. Owner: kit/Bionic.
3. **Stop the big-chat ping-pong**: keep each agent context well under 131,072/N (compact earlier), avoid two ~120k chats at once, or accept one big chat at a time. This targets the 25 big LRU re-reads (367 s) and the 220.8 s event. Raising slots to 5 would add churn and cost 8 tok/s single-stream (M).
4. **Shrink the 9-14k opening prefix**: per-chat MCP enablement (`hideFromAgentUnlessMentioned`), one-line tool descriptions, fewer built-in skills (about 6,600 tokens each chat, M).
5. **Size `--cache-ram`** (default 8 GiB holds about 4 entries of ~2 GB): only 7 evictions on 12-12 and 0 on 12-11, so low value now; env var name `LLAMA_ARG_CACHE_RAM` is (U) for this build.
6. **Slot save/restore across reloads** (`--slot-save-path` + `/slots` calls from Opti-Loader): rare event, needs flag support Bionic may not expose (U); lowest rank.
Skip: `--cache-reuse` (does not help append-only prompts, E); clearing old tool results mid-prompt (breaks the prefix).

## See also
- `atlas/models-and-loading.md` (load flags, template patch, models on disk)
- `atlas/kit-and-mcp.md` (helper agents use port 1235 and one slot each)
- Deep docs: `C:\Users\Huntress\.lmstudio\apps\bionic\data\local-ai\optimization.md` (slots section 8, benchmarking section 14), `bionic.md` (troubleshooting, flags list line 467)
- Research: `...\scratchpad\qwen-speed\research-harness.md`, `research-memory.md`, `CONTEXT.md` (session scratchpad paths above)
