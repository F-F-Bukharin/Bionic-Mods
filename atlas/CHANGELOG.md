# Atlas changelog (append-only, newest at the bottom; don't load by default)

Format: `YYYY-MM-DD · who · card · what changed`

2026-12-12 · Claude · all · Atlas created: INDEX, card format, 10 cards mapped by 5 read-only scouts and checked against live files.
2026-12-12 · Claude · kit-and-mcp, mods-and-ui · Credited the env:{} fix to Gemini; recorded who starts kit --images; D5 backups copied to `archive\d5-aurora-pre-backup-2026-12-12\`.
2026-12-12 · Claude · FINDINGS-2026-12-12.md · Stale docs by owner, re-measured log numbers, open questions.
2026-12-12 · Claude · mods-and-ui, kit-and-mcp · skills-list.js regenerated (15 skills; generator in qwen-kit\tools); DESIGN.md documents Aurora; kit source comments fixed (not yet built).
2026-12-12 · Claude · PENDING-DEPLOY-2026-12-12.md (new), INDEX, kit-and-mcp, images, mods-and-ui, opti-loader-and-pc · Feature/optimization round: 5 builders, 3 independent reviews, review fixes; ledger of switches, rollback and deploy order; PENDING notes in each card's Traps.
2026-12-18 · Claude · apps\bionic\external-api-models.json, qwen-kit src\basalt.rs + main.rs (mod line) + BASALT-HOOK.md · Basalt (127.0.0.1:8080) added as a Bionic external API model (enabled, CONSENT left false for the user); kit Basalt backend written, agents.rs hook pending. Backups: archive\basalt-integration-2026-12-18.
2026-12-18 · Claude · apps\bionic\external-api-models.json (Basalt maxContextLength 229376 = 262144-32768), basalt\start-basalt.ps1 (Qwen 4 Optimal sampling flags), renderer main_window.js.basalt-local-patched prepared (externalApi -> Local tab, not applied) · Backups+undo: archive\basalt-stock-2026-12-18.
2026-12-18 · Claude · qwen-kit src\agents.rs + basalt.rs + images.rs + bionic_panel.js, BASALT-HOOK.md, basalt\start-basalt.ps1 (+ basalt-tune.next.ps1 new), tests\perf-sandbox-basalt.test.js · Helpers/panel dynamic up to 16 slots (MAX_HELPERS 15); Basalt limits from /props + /metrics (elastic KV), launchers own kit-use-basalt.txt, kit falls back to Bionic's 1235 when Basalt is down. Source only, not built/deployed. Backups: archive\agents-basalt16-2026-12-18.
2026-12-18 · Claude · qwen-kit src\gate.rs (new: `kit --basalt`, Basalt on demand behind Bionic's 127.0.0.1:8080), images.rs (helpers shared, unload/restore log param, KIT_IMAGES_BASALTCHECK), main.rs (--basalt), BASALT-HOOK.md · Source only, tests pass with a fake Basalt; not built/deployed, autostart not registered. Backups: archive\basalt-gate-2026-12-18.
