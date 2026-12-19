//! Optional Basalt backend for the helper agents (Basalt: github.com/jesdga95/basalt, an OpenAI-compatible server).
//! Off by default. On while the switch file `%USERPROFILE%\.lmstudio\basalt\kit-use-basalt.txt` exists. The launchers
//! (start-basalt.ps1, basalt-tune.ps1) own it: they create it once Basalt's /health says `loaded` and delete it when
//! Basalt exits. Its first line that is not blank or `#` holds the port (default 8080); `lead=other` says the lead chat
//! is not on Basalt (all slots go to helpers; without it the lead keeps one slot). The next `agents` call sees a change
//! (one small file read, no restart). KIT_LLM_PORT still wins.
//! If the file is left behind (a window closed, a crash) and Basalt does not answer /props, kit falls back to
//! Bionic's own server: `active_port` is None then.
//! kit never starts Basalt: the user does. Basalt has no LM Studio routes (/api/v0, /api/v1), so the model and the
//! limits come from its /v1/models, /props (model, slots, context) and /metrics (the elastic KV pool: its ceiling and
//! the tokens the running requests hold). Hooks into agents.rs: see BASALT-HOOK.md.

use crate::http;
use crate::json::{self, Json};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const DEFAULT_PORT: u16 = 8080;
pub const SWITCH: &str = r".lmstudio\basalt\kit-use-basalt.txt";

/// What the switch file says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switch {
    pub port: u16,
    /// the lead chat runs on Basalt too and keeps one slot (false with `lead=other`)
    pub lead: bool,
}

/// The switch file's content, None while it is off.
pub fn switch() -> Option<Switch> {
    let path = PathBuf::from(std::env::var_os("USERPROFILE")?).join(SWITCH);
    std::fs::read_to_string(path).ok().map(|t| parse_switch(&t))
}

/// The port the switch file names (None while it is off), whether or not Basalt answers.
pub fn port() -> Option<u16> {
    switch().map(|s| s.port)
}

fn parse_switch(text: &str) -> Switch {
    let (mut port, mut lead, mut port_line) = (DEFAULT_PORT, true, false);
    for l in text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        if let Some((k, v)) = l.split_once('=') {
            if k.trim().eq_ignore_ascii_case("lead") {
                lead = !matches!(v.trim().to_ascii_lowercase().as_str(), "other" | "elsewhere" | "off" | "no" | "false");
            }
        } else if !port_line {
            port_line = true;
            port = l.parse().ok().filter(|&p| p != 0).unwrap_or(DEFAULT_PORT);
        }
    }
    Switch { port, lead }
}

/// How the lead's own context bounds the helpers on Basalt, and what its elastic KV pool holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kv {
    /// tokens one conversation can reach (`--max-context`; every slot reaches all of it)
    pub ctx: u64,
    /// tokens all the slots hold together at most (`elastic_kv_ceiling`); 0 = not reported
    pub ceiling: u64,
    /// tokens the running requests hold now (0 = none, or not known)
    pub used: u64,
    /// the lead chat runs on this server too and keeps a slot
    pub lead: bool,
}

impl Kv {
    /// The tokens all slots share: the elastic ceiling, else one conversation's context (the safe guess when
    /// Basalt didn't report the pool).
    pub fn pool(&self) -> u64 {
        if self.ceiling > 0 { self.ceiling } else { self.ctx }
    }
}

/// What the Agents panel shows beyond the model's id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detail {
    /// the model's name for people: "Qwen4 35B-A3B abliterated"
    pub label: String,
    pub kv: Kv,
}

/// What /props and /metrics say, for the helper limits and the panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    pub id: String,
    pub slots: u64,
    pub detail: Detail,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Props {
    id: String,
    label: String,
    slots: u64,
    ctx: u64,
}

