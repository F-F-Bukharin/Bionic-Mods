# Muse Glimmer 1.5 30B Uncensored — llama.cpp bench, 2026-12-19

Hardware: RTX 5080 16 GB, 61.7 GiB RAM, Windows. Engine: LM Studio llama.cpp 2.89.0 CUDA12 `llama-server`. All numbers MEASURED unless marked (est). Greedy (temp 0), seeds fixed, decode tok/s from server timings (no prefill); "combined" = total tokens / wall clock; medians of 3 reps. CPU = process CPU s per generated token (all threads). Base flags: `-ngl 99 -fa on --fit off --jinja -np 4 -kvu`. VRAM figures include ~0.5–1.0 GB used by Windows/other apps (before-load: 520–1050 MiB).

Scope note: the user ended the session early (GPU needed for game dev). The 6/8-agent (-np 8) test, the 524k recall, and a re-run of the D3 drift reference were NOT run. Godot was not running at any start (godot_running=false where logged, GPU util 4–5 %); the drift reference was never re-run, so drift is not quantified.

## IQ3_S — FILE CORRUPT, SKIPPED
File size is correct (12,524,102,336 B) but sha256 does not match the HF LFS oid:
- local  797f402df86854402d2c09778de3920f4339576823b8b53bd1ed9975d203e43a
- HF oid 941fd0ab6ac8eb3ba01f5be1a962608163010f981213f29bc9c7e9c0c834f388

The server loads it, but output is garbage (log: `unparsed peg-native output: ����`), giving HTTP 500 "model produced output that does not match the expected peg-native format" on every request (6/6 runs). Cause = corrupt download (the check ran after the run, but the garbage output already shows it). Not re-downloaded per instructions. All IQ3_S speed, drafter and recall tests are therefore missing. Delete and re-download it, then verify the sha256.

## 1. Fit (IQ3_XXS, all 53 layers on GPU, fa on, fit off, -np 4 -kvu)
| ctx | KV | drafter | loads | VRAM after load (MiB, total) |
|---|---|---|---|---|
| 131072 | q8_0 | – | yes | 12,768 |
| 131072 | q4_0 | – | yes | 12,325 |
| 131072 | q8_0 | dflash | yes | 14,828 (sw runs peak ~14.5–14.9 k) |
| 262144 | q4_0 | – | yes | 12,739 |
| 262144 | q8_0 | – | yes | 13,652 |
| 524288 | q4_0 | – | yes | 14,191 |
| 524288 | q8_0 | – | yes (tight, 565 MiB free) | 15,738 |
| 393216 | q8_0 | dflash n3 | loads, too tight | 15,883 (> 15.4 GB target) |
| 393216 | q4_0 | dflash n3 | yes | 15,266 after load, 15,409 peak across speed + 370k recall |

Load time 6–11 s. KV is cheap (only the 13 global layers hold full KV; window layers use 2048-token rings). Loading at 524288 only proves it allocates; recall at that depth was not tested (stopped by scope change).

## 2. Speed, IQ3_XXS no drafter, 131072 q8_0, -np 4 (two alternated starts A/B)
| conc | combined A | combined B | each A | each B | CPU s/tok A |
|---|---|---|---|---|---|
| 1 | 58.8 | 58.4 | 60.6 | 59.8 | 0.022 |
| 2 | 107.3 | 103.2 | 55.7 | 53.4 | 0.0131 |
| 3 | 143.6 | 139.6 | 49.8 | 48.5 | 0.0106 |
| 4 | 174.7 | 168.9 | 45.7 | 44.3 | 0.0087 |
VRAM 12.7–12.9 GB. (The "2 alternated starts" were XXS-A/XXS-B only, since IQ3_S is unusable.) CPU s/tok includes my 1 Hz monitoring thread, so absolute CPU is slightly high.

## 3. DFlash drafter sweep (IQ3_XXS, 131072 q8_0, -np 4, `--spec-type draft-dflash -md dflash-…Q4_0.gguf --spec-draft-ngl 99 --spec-draft-n-max N`), drafter block_size 16, default n_max 3
Combined tok/s (wall) / each decode tok/s / acceptance / CPU s per token:
| N | conc1 | conc2 | conc3 | conc4 |
|---|---|---|---|---|
| D3 (start 1) | 83.9 / 87.0 / .449 / .0166 | 126.0 / 66.3 / .498 / .0120 | 156.1 / 56.2 / .453 / .0099 | 200.7 / 55.7 / .471 / .0080 |
| D4 | 93.7 / 98.1 / .458 / .0154 | 127.3 / 69.7 / .436 / .0120 | 154.5 / 59.7 / .370 / .0096 | 198.5 / 57.7 / .385 / .0081 |
| D5 | 90.9 / 95.0 / .407 / .0155 | 128.6 / 69.4 / .367 / .0112 | 159.6 / 59.1 / .319 / .0095 | 190.0 / 58.7 / .319 / .0082 |
| D6 | 88.5 / 92.3 / .360 / .0164 | 134.4 / 75.4 / .330 / .0118 | 163.6 / 59.5 / .284 / .0095 | 184.3 / 54.4 / .266 / .0084 |
| D3 (start 2, noise ref) | 83.6 / 87.1 / .449 / .0170 | 125.5 / 66.5 / .493 / .0124 | 157.5 / 56.7 / .455 / .0096 | 196.1 / 56.5 / .467 / .0081 |
| D8 (earlier run) | 81.3 / 84.6 / .286 | 126.0 / 67.9 / .242 | 148.4 / 58.3 / .215 | 175.5 / 49.8 / .208 |

