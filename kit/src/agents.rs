//! agents: helper agents, as many as the loaded model has slots minus the lead's (see `Limits`;
//! 4 when that isn't known). Each is its own conversation with the model already
//! loaded in Bionic (its own parallel slot), with kit's read-only tools (all of them with
//! edit=true), each capped at its share of the model's context (see `cap_for`). The lead gets
//! their reports; every round is logged to %LOCALAPPDATA%\qwen-kit\agents\<time>\ so you can
//! watch how they work.

use crate::json::{self, Json};
use crate::{cut, data_dir, extras, head_tail, http, sys, State};
use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Helpers at once when the loaded model's slots aren't known, and with KIT_AGENTS_FIXED=1.
pub const MAX_AGENTS: usize = 4;
/// Most helpers at once whatever the model has (its slots, less the lead's, are clamped to this): 20 slots = the
/// lead + 19 helpers (Basalt peaks at 20 on the RTX 5080: 1,112 tok/s short, 1,163 long). Sizes the kill flags, the kill files and the log parsers' slot tables, and the panel's cards.
pub const MAX_HELPERS: usize = 19;
/// The KV pool the slots share (llm.load.contextLength) when the loaded model's isn't known, and
/// with KIT_AGENTS_FIXED=1: the 4-slot model's 131,072 tokens.
const POOL_CAP: u64 = 131_072;
/// Kept for the lead's own chat, which runs in the same pool while the helpers work.
const LEAD_RESERVE: u64 = 40_960;
/// No helper gets more than this, even alone.
const MAX_CAP: u64 = 65_536;
/// The same on Basalt, where every slot can reach the whole context (262,144): helpers rarely need more than half.
const BASALT_MAX_CAP: u64 = 131_072;
const MAX_ROUNDS: usize = 30;
const RESULT_CAP: usize = 12_000; // characters of one tool result an agent sees
const REPLY_TIMEOUT: Duration = Duration::from_secs(900);
/// What a helper's `read` returns at most before its footer, so a read result fits RESULT_CAP
/// whole (at most one more line of 2,000 characters plus the footer) instead of losing its middle
/// to head_tail.
const HELPER_READ_CAP: usize = RESULT_CAP - 2_500;
/// Output tokens of one normal round: read-only helpers / helpers that edit. One measured round
/// generated 15,960 tokens (353 s) without a cap.
const ROUND_MAXTOK: (u64, u64) = (4_096, 8_192);
/// Output tokens of the report round, which is written without reasoning (a report is under 300
/// words, about 400 tokens).
const WRAP_MAXTOK: u64 = 2_000;

/// Whether env `name` is set to exactly `v`.
fn env_is(name: &str, v: &str) -> bool {
    std::env::var_os(name).is_some_and(|x| x == v)
}

/// KIT_HELPER_MAXTOK=0: the old uncapped rounds and a report round with the run's effort.
fn helper_caps() -> bool {
    !env_is("KIT_HELPER_MAXTOK", "0")
}

/// KIT_WRAP_KEEP_TOOLS=0: the report round is sent without the tool list (as before), which
/// changes the prompt's start so the server can't reuse its cache for it.
fn wrap_keeps_tools() -> bool {
    !env_is("KIT_WRAP_KEEP_TOOLS", "0")
}

/// What the loaded model allows: how many helpers run at once, and the KV pool they share with
/// the lead's chat. `slots` is the model's parallel count, 0 when it is assumed (KIT_AGENTS_FIXED=1
/// or no live data: today's 4 helpers in 131,072 tokens). `kv` is Some on Basalt, whose KV pool is
/// elastic (every slot reaches the whole context) and has its own sizing (`cap_for_basalt`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub max: usize,
    pub pool: u64,
    pub slots: u64,
    pub kv: Option<crate::basalt::Kv>,
}

const FIXED: Limits = Limits { max: MAX_AGENTS, pool: POOL_CAP, slots: 0, kv: None };

/// What a call with a one-slot model hears: the lead keeps that slot, so no helper can run.
const ONE_SLOT: &str = "The loaded model has one slot, so helper agents can't run beside this chat.";

impl Limits {
    /// From the model's slots and KV pool, 0 meaning not known (that part stays as today). The lead
    /// keeps one slot: slots - 1 helpers, at most MAX_HELPERS; a one-slot model has none.
    fn of(slots: u64, pool: u64) -> Limits {
        let max = if slots == 0 { MAX_AGENTS } else { (slots - 1).min(MAX_HELPERS as u64) as usize };
        Limits { max, pool: if pool > 0 { pool } else { POOL_CAP }, slots, kv: None }
    }

    /// From a Basalt server: its slots (`--max-running`), less the lead's when the lead chat runs on it too
    /// (all of them when it doesn't), at most MAX_HELPERS; its KV pool as it reports it.
    fn basalt(slots: u64, kv: crate::basalt::Kv) -> Limits {
        let max = if slots == 0 { MAX_AGENTS } else { slots.saturating_sub(kv.lead as u64).min(MAX_HELPERS as u64) as usize };
        Limits { max, pool: kv.pool(), slots, kv: Some(kv) }
    }

    /// Whether the lead chat keeps one of the model's slots (always, except on Basalt with `lead=other`).
    fn lead_keeps_slot(&self) -> bool {
        self.kv.is_none_or(|k| k.lead)
    }

    /// Whether `n` tasks may start: Ok, or what the model-visible error says.
    fn check(&self, n: usize) -> Result<(), String> {
        if self.max == 0 {
            return Err(ONE_SLOT.into());
        }
        if n == 0 || n > self.max {
            let why = if self.slots > 0 { format!(": the loaded model has {} slots{}", self.slots, if self.lead_keeps_slot() { " and you use one" } else { "" }) } else { String::new() };
            return Err(format!("give 1 to {} tasks{why}", self.max));
        }
        Ok(())
    }

    /// One helper's context limits with `n` running, from the pool alone (what the tool text promises, and
    /// the fallback when the live check refuses).
    fn cap_idle(&self, n: usize) -> (u64, u64, u64) {
        match &self.kv {
            Some(kv) => cap_for_basalt(n, kv),
            None => cap_for(n, self.pool),
        }
    }

    /// The same with what is in the pool now: the lead's tokens from Bionic's log (llama.cpp), or the tokens
    /// Basalt's running requests hold. Err when the pool is too full for `n` helpers.
    fn cap(&self, n: usize, lead_tokens: u64) -> Result<(u64, u64, u64), String> {
        let Some(kv) = &self.kv else { return cap_for_live(n, lead_tokens, self.pool) };
        let c = cap_for_basalt(n, kv);
        if c.0 >= MIN_HELPER_CAP {
            return Ok(c);
        }
        Err(format!(
            "Basalt's shared KV pool is too full for {n} helper(s) (about {}k of its {}k tokens are free for them). Wait for running requests to finish, compact Lead, or spawn fewer helpers.",
            kv.pool().saturating_sub(kv.used).saturating_sub(if kv.lead { LEAD_RESERVE } else { 0 }) / 1024,
            kv.pool() / 1024
        ))
    }
}

/// The limits for a model status (None = unknown); `fixed` is KIT_AGENTS_FIXED=1.
fn limits_for(fixed: bool, st: Option<&ModelStatus>) -> Limits {
    match st {
        Some(m) if !fixed && !m.id.is_empty() => match &m.basalt {
            Some(b) => Limits::basalt(m.parallel, b.kv),
            None => Limits::of(m.parallel, m.pool),
        },
        _ => FIXED,
    }
}

/// KIT_AGENTS_FIXED=1: always 4 helpers in a 131,072-token pool, whatever the model has loaded. The Images ticker
/// then writes `"fixed":true` into agents\gpu.js and the panel shows its old fixed numbers.
pub(crate) fn agents_fixed() -> bool {
    env_is("KIT_AGENTS_FIXED", "1")
}

/// The `"gate"` part of agents\gpu.js (appended like `gpu_js_extra`): the backend `kit --basalt` serves, known while
/// Basalt is stopped too. `name` = Bionic's name for the entry ("" when none points at the gate), `ceiling` = the
/// elastic KV pool Basalt last reported (0 = not seen yet), `lead` = the lead chat keeps a slot. `helpers` and `cap`
/// are kit's own numbers for that capacity (0 when the slots aren't known), so the panel's cards match `agents`.
pub fn gate_js(g: &crate::basalt::Gate, name: &str, ceiling: u64, lead: bool) -> String {
    let kv = crate::basalt::Kv { ctx: g.ctx, ceiling, used: 0, lead };
    let lim = Limits::basalt(g.slots, kv);
    let (helpers, cap) = if g.slots > 0 { (lim.max, lim.cap_idle(lim.max.max(1)).0) } else { (0, 0) };
    format!(
        ",\"gate\":{{\"phase\":{},\"name\":{},\"model\":{},\"label\":{},\"slots\":{},\"ctx\":{},\"kv\":{},\"pool\":{},\"lead\":{lead},\"helpers\":{helpers},\"cap\":{cap}}}",
        json::quote(&g.phase),
        json::quote(name),
        json::quote(&g.model),
        json::quote(&g.label),
        g.slots,
        g.ctx,
        json::quote(&g.kv),
        kv.pool()
    )
}

/// Bionic's name for the external model entry that sends `model` to `port` ("Qwen 4 Optimal-B"), from its
/// external-api-models.json; None when no enabled entry does. Only names are read (never keys).
pub fn external_name(port: u16, model: &str) -> Option<String> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    external_name_in(&std::fs::read_to_string(home.join(r".lmstudio\apps\bionic\external-api-models.json")).ok()?, port, model)
}

fn external_name_in(text: &str, port: u16, model: &str) -> Option<String> {
    let j = json::parse(text.trim_start_matches('\u{feff}')).ok()?;
    let Some(Json::Obj(models)) = j.get("models") else { return None };
    let at = format!(":{port}");
    models
        .iter()
        .find(|(_, m)| {
            let url = m.get("baseUrl").and_then(Json::str).unwrap_or("");
            let host_port = url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or("");
            !matches!(m.get("enabled"), Some(Json::Bool(false)))
                && host_port.ends_with(&at)
                && (host_port.starts_with("127.0.0.1") || host_port.starts_with("localhost"))
                && m.get("model").and_then(Json::str).is_some_and(|x| x.eq_ignore_ascii_case(model))
        })
        .map(|(k, _)| k.clone())
}

/// The limits of the model loaded now. The Images ticker (another process, so no shared memory) already
/// asks the server every 5 s and writes the answer to agents\gpu.js; that file is the first source
/// when `poll` is None (tools/list: no request of our own). A call that starts agents passes the
/// port: it asks the server once itself (the same `ModelWatch` code, no poller) so a model loaded
/// seconds ago counts; the file is the fallback for a server that doesn't answer.
pub fn limits(poll: Option<u16>) -> Limits {
    if agents_fixed() {
        return FIXED;
    }
    let st = poll.and_then(|p| ModelWatch::default().poll(p)).filter(|m| !m.id.is_empty()).or_else(gpu_status);
    if let Some(m) = st.as_ref().filter(|m| m.basalt.is_none()) {
        note_pool(m.pool);
    }
    limits_for(false, st.as_ref())
}

/// The model status the Images ticker last wrote to agents\gpu.js, if it is at most 30 s old and
/// a model is loaded.
fn gpu_status() -> Option<ModelStatus> {
    parse_gpu_js(&std::fs::read_to_string(data_dir().join("agents").join("gpu.js")).ok()?, epoch_ms())
}

fn parse_gpu_js(raw: &str, now_ms: u64) -> Option<ModelStatus> {
    let j = json::parse(raw.trim().strip_prefix("window.__kitGpu = ")?.trim_end_matches(';')).ok()?;
    let num = |k: &str| j.get(k).and_then(Json::num).map_or(0, |n| n as u64);
    let id = j.get("loadedModel").and_then(Json::str).filter(|s| !s.is_empty())?;
    if now_ms.saturating_sub(num("updated")) > 30_000 {
        return None;
    }
    // Basalt adds its engine, its context and KV pool, and whether the lead keeps a slot (see `gpu_js_extra`)
    let basalt = (j.get("engine").and_then(Json::str) == Some("basalt")).then(|| crate::basalt::Detail {
        label: j.get("label").and_then(Json::str).unwrap_or(id).to_string(),
        kv: crate::basalt::Kv { ctx: num("ctx"), ceiling: num("ceiling"), used: num("kvUsed"), lead: !matches!(j.get("lead"), Some(Json::Bool(false))) },
    });
    Some(ModelStatus { id: id.to_string(), parallel: num("parallel"), pool: num("pool"), basalt })
}

/// The part of agents\gpu.js that only a Basalt server has, appended after "pool": its engine, name, context, the
/// KV pool's ceiling and the tokens the running requests hold, whether the lead keeps a slot, and the context one
/// helper gets with all of them running (`cap`, from `Limits`, so the panel shows kit's own number). Empty for
/// llama.cpp, so that file stays as it was.
pub fn gpu_js_extra(m: &ModelStatus) -> String {
    let Some(b) = &m.basalt else { return String::new() };
    // what a helper gets from the pool when nothing runs in it: steady, unlike the number of an `agents` call now
    let lim = Limits::basalt(m.parallel, crate::basalt::Kv { used: 0, ..b.kv });
    format!(
        ",\"engine\":\"basalt\",\"label\":{},\"ctx\":{},\"ceiling\":{},\"kvUsed\":{},\"lead\":{},\"helpers\":{},\"cap\":{}",
        json::quote(&b.label),
        b.kv.ctx,
        b.kv.ceiling,
        b.kv.used,
        b.kv.lead,
        lim.max,
        lim.cap_idle(lim.max.max(1)).0
    )
}

/// The largest KV pool seen from the model server (0 = none yet), kept for the llama-server log
/// parsers, which drop an `n_tokens` above the pool as noise.
static SEEN_POOL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn note_pool(pool: u64) {
    if pool > 0 {
        SEEN_POOL.store(pool, std::sync::atomic::Ordering::Relaxed);
    }
}

/// No `n_tokens` in the log is above this: today's pool, or a bigger one the server reported.
fn log_pool_ceiling() -> u64 {
    if agents_fixed() { POOL_CAP } else { POOL_CAP.max(SEEN_POOL.load(std::sync::atomic::Ordering::Relaxed)) }
}

/// One helper's context limits when `n` run at once in a pool of `pool` tokens: the pool minus the
/// lead's reserve, split evenly (in 131,072: 1 = 64k, 2 = 44k, 3 = 29k, 4 = 22k), rounded down to
/// 1k. Returns (cap, trim_at, final_at): past trim_at (80%) older rounds compact, past final_at
/// (87.5%) write the report without tools (skipped on a round that just compacted).
fn cap_for(n: usize, pool: u64) -> (u64, u64, u64) {
    let share = pool.saturating_sub(LEAD_RESERVE) / n.max(1) as u64;
    let cap = (share.min(MAX_CAP) / 1024) * 1024;
    (cap, cap * 4 / 5, cap * 7 / 8)
}

/// Minimum usable context per helper before refusing to launch into an almost-full KV pool.
const MIN_HELPER_CAP: u64 = 6_144;

/// Pool-aware helper context limits using Lead's actual live context tokens (`lead_tokens`, read
/// from llama-server's log). Prevents launching 4x22k helpers when Lead is already at 80-95k.
fn cap_for_live(n: usize, lead_tokens: u64, pool: u64) -> Result<(u64, u64, u64), String> {
    let reserve = LEAD_RESERVE.max(lead_tokens.saturating_add(8_192));
    let avail = pool.saturating_sub(reserve);
    let share = avail / n.max(1) as u64;
    let cap = (share.min(MAX_CAP) / 1024) * 1024;
    if cap < MIN_HELPER_CAP {
        return Err(format!(
            "Shared {}k KV pool is too full for {n} helper(s) (Lead is using ~{}k, leaving only ~{}k free). Compact Lead or open a fresh chat tab, or spawn fewer helpers.",
            pool / 1000,
            lead_tokens / 1024,
            avail / 1024
        ));
    }
    Ok((cap, cap * 4 / 5, cap * 7 / 8))
}

/// One helper's context limits on Basalt when `n` run at once, as (cap, trim_at, final_at) like `cap_for`. Basalt's
/// KV pool is elastic: every slot reaches the whole context (`kv.ctx`) and the slots draw on one pool
/// (`kv.ceiling`, less what the running requests hold now). So a helper gets its share of the free pool, less the
/// lead's reserve when the lead chat runs there too, never more than the context or BASALT_MAX_CAP, rounded down
/// to 1k. 15 helpers in the 758,528-token pool of a 16-slot start get 46k each; 7 get 98k; one gets 128k. When the
/// pool isn't reported (`ceiling` 0) the pool is taken as one context: the safe guess.
fn cap_for_basalt(n: usize, kv: &crate::basalt::Kv) -> (u64, u64, u64) {
    let (pool, held) = if kv.ceiling > 0 { (kv.ceiling, kv.used) } else { (kv.pool(), 0) };
    let ctx = if kv.ctx > 0 { kv.ctx } else { BASALT_MAX_CAP };
    let reserve = if kv.lead { LEAD_RESERVE } else { 0 };
    let share = pool.saturating_sub(held).saturating_sub(reserve) / n.max(1) as u64;
    let cap = (share.min(ctx).min(BASALT_MAX_CAP) / 1024) * 1024;
    (cap, cap * 4 / 5, cap * 7 / 8)
}

/// The model-visible limit text of the `agents` tool, as (head, context, tasks): "Start up to N
/// helper agents (...)", "(64k alone, ...)", "1-N self-contained tasks". Without live numbers it is
/// today's text, word for word.
fn tool_text(lim: Limits) -> (String, String, String) {
    if lim.slots == 0 {
        let c = |n| cap_for(n, lim.pool).0 / 1024;
        return (
            format!("Start up to {} helper agents ({} is fastest: the model has {} slots and you use one)", lim.max, lim.max - 1, lim.max),
            format!("({}k alone, less when several share the model: {} get {}k each)", c(1), lim.max, c(lim.max)),
            format!("1-{} self-contained tasks", lim.max),
        );
    }
    let alone = lim.cap_idle(1).0 / 1024;
    // "the model has 16 slots and you use one"; on Basalt with the lead elsewhere, "the model has 16 slots"
    let slots = format!("{} slot{}{}", lim.slots, if lim.slots == 1 { "" } else { "s" }, if lim.lead_keeps_slot() { " and you use one" } else { "" });
    match lim.max {
        0 => (
            "Not usable now (the loaded model has one slot, so helper agents can't run beside this chat). Otherwise starts helper agents".to_string(),
            format!("(up to {alone}k)"),
            "1 self-contained task".to_string(),
        ),
        1 => (
            format!("Start 1 helper agent (the model has {slots})"),
            format!("({alone}k)"),
            "1 self-contained task".to_string(),
        ),
        n => (
            format!("Start up to {n} helper agents (the model has {slots})"),
            format!("({alone}k alone, less when several share the model: {n} get {}k each)", lim.cap_idle(n).0 / 1024),
            format!("1-{n} self-contained tasks"),
        ),
    }
}

/// A tools/list answer with the limit text of the `agents` tool filled in for the model loaded now
/// (the placeholders are in main.rs's AGENTS). Answers without them come back as they are.
pub fn fill_tool_text(tools: &str) -> String {
    if !tools.contains("__AGENTS_") {
        return tools.to_string();
    }
    fill_text(tools, limits(None))
}

fn fill_text(tools: &str, lim: Limits) -> String {
    let (head, ctx, tasks) = tool_text(lim);
    tools.replace("__AGENTS_HEAD__", &head).replace("__AGENTS_CTX__", &ctx).replace("__AGENTS_TASKS__", &tasks)
}

/// Per-slot kill flags (in-process) paired with kill-<run>-<idx>.sig files on disk so both
/// Lead's `agents_kill` MCP tool and Bionic's per-card ✕ button can abort a single agent mid-stream.
fn kill_flags() -> &'static [std::sync::atomic::AtomicBool; MAX_HELPERS] {
    use std::sync::atomic::AtomicBool;
    static KF: std::sync::OnceLock<[AtomicBool; MAX_HELPERS]> = std::sync::OnceLock::new();
    KF.get_or_init(|| std::array::from_fn(|_| AtomicBool::new(false)))
}

pub fn kill_signal_path(run_id: &str, idx: usize) -> PathBuf {
    data_dir().join("agents").join(format!("kill-{run_id}-{idx}.sig"))
}

