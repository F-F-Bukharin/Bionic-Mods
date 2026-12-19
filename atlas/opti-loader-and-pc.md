# Opti-Loader and this PC
Owner: Claude (Opti-Loader code, PC and engine config) · Last verified: 2026-12-12 · Sources: Kill-Optimizer README.md, Cargo.toml, PLAN.md, src\reload.rs, src\aimode.rs, src\aisvc.rs, config.txt, `git log`, `reg query ...\Run`, env var read, CIM hardware query, `data\local-ai\bionic.md`, `optimization.md`

TL;DR: Opti-Loader (repo name Kill-Optimizer) is a zero-dependency Rust agent that runs at sign-in, kills or slows background apps, moves background GPU work to the iGPU, and in AI Workload mode frees the RTX 5080 for the local model. It is running now, in Aggressive mode.
The trap: anything that writes HKCU from inside a packaged (MSIX) app such as Claude Desktop lands in that app's private registry copy, so other apps never see it.

## Where
| Path | What |
|---|---|
| `C:\Users\Huntress\OneDrive\Documents\Faculdade\Kill-Optimizer\` | Repo (git, 24 commits, clean tree, last `f2a8e6d` 2026-12-11) |
| `...\Kill-Optimizer\README.md` | Usage, modes, commands (deep doc) |
| `...\Kill-Optimizer\PLAN.md` | Design, decisions, measurements, 42 KB; headings: Decisions, iGPU offload (MSIX root cause), Startup agent, Four modes, Local model tuning, Next steps |
| `...\Kill-Optimizer\config.txt` | All rules: `[apps]`, `[services]`, `[protect]`, `[ai]`, `[ai-protect]`, `[game-paths]`, `[not-games]`, `[igpu]`, `[offload]` (11.7 KB) |
| `...\Kill-Optimizer\src\` | 17 files, 10,986 lines: `agent.rs` 2,637, `ui.rs` 2,029, `act.rs` 1,233, `aisvc.rs` 924, `aimode.rs` 803, `rules.rs` 540, `reload.rs` 265, `mcp.rs` 348, `gpu.rs`, `offload.rs`, `audio.rs`, `prefs.rs`, `sys.rs`, `json.rs`, `main.rs`, `lib.rs`, `bin\opti-loader.rs` |
| `...\Kill-Optimizer\.github\workflows\release.yml` | Every `v*` tag builds both exes on GitHub Actions |
| `C:\Users\Huntress\AppData\Local\Programs\Opti-Loader\` | Installed copy: `opti-loader.exe` 878,080 B, `kill-optimizer.exe` 515,072 B, `config.txt` (same sizes and times as `target\release`, M) |
| `C:\Users\Huntress\AppData\Local\Kill-Optimizer\` | State: `settings.txt`, `agent.log` (491 KB), `agent-journal.txt` (restore journal), `closed.txt`, `ai-services-mode.txt` |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\OptiLoader` | Autostart entry for `opti-loader.exe` |
| `C:\Users\Huntress\.lmstudio\bin\lms.exe` | The CLI Opti-Loader calls for model reload (see rules) |

