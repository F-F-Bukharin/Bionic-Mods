# Mistral 5 Nano (NemoChonk-Nano-95B-A7B Uncensored IQ3_XXS): GPU benchmarks, 2026-12-19

Machine: RTX 5080 16 GB, 61.7 GiB RAM (about 45 GiB free during the runs), 24 threads. Engine: LM Studio llama.cpp 2.89.0 cuda12 unless noted. Model: Xylolabs ...Uncensored-IQ3_XXS.gguf (40.6 GB).
Sampling in every run: temp 1, top_k 0, min_p 0.005, repeat 1.02, presence 0.05. 200 tokens out per request (400 in the earliest sets).
Labels: **M** = measured in this session. **E** = estimate or inference, not measured. Noise floor: about ±3% at conc1, ±6% at conc3.

## Two kinds of "combined" number
- **comb (wall)** is total generated tokens divided by wall-clock time of the whole batch, including prompt prefill. Every combined number in this report is on this basis unless marked "decode-sum".
- **decode-sum** is per-agent decode tok/s times the number of agents. It is higher. The MTP harness (mtp_bench.py) reported its "combined" as tokens over wall time, which is the wall basis. The older fit-on summary lines in mistral-progress.log are wall basis too. The "98.6 / 99.9" figures from last night are **wall** numbers and are comparable to everything here.
- Per-agent = median per-slot decode tok/s.

## Headline
**Use `--fit off -ngl 99 -cmoe` with a 6144 MiB expert cache.** It matches `--fit on` speed within noise (D1 below) but uses about 7x less CPU, 1.3 GB less VRAM, and leaves the VRAM figure predictable. MTP is not worth it (user decision: off).

## Recommended: "Mistral 5 Nano Optimal" (3 slots, MTP off)
Engine `llama.cpp-win-x86_64-nvidia-cuda12-avx2-2.89.0`, model `Xylolabs\NemoChonk-Nano-95B-A7B-Preview-Uncensored-GGUF\NemoChonk-Nano-95B-A7B-Preview-Uncensored-IQ3_XXS.gguf`:

```
llama-server -m <IQ3_XXS.gguf> -lm none -np 3 --kv-unified -c 262144 -b 2048 -ub 512 -t 10 ^
  --moe-cache-mib 6144 -ctk q4_0 -ctv q4_0 -fa on --fit off -ngl 99 -cmoe
```
(-lm none = RAM-loaded; add `--host 127.0.0.1 --port N`.) VRAM about 14.2 GB, free RAM after load 9-12 GiB, CPU about 0.012-0.016 s/tok.
Threads: -t 4, 8, 10 and 12 give the same speed in this config (C below), so -t 6 would be as good and cheaper. E: untested at -t 6.

## A. MTP (speculative decoding)
| File | Engine | N | Result |
|---|---|---|---|
| Original IQ3_XXS (no MTP layers) | 2.89 cuda12 | 1,2,3 | M: cannot load, "model doesn't contain MTP layers" |
| Graft with magnitudedev head (IQ3_XXS-MTP) | cuda12-289, cuda13-289, cuda 2.87.1 | 1,2,3 | M: load fails in about 1 s: `failed to find a compatible buffer type for tensor blk.40.attn_norm.weight`. Tried with fit on, with `--fit off -ngl 99 -cmoe` (RAM-loaded and mmap), and with `--fit off -ngl 0`. Same error every time. Cause: the head is BF16 norms (type 30), type-43 weights and type-24 `.scale` tensors (mxfp8 operand recipe). The engine cannot place them. Original tensors are byte-identical. |
| Same graft, N=0 (mmap) | cuda12-289 | 0 | M: loads; conc1 44.9 per agent, conc3 61.4 comb (mmap, so slower than RAM-loaded) |
| Graft with Concise v2 head (MTPc), RAM-loaded, 256k q4_0, -cmoe fit off | cuda12-289 | 0/1/2/3 | table below |

MTPc, 1 start per N, conc1-4 (np4). per agent / comb (wall):
| N | conc1 | conc2 comb | conc3 comb | conc4 comb | accept (mean len) | CPU s/tok | VRAM MiB | free RAM after load / min GiB |
|---|---|---|---|---|---|---|---|---|
| 0 | 59.0 / 53.4 | 83.9 | 110.9 | 124.0 | n/a | 0.012 | 14216 | 11.2 / 8.5 |
| 1 | 77.7 / 67.8 | 82.5 | 99.6 | 103.1 | 0.83 (1.83) | 0.099 | 15530 | 9.7 / 6.3 |
| 2 | 82.7 / 71.9 | 83.0 | 77.2 | 81.0 | 0.72 (2.43) | 0.114 | 15545 | 9.4 / 5.9 |
| 3 | 71.9 / 63.0 | 87.5 | 76.6 | 91.7 | 0.56 (2.72) | 0.113 | 15549 | 11.4 / 7.4 |

