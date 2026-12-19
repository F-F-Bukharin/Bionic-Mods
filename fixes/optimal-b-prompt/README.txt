Qwen 4 Optimal-B: system prompt + Library listing (prepared 2026-12-19, NOT applied)

Apply (Bionic closed):
  powershell -NoProfile -ExecutionPolicy Bypass -File "C:\Users\Huntress\.lmstudio\archive\optimal-b-prompt-2026-12-19\apply.ps1"
Dry run (any time, writes only work\):   ... apply.ps1 -Check
Post-check (any time, read-only):        ... apply.ps1 -Verify
Refresh only the Library mod (Bionic may run; then Ctrl+R):  ... apply.ps1 -SkipPrompt
Undo:                                    ... undo.ps1

Files
  common.ps1                    shared constants, exact edit text, helpers
  apply.ps1 / undo.ps1          install / remove (backups in backup\)
  verify-prompt.js              Node comparison: yaml string == sidecar string == .md text
  library-external.template.js  the Library mod; apply fills in the data and writes Bionic's Mods\library-external.js
  work\                         previews written by -Check (safe to delete)

Why a patch: Bionic has no per-model system prompt for External API models. external-api-models.json is a strict
schema (an extra key makes Bionic reject the whole file), and user-concrete-model-default-config only exists for
indexed (local) models. The two app.js edits append "\n" + the text from external-api-system-prompts.json (next to
external-api-models.json, keyed by the model's name) to the system prompt, exactly as Bionic does for local models.
If a Bionic update replaces app.js, the prompt simply stops being sent; nothing breaks. Re-run apply.ps1 after any
other tool rewrites app.js from an old copy.