/// Writes a per-agent kill signal file for `run_id` and slot `idx` (0..MAX_HELPERS).
pub fn write_kill_signal(run_id: &str, idx: usize) -> Result<(), String> {
    if !is_run_name(run_id) || idx >= MAX_HELPERS {
        return Err("invalid run id or agent slot".into());
    }
    let dir = data_dir().join("agents");
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(kill_signal_path(run_id, idx), "1").map_err(|e| format!("write kill signal: {e}"))
}

fn is_killed(run_id: &str, idx: usize) -> bool {
    if idx < MAX_HELPERS && kill_flags()[idx].load(std::sync::atomic::Ordering::SeqCst) {
        return true;
    }
    !run_id.is_empty() && kill_signal_path(run_id, idx).exists()
}

fn clear_kill_signals(run_id: &str) {
    for f in kill_flags() {
        f.store(false, std::sync::atomic::Ordering::SeqCst);
    }
    if !run_id.is_empty() {
        for i in 0..MAX_HELPERS {
            let _ = std::fs::remove_file(kill_signal_path(run_id, i));
        }
    }
}

/// Lead MCP tool `agents_kill`: terminates one running helper agent (by 1-based slot number or
/// agent name) or `"all"`, marking it `killed` (not `wrapped`) and preserving partial output.
pub fn kill_agent(target: &str) -> Result<String, String> {
    let target = target.trim();
    if target.is_empty() {
        return Err("give an agent name, slot number, or \"all\"".into());
    }
    let active = slot().0.lock().map(|g| g.active).unwrap_or(false);
    if !active {
        return Err("no agents are running right now".into());
    }
    let p = live_path();
    let raw = std::fs::read_to_string(&p).map_err(|_| "could not read live.js".to_string())?;
    let json_s = raw
        .trim()
        .strip_prefix("window.__kitAgents = ")
        .unwrap_or(raw.trim())
        .trim_end_matches(';');
    let j = json::parse(json_s).map_err(|_| "could not parse live.js".to_string())?;
    let run_id = j.get("run").and_then(Json::str).unwrap_or("").to_string();
    let names: Vec<String> = match j.get("agents") {
        Some(Json::Arr(arr)) => arr.iter().map(|a| a.get("name").and_then(Json::str).unwrap_or("?").to_string()).collect(),
        _ => Vec::new(),
    };
    let mut picks: Vec<usize> = Vec::new();
    if target.eq_ignore_ascii_case("all") {
        picks.extend(0..names.len().min(MAX_HELPERS));
    } else if let Ok(n) = target.parse::<usize>() {
        if (1..=names.len().min(MAX_HELPERS)).contains(&n) {
            picks.push(n - 1);
        }
    } else {
        let low = target.to_ascii_lowercase();
        for (i, nm) in names.iter().enumerate().take(MAX_HELPERS) {
            if nm.to_ascii_lowercase() == low || nm.to_ascii_lowercase().contains(&low) {
                picks.push(i);
            }
        }
    }
    if picks.is_empty() {
        return Err(format!("no running agent matches \"{target}\" (active: {})", names.join(", ")));
    }
    let mut hit = Vec::new();
    for idx in picks {
        kill_flags()[idx].store(true, std::sync::atomic::Ordering::SeqCst);
        if is_run_name(&run_id) {
            let _ = write_kill_signal(&run_id, idx);
        }
        hit.push(format!("#{} ({})", idx + 1, names.get(idx).map(String::as_str).unwrap_or("?")));
    }
    Ok(format!("Signaled kill for {}. It will abort promptly and mark itself Killed.", hit.join(", ")))
}

/// Signal generation bumped by Lead's `agents_compact` MCP tool to force all active helpers to
/// compact their micro-contexts before their next LLM round.
fn force_compact_state() -> &'static (std::sync::atomic::AtomicU64, std::sync::Mutex<String>) {
    static FC: std::sync::OnceLock<(std::sync::atomic::AtomicU64, std::sync::Mutex<String>)> = std::sync::OnceLock::new();
    FC.get_or_init(|| (std::sync::atomic::AtomicU64::new(0), std::sync::Mutex::new(String::new())))
}

/// Replaces all history after `[system, task]` with a helper's own self-written summary.
fn self_compact_msgs(msgs: &mut Vec<Msg>, summary: &str, count: usize) -> usize {
    if msgs.len() <= 2 {
        return 0;
    }
    let removed = msgs.len() - 2;
    msgs.truncate(2);
    let body = format!(
        "[Self-compacted context (#{count}). {removed} earlier messages cleared to save shared KV space.\n\n{}\n\nContinue from here without repeating completed reads/edits.]",
        summary.trim()
    );
    msgs.push(msg("user", &body));
    removed
}

/// Lead MCP tool `agents_compact`: signals all currently active helpers to compact on their next
/// round, or returns a compact summary of the latest finished/failed run if none are running.
pub fn compact_all(note: Option<&str>) -> Result<String, String> {
    let active = slot().0.lock().map(|g| g.active).unwrap_or(false);
    if active {
        let (counter, msg_lock) = force_compact_state();
        if let Ok(mut g) = msg_lock.lock() {
            *g = note.unwrap_or("").trim().to_string();
        }
        let next = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        return Ok(format!(
            "Signaled all running helper agents to compact their micro-contexts before their next round (compact #{next})."
        ));
    }
    // No helpers running: return a ultra-compact digest of the latest run from live.js so Lead
    // doesn't have to pull full multi-thousand-token logs into its own context.
    let p = live_path();
    let Ok(raw) = std::fs::read_to_string(&p) else {
        return Ok("No helper agents are running and no previous run log exists.".into());
    };
    let json_s = raw
        .trim()
        .strip_prefix("window.__kitAgents = ")
        .unwrap_or(raw.trim())
        .trim_end_matches(';');
    let Ok(j) = json::parse(json_s) else {
        return Ok("No helper agents are running (could not parse latest live.js).".into());
    };
    let run_id = j.get("run").and_then(Json::str).unwrap_or("?");
    let mut lines = vec![format!("No helpers running. Compact digest of last run ({run_id}):")];
    if let Some(Json::Arr(arr)) = j.get("agents") {
        for a in arr {
            let name = a.get("name").and_then(Json::str).unwrap_or("?");
            let status = a.get("status").and_then(Json::str).unwrap_or("?");
            let rounds = a.get("rounds").and_then(Json::num).unwrap_or(0.0) as u64;
            let tok = a.get("tokens").and_then(Json::num).unwrap_or(0.0) as u64;
            let rep = a.get("report").and_then(Json::str).unwrap_or("").trim();
            let note_s = if !rep.is_empty() {
                cut(rep.lines().next().unwrap_or(""), 140)
            } else {
                cut(a.get("think").and_then(Json::str).unwrap_or(""), 140)
            };
            lines.push(format!("- {name}: {status} ({rounds}r, {}k){}", tok / 1024, if note_s.is_empty() { String::new() } else { format!(" — {note_s}") }));
        }
    }
    Ok(lines.join("\n"))
}

/// Whether an error message indicates llama-server ran out of shared KV / context space.
fn is_context_oom(err: &str) -> bool {
    let low = err.to_ascii_lowercase();
    low.contains("context size") || low.contains("out of context") || (low.contains("exceed") && low.contains("context"))
}

/// Deterministically compacts `msgs[2..keep_from]` into a single concise progress digest built
/// from completed tool steps and recent reasoning — instant (<1 ms), zero extra LLM call, works
/// even when the shared 131k KV pool is full. Returns the number of collapsed messages.
fn compact_msgs(msgs: &mut Vec<Msg>, steps: &[String], last_think: &str, keep_tail: usize) -> usize {
    if msgs.len() <= 2 + keep_tail {
        return 0;
    }
    let cut = msgs.len() - keep_tail;
    let removed = cut - 2;
    let mut summary = String::from("[Auto-compacted earlier rounds to save shared KV context.\nCompleted actions so far:\n");
    let start = steps.len().saturating_sub(24);
    if steps.is_empty() {
        summary.push_str("- (none yet)\n");
    } else {
        for s in &steps[start..] {
            summary.push_str("- ");
            summary.push_str(s);
            summary.push('\n');
        }
    }
    if !last_think.trim().is_empty() {
        summary.push_str("Latest reasoning tail: ");
        summary.push_str(&tail(last_think.trim(), 450));
        summary.push('\n');
    }
    summary.push_str("Continue from here without repeating completed reads/edits.]");
    msgs.splice(2..cut, [msg("user", &summary)]);
    removed
}

const SYSTEM: &str = "You are a helper agent. A lead agent split a job and gave you one part; other helpers work on the other parts at the same time. Do only your part.\n\
Use the tools to get real facts; don't guess. Work efficiently: search before reading whole files, read only the lines you need, and stop as soon as you can answer.\n\
You have about __CAP__k tokens of context in total. Call compact(summary) after reading large files or finishing a subtask to collapse earlier rounds and keep your micro-context fast and small.\n\
When done, reply without calling tools. Give your report (under 300 words): the answer, the evidence (file paths with line numbers, URLs, command output), and anything you could not settle.";

const WRAP_UP: &str = "Stop using tools now. Write your final report: the answer, the evidence (file paths with line numbers, URLs, command output), and anything you could not settle.";

/// What a round that stopped at its max_tokens (finish_reason "length") leads to. Only with the
/// caps on (KIT_HELPER_MAXTOK is not 0) and never in the report round.
#[derive(Debug, PartialEq, Clone, Copy)]
enum Cut {
    /// not a cut round: carry on as before
    No,
    /// the first cut in a row: tell the model, run another round
    Note,
    /// a second cut in a row: stop and ask for the report
    Wrap,
}

fn cut_step(caps: bool, wrap: bool, lost: bool, cut_before: bool) -> Cut {
    match (caps && !wrap && lost, cut_before) {
        (false, _) => Cut::No,
        (true, false) => Cut::Note,
        (true, true) => Cut::Wrap,
    }
}

/// Whether a reply that stopped at its token cap (`length`) lost its action: it made no tool call,
/// or its last call has arguments cut off mid-way (a long `write`). A complete last call is fine.
fn lost_to_cap(length: bool, calls: &[(String, String, String)]) -> bool {
    length && calls.last().is_none_or(|c| !c.2.trim().is_empty() && parse_args(&c.2).is_err())
}

/// The note a cut round is answered with.
fn cut_note(max_tokens: u64) -> String {
    format!("Your last reply was cut off at {max_tokens} tokens, before you finished. Think briefly (a few lines), then call a tool. For a big file, write it in smaller parts: create it with the first part, then add the next parts with more write calls.")
}

/// Whether the report round is asked once more without the tool list: the server ignored
/// tool_choice "none", the model answered with a tool call (dropped) and no text.
fn retry_report_without_tools(wrap: bool, keep_tools: bool, retried: bool, content_empty: bool, emitted_calls: bool) -> bool {
    wrap && keep_tools && !retried && content_empty && emitted_calls
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct GitInfo {
    pub path: String,
    pub branch: String,
    pub dirty: usize,
}

/// Extracts the first Windows absolute path from a helper brief (e.g. "Worktree C:/Users/.../wt/rust")
/// so git status can be probed automatically when the agent finishes or is cut off.
fn extract_worktree_hint(text: &str) -> Option<PathBuf> {
    for raw in text.split_whitespace() {
        let tok = raw.trim_matches(|c: char| matches!(c, '"' | '\'' | '(' | ')' | '[' | ']' | ',' | ';' | '.' | '`'));
        let b = tok.as_bytes();
        if b.len() >= 4 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
            let p = PathBuf::from(tok.replace('/', "\\"));
            if p.is_dir() {
                return Some(p);
            }
            if let Some(parent) = p.parent() {
                if parent.is_dir() {
                    return Some(parent.to_path_buf());
                }
            }
        }
    }
    None
}

/// Parses `git status --porcelain -b` stdout into `(branch, dirty_file_count)`.
fn parse_git_porcelain(stdout: &str) -> Option<(String, usize)> {
    let mut lines = stdout.lines();
    let head = lines.next()?.trim();
    let rest = head.strip_prefix("## ")?;
    let branch = if let Some(b) = rest.strip_prefix("No commits yet on ") {
        b.trim().to_string()
    } else if let Some((b, _)) = rest.split_once("...") {
        b.trim().to_string()
    } else {
        rest.split(" [").next().unwrap_or(rest).trim().to_string()
    };
    if branch.is_empty() {
        return None;
    }
    let dirty = lines.filter(|l| !l.trim().is_empty()).count();
    Some((branch, dirty))
}

/// Runs one fast `git -C <dir> status --porcelain -b` (3 s cap) to report branch + dirty state.
fn probe_git_info(dir: &Path) -> Option<GitInfo> {
    if !dir.is_dir() {
        return None;
    }
    let dir_s = dir.to_string_lossy().into_owned();
    let out = sys::exec("git", &["-C", &dir_s, "status", "--porcelain", "-b"], None, Duration::from_secs(3)).ok()?;
    if out.timed_out || out.code != Some(0) {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (branch, dirty) = parse_git_porcelain(&text)?;
    Some(GitInfo { path: dir_s, branch, dirty })
}

pub struct Outcome {
    pub report: String,
    pub status: String,
    pub rounds: usize,
    pub tokens: u64,
    pub secs: u64,
    pub git: Option<GitInfo>,
}

enum Ev {
    /// a tool call: shown as the current action and added to the feed
    Note(usize, String),
    /// what the agent is doing now (waiting on the model), not added to the feed
    Busy(usize, String),
    /// the tail of the reasoning (or report) being written right now
    Think(usize, String),
    /// output speed of the reply being written now, tokens per second (0 when not writing)
    Rate(usize, f32),
    /// a model reply arrived: rounds so far and context used
    Round(usize, usize, u64),
    Done(usize, Outcome),
}

enum Msg {
    Raw(String),
    Tool { id: String, content: String },
}

fn msg(role: &str, content: &str) -> Msg {
    Msg::Raw(format!("{{\"role\":\"{role}\",\"content\":{}}}", json::quote(content)))
}

fn render(msgs: &[Msg]) -> String {
    let parts: Vec<String> = msgs
        .iter()
        .map(|m| match m {
            Msg::Raw(s) => s.clone(),
            Msg::Tool { id, content } => format!("{{\"role\":\"tool\",\"tool_call_id\":{},\"content\":{}}}", json::quote(id), json::quote(content)),
        })
        .collect();
    format!("[{}]", parts.join(","))
}

/// The port the helpers talk to: KIT_LLM_PORT, else Basalt's while its switch file is there and it answers /props,
/// else Bionic's own server (a switch file left behind with Basalt down falls back to it).
pub fn port() -> u16 {
    pick_port(std::env::var("KIT_LLM_PORT").ok().and_then(|p| p.parse().ok()), crate::basalt::active_port(), bionic_port())
}

/// KIT_LLM_PORT first, then a Basalt that answers, then Bionic's server.
pub(crate) fn pick_port(env: Option<u16>, basalt: Option<u16>, bionic: u16) -> u16 {
    env.or(basalt).unwrap_or(bionic)
}

/// The port Bionic's (or LM Studio's) local model server listens on: its http-server-config.json, else LM
/// Studio's default 1234.
fn bionic_port() -> u16 {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    [r".lmstudio\apps\bionic\.internal\http-server-config.json", r".lmstudio\.internal\http-server-config.json"]
        .iter()
        .find_map(|f| std::fs::read_to_string(home.join(f)).ok())
        .and_then(|t| json::parse(&t).ok())
        .and_then(|j| j.get("port").and_then(Json::num))
        .map(|n| n as u16)
        .unwrap_or(1234)
}

/// Where one `agents` call sends its helpers, decided once for the whole run (start and run used to ask `port()`
/// three times, and a Basalt slow to answer one /props probe sent the rest to Bionic's server).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Route {
    /// KIT_LLM_PORT, a Basalt started by hand, or Bionic's own server: the model is the one loaded there
    Port(u16),
    /// the Basalt gate (`kit --basalt`): its port and model id; it starts Basalt on the first request if needed.
    /// `slots` / `ctx` from its command line (0 = unknown), `running` = Basalt is up now.
    Gate { port: u16, model: String, slots: u64, ctx: u64, running: bool },
}

impl Route {
    pub(crate) fn port(&self) -> u16 {
        match self {
            Route::Port(p) | Route::Gate { port: p, .. } => *p,
        }
    }
}

/// The external model the user last picked in Bionic (its sessions.lastSelectedModelSpecifier, type externalApi),
/// e.g. "Qwen 4 Optimal-B"; None for a local model.
fn last_selected_external(settings: &str) -> Option<String> {
    let j = json::parse(settings.trim_start_matches('\u{feff}')).ok()?;
    let s = j.get("sessions")?.get("lastSelectedModelSpecifier")?;
    (s.get("type").and_then(Json::str) == Some("externalApi")).then(|| s.get("model").and_then(Json::str).map(str::to_string))?
}

/// The local port Bionic's external model entry `name` sends to (127.0.0.1 / localhost only); None otherwise.
fn external_port_in(models_text: &str, name: &str) -> Option<u16> {
    let j = json::parse(models_text.trim_start_matches('\u{feff}')).ok()?;
    let Some(Json::Obj(models)) = j.get("models") else { return None };
    let (_, m) = models.iter().find(|(k, _)| k == name)?;
    let url = m.get("baseUrl").and_then(Json::str)?;
    let host_port = url.split("://").nth(1).unwrap_or(url).split('/').next()?;
    let (host, port) = host_port.rsplit_once(':')?;
    matches!(host, "127.0.0.1" | "localhost").then(|| port.parse().ok())?
}

/// Whether the lead chat runs on an external model that Bionic sends to `port` (the gate): then its helpers must go
/// there too, never to Bionic's own llama.cpp model.
fn lead_on_port(port: u16) -> bool {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else { return false };
    let read = |f: &str| std::fs::read_to_string(home.join(f)).ok();
    let Some(name) = read(r".lmstudio\apps\bionic\.internal\settings.json").and_then(|t| last_selected_external(&t)) else { return false };
    read(r".lmstudio\apps\bionic\external-api-models.json").and_then(|t| external_port_in(&t, &name)) == Some(port)
}

/// What `pick_route` decides from (gathered by `helper_route`, given by tests).
pub(crate) struct RouteFacts<'a> {
    /// KIT_LLM_PORT
    pub env: Option<u16>,
    /// the gate's port and its /gate/status, when a gate answers
    pub gate: Option<(u16, &'a crate::basalt::Gate)>,
    /// the lead chat runs on the gate's external entry
    pub lead_on_gate: bool,
    /// the switch file's port (a Basalt started by hand, or the gate's own)
    pub switch_port: Option<u16>,
    /// Basalt answers /props on the switch file's port
    pub switch_answers: bool,
    /// a basalt.exe process runs
    pub basalt_running: bool,
    pub bionic: u16,
}

/// The rule: KIT_LLM_PORT; else the gate whenever its Basalt is starting or running, or the lead chat is on it;
/// else a hand-started Basalt that answers; else Bionic's server, but never while a Basalt holds the GPU (Bionic
/// would load its own model beside it: 2026-12-19, the PC nearly hung).
pub(crate) fn pick_route(f: &RouteFacts) -> Result<Route, String> {
    if let Some(p) = f.env {
        return Ok(Route::Port(p));
    }
    if let Some((port, g)) = f.gate {
        let live = matches!(g.phase.as_str(), "starting" | "running");
        if live || f.lead_on_gate || f.switch_port == Some(port) {
            if g.model.is_empty() {
                return Err(format!("the Basalt gate on port {port} names no model; helpers won't fall back to Bionic's own model"));
            }
            return Ok(Route::Gate { port, model: g.model.clone(), slots: g.slots, ctx: g.ctx, running: g.phase == "running" });
        }
    }
    if let Some(p) = f.switch_port {
        if f.switch_answers {
            return Ok(Route::Port(p));
        }
        if f.basalt_running {
            return Err(format!(
                "Basalt runs but doesn't answer on port {p} (busy or loading): try again in a minute. Helpers won't use Bionic's own model meanwhile (two models in VRAM hang the PC)"
            ));
        }
        // a switch file left behind with no Basalt: Bionic's server, as before
    }
    if f.basalt_running {
        return Err("Basalt holds the GPU but no gate or switch file says where: helpers won't use Bionic's own model beside it (two models in VRAM hang the PC). Start `kit --basalt`, or stop Basalt".into());
    }
    if f.lead_on_gate {
        return Err("this chat runs on the Basalt gate's model, but the gate (`kit --basalt`) isn't answering: start it, then call agents again. Helpers won't load Bionic's own model instead".into());
    }
    Ok(Route::Port(f.bionic))
}