/// What kit last saw of a Basalt port. One `agents` call and the Images ticker's poll share it, so they ask once; and
/// a Basalt busy with a dozen decoding slots that misses one 1 s read isn't taken for gone (the panel would flicker
/// and a call would be sent to Bionic's server mid-run): its last good answer counts for GRACE.
#[derive(Default)]
struct Seen {
    port: u16,
    /// the last /props probe: when, and what came back (None = no usable answer)
    probe: Option<(Instant, Option<Props>)>,
    /// the last /props answer that was usable
    good: Option<(Instant, Props)>,
    /// the last /metrics pool numbers (ceiling, used)
    kv: Option<(Instant, (u64, u64))>,
}

/// One entry per port asked about (in practice one: Basalt's; tests use several).
static SEEN: Mutex<Vec<Seen>> = Mutex::new(Vec::new());

/// How long a good /props answer stands in for a probe that got none: Basalt is busy, not gone.
const GRACE: Duration = Duration::from_secs(8);

/// A probe is repeated after 2 s when it answered, 3 s when it didn't (a server that is off or loading costs the
/// caller one try, not one per call).
fn probe_ttl(answered: bool) -> Duration {
    Duration::from_secs(if answered { 2 } else { 3 })
}

fn props(port: u16) -> Option<Props> {
    props_at(port, Instant::now())
}

/// `props` as of `now` (a test moves time on by passing a later one).
fn props_at(port: u16, now: Instant) -> Option<Props> {
    let effective = |s: &Seen| {
        let got = s.probe.as_ref().and_then(|(_, g)| g.clone());
        got.or_else(|| s.good.as_ref().filter(|(at, _)| now.saturating_duration_since(*at) < GRACE).map(|(_, p)| p.clone()))
    };
    if let Some(s) = SEEN.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|s| s.port == port) {
        if let Some((at, got)) = &s.probe {
            if now.saturating_duration_since(*at) < probe_ttl(got.is_some()) {
                return effective(s);
            }
        }
    }
    // get_quick (0.5 s connect, 1 s read): this runs inside kit's 1 s gpu.js ticker, so Basalt being down must not
    // stall it. /props waits while a model loads, so that also reads as "not answering".
    let got = match http::get_quick(port, "/props") {
        Ok((200, body)) => parse_props(&body),
        _ => None,
    };
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let i = g.iter().position(|s| s.port == port).unwrap_or_else(|| {
        g.push(Seen { port, ..Seen::default() });
        g.len() - 1
    });
    let s = &mut g[i];
    if let Some(p) = &got {
        s.good = Some((now, p.clone()));
    }
    s.probe = Some((now, got));
    effective(s)
}

/// The pool numbers of this /metrics read, or (when it gave none) the last ones seen on this port within GRACE x 2.
fn kv_numbers(port: u16, got: Option<(u64, u64)>, now: Instant) -> (u64, u64) {
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = g.iter_mut().find(|s| s.port == port) else { return got.unwrap_or((0, 0)) };
    match got {
        Some(k) => {
            s.kv = Some((now, k));
            k
        }
        None => s.kv.filter(|(at, _)| now.saturating_duration_since(*at) < GRACE * 2).map_or((0, 0), |(_, k)| k),
    }
}

/// The port the helpers use: the switch file's while Basalt answers /props, else None (Basalt is down, or its file
/// is left over: the caller falls back to Bionic's server).
pub fn active_port() -> Option<u16> {
    active_for(switch())
}

fn active_for(sw: Option<Switch>) -> Option<u16> {
    let p = sw?.port;
    props(p).map(|_| p)
}

/// The model to name in requests, from GET /v1/models (never blocks on a model load). A Qwen first, as kit picks
/// on Bionic; with one model loaded Basalt serves any name, so this only matters with several.
pub fn model(port: u16) -> Result<String, String> {
    let (code, body) = http::request(port, "GET", "/v1/models", None, Duration::from_secs(5)).map_err(|e| {
        format!("Basalt isn't answering on port {port} ({e}): start it with start-basalt.ps1, or delete %USERPROFILE%\\{SWITCH} to use Bionic's model")
    })?;
    if code != 200 {
        return Err(format!("Basalt answered HTTP {code} on /v1/models"));
    }
    pick_model(&body).ok_or_else(|| "Basalt lists no usable model".into())
}

