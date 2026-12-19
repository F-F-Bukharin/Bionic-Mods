# Skills, prompts, offline docs and memory
Owner: Gemini (skills, prompt text, docs, memory content). Claude owns the loaders (`skills-list.js`, `skill-picker.js`, qwen-kit). · Last verified: 2026-12-12 · Sources: skills\*\SKILL.md front matter, `qwen-4-optimal.json`, `model.yaml`, `master-prompt.md`, `data\local-ai\README.md`, `bionic.md`, research-memory.md, directory listings

TL;DR: Qwen's behaviour comes from three layers: Bionic's built-in skills (read-only), one system prompt, and 15 user skills in `.lmstudio\skills\`. Offline docs sit in `apps\bionic\data\`.
The trap: the system prompt exists in 3 copies plus a Gemini draft and they have drifted (see Traps). Also `skills-list.js` (the "/" picker) lists only 11 of 15 skills.

## Where
| Path | What |
|---|---|
| `C:\Users\Huntress\.lmstudio\skills\<name>\SKILL.md` | Qwen's global skills (15), table below |
| `C:\Users\Huntress\.lmstudio\hub\skills\` and `...\apps\bionic\hub\skills\` | Both empty (M) |
| `C:\Users\Huntress\.lmstudio\apps\bionic\.internal\skills\` | Bionic built-in skills, read-only, `manifest.json` holds hashes [volatile] |
| `C:\Users\Huntress\.lmstudio\apps\bionic\.internal\user-concrete-model-default-config\local\qwen-4-optimal.json` | Saved settings of the model entry; field `llm.prediction.systemPrompt` |
| `C:\Users\Huntress\.lmstudio\hub\models\local\qwen-4-optimal\model.yaml` | Hub entry: prompt copy, `config:` load block, template override, reasoning-effort field |
| `C:\Users\Huntress\.lmstudio\apps\bionic\data\local-ai\master-prompt.md` | Readable copy of the system prompt (+ `.bak`) |
| `C:\Users\Huntress\.gemini\antigravity\scratch\qwen4-master-prompt\qwen4-optimal.md` | Gemini's working draft of the prompt |
| `C:\Users\Huntress\.lmstudio\apps\bionic\data\` | Offline docs: `local-ai\`, `design-guide\`, `kiwix\` |
| `C:\Users\Huntress\.lmstudio\apps\bionic\projects\<id>\workspace\MEMORY.md` | Per-project memory files |
| `C:\Users\Huntress\.lmstudio\apps\bionic\Bionic's Mods\skills-list.js` | Generated list behind the "/" picker (Claude regenerates it) |

## How it works
1. A skill is a folder whose name equals `name:` in the SKILL.md front matter. Qwen loads it when the description fits, or when the user types `@name` or `/name` (C, bionic.md "Skills").
2. The system prompt tells Qwen: a `/name` token means "load `skills\<name>\SKILL.md` now" (M, master-prompt.md lines 74-76).
3. Qwen reads docs with kit `read` (200 lines per call) after `find`; it never reads whole files.
4. Built-in skills cannot be switched off; they cost about 6,600 tokens in every chat, about 5% of the 131k window (M, PLAN.md 2026-12-06, bionic.md).
5. Install or remove global skills with `bionic_tool` `skill.install` / `skill.uninstall`; Bionic advises against hand-editing (C, bionic.md).

