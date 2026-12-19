# Bionic Atlas — start here

Shared map of how Bionic (LM Studio's agent app running Qwen 4 Optimal locally) works on this PC. Readers: Claude, Gemini, Qwen. Read this file, then open only the card you need.

## Rules (always apply)
1. Never run `lms` while Bionic is closed (it starts a hidden headless Bionic). Never `lms load --context-length`.
2. Never type into, clear or send in Bionic's chat box during tests.
3. Never open `credentials\`, never print tokens, keys or llama-server's `--api-key`. Never quote chat text from conversations, projects or server-logs.
4. No heavy GPU/CPU work (model loads, benchmarks, builds) while the user games — ask first.
5. Don't change live configs (model.yaml, system prompts, Bionic settings) unless the user asked in the current message. Close Bionic before editing its files; back up first.
6. Report measured numbers only; tag facts (M) measured, (C) docs/source, (E) estimate, (U) unverified.
7. Stay in your lane: Gemini = skills, prompts, writing/memory content. Claude = software (kit, image-gen, Opti-Loader, mod code, engine/harness config). Cross-lane changes go as tickets.

## Cards
| Card | Read it when |
|---|---|
| `bionic-app.md` | The app itself: install, processes, settings, lms, built-in skills, shell reviewer |
| `data-map.md` | Where any state/file lives under `.lmstudio`, sizes, what is private |
| `models-and-loading.md` | Hub entries, model.yaml, load flags, effort levels, chat template, speeds |
| `engine-and-cache.md` | llama-server slots, KV pool, prompt cache, server-logs, measured costs, speed levers |
| `kit-and-mcp.md` | qwen-kit tools, helper agents, renderer patch, MCP servers (ng-mcp.json) |
| `mods-and-ui.md` | Bionic's Mods, themes (/theme), skill picker, Agents panel |
| `images.md` | Images section: kit --images, sd-server, image/video models, status |
| `skills-and-prompts.md` | Qwen's skills, system prompt, offline docs, memory design |
| `opti-loader-and-pc.md` | Opti-Loader tray app, hardware, autostart, env vars, registry trap |
| `collaboration.md` | Who owns what, tickets, handoffs, to-do board |
| `PENDING-DEPLOY-2026-12-12.md` | Source changed but not built/deployed yet: switches, rollback, deploy order |

Deep manual (more detail than the cards): `apps\bionic\data\local-ai\bionic.md` — partly stale; see `FINDINGS-2026-12-12.md` for what's wrong in it and the open questions.

## Keeping it true
- Edit only cards in your lane (the card's `Owner:` line). Update `Last verified:` when you check a card against live files.
- Log every change, one line, in `CHANGELOG.md` (append-only; never loaded by default).
- Card format: `_CARD-FORMAT.md`.
