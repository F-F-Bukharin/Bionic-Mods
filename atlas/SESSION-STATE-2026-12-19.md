# Session state — 2026-12-19 (handoff for tomorrow, read this first after compacting)

Older detail: `SESSION-STATE-2026-12-18.md` (same folder). This file supersedes it where they differ.

## Still running overnight (background agents, started ~01:00–01:35)
1. **Mistral bench (Sonnet)**: uncensored Mistral 5 Nano (Xylolabs IQ3_XXS, abliterated) tournament.
   Progress log: `C:\Users\Huntress\AppData\Local\Temp\claude\s\787220099962\scratchpad\mbench\mistral-progress.log`,
   numbers in `results.jsonl` (labels `M-`). Remaining when user left: screens (e) -ub 2048, (f) threads 8/12,
   (g) GPU-light (needs `--fit off`), (h) GPU-heavy, then FINAL combo: q4_0 KV + 128k + best threads + RAM-loaded (-lm none)
   + GPU expert cache, 3 starts conc 1–3, + hard recall (30 secrets/10 decoys) ~100k.
2. **MTP graft (Opus)**: graft magnitudedev's stock MTP head (`blk.40.nextn.*`, range-downloaded from
   HF magnitudedev/NemoChonk-Nano-95B-A7B-Preview-GGUF) onto the Xylolabs file → new file
   `models\Xylolabs\NemoChonk-Nano-95B-A7B-Preview-Uncensored-MTP-GGUF\...IQ3_XXS-MTP.gguf` (fallback donor: the local Concise
   Q3_K file, which has an MTP head). Tests only after the bench ends: engine cuda12 2.89.0, `--spec-type draft-mtp
   --spec-draft-n-max 1..3` vs none, conc 1/3, acceptance rate, greedy-equality check. Scripts: scratchpad\graft\.
→ Tomorrow: both agents were told (01:40) to write their full final reports to
  `atlas\MISTRAL-BENCH-2026-12-19.md` and `atlas\MISTRAL-MTP-GRAFT-2026-12-19.md` (read those first; fall back to the logs),
  then pick the new **Mistral 5 Nano Optimal** config.

## Mistral numbers so far (measured, tok/s; each = per agent, comb = combined)
| Config (uncensored IQ3_XXS unless noted) | 1 agent each | 3 agents comb |
|---|---|---|
| file-backed (mmap), Optimal flags | 38.1 | 45.6 |
| current Optimal (Concise Q3_K) file-backed, same run | 42.6 | 51.2 |
| **RAM-loaded (-lm none), 64k q8** (baseline) | **67.5** | **98.6** |
| 256k q8 | 65.0 | 92.6 |
| **256k q4_0 KV** | **66.3** | **95.7** |
| engine 2.89.0 cuda12 (loads now; 2.89 hung on Concise) | 66.3 | 99.9 |
| engine 2.89.0 cuda13 | 64.3 | 95.4 |
| moe-cache 4096 / 8192 | 65.1 / 66.7 | 93.3 / 89.1 (6144 stays) |
| MTP on this file | impossible: file has no MTP layers | |
- RAM-loaded leaves ~14–16 GB RAM free, CPU/token halves (0.11 vs 0.22 s): disk paging was the bottleneck.
- VRAM (15 GB): dense 4.4 + 4 pinned expert layers 2.6 + MoE cache 6.0 (in VRAM) + KV 0.27 (only 8 attention layers; rest SSM)
  + compute ~1.2 + other apps 1.3. `--fit on` refills VRAM; GPU-light needs `--fit off`. GPU util ~64% at 1 agent.
- User wants: 256k context (heavy preference), restrained concurrency 1–4.

## Basalt / Qwen 4 Optimal-B (DONE, deployed)
- Gate `kit --basalt` (bin\kit.exe, built 01:06) on :8080 → Basalt :8081. **20 slots, nvfp4 KV, default drafter**, 256k ctx.
  `basalt\preset-flags.txt`: `--ram-reserve-mib 12288 --vram-reserve-mib 1536` (bigger safety margins).
- Measured: 20 slots 1,112 tok/s short @20, **1,163 long @20**; nvfp4 = int8 on hard recall (30/30 @128k, 27/30 @257k both).
- Helper fix: Bionic's own subagents used `settings.json agent.rootModelSpecifier = local/qwen-4-optimal` and loaded the 28 GB
  llama Qwen beside Basalt (PC froze twice). Now rootModelSpecifier = externalApi "Qwen 4 Optimal-B" (revert:
  archive\helpers-basalt-fix-2026-12-19\apply-bionic-subagent-model.ps1 -Revert). visionSubagentModelSpecifier still local.
  Gate: hard-yield (new llama-server → stop Basalt ≤5 s), room check (RAM 40000 / VRAM 14000 MiB free), refusals logged.
- **NOT YET TESTED LIVE: "use all 19" helpers on Optimal-B** (user wanted to test after the bench). Do it first tomorrow
  when the GPU is free; watch with mbench\live_game.py (gate phase + Basalt tok/s).
