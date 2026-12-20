# Laptop tuning: RTX 5070 Ti Laptop 12 GB VRAM, 32 GB RAM

Everything about the laptop below is an **untested estimate**: derived from the desktop measurements (RTX 5080 16 GB, 64 GB) and the memory
budget, nothing has run on the laptop yet. Desktop numbers are measured and say so. The preset that carries these values is
`presets\laptop-rtx5070ti-12gb.json`; replace its guesses with measurements from `bench\basalt_bench.py` as you get them.

## 1. What fits

| Model (hub entry) | Size | 12 GB VRAM + 32 GB RAM | Laptop setting (estimate) |
|---|---|---|---|
| Spark Optimal (Spark X2.6 4B Q5_K_M, llama.cpp) | 3.0 GB | Fits fully on the GPU | 8 slots on one shared pool, 128k (256k if VRAM is left), q8_0 KV, flash attention, no drafter, 6 threads |
| Nanbeige Optimal (3B Q6_K_XL) | ~3 GB | Fits fully | as the desktop: 92k, 1 slot, q8_0 |
| GPT4chan Meme (24B IQ4_XS) | ~13 GB | Does not fit whole in 12 GB | auto-fit on, 8k-16k context, q8_0 KV, 1 slot; a few layers spill to RAM |
| Qwen 4 Optimal (35B-A3B IQ3_XXS GGUF, llama.cpp) | ~15.5 GB + KV | Marginal, not recommended | use the Basalt pack below instead; preset marks it `apply:false` (estimate if forced: 64k, 2 slots) |
| Mistral 5 Nano Optimal (95B-A7B Q3_K) | ~46 GB | **Does not fit** (RAM 32 GB, VRAM 12 GB) | skip; `apply:false` |
| Basalt Qwen4-35B-A3B NVFP4 (desktop pack) | 34.4 GB | **Does not fit** 32 GB RAM | use the smaller IQ3_XXS pack |

## 2. Basalt on the laptop

