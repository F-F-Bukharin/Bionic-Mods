# Bionic laptop pack

Built 2026-12-19 from the desktop (RTX 5080 16 GB, Ryzen 9 9900X, 64 GB) for the laptop (RTX 5070 Ti Laptop 12 GB, 32 GB RAM, Windows;
Linux maybe later). It holds everything we made for Bionic (the LM Studio fork) that the laptop can use, the tuned settings as
**presets** so no benchmark has to be repeated, and the Basalt engine release zip. It holds **no model weights** (no .gguf,
.basalt, .safetensors) and **no keys, tokens or conversations**.

`MANIFEST.txt` lists every file with its size and SHA-256. `LAPTOP-TUNING.md` says what to change for 12 GB / 32 GB and gives the
desktop-measured numbers (laptop numbers there are untested estimates).

## Install in five commands (PowerShell, Bionic fully closed)

```powershell
Expand-Archive Bionic-Laptop-Pack-*.zip $env:USERPROFILE\laptop-pack ; cd $env:USERPROFILE\laptop-pack
.\install.ps1 -WhatIf          # the plan: what is new, what would be replaced (and backed up); writes nothing
.\install.ps1                  # copies into %USERPROFILE%\.lmstudio\ and ...\.claude\mod-sources\ with backups
& $env:USERPROFILE\.lmstudio\basalt\get-basalt.ps1                    # Basalt v0.10.0 from the bundled zip, SHA-256 checked
& $env:USERPROFILE\.lmstudio\presets\apply-preset.ps1 -Preset $env:USERPROFILE\.lmstudio\presets\laptop-rtx5070ti-12gb.json -WhatIf
```