fn pick_model(body: &str) -> Option<String> {
    let j = json::parse(body).ok()?;
    let Some(Json::Arr(list)) = j.get("data") else { return None };
    let ids: Vec<&str> = list
        .iter()
        .filter(|m| m.get("status").and_then(|s| s.get("value")).and_then(Json::str) != Some("failed"))
        .filter_map(|m| m.get("id").and_then(Json::str))
        .collect();
    ids.iter().find(|i| i.to_ascii_lowercase().contains("qwen")).or(ids.first()).map(|s| s.to_string())
}

/// The model, its slots, its context and its KV pool, in two small GETs: /props (cached, see `props`) and
/// /metrics (`live.kv`: the pool's ceiling and the tokens the running requests hold). None when Basalt is off,
/// loading or asleep. `lead`: whether the lead chat keeps a slot (the switch file's `lead=`).
pub fn status(port: u16, lead: bool) -> Option<Info> {
    let p = props(port)?;
    let got = match http::get_quick(port, "/metrics") {
        Ok((200, body)) => Some(parse_metrics(&body)),
        _ => None,
    };
    let (ceiling, used) = kv_numbers(port, got, Instant::now());
    let detail = Detail { label: p.label, kv: Kv { ctx: p.ctx, ceiling, used, lead } };
    Some(Info { id: p.id, slots: p.slots, detail })
}

fn parse_props(body: &str) -> Option<Props> {
    let j = json::parse(body).ok()?;
    if matches!(j.get("is_sleeping"), Some(Json::Bool(true))) {
        return None;
    }
    let id = j.get("model_alias").and_then(Json::str).filter(|s| !s.is_empty())?.to_string();
    let slots = j.get("total_slots").and_then(Json::num).map_or(0, |n| n as u64);
    let ctx = j.get("default_generation_settings").and_then(|g| g.get("n_ctx")).and_then(Json::num).map_or(0, |n| n as u64);
    let label = j.get("model_path").and_then(Json::str).map(label_of).filter(|l| !l.is_empty()).unwrap_or_else(|| id.clone());
    Some(Props { id, label, slots, ctx })
}

/// (ceiling, used) of the KV pool from GET /metrics: `live.kv.capacity_tokens` (else `engine.elastic_kv_ceiling`)
/// and `live.kv.used_tokens`; 0 for what it doesn't say (a model without an elastic KV, or still loading).
fn parse_metrics(body: &str) -> (u64, u64) {
    let Ok(j) = json::parse(body) else { return (0, 0) };
    let num = |v: Option<&Json>| v.and_then(Json::num).map_or(0, |n| n as u64);
    let kv = j.get("live").and_then(|l| l.get("kv"));
    let cap = num(kv.and_then(|k| k.get("capacity_tokens")));
    let cap = if cap > 0 { cap } else { num(j.get("engine").and_then(|e| e.get("elastic_kv_ceiling"))) };
    (cap, num(kv.and_then(|k| k.get("used_tokens"))))
}

/// The port `kit --basalt` (the gate, gate.rs) listens on: KIT_BASALT_PORT, else 8080.
pub fn gate_port() -> u16 {
    std::env::var("KIT_BASALT_PORT").ok().and_then(|v| v.trim().parse().ok()).filter(|&p| p != 0).unwrap_or(DEFAULT_PORT)
}

/// What the gate's GET /gate/status says: the backend Bionic's external entry points at, known while Basalt itself is
/// stopped (the gate answers from its config) as well as while it runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gate {
    /// stopped, starting, running or stopping
    pub phase: String,
    /// the model name Bionic sends (the .basalt file's name)
    pub model: String,
    pub label: String,
    /// `--max-running`, `--max-context`, `--kv` of the command line it starts (or started) Basalt with; 0 / "" unknown
    pub slots: u64,
    pub ctx: u64,
    pub kv: String,
}

