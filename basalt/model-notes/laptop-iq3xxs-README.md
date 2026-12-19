---
base_model:
  - SC117/Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF
  - SC117/Qwen4-35B-A3B-abliterated-UD-GGUF
  - IsValorum/Qwen4-35B-A3B-VAL-APEX-MiniPlus-V3-Abliterated-GGUF
  - ISTA-DASLab/Qwen4-35B-A3B-GSQ-RCO-GGUF
  - Qwen/Qwen4-35B-A3B
base_model_relation: quantized
library_name: basalt
license: apache-2.0
license_link: LICENSE
pipeline_tag: image-text-to-text
language:
  - en
  - zh
tags:
  - basalt
  - qwen4
  - qwen4exp
  - moe
  - gsq
  - rco
  - iq3_xxs
  - abliterated
  - uncensored
  - vision
  - mtp
  - blackwell
---

# Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-Basalt

Self-contained `.basalt` (v2 container) packaging of **SC117's abliterated GSQ-RCO `IQ3_XXS`** build of [`Qwen/Qwen4-35B-A3B`](https://huggingface.co/Qwen/Qwen4-35B-A3B) for [Basalt](https://github.com/jesdga95/basalt) (`v0.7.0+`) on NVIDIA Blackwell (`sm_120` / `sm_121`) GPUs.

One file bundles all backbone tensors, the `IQ4_NL` per-layer n-gram embedding (PLE) table, the built-in `blk.40` MTP speculative drafter (`Q8_0`/`BF16` dense + `Q2_0` experts), 8-bit hyper-connection (`hc8`) copies, the `BF16` multimodal vision projector (`vision/mmproj`), and the tokenizer/chat template.

## Files & Checksums

| File | Size | Format | SHA-256 |
|---|---:|---|---|
| `Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated.basalt` | `29,993,277,821 B` (`27.93 GiB` / `29.99 GB`) | Basalt v2 (`BASALTMF`, 17 sections) | `99aab867907b4c5de44379e5889889e05c422881235f152a55afebac7f2c737e` |
| `SHA256SUMS.txt` | — | SHA-256 verification digest | — |
| `LICENSE` | — | Apache License 2.0 | — |

## What Is Inside & Build Provenance

Packaged with Basalt `v0.7.0` (`tools/convert/convert.py --compat-bf16`):

