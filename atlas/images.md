# Images section (local image and video generation)
Owner: Claude · Last verified: 2026-12-12 · Sources: image-gen\README.md, docs\{ltx-2.5,minimax-h3,speed-options,wan22-fast}.md, models.json, projects.json, chat-models.js, sessions.js, images.log, sd-server.log (grep counts only), ui\ (grep only), models\ listing, kit src images.rs + images.js header, scratchpad dl\ logs, reg query, HTTP status probe

TL;DR: Bionic's sidebar "Images" (images.js) opens a chat-style page served by `kit.exe --images` on 127.0.0.1:7860; that server starts stable-diffusion.cpp's `sd-server.exe` on 127.0.0.1:7861 on demand. Models are listed by hand in `image-gen\models.json`.
The trap: a generation takes the GPU. Unless "Share GPU" is on, kit unloads the chat model with `lms` first (and needs Bionic open for that), so never start one while the user games or Qwen is answering. Never print `token.js` or `.sdkey`.

## Where
| Path | What |
|---|---|
| `C:\Users\Huntress\.lmstudio\image-gen\` | Root. `README.md` is the manual (parts, API table, add-a-model steps, troubleshooting) |
| `...\image-gen\models.json` | The 5 models the page offers (hand-edited). `projects.json` = `[]` (no projects yet) |
| `...\image-gen\ui\` (`index.html`, `app.js` 50 KB, `app.css` 15 KB) | The page. Plain files, served by kit; edit freely (Aurora styling added 2026-12-12) |
| `...\image-gen\models\{diffusion_models,text_encoders,vae}\` | Weights (100 GB on disk incl. partials). sd-server finds files by these names |
| `...\image-gen\runtime\` | `sd-server.exe`, `sd-cli.exe`, CUDA 12 DLLs, `start-server.bat` (stable-diffusion.cpp commit 8dfbec8) |
| `...\image-gen\sessions\<id>\` | One folder per session: `session.json` + `0001.png`/`0001.webm`/`.mp4`. Now 2 sessions x 4 items. `trash\` is empty |
| `...\image-gen\docs\` | `sd-server-README.md`, `sd-server-api.md`, `speed-options.md`, `wan22-fast.md`, `ltx-2.5.md`, `minimax-h3.md`, `recipe-*.json` |
| `...\image-gen\images.log`, `sd-server.log` | Server log (start/stop/saves with seconds); generator log (51 KB, last write 2026-12-11 23:35) |
| `...\image-gen\token.js`, `.sdkey` | SECRETS. token.js is rewritten at each server start; `.sdkey` is sd-server's key. Never print |
| `...\image-gen\sessions.js`, `chat-models.js` | `window.__kitImages` list for the sidebar (kit rewrites it); hide/chat lists for model pickers |
| `...\image-gen\downloads\` | The two sd-server release zips (about 1 GB), kept after unzip |
| `C:\Users\Huntress\.lmstudio\apps\bionic\Bionic's Mods\images.js` | Sidebar section, iframe overlay, chat-model filter (`atlas/mods-and-ui.md`) |
| `C:\Users\Huntress\.claude\mod-sources\qwen-kit\src\images.rs`, `...\bin\kit.exe` | Server source; the exe the autostart runs |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `QwenKitImages` | Autostart: `conhost.exe --headless "...\qwen-kit\bin\kit.exe" --images` (M, present) |
| `C:\Users\Huntress\.lmstudio\skills\images\SKILL.md` | Qwen's `/images` skill (39 lines) |
| `C:\Users\Huntress\AppData\Local\Temp\claude\s\156078826145\scratchpad\dl\` | Download scripts and logs (temp, volatile): `seg-dl.sh`, `ltx-q4-redl.{sh,log}`, `minimax-dl.{sh,log}` |

## How it works
1. images.js shows the sidebar section; the page opens in an iframe at `http://127.0.0.1:7860/#token=...` (Bionic's CSP forbids fetch to localhost, so kit's patch adds `frame-src` for that port; images.js header). Leaving the page blanks the iframe, so the server notices.
2. The page calls `POST /api/start`. If sd-server is down, kit (unless Share GPU is on) runs `lms ps`, unloads an idle chat model with `lms unload`, then spawns `runtime\sd-server.exe --listen-ip 127.0.0.1 --listen-port 7861 --log-level warn --no-media-view --model-dir models --output-dir sd-output --api-key-file .sdkey --offload-to-cpu` (images.rs:537-548) (C). Share GPU adds `--max-vram 0` (streams weights from RAM, slower). Start timeout 90 s.
3. The page submits to the proxy `/sd/sdcpp/v1/img_gen` or `vid_gen` and polls `/jobs/<id>`; `POST /api/save` writes the result into the session folder.
4. sd-server stops 15 s after the page is left or after 5 idle minutes (images.rs:29-30). A job still running keeps it alive, but only for 20 minutes after submit (`MAX_JOB_AGE`, images.rs:33). Then the chat model is reloaded with `lms load <key> -y --identifier <id> --parallel <n>` (images.rs:196). Never add `--context-length` (llama.cpp fit turns off, 0 GPU layers).
5. All data calls need the token (`X-Kit-Token` header or `?token=` on media). `GET /` and `/ui/<file>` need none. Full API table: `image-gen\README.md`.
6. Models marked image/video in `chat-models.js` `hide` (FLUX 3 Image Klein, Qwen Image 2.1 Turbo, Z Image Abliterated, Gemma4 12B Ltx25, MOSS Image, Minimax H3, Ming 3.0 Audio, Kokoro, Parakeet, Qwen3 ASR, Qwen Talker) are kept out of chat model pickers by images.js.