/// One quick GET of /gate/status (0.5 s connect; a closed port is refused at once). None when no gate answers there.
pub fn gate_status(port: u16) -> Option<Gate> {
    match http::get_quick(port, "/gate/status") {
        Ok((200, body)) => parse_gate(&body),
        _ => None,
    }
}

fn parse_gate(body: &str) -> Option<Gate> {
    let j = json::parse(body).ok()?;
    let s = |k: &str| j.get(k).and_then(Json::str).unwrap_or("").to_string();
    let n = |k: &str| j.get(k).and_then(Json::num).map_or(0, |n| n as u64);
    let phase = s("phase");
    if phase.is_empty() {
        return None; // not the gate
    }
    let model = s("model");
    let label = Some(s("label")).filter(|l| !l.is_empty()).unwrap_or_else(|| label_of(&model));
    Some(Gate { phase, model, label, slots: n("slots"), ctx: n("context"), kv: s("kv") })
}

/// Generation figures for the Agents panel's token counter: the live decode rate of all slots (tok/s) and the
/// lifetime count of generated tokens (Basalt counts a request when it ends; with a totals file it survives restarts).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gen {
    pub tok_s: f32,
    pub written: u64,
    /// requests decoding or reading their prompt now (`basalt_requests_running`): helpers plus the lead's chat
    pub running: u32,
}

/// `Gen` from GET /metrics in Prometheus text (`?format=prometheus`): a few KB of counters, scanned line by line with
/// no JSON parse (the JSON /metrics also carries request history and hardware telemetry). None when Basalt doesn't
/// answer or reports no generation counter.
pub fn generation(port: u16) -> Option<Gen> {
    match http::get_quick(port, "/metrics?format=prometheus") {
        Ok((200, body)) => parse_gen(&body),
        _ => None,
    }
}

/// Sums `basalt_decode_tokens_per_second` and `basalt_generation_tokens_total` over the models listed (one line each).
fn parse_gen(body: &str) -> Option<Gen> {
    let val = |l: &str| l.rsplit(' ').next().and_then(|x| x.parse::<f64>().ok()).filter(|x| x.is_finite() && *x >= 0.0);
    let (mut tok_s, mut written, mut seen, mut running) = (0.0f64, 0.0f64, false, 0.0f64);
    for l in body.lines() {
        if l.starts_with("basalt_generation_tokens_total") {
            if let Some(x) = val(l) {
                written += x;
                seen = true;
            }
        } else if l.starts_with("basalt_decode_tokens_per_second") {
            tok_s += val(l).unwrap_or(0.0);
        } else if l.starts_with("basalt_requests_running{") || l.starts_with("basalt_requests_running ") {
            running += val(l).unwrap_or(0.0); // not basalt_requests_running_peak
        }
    }
    seen.then_some(Gen { tok_s: tok_s as f32, written: written as u64, running: running as u32 })
}

