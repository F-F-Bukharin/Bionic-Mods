# Basalt backend for the helper agents (source 2026-12-18; deployed bin\kit.exe has the first version only)

`src/basalt.rs` lets the helper agents and the Agents panel use a Basalt server (127.0.0.1:8080) instead of Bionic's
1235. The hooks are applied in `src/agents.rs` (`port()`, `loaded_model()`, `ModelWatch::poll`, `Limits`) and
`src/images.rs` (the gpu.js ticker).

## The switch
`%USERPROFILE%\.lmstudio\basalt\kit-use-basalt.txt`, owned by the launchers (`start-basalt.ps1`, `basalt-tune.ps1`):
created once `/health` says `loaded: true`, deleted when Basalt exits (try/finally, Ctrl+C too).
- first plain line = port (default 8080); `lead=other` = the lead chat is not on Basalt (all slots go to helpers; without
  it the lead keeps one slot, which is the safe default: a helper that took the lead's slot would queue its next turn).
  Env for the launchers: `KIT_BASALT_LEAD=other`, `KIT_BASALT_SLOTS=16`.
- File there but Basalt not answering `/props` (a closed window, a crash): `basalt::active_port()` is None, so
  `agents::port()` falls back to Bionic's server (1235). The verdict is kept 2 s (answering) / 3 s (not), probes use
  `http::get_quick` (0.5 s connect, 1 s read). `KIT_LLM_PORT` still wins over everything.

## Limits on Basalt (`Limits::basalt`, `cap_for_basalt`)
- slots = `/props` `total_slots`; helpers = slots - 1 with the lead on Basalt, all slots otherwise; at most
  `MAX_HELPERS` = 15 (a 16-slot start = the lead + 15).
- Basalt's KV pool is elastic and every slot reaches the whole context, so a helper's context is its share of the free pool,
  not llama.cpp's pool/N: `(ceiling - used - lead reserve 40,960) / n`, at most the context and 131,072, rounded down to 1k.
  `ceiling` and `used` = `/metrics` `live.kv.capacity_tokens` / `used_tokens` (read per poll, 2 small GETs: `/props` + `/metrics`;
  the ceiling is also `/v1/status` `context.elastic_kv_ceiling`). 16 slots: 1 helper 128k, 7 helpers 100k, 15 helpers 46k.
  No ceiling reported = the pool is taken as one context (safe).
- The panel gets it through `agents\gpu.js`: `engine`, `label`, `ctx`, `ceiling`, `kvUsed`, `lead`, `helpers`, `cap`.

## Notes
- Effort: `api_effort` sends none/low/high/xhigh; Basalt takes all four.
- No API key support: the launchers run without `--api-key`. If one is added later, `http::stream` needs a header.
- Tests: `cargo test basalt::` and `cargo test agents::tests::basalt`; panel: `perf-sandbox-basalt.test.js` (archive\pre-optimize-2026-12-12\tests).
- Undo: set the switch file aside (no restart); or delete `src/basalt.rs`, remove `mod basalt;` from main.rs (backups in
  `C:\Users\Huntress\.lmstudio\archive\basalt-integration-2026-12-18\` and `...\agents-basalt16-2026-12-18\`).

## Basalt on demand: `kit --basalt` (src/gate.rs, source 2026-12-18, not deployed)
A gate on 127.0.0.1:8080 (Bionic's baseUrl, unchanged) that starts Basalt on 8081 at the first chat request (unloading
Bionic's idle llama.cpp models with lms, as Images does), proxies byte for byte, and stops it after KIT_BASALT_IDLE_MIN
(10) idle minutes, loading Bionic's models back. It owns kit-use-basalt.txt (naming 8080) while its Basalt runs.
`/v1/models` and `/health` answer without starting it; `/gate/status`, `POST /gate/start`, `POST /gate/stop`.
Log `basalt\gate.log`, Basalt output `basalt\gate-basalt.log`. Switches: see the header of src/gate.rs.
While the gate runs, start-basalt.ps1 can't bind 8080: stop the gate first (or run the launcher with another port).
Tests: `cargo test gate::` (a fake Basalt = this test binary re-run with the ignored `gate::tests::fake_basalt`).