## How it works
1. **Modes** (settings.txt now says `mode=aggressive`, M): Passive kills the heaviest idle bloat; Normal kills all idle bloat and keeps others in efficiency mode (EcoQoS, below-normal priority); Aggressive also kills any app unused 5 min; **AI Workload** kills every app except Windows, protected apps, AI apps and "Never close" apps.
2. **Never touched:** games and their launcher while they run, the foreground app, apps in a call, apps with audible sound (peak meter, -40 dB), Bluetooth audio apps, terminals and Git Bash/MSYS2 tools, Claude Code's tools, real-time audio and capture apps.
3. **Kill method:** WM_CLOSE first, 3 s grace (5 s games), then terminate the top process and helpers. Nothing is paused or set to idle priority: both froze input (PLAN.md).
4. **iGPU offload:** writes `GpuPreference=1` under `HKCU\Software\Microsoft\DirectX\UserGpuPreferences` for `[offload]` apps; restarts `[igpu]` apps with `--use-adapter-luid` (Chromium/Electron). Games and AI apps always keep the 5080; Bionic.exe is deliberately off the offload list.
5. **AI apps** in `[ai]`: Bionic.exe, LM Studio.exe, llama-server.exe, **sd-server.exe** (added in commit `24ad5ce`; kit's Images server is protected too). `claude.exe` is in `[ai-protect]`.
6. **Services:** AI Workload stops the `[ai-services]` list through one scheduled task registered once as admin; the agent only runs `schtasks /run`, so no UAC prompt per switch.
7. **Model reload after freeing the GPU** (`reload.rs`): after AI Workload clears the discrete GPU, it runs `lms ps --json`, then `lms unload` and `lms load` so llama.cpp's fit can use the freed memory. It runs only if:
   - llama-server and Bionic (or LM Studio) are running (it never starts the app);
   - sd-server is not running;
   - at least 768 MB of VRAM is free and the cleanup freed at least 256 MB;
   - no loaded model is answering, no other reload runs, and the mode is re-checked before each unload.
8. **Tray window:** click the tray star; hotkeys Ctrl+Alt+F9 cycles Passive/Normal/Aggressive (twice = AI Workload), Ctrl+Alt+F12 relaunches closed apps.
9. **Review with Claude:** runs `claude -p --model opus` headless with only this exe's MCP (`list_apps`, `set_app_choices`).
10. **Commands:** `opti-loader --install | --open | --ai-dry-run | --relaunch | --stop | --uninstall`, and `kill-optimizer plan <mode> [--apply] | restore | top vram | offload`.

## Facts and numbers
- Recent commits (M, `git log --oneline -15`): `f2a8e6d` reload skips while sd-server runs, mode re-checked before each unload, lms stderr kept; `6006aea` reload only if cleanup freed GPU memory; `24ad5ce` sd-server as a local AI app; `195ce23` AI Workload reloads the idle model; `8e23605` never closes Helium; `934358b` AI Workload and Aggressive clear the discrete GPU and stop services; `34ad3f0` never kill Git Bash/MSYS2; `0acb5e0` never kill terminals; `607dbfb` release workflow, v0.2.0; `d6c76ad`/`d87b297`/`21a448b` audio and Bluetooth rules.
- Reload gain (M, 2026-12-11, Qwen4-35B-A3B): 73.5 to 80 tok/s alone (+9%), 128 to 142 tok/s with 4 requests (+11%) (reload.rs header).
- Local model tuning (M, PLAN.md 2026-12-06): Q8 KV cache costs 3-9% on short prompts but gives +40-48% deep in a conversation; MTP is slower on this MoE model, off; 131k context costs about 2%; load-to-load variation about 5%.
- Agent cost (M, README): about 0.25 s CPU in its first minute, 6.6 MB private memory. Release exes are 515 KB + 878 KB; `Cargo.toml` v0.2.0, no dependencies, `opt-level 3`, `lto`, `panic = abort`.
- Hardware (M, CIM query 2026-12-12): NVIDIA GeForce RTX 5080 (16 GB; WMI shows only 4,095 MB because of a 32-bit field, ignore it), AMD Radeon iGPU (2 GB shown), Ryzen 9 9900X 12 cores / 24 threads, 61.7 GB RAM usable (64 GB installed), Windows 11 Home build 26300.
- The monitor is on the 5080, so the desktop alone takes 1.65-3.0 GB of its VRAM (M, optimization.md section 13). Moving Zen browser to the iGPU freed about 550 MB.
- Env var (M): user variable `LLAMA_ARG_FIT_TARGET` = `512` (MiB), not set machine-wide. llama.cpp's default margin is 1024 MiB (C). The reload threshold in `reload.rs` assumes this 512.
- Autostart under HKCU Run (M, names only): QwenKitImages (`conhost --headless ...\qwen-kit\bin\kit.exe --images`), Discord, Steam (-silent), WallpaperEngine, AMDNoiseSuppression, NZXT.CAM, SignalRgb, LGHUB, CurseForge, BlueStacks Services, RiotClient, Proton Drive, NVIDIA Broadcast, **OptiLoader**, Edge auto-launch. Opti-Loader's own rules decide which of these live on.

## Traps
- [volatile] PENDING DEPLOY: tick optimizations in uncommitted source (`OPTI_LEGACY_TICK=1` = old tick, `OPTI_TRACE=1` = timing). See `PENDING-DEPLOY-2026-12-12.md`.
- **MSIX private registry:** Claude Desktop is a packaged app. Anything it (or a terminal opened from it) starts writes HKCU into Claude's private copy. 14 `GpuPreference=1` entries "existed" there only; `reg query` from outside showed none (M, PLAN.md). `offload` now refuses to run inside a packaged tree; `--install` reruns itself outside. If a setting "does not stick", check from a normal terminal, Explorer or WMI. Same rule in `bionic.md`.
- **Never run `lms` while Bionic is closed:** it starts a headless Bionic that blocks the window from opening. Opti-Loader guards this (needs Bionic or LM Studio running); scouts and agents must not run `lms` at all.
- **Vulkan follows the preference:** never put games or Bionic on the iGPU list; a Vulkan llama backend would follow it onto the iGPU.
- **AI Workload is destructive by design:** it closes apps (games too, unless "Relaunch"). Do not toggle it while the user is working or gaming; "Relaunch apps" restores.
- **Spill after reload:** auto-fit places the model slightly differently each load (about 5% speed swing). Check spill after a reload.
- **Gaming etiquette:** no heavy GPU/CPU work (benchmarks, model loads, sd-server jobs, big builds, parallel test batches) while the user games or works; ask first. A model load takes the whole GPU. Light read-only commands are fine.
- The agent is live right now (agent.log was written 2026-12-12 10:26) and keeps non-foreground processes in efficiency mode, so background helpers can run slower than expected (M, agent.log).

## How to change it safely
- Owner: Claude edits code; the user decides modes and app choices (Apps page or `config.txt`).
- To test code changes: build in the repo (not while gaming), run `kill-optimizer plan <mode>` as a dry run first, never `--apply` or AI Workload without the user's OK.
- Stop the agent before replacing its exe: `opti-loader --stop`, then `--install` from a normal terminal (not from inside Claude Desktop's tree). Back up `config.txt` (installed copy has `config.txt.bak`).
- Verify: `agent.log` tail, `opti-loader --ai-dry-run` (lists what would close, touches nothing), `reg query` of the Run key and of `UserGpuPreferences` from outside Claude.
- User-level env var changes (`LLAMA_ARG_FIT_TARGET`) need a Bionic restart to take effect (E); ask first.

## See also
- `atlas/collaboration.md` (rules, ownership, to-do board), `atlas/skills-and-prompts.md`
- `C:\Users\Huntress\.lmstudio\apps\bionic\data\local-ai\optimization.md` (section 13 iGPU/WDDM, section 10 MTP), `bionic.md` (Known traps)
- Stale statements in Kill-Optimizer `README.md` (for Claude to fix): says "about 340 KB" (binaries are 515 KB + 878 KB, M); its Docs list says the tray UI is "not built yet" although `src\ui.rs` (2,029 lines) ships and the README describes the window.