Noise D3 vs D3: ≤2 %. Findings: D4 is best at conc 1 (+12 % vs D3, 93.7 vs 83.9); D6 best at conc 2–3 by a few %, within ~3–4 % of noise-to-gain; at conc 4 D3 is best (≈200 vs 184–198). Acceptance falls with N; larger N wastes verification work at high concurrency. Drafter costs ~2.0 GB VRAM (12.8 → 14.8 GB at 131k q8). Speedup vs no drafter: conc1 +43–59 %, conc4 +12–15 %. The user picked D3 (best at conc 4, ≥200 combined; D4 is marginally better at 1–2 agents).

Greedy-output equality vs no drafter (3 prompts, 200 tokens): NOT bit-identical. D3 diverges at char 260/674/652 of ~900; D4/5/6 diverge at char 685/760/729; D8 identical on 1 of 3. Divergence appears mid-text (batched verification numerics at IQ3 precision), not a gross error; content stays coherent. (Same-session no-drafter vs drafter comparison, same KV.)

## 4. Recall (30 secrets, 10 superseded decoys, greedy, reasoning on, -n_predict 8000)
| config | depth (prompt tokens) | recall | decoys taken | prefill tok/s | gen tokens | decode tok/s at depth |
|---|---|---|---|---|---|---|
| XXS q8 131k no drafter | 29,781 | 30/30 | 0/10 | 2,036 | 1,954 | 49.5 |
| XXS q8 131k no drafter | 97,509 | 30/30 | 0/10 | 1,769 | 2,133 | 39.4 |
| XXS q4 384k + dflash D3 | 244,617 | 30/30 | 0/10 | 1,315 | 6,900 | 82.1 (with drafter) |
| XXS q4 384k + dflash D3 | 362,262 | 30/30 | 0/10 | 1,113 | 7,722 | 71.7 (with drafter) |
Decode at depth is slower than empty-context but the drafter more than pays for it. The q4_0 vs q8_0 slowdown flag at depth could NOT be assessed (no q8_0 run at 244k/362k fit with the drafter: q8_0 at 384k + drafter loads at 15.9 GB, over the 15.4 GB target, and the run was stopped). IQ3_S recall: not possible (corrupt file).

## 5. Final config: IQ3_XXS + dflash D3, 393216 ctx, q4_0 KV, -np 4 -kvu (start with 520 MiB used by others, GPU util 4 %, Godot not running)
| conc | combined tok/s (wall) | each decode tok/s | acceptance | CPU s/tok |
|---|---|---|---|---|
| 1 | 91.9 | 95.6 | .513 | .0160 |
| 2 | 128.0 | 69.8 | .521 | .0124 |
| 3 | 159.3 | 60.5 | .465 | .0099 |
| 4 | 188.7 | 53.9 | .443 | .0083 |
VRAM after load 15,266 MiB, peak 15,409 MiB total incl. other apps (~0.5 GB) → ours ≈14.9 GB. That is right at the ~15.4 GB ceiling; any other app with >0.9 GB VRAM would cause spill/OOM. Conc 4 is 189 vs 196–201 at 131k q8 (−4–6 %, includes noise and the lighter KV format).

## Recommendation
- Quant: IQ3_XXS (11.14 GB). IQ3_S unusable until re-downloaded and sha256-verified.
- Drafter: yes, dflash n-max 3 (+12–59 % vs none depending on agent count; costs ~2 GB VRAM and is not bit-identical to greedy without it).
- For max headroom at 1–2 agents use n-max 4. For long context at full 384k: q4_0 KV (above). For 131k with more VRAM headroom (~1.5 GB spare): q8_0 KV, ≈200 combined at conc 4.
- Exact flags (384k, tested):
  `llama-server -m Muse-Glimmer-1.5-30B-Uncensored-IQ3_XXS.gguf --jinja -ngl 99 -fa on --fit off -c 393216 -np 4 -kvu -ctk q4_0 -ctv q4_0 --spec-type draft-dflash -md dflash-Muse-Glimmer-1.5-30B-Q4_0.gguf --spec-draft-ngl 99 --spec-draft-n-max 3`
- Without the drafter, 524288 fits at q4_0 (14.2 GB) with room to spare; its recall is untested.

Raw data: C:\Users\Huntress\AppData\Local\Temp\claude\s\787220099962\scratchpad\glimmer\results.jsonl (script gb.py, logs log-*.txt).
