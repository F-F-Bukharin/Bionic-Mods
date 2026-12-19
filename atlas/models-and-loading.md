# Models and loading (hub entries, GGUFs, load config, chat template)
Owner: Claude · Last verified: 2026-12-12 (Bionic closed, no llama-server running) · Sources: hub\models\local\*\model.yaml + manifest.json, .internal\user-concrete-model-default-config\*, .internal\settings.json, model-index-cache.json, models\ folder sizes, server-logs\2026-12\ (12-11, 12-12), the GGUF template backup, apps\bionic\data\local-ai\{bionic,models,optimization}.md

TL;DR: Bionic shows two kinds of model: concrete GGUF files and "hub entries" (`local/qwen-4-optimal`, `local/nanbeige-optimal`) whose `model.yaml` `config:` is what loads. A hub entry does NOT inherit the GGUF's saved `.gguf.json` config.
The Qwen model is tuned: do not touch its load flags. The chat template that works lives inside the GGUF (byte patch), not in model.yaml.

## Where
| Path | What |
|---|---|
| `C:\Users\Huntress\.lmstudio\hub\models\local\qwen-4-optimal\model.yaml` | Qwen 4 Optimal definition: load flags, sampling, long system prompt, effort field. 27 KB. Backups beside it: `model.yaml.bak`, `model.yaml.bak-shell-fix` |
| `...\hub\models\local\qwen-4-optimal\manifest.json` | Owner/name, `baseModel` dependency key, `revision: 1` |
| `...\hub\models\local\nanbeige-optimal\{model.yaml,manifest.json}` | Nanbeige Optimal (pins one file: Q6_K_XL) |
| `...\models\SC117\Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF\` | Qwen shard 1 (14.47 GiB), shard 2 (10.73 GiB, n-gram table), `mmproj-BF16.gguf` (0.84 GiB) |
| `...\models\SC117\...\Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-00001-of-00002.gguf.chat-template.orig.bak` | Backup of the ORIGINAL chat-template bytes (JSON, 13,263 B). Not a whole-GGUF copy |
| `...\apps\bionic\.internal\user-concrete-model-default-config\<pub>\<repo>\<file>.gguf.json` | Saved per-file configs (what the app writes when you change settings on a concrete file) |
| `...\apps\bionic\.internal\user-concrete-model-default-config\local\qwen-4-optimal.json` | Saved app override for the HUB entry: only `autoFit=true` + a system prompt (see Traps) |
| `...\apps\bionic\.internal\model-index-cache.json` | Bionic's model index (use this, not `lms ls`) |
| `...\apps\bionic\.internal\settings.json` | Default model, vision subagent, global `autoFitMinContextLength` |
| `...\apps\bionic\.internal\backend-preferences-v2.json` | Engine pick: `llama.cpp-win-x86_64-nvidia-cuda-avx2` = 2.86.1 |

## How it works
1. Concrete model = a real GGUF; id is `publisher/repo/file.gguf`. Hub entry = `model.yaml` + `manifest.json`, id `owner/name`, no weights; `base:` points at a concrete model (Qwen: whole repo key; Nanbeige: one file key, lower case).
2. On load, Bionic turns the entry's `config.load.fields` (`llm.load.*`) into llama-server flags. `config.operation.fields` (`llm.prediction.*`) apply per reply, no reload.
3. `customFields` add controls in the UI and set Jinja variables for the chat template (`setJinjaVariable`).
4. `metadataOverrides` (vision, reasoning, context 1,048,576, tools) are display only.
5. Default model and vision subagent are both `local/qwen-4-optimal` (`.internal\settings.json` lines 5-12, `lastSelectedModelSpecifier` line 88). Same weights, mmproj already loaded, no second load.
6. Reasoning Effort field (Qwen only): UI label -> template value: High=`xhigh`, Medium=`high` (default), Low=`low`, Off=`off`. Maps to `reasoning_effort`. No `enableThinking` field on purpose. `"off"` must be quoted in YAML.
7. Nanbeige has two booleans instead: `enableThinking` (default true) and `preserveThinking` (default false). No effort levels.
8. Vision: mmproj-BF16 sits in the Qwen folder; the index shows it as the `visionAdapter` (0.84 GiB); every load logs "loaded multimodal model ... mmproj-BF16.gguf" (M, 2026-12-12 00:47:53). Nanbeige is text only.

## Facts and numbers
Qwen 4 Optimal load fields now in model.yaml `config.load` (file mtime 2026-12-12 01:22). Flag mapping from bionic.md:145-163; flags last read live 2026-12-11 (bionic.md:467). [volatile]
| Field (`llm.load.`) | llama-server flag | Qwen | Nanbeige |
|---|---|---|---|
| `contextLength` | ctx size | 131072 | 92160 |
| `autoFitMinContextLength` / `llama.autoFit` | `--fit-ctx` / `--fit on` | 131072 / true | not set / false |
| `llama.acceleration.offloadRatio` | GPU layers | not set | 1 (all) |
| `numParallelSessions` | `--parallel` | 4 | 1 |
| `useUnifiedKvCache` | `--kv-unified` | true | not set |
| `offloadKVCacheToGpu`, `llama.flashAttention` | `--kv-offload`, `--flash-attn on` | true, true | true, true |
| `llama.k/vCacheQuantizationType` | `--cache-type-k/-v` | q8_0 / q8_0 | q8_0 / q8_0 |
| `llama.tryMmap` | `--load-mode mmap` | true | true |
| `llama.evalBatchSize` / `physicalBatchSize` | `--batch-size` / `--ubatch-size` | 2048 / 512 | 2048 / 512 |
| `llama.cpuThreadPoolSize` | `--threads` | 10 | 6 |
| `speculativeDecoding.draftMtp` + 4 sidecar/simple flags | `--spec-type` | all false (MTP off) | not set |
- Confirmed in the 2026-12-12 log (M): `n_slots = 4, n_ctx_slot = 131072, kv_unified = 'true'`, `n_threads = 10`, load start->ready 10 s (00:47:43 -> 00:47:53, warm). Warm loads on 12-11 took 10-20 s. docs say ~25 s warm, ~2.5 min cold (older quant).
- Log also shows tensors `blk.40.*` (the MTP/nextn block) "unused -- ignoring" at each load (M): MTP weights are skipped while MTP is off.
- Nanbeige Optimal load at 2026-12-11 20:14 logged `n_slots = 1, n_ctx_slot = 92160` (M).
- Qwen operation fields: temperature 1, top-k 20, top-p 0.95, min-p 0.01, repeat penalty 1, presence 0, reasoning budget 32768. Nanbeige: temperature 0.6, top-k 20, top-p 0.95, min-p 0, budget 32768, short system prompt.
- Qwen system prompt in model.yaml = 11,119 chars (about 2,780 tokens, M from last session). New chats open at 9k-14k prompt tokens (18 requests, median 11,174; M, logs 12-11/12-12).
- Models on disk (folder sizes, GiB; index cache lists 27 entries, 0 conflicts/bad/errors; M 2026-12-12): Qwen4 SC117 26.04 (incl. mmproj) · TwIL-8B 18.67 (3 files) · LTX-2.5 gemma encoder 13.12 · GPT4chan-24B 11.88 · MiniMax-H3 10.60 · Ming 9.28 · Qwen-Image encoder 8.06 · FLUX pup 6.97 · Nanbeige (Q6_K_XL + Q4_K_M) 5.93 · `image-gen\Wan2.2` 5.03 · GPT4chan-8B 4.58 · `image-gen\Qwen-Image-2.1-Turbo` 3.91 · `image-gen\Z-Image-Turbo` 3.60 · MOSS 3.45 · Z-Image encoder 3.08 · Qwen3-ASR 2.61 · Qwen3-TTS 1.14 · Parakeet 0.66 · Kokoro 0.33. About 139 GiB by folder; hard links counted twice (E). Details per model: `local-ai\models.md`.
- Speeds (M, 2026-12-11, optimization.md:229-241): Qwen 80-86.5 tok/s alone, 145 combined at 3, 165 at 4, 151 at 5 (one waits). 11k-token first token about 6.5 s. Real use, log 12-12 (M): median 53.8 tok/s per request (>=300 generated tokens, mixed concurrency), p90 71.7, max 80.7. Prefill 1.2k-1.9k tok/s.
- Nanbeige (M, 2026-12-11): 97-99 tok/s short, 67.5 at 11k, 158 combined with 2 slots.
- Global setting `localModels.autoFitMinContextLength = 262144` (`.internal\settings.json:64`); `modelLoadingGuardrails.mode = off` (lines 65-69): Bionic will not warn before a load that does not fit.
- User env var `LLAMA_ARG_FIT_TARGET=512` is set (M, read 2026-12-12). Default would be 1024 (C).

### Chat-template story (Qwen)
1. The GGUF's embedded template (11,670 bytes at file offset 10,935,734 of shard 1; 228 lines) originally raised an error for `enable_thinking=true` + `reasoning_effort=off` (line 106) and for `enable_thinking=false` + effort not off (line 111).
2. Bionic's Shell Approval Reviewer sends `enable_thinking=true` with effort off -> HTTP 500 on every review (M, last session).
3. Fix: a same-length byte patch inside the GGUF turns those two `raise_exception` lines into `{#- ... -#}` comments. Fixed by Gemini (GGUF byte patch), verified by Claude 2026-12-12: reviewer HTTP 500 gone.
4. Re-verified now (M, 2026-12-12): the live 11,670 template bytes hash to the recorded patched SHA-256 (`6714d4c3...`, original `fa5c7fb0...`); lines 106 and 111 are comments. GGUF mtime 2026-12-12 00:03; first reload with the patch was 00:47:43.
5. The backup JSON holds `template_start_offset`, `original_template_utf8`, both hashes and the two patches (offsets 10,941,500 and 10,941,805, lengths 114 and 136). It is the way back.
6. model.yaml still has an `llm.prediction.promptTemplate` override (line 79, a full Jinja copy without those two checks). It is INERT: Bionic does not pass it to llama-server (M, 2026-12-11: after the 23:46 reload with the corrected template in model.yaml, llama-server still used the GGUF's embedded template, conflict checks and all). Safe to remove later; it changes nothing.
7. The template still rejects unknown effort values (only `xhigh`, `high`, `low`, `off`) and defaults `preserve_thinking` to true (log line "chat template supports preserving reasoning, it is enabled by default", M).

## Traps
- **Hub entry != GGUF config (CRITICAL).** Until 2026-12-11 the Qwen entry had no `config:`, loaded on Bionic defaults (262,144 ctx, F16 KV) and ran 56 tok/s instead of 86.5 (M). A default-config load is visible in the 12-11 log: 19:04:51 `n_slots = 4, n_ctx_slot = 262144` (M). Editing the `.gguf.json` does nothing for the entry.
- **Today the load fields agree** (concrete `.gguf.json` mtime 2026-12-11 20:07 = 4 slots, ubatch 512, same as model.yaml). Still drifting: the system prompt has THREE copies: model.yaml (11,119 chars), `local\qwen-4-optimal.json` (10,918 chars, saved 12-11 22:06) and the concrete `.gguf.json` (short 6-line "be direct and concise"). Which one wins at runtime is (U).
- **Do not edit model.yaml's `promptTemplate` to change the template.** It does nothing. To change Qwen's template: patch the GGUF with Qwen unloaded and keep a backup. A re-download or replaced shard 1 brings the conflict back (E).
- **Never `lms load --context-length` / `-c`**: it skips auto-fit and loads mostly on CPU, 13 tok/s (M). Never run any `lms` while Bionic is closed: it starts a hidden `--run-as-service` Bionic (bionic.md Trap 1).
- **`LLAMA_ARG_FIT_TARGET=512`**: 256 over-committed VRAM and the first prompt hung 5+ min (M). Bionic restart needed after changing it.
- **Global `autoFitMinContextLength = 262144`**: any model without its own context setting gets it. Always set `contextLength` and `autoFitMinContextLength` in the entry.
- **Vision subagent must stay `local/qwen-4-optimal`.** Another model means a second load and VRAM overflow (E).
- **Loading Voxtral/Images unloads or squeezes Qwen**: 5.8 GB VRAM for voice (auto-load is off); Images unloads Qwen unless Share GPU is on.
- Orphan saved configs exist for deleted models (`DavidAU` gpt-oss, `UD-Q3_K_XL`, official `Nanbeige` Q6_K). Harmless; do not "restore" them.
- Index says `trainedForToolUse=false` for both Nanbeige entries although model.yaml says true (U which is right; test tool calls before trusting).

## How to change it safely
- Qwen load flags and sampling: DO NOT TOUCH (tuned 2026-12-11; user decision). Any change needs a bench and an OK from the user.
- Other edits to model.yaml: Bionic CLOSED (it overwrites live edits); copy to `model.yaml.bak-<reason>` first; YAML mistakes make the entry vanish from the picker; keep `manifest.json` base key equal to model.yaml `base.key`.
- After a Bionic restart and load, check live flags (bionic.md "First checks", step 2, hides the key) and the first log lines: `n_slots`, `n_ctx_slot`, `n_threads`.
- GGUF patching: Qwen unloaded, Bionic closed, backup first (the `.orig.bak` JSON shows the format), verify by hashing only the template bytes, not the 15 GB file.
- Never print the llama-server `--api-key`; never open `credentials\`.

## See also
- `atlas/engine-and-cache.md` (slots, KV pool, prompt cache, logs, levers)
- `atlas/kit-and-mcp.md`, `atlas/skills-and-prompts.md`
- Deep docs: `C:\Users\Huntress\.lmstudio\apps\bionic\data\local-ai\bionic.md` (hub rule line 94, effort fields line 180, traps line 415), `models.md` (per-model cards), `optimization.md` (tuning tables)