**Verdict: MTP works with the plain-quant head, but it only pays at one agent.** N=1 gives +32% per agent at conc1 (M, single start), N=2 gives +40%. At conc2 it is neutral. At conc3-4 N=1 loses 10-17% and N=2 loses 30% or more. CPU rises about 8x and VRAM about 1.3 GB. Greedy outputs are coherent but differ from N=0 after 130-330 characters (batch-numerics drift). MTP off was chosen. The MTPc file has been deleted.
The mxfp8 magnitude head is "not usable with this build". Fixing it would need re-quantizing the head to F32 norms and Q8_0 weights.

## B. Low-RAM / GPU-light screens (original IQ3_XXS, np3, 64k ctx, q8 KV, RAM-loaded, 3 reps)
Free RAM before load about 45 GiB. RAM-loaded mode turned out to need only about 29 GiB of host RAM, because the rest of the model sits in VRAM. It was never close to the 5 GiB floor (lowest seen: 7.6 GiB).

`--fit on` always refills VRAM (it adds static expert layers when the cache shrinks), so it cannot free VRAM. Rows 1-2 show the speed cost of a small cache with fit on. Rows 3-8 use `--fit off -ngl 99 -cmoe` (all experts in RAM, GPU expert cache of the given size), which does free VRAM.

| Config | conc1 per agent | conc2 comb | conc3 comb | VRAM MiB | free RAM after load GiB | CPU s/tok |
|---|---|---|---|---|---|---|
| fit on, cache 2048 | 59.6 | 73.1 | 82.4 | 15564 | 16.4 | 0.128 |
| fit on, cache 0 | 35.9 | 42.7 | 47.2 | 15298 | 18.3 | 0.234 |
| fit off -cmoe, cache 0 | 36.1 | 41.4 | 47.4 | 7069 | 10.5 | 0.232 |
| fit off -cmoe, cache 2048 | 57.8 | 67.3 | 74.6 | 9117 | 10.5 | 0.022 |
| fit off -cmoe, cache 4096 | 57.0 | 69.1 | 76.1 | 11276 | 11.4 | 0.020 |
| fit off -cmoe, cache 6144 | 68.7 | 85.7 | 103.7 | 13211 | 10.4 | 0.015 |
| fit off -cmoe, cache 7168 | 62.5 | 78.8 | 93.7 | 14346 | 11.5 | 0.017 |
| fit off -cmoe, cache 8192 | 63.7 | 82.0 | 97.5 | 15370 | 11.8 | 0.016 |
| (reference) fit on, cache 6144, cuda12-289, night run | 66.3 | n/a | 99.9 | 14922 | 15.9 | 0.112 |

Answer to "can VRAM be freed at little cost?": **yes, down to about 9 GB.** A 2048 MiB cache costs about 15% at conc1 and about 28% at conc3 against the 6144 MiB cache, and frees about 4 GB (9.1 vs 13.2 GB). The cache is the only thing that matters: 0 MiB cache halves speed (35.9). Beyond 6144 MiB more VRAM does not help (7168 and 8192 are not faster, within noise). The 6144 row looks slightly lucky (68.7); D1 below, with 3 starts, is the reliable figure.

## C. Thread choice (fit off -cmoe, cache 6144, np3, 64k)
| -t | conc1 per agent | conc2 comb | conc3 comb |
|---|---|---|---|
| 4 | 60.8 | 75.5 | 89.6 |
| 8 | 60.9 | 73.1 | 89.2 |
| 10 | 68.7 (B row) | 85.7 | 103.7 |
| 12 | 60.8 | 76.0 | 89.6 |
Single starts. The -t 10 run is the outlier (about 12% above the others); 4, 8 and 12 are identical, so thread count does not matter in this config. Last night with fit on, t8 was the cheapest CPU (0.092 s/tok), t10 0.110, t12 0.134.