**Model pack:** `Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated.basalt`, 27.93 GiB (29,993,277,821 B), Hugging Face
`raghualgt/Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-Basalt`, SHA-256 `99aab867907b4c5de44379e5889889e05c422881235f152a55afebac7f2c737e`
(also in `basalt\model-notes\`). Put it in `%USERPROFILE%\.lmstudio\basalt\models\laptop\`:

```powershell
hf download raghualgt/Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-Basalt --local-dir "$env:USERPROFILE\.lmstudio\basalt\models\laptop"
Get-FileHash "$env:USERPROFILE\.lmstudio\basalt\models\laptop\Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated.basalt" -Algorithm SHA256
```

**Starting flags** (from the preset, written to `basalt\preset-flags.txt` by `apply-preset.ps1`; `start-basalt-laptop.ps1` uses them):

```
--max-context 131072 --max-running 6 --kv nvfp4 --ple-io direct
--temperature 1 --top-k 20 --top-p 0.95 --min-p 0.01 --presence-penalty 0 --repetition-penalty 1
```

No `--spec`: Basalt's own default drafter (the pack carries the MTP head), which beat `--spec 4` at every measured point on the desktop.

| Flag | Why on this laptop |
|---|---|
| `--ple-io direct` | **Mandatory on 32 GB.** `ram` pins the 10.7 GiB n-gram table next to the working set and the start exits with `RAM ran out loading`. `direct` reads rows from the SSD in 4 KiB reads (needs a fast NVMe; costs some decode speed, the pack author measured ~180 tok/s single stream with it). |
| `--max-context 131072` | Every slot can reach the whole context and the KV pool is built beside one conversation of that size, so context is the first thing to cut when VRAM is short (98304, 65536). 256k is possible only with `--kv-resident` (below). |
| `--max-running 6` | Slots come out of the KV pool; Basalt grants fewer when the card cannot hold them all and says how many in the start log (read it, or `GET /props` `total_slots`). Try 4, 6, 8 with the bench. The desktop's 20 slots are not a target here. |
| `--kv nvfp4` | Quarter-size KV vs fp16. On the desktop pack its recall passed 6/6 at 32k, 128k and 257k tokens; not yet run on this laptop pack. Fallback: `--kv int8` (the preset's `kv_fallback_flags`). |
| `--vram-reserve-mib` | Default is 544 MiB (700 on Windows, where the driver pages device memory), never below 256 on Windows. Raise to 1024 if Windows stutters or the start log reports paging; a smaller value is raised back to 256. |
| `--kv-resident 20480` | Keeps only 20,480 KV cells in VRAM, the rest in pinned RAM (2.58 GiB overflow at 256k, 4.03 GiB at 400k). The pack author ran 400k context on a 16 GB laptop GPU with `--kv int8 --kv-resident 20480 --ple-io direct --max-running 1` at 180 tok/s (Basalt v0.7.0, their measurement, not ours). Use it when you want long context at the price of fewer slots. |

12 GB cannot keep all 10,240 expert slots (11.3 GiB) resident beside the dense weights and KV, so some experts are streamed: expect a
lower speed than the 16 GB figure above, and a different best `--max-running`.

**Order to tune in** (each step re-read the start log): start as above; if slots granted < 6, lower `--max-context`; if still short add
`--kv-resident 20480`; if Windows stalls add `--vram-reserve-mib 1024`; then sweep `--max-running 4,6,8` with
`python bench\basalt_bench.py LABEL --conc 1,4,6` while it runs. Write what wins back into `presets\laptop-rtx5070ti-12gb.json`.

**Rehearse the 12 GB card on the desktop first:** serve with `--vram-reserve-mib 4500` (16 GB − 4.5 GB ≈ 11.5 GB free for Basalt) using the
laptop's pack (it is already on the desktop in `basalt\models\laptop\`). The desktop has 64 GB RAM, so it cannot rehearse the 32 GB limit:
keep `--ple-io direct` in the rehearsal.

**kit's gate (`kit --basalt`) on the laptop:** `src\gate.rs` compiles in `--kv int8 --ple-io ram` and appends `KIT_BASALT_ARGS` after them.
`--ple-io ram` exits at start on 32 GB, so the gate needs `KIT_BASALT_ARGS="--kv nvfp4 --ple-io direct"` **and** Basalt must accept the later
duplicate flag (not verified), or `gate.rs` must read `basalt\preset-flags.txt`. Until one of those is checked (the first line of
`basalt\gate-basalt.log` shows the command line it ran), use `start-basalt-laptop.ps1` and leave the gate off. Gate environment for the
laptop preset (printed by `apply-preset.ps1`): `KIT_BASALT_SLOTS=6`, `KIT_BASALT_CONTEXT=131072`, `KIT_BASALT_SPEC` empty,
`KIT_BASALT_IDLE_MIN=10`, `KIT_BASALT_MODEL=<path of the laptop pack>`.

Bionic's "Qwen 4 Optimal-B" entry (reference\external-api-models.json) must have `maxContextLength` = `--max-context` minus `maxOutputTokens`:
131072 − 32768 = **98304** here (the desktop uses 229376). `apply-preset.ps1` sets it if the entry exists.

## 3. llama.cpp entries in Bionic (hub)

- Engine overrides are the same as the desktop: Qwen 4 Optimal and Mistral on `llama.cpp-win-x86_64-nvidia-cuda-avx2` (2.89.0 and 2.87.1: 2.89.0 hangs loading Mistral), Spark on `...cuda13-avx2` 2.89.0.
  Install those runtime versions in Bionic first or the override cannot load (`apply-preset.ps1` warns).
- Spark: leave `cpuThreadPoolSize` at 6; raise `numParallelSessions` only while `nvidia-smi` shows VRAM free after the load. 12 slots / 384k is the desktop value.
- GPT4chan: if 16k is still slow, 8192 and `autoFit` on; it is a base model (no chat template, unfiltered).
- Keep Bionic's local model unloaded while Basalt runs: both need the GPU.

## 4. Laptop practicalities (general, not measured here)

- Plugged in, performance power mode: an on-battery laptop GPU is throttled and the numbers below do not apply.
- Check `nvidia-smi` before loading: whatever the desktop shell and browser hold on the dGPU is VRAM Basalt cannot use. Hybrid-graphics laptops often leave the
  display on the iGPU, which helps; apps with hardware acceleration on the dGPU hurt.
- Thermals decide long runs: a 6-agent round is minutes of full GPU load; watch the clock in `nvidia-smi dmon` for throttling before blaming the settings.
- Driver: Basalt v0.10.0 needs driver 580 or newer and CUDA 13.0.2 DLLs (`start-basalt-laptop.ps1` adds Bionic's CUDA 13 vendor folder to PATH).

## 5. Desktop-measured numbers, for reference

All combined tokens/s over all concurrent agents; desktop RTX 5080 16 GB, 64 GB RAM. **Laptop: no measurements.**

Basalt, Qwen4-35B-A3B NVFP4 pack, `--kv nvfp4 --ple-io ram`, 256k context:

| Config | 1 agent | 8 | 12 | 16 | 20 | 24 | long round |
|---|---:|---:|---:|---:|---:|---:|---|
| 16 slots, default drafter | 318 | 764 | 905 | 1053 | | | 942 (16) |
| 16 slots, `--spec 4` | 305 | 718 | 770 | 979 | | | 879 (16) |
| 16 slots, no drafter | 194 | 677 | 796 | 953 | | | 1165 (16) |
| **20 slots, default drafter (desktop choice)** | 319 | 598 | 744 | | **1112** | | 1163 (20) |
| 24 slots, default drafter | 285 | 659 | 787 | | | 1011 | 1131 (24) |

Earlier Basalt runs: 8 slots `--spec 4` int8 KV: 858 at 8 agents; int8 KV with DFlash 2: 362 single stream, 685-747 at 8, 818 in a 16-agent long round; int8 no drafter: 200 single, 435 at 8.

llama.cpp: Spark Optimal 686 at 16 agents (644 at 4 in an older 4-slot setup); Qwen 4 Optimal 165 at 4 agents (86-94 single); Mistral 5 Nano Optimal 71 at 3 streams;
GPT4chan Meme ~40 single (32k, all on GPU).

**Laptop estimates (untested, order of magnitude only):** Basalt IQ3_XXS pack ~100-170 single stream and ~300-500 combined at 6 agents; Spark Optimal ~350-500 at 8 agents;
GPT4chan 10-20 single. They come from scaling the desktop figures by VRAM and memory bandwidth and from the pack author's 180 tok/s on a 16 GB laptop card.

## 6. If the laptop moves to Linux

Basalt has `linux-x64` and `linux-arm64` tarballs (see `basalt\dist\release.json`; not bundled). On Linux the GPU driver holds the `--ple-io ram` lock, so the
locked-memory limit does not cap it, and `--vram-reserve-mib` has a lower floor (128 instead of 256). kit, Opti-Loader and the `.ps1` scripts are Windows-only;
the Bionic mods, hub yaml files, presets and the Python bench harness are portable (the harness has `C:\Users\Huntress` paths to edit).