/// The route for this `agents` call: one /gate/status GET (0.5 s connect; refused at once when no gate listens), a
/// small settings read and a process-list snapshot.
fn helper_route() -> Result<Route, String> {
    let env = std::env::var("KIT_LLM_PORT").ok().and_then(|p| p.trim().parse().ok());
    if env.is_some() {
        return pick_route(&RouteFacts { env, gate: None, lead_on_gate: false, switch_port: None, switch_answers: false, basalt_running: false, bionic: 0 });
    }
    let gport = crate::basalt::gate_port();
    let gate = crate::basalt::gate_status(gport);
    let switch_port = crate::basalt::port();
    let switch_answers = switch_port.is_some() && crate::basalt::active_port().is_some();
    pick_route(&RouteFacts {
        env,
        gate: gate.as_ref().map(|g| (gport, g)),
        lead_on_gate: lead_on_port(gport),
        switch_port,
        switch_answers,
        basalt_running: crate::images::running("basalt.exe"),
        bionic: bionic_port(),
    })
}

/// The model the helpers name: the gate's model id, or the one loaded on that port (never one to be loaded).
fn route_model(r: &Route) -> Result<String, String> {
    match r {
        Route::Gate { model, .. } => Ok(model.clone()),
        Route::Port(p) => loaded_model(*p),
    }
}

/// The helper limits for a route: the gate's slots and context while Basalt is still stopped or loading (its
/// /props can't answer yet), else what the server reports.
fn route_limits(r: &Route) -> Limits {
    match r {
        Route::Gate { slots, ctx, running: false, .. } if *slots > 0 && !agents_fixed() => {
            Limits::basalt(*slots, crate::basalt::Kv { ctx: *ctx, ceiling: 0, used: 0, lead: true })
        }
        _ => limits(Some(r.port())),
    }
}

/// The id of the model loaded now (a Qwen one first). Starts the local server if it's off.
fn loaded_model(port: u16) -> Result<String, String> {
    // Basalt has no /api/v0/models, and kit must never run `lms server start` for it
    if crate::basalt::port() == Some(port) {
        return crate::basalt::model(port);
    }
    let get = || http::request(port, "GET", "/api/v0/models", None, Duration::from_secs(15));
    let (code, body) = match get() {
        Ok(r) => r,
        Err(_) => {
            // the server is off: start it, but only inside a running Bionic / LM Studio. lms with
            // the app closed starts a headless Bionic that then blocks the app from opening.
            if !app_running() {
                return Err("the local model server is off and Bionic isn't running: open Bionic, load the model, then try again".into());
            }
            let lms = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(r".lmstudio\bin\lms.exe")).ok_or("no USERPROFILE")?;
            sys::exec(&lms.to_string_lossy(), &["server", "start"], None, Duration::from_secs(60))?;
            get().map_err(|e| format!("the local model server is off and didn't start: {e}"))?
        }
    };
    if code != 200 {
        return Err(format!("the model server answered HTTP {code}"));
    }
    let j = json::parse(&body).map_err(|e| format!("bad model list: {e}"))?;
    let Some(Json::Arr(list)) = j.get("data") else { return Err("bad model list".into()) };
    let loaded: Vec<&str> = list
        .iter()
        .filter(|m| m.get("state").and_then(Json::str) == Some("loaded") && m.get("type").and_then(Json::str) != Some("embeddings"))
        .filter_map(|m| m.get("id").and_then(Json::str))
        .collect();
    pick_with_log(&loaded).map(|s| s.to_string()).ok_or_else(|| "no model is loaded: load one in Bionic first".into())
}

/// Which of the loaded models is the one to talk to. With several loaded, the one the server's log
/// touched last (see `pick_loaded`); the log is only read then.
fn pick_with_log<'a>(ids: &[&'a str]) -> Option<&'a str> {
    pick_loaded(ids, if ids.len() > 1 { log_tail(64 * 1024) } else { String::new() }.as_str())
}

/// Which of the loaded models is the one to talk to: the one the server log (`recent`, its last lines)
/// mentions last, as loaded ("Loading model: id") or as the model of a request (`"model": "id"`), so a
/// Qwen left loaded doesn't win over the Mistral just loaded and chatted with; else a Qwen first (as
/// before), then another of the tuned models (a small helper model, such as a voice one, can be loaded
/// beside it and must not win), else the first.
fn pick_loaded<'a>(ids: &[&'a str], recent: &str) -> Option<&'a str> {
    let named = |l: &str| -> Option<&'a str> {
        let id = match l.split_once("Endpoint=loadModel] Loading model: ") {
            Some((_, id)) => id.trim(),
            None => l.trim_start().strip_prefix("\"model\": \"")?.split('"').next()?,
        };
        ids.iter().find(|i| **i == id).copied()
    };
    if let Some(id) = recent.lines().filter_map(named).last() {
        return Some(id);
    }
    let has = |id: &str, w: &str| id.to_ascii_lowercase().contains(w);
    ids.iter()
        .find(|i| has(i, "qwen"))
        .or_else(|| ids.iter().find(|i| ["mistral", "spark", "nanbeige"].iter().any(|w| has(i, w))))
        .or(ids.first())
        .copied()
}

/// The newest llama-server log of Bionic (`server-logs\<month>\<day>.<n>.log`). Also followed by the token counter
/// (`crate::meter`, from the Images ticker).
pub fn newest_server_log() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("USERPROFILE")?).join(r".lmstudio\apps\bionic\server-logs");
    let month = std::fs::read_dir(base).ok()?.flatten().filter(|e| e.path().is_dir()).max_by_key(|e| e.file_name())?;
    let log = std::fs::read_dir(month.path()).ok()?.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "log")).max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())?;
    Some(log.path())
}

/// The last `bytes` of the newest server log (empty when there is none or it can't be read).
fn log_tail(bytes: u64) -> String {
    let Some(path) = newest_server_log() else { return String::new() };
    let Ok(mut f) = std::fs::File::open(path) else { return String::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut buf = Vec::with_capacity(len.min(bytes) as usize);
    if f.seek(SeekFrom::Start(len.saturating_sub(bytes))).is_err() || f.read_to_end(&mut buf).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&buf).into_owned()
}

/// The model loaded now, as the Agents panel shows it (written into agents\gpu.js).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelStatus {
    /// the model's id; empty when nothing is loaded
    pub id: String,
    /// parallel predictions it was loaded with: the slots that share its KV cache (0 = not known)
    pub parallel: u64,
    /// the shared KV cache in tokens (llm.load.contextLength; 0 = not known)
    pub pool: u64,
    /// Some on a Basalt server: its name, context, KV pool and whether the lead keeps a slot. Then `parallel` is
    /// its slots and `pool` the elastic pool's ceiling (one context when it isn't reported).
    pub basalt: Option<crate::basalt::Detail>,
}

/// The loaded chat model out of GET /api/v1/models, with the context length and parallel count the server reports
/// for its loaded instance (`loaded_instances[].config`). None when no chat model is loaded. With several loaded,
/// `recent` gives the server log's last lines, which say which one was used last (`pick_loaded`).
fn parse_loaded(body: &str, recent: &dyn Fn() -> String) -> Option<ModelStatus> {
    let j = json::parse(body).ok()?;
    let Some(Json::Arr(models)) = j.get("models") else { return None };
    let loaded: Vec<(&str, u64, u64)> = models
        .iter()
        .filter(|m| !m.get("type").and_then(Json::str).is_some_and(|t| t.starts_with("embed")))
        .filter_map(|m| {
            let Some(Json::Arr(inst)) = m.get("loaded_instances") else { return None };
            let cfg = inst.first()?.get("config");
            let num = |k: &str| cfg.and_then(|c| c.get(k)).and_then(Json::num).map_or(0, |n| n as u64);
            Some((m.get("key").and_then(Json::str)?, num("context_length"), num("parallel")))
        })
        .collect();
    let ids = loaded.iter().map(|l| l.0).collect::<Vec<_>>();
    let id = pick_loaded(&ids, if ids.len() > 1 { recent() } else { String::new() }.as_str())?;
    let &(_, pool, parallel) = loaded.iter().find(|l| l.0 == id)?;
    Some(ModelStatus { id: id.to_string(), parallel, pool, basalt: None })
}

/// (llm.load.contextLength, llm.load.numParallelSessions) out of a hub model.yaml; 0 for a missing one.
fn parse_hub_load(yaml: &str) -> (u64, u64) {
    let (mut ctx, mut par) = (0, 0);
    let mut lines = yaml.lines().map(str::trim);
    while let Some(l) = lines.next() {
        let slot = if l.ends_with("llm.load.contextLength") {
            &mut ctx
        } else if l.ends_with("llm.load.numParallelSessions") {
            &mut par
        } else {
            continue;
        };
        if let Some(v) = lines.next().and_then(|v| v.strip_prefix("value:")) {
            *slot = v.trim().parse().unwrap_or(0);
        }
    }
    (ctx, par)
}

/// The load settings of a hub model (`hub\models\<publisher>\<name>\model.yaml`), for a server that doesn't report
/// its loaded instance's config. (0, 0) when the model has no hub entry.
fn hub_load_config(id: &str) -> (u64, u64) {
    if id.contains("..") || id.contains(':') || id.starts_with(['/', '\\']) {
        return (0, 0);
    }
    let Some(home) = std::env::var_os("USERPROFILE") else { return (0, 0) };
    let path = PathBuf::from(home).join(r".lmstudio\hub\models").join(id.replace('/', "\\")).join("model.yaml");
    std::fs::read_to_string(path).map(|t| parse_hub_load(&t)).unwrap_or((0, 0))
}

/// Asks the model server which model is loaded, for the panel's header and cards. One small GET each call, never
/// starts the server (unlike `loaded_model`). The hub config is read from disk once per loaded model (cached by id),
/// and only when the server didn't say. A failed call keeps the last answer for two more tries, so a server busy
/// loading a model doesn't make the panel flicker; after that the answer is None (not known), which is not the
/// same as `Some` with an empty id (the server said no model is loaded). Each call gives up on a server that
/// doesn't answer within about a second, since the Images ticker polls inline.
#[derive(Default)]
pub struct ModelWatch {
    last: Option<ModelStatus>,
    errs: u32,
    hub: Option<(String, (u64, u64))>,
}

impl ModelWatch {
    pub fn poll(&mut self, port: u16) -> Option<ModelStatus> {
        // Basalt has no /api/v1/models (LM Studio's shape): its /props gives the model, slots and context, its
        // /metrics the elastic KV pool. (Its pool says nothing about llama-server's log, so no note_pool.)
        if let Some(sw) = crate::basalt::switch().filter(|s| s.port == port) {
            match crate::basalt::status(port, sw.lead) {
                Some(b) => {
                    self.errs = 0;
                    self.last = Some(ModelStatus { id: b.id, parallel: b.slots, pool: b.detail.kv.pool(), basalt: Some(b.detail) });
                }
                None => {
                    self.errs += 1;
                    if self.errs > 2 {
                        self.last = None;
                    }
                }
            }
            return self.last.clone();
        }
        match http::get_quick(port, "/api/v1/models") {
            Ok((200, body)) => {
                self.errs = 0;
                let found = parse_loaded(&body, &|| log_tail(64 * 1024));
                let m = self.fill(found);
                note_pool(m.pool);
                self.last = Some(m);
            }
            _ => {
                self.errs += 1;
                if self.errs > 2 {
                    self.last = None;
                }
            }
        }
        self.last.clone()
    }

    /// Whether the last call failed (the caller may re-read the port).
    pub fn failing(&self) -> bool {
        self.errs > 0
    }

    fn fill(&mut self, found: Option<ModelStatus>) -> ModelStatus {
        let Some(mut m) = found else { return ModelStatus::default() };
        if m.parallel == 0 || m.pool == 0 {
            if self.hub.as_ref().map(|h| h.0.as_str()) != Some(m.id.as_str()) {
                self.hub = Some((m.id.clone(), hub_load_config(&m.id)));
            }
            let (ctx, par) = self.hub.as_ref().map_or((0, 0), |h| h.1);
            if m.pool == 0 {
                m.pool = ctx;
            }
            if m.parallel == 0 {
                m.parallel = par;
            }
        }
        m
    }
}

/// Whether tasklist's CSV output (`tasklist /FO CSV /NH`) lists a process named `exe`.
fn listed(csv: &str, exe: &str) -> bool {
    csv.lines().any(|l| l.split(',').next().is_some_and(|name| name.trim().trim_matches('"').eq_ignore_ascii_case(exe)))
}

/// Whether Bionic (or LM Studio) is open. An error from tasklist counts as no: never risk
/// starting a headless app.
fn app_running() -> bool {
    sys::exec("tasklist", &["/FO", "CSV", "/NH"], None, Duration::from_secs(10))
        .map(|o| {
            let out = String::from_utf8_lossy(&o.stdout);
            listed(&out, "Bionic.exe") || listed(&out, "LM Studio.exe")
        })
        .unwrap_or(false)
}

/// A tool call's arguments: empty means none; anything else must be a JSON object, so a typo
/// goes back to the agent as an error instead of running the tool with no arguments.
fn parse_args(s: &str) -> Result<Json, String> {
    if s.trim().is_empty() {
        return Ok(Json::Obj(Vec::new()));
    }
    match json::parse(s) {
        Ok(j @ Json::Obj(_)) => Ok(j),
        Ok(_) => Err("invalid JSON arguments: expected an object".into()),
        Err(e) => Err(format!("invalid JSON arguments: {e}")),
    }
}

