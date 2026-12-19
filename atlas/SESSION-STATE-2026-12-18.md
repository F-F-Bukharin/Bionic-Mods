# Session state, 2026-12-18 ~23:45 (written before a context compaction; read this first)

## Running agents (Clawd Plus batch "Basalt in Bionic")
- Bench agent (Sonnet): Basalt tuning via the user's `basalt\basalt-tune.ps1` + `basalt\configs.txt`
  (next.flag advances; `current-config.txt`). STALLED after run14 (23:21): user must press Esc/Enter in the
  Basalt PowerShell window (QuickEdit pause). Remaining: run16-nodraft, run16-recheck, kv-fp8, base-recheck,
  kv-nvfp4, vram-reserve256, pool-workers12, spec4. Results: scratchpad `mbench\results.jsonl`, labels R-12-*.
- Opus "Fix: picker pins and add token counter": images.js picker bug (Mistral/Qwen Optimal rows hidden/overlapped),
  hide raw rows (Mistral Concise v2, Qwen4 GSQ, Nanbeige4.3 Abliterated, Spark X2.6 abl, GPT4chan 24B) via
  `image-gen\chat-models.js`, token counter in kit panel header (tok/s + tokens today).
- Opus "Build: Basalt on demand inside Bionic": kit `--basalt` gate on :8080 (JIT start Basalt on internal port,
  unload/restore Bionic LLMs, idle stop, game check, owns kit-use-basalt.txt). Autostart: describe only, user OK needed.
- Then: Fable "Review: whole Bionic setup with Basalt" -> fixes -> ONE deploy.