## Facts and numbers
### Qwen's global skills (M, front matter and line counts read 2026-12-12)
| Skill | Purpose (from front matter) | Lines | Owner |
|---|---|---:|---|
| agent-reach | Read Reddit, YouTube, X, GitHub, web pages via the agent-reach CLI | 44 | Gemini (copy synced from Claude, `.from-claude` marker) |
| bionic-mods | Write mods for Bionic's window as JS files | 28 | Gemini (written by Claude) |
| caveman | Terse reply style, fewer tokens | 22 | Gemini (copy synced from Claude, `.from-claude` marker) |
| design-guide | Look up a style in the offline design guide before designing | 37 | Gemini (written by Claude) |
| game-bugfix | Fix crashes, script errors, saves in Ren'Py/RPG Maker/Unity/Godot/HTML/Twine | 29 | Gemini |
| handoff-to-claude | Write a HANDOFF.md ticket for Claude when a bug is too hard | 28 | Gemini |
| humanizer | Strip AI writing tells from prose | 48 | Gemini (ticket G4) |
| images | Generate local images/short videos via Bionic's Images section | 39 | Gemini (ticket G2) |
| improve | Research briefly, ask the user questions, then do the work | 25 | Gemini (written by Claude) |
| local-ai | Models on this PC, Bionic, speed, offline library | 21 | Gemini (written by Claude) |
| mod-fix | Diagnose game mods that crash or break after updates | 31 | Gemini |
| offline-library | Search Kiwix ZIM libraries through kiwix-serve and the `web` tool | 64 | Gemini (ticket G10) |
| red-team | Offensive playbook for attacking the user's own weak web-facing software | 229 | Gemini (author U); has its own `MEMORY.md` (1,959 B, 16 lines) |
| story-writer | Fiction, roleplay, game dialogue | 28 | Gemini |
| super-army | Make code, games, mods or PC tasks faster; measure first | 44 | Gemini (Qwen's version, written by Claude) |
- Largest by far: red-team, 19.9 KB, about 5k tokens if fully loaded (E, chars/4). The rest are 1-4 KB (about 0.4-1k tokens each, E).
- "Owner" follows HANDOFF-for-Gemini.md: skills are Gemini's since 2026-12-11; "written by Claude" is only history.

### Bionic built-in skills (names only) [volatile]
browser-control, create-skill, documents-presentations-spreadsheets-and-graphics, file-history, gmail, google-calendar, google-drive, install-skill, introspection, lm-link, mcp-management, models, session-control, skill-management (14 folders, M).

### System prompt "Qwen 4 Optimal"
- Live file (`qwen-4-optimal.json`): 10,918 chars, 126 lines, about 2,730 tokens (E, chars/4). It is the static prefix of every chat. (M for chars)
- `master-prompt.md` equals it except one trailing newline (M, compared 2026-12-12).
- `model.yaml` copy is 11,119 chars: it has one extra sentence (about 201 chars) on the `run` tool row, saying Bionic's `shell_command` runs Git Bash (M, diff 2026-12-12). It was edited 2026-12-12 01:22 (the shell-dialect note Gemini added, per coordinator), so it is the newest.
- Gemini's draft `qwen4-optimal.md` is 11,703 chars, last written 2026-12-11 23:11, and differs from the live prompt (M).
- Which copy Bionic applies for the hub entry: see `bionic.md` "Concrete models and hub entries" (U for the prompt field specifically).

### Offline docs (`apps\bionic\data\`) (M, sizes 2026-12-12)
| File | Size | Lines |
|---|---:|---:|
| local-ai\README.md (index of data\) | 5.5 KB | 104 |
| local-ai\bionic.md (how Bionic works, traps, repair) | 34.6 KB | 500 |
| local-ai\models.md (models, measured speeds, which model for which job) | 30.0 KB | 490 |
| local-ai\optimization.md (VRAM math, quants, KV, benchmarks) | 31.5 KB | 479 |
| local-ai\master-prompt.md (+ master-prompt.md.bak 18.1 KB) | 11.0 KB | 126 |
| design-guide\01..13 (eras, brands, type, color, writing, game art, film, architecture, sounding-human) + INDEX.md | 14 files, 504 KB total (INDEX 20.7 KB) | n/a |
| kiwix\ | 53 ZIMs, 93.3 GB: Wikipedia text-only 52.7 GB, Wiktionary 14.9, iFixit 3.6, Wikibooks 3.5, MDWiki 2.3, Wikivoyage 1.1, Appropedia 0.6, 5 survival sets, freeCodeCamp 12 MB; `stack_exchange\` 8 sites 13.7 GB; `devdocs\` 32 sets 97 MB; `library.xml` | n/a |
- Read order: `local-ai\README.md` first (section map with line numbers), then `find` + `read`.

### Project memory files (size only, content is private)
| Project folder id | File | Size | Lines |
|---|---|---:|---:|
| aea19176-... | workspace\MEMORY.md | 2,460 B | 42 |
| d49037d8-... | workspace\MEMORY.md | 2,695 B | 19 |
| 635e2fda-..., cdb3e051-... | none | n/a | n/a |
- 2.5 KB is about 650 tokens (E). The 42-line one is over the recommended 20-line cap below.

### Memory design recommendation (E, research 2026-12-12)
Research: `C:\Users\Huntress\AppData\Local\Temp\claude\s\156078826145\scratchpad\qwen-speed\research-memory.md` (9 lookups; may be cleaned up with the session).
```
MEMORY.md          always loaded, <=20 lines, <=500 tokens (~2 KB)
memory/<topic>.md  on demand, <=40 lines each
memory/log.md      append-only episodes, never loaded
```
- MEMORY.md holds at most 10 imperative rules (`- [3] Never X; use Y (why)`, [n] = times it bit us) and at most 8 index lines (`topic: when to read -> memory/topic.md`). Nothing derivable from the repo.
- Placement: `[system + tools] -> [MEMORY.md snapshot] -> [task + conversation]`. Static prefix first, snapshot read once at session start and frozen.
- All 5 agents get byte-identical text (no dates, IDs or counters inside), so any slot's llama.cpp prompt cache can serve the others. One changed token at position p re-prefills everything after p (E).
- Cost: 500 tokens is about 0.45 s of prefill once (E). Editing the top of a 30k context mid-session costs about 27 s per agent (E).
- Write rules: write only after a failed call with a non-obvious fix, a user correction, or a durable fact. Grep first; bump [n] instead of duplicating. In-session writes go to topic files or the log; MEMORY.md is rewritten between sessions by one consolidation pass.
- ICLR 2026 AGENTS.md study: LLM-written context files lowered task success 0.5-2 points and raised cost 20-23%; human-written ones gave about +4 points (C, arxiv 2602.11988). So Qwen should not auto-write MEMORY.md freely; keep it short and human-reviewed.
- Never inject retrieved memory per turn ahead of the conversation (breaks the cache). Verify: turn-2 `timings.cache_n` should cover nearly the whole prompt.
- Status: a recommendation only. Not applied to any project (M: the two existing MEMORY.md files do not follow it).

### Claude Teaches (planned)
- `C:\Users\Huntress\.lmstudio\skills\claude-teaches\` does not exist, so `LESSONS.md` does not exist either (M, checked 2026-12-12). No spec file or ticket mentions it (M, grep over atlas, tickets, handoff, scratchpads).

## Traps
- **Prompt drift:** 4 copies (JSON, model.yaml, master-prompt.md, Gemini draft). Edit one, update all; Gemini's rule: never change live configs unless the user asked in the current message.
- **Stale numbers in the prompt:** it says "Per helper: 64k max context" (master-prompt.md line 70). qwen-kit now caps helpers by count: 1 = 64k, 2 = 44k, 3 = 29k, 4 = 22k (M, `agents.rs` `cap_for`). It has no mention of the Agents panel Ping button (ticket G7).
- **Stale skill lists:** prompt table lists 11 skills; `skills-list.js` (generated 2026-12-11 20:33) lists 11; the folder has 15. Missing in both: humanizer, images, offline-library, red-team. `bionic.md` "Global skills installed here" lists 10.
- **Wrong pointer:** the `local-ai` skill says "README.md ... in the data folder"; the file is `data\local-ai\README.md` (there is no `data\README.md`).
- **Stale hint:** prompt line 41 says "humanizer skill if installed"; it is installed now.
- Skill folder name must equal `name:` (kebab-case, 1-63 chars) or the skill will not load (C).
- Synced skills (agent-reach, caveman) carry `.from-claude` markers; whether a sync can overwrite Gemini's edits is not verified (U).
- Never quote chat or project memory text into cards; sizes and counts only.

## How to change it safely
- Skills, prompt text, docs, memory design: Gemini edits; Claude sends tickets. Use `skill.install` or the scratchpad route for global skills.
- Prompt or `model.yaml` edits: close Bionic first (it keeps files in memory and may overwrite), back up the file (`.bak`), edit all copies, only when the user asked in the current message. Takes effect at the next model load.
- After skills change, Claude regenerates `Bionic's Mods\skills-list.js`; the user presses Ctrl+R in Bionic.
- Verify: `find` the skill name in `skills-list.js`; check `wc -c` of each prompt copy.

## See also
- `atlas/collaboration.md` (who owns what, tickets), `atlas/opti-loader-and-pc.md`
- `C:\Users\Huntress\.lmstudio\apps\bionic\data\local-ai\bionic.md` (Skills, Concrete models and hub entries), `optimization.md`
- `C:\Users\Huntress\.lmstudio\HANDOFF-for-Gemini.md`, `TICKETS-for-Gemini.md` (G1-G7)