/// `...\Qwen4-35B-A3B-abliterated-NVFP4.basalt` -> `Qwen4 35B-A3B abliterated`: the file's name without its
/// extension and quantisation, words apart, the active-parameter count (A3B) joined to the size before it.
pub(crate) fn label_of(model_path: &str) -> String {
    let file = model_path.rsplit(['\\', '/']).next().unwrap_or("");
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let quant = |t: &str| {
        let u = t.to_ascii_uppercase();
        matches!(u.as_str(), "NVFP4" | "MXFP4" | "FP4" | "FP8" | "FP16" | "BF16" | "INT4" | "INT8" | "AWQ" | "GPTQ")
            || (u.starts_with('Q') && u.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
    };
    let size = |t: &str| t.len() > 1 && t.ends_with(['B', 'b']) && t[..t.len() - 1].bytes().all(|c| c.is_ascii_digit() || c == b'.');
    let mut out = String::new();
    let mut prev = "";
    for t in stem.split('-').filter(|t| !t.is_empty() && !quant(t)) {
        if !out.is_empty() {
            let active = t.starts_with(['A', 'a']) && size(&t[1..]) && size(prev);
            out.push(if active { '-' } else { ' ' });
        }
        out.push_str(t);
        prev = t;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn switch_file_port_and_lead() {
        let s = |text| parse_switch(text);
        assert_eq!(s(""), Switch { port: DEFAULT_PORT, lead: true });
        assert_eq!(s("# Basalt\n\n 8081 \n"), Switch { port: 8081, lead: true });
        assert_eq!(s("on"), Switch { port: DEFAULT_PORT, lead: true });
        assert_eq!(s("0"), Switch { port: DEFAULT_PORT, lead: true });
        // what the launchers write: comments, the port, the optional lead line (any case, a BOM is ignored)
        assert_eq!(s("# written by start-basalt.ps1\n8080\n"), Switch { port: 8080, lead: true });
        assert_eq!(s("\u{feff}8082\r\nLead=Other\r\n"), Switch { port: 8082, lead: false });
        assert_eq!(s("lead=other\n8083"), Switch { port: 8083, lead: false });
        assert_eq!(s("8084\nlead=basalt"), Switch { port: 8084, lead: true });
        // only the first plain line is the port
        assert_eq!(s("8085\n9999"), Switch { port: 8085, lead: true });
    }

    #[test]
    fn model_from_v1_models() {
        let body = r#"{"object":"list","data":[{"id":"broken","status":{"value":"failed"}},{"id":"gemma"},{"id":"Qwen4-35B","status":{"value":"loaded"}}]}"#;
        assert_eq!(pick_model(body).as_deref(), Some("Qwen4-35B"));
        assert_eq!(pick_model(r#"{"data":[{"id":"basalt","status":{"value":"unloaded"}}]}"#).as_deref(), Some("basalt"));
        assert_eq!(pick_model(r#"{"data":[]}"#), None);
        assert_eq!(pick_model("not json"), None);
    }

    const PROPS_BODY: &str = r#"{"default_generation_settings": {"n_ctx": 262144, "params": {"temperature": 1.0}}, "total_slots": 16, "model_alias": "Qwen4-35B-A3B", "is_sleeping": false, "model_path": "C:\\Users\\Huntress\\.lmstudio\\basalt\\models\\Qwen4-35B-A3B-abliterated-NVFP4.basalt", "basalt": {"version": "0.9.0"}}"#;
    const METRICS_BODY: &str = r#"{"engine": {"model": "Qwen4-35B-A3B", "max_context": 262144, "elastic_kv_ceiling": 758528}, "live": {"state": "idle", "slots": {"total": 16, "active": 0}, "kv": {"used_tokens": 52000, "capacity_tokens": 758528}}}"#;

    #[test]
    fn status_from_props_and_metrics() {
        let p = parse_props(PROPS_BODY).unwrap();
        assert_eq!((p.id.as_str(), p.slots, p.ctx, p.label.as_str()), ("Qwen4-35B-A3B", 16, 262_144, "Qwen4 35B-A3B abliterated"));
        // asleep / no model / loading (empty alias): not usable
        assert_eq!(parse_props(r#"{"model_alias":"qwen4","is_sleeping":true}"#), None);
        assert_eq!(parse_props(r#"{"model_alias":""}"#), None);
        assert_eq!(parse_props("not json"), None);
        // no model_path: the label is the id
        assert_eq!(parse_props(r#"{"model_alias":"qwen4","total_slots":8}"#).map(|p| (p.label, p.slots, p.ctx)), Some(("qwen4".to_string(), 8, 0)));
        // the pool: live.kv, else the engine's ceiling; a model without one (or still loading) says 0
        assert_eq!(parse_metrics(METRICS_BODY), (758_528, 52_000));
        assert_eq!(parse_metrics(r#"{"engine":{"elastic_kv_ceiling":774144},"live":{"kv":{"used_tokens":0,"capacity_tokens":null}}}"#), (774_144, 0));
        assert_eq!(parse_metrics(r#"{"live":{"kv":{"used_tokens":9,"capacity_tokens":null}}}"#), (0, 9));
        assert_eq!(parse_metrics("not json"), (0, 0));
    }

    #[test]
    fn generation_figures_from_prometheus_text() {
        let body = "# HELP basalt_generation_tokens_total Number of generation tokens processed.\n\
            # TYPE basalt_generation_tokens_total counter\n\
            basalt_generation_tokens_total{model_name=\"Qwen4-35B-A3B\"} 1234567\n\
            basalt_decode_tokens_per_second{model_name=\"Qwen4-35B-A3B\"} 685.4\n\
            basalt_decode_seconds_total{model_name=\"Qwen4-35B-A3B\"} 99.5\n\
            basalt_generation_tokens_total{model_name=\"Other\"} 3\n";
        let g = parse_gen(body).unwrap();
        assert_eq!(g.written, 1_234_570);
        assert!((g.tok_s - 685.4).abs() < 0.01, "{}", g.tok_s);
        assert_eq!(parse_gen("basalt_decode_tokens_per_second{} 5\n"), None); // no counter: nothing to count
        assert_eq!(parse_gen("{\"live\":{}}"), None);
        assert_eq!(parse_gen("basalt_generation_tokens_total{} NaN\n"), None);
    }

    #[test]
    fn the_model_label_is_the_file_name_without_extension_and_quant() {
        for (path, want) in [
            (r"C:\Users\Huntress\.lmstudio\basalt\models\Qwen4-35B-A3B-abliterated-NVFP4.basalt", "Qwen4 35B-A3B abliterated"),
            ("/models/Qwen4-35B-A3B-Q4_K_M.gguf", "Qwen4 35B-A3B"),
            ("Mistral-5-Nano-FP8.basalt", "Mistral 5 Nano"),
            ("plain.basalt", "plain"),
            ("", ""),
        ] {
            assert_eq!(label_of(path), want, "{path}");
        }
    }

    #[test]
    fn gate_status_fields() {
        let body = r#"{"phase":"stopped","up":false,"pid":0,"active":0,"idleSeconds":5,"idleLimitSeconds":600,"unloaded":[],"error":null,"model":"Qwen4-35B-A3B-abliterated-NVFP4.basalt","label":"Qwen4 35B-A3B abliterated","slots":20,"context":262144,"kv":"nvfp4","port":8080,"basaltPort":8081}"#;
        let g = parse_gate(body).unwrap();
        assert_eq!((g.phase.as_str(), g.slots, g.ctx, g.kv.as_str(), g.label.as_str()), ("stopped", 20, 262_144, "nvfp4", "Qwen4 35B-A3B abliterated"));
        assert_eq!(g.model, "Qwen4-35B-A3B-abliterated-NVFP4.basalt");
        // an older gate (no capacity fields): phase and model, a label from the file name, 0 = not known
        let g = parse_gate(r#"{"phase":"starting","model":"Mistral-5-Nano-FP8.basalt"}"#).unwrap();
        assert_eq!((g.phase.as_str(), g.label.as_str(), g.slots, g.ctx), ("starting", "Mistral 5 Nano", 0, 0));
        // something else on the port (llama-server's 404 JSON, plain text): not a gate
        assert_eq!(parse_gate(r#"{"error":{"code":404}}"#), None);
        assert_eq!(parse_gate("not found"), None);
        // a closed port: None, at once
        let closed = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let t = Instant::now();
        assert_eq!(gate_status(closed), None);
        assert!(t.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn pool_is_the_ceiling_else_one_context() {
        let kv = |ctx, ceiling| Kv { ctx, ceiling, used: 0, lead: true };
        assert_eq!(kv(262_144, 758_528).pool(), 758_528);
        assert_eq!(kv(262_144, 0).pool(), 262_144);
    }

    /// A stand-in for Basalt: answers /props and /metrics with the given bodies, anything else 404.
    fn fake_basalt(props: &'static str, metrics: &'static str) -> u16 {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let (code, body) = match req.split_whitespace().nth(1) {
                    Some("/props") => ("200 OK", props),
                    Some("/metrics") => ("200 OK", metrics),
                    _ => ("404 Not Found", "{}"),
                };
                let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        port
    }

    #[test]
    fn status_reads_a_running_basalt_over_http() {
        let port = fake_basalt(PROPS_BODY, METRICS_BODY);
        let s = status(port, true).expect("the fake Basalt answers");
        assert_eq!((s.id.as_str(), s.slots), ("Qwen4-35B-A3B", 16));
        assert_eq!(s.detail.kv, Kv { ctx: 262_144, ceiling: 758_528, used: 52_000, lead: true });
        assert_eq!(s.detail.label, "Qwen4 35B-A3B abliterated");
        // the lead flag is the switch file's, not Basalt's
        assert!(!status(port, false).unwrap().detail.kv.lead);
        // the switch on and Basalt answering: its port is the active one
        assert_eq!(active_for(Some(Switch { port, lead: true })), Some(port));
    }

    /// A Basalt that can be told to stop answering (it reads the request and hangs up).
    fn switchable_basalt() -> (u16, std::sync::Arc<std::sync::atomic::AtomicBool>) {
        let l = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let up = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let flag = up.clone();
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                if !flag.load(std::sync::atomic::Ordering::SeqCst) {
                    continue;
                }
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let body = if req.contains("GET /props") { PROPS_BODY } else { METRICS_BODY };
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        (port, up)
    }

    #[test]
    fn a_busy_basalt_that_misses_a_probe_is_not_taken_for_gone() {
        use std::sync::atomic::Ordering::SeqCst;
        let (port, up) = switchable_basalt();
        let t0 = Instant::now();
        assert!(props_at(port, t0).is_some());
        up.store(false, SeqCst);
        // 5 s on: asked again and no answer, but the last good one is 5 s old: still Basalt
        assert!(props_at(port, t0 + Duration::from_secs(5)).is_some());
        // 12 s on: nothing answered for longer than GRACE: gone (kit falls back to Bionic's server)
        assert!(props_at(port, t0 + Duration::from_secs(12)).is_none());
        // it answers again: back at once (after the miss's 3 s)
        up.store(true, SeqCst);
        assert!(props_at(port, t0 + Duration::from_secs(16)).is_some());
        // the pool's numbers: a /metrics read that fails keeps the last ones for a while, then says 0
        assert_eq!(kv_numbers(port, Some((758_528, 1_000)), t0 + Duration::from_secs(16)), (758_528, 1_000));
        assert_eq!(kv_numbers(port, None, t0 + Duration::from_secs(20)), (758_528, 1_000));
        assert_eq!(kv_numbers(port, None, t0 + Duration::from_secs(40)), (0, 0));
        // a port nobody asked about has no last numbers
        assert_eq!(kv_numbers(1, None, t0), (0, 0));
    }

    #[test]
    fn a_switch_file_left_behind_with_basalt_down_falls_back() {
        // a closed port: nothing answers. The file is on, Basalt is not: no active port, and not slowly
        let closed = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let t = Instant::now();
        assert_eq!(active_for(Some(Switch { port: closed, lead: true })), None);
        assert_eq!(status(closed, true), None);
        // asked again inside the 3 s the verdict is kept: no second connect
        let t2 = Instant::now();
        assert_eq!(active_for(Some(Switch { port: closed, lead: true })), None);
        assert!(t2.elapsed() < Duration::from_millis(100), "{:?}", t2.elapsed());
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
        // the switch off: nothing to ask
        assert_eq!(active_for(None), None);
        // and the agents port is then Bionic's
        assert_eq!(crate::agents::pick_port(None, active_for(Some(Switch { port: closed, lead: true })), 1235), 1235);
    }
}