## Done today (source or live)
- Basalt v0.9.0 (MIT, jesdga95) + SC117 abliterated Qwen4-35B-A3B NVFP4 pack (34.4 GB, sha OK) in `basalt\`.
  Measured (realistic prompts, 256k ctx, int8 KV, DFlash 2): 1 stream 362 tok/s; 8 at once 685-747 combined
  (~99 each); 12 at once 624-872 (872 unseeded, likely lucky); 16 long 818. No drafter: 200 / 435 at 8.
  Pins ~48 GB RAM + 15.2 GB VRAM while running. vs llama.cpp Qwen 4 Optimal (2.89.0): ~88-94 / 158-171 at 4.
- Bionic External API entry "Basalt - Qwen4 35B-A3B abliterated" (CONSENT true, maxContextLength 229376) shows
  under Cloud; Local-tab patch READY: `...\renderer\main_window.js.basalt-local-patched` (apply with Bionic fully
  closed; undo in `archive\basalt-stock-2026-12-18\UNDO.txt`).
- kit deployed 22:46 (agents follow loaded model, branding, cards, Basalt hook). Since then source-only:
  MAX_HELPERS 15 + Basalt limits + panel Basalt line (archive\agents-basalt16-2026-12-18); `basalt-tune.next.ps1`
  (copy over basalt-tune.ps1 AFTER the benchmark; launchers own kit-use-basalt.txt).
- Engines: Qwen 4 Optimal -> cuda 2.89.0 (+14-17%); Mistral 5 Nano Optimal -> cuda 2.87.1 (2.89.0 hangs loading
  it); Spark -> cuda13 2.89.0 (tie); Nanbeige default. In `.internal\model-data.json`.
- Spark Optimal: 12 slots, 384k pool, q8 KV, no drafter (drafter only helps at 1-2 streams).
- GPT4chan Meme (hub entry, unpinned): 24B, 32k all-GPU, q8, ~39 tok/s, system prompt exactly
  "Act like 4chan, behave like whatever the mood fits". 8B deleted.
- Mistral MXFP4 official deleted (too slow, 58.6 GB). Unused models moved to `.lmstudio\models-archive\`
  (Gemma4 26B, TwIL 8B, Z-Image leftover).
- good-enough switched to server_lite.py (ng-mcp.json backup in archive); Opti-Loader rebuilt+redeployed 22:38
  (backup exe in archive). Opti-Loader closed a python driver as idle bloat once: protect rule not added (ask).
- Laptop (RTX 5070 Ti Laptop 12 GB, 32 GB RAM): pick raghualgt/Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-Basalt
  (27.9 GiB, needs `--ple-io direct`); downloading to `basalt\models\laptop\` (bg task), then test here with
  `--vram-reserve-mib ~4500` to mimic 12 GB. User considering Linux on the laptop.

## Pending user decisions
- User chose Xylolabs/NemoChonk-Nano-95B-A7B-Preview-Uncensored-GGUF IQ3_XXS (40.6 GB): downloading (bg) to
  `models\Xylolabs\...`. Next: bench vs Mistral Concise Q3_K (cuda 2.87.1, file-backed), then maybe an Optimal
  entry. (mudler APEX-I-Mini 39.5 GB abliterated was the alternative.) No SC117 Nano exists yet.
- Register kit --basalt autostart (Run key) once built.
- Add python.exe to Opti-Loader [protect]?

## Deploy checklist (one Bionic restart, after the Fable review)
1. User quits Bionic from the tray. 2. kit: rename bin\kit.exe aside, cargo build --release, copy, `kit.exe
--patch-bionic`, restart kit --images via WMI/conhost (Run key QwenKitImages). 3. Apply Local-tab patch.
4. Copy basalt-tune.next.ps1 over basalt-tune.ps1 (only if the tune run is finished). 5. Start Bionic; Ctrl+R.
6. Verify: picker shows 5 tuned entries + Basalt in Local, panel token counter, gpu.js fresh.
Then: atlas cards + CHANGELOG + super-army LEARNINGS + diary.

## User decision 23:50: "Qwen 4 Optimal-B"
- External API entry renamed to "Qwen 4 Optimal-B" (key in external-api-models.json; backup in archive\basalt-stock-2026-12-18).
- Wanted: Basalt models on the Local page (apply the Local-tab patch at deploy), HIDE the old "Qwen 4 Optimal" (llama.cpp)
  and put "Qwen 4 Optimal-B" in its picker slot (order: Mistral 5 Nano Optimal, Qwen 4 Optimal-B, Spark Optimal,
  Nanbeige Optimal, Gpt4chan Meme). Careful: "Qwen 4 Optimal" is a substring of "Qwen 4 Optimal-B": the picker
  hide/order matching needs exact or end-anchored names. Sent to the picker agent.

## 23:57 laptop pack download PAUSED (user: Mistral first)
- basalt\models\laptop\...IQ3_XXS-abliterated.basalt at 10.6 GB of 27.9 GiB. Resume: same curl with `-C -` (see task bv9xhw7xx command), then sha256sum vs SHA256SUMS.txt.
- Basalt queue resumed 23:42; watcher now basalt_watch3.py (re.search for runN); recall test basalt_recall.py runs configs recall-nvfp4 / recall-int8 (32k/128k/250k).

## 00:00 user: "laptop pack" = OUR mods
- Build a laptop install pack of everything made here (kit.exe + panel/branding/counter, Bionic's Mods picker, chat-models.js,
  hub Optimal entries, Basalt gate + start scripts tuned for 12 GB / 32 GB RAM / --ple-io direct, external-api entry), with an
  installer script + backups. Do it AFTER the desktop deploy is verified (sources still changing).
- User: "set drafter to 4 and be happy" -> testing run16 spec4 (nvfp4 + int8) at 12/16 agents now. Gate default will be --spec 4.
- Record: nvfp4-run16-nodraft long round, 16 agents = 1165 tok/s combined.

## 00:10 status
- Gate fixes (all 9 Fable findings) done in source, cargo test 124 pass. Gate default: 16 slots, Basalt default drafter (KIT_BASALT_SPEC empty).
- Final Basalt pick (user): 16 slots, nvfp4 KV (pending recall test), default drafter.
- GitHub: F-F-Bukharin/Bionic-Mods exists (only LICENSE). Cloned to Claude Whatever\Mods\Bionic-Mods. Fill it from the laptop pack file list
  (no model weights, no Basalt engine zip, no exes), then commit + push. User: private repos -> commit freely.
- Opti-Loader commit+push to main was blocked by the auto-mode classifier; awaiting user approval. Message in scratchpad\opti-commit.txt.

## 00:15 KV decision rule (user: "if it passes by enough keep 4bit")
- Hard recall (30 secrets, 10 decoys, 128k + 257k). KEEP nvfp4 if, at both depths, its score is within 1 of int8's (out of 30)
  and it takes at most 1 more decoy than int8. Otherwise switch gate/presets to --kv int8 (KIT_BASALT_ARGS / kv_fallback).
- Gate: 20 slots (kit source, tests 124 pass). 18 slots measured 946 @18.

## 00:18 DEPLOY 1 done (Bionic closed by user)
- Local-tab renderer patch applied (main_window.js sha 09e5be2b..., stock in archive\basalt-stock-2026-12-18\main_window.js.orig).
- kit rebuilt (gate fixes, 20 slots, meter, MAX_HELPERS 19) -> bin\kit.exe; old = bin\kit.exe.old-2026-12-19 + archive\kit.exe.before-deploy-2026-12-19; --patch-bionic run.
- kit --images restarted via WMI (PID 10856). kit --basalt NOT started yet: tuning queue still owns :8080. Start it (WMI conhost) after the queue says done.
- Picker: hyphen-blind matching (images.js), Optimal-B order fix. Backups archive\picker-fix3-2026-12-19.
- Gate final: 20 slots, nvfp4 pending HARD recall rule, default drafter.