- Optimal-B system prompt = user's paste exactly (sidecar `apps\bionic\external-api-system-prompts.json` + 2-edit app.js patch
  `__kxSP`); Library mod `Bionic's Mods\library-external.js`. Undo: archive\optimal-b-prompt-2026-12-19\undo.ps1.
- Qwen 4 Optimal model.yaml prompt = user's paste exactly (bash line removed after the reviewer fix).
  Canonical: atlas\prompts\qwen-4-optimal-system-prompt.md. NEVER edit prompts without the user's OK (memory note).
- Reviewer fix applied (Shell Approval Reviewer knows Git Bash vs PowerShell; flags only real defects):
  archive\auto-reviewer-fix-2026-12-19\apply-reviewer-fix.ps1 (-Undo). Source also in kit/src/bionic.rs.
- Reasoning menu: Optimal-B reasoningLevels [off,low,medium,xhigh] → Off/Low/Medium/High (no duplicate).
- Opti-Loader: basalt.exe in [ai] + [keep-gpu] (high priority, dGPU); restarted.
- Panel: flexible (live slots/ctx/brand, 19-helper chip grid), token counter. kit `--patch-bionic` NOT re-run after
  01:06 build (it might undo app.js patches; re-run apply scripts if it does).

## Repos
- F-F-Bukharin/Bionic-Mods (private): last push 86c7d46 (helper fix). Clone: Claude Whatever\Mods\Bionic-Mods.
  Refresh: `laptop-pack\make-laptop-pack.ps1 -NoZip`, copy stage → repo (no exes/zip), add fixes\, scan, commit, push.
- F-F-Bukharin/Opti-Offloader: 99c8ee9 pushed. config.txt now has basalt.exe (uncommitted in repo copy too — commit it).
- User rule: private repos → commit + push freely (memory note).

## Tomorrow's queue
1. Read bench + graft reports; set Mistral 5 Nano Optimal (likely: uncensored file, RAM-loaded, 256k q4_0, engine per
   results, MTP if the graft works). Hub yaml edits need Bionic closed; concrete config too; keep sampling/penalties.
2. Live test of 19 helpers on Optimal-B.
3. Muse Glimmer 1.5 (Meta 30B dense): abliterated IQ3_XXS (~11.5 GB, fits 16 GB VRAM); check HF first, else abliterate+quant.
4. Commit Opti-Loader config.txt (basalt.exe); push Bionic-Mods after the Mistral change; rebuild laptop zip.
5. Wrap-up owed: super-army LEARNINGS, agent diary entry, atlas CHANGELOG.

## 01:40 STOPPED for PC shutdown (user)
- Mistral bench STOPPED after screen (g) base-util: 65.2 / 92.1, GPU util 78.5% @1, 68.9% @3. Done: base, a, b, c(2.89 x2), MTP(unsupported),
  d (4096/8192), e (ub2048: 64.2/96.0, GPU ~80%), f (t8 65.2/92.4, t12 67.1/95.7). NOT done: t16, GPU-light (--fit off moe 0/2048),
  GPU-heavy, FINAL combo (q4_0 + 128k + t10/12 + RAM-loaded + moe 6144), hard recall. No MISTRAL-BENCH report file was written.
- MTP graft STOPPED early: scripts + partial data in scratchpad\graft\{scripts,data} (last change 01:37); no output GGUF was written.
  Re-run tomorrow (consider the local Concise Q3_K head as donor if magnitudedev range download is a problem).
- All bench/graft processes killed; no llama-server left.

## 17:50 state (evening) — read RESULTS-2026-12-19.md for numbers
- Models: Qwen 4 Optimal-B (Basalt, gate :8080, now 5 slots = lead + 4, --ram-reserve-mib 3072 --vram-reserve-mib 700); Mistral 5 Nano Optimal (llama.cpp uncensored IQ3_XXS, 3 slots, 256k, q8 KV, -cmoe); Muse Glimmer Optimal (AtomicChat uncensored IQ3_XXS, 384k, q4 KV, dflash drafter 3). Deleted: Qwen llama GGUF, GPT4chan, Concise, MTP grafts, Basalt Mistral pack (settings in saved-model-settings\).
- Swarm (platformer, 4 helpers): stable, median ~306 tok/s combined at 4+ running, peaks 576-646. 9 helpers ran out of RAM; VRAM reserve 300 crashed Basalt.
- kit 17:45 build (Fable, 159 tests): root/PROJECT ROOT, agents_wait <=55 s, task queue (48/run), agents_answer, agents_continue, lead run jobs, push "[kit]" auto-post (panel toggle), tasks_file. Plus pool brake 450k, helper budget 400k, drive-scan guard, crash retry, gate RAM check 36 GB. NOT yet tested live.
- New mod: Bionic's Mods\basalt-instances.js (Eject on Loaded Instances via images :7860 /kit/basalt-stop).
- Open: Bionic chat renderer grew to 11 GB during swarms (check if kit panel leaks); Qwen-B has no vision (try Basalt --vision dynamic); Bionic skill docs still say 131k pool (Gemini's area).