## Facts and numbers
Live status, 2026-12-12 10:27 (M):
- Images server: UP. `GET http://127.0.0.1:7860/` returned 200; kit.exe PID 11032 started 10:02:11 (matches the last `images.log` line). sd-server: DOWN (nothing on 7861, no process). Bionic: not running.
- Autostart entry `QwenKitImages` exists (see Where).

Models in `models.json` (all file paths exist on disk, sizes decimal GB):
| id | Kind | Files (GB) | Settings | Measured |
|---|---|---|---|---|
| `z-image-turbo` | image | z_image_turbo-Q4_K 3.86, Z-Image-AbliteratedV1.Q6_K 3.31, flux-ae 0.34 | 1024x1024, 9 steps, cfg 1 | warm 5.5 s, cold 47.6 s, peak VRAM 6.6 GB (M) |
| `qwen-image-21-turbo` | image | Qwen-Image-2.1-Turbo-AD-Q4_K 4.20, Uncensored-AD-Q6_K encoder 7.49, mmproj F16 1.16, qwen_image_2.1_vae_bf16 0.68 | 1024x1024, 8 steps, cfg 1 | warm 7.0 s, cold 49.7 s, peak 7.4 GB (M) |
| `wan22-ti2v-5b` | video | Wan2.2-TI2V-5B-Q8_0 5.40, umt5-xxl-encoder-Q8_0 6.04, wan2.2_vae 1.41 | 832x480, 33 frames (4n+1), 24 fps, 20 steps, cfg 5, webm | see below (M) |
| `hyperflow-h3-flash-ref2va` | video+sound | minimax_h3_ref2va_hyperflow_flash_14b-Q4_K_M 9.22, p-h3 text encoder int8 5.12, sol VAE fp16 3.60, audio VAE fp32 0.61 | 864x480, 56 frames (17n+5), 24 fps, 6 steps, cfg 1, mp4 | never run here |
| `minimax-h3-ref2va-q4` | video+sound | minimax_h3_ref2va_pruned-Q4_K 11.38 (hard link to `models\unsloth\MiniMax-H3-GGUF\`), same encoder and VAEs | same, 20 steps | never run here |
- Wan 2.2 5B measured in `images.log` + `session.json` settings (M): 832x480, 25 frames, 20 steps: 30.5 s and 25.5 s; 1280x704, 25 frames, 20 steps: 71.4 s; 1280x704, 193 frames, 30 steps: 978.8 s (16.3 min, close to the 20-minute job cap).
- sd-server held 19.3 GB RAM with both image models cached (speed-options.md:17) (M). Docs quote RTX 5090 speed for HyperFlow (5.2 s 1344x768 in 92 s) (C), not this PC's.
- Extra tiny decoders in `vae\`: `taef1.safetensors` (9.8 MB), `taeqi2_1.safetensors` (30.6 MB); not referenced by models.json (probably live previews) (U).

MiniMax H3 status (M): the 4 files restored by the 2026-12-12 download are on disk (hyperflow Q4_K_M, p-h3 encoder, sol VAE, audio VAE), their sizes equal the Hugging Face sizes quoted in `minimax-h3.md`, and both MiniMax entries are in models.json. Test clip pending: `sd-server.log` has 0 mentions of minimax or hyperflow. SHA-256 was never actually checked: the "SHA256 MISMATCH" lines in `minimax-dl.log` come from `sha256sum` failing ("Bad file descriptor"), so ignore them (E).

LTX-2.5 status (M, 10:27):
- Not in models.json. Paste-ready entries `ltx25-distilled-q3/-q4` are in `docs\ltx-2.5.md` section 2 (recipe `ltx25-dev`, 8 steps, 8n+1 frames).
- Q3_K_M: `ltx-2.5-22b-distilled-transformer-Q3_K_M.gguf` is 12,923,897,216 B, exactly the Hugging Face size; user says it is fine (hash not re-run by me).
- Q4_K_M: RE-DOWNLOAD RUNNING. `ltx-q4-redl.sh` started 10:03:45 with 8 byte-range parts (`.p0`..`.p7`, `.plan`); 5 curl processes alive; log shows two "Operation too slow" restarts. Committed or in-flight bytes about 11.8 of 15.69 GB (about 75%) (E, from file sizes). The old copy is kept as `...Q4_K_M.gguf.bad` (15,687,639,424 B, same size as expected, failed sha) until the new one passes a PowerShell hash. Do not delete `.p*` or `.plan` while curl runs; rerun the script to resume.
- Gated VAEs NOT present in `models\vae\`: `ltx-2.5-video-vae-conv-bf16.safetensors` (required, 1.35 GiB) and `ltx-2.5-audio-vae-bf16.safetensors` (optional, 0.34 GiB). The user must accept the licence and place them (Lightricks/LTX-2.5 `vae/`). Without the conv VAE LTX cannot run.
- Text encoder `gemma4_12b_ltx25_uncensored-Q8_0.gguf` (13.97 GB) exists under `models\frtertaer\LTX-2.5-uncensored-v1.1-FP8\` but the hard link into `image-gen\models\text_encoders\` is not made yet.
- Needs code: `ui\app.js` does not forward `custom_sigmas` (0 matches), which the distilled 8-step schedule needs; or add a user recipe (ltx-2.5.md section 2 note).

## Traps
- [volatile] PENDING DEPLOY: new kit source replaces the 20-minute cap (10 min no progress / 90 min ceiling), autosaves finished jobs and defers the chat-model reload during fullscreen games. The page (app.js) is already live. See `PENDING-DEPLOY-2026-12-12.md`.
- GPU: generating unloads the chat model; Share GPU keeps it but is slower and limited to free VRAM. Do not start sd-server, POST `/api/start`, or open Images while the user games.
- `lms` with Bionic closed starts a headless Bionic that blocks the app. The Images server calls `lms`, so never POST `/api/start` to a running server while Bionic is closed.
- Docs tell you to pass `--linear-type dit=i8`, `--attn-type ...sage|sol`, `cache_mode spectrum`: kit's sd-server launch passes none of them (images.rs:537-548). Those speedups are not wired and nothing is measured for them (C).
- Webm output is silent. Sound needs `output_format` `mp4` (needs FFmpeg on PATH) or `avi`; the page passes it from `defaults.output_format` (app.js:760) (C). FFmpeg on PATH was not checked (U).
- Frame rules: Wan 4n+1, LTX 8n+1, MiniMax 17n+5 (24 fps fixed). Sizes multiples of 32.
- A job over 20 minutes loses its protection from the idle/leave stop (images.rs:33); long LTX or MiniMax clips can hit it.
- Stale statements: `docs\speed-options.md:13-15` shows Wan, LTX, MiniMax as TBD (Wan is measured above); `docs\minimax-h3.md` section 2 "Missing files to download" (all four are now on disk) and entry B id `hyperflow-h3-flash-ref2va-q4` (live id has no `-q4`); `docs\ltx-2.5.md` "Download status check (2026-12-11)" (Q3 whole, Q4 re-downloading); `skills\images\SKILL.md` model table lacks both MiniMax entries and says Wan is just "slower"; `apps\bionic\data\local-ai\bionic.md:365-377` lists only 3 models.
- `sd-server-api.md` and `sd-server-README.md` are for commit 8dfbec8 only; a newer sd-server build may change recipes and slots.

## How to change it safely
- Who: Claude owns kit, `ui\`, `models.json`, downloads. Qwen/Gemma may only suggest prompts or settings (images skill).
- Add a model: follow `image-gen\README.md` "Add a model". Download into `models\`, hard-link existing LM Studio files (`New-Item -ItemType HardLink`, zero extra disk), add the `models.json` entry, add the encoder name to `chat-models.js` `hide`, then ask the user to test one generation.
- Edit `ui\` files with the Images page closed; reload the page. Back up first (D5 backups are in the temp scratchpad, see `atlas/mods-and-ui.md`).
- Replacing `kit.exe` while the Images server runs fails (file in use): stop PID of `kit.exe --images` first, and ask the user. Test without the GPU with `GET /api/state` and `/api/sessions` using the token from the user's own shell, never printing it (README "Test without the GPU").
- Verify downloads by size first, then `Get-FileHash` in PowerShell when the user is idle (hashing 10-16 GB files is heavy disk work; do not use `sha256sum` in headless shells).

## See also
`atlas/mods-and-ui.md` (images.js, theme/Aurora styling of the page), `atlas/kit-and-mcp.md` (kit), `atlas/engine-and-cache.md` (chat model reload), `atlas/opti-loader-and-pc.md` (Opti-Loader protects kit.exe, treats sd-server as an AI app). Deep docs: `C:\Users\Huntress\.lmstudio\image-gen\README.md`, `docs\ltx-2.5.md`, `docs\minimax-h3.md`, `docs\speed-options.md`, `docs\wan22-fast.md`, `docs\sd-server-api.md`; skill `C:\Users\Huntress\.lmstudio\skills\images\SKILL.md`.
