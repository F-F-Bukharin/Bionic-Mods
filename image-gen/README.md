# image-gen: Bionic's Images section

Local image and video generation inside Bionic, as a chat-like page under the "Images" section of the sidebar. Everything runs on this PC.

## Parts

| Part | Where | What it does |
|---|---|---|
| Images server | `kit.exe --images` (qwen-kit, `src\images.rs`) | Serves the page on `http://127.0.0.1:7860`, stores sessions, starts and stops sd-server, frees the GPU |
| Generator | `runtime\sd-server.exe` (stable-diffusion.cpp, commit 8dfbec8, CUDA 12) | Runs the models; started on demand on `127.0.0.1:7861` |
| Page | `ui\index.html`, `ui\app.js`, `ui\app.css` | The chat-style UI shown inside Bionic (plain files, edit freely) |
| Sidebar mod | `..\apps\bionic\Bionic's Mods\images.js` | Adds the Images section and the page overlay to Bionic's window |
| Model list | `models.json` | The models the page offers, edited by hand |
| Chat filter lists | `chat-models.js` | Which entries Bionic's chat model pickers hide (image, video and audio models) |
| Models | `models\diffusion_models`, `models\text_encoders`, `models\vae` | sd-server finds files by these folder names |
| Sessions | `sessions\<id>\session.json` + `0001.png`, `0002.webm`... | One folder per image session; deleted ones go to `trash\` |
| Docs | `docs\sd-server-api.md`, `docs\sd-server-README.md`, `docs\recipe-*.json` | sd-server's own docs for this build |
| Logs | `images.log` (server), `sd-server.log` (generator) | First place to look when something fails |

## How a generation runs

1. The page calls `POST /api/start`. If sd-server isn't running, the server:
   - unloads the idle chat model with `lms unload` (unless "Share GPU" is on);
   - starts sd-server with `--offload-to-cpu`. Weights wait in RAM and visit the GPU one stage at a time: text encoder, then diffusion, then VAE.
2. The page sends the job through the proxy `/sd/sdcpp/v1/img_gen` (or `vid_gen`) and polls `/sd/sdcpp/v1/jobs/<id>` for the progress and live preview.
3. When the job completes, the page calls `POST /api/save`, which writes the file into the session.
4. sd-server stops 15 s after you leave the page, or after 5 idle minutes. The chat model is then loaded back with its identifier and slots (`lms load <key> -y --identifier <id> --parallel <n>`).
   - Never with `--context-length`: that turns llama.cpp's fit off and loads 0 layers on the GPU.

`lms` only runs while llama-server or Bionic is running. `lms` with Bionic closed starts a headless Bionic that blocks the app from opening.

**Share GPU mode** keeps the chat model loaded. sd-server then gets only the free VRAM (`--max-vram 0`) and streams weights from RAM, which is slower.

## Security

- Listens on 127.0.0.1 only.
- Every data call needs the token in `token.js`. A new token is made each time the server starts. Send it as the `X-Kit-Token` header, or `?token=` on media URLs.
- Web pages can't read `token.js`; Bionic's window (a local file page) can.
- sd-server has its own random key (`.sdkey`), which only the Images server knows.

## Server API (port 7860)

| Call | Does |
|---|---|
| `GET /` and `/ui/<file>` | The page (no token needed) |
| `GET /api/state` | `{server:{running, shared, unloaded}, registry:<models.json>}` |
| `POST /api/start {"shared":bool}` | Start sd-server (frees the GPU first unless shared) |
| `POST /api/stop` | Stop sd-server, load the chat model back |
| `/api/leave` | The page was left: stop in 15 s unless used again |
| `GET /api/sessions` | `[{id, title, updated, count, cover}]`, newest first |
| `POST /api/sessions {"title":""}` | New session, returns `{id}` |
| `GET /api/session/<id>` | The session with its items |
| `POST /api/session/<id> {"title":"..."}` | Rename |
| `DELETE /api/session/<id>` | Move to `trash\` |
| `POST /api/save {session, job, item}` | Store a finished job's media and settings |
| `GET /media/<session>/<file>` | A stored image or video (byte ranges supported) |
| `GET /sidebar.js` | `window.__kitImages = {sessions:[...]}` for Bionic's sidebar |
| `/sd/sdcpp/v1/...` | Proxy to sd-server's native API (see `docs\sd-server-api.md`) |

## Add a model

1. Find out whether this sd-server build supports it: read `docs\sd-server-README.md` and the recipe list. With the server running, `GET /sd/sdcpp/v1/recipes` (with the token) lists every recipe and its slots.
2. Download the files the recipe's slots need into `models\diffusion_models`, `models\text_encoders` and `models\vae`.
   - A text encoder already in LM Studio's `models` folder can be hard-linked instead of copied (no extra disk space): `New-Item -ItemType HardLink -Path <new> -Target <existing>`.
   - Prefer GGUF quants that fit 16 GB of VRAM, about 4-6 GB for the diffusion model.
3. Add an entry to `models.json`: `id`, `name`, `kind` (`image` or `video`), `recipe`, `files` (slot to path relative to `models\`), and `defaults`.
4. Test the new entry by generating with it once; check `sd-server.log` if it fails.
5. If the model's text encoder appears in Bionic's chat model picker, add its name to `hide` in `chat-models.js`.

Video recipes have frame rules: Wan rounds frames up to 4n+1, LTX to 8n+1.

## Test without the GPU

```powershell
$t = (Get-Content "$env:USERPROFILE\.lmstudio\image-gen\token.js") -replace '.*"(\w+)".*','$1'
curl.exe -s -H "X-Kit-Token: $t" http://127.0.0.1:7860/api/state
curl.exe -s -H "X-Kit-Token: $t" http://127.0.0.1:7860/api/sessions
```

A real generation unloads the chat model and takes the GPU. Ask the user before running one if they're gaming or using Qwen.

## Start at sign-in

`kit.exe --images` should run in the background from sign-in:

```
conhost.exe --headless "<path>\kit.exe" --images
```

Only one copy runs: a second one finds port 7860 taken and exits. Opti-Loader treats `sd-server.exe` as an AI app and protects `kit.exe` (its `config.txt` `[ai]` and `[ai-protect]`).

## Troubleshooting

| Symptom | Check |
|---|---|
| Sidebar says "Image server not running" | Is `kit.exe --images` running? Start it with the line above |
| "your chat model is answering" | Qwen is busy; wait, or turn on Share GPU |
| Start fails | `sd-server.log`; the paths in `models.json` must exist under `models\` |
| Slow generations | Share GPU is on, or another app holds VRAM; check Task Manager's GPU memory |
| Chat model didn't come back | `images.log` shows the `lms load` result; load it in Bionic by hand |