/// kit's tools in the OpenAI function format: read-only, or all of them with `edit`.
fn tool_defs(edit: bool) -> String {
    let mut list = vec![crate::READ, crate::FIND, crate::WEB, crate::PC, crate::CALC];
    if edit {
        list.insert(2, crate::WRITE);
        list.push(crate::RUN);
    }
    let parts: Vec<String> = list
        .iter()
        .filter_map(|t| {
            let v = json::parse(t).ok()?;
            Some(format!(
                "{{\"type\":\"function\",\"function\":{{\"name\":{},\"description\":{},\"parameters\":{}}}}}",
                json::write(v.get("name")?),
                json::write(v.get("description")?),
                json::write(v.get("inputSchema")?)
            ))
        })
        .collect();
    let mut parts = parts;
    // an agent can hand a question back to the coordinator
    parts.push(r#"{"type":"function","function":{"name":"ask_lead","description":"Stop and ask the lead agent a question only it can answer (a choice, missing info). It starts you again with the answer.","parameters":{"type":"object","properties":{"question":{"type":"string"}},"required":["question"]}}}"#.to_string());
    // an agent can compact its own micro-context anytime to stay fast and avoid context caps
    parts.push(r#"{"type":"function","function":{"name":"compact","description":"Free your micro-context right now by collapsing all earlier rounds into your own concise summary (verified facts, file paths/lines, edits done, exact next step). Call after reading large files or finishing a subtask.","parameters":{"type":"object","properties":{"summary":{"type":"string","description":"Concise handoff to yourself: verified facts, paths/lines, edits made, and exact next step."}},"required":["summary"]}}}"#.to_string());
    format!("[{}]", parts.join(","))
}

/// What one agent gets beyond kit's tools: the tool servers and skills its task names.
struct Extras {
    /// OpenAI function definitions for the servers' tools, named server__tool
    defs: Vec<String>,
    servers: Vec<String>,
    /// the named skills' instructions, put in the agent's system prompt
    skill_text: String,
    names: Vec<String>,
}

/// Whether `text` mentions `name` as a word (any case; "-" and "_" count as part of a word).
fn mentions(text: &str, name: &str) -> bool {
    let (t, n) = (text.to_ascii_lowercase(), name.to_ascii_lowercase());
    let word = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    t.match_indices(&n).any(|(i, _)| {
        let before = t[..i].chars().next_back().is_none_or(|c| !word(c));
        let after = t[i + n.len()..].chars().next().is_none_or(|c| !word(c));
        before && after
    })
}

fn extras_for(task: &str, uses: &[String], cache: &mut std::collections::HashMap<String, Result<Vec<String>, String>>) -> Extras {
    let wanted = |name: &str| mentions(task, name) || uses.iter().any(|u| u.eq_ignore_ascii_case(name));
    let mut x = Extras { defs: Vec::new(), servers: Vec::new(), skill_text: String::new(), names: Vec::new() };
    for (server, _) in extras::servers_brief() {
        if !wanted(&server) {
            continue;
        }
        let defs = cache.entry(server.clone()).or_insert_with(|| extras::tool_defs(&server));
        if let Ok(d) = defs {
            x.defs.extend(d.iter().cloned());
            x.servers.push(server.clone());
            x.names.push(server);
        }
    }
    for (skill, _) in extras::skills() {
        if wanted(&skill) {
            if let Ok(t) = extras::skill(&skill) {
                x.skill_text.push_str(&format!("\n\n## Skill: {skill}\n{t}"));
                x.names.push(skill);
            }
        }
    }
    x
}

struct Log(Option<std::fs::File>);

impl Log {
    fn line(&mut self, s: &str) {
        if let Some(f) = &mut self.0 {
            let _ = writeln!(f, "{s}");
            let _ = f.flush();
        }
    }
}

fn tail(s: &str, n: usize) -> String {
    if s.len() <= n {
        return s.to_string();
    }
    let mut k = s.len() - n;
    while !s.is_char_boundary(k) {
        k += 1;
    }
    format!("…{}", &s[k..])
}

fn title(task: &str) -> String {
    cut(task.lines().next().unwrap_or("").trim(), 70).to_string()
}

/// A round's max_tokens and reasoning_effort. `caps` off = the old values. On: normal rounds
/// capped (read-only / edit), and the report round short and without reasoning ("none" reaches
/// the template as off).
fn round_limits(caps: bool, wrap: bool, edit: bool, ctx_cap: u64, used: u64, effort: &'static str) -> (u64, &'static str) {
    // the report round may run a little past the cap (the lead's reserve absorbs it)
    let max_tokens = if wrap { (ctx_cap / 4).min(6_000) } else { (ctx_cap.saturating_sub(used).max(4096)).min(16_384) };
    match (caps, wrap) {
        (false, _) => (max_tokens, effort),
        (true, true) => (max_tokens.min(WRAP_MAXTOK), "none"),
        (true, false) => (max_tokens.min(if edit { ROUND_MAXTOK.1 } else { ROUND_MAXTOK.0 }), effort),
    }
}

/// The request's tools. The report round keeps the list (with tool_choice none) when `keep`, so
/// the prompt starts as last round's did and the server can reuse its cache instead of reading
/// it all again; a tool call it makes anyway is ignored (calls are dropped when wrap is set).
fn tools_part(wrap: bool, keep: bool, tools: &str) -> String {
    if !wrap {
        format!(",\"tools\":{tools}")
    } else if keep {
        format!(",\"tools\":{tools},\"tool_choice\":\"none\"")
    } else {
        String::new()
    }
}

#[allow(clippy::too_many_arguments)]
fn agent(i: usize, run_id: String, task: String, edit: bool, effort: &'static str, extra: Extras, port: u16, model: String, deadline: Instant, cap: (u64, u64, u64), log_path: PathBuf, tx: mpsc::Sender<Ev>) {
    let (ctx_cap, trim_at, final_at) = cap;
    let t0 = Instant::now();
    let mut log = Log(std::fs::File::create(&log_path).ok());
    log.line(&format!("# Agent {}: {}\n\n**Task:** {task}\n", i + 1, title(&task)));
    // kit's tools, plus the tools of the servers this task names
    let tools = {
        let base = tool_defs(edit);
        if extra.defs.is_empty() { base } else { format!("{},{}]", &base[..base.len() - 1], extra.defs.join(",")) }
    };
    if !extra.names.is_empty() {
        log.line(&format!("**Given:** {}\n", extra.names.join(", ")));
    }
    // KIT_HELPER_READ_OLD=1: reads as long as the lead's, cut in the middle by head_tail below
    let read_cap = if env_is("KIT_HELPER_READ_OLD", "1") { crate::files::READ_CAP } else { HELPER_READ_CAP };
    let mut st = State { run: edit, web: None, read_cap };
    let system = format!("{}{}", SYSTEM.replace("__CAP__", &(ctx_cap / 1024).to_string()), extra.skill_text);
    let mut msgs = vec![msg("system", &system), msg("user", &task)];
    let (mut rounds, mut used, mut wrap, mut asked) = (0usize, 0u64, false, false);
    let (caps, keep_tools) = (helper_caps(), wrap_keeps_tools());
    // the last round was cut at its token cap / the report round was already asked again without tools
    let (mut cut_last, mut wrap_retry) = (false, false);
    // Auto-compaction state: tracks completed step summaries and how many times we compacted.
    let mut step_history: Vec<String> = Vec::new();
    let mut last_think = String::new();
    let mut compactions: usize = 0;
    let mut seen_force_gen = force_compact_state().0.load(std::sync::atomic::Ordering::SeqCst);
    let task_dir = extract_worktree_hint(&task);
    let mut last_dir: Option<PathBuf> = None;
    let mut out = Outcome { report: String::new(), status: "done".into(), rounds: 0, tokens: 0, secs: 0, git: None };
    loop {
        if is_killed(&run_id, i) {
            out.status = "killed".into();
            out.report = if !last_think.trim().is_empty() {
                format!("(killed) {}", tail(last_think.trim(), 500))
            } else {
                "(killed before completing)".into()
            };
            log.line(&format!("\n## Killed\n\n{}", out.report));
            break;
        }
        // Honor Lead's `agents_compact` force-compact signal before starting the next LLM round.
        let cur_force_gen = force_compact_state().0.load(std::sync::atomic::Ordering::SeqCst);
        if cur_force_gen != seen_force_gen {
            seen_force_gen = cur_force_gen;
            if msgs.len() > 3 {
                let extra_note = force_compact_state().1.lock().ok().map(|s| s.clone()).unwrap_or_default();
                let think_with_note = if extra_note.is_empty() { last_think.clone() } else { format!("{last_think}\nCoordinator note: {extra_note}") };
                let removed = compact_msgs(&mut msgs, &step_history, &think_with_note, 1);
                if removed > 0 {
                    compactions += 1;
                    let _ = tx.send(Ev::Note(i, format!("compact (lead requested: -{removed} msgs)")));
                    log.line(&format!("\n_(force-compacted {removed} older messages via Lead agents_compact)_"));
                }
            }
        }
        if rounds >= MAX_ROUNDS || Instant::now() >= deadline {
            wrap = true;
        }
        if wrap && !asked {
            msgs.push(msg("user", WRAP_UP));
            asked = true;
            if out.status == "done" {
                out.status = if rounds >= MAX_ROUNDS { "wrapped up (round limit)".into() } else if Instant::now() >= deadline { "wrapped up (time limit)".into() } else { format!("wrapped up ({}k context)", ctx_cap / 1024) };
            }
        }
        let (max_tokens, effort) = round_limits(caps, wrap, edit, ctx_cap, used, effort);
        let tools_json = tools_part(wrap, keep_tools && !wrap_retry, &tools);
        let body = format!(
            "{{\"model\":{},\"messages\":{},\"max_tokens\":{max_tokens},\"reasoning_effort\":\"{effort}\",\"stream\":true,\"stream_options\":{{\"include_usage\":true}}{}}}",
            json::quote(&model),
            render(&msgs),
            tools_json
        );
        if let Some(d) = std::env::var_os("KIT_DEBUG") {
            // KIT_DEBUG=<folder>: save each request, to see exactly what the model server got
            let _ = std::fs::write(PathBuf::from(d).join(format!("agent{}-round{}.json", i + 1, rounds + 1)), &body);
        }
        let _ = tx.send(Ev::Busy(i, if wrap { "writing the report".into() } else { "thinking".into() }));
        let t = Instant::now();
        // stream the reply, so the panel shows the reasoning while it's written
        let (mut content, mut reasoning) = (String::new(), String::new());
        let mut calls: Vec<(String, String, String)> = Vec::new(); // id, name, arguments
        let (mut prompt, mut new_tok) = (0u64, 0u64);
        let mut hit_length = false; // finish_reason "length": the reply stopped at max_tokens
        let mut stream_err: Option<String> = None;
        let mut last_emit = Instant::now();
        let mut writing = false;
        // 3-second sliding window of streamed token arrivals (matches llama-server's tg_3s so an
        // early prefill stall on another slot never drags displayed speed down to 4-5 tok/s).
        let mut rate_win: VecDeque<Instant> = VecDeque::new();
        // a hard stop a minute past the time limit, even mid-reply
        let hard = deadline + Duration::from_secs(60);
        let mut cut_off = false;
        let mut was_killed = false;
        let mut last_kill_chk = Instant::now();
        let res = http::stream(port, "/v1/chat/completions", &body, REPLY_TIMEOUT, &mut |data| {
            if kill_flags()[i].load(std::sync::atomic::Ordering::SeqCst)
                || (last_kill_chk.elapsed() >= Duration::from_millis(250) && {
                    last_kill_chk = Instant::now();
                    is_killed(&run_id, i)
                })
            {
                was_killed = true;
                return false;
            }
            if Instant::now() >= hard {
                cut_off = true;
                return false;
            }
            let Ok(j) = json::parse(data) else { return true };
            if let Some(e) = j.get("error") {
                stream_err = Some(e.get("message").and_then(Json::str).map(str::to_string).unwrap_or_else(|| json::write(e)));
                return true;
            }
            if let Some(u) = j.get("usage") {
                prompt = u.get("prompt_tokens").and_then(Json::num).unwrap_or(0.0) as u64;
                new_tok = u.get("completion_tokens").and_then(Json::num).unwrap_or(0.0) as u64;
            }
            let choice = j.get("choices").and_then(|c| if let Json::Arr(a) = c { a.first() } else { None });
            if choice.and_then(|c| c.get("finish_reason")).and_then(Json::str) == Some("length") {
                hit_length = true;
            }
            let Some(d) = choice.and_then(|c| c.get("delta")) else { return true };
            // each streamed piece is about one token: record its arrival in the 3 s window
            if d.get("reasoning_content").or_else(|| d.get("reasoning")).or_else(|| d.get("content")).and_then(Json::str).is_some_and(|t| !t.is_empty()) || d.get("tool_calls").is_some() {
                let now = Instant::now();
                rate_win.push_back(now);
                let cutoff = now.checked_sub(Duration::from_secs(3)).unwrap_or(now);
                while rate_win.front().is_some_and(|&ts| ts < cutoff) {
                    rate_win.pop_front();
                }
            }
            if let Some(r) = d.get("reasoning_content").or_else(|| d.get("reasoning")).and_then(Json::str) {
                reasoning.push_str(r);
            }
            if let Some(c) = d.get("content").and_then(Json::str) {
                content.push_str(c);
            }
            if let Some(Json::Arr(tc)) = d.get("tool_calls") {
                for (k, c) in tc.iter().enumerate() {
                    let idx = c.get("index").and_then(Json::num).map(|n| n as usize).unwrap_or(k);
                    while calls.len() <= idx {
                        calls.push(Default::default());
                    }
                    let slot = &mut calls[idx];
                    if let Some(id) = c.get("id").and_then(Json::str) {
                        slot.0 = id.to_string();
                    }
                    if let Some(f) = c.get("function") {
                        if let Some(n) = f.get("name").and_then(Json::str) {
                            slot.1.push_str(n);
                        }
                        if let Some(a) = f.get("arguments").and_then(Json::str) {
                            slot.2.push_str(a);
                        }
                    }
                }
            }
            if last_emit.elapsed() >= Duration::from_millis(350) {
                last_emit = Instant::now();
                if !writing && calls.is_empty() && !content.trim().is_empty() {
                    writing = true;
                    let _ = tx.send(Ev::Busy(i, "writing".into()));
                }
                let shown = if content.trim().is_empty() { &reasoning } else { &content };
                let _ = tx.send(Ev::Think(i, tail(shown, 1500)));
                let now = Instant::now();
                let cutoff = now.checked_sub(Duration::from_secs(3)).unwrap_or(now);
                while rate_win.front().is_some_and(|&ts| ts < cutoff) {
                    rate_win.pop_front();
                }
                if rate_win.len() >= 4 {
                    if let (Some(&first), Some(&last)) = (rate_win.front(), rate_win.back()) {
                        let span = last.saturating_duration_since(first).as_secs_f32();
                        if span >= 0.30 {
                            let _ = tx.send(Ev::Rate(i, (rate_win.len() - 1) as f32 / span));
                        }
                    }
                }
            }
            true
        });
        // Keep the last measured decode speed visible across short tool/prefill gaps instead of
        // zeroing it out (which made cards lose their tok/s badge between rounds).
        if rate_win.len() >= 4 {
            if let (Some(&first), Some(&last)) = (rate_win.front(), rate_win.back()) {
                let span = last.saturating_duration_since(first).as_secs_f32();
                if span >= 0.25 {
                    let _ = tx.send(Ev::Rate(i, (rate_win.len() - 1) as f32 / span));
                }
            }
        }
        let res = res.and_then(|_| match stream_err.take() {
            Some(e) => Err(e),
            None => Ok(()),
        });
        if let Err(e) = res {
            // Reactive auto-compaction on shared KV pool / context overflow instead of crashing!
            if is_context_oom(&e) && compactions < 3 && msgs.len() > 3 {
                let removed = compact_msgs(&mut msgs, &step_history, &last_think, 1);
                if removed > 0 {
                    compactions += 1;
                    let _ = tx.send(Ev::Busy(i, format!("auto-compacted ({compactions}/3), retrying…")));
                    log.line(&format!("\n_(context overflow 500: auto-compacted {removed} older messages, retrying round)_"));
                    std::thread::sleep(Duration::from_millis(1500));
                    continue;
                }
            }
            out.status = format!("failed: {e}");
            log.line(&format!("\n**Error:** {e}"));
            break;
        }
        if was_killed {
            rounds += 1;
            let partial = content.rsplit("</think>").next().unwrap_or("").trim().to_string();
            out.status = "killed".into();
            out.report = if !partial.is_empty() {
                partial
            } else if !reasoning.trim().is_empty() {
                format!("(killed while thinking) {}", tail(reasoning.trim(), 500))
            } else {
                "(killed mid-round)".into()
            };
            log.line(&format!("\n## Killed mid-stream\n\n{}", out.report));
            break;
        }
        if cut_off {
            rounds += 1;
            let partial = content.rsplit("</think>").next().unwrap_or("").trim().to_string();
            out.status = "stopped (time limit)".into();
            out.report = if partial.is_empty() { format!("(stopped while thinking) {}", tail(reasoning.trim(), 600)) } else { partial };
            log.line(&format!("\n## Stopped at the time limit\n\n{}", out.report));
            break;
        }
        rounds += 1;
        if prompt == 0 {
            // no usage in the stream: estimate, about 4 characters a token
            prompt = (body.len() / 4) as u64;
            new_tok = ((reasoning.len() + content.len()) / 4) as u64;
        }
        used = prompt + new_tok;
        out.tokens = out.tokens.max(used);
        let _ = tx.send(Ev::Round(i, rounds, used));
        let _ = tx.send(Ev::Think(i, String::new()));
        let content = content.rsplit("</think>").next().unwrap_or("").trim().to_string();
        log.line(&format!("\n## Round {rounds} · context {used} tokens · {new_tok} new · {:.1} s", t.elapsed().as_secs_f32()));
        if !reasoning.trim().is_empty() {
            last_think = tail(reasoning.trim(), 500);
            log.line(&format!("\n**Thinking:** {}", head_tail(reasoning.trim(), 1500, 500)));
        }
        let emitted_calls = calls.iter().any(|c| !c.1.is_empty());
        let calls: Vec<(String, String, String)> = if wrap { Vec::new() } else { calls.into_iter().filter(|c| !c.1.is_empty()).collect() };
        // a reply that stopped at its token cap (reasoning ran on, or a long write was cut off) is
        // not an empty answer: a first cut gets a note and another round, a second in a row wraps up
        let capped = cut_step(caps, wrap, lost_to_cap(hit_length, &calls), cut_last);
        cut_last = capped != Cut::No;
        if capped == Cut::Wrap {
            out.status = "wrapped up (replies cut off at the token cap)".into();
            log.line(&format!("\n_(cut off at {max_tokens} tokens twice in a row: asking for the report)_"));
            wrap = true;
            continue;
        }
        if calls.is_empty() {
            if capped == Cut::Note {
                log.line(&format!("\n_(cut off at {max_tokens} tokens: told the model to be brief and call a tool)_"));
                msgs.push(msg("user", &cut_note(max_tokens)));
                continue;
            }
            if content.is_empty() && !wrap {
                wrap = true; // an empty answer: ask for the report once
                continue;
            }
            if retry_report_without_tools(wrap, keep_tools, wrap_retry, content.is_empty(), emitted_calls) {
                // the report round answered with a tool call (dropped) and no text: the server
                // ignored tool_choice "none". Once more, without the tool list.
                wrap_retry = true;
                log.line("\n_(the report round made a tool call and wrote nothing: asking again without tools)_");
                continue;
            }
            out.report = if !content.is_empty() {
                content
            } else if caps && !reasoning.trim().is_empty() {
                // the capped report round ran out while still reasoning: pass on where it got to
                format!("(no report) {}", tail(reasoning.trim(), 600))
            } else {
                "(no report)".into()
            };
            log.line(&format!("\n## Report\n\n{}", out.report));
            break;
        }
        if !content.is_empty() {
            log.line(&format!("\n{content}"));
        }
        let call_id = |k: usize, id: &str| if id.is_empty() { format!("call_{rounds}_{k}") } else { id.to_string() };
        let raw_calls: Vec<String> = calls
            .iter()
            .enumerate()
            .map(|(k, (id, name, args))| {
                format!(
                    "{{\"id\":{},\"type\":\"function\",\"function\":{{\"name\":{},\"arguments\":{}}}}}",
                    json::quote(&call_id(k, id)),
                    json::quote(name),
                    // bad JSON would make the server reject the whole history next round: the
                    // agent learns about it from the tool result instead
                    json::quote(if parse_args(args).is_ok() && !args.trim().is_empty() { args } else { "{}" })
                )
            })
            .collect();
        msgs.push(Msg::Raw(format!("{{\"role\":\"assistant\",\"content\":{},\"tool_calls\":[{}]}}", json::quote(&content), raw_calls.join(","))));
        let mut question: Option<String> = None;
        let mut self_compact: Option<String> = None;
        let mut killed_mid_tools = false;
        for (k, (id, name, args_s)) in calls.into_iter().enumerate() {
            if is_killed(&run_id, i) {
                killed_mid_tools = true;
                break;
            }
            let id = call_id(k, &id);
            let args_s = if args_s.trim().is_empty() { "{}".to_string() } else { args_s };
            let args = match parse_args(&args_s) {
                Ok(a) => a,
                Err(e) => {
                    // a typo in the call: don't run the tool, tell the agent so it fixes the call
                    let _ = tx.send(Ev::Note(i, format!("{name}: {e}")));
                    log.line(&format!("\n→ `{name}` {}\n\n```\nERROR: {e}\n```", cut(&args_s, 300)));
                    msgs.push(Msg::Tool { id, content: format!("ERROR: {e}. Call {name} again with valid JSON arguments.") });
                    continue;
                }
            };
            if let Some(f) = args.get("folder").and_then(Json::str) {
                let p = PathBuf::from(f);
                if p.is_dir() {
                    last_dir = Some(p);
                }
            } else if let Some(fp) = args.get("path").and_then(Json::str) {
                let p = PathBuf::from(fp);
                if p.is_dir() {
                    last_dir = Some(p);
                } else if let Some(parent) = p.parent() {
                    if parent.is_dir() {
                        last_dir = Some(parent.to_path_buf());
                    }
                }
            }
            if name == "ask_lead" {
                question = Some(args.get("question").and_then(Json::str).unwrap_or("(no question given)").to_string());
                break;
            }
            if name == "compact" {
                let s = args.get("summary").and_then(Json::str).unwrap_or("").trim().to_string();
                if s.is_empty() {
                    msgs.push(Msg::Tool { id, content: "ERROR: compact requires a non-empty summary string.".into() });
                    continue;
                }
                self_compact = Some(s);
                break;
            }
            let step_note = format!("{name} {}", cut(&args_s, 80));
            step_history.push(step_note.clone());
            let _ = tx.send(Ev::Note(i, step_note));
            // a tool of a server this agent was given is named server__tool
            let server_tool = name.split_once("__").and_then(|(p, t)| {
                extra.servers.iter().find(|s| s.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect::<String>() == p).map(|s| (s.clone(), t.to_string()))
            });
            let allowed = ["read", "find", "web", "pc", "calc"].contains(&name.as_str()) || (edit && (name == "write" || name == "run")) || server_tool.is_some();
            let r = if !allowed {
                Err(format!("{name} isn't available to helper agents"))
            } else {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &server_tool {
                    Some((srv, tool)) => extras::call_tool(srv, tool, &args),
                    None => crate::call(&name, &args, &mut st),
                }))
                .unwrap_or_else(|_| Err(format!("{name} failed inside kit")))
            };
            let text = match r {
                Ok(t) => t,
                Err(e) => format!("ERROR: {e}"),
            };
            let text = head_tail(&text, RESULT_CAP * 2 / 3, RESULT_CAP / 3);
            log.line(&format!("\n→ `{name}` {}\n\n```\n{}\n```", cut(&args_s, 300), head_tail(&text, 1200, 300)));
            msgs.push(Msg::Tool { id, content: text });
        }
        if killed_mid_tools {
            out.status = "killed".into();
            out.report = if !last_think.trim().is_empty() {
                format!("(killed) {}", tail(last_think.trim(), 500))
            } else {
                "(killed between tool calls)".into()
            };
            log.line(&format!("\n## Killed\n\n{}", out.report));
            break;
        }
        if let Some(q) = question {
            out.status = "question".into();
            out.report = format!("QUESTION for the lead: {q}");
            log.line(&format!("\n## Question for the lead\n\n{q}"));
            break;
        }
        if let Some(summary) = self_compact {
            compactions += 1;
            let removed = self_compact_msgs(&mut msgs, &summary, compactions);
            let _ = tx.send(Ev::Note(i, format!("compact (self: -{removed} msgs)")));
            log.line(&format!("\n→ `compact` (-{removed} messages)\n\n```\n{}\n```", cut(&summary, 600)));
            continue;
        }
        if capped == Cut::Note {
            // the last call's arguments were cut off: its tool result above is the error; say why
            log.line(&format!("\n_(cut off at {max_tokens} tokens in the middle of a tool call: told the model to be brief and write in parts)_"));
            msgs.push(msg("user", &cut_note(max_tokens)));
        }
        let mut just_compacted = false;
        if used > trim_at && (used >= 14_000 || used > final_at) {
            // Proactive auto-compaction: once past 85% of this helper's cap (and >= 14k tokens,
            // or right at final_at for a tight cap) with >= 4 rounds of history, collapse older
            // rounds into one compact progress digest so the helper can keep working cleanly.
            if compactions < 3 && msgs.len() >= 8 {
                let removed = compact_msgs(&mut msgs, &step_history, &last_think, 2);
                if removed > 0 {
                    compactions += 1;
                    just_compacted = true;
                    log.line(&format!("\n_(auto-compacted {removed} older messages at {used} tokens to save shared KV pool)_"));
                }
            } else {
                const TRIMMED: &str = "[older result removed to save context]";
                let idx: Vec<usize> = msgs.iter().enumerate().filter(|(_, m)| matches!(m, Msg::Tool { .. })).map(|(k, _)| k).collect();
                let reclaim: usize = idx.iter().rev().skip(2).filter_map(|&k| match &msgs[k] {
                    Msg::Tool { content, .. } if content != TRIMMED => Some(content.len().saturating_sub(TRIMMED.len())),
                    _ => None,
                }).sum();
                if reclaim >= 4_000 {
                    for &k in idx.iter().rev().skip(2) {
                        if let Msg::Tool { content, .. } = &mut msgs[k] {
                            if content != TRIMMED {
                                *content = TRIMMED.into();
                            }
                        }
                    }
                    just_compacted = true;
                    log.line(&format!("\n_(older tool results removed to save context: ~{} chars freed)_", reclaim));
                }
            }
        }
        if !just_compacted && used > final_at {
            wrap = true;
        }
    }
    out.rounds = rounds;
    out.secs = t0.elapsed().as_secs();
    out.git = task_dir.as_deref().and_then(probe_git_info).or_else(|| last_dir.as_deref().and_then(probe_git_info));
    let _ = std::fs::remove_file(kill_signal_path(&run_id, i));
    if let Some(ref g) = out.git {
        log.line(&format!(
            "\nGit handoff: `{}` on `{}` ({})",
            g.path,
            g.branch,
            if g.dirty == 0 { "clean".to_string() } else { format!("{} dirty", g.dirty) }
        ));
    }
    log.line(&format!("\n---\n{} · {} rounds · {} tokens of context · {} s", out.status, out.rounds, out.tokens, out.secs));
    let _ = tx.send(Ev::Done(i, out));
}

