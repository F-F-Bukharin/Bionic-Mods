# kit: tools and helper agents for a local Qwen

kit is one small program (`kit.exe`, Windows, no install, no dependencies). It's an MCP server that gives a local model in Bionic or LM Studio these tools:

- **read, find, write**: files. `write` keeps a backup of every file it changes.
- **run**: PowerShell commands.
- **web**: search, or read a page.
- **pc**: date and time, RAM, GPU, disks.
- **calc**: exact math.
- **notes**: notes kept between chats.
- **ask_user**: multiple-choice questions shown as a clickable card in Bionic (one question at a time, with "Something else"). Your answers go back as your next message.
- **agents**: up to 4 helper agents that work in parallel on the same loaded model. They share the model's 131k context pool: after a 40k reserve for you, each helper gets an equal share capped at 64k (1 helper: 64k, 2: 44k, 3: 29k, 4: 22k). Each streams its reasoning live; the panel's Ping button checks a run is still alive.

Bionic only:
- **Effort labels**: Qwen has no native medium, so Bionic shows Off / Low / High / Extra high. kit relabels them Off / Low / Medium / High everywhere Bionic shows them.
- **Agents button and panel**: a button beside the right-panel button opens a side panel where you watch each agent's thinking, tool calls and report as they happen.
- **Bionic's Mods**: a folder for small mods that Qwen (or you) write for Bionic's window.

## Setup

1. Put `kit.exe` somewhere permanent, e.g. `C:\Tools\kit\kit.exe`.
2. Add it as an MCP server in Bionic or LM Studio.
   - **LM Studio**: edit `%USERPROFILE%\.lmstudio\mcp.json`:
     ```json
     { "mcpServers": {
         "kit":   { "command": "C:\\Tools\\kit\\kit.exe", "args": ["--run"] },
         "godot": { "command": "C:\\Tools\\kit\\kit.exe", "args": ["--godot"] }
     } }
     ```
   - **Bionic**: add the same two servers in its MCP settings.
   - Leave out `--run` to stop the model running PowerShell.
   - `godot` is optional (Godot 4). kit finds Godot in Downloads, Desktop, Documents, Programs or Steam. If it doesn't, set the environment variable `KIT_GODOT` to Godot's `.exe`.
3. Load the model with **Max Concurrent Predictions = 5**: 1 for your chat plus 4 agents. Agents talk to the local server (kit starts it if it's off). The port is read from the app's settings; `KIT_LLM_PORT` overrides it.
4. Bionic only: run `kit.exe --patch-bionic` once and restart Bionic. That adds the Agents button. After a Bionic update, kit puts the button back by itself the next time Bionic starts it. `kit.exe --unpatch-bionic` removes it.
5. Optional: copy the `skills` folder's contents into `%USERPROFILE%\.lmstudio\skills`.
   - `super-army` teaches the model to optimize things and to use the agents.
   - `bionic-mods` teaches it to write Bionic mods.
   - `improve`: tell it what to improve; it researches briefly, asks you a few questions, then does the work.

## How the agents work

- The model calls `agents` with 1-4 tasks. That returns at once: the agents work in the background while the model does its own part. Then it calls `agents_wait` to collect their reports.
- `effort`: `low` is the default and fastest. Use `medium` or `high` for code, math or pixel art.
- `names`: a short name for each agent.
- An agent only gets another tool server (aseprite, godot, ...) or a skill if its task mentions it by name, or if it's listed in `use`. That keeps each agent's prompt small.
- An agent can stop and ask the coordinator a question (`ask_lead`). The coordinator answers by starting it again.
- Every run is logged to `%LOCALAPPDATA%\qwen-kit\agents\`.

## Notes

- Works best with a model trained for tool use, like Qwen 3.5/4 or similar.
- Tested on Windows 11 with Bionic and Qwen4-35B-A3B on an RTX 5080.
- The source is in `source\`. Build it with `cargo build --release` (Rust, no dependencies).