Then run the same `apply-preset.ps1` line without `-WhatIf`. `install.ps1` refuses to run while `Bionic.exe` runs, backs up every
file it would overwrite to `%USERPROFILE%\.lmstudio\archive\laptop-pack-backup-<time>\`, never writes into a model folder, and does
**not** apply the renderer patch, register autostart, set environment variables or start anything. It prints how to do each of
those at the end.

## What is in the zip

| Folder / file | What it is | Goes to |
|---|---|---|
| `kit\` | kit, the Rust MCP/helper (files, web, PowerShell, PC status, agents panel, Images server, Basalt hook, `kit --basalt` gate). `bin\kit.exe` = the desktop's deployed build (built 2026-12-19 17:45, 2088960 bytes; the "kit --basalt" gate is in this binary), `src\`, `Cargo.toml`, `Cargo.lock`, `assets\` (logos), `tools\`, docs (`BASALT-HOOK.md`, `dist\` READMEs and skills). No `target\`, no old `.exe` backups. | `%USERPROFILE%\.claude\mod-sources\qwen-kit\` |
| `bionic\Bionic's Mods\` | Bionic's mods: model picker (`images.js`), skill picker, theme engine and themes, `DESIGN.md` | `%USERPROFILE%\.lmstudio\apps\bionic\Bionic's Mods\` |
| `image-gen\` | `chat-models.js` (which models the picker shows, in which order), `sessions.js`, `README.md`. **Not** `token.js` or `.sdkey`. | `%USERPROFILE%\.lmstudio\image-gen\` |
| `hub\models\local\` | The 5 tuned hub entries: `mistral-5-nano-optimal`, `qwen-4-optimal`, `spark-optimal`, `nanbeige-optimal`, `gpt4chan-meme` (`model.yaml` + `manifest.json`). They point at models you download; the files are not here. | `%USERPROFILE%\.lmstudio\hub\models\local\` |
| `bionic\.internal\user-concrete-model-default-config\` | Per-model default configs (json, small) | `%USERPROFILE%\.lmstudio\apps\bionic\.internal\user-concrete-model-default-config\` |
| `presets\` | `desktop-rtx5080-16gb.json` (measured), `laptop-rtx5070ti-12gb.json` (untested estimate), `apply-preset.ps1` | `%USERPROFILE%\.lmstudio\presets\` |
| `basalt\` | Desktop start/tuning scripts (`start-basalt.ps1`, `basalt-autorun.ps1`, `basalt-tune*.ps1`, `configs.txt`), **new** `get-basalt.ps1` and `start-basalt-laptop.ps1`, `dist\` = the Basalt v0.10.0 windows-x64 release zip + `release.json` + `release.json.minisig`, `model-notes\` (SHA-256 lists and the README of the laptop model pack) | `%USERPROFILE%\.lmstudio\basalt\` |
| `bionic\renderer-patch\` | The Local-tab patch for Bionic's model picker, as a verifying patcher plus the 36-byte diff. The 8.5 MB bundle is not shipped. | `%USERPROFILE%\.lmstudio\renderer-patch\` (copied, never applied by the installer) |
| `atlas\` | The desktop's knowledge cards (architecture, data map, kit, Basalt, models, session notes) | `%USERPROFILE%\.lmstudio\atlas\` |
| `bench\` | The benchmark harness (`basalt_bench.py` measures any running OpenAI-compatible server) and `results.jsonl`, the raw desktop results | `%USERPROFILE%\.lmstudio\bench\` |
| `low-range-ai-pc\` | What PC all this was tuned on (RTX 5080 16 GB, 64 GB RAM: a low-range AI PC) and `model-settings.html`, one page with every tuned model's settings and measured tok/s | Nowhere: open the page in a browser |
| `tools\` | `opti-loader.exe` (desktop background-app killer: copied only, **not** started or registered, its rules are desktop specific, see `config.desktop-reference.txt`); `good-enough\` (MCP review server, goes to `mod-sources\good-enough\`) | `%USERPROFILE%\.lmstudio\tools\`, `...\.claude\mod-sources\good-enough\` |
| `reference\` | Desktop copies to **read, not install**: `external-api-models.json` (the Basalt "Qwen 4 Optimal-B" entry; API keys scrubbed), `model-data.json` (pins, engine overrides), `backend-preferences-v2.json`, `ng-mcp.json` (MCP servers: absolute desktop paths, scrubbed) | nowhere |

## Presets: all our tuned settings without the hours of tests

`apply-preset.ps1 -Preset <file> [-WhatIf] [-Only name,name] [-IncludeNonFitting]` writes, for every hub model in the preset, the load
and sampling values into its `model.yaml` (context, slots, KV type, flash attention, batch/ubatch, threads, MoE cache, mmap,
sampling incl. presence 0.05 / repeat 1.02, reasoning budget) and into the matching concrete default config (only keys already there),
sets the llama.cpp engine override in `.internal\model-data.json` (Qwen 4: cuda-avx2 2.89.0, Mistral: cuda-avx2 2.87.1, Spark:
cuda13-avx2 2.89.0), writes `basalt\preset-flags.txt` (the Basalt serve flags) and keeps the Basalt entry's `maxContextLength` in step.
It backs up each file first, validates the JSON, stops before writing anything if a model is missing, refuses while Bionic runs, and
**prints** the kit-gate environment variables as a block to paste (it sets none). System prompts and chat templates are never touched.

- **Desktop** (`desktop-rtx5080-16gb.json`, measured): Basalt `--max-context 262144 --max-running 20 --kv nvfp4 --ple-io ram` with Basalt's
  default drafter (no `--spec`); gate `KIT_BASALT_SLOTS=20`, `KIT_BASALT_IDLE_MIN=10`; `kv_fallback: int8`. The `measured` block holds the
  combined tok/s that led there. This is the file to use after a reinstall of the desktop.
- **Laptop** (`laptop-rtx5070ti-12gb.json`, UNTESTED ESTIMATE): Spark 8 slots / 128k q8 KV, Nanbeige as on the desktop, GPT4chan 16k with
  auto-fit, Mistral and the llama.cpp Qwen marked `apply:false` (do not fit 32 GB RAM comfortably), Basalt
  `--max-context 131072 --max-running 6 --kv nvfp4 --ple-io direct` on the smaller IQ3_XXS Basalt pack.
- `make-laptop-pack.ps1` refreshes the desktop preset's load/sampling values from the live hub yaml files every time it runs.

## Basalt on the laptop

`basalt\dist\` holds the engine release zip, so `get-basalt.ps1` needs no download (if the zip is absent it downloads
`https://github.com/jesdga95/basalt/releases/download/v0.10.0/basalt-v0.10.0-windows-x64.zip`, then verifies size and SHA-256 against
`release.json` either way). It unpacks to `%USERPROFILE%\.lmstudio\basalt\v0.10.0\basalt-v0.10.0-windows-x64\` and needs `uv` for the one-time
Python package sync. Start it with `basalt\start-basalt-laptop.ps1` (reads `preset-flags.txt`, local-only on 127.0.0.1:8080, creates kit's
switch file once loaded). The model pack is not in the zip: see `LAPTOP-TUNING.md` (27.9 GiB, `hf download raghualgt/Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-Basalt`).

## Laptop-specific things to know

- The desktop's 34 GB NVFP4 Basalt pack does not fit 32 GB RAM; `--ple-io direct` is mandatory on 32 GB.
- `bin\kit.exe` is the desktop's deployed Windows build (date, size and whether it contains the `kit --basalt` gate are in the kit row above).
  To build from `kit\src` yourself you need Rust (`cargo build --release`). The gate compiles in `--kv int8 --ple-io ram`, which fails
  on 32 GB: see the gate note in `LAPTOP-TUNING.md` before enabling `kit --basalt`.
- Paths: scripts in `basalt\` are rewritten to the installing user's profile; `reference\` files and the bench harness still name `C:\Users\Huntress`.
- `images.js` in Bionic's Mods keeps a last-resort fallback path to `C:/Users/Huntress/.lmstudio/image-gen` (only used in a DevTools paste).
- Opti-Loader would kill background apps on a laptop session by its desktop rules: it is shipped but inert.
- Linux later: Basalt has linux-x64 / linux-arm64 tarballs in `release.json` (not bundled); kit, Opti-Loader and the PowerShell scripts are Windows-only,
  the Bionic mods (plain JS), hub yaml files and presets are portable.

## Re-making the pack

`C:\Users\Huntress\.lmstudio\laptop-pack\make-laptop-pack.ps1` (on the desktop) rebuilds `stage\` and the zip from the live paths, refreshes the
desktop preset, rescans for secrets and rewrites `MANIFEST.txt`. Run it again after any deploy. It never modifies a source file.