#[derive(Default)]
struct LiveAgent {
    name: String,
    title: String,
    status: String,
    action: String,
    rounds: usize,
    tokens: u64,
    secs: u64,
    feed: Vec<String>,
    report: String,
    think: String,
    uses: Vec<String>,
    tps: f32,
    git: Option<GitInfo>,
}

/// What Bionic's agents panel shows: written to agents\live.js as `window.__kitAgents = {...}`
/// (the panel loads it with a script tag; Bionic's window may not make network requests).
struct Live {
    run: String,
    model: String,
    effort: String,
    logs: String,
    started: u64,
    /// each agent's context cap this run, in tokens
    ctx_cap: u64,
    agents: Vec<LiveAgent>,
}

fn epoch_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// The file Bionic's panel reads.
pub fn live_path() -> PathBuf {
    data_dir().join("agents").join("live.js")
}

/// Slot ids the llama-server log parsers keep track of: the most a model can have (MAX_HELPERS + the
/// lead), with room to spare. Was 8, which lost the slots 8-11 of a 12-slot model.
const LOG_SLOTS: usize = MAX_HELPERS + 1 + 4;

/// Reads the last 12 KB of Bionic's newest llama-server log to get the exact hardware decode
/// speed (`tg_3s`) summed across every active GPU slot (Lead + all helpers + reviewer).
/// Fast (<0.2 ms), read-only, zero allocations on hot path beyond one 12 KB buffer.
fn parse_log_gpu_tps(tail: &str) -> (f32, usize) {
    // Track per-slot (latest_sec_of_day, tg_3s) and latest release sec; keep only slots still
    // active within 6 s of the newest timestamp seen in the tail.
    let mut slot_tps: [Option<(i64, f32)>; LOG_SLOTS] = [None; LOG_SLOTS];
    let mut slot_rel: [Option<i64>; LOG_SLOTS] = [None; LOG_SLOTS];
    let mut max_sec: i64 = -1;
    let mut cur_sec: i64 = -1;

    for line in tail.lines() {
        // Timestamps look like: [2026-12-12 18:21:20][DEBUG] ...
        if line.starts_with('[') && line.len() >= 20 {
            let b = line.as_bytes();
            if b[12].is_ascii_digit() && b[14] == b':' && b[15].is_ascii_digit() && b[17] == b':' && b[18].is_ascii_digit() {
                if let (Ok(hh), Ok(mm), Ok(ss)) = (
                    line[12..14].parse::<i64>(),
                    line[15..17].parse::<i64>(),
                    line[18..20].parse::<i64>(),
                ) {
                    cur_sec = hh * 3600 + mm * 60 + ss;
                    if cur_sec > max_sec {
                        max_sec = cur_sec;
                    }
                }
            }
        }
        if cur_sec < 0 {
            continue;
        }
        if let Some(pos) = line.find("slot print_timing: id") {
            let rest = &line[pos + "slot print_timing: id".len()..];
            let id_opt = rest.split('|').next().and_then(|s| s.trim().parse::<usize>().ok());
            if let (Some(id), Some(tg_pos)) = (id_opt, rest.find("tg_3s =")) {
                if id < slot_tps.len() {
                    let after = rest[tg_pos + "tg_3s =".len()..].trim_start();
                    if let Some(val) = after.split_whitespace().next().and_then(|s| s.parse::<f32>().ok()) {
                        if val.is_finite() && val >= 0.0 {
                            slot_tps[id] = Some((cur_sec, val));
                        }
                    }
                }
            }
        } else if let Some(pos) = line.find("slot      release: id") {
            let rest = &line[pos + "slot      release: id".len()..];
            if let Some(id) = rest.split('|').next().and_then(|s| s.trim().parse::<usize>().ok()) {
                if id < slot_rel.len() {
                    slot_rel[id] = Some(cur_sec);
                }
            }
        }
    }

    if max_sec < 0 {
        return (0.0, 0);
    }
    let mut sum = 0.0f32;
    let mut active = 0usize;
    for id in 0..slot_tps.len() {
        if let Some((sec, val)) = slot_tps[id] {
            let released = slot_rel[id].is_some_and(|r| r >= sec);
            let age = max_sec - sec;
            if !released && (0..=6).contains(&age) && val > 0.1 {
                sum += val;
                active += 1;
            }
        }
    }
    (sum, active)
}

/// Extracts the largest *current* slot token count from a llama-server log tail by tracking
/// each slot's latest `slot release: id X | ... n_tokens = N` value (so compacting Lead from
/// 122k -> 9k drops its reported size immediately instead of keeping an old 122k peak).
fn parse_log_max_tokens(tail: &str, pool: u64) -> u64 {
    let mut per_slot: [u64; LOG_SLOTS] = [0; LOG_SLOTS];
    let mut saw_slot = false;
    let mut fallback: u64 = 0;
    for line in tail.lines() {
        let Some(pos) = line.find("n_tokens =") else { continue };
        let after = line[pos + "n_tokens =".len()..].trim_start();
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        let Ok(v) = digits.parse::<u64>() else { continue };
        if v > pool {
            continue;
        }
        if let Some(rp) = line.find("slot      release: id") {
            let rest = &line[rp + "slot      release: id".len()..];
            if let Some(id) = rest.split('|').next().and_then(|s| s.trim().parse::<usize>().ok()) {
                if id < per_slot.len() {
                    per_slot[id] = v;
                    saw_slot = true;
                    continue;
                }
            }
        }
        if v > 0 {
            fallback = v;
        }
    }
    if saw_slot {
        per_slot.into_iter().max().unwrap_or(0)
    } else {
        fallback
    }
}

/// The lead chat's tokens in the pool the helpers will share: Bionic's llama-server log only
/// describes Bionic's pool, so with helpers on a Basalt that answers the lead uses none of it (Basalt's own
/// requests are in its `kv.used`, which `Limits::cap` reads).
fn lead_tokens() -> u64 {
    if crate::basalt::active_port().is_some() { 0 } else { read_lead_slot_tokens() }
}

pub fn read_lead_slot_tokens() -> u64 {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else { return 0 };
    let base = home.join(r".lmstudio\apps\bionic\server-logs");
    let Ok(months) = std::fs::read_dir(&base) else { return 0 };
    let Some(month_dir) = months.flatten().filter(|e| e.path().is_dir()).max_by_key(|e| e.file_name()) else { return 0 };
    let Ok(files) = std::fs::read_dir(month_dir.path()) else { return 0 };
    let Some(log_entry) = files
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
    else {
        return 0;
    };
    let fresh = log_entry
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|m| m.elapsed().ok())
        .is_some_and(|e| e <= Duration::from_secs(600));
    if !fresh {
        return 0;
    }
    let Ok(mut f) = std::fs::File::open(log_entry.path()) else { return 0 };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(64 * 1024);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return 0;
    }
    let mut buf = Vec::with_capacity((len - start) as usize);
    if f.read_to_end(&mut buf).is_err() {
        return 0;
    }
    parse_log_max_tokens(&String::from_utf8_lossy(&buf), log_pool_ceiling())
}

pub fn read_gpu_tps() -> (f32, usize) {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else { return (0.0, 0) };
    let base = home.join(r".lmstudio\apps\bionic\server-logs");
    let Ok(months) = std::fs::read_dir(&base) else { return (0.0, 0) };
    let latest_month = months.flatten().filter(|e| e.path().is_dir()).max_by_key(|e| e.file_name());
    let Some(month_dir) = latest_month else { return (0.0, 0) };
    let Ok(files) = std::fs::read_dir(month_dir.path()) else { return (0.0, 0) };
    let latest_log = files
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "log"))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
    let Some(log_entry) = latest_log else { return (0.0, 0) };
    // Ignore stale log files not written in the last 10 seconds
    let fresh = log_entry
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|m| m.elapsed().ok())
        .is_some_and(|e| e <= Duration::from_secs(10));
    if !fresh {
        return (0.0, 0);
    }
    let Ok(mut f) = std::fs::File::open(log_entry.path()) else { return (0.0, 0) };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(12 * 1024);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return (0.0, 0);
    }
    let mut buf = Vec::with_capacity((len - start) as usize);
    if f.read_to_end(&mut buf).is_err() {
        return (0.0, 0);
    }
    parse_log_gpu_tps(&String::from_utf8_lossy(&buf))
}

impl Live {
    fn write(&self, active: bool) {
        let (gpu_tps, gpu_slots) = if active { read_gpu_tps() } else { (0.0, 0) };
        let q = |s: &str| json::quote(s);
        let agents: Vec<String> = self
            .agents
            .iter()
            .map(|a| {
                let feed: Vec<String> = a.feed.iter().map(|f| q(f)).collect();
                let git_json = match &a.git {
                    Some(g) => format!(
                        ",\"git\":{{\"path\":{},\"branch\":{},\"dirty\":{}}}",
                        q(&g.path),
                        q(&g.branch),
                        g.dirty
                    ),
                    None => String::new(),
                };
                format!(
                    "{{\"name\":{},\"title\":{},\"status\":{},\"action\":{},\"rounds\":{},\"tokens\":{},\"secs\":{},\"feed\":[{}],\"report\":{},\"think\":{},\"uses\":[{}],\"tps\":{:.1}{}}}",
                    q(&a.name),
                    q(&a.title),
                    q(&a.status),
                    q(&a.action),
                    a.rounds,
                    a.tokens,
                    a.secs,
                    feed.join(","),
                    q(&a.report),
                    q(&a.think),
                    a.uses.iter().map(|u| q(u)).collect::<Vec<_>>().join(","),
                    a.tps,
                    git_json
                )
            })
            .collect();
        let body = format!(
            "window.__kitAgents = {{\"run\":{},\"model\":{},\"effort\":{},\"logs\":{},\"started\":{},\"updated\":{},\"active\":{active},\"pid\":{},\"ctxCap\":{},\"gpuTps\":{:.1},\"gpuSlots\":{},\"agents\":[{}]}};\n",
            q(&self.run),
            q(&self.model),
            q(&self.effort),
            q(&self.logs),
            self.started,
            epoch_ms(),
            std::process::id(),
            self.ctx_cap,
            gpu_tps,
            gpu_slots,
            agents.join(",")
        );
        let _g = live_lock();
        write_atomic(&live_path(), &body);
    }
}

/// Every write of live.js holds this: the run, the heartbeat and agents_wait all rewrite it,
/// and a read-change-write must not undo another thread's newer write.
fn live_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

/// Write then rename, so the panel never loads half a file. The temp file is removed if the
/// rename fails.
fn write_atomic(p: &Path, body: &str) -> bool {
    let tmp = p.with_extension("js.tmp");
    if std::fs::write(&tmp, body).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    if std::fs::rename(&tmp, p).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

/// While a run is active, refreshes live.js's "updated" every 5 s, even when no agent has news
/// (a long tool call), so the panel can tell a quiet run from a dead one.
/// Only one heartbeat thread at a time: one still running from the last run (it notices the run
/// ended only at its next 5 s tick) serves the new run too.
fn heartbeat() {
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    static ON: AtomicBool = AtomicBool::new(false);
    let active = || slot().0.lock().map(|g| g.active).unwrap_or(false);
    if ON.swap(true, SeqCst) {
        return;
    }
    let spawned = std::thread::Builder::new().name("kit-heartbeat".into()).spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(5));
            if !active() {
                ON.store(false, SeqCst);
                // a run started between the check and the store saw ON set and spawned nothing:
                // keep beating for it
                if !active() || ON.swap(true, SeqCst) {
                    return;
                }
                continue;
            }
            let p = live_path();
            let _g = live_lock();
            let Ok(t) = std::fs::read_to_string(&p) else { continue };
            let Some(a) = t.find("\"updated\":") else { continue };
            let from = a + "\"updated\":".len();
            let to = from + t[from..].find(',').unwrap_or(0);
            let body = format!("{}{}{}", &t[..from], epoch_ms(), &t[to..]);
            write_atomic(&p, &body);
        }
    });
    if spawned.is_err() {
        ON.store(false, SeqCst);
    }
}

/// At kit's start: a live.js still marked active whose kit is gone (Bionic was closed or kit
/// crashed mid-run) is rewritten as stopped, so the panel doesn't show agents working forever.
pub fn clear_stale_run() {
    let p = live_path();
    let Ok(t) = std::fs::read_to_string(&p) else { return };
    if !t.contains("\"active\":true") {
        return;
    }
    let pid: u32 = t.split("\"pid\":").nth(1).and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).and_then(|n| n.parse().ok()).unwrap_or(0);
    if pid == std::process::id() {
        return;
    }
    if pid != 0 {
        let filter = format!("PID eq {pid}");
        let alive = crate::sys::exec("tasklist", &["/FI", &filter, "/NH", "/FO", "CSV"], None, Duration::from_secs(10))
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("kit.exe"))
            .unwrap_or(true);
        if alive {
            return;
        }
    }
    let fixed = t.replacen("\"active\":true", "\"active\":false,\"interrupted\":true", 1).replace("\"status\":\"working\"", "\"status\":\"stopped\"");
    let _g = live_lock();
    write_atomic(&p, &fixed);
}

/// The background run: the coordinator starts it and keeps working in its own slot (no idle
/// model slot holding memory), then collects the reports with `wait`.
#[derive(Default)]
struct Slot {
    active: bool,
    result: Option<Result<String, String>>,
    /// Non-destructive copy of the most recent finished run's reports so a timed-out agents_wait
    /// or Lead compaction never loses completed helper reports.
    last_report: Option<String>,
    status: String,
    /// when the run finished; its reports wait for agents_wait until then + UNCOLLECTED
    done_at: Option<Instant>,
}

/// How long finished reports nobody collected yet are kept from a new run (one kit serves every
/// Bionic chat: another chat's `agents` must not overwrite them). A minute is enough for the chat
/// that started the run to call agents_wait; a small model can't be told to come back later.
const UNCOLLECTED: Duration = Duration::from_secs(60);

/// What a second `agents` call hears while a run is busy or its reports aren't collected yet.
const BUSY: &str = "Helper agents are busy with an earlier job. If you started it, call agents_wait to get its reports; otherwise try again later.";

/// Whether a new run must wait: one is going, or the last one's reports were finished less than
/// UNCOLLECTED ago and nobody took them.
fn slot_busy(g: &Slot) -> bool {
    g.active || (g.result.is_some() && g.done_at.is_some_and(|t| t.elapsed() < UNCOLLECTED))
}

fn slot() -> &'static (std::sync::Mutex<Slot>, std::sync::Condvar) {
    static S: std::sync::OnceLock<(std::sync::Mutex<Slot>, std::sync::Condvar)> = std::sync::OnceLock::new();
    S.get_or_init(Default::default)
}

/// Starts the agents in the background and returns at once.
pub fn start(tasks: Vec<String>, names: Vec<String>, uses: Vec<String>, edit: bool, minutes: u64, effort: String) -> Result<String, String> {
    // where the helpers go, decided once (the gate whenever its Basalt is up or the lead is on it; never Bionic's
    // own model beside a Basalt), then how many the model has slots for and the pool they share
    let route = helper_route()?;
    let lim = route_limits(&route);
    lim.check(tasks.len())?;
    let fresh = || Slot { active: true, result: None, last_report: None, status: format!("{} agents starting", tasks.len()), done_at: None };
    if crate::serial() {
        // KIT_SERIAL=1: the old check, with the lock held over it (one chat at a time, so the
        // caller's own run)
        let mut g = slot().0.lock().map_err(|_| "agents state poisoned")?;
        if g.active {
            return Err("agents are still working: call agents_wait for their reports first".into());
        }
        // check the model now, so the coordinator hears about a problem right away
        route_model(&route)?;
        *g = fresh();
    } else {
        // calls run side by side now, so this may be another chat: agents_wait would hand it the
        // first chat's reports
        let busy = |m: &std::sync::Mutex<Slot>| m.lock().map(|g| slot_busy(&g)).map_err(|_| "agents state poisoned");
        if busy(&slot().0)? {
            return Err(BUSY.into());
        }
        // the model check is an HTTP call (and may start the server): not under the lock, which
        // agents_wait and the heartbeat also take. Check the model now, so the coordinator hears
        // about a problem right away.
        route_model(&route)?;
        let mut g = slot().0.lock().map_err(|_| "agents state poisoned")?;
        // another call may have started a run while the model was checked
        if slot_busy(&g) {
            return Err(BUSY.into());
        }
        *g = fresh();
    }
    let n = tasks.len();
    let lead_tok = lead_tokens();
    let live_cap = lim.cap(n, lead_tok)?;
    std::thread::spawn(move || {
        let mut progress = |s: &str| {
            if let Ok(mut g) = slot().0.lock() {
                g.status = s.to_string();
            }
            slot().1.notify_all();
        };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&tasks, &names, &uses, edit, minutes, &effort, lim, &route, &mut progress)))
            .unwrap_or_else(|_| Err("agents failed inside kit (a bug)".into()));
        if let Ok(mut g) = slot().0.lock() {
            g.active = false;
            if let Ok(ref txt) = r {
                g.last_report = Some(txt.clone());
            }
            g.result = Some(r);
            g.done_at = Some(Instant::now());
        }
        slot().1.notify_all();
    });
    heartbeat();
    let warn = if lead_tok > LEAD_RESERVE {
        format!(" Note: Lead context is high (~{}k / {}k), so helpers were auto-capped to {}k each with auto-compaction. Compact Lead or start a fresh chat soon.", lead_tok / 1024, lim.pool / 1000, live_cap.0 / 1024)
    } else {
        String::new()
    };
    let mode_s = if edit { "edit+run" } else { "read-only (pass edit=true for write/run)" };
    Ok(format!(
        "Started {n} agents in the background ({mode_s}, {minutes} min limit, {}k of context each, auto-compaction enabled).{warn} Do your own part of the job now with your tools; when you're done, call agents_wait to get their reports.",
        live_cap.0 / 1024
    ))
}

/// live.js marked as collected (the coordinator has the reports): the panel drops its dot.
fn mark_collected(t: &str) -> String {
    if t.contains("\"collected\":true") {
        return t.to_string();
    }
    t.replacen("\"active\":false,", "\"active\":false,\"collected\":true,", 1)
}

/// Non-blocking 1 ms status check for Lead: shows live helper progress (rounds, ctx, status)
/// while a run is active, or returns the last run's saved reports/digest without deleting them.
pub fn status(include_reports: bool) -> Result<String, String> {
    if let Ok(g) = slot().0.lock() {
        if !g.active && include_reports {
            if let Some(ref rep) = g.last_report {
                return Ok(rep.clone());
            }
        }
    }
    let p = live_path();
    let Ok(raw) = std::fs::read_to_string(&p) else {
        return Ok("No helper agents are running and no run log exists.".into());
    };
    let json_s = raw
        .trim()
        .strip_prefix("window.__kitAgents = ")
        .unwrap_or(raw.trim())
        .trim_end_matches(';');
    let Ok(j) = json::parse(json_s) else {
        return Ok("Could not parse live.js.".into());
    };
    let run_id = j.get("run").and_then(Json::str).unwrap_or("?");
    let active = matches!(j.get("active"), Some(Json::Bool(true)));
    let gpu_tps = j.get("gpuTps").and_then(Json::num).unwrap_or(0.0);
    let mut out = vec![format!(
        "Run {run_id} ({}{}):",
        if active { "active" } else { "finished" },
        if gpu_tps > 0.5 { format!(", {:.0} GPU tok/s", gpu_tps) } else { String::new() }
    )];
    if let Some(Json::Arr(arr)) = j.get("agents") {
        for a in arr {
            let name = a.get("name").and_then(Json::str).unwrap_or("?");
            let st = a.get("status").and_then(Json::str).unwrap_or("?");
            let rounds = a.get("rounds").and_then(Json::num).unwrap_or(0.0) as u64;
            let tok = a.get("tokens").and_then(Json::num).unwrap_or(0.0) as u64;
            let act = a.get("action").and_then(Json::str).unwrap_or("");
            let rep = a.get("report").and_then(Json::str).unwrap_or("").trim();
            let git_tag = a.get("git").and_then(|g| {
                let br = g.get("branch").and_then(Json::str)?;
                let d = g.get("dirty").and_then(Json::num).unwrap_or(0.0) as usize;
                let p = g.get("path").and_then(Json::str).unwrap_or("");
                Some(format!(" [git: {br} · {}{}]", if d == 0 { "clean".to_string() } else { format!("{d} dirty") }, if p.is_empty() { String::new() } else { format!(" @ {p}") }))
            }).unwrap_or_default();
            out.push(format!(
                "- {name}: {st} ({rounds}r, {}k{}){git_tag}",
                tok / 1024,
                if !act.is_empty() && st == "working" { format!(", {}", cut(act, 60)) } else { String::new() }
            ));
            if include_reports && !rep.is_empty() {
                out.push(format!("  Report: {}", cut(rep, 600)));
            }
        }
    }
    Ok(out.join("\n"))
}

