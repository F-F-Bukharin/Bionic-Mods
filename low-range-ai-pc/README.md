# Low-range AI PC

Every setting in this repo was tuned on a **low-range AI PC**: an ordinary gaming desktop, not an AI workstation.

| Part | This PC | Typical AI workstation |
|---|---|---|
| GPU | 1x RTX 5080, **16 GB VRAM** | 24-96 GB VRAM, often 2+ GPUs |
| RAM | 64 GB (61.7 GiB usable) | 128-512 GB |
| CPU | Ryzen 9 9900X (12 cores / 24 threads) | Threadripper / Xeon |
| OS | Windows 11, also used for gaming | Linux server |

So the models don't fit in VRAM. Every number here comes from squeezing big models into 16 GB VRAM plus spare RAM:

- low-bit quants (IQ3_XXS, MXFP4/NVFP4);
- MoE experts held in RAM, with a GPU expert cache (`-cmoe`);
- 4- and 8-bit KV cache;
- small VRAM and RAM safety reserves, so the PC stays usable.

On a bigger machine the same models run with more headroom. These settings are the floor, not the ceiling.

## What's here

- `model-settings.html`: one page with every model we tuned, giving load flags, context, slots, KV type, engine, sampling and the measured tok/s. Open it in a browser. The "Copy flags" button copies the Basalt flags.
- The raw benchmarks behind it are in `atlas/` (`RESULTS-2026-12-19.md`, `MISTRAL-BENCH-2026-12-19.md`, `GLIMMER-BENCH-2026-12-19.md`) and `bench/results.jsonl`.

## Measured on this PC (2026-12-19)

| Model | Engine | Best combined tok/s |
|---|---|---|
| Qwen 4 Optimal-B | Basalt v0.9.0, NVFP4 KV | 1163 at 20 slots (5-slot swarm median 306) |
| Qwen 4 Optimal-B | Basalt v0.10.0 (2026-12-20), 5 slots | single request 414 tok/s (0.9.0: 349, +18%); 2-5 requests together unchanged (~450-680) |
| Spark Optimal | llama.cpp cuda13 | 644 at 4 slots, 256k |
| Muse Glimmer Optimal | llama.cpp cuda12, dflash drafter 3 | 189 at 4 agents, 384k |
| Mistral 5 Nano Optimal | llama.cpp cuda12, RAM-loaded `-cmoe` | ~90 at 3 agents, 256k |

For the 12 GB / 32 GB laptop, see `LAPTOP-TUNING.md` and `presets/laptop-rtx5070ti-12gb.json`. Those numbers are untested estimates.