| Component | Source Artifact | Size | Upstream SHA-256 | Origin Repo |
|---|---|---:|---|---|
| Backbone & `blk.40` MTP (`IQ3_XXS` GSQ-RCO + P3 Rank-2 abliteration `L8–L33`) | `Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-00001-of-00002.gguf` | `15,537,914,144 B` | `2904df7370cc8d29e40ed27c240528baee0c058b63bc128181b5a6f15a825be2` | [`SC117/Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF`](https://huggingface.co/SC117/Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF) |
| Per-layer n-gram table (`per_layer_token_embd.weight`, `128 × 160,003,584`, `IQ4_NL`) | `ngram/Qwen4-35B-A3B-ngram-IQ4_NL.gguf_file` | `11,520,258,240 B` | `ba7b81e4ee53e260f81c2d85a48acc4ee0c27c92d7cdd7df4e256eca2598f691` | [`IsValorum/Qwen4-35B-A3B-VAL-APEX-MiniPlus-V3-Abliterated-GGUF`](https://huggingface.co/IsValorum/Qwen4-35B-A3B-VAL-APEX-MiniPlus-V3-Abliterated-GGUF) |
| Vision projector (`BF16`) | `mmproj-BF16.gguf` | `902,822,144 B` | `db3ccef727493272bd338ca87a3e186caaf5fe442118de1c561f7e07ac15a70e` | [`SC117/Qwen4-35B-A3B-abliterated-UD-GGUF`](https://huggingface.co/SC117/Qwen4-35B-A3B-abliterated-UD-GGUF) |

**Container sections (`.basalt` v2):**
- `experts` (`12,108,955,648 B` / `11.28 GiB`): mixed-precision GSQ-RCO `IQ3_XXS` routed experts (`256` experts/layer)
- `gguf` (`14,432,399,360 B` / `13.44 GiB`): non-expert tensors including the `IQ4_NL` n-gram PLE table, `BF16` token embedding, and `Q8_0` QSA K/V projections (`--compat-bf16`)
- `dense` (`1,826,771,456 B` / `1.70 GiB`) + `hc8` (`377,236,736 B` / `359.76 MiB` 8-bit hyper-connection copies)
- `mtp/dense` (`67,713,024 B`) + `mtp/experts` (`226,492,416 B`, `Q2_0`): converted from `blk.40` (`Q4_K -> Q8_0/BF16` dense + `Q2_0` experts)
- `vision/mmproj` (`902,822,144 B`) + `vision/text_vocab` (`10,948,224 B`): `BF16` multimodal projector
- Tokenizer files (`tokenizer.json`, `vocab.json`, `merges.txt`, `token_type.json`, `chat_template.jinja`) and `meta` (`8,198,525 B`)

## Requirements & Quickstart

- **Engine:** [Basalt](https://github.com/jesdga95/basalt) `v0.7.0` or later (OpenAI `/v1` and Anthropic `/v1/messages` APIs).
- **Hardware:** NVIDIA Blackwell GPU (`sm_120` / `sm_121`) with CUDA 13; fits comfortably on **16 GB VRAM + 32 GB RAM** GPUs (such as an RTX 5080 Laptop or RTX 5070 Ti / 5080 Desktop) using NVMe direct PLE reads (`--ple-io direct`).

```sh
hf download raghualgt/Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-Basalt --local-dir ./Qwen4-35B-A3B-SC117-Basalt
```

### Recommended Launch (`400K` Context on `16 GB` VRAM + `32 GB` RAM)

Using `--kv int8 --kv-resident 20480 --ple-io direct` keeps overflow K/V beyond `20,480` cells in pinned RAM (`4.03 GiB` at `400K`) so **all `10,240` expert slots (`11.3 GiB`) remain permanently resident in VRAM** with zero expert eviction even at `389K`+ context:

```sh
basalt serve \
  --model Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated.basalt \
  --host 127.0.0.1 --port 8093 --max-running 1 --max-context 409600 \
  --kv int8 --kv-resident 20480 --ple-io direct --vision dynamic \
  --reasoning-effort high --temperature 1.0 --top-p 0.95 --top-k 20 --min-p 0
```

> **Notes for `32 GB` RAM systems:**
> - Always keep `--ple-io direct` on `32 GB` RAM hosts. `--ple-io ram` tries to pin the `10.73 GiB` n-gram table alongside the model working set and exits at startup (`RAM ran out loading`) on `32 GB` machines.
> - Use `--max-context 262144` (`256K`) with `--kv-resident 20480` (`2.58 GiB` overflow K/V in RAM) if you want slightly more RAM margin, or omit `--kv-resident` to use elastic VRAM KV (`~14.2 GiB` settled shared RAM on Windows, trading `~15 tok/s` decode at `244K`).
> - Recommended sampling presets:
>   - **Research / General Chat:** `--reasoning-effort high --temperature 1.0 --top-p 0.95 --top-k 20 --min-p 0`
>   - **Coding:** `--reasoning-effort high --temperature 0.6 --top-p 0.95 --top-k 20 --min-p 0`
>   - **Vision / Creative:** `--reasoning-effort medium --temperature 0.85 --top-p 0.95 --top-k 20 --min-p 0.05 --presence-penalty 0.2`

## Observed Performance (`16 GB` RTX 5080 Laptop, Windows, `Basalt v0.7.0`)

Measured directly with `--kv int8 --kv-resident 20480 --ple-io direct --vision dynamic`:

| Context Profile | Mean Decode (`tok/s`) | Short Prose (`c01`) | Code (`c02`) | Sampled Reasoning (`c03`) | `244K` Prefill / Decode | `389.2K` Prefill / Decode | Mean MTP Draft Acceptance |
|---|---:|---:|---:|---:|---|---|---:|
| **`400K` (`409,600`)** | **180.3** (`n=14`) | `174.9` | `215.6` | `224.2` | `3,253.3` / `166.8 tok/s` | **`3,216.6` (`121.4 s` TTFT) / `131.8 tok/s`** | `0.704` |
| **`256K` (`262,144`)** | **181.5** (`n=12`) | `166.0` | `204.9` | `214.8` | `3,805.6` (`4,282.6` warm) / `166.2 tok/s` | — | `0.700` |

## Credits & Acknowledgements

This repository is an independent community packaging release unaffiliated with the upstream authors. Full credit belongs to:

- **[Qwen (`Qwen/Qwen4-35B-A3B`)](https://huggingface.co/Qwen/Qwen4-35B-A3B):** Base `Qwen4-35B-A3B` architecture, weights, and tokenizer (`Apache-2.0`).
- **[IST-DASLab (`ISTA-DASLab/Qwen4-35B-A3B-GSQ-RCO-GGUF`)](https://huggingface.co/ISTA-DASLab/Qwen4-35B-A3B-GSQ-RCO-GGUF):** GSQ & RCO non-uniform mixed-precision GGUF quantization and embedded `Q4_K` MTP draft layer (`Apache-2.0`).
- **[SC117 (`SC117/Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF` & `SC117/Qwen4-35B-A3B-abliterated-UD-GGUF`)](https://huggingface.co/SC117/Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF):** Locked P3 Rank-2 abliteration (`L8–L33`, `78` residual writers) on GSQ-RCO `IQ3_XXS` Shard 1 and the `BF16` vision projector `mmproj-BF16.gguf` (`Apache-2.0`).
- **[IsValorum (`IsValorum/Qwen4-35B-A3B-VAL-APEX-MiniPlus-V3-Abliterated-GGUF`)](https://huggingface.co/IsValorum/Qwen4-35B-A3B-VAL-APEX-MiniPlus-V3-Abliterated-GGUF):** Standalone `IQ4_NL` per-layer n-gram embedding table (`Apache-2.0`).
- **[Unsloth (`unsloth/Qwen4-35B-A3B-GGUF`)](https://huggingface.co/unsloth/Qwen4-35B-A3B-GGUF):** Calibration imatrix and `IQ4_NL` n-gram table layout.
- **[Jesús Gulfo / Basalt (`github.com/jesdga95/basalt`)](https://github.com/jesdga95/basalt):** Basalt inference engine (`v0.7.0`) and `.basalt` v2 pack converter (`MIT` License).

### Citations

```bibtex
@article{gsq2026,
  title   = {GSQ: Highly-Accurate Low-Precision Scalar Quantization for LLMs via Gumbel-Softmax Sampling},
  author  = {Dadgarnia, Alireza and Tabesh, Soroush and Nikdan, Mahdi and Helcig, Michael and Kurtic, Eldar and Kleinegger, Maximilian and Alistarh, Dan},
  journal = {arXiv preprint arXiv:2604.18556},
  year    = {2026}
}

@article{rco2026,
  title   = {Model Compression with Exact Budget Constraints via Riemannian Manifolds},
  author  = {Helcig, Michael and Alistarh, Dan},
  journal = {arXiv preprint arXiv:2605.00649},
  year    = {2026}
}
```

## License & Safety Notice

- **Model Weights & Container Artifact License:** Released under the **Apache License 2.0** (see [LICENSE](LICENSE)), inherited from [`Qwen/Qwen4-35B-A3B`](https://huggingface.co/Qwen/Qwen4-35B-A3B) and the upstream quantized/abliterated GGUF releases.
- **Engine License:** The [Basalt](https://github.com/jesdga95/basalt) runtime engine and conversion tooling are distributed separately under the **MIT License**.
- **Safety Notice:** Upstream refusal behaviors were abliterated by SC117 (`L8–L33` P3 Rank-2 projection). Intended for research, interpretability, evaluation, and controlled local/self-hosted deployment; apply appropriate guardrails before public-facing use.