/// Waits up to `seconds` for the running agents: their reports when they're done, else where
/// they are so far.
pub fn wait(seconds: u64, progress: &mut dyn FnMut(&str)) -> Result<String, String> {
    let (m, cv) = slot();
    let until = Instant::now() + Duration::from_secs(seconds);
    let mut g = m.lock().map_err(|_| "agents state poisoned")?;
    let mut last = String::new();
    loop {
        if let Some(r) = g.result.take() {
            // the coordinator has the reports now: the panel drops its question dot
            let p = live_path();
            let _l = live_lock();
            if let Ok(t) = std::fs::read_to_string(&p) {
                write_atomic(&p, &mark_collected(&t));
            }
            return r;
        }
        if !g.active {
            return Err("no agents are running; start some with the agents tool".into());
        }
        let now = Instant::now();
        if now >= until {
            return Ok(format!("Still working after {seconds} s ({}). Call agents_wait again, or keep working on your own part.", g.status));
        }
        let (ng, _) = cv.wait_timeout(g, (until - now).min(Duration::from_secs(10))).map_err(|_| "agents state poisoned")?;
        g = ng;
        if g.status != last {
            last = g.status.clone();
            progress(&last);
        }
    }
}

/// The request's reasoning_effort for the coordinator's low / medium / high. The model's chat
/// template knows off / low / high / xhigh (no medium), so medium = high and high = xhigh.
/// Off is sent as the OpenAI word "none": Bionic's API maps the request's value onto the model's
/// Reasoning Effort field, and none arrives in the template as off (its server log of
/// 2026-12-11 22:02 shows a request with "none" reaching the template as reasoning_effort=off).
/// "off" is not an OpenAI value, so it isn't sent.
fn api_effort(effort: &str) -> &'static str {
    match effort.trim().to_ascii_lowercase().as_str() {
        "medium" => "high",
        "high" | "xhigh" => "xhigh",
        "off" | "none" => "none",
        _ => "low",
    }
}

/// Run log folders kept in agents\ (newest first); older ones are deleted when a run starts.
const KEEP_RUNS: usize = 50;

/// Whether `n` is a run folder's name, yyyymmdd-hhmmss.
pub fn is_run_name(n: &str) -> bool {
    n.len() == 15 && n.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'-' } else { b.is_ascii_digit() })
}

/// Deletes all but the newest `keep` run folders in `dir`. Only folders named like a run are
/// touched (live.js and anything else stays).
fn prune_runs(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut runs: Vec<PathBuf> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()) && is_run_name(&e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect();
    if runs.len() > keep {
        runs.sort(); // the names are times, so oldest first
        for old in &runs[..runs.len() - keep] {
            let _ = std::fs::remove_dir_all(old);
        }
    }
}

