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

## 00:24 KV DECIDED: nvfp4 (user: "keep 4kv")
- Hard recall identical: int8 30/30 @128k, 27/30 (3 decoys) @257k; nvfp4 30/30, 27/30 (3 decoys). Passed the rule.
- Gate hard-coded --kv int8 (pack agent found it) -> panel agent adding KIT_BASALT_KV (default nvfp4), KIT_BASALT_PLEIO, preset-flags.txt override.
- Laptop pack done: laptop-pack\Bionic-Laptop-Pack-2026-12-19.zip (94.8 MB, 160 files, scan 0 hits). Re-run make-laptop-pack.ps1 after the next deploy.
- Duplicate "Medium" in Reasoning menu for Optimal-B: Sonnet agent investigating.

## 00:27 PLAN: uncensored Mistral 5 Nano (Xylolabs IQ3_XXS) test, applying today's findings
Run only when Basalt is idle (gate stopped). Harness: mbench\bench2.py (llama-server, fixed seeds, median of 3 starts).
1. Baseline = current Optimal flags (cuda 2.87.1, -np 3 --kv-unified -c 65536 -ub 2048 -t 10 --moe-cache-mib 6144 q8 KV, file-backed). A/B vs Concise Q3_K, same seeds.
2. Engine 2.89.0 (cuda12/cuda13) on this file: does it load? if yes, MTP head (--spec-type draft-mtp, n 1-3) at 1 and 3 streams.
3. RAM-loaded (-lm none) now that the file is 40.6 GB: check free RAM first, report working set.
4. KV q8_0 vs q4_0 (Basalt showed 4-bit KV = 8-bit on recall): speed + HARD recall (30 secrets, 10 decoys) at 32k/64k, port basalt_recall run_hard to /completion.
5. Slots 1/3/4/6 concurrency curve (Basalt: more slots kept scaling); keep 3 unless >=10% combined gain at <=10% per-stream loss.
Ship rule: replaces Mistral 5 Nano Optimal if >= Concise speed (within noise) and hard recall within 1; else keep both.

## TOMORROW (user, 00:35): Muse Glimmer 1.5 (meta/muse-glimmer-1.5, 30B dense, Apache 2.0, 1M ctx, vision/tools/reasoning)
- Get an ABLITERATED version quantized to IQ3_XXS (~11.5 GB at ~3.06 bpw -> fully in 16 GB VRAM with KV room).
  Check HF first (abliterated + imatrix GGUFs likely within a day); else abliterate + quantize ourselves (BF16 ~60 GB download,
  llama.cpp imatrix + llama-quantize IQ3_XXS). Then bench as "Muse Glimmer Optimal" (single-chat coder; no Basalt support yet).
- Reasoning menu fix: external-api-models.json reasoningLevels [off,low,medium,xhigh] for Optimal-B (needs Bionic restart to show).
- Gate live: bin\kit-gate.exe --basalt (WMI), 20 slots nvfp4. bin\kit.exe = 00:15 build (panel deploy pending flexible-panel agent).

## 00:40 Flexible Agents panel DONE in source (cargo test 129 pass; flex sandbox 39/39, basalt 18/18; perf-sandbox 4 old failures)
- Live numbers from model or gate (/gate/status), chip grid for 19 helpers, neutral when nothing loaded, KIT_AGENTS_FIXED=1 = old.
- DEPLOY 2 (after the user's game test, Bionic closed): cargo build --release; rename bin\kit.exe aside; copy; kit --patch-bionic;
  restart kit --images (WMI) and kit-gate.exe -> use the same new exe for --basalt (stop gate only when phase=stopped);
  Bionic restart also picks up reasoningLevels fix. Then re-run laptop-pack\make-laptop-pack.ps1 and push Bionic-Mods.

## 00:45 DEPLOY 2 done
- bin\kit.exe = flexible panel + gate (nvfp4 default, refusal logging, wide FS exemption); --patch-bionic run. Old: bin\kit.exe.old-2026-12-19b.
- kit --images (41992) and kit --basalt (36744) started via WMI. Real gpu.js has "gate" block (19 helpers). bin\kit-gate.exe now unused.
- Mistral quant research: pick magnitudedev IQ3_XXS 41.0 GB (KLD 0.032, est 63/98 tok/s), fallback Xylolabs GSQ-RCO IQ3_XXS 40.6 GB (0.054);
  our download (Xylolabs imatrix IQ3_XXS uncensored) KLD 0.096. Model script scratchpad\model.py. Basalt can't fit any Nano pack (52+ GB).

## 01:07 HELPER FIX DEPLOYED
- Root cause: Bionic's OWN subagents (session_control.create_session, generalSubagent) use settings.json agent.rootModelSpecifier =
  local/qwen-4-optimal -> loaded the 28 GB llama Qwen beside Basalt. Fixed: rootModelSpecifier -> {"type":"externalApi","model":"Qwen 4 Optimal-B"}
  (backup settings.json.before-subagent-model-20261219-010637; revert: archive\helpers-basalt-fix-2026-12-19\apply-bionic-subagent-model.ps1 -Revert).
  visionSubagentModelSpecifier still local/qwen-4-optimal (image subagents would load llama; hard yield protects).
- kit rebuilt+deployed (old bin\kit.exe.old-2026-12-19c): kit agents pinned to gate when lead on it; gate hard-yield (new llama-server -> stop Basalt within 5 s);
  pre-start room check RAM 40000 / VRAM 14000 MiB. --patch-bionic NOT run (would risk app.js __kxSP/reviewer patches).
- Optimal-B prompt (sidecar external-api-system-prompts.json + app.js __kxSP) and Library mod applied 01:0x.
- Opti-Loader: basalt.exe in [ai] and [keep-gpu]; restarted (PID 44088).