## D. Final config, 3 alternated starts each, np4, conc 1-4, q4_0 KV (per agent median [min-max] / comb wall)
| Config | conc1 | conc2 | conc3 | conc4 | CPU s/tok | free RAM after load / min GiB | VRAM MiB (peak) |
|---|---|---|---|---|---|---|---|
| fit on, cache 6144, 262144 ctx | 58.7 [58.4-59.5] / 50.7 | 45.9 / 74.6 | 37.9 / 90.7 | 30.2 / 98.1 | 0.107 | 12.6 / 11.6 | 15540 (15564) |
| **fit off -cmoe, cache 6144, 262144 ctx** | 60.1 [59.9-60.4] / 51.2 | 45.6 / 72.7 | 36.5 / 88.0 | 29.2 / 93.0 | 0.016 | 11.9 / 9.2 | 14252 (14274) |
| fit off -cmoe, cache 6144, 131072 ctx | 58.1 [55.5-61.3] / 49.4 | 42.1 / 67.1 | 34.5 / 85.4 | 27.4 / 87.9 | 0.016 | 12.3 / 7.8 | 13377 (13446) |

Speed is equal between fit on and -cmoe (differences are below noise, except conc4 at -5%). -cmoe wins on CPU and VRAM. 131072 ctx saves 0.9 GB VRAM and is not faster (within noise), so 262144 costs nothing measurable.
np6 (kv-unified, 262144 total), 2 reps, 1 start: conc4 26.7 per agent / 84.6 comb; conc5 21.5 / 87.5; conc6 20.0 / 97.6 comb (decode-sum about 120). VRAM 14.2 GB, free RAM after load 9.7 GiB, CPU 0.013 s/tok. np6 costs about 8% at conc4 against np4 and shares the 256k pool (about 43k each if all six are full).

### CPU s/tok: why 0.012-0.016 here against about 0.11 last night
Both numbers come from the same method (process CPU seconds from Get-Process divided by tokens generated across the measured phases), and the same session shows both: D table rows "fit on" 0.107 and "-cmoe" 0.016, at equal speed. So it is real, not a measurement bug. With `--fit on`, some experts of each token are not in the GPU cache or the pinned static layers and the CPU computes them with 10 busy threads. With `-cmoe` and a cache, expert weights are streamed to the GPU and computed there, so the CPU threads sleep. Supporting evidence: -t 4, 8, 10, 12 give the same speed (C), and GPU utilisation is 80-85% in both. E: the MTP runs show 0.10 because the MTP draft context adds CPU-side work.

## E. Hard recall (30 secrets, 10 decoys, greedy), -cmoe, cache 6144, 262144 ctx, np3, ub 512
| KV | depth | recall | decoys taken | prefill | decode tok/s | VRAM MiB (peak) | free RAM min GiB |
|---|---|---|---|---|---|---|---|
| q4_0 | 97k tokens | 27/30 | 3/10 | 137 s (709 t/s) | 30.1 | 14198 (14300) | 10.6 |
| q4_0 | 195k tokens | 28/30 | 2/10 | 298 s (655 t/s) | 21.8 | 14198 (14300) | 10.6 |
| q8_0 | 97k tokens | 27/30 | 3/10 | 134 s (727 t/s) | 48.6 | 14801 (15033) | 7.6 |
| q8_0 | 195k tokens | 29/30 | 1/10 | 319 s (612 t/s) | 36.0 | 14801 (15033) | 7.6 |
q4_0 and q8_0 recall are within one secret of each other (single runs, so a 1-2 secret gap is noise). q4_0 costs about 0.6 GB less VRAM. Note: the decode rate in this test is a single stream with a 100-200k prompt, so it is lower than the short-prompt figures. (q8_0 decode looks higher than q4_0 here; E: the dequantizing cost of q4_0 KV at long context.)

## Skipped / not done
- MTP on the original file: impossible (no MTP layers).
- MTP on the magnitudedev graft: fails to load (above).
- `--fit off -ncmoe N` partial variants (Th set): not needed, since -cmoe already shows the VRAM/speed curve.
- cuda13 and 2.87.1 engine comparisons in the final config: done earlier, no gain (66.3 vs 64.3 vs 67.5 conc1).
- IQ2_XXS comparison: see section F.

## F. IQ2_XXS vs IQ3_XXS
NOT RUN. The IQ2_XXS file was paused for the user's game, and the download had stalled at 20.88 GB of 26.76 GB for 30+ minutes when this report was written. The harness is ready: in `scratchpad\mbench`, `python -I mrun.py Q` runs IQ3_XXS and IQ2_XXS alternately (2 starts each, np3, conc 1-3, final flags), then `python -I mrun.py QH` runs the IQ2_XXS hard recall at 100k and 200k with q4_0 KV. IQ3_XXS q4_0 recall to compare against: 27/30 at 97k, 28/30 at 195k.