/// Runs the agents and returns their reports. `progress` gets a line as each one works.
#[allow(clippy::too_many_arguments)]
pub fn run(tasks: &[String], names: &[String], uses: &[String], edit: bool, minutes: u64, effort: &str, lim: Limits, route: &Route, progress: &mut dyn FnMut(&str)) -> Result<String, String> {
    let effort = api_effort(effort);
    lim.check(tasks.len())?;
    let cap = lim.cap(tasks.len(), lead_tokens()).unwrap_or_else(|_| lim.cap_idle(tasks.len()));
    // the route `start` decided: asked again here, one slow /props probe could send the run to Bionic's server
    let port = route.port();
    let model = route_model(route)?;
    let t = sys::local_time();
    let run_id = format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second);
    let dir = data_dir().join("agents").join(&run_id);
    let _ = std::fs::create_dir_all(&dir);
    prune_runs(&data_dir().join("agents"), KEEP_RUNS);
    clear_kill_signals(&run_id);
    let deadline = Instant::now() + Duration::from_secs(minutes * 60);
    let t0 = Instant::now();
    let (tx, rx) = mpsc::channel();
    // each agent gets the tool servers and skills its task names (or the coordinator's `use`)
    let mut cache = std::collections::HashMap::new();
    let mut given: Vec<Vec<String>> = Vec::new();
    for (i, task) in tasks.iter().enumerate() {
        let extra = extras_for(task, uses, &mut cache);
        given.push(extra.names.clone());
        let (tx, task, model, run_id_c) = (tx.clone(), task.clone(), model.clone(), run_id.clone());
        let log = dir.join(format!("agent-{}.md", i + 1));
        std::thread::spawn(move || {
            // a bug in one helper becomes its failed report instead of a silently missing one
            let started = Instant::now();
            let done = tx.clone();
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| agent(i, run_id_c, task, edit, effort, extra, port, model, deadline, cap, log, tx))).is_err() {
                let report = "(no report: this helper failed inside kit)".to_string();
                let _ = done.send(Ev::Done(i, Outcome { report, status: "failed: a bug in kit".into(), rounds: 0, tokens: 0, secs: started.elapsed().as_secs(), git: None }));
            }
        });
    }
    drop(tx);
    let mut done: Vec<Option<Outcome>> = (0..tasks.len()).map(|_| None).collect();
    let mut live = Live {
        run: dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        model: model.clone(),
        effort: effort.to_string(),
        logs: dir.display().to_string(),
        started: epoch_ms(),
        ctx_cap: cap.0,
        agents: tasks.iter().zip(&given).enumerate().map(|(k, (t, g))| LiveAgent { name: names.get(k).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("Agent {}", k + 1)), title: title(t), status: "working".into(), action: "starting".into(), uses: g.clone(), ..Default::default() }).collect(),
    };
    live.write(true);
    let mut last_write = Instant::now();
    for ev in rx {
        let mut urgent = true;
        let t = t0.elapsed().as_secs();
        match ev {
            Ev::Note(i, s) => {
                progress(&format!("agent {}: {s}", i + 1));
                let a = &mut live.agents[i];
                a.action = s.clone();
                a.feed.push(s);
                if a.feed.len() > 12 {
                    a.feed.remove(0);
                }
                a.secs = t;
            }
            Ev::Think(i, s) => {
                live.agents[i].think = s;
                urgent = false;
            }
            Ev::Rate(i, r) => {
                live.agents[i].tps = r;
                urgent = false;
            }
            Ev::Busy(i, s) => {
                live.agents[i].action = s;
                live.agents[i].secs = t;
            }
            Ev::Round(i, r, used) => {
                let a = &mut live.agents[i];
                a.rounds = r;
                a.tokens = used;
                a.secs = t;
            }
            Ev::Done(i, o) => {
                progress(&format!("agent {} {}", i + 1, o.status));
                let a = &mut live.agents[i];
                a.status = o.status.clone();
                a.action = String::new();
                a.tps = 0.0;
                // Compact finished agent state immediately: clear live thinking text, keep only
                // the last 4 feed items, and cap the report shown/returned to Lead (full report
                // stays on disk in agent-N.md).
                a.think.clear();
                if a.feed.len() > 4 {
                    let drop_n = a.feed.len() - 4;
                    a.feed.drain(..drop_n);
                }
                a.rounds = o.rounds;
                a.tokens = o.tokens;
                a.secs = o.secs;
                a.git = o.git.clone();
                let compact_rep = head_tail(&o.report, 1600, 600);
                a.report = compact_rep.clone();
                done[i] = Some(Outcome { report: compact_rep, ..o });
            }
        }
        // reasoning updates come several times a second: write at most every 300 ms for those
        if urgent || last_write.elapsed() >= Duration::from_millis(300) {
            live.write(done.iter().any(Option::is_none));
            last_write = Instant::now();
        }
    }
    let secs = t0.elapsed().as_secs();
    let mut s = format!("{} agents on {model}, {} min {} s in total. Logs: {}\n", tasks.len(), secs / 60, secs % 60, dir.display());
    let mut summary = String::from("| agent | status | rounds | context | time |\n|---|---|---|---|---|\n");
    for (i, o) in done.iter().enumerate() {
        let Some(o) = o else { continue };
        let git_line = match &o.git {
            Some(g) => format!("\nGit: `{}` on `{}` ({})\n", g.path, g.branch, if g.dirty == 0 { "clean".to_string() } else { format!("{} dirty", g.dirty) }),
            None => String::new(),
        };
        s.push_str(&format!("\n## {}. {}: {} ({}, {} rounds, {}k tokens, {} s){git_line}\n{}\n", i + 1, live.agents[i].name, title(&tasks[i]), o.status, o.rounds, o.tokens / 1000, o.secs, o.report));
        summary.push_str(&format!("| {} {} | {} | {} | {}k | {} s |\n", i + 1, title(&tasks[i]), o.status, o.rounds, o.tokens / 1000, o.secs));
    }
    clear_kill_signals(&run_id);
    extras::shutdown();
    let _ = std::fs::write(dir.join("summary.md"), format!("# Agents run, {} s\n\n{summary}", secs));
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_slot_tokens_drops_after_compaction() {
        let log = "\
[2026-12-12 20:10:00][DEBUG] I slot      release: id  2 | task 1 | stop processing: n_tokens = 122500, truncated = 0
[2026-12-12 20:12:00][DEBUG] I slot      release: id  2 | task 2 | stop processing: n_tokens = 9400, truncated = 0
[2026-12-12 20:12:05][DEBUG] I slot      release: id  0 | task 3 | stop processing: n_tokens = 6200, truncated = 0
";
        assert_eq!(parse_log_max_tokens(log, POOL_CAP), 9400);
    }

    #[test]
    fn log_parsers_see_every_slot_of_a_12_slot_model_and_a_big_pool() {
        // the lead sits on slot 9 with 300k tokens (pool 524,288); slot 3 is a helper
        let log = "\
[2026-12-18 20:10:00][DEBUG] I slot      release: id  9 | task 1 | stop processing: n_tokens = 300000, truncated = 0
[2026-12-18 20:10:01][DEBUG] I slot      release: id  3 | task 2 | stop processing: n_tokens = 5000, truncated = 0
";
        assert_eq!(parse_log_max_tokens(log, 524_288), 300_000);
        // a number above the pool is noise, as before
        assert_eq!(parse_log_max_tokens(log, POOL_CAP), 5_000);
        let tps = "\
[2026-12-18 20:10:00][DEBUG] 0.00.000.000 I slot print_timing: id  1 | task 7 | n_gen = 100, tg = 30.00 t/s, tg_3s = 30.00 t/s
[2026-12-18 20:10:01][DEBUG] 0.00.000.001 I slot print_timing: id 10 | task 8 | n_gen = 100, tg = 20.00 t/s, tg_3s = 20.00 t/s
";
        let (sum, slots) = parse_log_gpu_tps(tps);
        assert_eq!(slots, 2);
        assert!((sum - 50.0).abs() < 0.05, "got {sum}");
    }

    #[test]
    fn parses_git_porcelain_branch_and_dirty_count() {
        let clean = "## qwen/r7-clippy...origin/qwen/r7-clippy\n";
        assert_eq!(parse_git_porcelain(clean), Some(("qwen/r7-clippy".into(), 0)));
        let dirty = "## main...origin/main [ahead 1]\n M src/main.rs\n?? notes.txt\n";
        assert_eq!(parse_git_porcelain(dirty), Some(("main".into(), 2)));
        let fresh = "## No commits yet on feat-x\n?? a.txt\n";
        assert_eq!(parse_git_porcelain(fresh), Some(("feat-x".into(), 1)));
        assert_eq!(parse_git_porcelain(""), None);
    }

    #[test]
    fn kill_signal_validates_run_and_slot() {
        assert!(write_kill_signal("../evil", 0).is_err());
        assert!(write_kill_signal("20261212-193000", MAX_HELPERS).is_err());
        assert!(is_run_name("20261212-193000"));
        assert!(!is_run_name("not-a-run"));
    }

    #[test]
    fn messages_and_tools_are_well_formed() {
        let r = render(&[msg("system", "s"), msg("user", "u"), Msg::Tool { id: "1".into(), content: "x".into() }]);
        let Json::Arr(a) = json::parse(&r).unwrap() else { panic!("not an array") };
        assert!(a.iter().all(|m| m.get("role").is_some()), "{r}");
        for edit in [false, true] {
            let Json::Arr(t) = json::parse(&tool_defs(edit)).unwrap() else { panic!("tools not an array") };
            assert!(t.iter().all(|x| x.get("type").and_then(Json::str) == Some("function")));
            let names: Vec<&str> = t.iter().filter_map(|x| x.get("function")?.get("name")?.str()).collect();
            assert!(names.contains(&"ask_lead") && names.contains(&"read"), "{names:?}");
            assert_eq!(names.contains(&"run"), edit);
        }
        assert!(mentions("Draw the hero in Aseprite, 16x16", "aseprite") && !mentions("asepritex", "aseprite"));
    }

    #[test]
    fn caps_fit_the_shared_pool() {
        assert_eq!(cap_for(1, POOL_CAP).0, 65_536);
        // today's numbers in the 131,072 pool: 1 = 64k, 2 = 44k, 3 = 29k, 4 = 22k
        assert_eq!([1, 2, 3, 4].map(|n| cap_for(n, POOL_CAP).0 / 1024), [64, 44, 29, 22]);
        let mut last = u64::MAX;
        for n in 1..=MAX_AGENTS {
            let (cap, trim, fin) = cap_for(n, POOL_CAP);
            assert!(LEAD_RESERVE + n as u64 * cap <= POOL_CAP, "{n} agents at {cap} overflow the pool");
            assert!(cap <= MAX_CAP && cap <= last && cap % 1024 == 0);
            assert!(trim < fin && fin < cap, "{n}: {trim} {fin} {cap}");
            // the report round's max_tokens (cap / 4, at most 6000) stays near the cap
            assert!(fin + (cap / 4).min(6_000) <= cap + cap / 8);
            last = cap;
        }
        assert_eq!(cap_for(0, POOL_CAP), cap_for(1, POOL_CAP));
    }

    #[test]
    fn limits_follow_the_slots_and_pool_of_the_loaded_model() {
        // (slots, pool) of the tuned models -> (helpers, pool, per-helper context in k with all of them running)
        for (slots, pool, max, ctx_k) in [(3, 65_536, 2, 12), (4, 131_072, 3, 29), (12, 393_216, 11, 31), (12, 524_288, 11, 42)] {
            let lim = Limits::of(slots, pool);
            assert_eq!((lim.max, lim.pool, lim.slots), (max, pool, slots));
            assert_eq!(lim.check(max), Ok(()));
            assert!(lim.check(max + 1).is_err() && lim.check(0).is_err());
            let (cap, _, _) = cap_for(max, pool);
            assert_eq!(cap / 1024, ctx_k, "{slots} slots / {pool}");
            // every helper fits next to the lead's reserve, and the live check agrees with a quiet lead
            assert!(LEAD_RESERVE + max as u64 * cap <= pool);
            assert_eq!(cap_for_live(max, 10_000, pool).unwrap().0, cap);
        }
        // one slot: no helpers, and the call hears why
        let one = Limits::of(1, 92_160);
        assert_eq!(one.max, 0);
        assert_eq!(one.check(1), Err("The loaded model has one slot, so helper agents can't run beside this chat.".to_string()));
        // two slots: one helper; a lot of slots: at most MAX_HELPERS (19 = a 20-slot model's lead + 19)
        assert_eq!(Limits::of(2, 65_536).max, 1);
        assert_eq!(Limits::of(13, 524_288).max, 12);
        assert_eq!(Limits::of(16, 524_288).max, 15);
        assert_eq!(Limits::of(20, 524_288).max, 19);
        assert_eq!(Limits::of(21, 524_288).max, MAX_HELPERS);
        assert_eq!(Limits::of(500, 524_288).max, MAX_HELPERS);
        assert_eq!(MAX_HELPERS, 19);
        // what isn't known stays as today
        assert_eq!(Limits::of(0, 0), FIXED);
        assert_eq!(Limits::of(0, 65_536), Limits { max: 4, pool: 65_536, slots: 0, kv: None });
        assert_eq!(Limits::of(6, 0), Limits { max: 5, pool: POOL_CAP, slots: 6, kv: None });
        // the error for too many tasks names the limit (and the slots when they are known)
        assert_eq!(FIXED.check(5), Err("give 1 to 4 tasks".to_string()));
        assert_eq!(Limits::of(4, 131_072).check(4), Err("give 1 to 3 tasks: the loaded model has 4 slots and you use one".to_string()));
        // a pool smaller than the lead's reserve refuses cleanly instead of underflowing
        assert_eq!(cap_for(1, 30_000).0, 0);
        assert!(cap_for_live(1, 0, 30_000).unwrap_err().contains("30k KV pool"));
    }

    #[test]
    fn model_status_to_limits_and_the_fixed_switch() {
        let spark = ModelStatus { id: "local/spark-optimal".into(), parallel: 12, pool: 524_288, basalt: None };
        assert_eq!(limits_for(false, Some(&spark)), Limits { max: 11, pool: 524_288, slots: 12, kv: None });
        // KIT_AGENTS_FIXED=1: today's constants, whatever is loaded
        assert_eq!(limits_for(true, Some(&spark)), FIXED);
        assert_eq!(FIXED, Limits { max: MAX_AGENTS, pool: POOL_CAP, slots: 0, kv: None });
        // nothing known, or nothing loaded: today's constants
        assert_eq!(limits_for(false, None), FIXED);
        assert_eq!(limits_for(false, Some(&ModelStatus::default())), FIXED);
    }

    #[test]
    fn the_ticker_file_gives_the_model_status_while_it_is_fresh() {
        let f = |model: &str, updated: u64| format!("window.__kitGpu = {{\"tps\":0.0,\"slots\":0,\"tokens\":0,\"updated\":{updated},\"loadedModel\":{model},\"parallel\":3,\"pool\":65536}};\n");
        let want = Some(ModelStatus { id: "local/mistral-5-nano-optimal".into(), parallel: 3, pool: 65_536, basalt: None });
        assert_eq!(parse_gpu_js(&f("\"local/mistral-5-nano-optimal\"", 1_800_000_000_000), 1_800_000_020_000), want);
        // older than 30 s, nothing loaded (""), not known (null), or not the file: no status
        assert_eq!(parse_gpu_js(&f("\"local/mistral-5-nano-optimal\"", 1_800_000_000_000), 1_800_000_031_000), None);
        assert_eq!(parse_gpu_js(&f("\"\"", 1_800_000_000_000), 1_800_000_001_000), None);
        assert_eq!(parse_gpu_js(&f("null", 1_800_000_000_000), 1_800_000_001_000), None);
        assert_eq!(parse_gpu_js("garbage", 0), None);
    }

    #[test]
    fn the_tool_text_says_the_real_limit_and_today_text_stays_word_for_word() {
        let old = "Start up to 4 helper agents (3 is fastest: the model has 4 slots and you use one) in the background, each on its own task with its own context (64k alone, less when several share the model: 4 get 22k each), kit's read, find, web, pc and calc tools, the Bionic skills and your other MCP servers.";
        let shell = r#"{"description":"__AGENTS_HEAD__ in the background, each on its own task with its own context __AGENTS_CTX__, kit's read, find, web, pc and calc tools, the Bionic skills and your other MCP servers.","tasks":"__AGENTS_TASKS__, each with everything its agent needs to know"}"#;
        let pair = |lim| {
            let j = json::parse(&fill_text(shell, lim)).unwrap();
            (j.get("description").and_then(Json::str).unwrap().to_string(), j.get("tasks").and_then(Json::str).unwrap().to_string())
        };
        // no live numbers: exactly the old words
        assert_eq!(pair(FIXED), (old.to_string(), "1-4 self-contained tasks, each with everything its agent needs to know".to_string()));
        // Qwen 4 Optimal: 4 slots -> 3 helpers; Mistral 5 Nano Optimal: 3 slots -> 2 helpers
        let (q, qt) = pair(Limits::of(4, 131_072));
        assert!(q.starts_with("Start up to 3 helper agents (the model has 4 slots and you use one) in the background"), "{q}");
        assert!(q.contains("(64k alone, less when several share the model: 3 get 29k each)"), "{q}");
        assert_eq!(qt, "1-3 self-contained tasks, each with everything its agent needs to know");
        let (m, _) = pair(Limits::of(3, 65_536));
        assert!(m.starts_with("Start up to 2 helper agents (the model has 3 slots") && m.contains("(24k alone, less when several share the model: 2 get 12k each)"), "{m}");
        let (s, st) = pair(Limits::of(12, 524_288));
        assert!(s.starts_with("Start up to 11 helper agents (the model has 12 slots") && s.contains("11 get 42k each)"), "{s}");
        assert!(st.starts_with("1-11 self-contained tasks"));
        // two slots: one helper; one slot: says so
        let (two, two_t) = pair(Limits::of(2, 131_072));
        assert!(two.starts_with("Start 1 helper agent (the model has 2 slots and you use one) in the background") && two.contains("own context (64k),"), "{two}");
        assert!(two_t.starts_with("1 self-contained task,"));
        let (one, _) = pair(Limits::of(1, 92_160));
        assert!(one.starts_with("Not usable now (the loaded model has one slot, so helper agents can't run beside this chat)."), "{one}");
        // a tools/list answer without the placeholders comes back untouched
        assert_eq!(fill_tool_text("{\"tools\":[]}"), "{\"tools\":[]}");
        // main.rs's real tool text (after its __EXTRAS__ step) is valid JSON for every case
        for lim in [FIXED, Limits::of(1, 92_160), Limits::of(2, 65_536), Limits::of(12, 524_288)] {
            let agents = crate::AGENTS.replace("__EXTRAS__", "");
            let j = json::parse(&fill_text(&agents, lim)).expect("agents tool json");
            assert!(!json::write(&j).contains("__AGENTS_"));
        }
    }

    #[test]
    fn efforts_map_to_api_values() {
        // what Bionic's API takes (none/low/high/xhigh) and maps onto the template's off/low/high/xhigh
        for (given, sent) in [("off", "none"), ("none", "none"), ("low", "low"), ("", "low"), ("medium", "high"), ("High", "xhigh"), ("xhigh", "xhigh")] {
            assert_eq!(api_effort(given), sent, "{given}");
        }
    }

    #[test]
    fn round_limits_off_is_the_old_formula_and_on_caps() {
        let old = |wrap: bool, cap: u64, used: u64| if wrap { (cap / 4).min(6_000) } else { (cap.saturating_sub(used).max(4096)).min(16_384) };
        for n in 1..=MAX_AGENTS {
            let cap = cap_for(n, POOL_CAP).0;
            for used in [0, 1_000, 10_000, cap / 2, cap - 100, cap + 5_000] {
                for wrap in [false, true] {
                    for edit in [false, true] {
                        // OFF: exactly the old numbers and the run's own effort
                        assert_eq!(round_limits(false, wrap, edit, cap, used, "low"), (old(wrap, cap, used), "low"));
                        let (m, e) = round_limits(true, wrap, edit, cap, used, "xhigh");
                        if wrap {
                            assert_eq!((m, e), (WRAP_MAXTOK.min(old(true, cap, used)), "none"));
                        } else {
                            let c = if edit { ROUND_MAXTOK.1 } else { ROUND_MAXTOK.0 };
                            assert_eq!((m, e), (c.min(old(false, cap, used)), "xhigh"));
                            assert!(m <= c);
                        }
                    }
                }
            }
        }
        assert_eq!(tools_part(false, true, "[t]"), ",\"tools\":[t]");
        assert_eq!(tools_part(false, false, "[t]"), ",\"tools\":[t]");
        assert_eq!(tools_part(true, true, "[t]"), ",\"tools\":[t],\"tool_choice\":\"none\"");
        assert_eq!(tools_part(true, false, "[t]"), "");
    }

    #[test]
    fn a_cut_round_gets_a_note_and_only_the_second_in_a_row_wraps() {
        let call = |args: &str| ("id".to_string(), "write".to_string(), args.to_string());
        // a reply that stopped at the cap with nothing usable: no call, or a last call cut off mid-way
        assert!(lost_to_cap(true, &[]));
        assert!(lost_to_cap(true, &[call(r#"{"path":"a.txt","text":"half a fi"#)]));
        assert!(lost_to_cap(true, &[call(r#"{"path":"a"}"#), call("{\"path\":\"b\",\"te")]));
        // a complete last call survived the cap; no cap, nothing lost
        assert!(!lost_to_cap(true, &[call(r#"{"path":"a.txt","text":"x"}"#)]));
        assert!(!lost_to_cap(true, &[call("{bad json}"), call(r#"{"path":"a"}"#)]));
        assert!(!lost_to_cap(true, &[call("")]));
        assert!(!lost_to_cap(false, &[]) && !lost_to_cap(false, &[call("{\"cut")]));
        // the decision: first cut = note, a second one right after = wrap, a good round in between resets
        assert_eq!(cut_step(true, false, true, false), Cut::Note);
        assert_eq!(cut_step(true, false, true, true), Cut::Wrap);
        assert_eq!(cut_step(true, false, false, true), Cut::No);
        assert_eq!(cut_step(true, false, false, false), Cut::No);
        // KIT_HELPER_MAXTOK=0 (no caps): the old flow, whatever finish_reason said; the report round has its own
        assert_eq!(cut_step(false, false, true, false), Cut::No);
        assert_eq!(cut_step(false, false, true, true), Cut::No);
        assert_eq!(cut_step(true, true, true, false), Cut::No);
        // a run of rounds: cut, cut (wrap) / cut, fine, cut (note again)
        let run = |lost: &[bool]| {
            let (mut before, mut out) = (false, Vec::new());
            for &l in lost {
                let c = cut_step(true, false, l, before);
                before = c != Cut::No;
                out.push(c);
            }
            out
        };
        assert_eq!(run(&[true, true]), [Cut::Note, Cut::Wrap]);
        assert_eq!(run(&[true, false, true]), [Cut::Note, Cut::No, Cut::Note]);
        let n = cut_note(4_096);
        assert!(n.contains("4096 tokens") && n.contains("tool") && n.contains("parts"), "{n}");
    }

    #[test]
    fn the_report_round_is_retried_once_without_tools() {
        // a tool call and no text in the report round, tool list sent (keep), first time: retry
        assert!(retry_report_without_tools(true, true, false, true, true));
        // not twice; not with text; not without a call; not outside the report round; not when no tools were sent
        assert!(!retry_report_without_tools(true, true, true, true, true));
        assert!(!retry_report_without_tools(true, true, false, false, true));
        assert!(!retry_report_without_tools(true, true, false, true, false));
        assert!(!retry_report_without_tools(false, true, false, true, true));
        assert!(!retry_report_without_tools(true, false, false, true, true));
        // and the retry's request has no tool list (the loop sends keep_tools && !wrap_retry)
        assert_eq!(tools_part(true, false, "[t]"), "");
    }

    #[test]
    fn a_second_agents_call_is_told_what_to_do() {
        assert!(BUSY.contains("agents_wait") && BUSY.contains("try again later"), "{BUSY}");
        assert_eq!(UNCOLLECTED, Duration::from_secs(60));
        let mut s = Slot::default();
        assert!(!slot_busy(&s));
        s.active = true;
        assert!(slot_busy(&s));
        // finished, reports not collected: busy for 60 s, then free (an old result is dropped by the next run)
        s = Slot { active: false, result: Some(Ok("r".into())), status: String::new(), done_at: Some(Instant::now()), ..Default::default() };
        assert!(slot_busy(&s));
        if let Some(old) = Instant::now().checked_sub(UNCOLLECTED + Duration::from_secs(1)) {
            s.done_at = Some(old);
            assert!(!slot_busy(&s));
        }
        // collected (result taken): free at once
        s.result = None;
        s.done_at = Some(Instant::now());
        assert!(!slot_busy(&s));
    }

    #[test]
    fn old_run_folders_are_pruned() {
        assert!(is_run_name("20261212-093000") && !is_run_name("live.js") && !is_run_name("20261212_093000") && !is_run_name("2026121-0930001"));
        let dir = std::env::temp_dir().join(format!("kit-prune-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for k in 0..55 {
            std::fs::create_dir_all(dir.join(format!("20261212-{:06}", 100_000 + k))).unwrap();
        }
        std::fs::create_dir_all(dir.join("keep-me")).unwrap();
        std::fs::write(dir.join("live.js"), "x").unwrap();
        prune_runs(&dir, 50);
        let names: Vec<String> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names.iter().filter(|n| is_run_name(n)).count(), 50);
        assert!(!names.contains(&"20261212-100004".to_string()) && names.contains(&"20261212-100005".to_string()));
        assert!(names.contains(&"keep-me".to_string()) && names.contains(&"live.js".to_string()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_tool_arguments_are_an_error() {
        assert!(matches!(parse_args(""), Ok(Json::Obj(v)) if v.is_empty()));
        assert!(parse_args(r#"{"path":"C:\\x"}"#).is_ok());
        let e = parse_args("{bad json").unwrap_err();
        assert!(e.starts_with("invalid JSON arguments"), "{e}");
        assert!(parse_args("[1,2]").is_err() && parse_args("\"x\"").is_err());
    }

    #[test]
    fn tasklist_lines_match_whole_names() {
        let out = "\"Bionic.exe\",\"22924\",\"Console\",\"7\",\"408,156 K\"\r\n\"kit.exe\",\"1\",\"Console\",\"7\",\"1 K\"\r\n";
        assert!(listed(out, "bionic.exe") && listed(out, "kit.exe"));
        assert!(!listed(out, "LM Studio.exe") && !listed(out, "Bionic") && !listed("", "Bionic.exe"));
    }

    #[test]
    fn live_file_writes_are_atomic() {
        let dir = std::env::temp_dir().join(format!("kit-live-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("live.js");
        let before = "window.__kitAgents = {\"active\":false,\"agents\":[]};\n";
        assert!(write_atomic(&p, before));
        let t = std::fs::read_to_string(&p).unwrap();
        let once = mark_collected(&t);
        assert!(write_atomic(&p, &once));
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "window.__kitAgents = {\"active\":false,\"collected\":true,\"agents\":[]};\n");
        assert_eq!(mark_collected(&once), once, "marked twice");
        assert!(!p.with_extension("js.tmp").exists(), "temp file left behind");
        // a rename onto a folder fails: false, and no temp file left
        let folder = dir.join("sub.js");
        std::fs::create_dir_all(&folder).unwrap();
        assert!(!write_atomic(&folder, "x"));
        assert!(!folder.with_extension("js.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_slot_tg_3s_from_server_log() {
        let sample = "\
[2026-12-12 18:21:10][DEBUG] 39.48.000.000 I slot print_timing: id  2 | task 1 | n_gen = 100, tg = 20.00 t/s, tg_3s = 25.00 t/s
[2026-12-12 18:21:20][DEBUG] 39.58.616.150 I slot print_timing: id  0 | task 81802 | n_gen = 866, tg = 31.57 t/s, tg_3s = 39.80 t/s
[2026-12-12 18:21:22][DEBUG] 40.00.590.622 I slot print_timing: id  3 | task 81984 | n_gen = 769, tg = 36.26 t/s, tg_3s = 38.56 t/s
[2026-12-12 18:21:23][DEBUG] 40.01.625.894 I slot print_timing: id  1 | task 90001 | n_gen = 120, tg = 30.00 t/s, tg_3s = 31.00 t/s
[2026-12-12 18:21:24][DEBUG] 40.02.100.000 I slot      release: id  1 | task 90001 | stop processing: n_tokens = 500, truncated = 0
";
        let (tps, slots) = parse_log_gpu_tps(sample);
        // slot 2 is stale (14s old), slot 1 was released -> only slots 0 and 3 remain active
        assert_eq!(slots, 2);
        assert!((tps - (39.80 + 38.56)).abs() < 0.05, "got {tps}");
    }

    #[test]
    fn live_pool_guard_shrinks_and_blocks_near_131k() {
        // Low lead usage -> matches default cap_for
        assert_eq!(cap_for_live(4, 15_000, POOL_CAP).unwrap(), cap_for(4, POOL_CAP));
        // Lead at 90k -> 131k - 98k = 33k free -> 4 helpers get 8k each (fits safely!)
        let (cap4, _, _) = cap_for_live(4, 90_000, POOL_CAP).unwrap();
        assert_eq!(cap4, 8 * 1024);
        assert!(90_000 + 4 * cap4 <= POOL_CAP);
        // Lead at 108k with 4 helpers -> <6k per helper -> refuses cleanly before OOM
        assert!(cap_for_live(4, 108_000, POOL_CAP).is_err());
        // the refusal names the pool it measured: today's 131k
        assert!(cap_for_live(4, 108_000, POOL_CAP).unwrap_err().starts_with("Shared 131k KV pool is too full for 4 helper(s)"));
        // Compaction collapses middle messages while preserving system, task, and tail
        let mut msgs = vec![
            msg("system", "sys"),
            msg("user", "task"),
            msg("assistant", "r1"),
            Msg::Tool { id: "1".into(), content: "big1".into() },
            msg("assistant", "r2"),
            Msg::Tool { id: "2".into(), content: "big2".into() },
            msg("assistant", "r3"),
            Msg::Tool { id: "3".into(), content: "recent".into() },
        ];
        let removed = compact_msgs(&mut msgs, &["read a.rs".into(), "write b.rs".into()], "nearly done", 2);
        assert_eq!(removed, 4);
        assert_eq!(msgs.len(), 5); // sys + task + compact digest + last 2
        assert!(is_context_oom("Context size has been exceeded."));
        // Helper self-compact collapses all history after [system, task] to one summary
        let self_removed = self_compact_msgs(&mut msgs, "Read a.rs, edited b.rs, next: run tests", 1);
        assert_eq!(self_removed, 3);
        assert_eq!(msgs.len(), 3);
        // tool_defs exposes compact to helpers
        assert!(tool_defs(false).contains("\"name\":\"compact\""));
        assert!(tool_defs(true).contains("\"name\":\"compact\""));
    }

    #[test]
    fn the_model_to_talk_to_is_a_qwen_then_a_tuned_one_then_the_first() {
        assert_eq!(pick_loaded(&["phonon-40m-multilingual", "local/spark-optimal"], ""), Some("local/spark-optimal"));
        assert_eq!(pick_loaded(&["local/spark-optimal", "local/qwen-4-optimal"], ""), Some("local/qwen-4-optimal"));
        assert_eq!(pick_loaded(&["twil-8b", "gpt4chan-8b"], ""), Some("twil-8b"));
        assert_eq!(pick_loaded(&["Nanbeige4.3-3B-Q6_K.gguf"], ""), Some("Nanbeige4.3-3B-Q6_K.gguf"));
        // with several loaded, the model the server log mentioned last wins: a Qwen left loaded no longer
        // beats the Mistral that was just loaded or chatted with
        let both = ["local/qwen-4-optimal", "local/mistral-5-nano-optimal"];
        let loaded_mistral = "[2026-12-18 16:29:22][INFO][LMSAuthenticator][Client=lms-cli][Endpoint=loadModel] Loading model: local/mistral-5-nano-optimal\n";
        let asked_qwen = "[2026-12-18 16:30:28][INFO][LM STUDIO SERVER]    ->  POST http://localhost:1235/v1/chat/completions\n  \"model\": \"local/qwen-4-optimal\",\n";
        assert_eq!(pick_loaded(&both, loaded_mistral), Some("local/mistral-5-nano-optimal"));
        assert_eq!(pick_loaded(&both, &format!("{loaded_mistral}{asked_qwen}")), Some("local/qwen-4-optimal"));
        assert_eq!(pick_loaded(&both, &format!("{asked_qwen}{loaded_mistral}")), Some("local/mistral-5-nano-optimal"));
        // a model that isn't loaded any more, or no mention at all: the old order
        assert_eq!(pick_loaded(&both, "Endpoint=loadModel] Loading model: local/spark-optimal\n"), Some("local/qwen-4-optimal"));
        assert_eq!(pick_loaded(&both, "nothing to see"), Some("local/qwen-4-optimal"));
        assert_eq!(pick_loaded(&[], ""), None);
    }

    #[test]
    fn loaded_model_comes_out_of_the_v1_list_with_its_config() {
        let body = r#"{"models":[
          {"type":"embedding","key":"text-embedding-nomic","loaded_instances":[{"id":"e"}]},
          {"type":"llm","key":"twil-8b","loaded_instances":[]},
          {"type":"llm","key":"local/spark-optimal","loaded_instances":[{"id":"local/spark-optimal","config":{"context_length":524288,"parallel":12,"flash_attention":true}}]}]}"#;
        assert_eq!(parse_loaded(body, &String::new), Some(ModelStatus { id: "local/spark-optimal".into(), parallel: 12, pool: 524_288, basalt: None }));
        // a server that doesn't report the instance's config: the ids still come out, the numbers are 0 (the hub file fills them)
        let bare = r#"{"models":[{"type":"llm","key":"local/qwen-4-optimal","loaded_instances":[{"id":"x"}]}]}"#;
        assert_eq!(parse_loaded(bare, &String::new), Some(ModelStatus { id: "local/qwen-4-optimal".into(), parallel: 0, pool: 0, basalt: None }));
        // nothing loaded, or only an embedding model: no model
        assert_eq!(parse_loaded(r#"{"models":[{"type":"llm","key":"a","loaded_instances":[]}]}"#, &String::new), None);
        assert_eq!(parse_loaded(r#"{"models":[{"type":"embedding","key":"a","loaded_instances":[{}]}]}"#, &String::new), None);
        assert_eq!(parse_loaded("not json", &String::new), None);
        // two chat models loaded: the log decides, and is only asked for then
        let two = r#"{"models":[{"type":"llm","key":"local/qwen-4-optimal","loaded_instances":[{"config":{"context_length":131072,"parallel":4}}]},{"type":"llm","key":"local/mistral-5-nano-optimal","loaded_instances":[{"config":{"context_length":65536,"parallel":3}}]}]}"#;
        let log = || "[x][INFO][LMSAuthenticator][Client=lms-cli][Endpoint=loadModel] Loading model: local/mistral-5-nano-optimal\n".to_string();
        assert_eq!(parse_loaded(two, &log), Some(ModelStatus { id: "local/mistral-5-nano-optimal".into(), parallel: 3, pool: 65_536, basalt: None }));
        assert_eq!(parse_loaded(two, &String::new).map(|m| (m.id, m.parallel)), Some(("local/qwen-4-optimal".to_string(), 4)));
        let one = r#"{"models":[{"type":"llm","key":"local/qwen-4-optimal","loaded_instances":[{}]}]}"#;
        assert!(parse_loaded(one, &|| panic!("the log is only read when several models are loaded")).is_some());
    }

    #[test]
    fn hub_load_settings_are_read_from_the_model_yaml() {
        let yaml = "model: local/spark-optimal\nconfig:\n  load:\n    fields:\n      - key: llm.load.llama.autoFit\n        value: false\n      - key: llm.load.contextLength\n        value: 524288\n      - key: llm.load.numParallelSessions\n        value: 12\n  operation:\n    fields:\n      - key: llm.prediction.temperature\n        value: 1\n";
        assert_eq!(parse_hub_load(yaml), (524_288, 12));
        assert_eq!(parse_hub_load("model: x\n"), (0, 0));
        // an id can't point out of the hub folder
        assert_eq!(hub_load_config("../../secret"), (0, 0));
        assert_eq!(hub_load_config("C:/x"), (0, 0));
        assert_eq!(hub_load_config("no-such-publisher/no-such-model"), (0, 0));
    }

    #[test]
    fn the_hub_file_is_read_once_per_loaded_model() {
        let mut w = ModelWatch::default();
        let bare = |id: &str| Some(ModelStatus { id: id.into(), parallel: 0, pool: 0, basalt: None });
        assert_eq!(w.fill(bare("no-such-publisher/a")).parallel, 0);
        w.hub.as_mut().unwrap().1 = (65_536, 3); // what a hub file said, kept while the same model stays loaded
        let again = w.fill(bare("no-such-publisher/a"));
        assert_eq!((again.pool, again.parallel), (65_536, 3));
        // another model: read again
        assert_eq!(w.fill(bare("no-such-publisher/b")).pool, 0);
        // numbers the server gave are never overwritten
        let full = w.fill(Some(ModelStatus { id: "no-such-publisher/b".into(), parallel: 12, pool: 393_216, basalt: None }));
        assert_eq!((full.pool, full.parallel), (393_216, 12));
        assert_eq!(w.fill(None), ModelStatus::default());
    }

    #[test]
    fn a_server_that_stops_answering_is_not_known_not_unloaded() {
        let mut w = ModelWatch::default();
        // a closed port: nothing answers. Until the third failure the answer stays what it was (here: not known yet)
        let port = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
        let t = Instant::now();
        for _ in 0..3 {
            assert_eq!(w.poll(port), None);
        }
        assert!(w.failing());
        assert!(t.elapsed() < Duration::from_secs(5), "three failed polls took {:?}", t.elapsed());
        // after answers, then failures: the last answer is kept for two failures, then not known (None), never an empty id
        w.last = Some(ModelStatus { id: "local/qwen-4-optimal".into(), parallel: 4, pool: 131_072, basalt: None });
        w.errs = 0;
        assert_eq!(w.poll(port).map(|m| m.id), Some("local/qwen-4-optimal".to_string()));
        assert_eq!(w.poll(port).map(|m| m.id), Some("local/qwen-4-optimal".to_string()));
        assert_eq!(w.poll(port), None);
    }

    /// What Basalt reports for a 16-slot start (`--max-running 16 --max-context 262144`, measured 2026-12-18).
    fn kv(ceiling: u64, used: u64, lead: bool) -> crate::basalt::Kv {
        crate::basalt::Kv { ctx: 262_144, ceiling, used, lead }
    }

    #[test]
    fn basalt_helpers_are_the_slots_less_the_leads_and_at_most_19() {
        // (slots, lead on Basalt) -> helpers: lead on keeps a slot, lead off gives helpers all of them, clamped to MAX_HELPERS
        for (slots, lead, max) in [(8, true, 7), (8, false, 8), (12, true, 11), (12, false, 12), (16, true, 15), (16, false, 16), (20, true, 19), (20, false, 19), (64, true, 19), (1, true, 0), (1, false, 1), (2, true, 1)] {
            let lim = Limits::basalt(slots, kv(758_528, 0, lead));
            assert_eq!(lim.max, max, "{slots} slots, lead on Basalt: {lead}");
            assert_eq!((lim.slots, lim.pool), (slots, 758_528));
            if max > 0 {
                assert_eq!(lim.check(max), Ok(()));
                assert!(lim.check(max + 1).is_err() && lim.check(0).is_err());
            }
        }
        // a Basalt that didn't say its slots: today's 4
        assert_eq!(Limits::basalt(0, kv(0, 0, true)).max, MAX_AGENTS);
        // what a call hears
        assert_eq!(Limits::basalt(16, kv(758_528, 0, true)).check(16), Err("give 1 to 15 tasks: the loaded model has 16 slots and you use one".to_string()));
        assert_eq!(Limits::basalt(8, kv(786_432, 0, false)).check(9), Err("give 1 to 8 tasks: the loaded model has 8 slots".to_string()));
        assert_eq!(Limits::basalt(1, kv(0, 0, true)).check(1), Err(ONE_SLOT.to_string()));
        // lead and helpers on llama.cpp up to 16 slots too: 15 helpers, each fits next to the lead's reserve
        let l = Limits::of(16, 786_432);
        assert_eq!(l.max, 15);
        let (cap, _, _) = cap_for(15, 786_432);
        assert_eq!(cap / 1024, 48);
        assert!(LEAD_RESERVE + 15 * cap <= 786_432);
        assert_eq!(l.cap_idle(15), cap_for(15, 786_432));
    }

    #[test]
    fn basalt_context_comes_from_its_elastic_pool_not_the_llama_formula() {
        let k = |n: usize, c: crate::basalt::Kv| cap_for_basalt(n, &c).0 / 1024;
        // a 16-slot start: 758,528 tokens for all slots, 262,144 per conversation, the lead keeps 40,960
        assert_eq!([1, 7, 15].map(|n| k(n, kv(758_528, 0, true))), [128, 100, 46]);
        // 12 and 8 slots (their own ceilings): fewer helpers, more each
        assert_eq!(k(11, kv(774_144, 0, true)), 65);
        assert_eq!(k(7, kv(786_432, 0, true)), 104);
        // the lead elsewhere: its reserve goes to the helpers, which are all the slots
        assert_eq!([k(15, kv(758_528, 0, false)), k(8, kv(786_432, 0, false))], [49, 96]);
        // never more than half the context, never more than the context
        assert_eq!(k(1, kv(5_000_000, 0, false)), 128);
        assert_eq!(cap_for_basalt(1, &crate::basalt::Kv { ctx: 32_768, ceiling: 758_528, used: 0, lead: true }).0, 32_768);
        // the tokens the running requests hold come off the pool: 300k in use leaves 27k each for 15
        assert_eq!(k(15, kv(758_528, 300_000, true)), 27);
        // a pool not reported (0): one context is the pool, a safe guess; an unknown context: the cap
        assert_eq!([k(1, kv(0, 0, true)), k(15, kv(0, 0, true)), k(15, kv(0, 0, false))], [128, 14, 17]);
        assert_eq!(cap_for_basalt(1, &crate::basalt::Kv { ctx: 0, ceiling: 758_528, used: 0, lead: true }).0, BASALT_MAX_CAP);
        // all fit next to each other (and the lead's reserve) in the pool, and the thresholds are ordered
        for n in 1..=MAX_HELPERS {
            let (cap, trim, fin) = cap_for_basalt(n, &kv(758_528, 0, true));
            assert!(LEAD_RESERVE + n as u64 * cap <= 758_528 && cap % 1024 == 0 && trim < fin && fin < cap, "{n}: {cap}");
        }
        // a full pool: the live check refuses cleanly (Basalt's words), the idle number is 0
        let full = Limits::basalt(16, kv(758_528, 740_000, true));
        assert_eq!(cap_for_basalt(15, &full.kv.unwrap()).0, 0);
        let e = full.cap(15, 0).unwrap_err();
        assert!(e.starts_with("Basalt's shared KV pool is too full for 15 helper(s) (about 0k of its 740k tokens"), "{e}");
        // with room: the live check is the sizing, and the lead's Bionic-log tokens play no part
        assert_eq!(Limits::basalt(16, kv(758_528, 0, true)).cap(15, 999_999), Ok(cap_for_basalt(15, &kv(758_528, 0, true))));
        // llama.cpp is untouched: its numbers still come from cap_for / cap_for_live
        assert_eq!(Limits::of(4, 131_072).cap(3, 10_000), cap_for_live(3, 10_000, 131_072));
        assert_eq!(Limits::of(4, 131_072).cap_idle(3), cap_for(3, 131_072));
    }

    #[test]
    fn the_tool_text_on_basalt_says_the_slots_and_whether_the_lead_keeps_one() {
        let shell = r#"{"description":"__AGENTS_HEAD__ in the background, each on its own task with its own context __AGENTS_CTX__, kit's tools.","tasks":"__AGENTS_TASKS__, each"}"#;
        let pair = |lim| {
            let j = json::parse(&fill_text(shell, lim)).unwrap();
            (j.get("description").and_then(Json::str).unwrap().to_string(), j.get("tasks").and_then(Json::str).unwrap().to_string())
        };
        // 16 slots, the lead on Basalt: 15 helpers
        let (d, t) = pair(Limits::basalt(16, kv(758_528, 0, true)));
        assert!(d.starts_with("Start up to 15 helper agents (the model has 16 slots and you use one) in the background"), "{d}");
        assert!(d.contains("(128k alone, less when several share the model: 15 get 46k each)"), "{d}");
        assert_eq!(t, "1-15 self-contained tasks, each");
        // 8 slots, the lead elsewhere: all 8, and no "you use one"
        let (d, t) = pair(Limits::basalt(8, kv(786_432, 0, false)));
        assert!(d.starts_with("Start up to 8 helper agents (the model has 8 slots) in the background"), "{d}");
        assert!(d.contains("(128k alone, less when several share the model: 8 get 96k each)"), "{d}");
        assert_eq!(t, "1-8 self-contained tasks, each");
        // one slot and no lead on it: one helper
        let (d, t) = pair(Limits::basalt(1, kv(0, 0, false)));
        assert!(d.starts_with("Start 1 helper agent (the model has 1 slot) in the background"), "{d}");
        assert!(t.starts_with("1 self-contained task,"), "{t}");
        // llama.cpp: the old words
        let (d, _) = pair(Limits::of(4, 131_072));
        assert!(d.starts_with("Start up to 3 helper agents (the model has 4 slots and you use one) in the background"), "{d}");
        // the real tool text is valid JSON for these too
        for lim in [Limits::basalt(16, kv(758_528, 0, true)), Limits::basalt(12, kv(774_144, 0, false)), Limits::basalt(1, kv(0, 0, true))] {
            let j = json::parse(&fill_text(&crate::AGENTS.replace("__EXTRAS__", ""), lim)).expect("agents tool json");
            assert!(!json::write(&j).contains("__AGENTS_"));
        }
    }

    #[test]
    fn basalt_status_goes_to_the_panel_through_gpu_js_and_back() {
        let b = ModelStatus {
            id: "Qwen4-35B-A3B".into(),
            parallel: 16,
            pool: 758_528,
            basalt: Some(crate::basalt::Detail { label: "Qwen4 35B-A3B abliterated".into(), kv: kv(758_528, 52_000, true) }),
        };
        let file = |m: &ModelStatus| {
            format!("window.__kitGpu = {{\"tps\":0.0,\"slots\":0,\"tokens\":0,\"updated\":1800000000000,\"loadedModel\":{},\"parallel\":{},\"pool\":{}{}}};\n", json::quote(&m.id), m.parallel, m.pool, gpu_js_extra(m))
        };
        let text = file(&b);
        assert!(text.contains(r#""engine":"basalt","label":"Qwen4 35B-A3B abliterated","ctx":262144,"ceiling":758528,"kvUsed":52000,"lead":true,"helpers":15,"cap":47104}"#), "{text}");
        assert_eq!(parse_gpu_js(&text, 1_800_000_001_000), Some(b.clone()));
        // the lead elsewhere survives the trip
        let mut e = b.clone();
        e.basalt.as_mut().unwrap().kv.lead = false;
        assert_eq!(parse_gpu_js(&file(&e), 1_800_000_001_000), Some(e));
        // llama.cpp's line is what it was: no extra fields, and none are read back
        let l = ModelStatus { id: "local/qwen-4-optimal".into(), parallel: 4, pool: 131_072, basalt: None };
        assert_eq!(gpu_js_extra(&l), "");
        assert_eq!(parse_gpu_js(&file(&l), 1_800_000_001_000), Some(l));
        // limits from the status: Basalt's, unless KIT_AGENTS_FIXED=1
        assert_eq!(limits_for(false, Some(&b)), Limits::basalt(16, kv(758_528, 52_000, true)));
        assert_eq!(limits_for(true, Some(&b)), FIXED);
    }

    #[test]
    fn the_gate_backend_goes_to_the_panel_with_kits_own_helper_numbers() {
        let g = crate::basalt::Gate { phase: "stopped".into(), model: "Qwen4-35B-A3B-abliterated-NVFP4.basalt".into(), label: "Qwen4 35B-A3B abliterated".into(), slots: 20, ctx: 262_144, kv: "nvfp4".into() };
        // Basalt not seen yet: the pool is one context, 19 helpers share it
        let s = gate_js(&g, "Qwen 4 Optimal-B", 0, true);
        assert_eq!(
            s,
            r#","gate":{"phase":"stopped","name":"Qwen 4 Optimal-B","model":"Qwen4-35B-A3B-abliterated-NVFP4.basalt","label":"Qwen4 35B-A3B abliterated","slots":20,"ctx":262144,"kv":"nvfp4","pool":262144,"lead":true,"helpers":19,"cap":11264}"#
        );
        // the elastic pool Basalt reported last time: kit's cap with it (same numbers as gpu_js_extra would give)
        assert!(gate_js(&g, "", 758_528, true).contains(r#""pool":758528,"lead":true,"helpers":19,"cap":36864}"#));
        // lead elsewhere: every slot a helper (clamped to MAX_HELPERS)
        assert!(gate_js(&g, "", 758_528, false).contains(r#""helpers":19,"#));
        // an older gate that doesn't say its slots: no helper numbers invented
        let old = crate::basalt::Gate { slots: 0, ctx: 0, kv: String::new(), ..g.clone() };
        assert!(gate_js(&old, "", 0, true).ends_with(r#""helpers":0,"cap":0}"#));
        // the file stays valid JS/JSON with the gate part in it
        let file = format!("{{\"loadedModel\":\"\",\"parallel\":0,\"pool\":0{}}}", gate_js(&g, "Qwen \"4\"", 0, true));
        assert!(json::parse(&file).unwrap().get("gate").and_then(|x| x.get("name")).and_then(Json::str) == Some("Qwen \"4\""));
    }

    #[test]
    fn bionics_name_for_the_entry_that_points_at_the_gate() {
        let cfg = r#"{"CONSENT": true, "models": {
            "Off one": {"enabled": false, "baseUrl": "http://127.0.0.1:8080/v1", "apiKey": "x", "model": "Qwen4-35B-A3B-abliterated-NVFP4.basalt"},
            "Remote": {"enabled": true, "baseUrl": "https://api.example.com:8080/v1", "model": "Qwen4-35B-A3B-abliterated-NVFP4.basalt"},
            "Qwen 4 Optimal-B": {"enabled": true, "baseUrl": "http://127.0.0.1:8080/v1", "apiKey": "x", "model": "Qwen4-35B-A3B-abliterated-NVFP4.basalt"},
            "Next model": {"enabled": true, "baseUrl": "http://localhost:8090", "model": "Future-9B.basalt"}}}"#;
        assert_eq!(external_name_in(cfg, 8080, "qwen4-35b-a3b-abliterated-nvfp4.basalt").as_deref(), Some("Qwen 4 Optimal-B"));
        assert_eq!(external_name_in(cfg, 8090, "Future-9B.basalt").as_deref(), Some("Next model"));
        assert_eq!(external_name_in(cfg, 8081, "Qwen4-35B-A3B-abliterated-NVFP4.basalt"), None, "another port");
        assert_eq!(external_name_in(cfg, 8080, "Other.basalt"), None, "another model");
        assert_eq!(external_name_in("garbage", 8080, "x"), None);
    }

    #[test]
    fn the_helpers_port_is_kit_llm_port_then_a_basalt_that_answers_then_bionic() {
        assert_eq!(pick_port(Some(9), Some(8080), 1235), 9);
        assert_eq!(pick_port(None, Some(8080), 1235), 8080);
        // the switch file is there but Basalt is down (basalt::active_port is None): Bionic's server
        assert_eq!(pick_port(None, None, 1235), 1235);
    }

    #[test]
    fn helpers_go_to_the_gate_whenever_its_basalt_is_up_and_never_to_bionic_beside_it() {
        let gate = |phase: &str| crate::basalt::Gate {
            phase: phase.into(),
            model: "Qwen4-35B-A3B-abliterated-NVFP4.basalt".into(),
            label: String::new(),
            slots: 20,
            ctx: 262_144,
            kv: "nvfp4".into(),
        };
        fn facts(g: Option<&crate::basalt::Gate>) -> RouteFacts<'_> {
            RouteFacts { env: None, gate: g.map(|g| (8080, g)), lead_on_gate: false, switch_port: None, switch_answers: false, basalt_running: false, bionic: 1235 }
        }
        let to_gate = |running| Route::Gate { port: 8080, model: "Qwen4-35B-A3B-abliterated-NVFP4.basalt".into(), slots: 20, ctx: 262_144, running };
        let (running, starting, stopped) = (gate("running"), gate("starting"), gate("stopped"));
        // 2026-12-19: Basalt running (and its /props slow under load): the gate, whatever /props says
        assert_eq!(pick_route(&RouteFacts { switch_port: Some(8080), basalt_running: true, ..facts(Some(&running)) }), Ok(to_gate(true)));
        assert_eq!(pick_route(&facts(Some(&running))), Ok(to_gate(true)), "running without its switch file yet");
        assert_eq!(pick_route(&facts(Some(&starting))), Ok(to_gate(false)), "starting: wait for it, don't load Bionic's");
        // the lead chat is on Qwen 4 Optimal-B (the gate): the gate even while Basalt is stopped (it starts it)
        assert_eq!(pick_route(&RouteFacts { lead_on_gate: true, ..facts(Some(&stopped)) }), Ok(to_gate(false)));
        // lead on a local model, gate idle: Bionic's server, as before
        assert_eq!(pick_route(&facts(Some(&stopped))), Ok(Route::Port(1235)));
        assert_eq!(pick_route(&facts(None)), Ok(Route::Port(1235)));
        // KIT_LLM_PORT wins
        assert_eq!(pick_route(&RouteFacts { env: Some(9), ..facts(Some(&running)) }), Ok(Route::Port(9)));
        // lead on the gate but no gate answers: refuse, never JIT-load Bionic's model
        let e = pick_route(&RouteFacts { lead_on_gate: true, ..facts(None) }).unwrap_err();
        assert!(e.contains("isn't answering") && e.contains("won't load"), "{e}");
        // a hand-started Basalt (switch file names its own port)
        assert_eq!(pick_route(&RouteFacts { switch_port: Some(8090), switch_answers: true, basalt_running: true, ..facts(None) }), Ok(Route::Port(8090)));
        let e = pick_route(&RouteFacts { switch_port: Some(8090), switch_answers: false, basalt_running: true, ..facts(None) }).unwrap_err();
        assert!(e.contains("doesn't answer") && e.contains("won't use Bionic"), "busy Basalt: refuse, don't fall back: {e}");
        // a switch file left behind, no Basalt: Bionic's server
        assert_eq!(pick_route(&RouteFacts { switch_port: Some(8090), ..facts(None) }), Ok(Route::Port(1235)));
        // basalt.exe holds the GPU with nothing saying where: refuse
        assert!(pick_route(&RouteFacts { basalt_running: true, ..facts(None) }).is_err());
        // a gate that names no model: refuse rather than guess
        let nameless = crate::basalt::Gate { model: String::new(), ..gate("running") };
        assert!(pick_route(&facts(Some(&nameless))).is_err());
        assert_eq!(to_gate(true).port(), 8080);
    }

    #[test]
    fn the_lead_on_an_external_gate_entry_is_recognised() {
        let settings = r#"{"agent":{"rootModelSpecifier":{"type":"indexed","indexedModelIdentifier":"local/qwen-4-optimal"}},"sessions":{"lastSelectedModelSpecifier":{"type":"externalApi","model":"Qwen 4 Optimal-B"}}}"#;
        assert_eq!(last_selected_external(settings).as_deref(), Some("Qwen 4 Optimal-B"));
        assert_eq!(last_selected_external(r#"{"sessions":{"lastSelectedModelSpecifier":{"type":"indexed","indexedModelIdentifier":"local/qwen-4-optimal"}}}"#), None);
        assert_eq!(last_selected_external(r#"{"sessions":{"lastSelectedModelSpecifier":null}}"#), None);
        assert_eq!(last_selected_external("garbage"), None);
        let models = r#"{"models":{
            "Qwen 4 Optimal-B": {"enabled": true, "baseUrl": "http://127.0.0.1:8080/v1", "model": "Qwen4-35B-A3B-abliterated-NVFP4.basalt"},
            "Remote": {"enabled": true, "baseUrl": "https://api.example.com:8080/v1", "model": "x"},
            "Local name": {"baseUrl": "http://localhost:8090/v1"}}}"#;
        assert_eq!(external_port_in(models, "Qwen 4 Optimal-B"), Some(8080));
        assert_eq!(external_port_in(models, "Local name"), Some(8090));
        assert_eq!(external_port_in(models, "Remote"), None, "not this PC");
        assert_eq!(external_port_in(models, "Qwen 4 Optimal"), None, "no partial match: the llama.cpp model is not the gate's");
    }

    #[test]
    fn every_fixed_size_table_follows_max_helpers() {
        assert_eq!(kill_flags().len(), MAX_HELPERS);
        assert!(write_kill_signal("20261212-193000", MAX_HELPERS).is_err());
        assert!(LOG_SLOTS >= MAX_HELPERS + 1);
        // a 16-slot server: the lead on slot 15 holds 200k, a helper on slot 14 decodes; every id counts
        let log = "\
[2026-12-18 20:10:00][DEBUG] I slot      release: id 15 | task 1 | stop processing: n_tokens = 200000, truncated = 0
[2026-12-18 20:10:01][DEBUG] 0.00.000.001 I slot print_timing: id 14 | task 8 | n_gen = 100, tg = 20.00 t/s, tg_3s = 20.00 t/s
[2026-12-18 20:10:01][DEBUG] 0.00.000.002 I slot print_timing: id 15 | task 9 | n_gen = 100, tg = 30.00 t/s, tg_3s = 30.00 t/s
";
        assert_eq!(parse_log_max_tokens(log, 758_528), 200_000);
        let (sum, slots) = parse_log_gpu_tps(log);
        assert_eq!(slots, 2);
        assert!((sum - 50.0).abs() < 0.05, "got {sum}");
    }
}
