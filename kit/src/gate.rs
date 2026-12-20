//! `kit --basalt`: Basalt on demand for Bionic (the "gate").
//!
//! Bionic's external model "Basalt - Qwen4 35B-A3B abliterated" points at http://127.0.0.1:8080/v1. The gate listens
//! there, always on and tiny, and starts Basalt only when a prompt comes:
//! - `GET /v1/models` (and `/v1/models/<id>`) answers at once from the config while Basalt is down, so Bionic lists the
//!   model without loading anything. `/health` says `loaded: false` then. Other routes answer 503 while it is down:
//!   kit's helper agents and status polls never start it.
//! - A generation request (`POST /v1/chat/completions`, `/v1/completions`, `/v1/messages`, `/v1/messages/count_tokens`,
//!   `/v1/responses`) with Basalt down: unloads Bionic's idle llama.cpp models with lms (the Images server's code), starts
//!   `basalt.exe serve` on 127.0.0.1:8081 with start-basalt.ps1's flags, waits until `/health` says `loaded`, then
//!   proxies the request. The request is held (no bytes sent) meanwhile: Bionic's adapter (Node fetch) waits 300 s for
//!   headers and 600 s between stream chunks. Requests that come during the start wait for it and share its outcome.
//! - Proxying: request and answer bytes go through unchanged (SSE included) except the hop-by-hop headers: one request
//!   per connection, `Connection: close` both ways. One 64 KiB buffer per connection does the head, the body and the stream.
//! - After KIT_BASALT_IDLE_MIN idle minutes (default 10; 0 = never) with no generation running, it stops Basalt
//!   (`POST /pause {"unload":true}`, then the job object ends the whole process tree: `/sleep` is Linux-only and keeps
//!   the 48 GB of RAM anyway) and loads Bionic's models back as the Images server does (not while Bionic is closed,
//!   deferred while a fullscreen game runs).
//! - It never fights the Images server (no start while sd-server.exe runs; images.rs refuses sd-server while basalt.exe
//!   runs) or a fullscreen game (no start while one has the screen).
//! - It owns `%USERPROFILE%\.lmstudio\basalt\kit-use-basalt.txt` while its Basalt is up (naming the gate's port, so
//!   helper traffic goes through the gate) and deletes it when Basalt stops.
//! - Control: `GET /gate/status`, `POST /gate/start` (warm up), `POST /gate/stop`. Log: `.lmstudio\basalt\gate.log`;
//!   Basalt's own output: `gate-basalt.log` (set aside as `.old` past 32 MiB).
//!
//! Switches (environment, read once): KIT_BASALT_PORT (8080), KIT_BASALT_INNER_PORT (8081), KIT_BASALT_IDLE_MIN (10),
//! KIT_BASALT_START_SECS (200), KIT_BASALT_SLOTS (20), KIT_BASALT_CONTEXT (262144), KIT_BASALT_SPEC (empty = no flag,
//! Basalt's own default drafter; else passed as `--spec <n>`),KIT_BASALT_ARGS (extra flags), KIT_BASALT_ROOT,
//! KIT_BASALT_MODEL, KIT_BASALT_HOLD_SECS (230: a held request gets a 503 "still loading, send again" past this while
//! the start goes on, inside Bionic's 240 s abort; 0 = wait for the start's end, the start running on the
//! request's thread), KIT_BASALT_FS_EXEMPT_EXTRA (more exe names for the list below, comma-separated),
//! KIT_BASALT_FS_EXEMPT (foreground processes whose fullscreen isn't a game, images::FS_EXEMPT: Bionic, Claude, editors, terminals and the
//! browsers; 0 = none), and =0 turns off: KIT_BASALT_UNLOAD, KIT_BASALT_RESTORE, KIT_BASALT_GAMECHECK,
//! KIT_BASALT_IMAGESCHECK, KIT_BASALT_SWITCH, KIT_BASALT_GRACEFUL, KIT_BASALT_ORIGINCHECK, and (each =0 brings back
//! the old code):
//! - KIT_BASALT_QUICKFAIL: a failed start answers its requests at once; Bionic's models are loaded back by the idle
//!   loop afterwards (old: loaded back first, while the requests wait).
//! - KIT_BASALT_PREEMPT: a prompt that comes while Basalt stops skips loading Bionic's models back (they'd be unloaded
//!   again at once).
//! - KIT_BASALT_KEEPLOADED: loading back leaves a model `lms ps` shows loaded alone (old: an idle one is reloaded).
//! - KIT_BASALT_YIELD: a Bionic model loaded while Basalt is up and idle stops Basalt (both wouldn't fit in VRAM).
//! - KIT_BASALT_YIELD_HARD: a llama-server.exe that starts while Basalt starts or runs stops Basalt within 1 s
//!   (a process-list read per second), mid-generation too (`/pause` waits 3 s, then the job ends it); the lms check also stops a busy Basalt.
//!   2026-12-19: Bionic's own subagents loaded the llama.cpp Qwen beside Basalt and the PC nearly hung.
//! - KIT_BASALT_MIN_FREE_RAM_MIB (36000) / KIT_BASALT_MIN_FREE_VRAM_MIB (14000): after the unload, a start is refused
//!   (503, logged) while less is free (re-measured for up to 10 s; 0 = no check; unmeasurable = skipped and logged).
//! - KIT_BASALT_WATCHCLIENT: a client that hangs up before Basalt's first byte cancels the request upstream.
//! - KIT_BASALT_STRICT: POSTs with `Origin: null` are refused, and the work and /gate/* POSTs need
//!   Content-Type: application/json (a web page can't send that without a CORS preflight).
//! - KIT_BASALT_DRAIN: an error answer is followed by a short read of what the client still sends, so Windows doesn't
//!   reset the connection before the answer is read.
//! - KIT_BASALT_BINDRETRY: a busy port is tried again every 10 s (old: the gate exits).
//! - KIT_GPU_LOCK: the named lock shared with the Images server around the GPU handoff (see images::gpu_lock).

use crate::images::{self, JobLimits, Llm};
use crate::json::{self, Json};
use std::ffi::c_void;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::windows::io::{AsRawHandle, AsRawSocket};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const BUF: usize = 64 << 10;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_SUSPENDED: u32 = 0x0000_0004;
const OUT_LOG_MAX: u64 = 32 << 20;
/// Routes that need the model: they start Basalt and count as use for the idle stop.
const WORK: [&str; 5] = ["/v1/chat/completions", "/v1/completions", "/v1/messages", "/v1/messages/count_tokens", "/v1/responses"];
/// Hop-by-hop headers the gate sets itself.
const HOP: [&str; 7] = ["host", "connection", "keep-alive", "proxy-connection", "upgrade", "te", "expect"];

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attr: *mut c_void, name: *const u16) -> isize;
    fn SetInformationJobObject(job: isize, class: i32, info: *const c_void, len: u32) -> i32;
    fn AssignProcessToJobObject(job: isize, process: *mut c_void) -> i32;
    fn TerminateJobObject(job: isize, code: u32) -> i32;
    fn CloseHandle(h: isize) -> i32;
}

#[link(name = "ntdll")]
unsafe extern "system" {
    /// Resumes every thread of a process started with CREATE_SUSPENDED (an NTSTATUS; 0 = success).
    fn NtResumeProcess(process: *mut c_void) -> i32;
}

/// WSAPOLLFD.
#[repr(C)]
struct PollFd {
    fd: usize,
    events: i16,
    revents: i16,
}
const POLLRDNORM: i16 = 0x0100;

#[link(name = "ws2_32")]
unsafe extern "system" {
    fn WSAPoll(fds: *mut PollFd, n: u32, timeout_ms: i32) -> i32;
}

/// Why the idle loop stops Basalt when the user loaded a model in Bionic (its models are then not loaded back).
const YIELD: &str = "a Bionic model was loaded";
/// Why the tick stops Basalt at once (KIT_BASALT_YIELD_HARD): Bionic started a llama.cpp model beside it.
const HARD_YIELD: &str = "llama-server.exe appeared beside Basalt (hard yield)";

/// The first process in `now` that was not in `base`: a llama-server.exe started after Basalt's spawn.
fn new_pid(base: &[u32], now: &[u32]) -> Option<u32> {
    now.iter().copied().find(|p| !base.contains(p))
}

/// Whether Basalt fits: Err (the 503's message) when free RAM or VRAM is below its floor. None = not measurable
/// (that check is skipped, the caller logs it); a floor of 0 turns its check off.
fn room_check(ram_free: Option<u64>, vram_free: Option<u64>, min_ram: u64, min_vram: u64) -> Result<(), String> {
    let mut short = Vec::new();
    if min_ram > 0 && let Some(r) = ram_free && r < min_ram {
        short.push(format!("{r} MiB of RAM free, it needs {min_ram} (KIT_BASALT_MIN_FREE_RAM_MIB)"));
    }
    if min_vram > 0 && let Some(v) = vram_free && v < min_vram {
        short.push(format!("{v} MiB of VRAM free, it needs {min_vram} (KIT_BASALT_MIN_FREE_VRAM_MIB)"));
    }
    if short.is_empty() {
        Ok(())
    } else {
        Err(format!("Basalt won't start: {}. Close what holds the memory (another model, a game), then send again", short.join("; ")))
    }
}

/// Everything the gate needs to know, read once (`from_env`); tests build their own.
pub struct Cfg {
    /// where Bionic sends requests (its baseUrl's port)
    pub port: u16,
    /// where Basalt listens (127.0.0.1 only)
    pub inner: u16,
    /// stop Basalt after this long with no generation running; None = never
    pub idle: Option<Duration>,
    pub start_timeout: Duration,
    /// how often the idle loop looks
    pub tick: Duration,
    /// a read of Basalt's answer gives up after this long without a byte (a stuck server must free its slot)
    pub upstream_timeout: Duration,
    pub exe: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    /// refuse to start unless `cwd\.venv` exists (Basalt's Python packages; start-basalt.ps1 runs `uv sync` for it)
    pub venv_check: bool,
    /// what /v1/models lists while Basalt is down (the `model` Bionic sends)
    pub model_id: String,
    pub log_path: PathBuf,
    /// Basalt's stdout and stderr
    pub out_path: PathBuf,
    /// kit-use-basalt.txt, or None to leave it alone
    pub switch: Option<PathBuf>,
    pub unload: bool,
    pub restore: bool,
    pub gamecheck: bool,
    pub imagescheck: bool,
    pub graceful: bool,
    pub origin_check: bool,
    pub max_conns: usize,
    /// after Basalt refused its settings (exit 78), starts are refused this long without trying
    pub refuse_for: Duration,
    /// a request waits this long for a start at most (None: the old wait, start on the request's thread)
    pub hold: Option<Duration>,
    pub quick_fail: bool,
    pub preempt: bool,
    pub keep_loaded: bool,
    pub yield_llm: bool,
    /// KIT_BASALT_YIELD_HARD: a llama-server.exe that appears while Basalt starts or runs stops Basalt at once, mid
    /// generation too (two models in VRAM hang the PC: a failed request is the lesser harm)
    pub yield_hard: bool,
    /// KIT_BASALT_MIN_FREE_RAM_MIB / KIT_BASALT_MIN_FREE_VRAM_MIB: a start is refused (503) unless this much physical
    /// RAM and VRAM is free once Bionic's models are unloaded; 0 = no check
    pub min_free_ram_mib: u64,
    pub min_free_vram_mib: u64,
    /// foreground processes whose fullscreen is not a game (lowercase file names)
    pub fs_exempt: Vec<String>,
    pub watch_client: bool,
    pub strict: bool,
    pub drain: bool,
    pub gpu_lock: bool,
    /// a busy port is tried again this often (None: exit)
    pub bind_retry: Option<Duration>,
}

/// The flags Basalt is started with beyond the built-in ones: `preset` (preset-flags.txt), then `extra` (KIT_BASALT_ARGS).
pub struct Flags<'a> {
    /// KIT_BASALT_KV (default nvfp4)
    pub kv: &'a str,
    /// KIT_BASALT_PLEIO (default ram)
    pub ple_io: &'a str,
    /// KIT_BASALT_SPEC: None or blank = no `--spec` (Basalt's own drafter)
    pub spec: Option<&'a str>,
    pub preset: Option<&'a str>,
    pub extra: Option<&'a str>,
}

/// The name of a flag token (`--kv` of `--kv` and of `--kv=nvfp4`), None for a value.
fn flag_name(t: &str) -> Option<&str> {
    t.starts_with("--").then(|| t.split_once('=').map_or(t, |(k, _)| k))
}

/// Puts the flags of `text` (whitespace-separated; `#` starts a comment to the end of its line) into `groups`: a
/// flag already there (`--kv nvfp4` or `--kv=nvfp4`) has its whole group (flag and values) replaced where it stands,
/// a new one is added at the end. `--host` and `--port` stay the gate's: it proxies to that address.
fn overlay(groups: &mut Vec<Vec<String>>, text: &str) {
    let tokens = text.lines().map(|l| l.split('#').next().unwrap_or("")).flat_map(str::split_whitespace);
    let mut new: Vec<Vec<String>> = Vec::new();
    for t in tokens {
        match new.last_mut() {
            Some(g) if flag_name(t).is_none() => g.push(t.to_string()),
            _ => new.push(vec![t.to_string()]), // a flag, or a stray value before any flag (kept as its own group)
        }
    }
    for g in new {
        let name = flag_name(&g[0]).map(str::to_string);
        if matches!(name.as_deref(), Some("--host" | "--port")) {
            continue;
        }
        match name.and_then(|n| groups.iter().position(|o| flag_name(&o[0]) == Some(n.as_str()))) {
            Some(i) => groups[i] = g,
            None => groups.push(g),
        }
    }
}

/// Basalt's command line: start-basalt.ps1's flags (sampling = Qwen 4 Optimal's model.yaml: Bionic sends none for
/// external models), `--spec` when given, then preset-flags.txt and KIT_BASALT_ARGS, each flag of those replacing
/// the built-in one of the same name instead of being passed twice.
fn basalt_args(model: &Path, inner: u16, ctx: u64, slots: u64, f: &Flags) -> Vec<String> {
    let mut groups: Vec<Vec<String>> = vec![vec!["--host".into(), "127.0.0.1".into()], vec!["--port".into(), inner.to_string()]];
    for (k, v) in [
        ("--max-context", ctx.to_string()),
        ("--max-running", slots.to_string()),
        ("--kv", f.kv.trim().to_string()),
        ("--ple-io", f.ple_io.trim().to_string()),
        ("--temperature", "1".into()),
        ("--top-k", "20".into()),
        ("--top-p", "0.95".into()),
        ("--min-p", "0.01".into()),
        ("--presence-penalty", "0".into()),
        ("--repetition-penalty", "1".into()),
    ] {
        groups.push(vec![k.into(), v]);
    }
    if let Some(s) = f.spec.map(str::trim).filter(|s| !s.is_empty()) {
        groups.push(vec!["--spec".into(), s.into()]);
    }
    overlay(&mut groups, f.preset.unwrap_or_default());
    overlay(&mut groups, f.extra.unwrap_or_default());
    let mut args: Vec<String> = vec!["serve".into(), model.to_string_lossy().into_owned()];
    args.extend(groups.into_iter().flatten());
    args
}

/// The value of flag `name` in a command line (`--kv nvfp4` or `--kv=nvfp4`; the last one counts), "" when absent.
fn arg_value<'a>(args: &'a [String], name: &str) -> &'a str {
    let mut out = "";
    for (i, a) in args.iter().enumerate() {
        if a == name {
            out = args.get(i + 1).map_or("", |v| if v.starts_with("--") { "" } else { v.as_str() });
        } else if let Some(v) = a.strip_prefix(name).and_then(|r| r.strip_prefix('=')) {
            out = v;
        }
    }
    out
}

impl Cfg {
    pub fn from_env() -> Cfg {
        let var = |k: &str| std::env::var(k).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        let on = |k: &str| var(k).is_none_or(|v| v != "0");
        let num = |k: &str, d: u64| var(k).and_then(|v| v.parse().ok()).unwrap_or(d);
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let base = home.join(r".lmstudio\basalt");
        let root = var("KIT_BASALT_ROOT").map(PathBuf::from).unwrap_or_else(|| base.join(r"v0.10.0\basalt-v0.10.0-windows-x64"));
        let model = var("KIT_BASALT_MODEL").map(PathBuf::from).unwrap_or_else(|| base.join(r"models\Qwen4-35B-A3B-abliterated-NVFP4.basalt"));
        let inner = num("KIT_BASALT_INNER_PORT", 8081) as u16;
        // KIT_BASALT_SPEC unset or empty: no --spec (Basalt's default drafter, measured fastest at every load).
        // basalt\preset-flags.txt (optional, read once) and then KIT_BASALT_ARGS replace built-in flags by name.
        let preset = std::fs::read_to_string(base.join("preset-flags.txt")).ok();
        let (kv, ple_io) = (var("KIT_BASALT_KV").unwrap_or_else(|| "nvfp4".into()), var("KIT_BASALT_PLEIO").unwrap_or_else(|| "ram".into()));
        let (spec, extra) = (var("KIT_BASALT_SPEC"), var("KIT_BASALT_ARGS"));
        let flags = Flags { kv: &kv, ple_io: &ple_io, spec: spec.as_deref(), preset: preset.as_deref(), extra: extra.as_deref() };
        let args = basalt_args(&model, inner, num("KIT_BASALT_CONTEXT", 262_144), num("KIT_BASALT_SLOTS", 20), &flags);
        let hold = num("KIT_BASALT_HOLD_SECS", 230);
        let fs_exempt = images::fs_exempt_list(var("KIT_BASALT_FS_EXEMPT").as_deref(), var("KIT_BASALT_FS_EXEMPT_EXTRA").as_deref());
        // cuBLAS 13 DLLs: LM Studio's CUDA 13 engine ships them
        let vendor = home.join(r".lmstudio\extensions\backends\vendor\win-llama-cuda13-vendor-v1");
        let path = format!("{};{}", vendor.display(), std::env::var("PATH").unwrap_or_default());
        let idle = num("KIT_BASALT_IDLE_MIN", 10);
        Cfg {
            port: num("KIT_BASALT_PORT", 8080) as u16,
            inner,
            idle: (idle > 0).then(|| Duration::from_secs(idle * 60)),
            start_timeout: Duration::from_secs(num("KIT_BASALT_START_SECS", 200)),
            tick: Duration::from_secs(5),
            upstream_timeout: Duration::from_secs(15 * 60),
            exe: root.join(r"bin\basalt.exe"),
            args,
            cwd: root,
            env: vec![("PATH".into(), path)],
            venv_check: true,
            model_id: model.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            log_path: base.join("gate.log"),
            out_path: base.join("gate-basalt.log"),
            switch: on("KIT_BASALT_SWITCH").then(|| home.join(crate::basalt::SWITCH)),
            unload: on("KIT_BASALT_UNLOAD"),
            restore: on("KIT_BASALT_RESTORE"),
            gamecheck: on("KIT_BASALT_GAMECHECK"),
            imagescheck: on("KIT_BASALT_IMAGESCHECK"),
            graceful: on("KIT_BASALT_GRACEFUL"),
            origin_check: on("KIT_BASALT_ORIGINCHECK"),
            max_conns: 48,
            refuse_for: Duration::from_secs(10 * 60),
            hold: (hold > 0).then(|| Duration::from_secs(hold)),
            quick_fail: on("KIT_BASALT_QUICKFAIL"),
            preempt: on("KIT_BASALT_PREEMPT"),
            keep_loaded: on("KIT_BASALT_KEEPLOADED"),
            yield_llm: on("KIT_BASALT_YIELD"),
            yield_hard: on("KIT_BASALT_YIELD_HARD"),
            // Basalt's working set measured ~35.7 GB (its pinned RAM included); apps take 15-20 GB of the 61.7 GB
            // 36 GB: Basalt's Qwen pack holds ~33 GB of RAM once loaded, plus its own 3 GB reserve (was 40 GB, which refused
            // restarts at 35-38 GB free on 2026-12-19 and failed two helpers)
            min_free_ram_mib: num("KIT_BASALT_MIN_FREE_RAM_MIB", 36_000),
            // the RTX 5080 has 16 303 MiB and shows ~15 180 free with nothing loaded: 15 500 would refuse every start.
            // Basalt holds ~15 GB with --vram-reserve-mib; 14 000 still catches a second model (or a game) on the GPU.
            min_free_vram_mib: num("KIT_BASALT_MIN_FREE_VRAM_MIB", 14_000),
            fs_exempt,
            watch_client: on("KIT_BASALT_WATCHCLIENT"),
            strict: on("KIT_BASALT_STRICT"),
            drain: on("KIT_BASALT_DRAIN"),
            gpu_lock: on("KIT_GPU_LOCK"),
            bind_retry: on("KIT_BASALT_BINDRETRY").then(|| Duration::from_secs(10)),
        }
    }
}

// ---------- logs ----------

fn log_to(path: &Path, line: &str) {
    let t = crate::sys::local_time();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {line}", t.year, t.month, t.day, t.hour, t.minute, t.second);
    }
}

/// The serving gate's log, for the Images helpers (`unload_llms`, `restore_llms`) that take a plain `fn`.
static LOG: OnceLock<PathBuf> = OnceLock::new();

fn log_global(line: &str) {
    if let Some(p) = LOG.get() {
        log_to(p, line);
    }
}

// ---------- Basalt's process ----------

/// A running Basalt: its process and the job object that holds its whole tree. Dropping it ends them all (also on
/// an unwind), waits for the process and closes the job's handle.
struct Run {
    child: Child,
    job: isize,
}

impl Drop for Run {
    fn drop(&mut self) {
        // SAFETY: `job` is a job handle this Run owns; it is closed exactly once, here.
        unsafe {
            TerminateJobObject(self.job, 1);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        // SAFETY: as above.
        unsafe {
            CloseHandle(self.job);
        }
    }
}

/// A job object that ends its processes when its last handle closes (the gate's exit included). 0 on failure.
fn new_job() -> isize {
    // SAFETY: plain Win32 calls with a correctly sized, zero-initialised struct; the handle is closed if it can't be set up.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
        if job == 0 {
            return 0;
        }
        let mut lim = JobLimits::default();
        lim.flags = images::JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(job, images::JOB_OBJECT_EXTENDED_LIMIT_INFORMATION, (&lim as *const JobLimits).cast(), 144) == 0 {
            CloseHandle(job);
            return 0;
        }
        job
    }
}

/// Starts the process suspended, puts it in a fresh job before it runs a single instruction (so nothing it spawns
/// can escape the job), then lets it run.
fn spawn(cfg: &Cfg) -> Result<Run, String> {
    if cfg.out_path.metadata().is_ok_and(|m| m.len() > OUT_LOG_MAX) {
        let _ = std::fs::rename(&cfg.out_path, cfg.out_path.with_extension("log.old"));
    }
    let out = std::fs::OpenOptions::new().create(true).append(true).open(&cfg.out_path).map_err(|e| format!("couldn't open {}: {e}", cfg.out_path.display()))?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut child = Command::new(&cfg.exe)
        .args(&cfg.args)
        .current_dir(&cfg.cwd)
        .envs(cfg.env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err))
        .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
        .spawn()
        .map_err(|e| format!("couldn't start {}: {e}", cfg.exe.display()))?;
    let job = new_job();
    // SAFETY: the child's process handle is valid while `child` lives.
    if job == 0 || unsafe { AssignProcessToJobObject(job, child.as_raw_handle()) } == 0 {
        let _ = child.kill();
        let _ = child.wait();
        if job != 0 {
            // SAFETY: a job handle made above, closed once.
            unsafe { CloseHandle(job) };
        }
        return Err("couldn't put Basalt in a job object (it could outlive the gate), so it wasn't started".into());
    }
    let run = Run { child, job };
    // SAFETY: as above; on failure `run` is dropped, which ends the suspended process.
    if unsafe { NtResumeProcess(run.child.as_raw_handle()) } != 0 {
        return Err("couldn't resume Basalt's process".into());
    }
    Ok(run)
}

fn loaded_true(body: &str) -> bool {
    json::parse(body).ok().is_some_and(|j| matches!(j.get("loaded"), Some(Json::Bool(true))))
}

// ---------- the state machine ----------
//
// Stopped -> Starting -> Running -> Stopping -> Stopped, as images.rs does for sd-server. The lock is held only for
// the short transitions; lms (up to 60 s per model), Basalt's load (up to start_timeout) and the reload of Bionic's
// models run without it, so status, /v1/models and running streams never wait. One transition at a time, so lms
// calls never overlap; whoever needs its outcome waits on the condvar.

#[derive(Clone, Copy, PartialEq, Debug)]
enum Phase {
    Stopped,
    Starting,
    Running,
    Stopping,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Phase::Stopped => "stopped",
            Phase::Starting => "starting",
            Phase::Running => "running",
            Phase::Stopping => "stopping",
        }
    }
}

struct St {
    phase: Phase,
    run: Option<Run>,
    /// Bionic's models the gate unloaded, to load back when Basalt stops
    unloaded: Vec<Llm>,
    /// generation requests in flight (each holds an `Active`)
    active: usize,
    /// when the last generation request began or ended
    last: Instant,
    /// counts starts, so a caller that waited on one knows when it ended, and how
    starts: u64,
    err: Option<String>,
    stop_req: bool,
    refused_until: Option<Instant>,
    /// a prompt waits for a stop to end: skip loading Bionic's models back (KIT_BASALT_PREEMPT)
    want_start: bool,
    /// when the idle loop last asked lms whether the user loaded a model (KIT_BASALT_YIELD)
    llm_check: Option<Instant>,
    /// KIT_BASALT_YIELD_HARD: watching for llama-server.exe (from Basalt's spawn until it stops), the ids that ran at
    /// the spawn (a process the unload left exiting is not a new model), and the tick's reused list
    llama_watch: bool,
    llama_base: Vec<u32>,
    llama_now: Vec<u32>,
}

pub struct Gate {
    cfg: Cfg,
    st: Mutex<St>,
    cv: Condvar,
    conns: AtomicUsize,
    /// the "image server runs: loading back later" line was logged (once per wait, not every 5 s)
    sd_logged: AtomicBool,
}

/// A generation request in flight: Basalt is not stopped for idleness while one lives.
struct Active<'a>(&'a Gate);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        let mut g = self.0.lock();
        g.active = g.active.saturating_sub(1);
        g.last = Instant::now();
    }
}

/// Ends the Starting phase if `start` unwinds, so no caller waits for good.
struct StartGuard<'a>(&'a Gate, bool);
impl Drop for StartGuard<'_> {
    fn drop(&mut self) {
        if !self.1 {
            let mut g = self.0.lock();
            g.phase = Phase::Stopped;
            g.err = Some("Basalt failed to start".into());
            g.stop_req = false;
            g.llama_watch = false;
            self.0.cv.notify_all();
        }
    }
}

/// Why the idle loop should stop Basalt (or finish a stop) now, from what it sees. `user_llm`: the user loaded a
/// model in Bionic meanwhile.
/// `hard` (KIT_BASALT_YIELD_HARD): the user's model wins mid-generation too.
#[allow(clippy::too_many_arguments)]
fn idle_step(phase: Phase, up: bool, active: usize, since_last: Duration, idle: Option<Duration>, has_unloaded: bool, user_llm: bool, hard: bool) -> Option<&'static str> {
    match phase {
        Phase::Running if !up => Some("Basalt exited"),
        Phase::Running if (active == 0 || hard) && user_llm => Some(YIELD),
        Phase::Running if active == 0 && idle.is_some_and(|d| since_last > d) => Some("idle"),
        Phase::Stopped if has_unloaded => Some("loading Bionic's model back"),
        _ => None,
    }
}

/// Whether a switch file names `port` (its first line that is not blank or `#`).
fn switch_names(path: &Path, port: u16) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).map(|l| l.parse() == Ok(port)))
        .unwrap_or(false)
}

impl Gate {
    pub fn new(cfg: Cfg) -> Gate {
        Gate {
            cfg,
            st: Mutex::new(St {
                phase: Phase::Stopped,
                run: None,
                unloaded: Vec::new(),
                active: 0,
                last: Instant::now(),
                starts: 0,
                err: None,
                stop_req: false,
                refused_until: None,
                want_start: false,
                llm_check: None,
                llama_watch: false,
                llama_base: Vec::new(),
                llama_now: Vec::new(),
            }),
            cv: Condvar::new(),
            conns: AtomicUsize::new(0),
            sd_logged: AtomicBool::new(false),
        }
    }

    fn log(&self, line: &str) {
        log_to(&self.cfg.log_path, line);
    }

    fn lock(&self) -> MutexGuard<'_, St> {
        self.st.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn wait<'a>(&self, g: MutexGuard<'a, St>) -> MutexGuard<'a, St> {
        self.cv.wait(g).unwrap_or_else(|p| p.into_inner())
    }

    /// Whether Basalt's process still runs. One that exited is dropped (its job ends whatever it left behind).
    fn alive(&self, st: &mut St) -> bool {
        match st.run.as_mut().map(|r| r.child.try_wait()) {
            Some(Ok(None)) => true,
            Some(r) => {
                let code = r.ok().flatten().and_then(|s| s.code());
                st.run = None;
                self.log(&format!("Basalt exited by itself (code {code:?}); see gate-basalt.log"));
                false
            }
            None => false,
        }
    }

    fn running(&self) -> bool {
        self.lock().phase == Phase::Running
    }

    fn write_switch(&self) {
        let Some(p) = &self.cfg.switch else { return };
        let text = format!("# kit --basalt (the Basalt gate) writes this while its Basalt runs and deletes it when Basalt stops.\n{}\n", self.cfg.port);
        let tmp = p.with_extension("txt.gate-tmp");
        if std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, p)).is_err() {
            let _ = std::fs::remove_file(&tmp);
            self.log(&format!("couldn't write {}", p.display()));
        }
    }

    /// Deletes the switch file if it names the gate's port (a hand-started Basalt's file names its own).
    fn remove_switch(&self) {
        if let Some(p) = &self.cfg.switch
            && switch_names(p, self.cfg.port)
        {
            let _ = std::fs::remove_file(p);
        }
    }

    /// Makes sure Basalt runs, starting it if needed, and counts the caller as a generation in flight. With a hold
    /// limit the start runs on its own thread, and the caller gives up waiting at the limit while the start goes on
    /// (Bionic gives up on headers after 300 s and would show an error anyway; a 503 says to send again).
    fn ensure(&'static self) -> Result<Active<'static>, String> {
        let deadline = self.cfg.hold.map(|d| Instant::now() + d);
        let mut g = self.lock();
        let mut waited: Option<u64> = None;
        loop {
            // the start this call waited on failed: share its error, don't try again
            if let Some(w) = waited.take()
                && g.starts == w
                && g.phase != Phase::Starting
                && let Some(e) = &g.err
            {
                return Err(e.clone());
            }
            let up = self.alive(&mut g);
            match g.phase {
                Phase::Running if up => {
                    g.active += 1;
                    g.last = Instant::now();
                    return Ok(Active(self));
                }
                Phase::Starting | Phase::Stopping => {
                    if g.phase == Phase::Starting {
                        waited = Some(g.starts);
                    } else if self.cfg.preempt {
                        // the stop then skips loading Bionic's models back: this start would unload them again
                        g.want_start = true;
                    }
                    g = match deadline {
                        None => self.wait(g),
                        Some(t) => {
                            let left = t.saturating_duration_since(Instant::now());
                            if left.is_zero() {
                                return Err(format!(
                                    "Basalt is still loading (this request waited {} s, near Bionic's 300 s limit): send it again in a minute",
                                    self.cfg.hold.map_or(0, |d| d.as_secs())
                                ));
                            }
                            self.cv.wait_timeout(g, left).unwrap_or_else(|p| p.into_inner()).0
                        }
                    };
                }
                Phase::Running | Phase::Stopped => {
                    if let Some(t) = g.refused_until
                        && Instant::now() < t
                    {
                        return Err(format!(
                            "Basalt refused its settings (exit 78) at its last start; the gate tries again in {} s. See gate-basalt.log",
                            t.saturating_duration_since(Instant::now()).as_secs()
                        ));
                    }
                    g.phase = Phase::Starting;
                    g.starts += 1;
                    g.err = None;
                    g.stop_req = false;
                    g.want_start = false;
                    let mine = g.starts;
                    drop(g);
                    if self.cfg.hold.is_none() {
                        self.start()?;
                    } else if std::thread::Builder::new().stack_size(512 << 10).spawn(move || drop(self.start())).is_err() {
                        self.start()?; // no thread to be had: start here, as before
                    }
                    g = self.lock();
                    waited = Some(mine);
                }
            }
        }
    }

    /// The Starting phase, run by the caller that began it, without the lock.
    fn start(&self) -> Result<(), String> {
        let mut guard = StartGuard(self, false);
        let t0 = Instant::now();
        let launched = self.launch();
        let mut g = self.lock();
        let r = match launched {
            Ok(run) if !g.stop_req => {
                g.run = Some(run);
                g.phase = Phase::Running;
                g.last = Instant::now();
                self.write_switch();
                self.log(&format!("Basalt ready in {} ms on 127.0.0.1:{} (gate :{})", t0.elapsed().as_millis(), self.cfg.inner, self.cfg.port));
                Ok(())
            }
            Ok(run) => {
                drop(g);
                drop(run);
                g = self.lock();
                Err("Basalt's start was stopped".to_string())
            }
            Err(e) => Err(e),
        };
        if let Err(e) = &r {
            self.log(&format!("Basalt didn't start: {e}"));
            // quick: the waiting requests get the error now; Bionic's models stay listed and the idle loop loads them
            // back (Stopped with `unloaded` filled), unless a prompt starts Basalt again first.
            // Old: give them back while still Starting (so no other lms call overlaps), the requests waiting meanwhile.
            if !self.cfg.quick_fail {
                let list = std::mem::take(&mut g.unloaded);
                drop(g);
                let later = self.give_back(list);
                g = self.lock();
                g.unloaded.extend(later);
            }
            g.phase = Phase::Stopped;
            g.err = Some(e.clone());
            g.llama_watch = false;
        }
        g.stop_req = false;
        guard.1 = true;
        self.cv.notify_all();
        r
    }

    /// Frees the GPU, starts Basalt and waits until its model is loaded.
    fn launch(&self) -> Result<Run, String> {
        let cfg = &self.cfg;
        // the GPU handoff lock (images::gpu_lock), held from the checks up to the spawn: the Images server takes it
        // around its own Basalt check, unload and spawn, and around loading the chat model back
        let gpu = if cfg.gpu_lock {
            images::gpu_lock(images::GPU_LOCK, Duration::from_secs(120))
                .map_err(|_| "the Images server is handing the GPU over (starting its image server, or loading the chat model back): send again in a minute".to_string())?
        } else {
            None
        };
        if cfg.imagescheck && images::running("sd-server.exe") {
            return Err("the Images page's image server (sd-server) holds the GPU: leave the Images page (it stops in 15 s), then send again".into());
        }
        if cfg.gamecheck && let Some(state) = images::game_has_screen(&cfg.fs_exempt) {
            return Err(format!("a fullscreen game or presentation has the screen (state {state}): Basalt (15 GB of VRAM, 48 GB of RAM) won't load now"));
        }
        if cfg.venv_check && !cfg.cwd.join(".venv").is_dir() {
            return Err(format!("Basalt's Python packages are missing: run `uv sync` once in {} (start-basalt.ps1 does it)", cfg.cwd.display()));
        }
        if !cfg.exe.is_file() {
            return Err(format!("Basalt not found at {}", cfg.exe.display()));
        }
        if cfg.yield_hard {
            // the llama-server.exe running now is the baseline; any other one from here on (the unload and the room
            // check below take seconds) is a model loaded beside Basalt. Armed BEFORE the unload, so one that starts
            // or is mid-load in that window is not counted as the baseline.
            let mut g = self.lock();
            let St { llama_base, .. } = &mut *g;
            images::pids_of("llama-server.exe", llama_base);
            g.llama_watch = true;
        }
        if cfg.unload {
            let mut freed = Vec::new();
            let r = images::unload_llms(&mut freed, log_global);
            // recorded even when a later unload failed, so they are all loaded back
            if !freed.is_empty() {
                let mut g = self.lock();
                freed.retain(|m| !g.unloaded.iter().any(|u| u.id == m.id));
                g.unloaded.append(&mut freed);
            }
            r.map_err(|e| {
                if e.contains("answering") { "Bionic's local model is answering right now: Basalt can't take the GPU until it's done; send again then".to_string() } else { e }
            })?;
        }
        let stop_req = || self.lock().stop_req;
        if stop_req() {
            return Err("Basalt's start was stopped".into());
        }
        if cfg.unload {
            self.llama_gone()?;
            if stop_req() {
                return Err("Basalt's start was stopped".into());
            }
        }
        self.check_room()?;
        self.log(&format!("starting Basalt: {} {}", cfg.exe.display(), cfg.args.join(" ")));
        let mut run = spawn(cfg)?;
        drop(gpu); // basalt.exe runs now: the Images server's check sees it
        let t0 = Instant::now();
        loop {
            match run.child.try_wait() {
                Ok(None) => {}
                Ok(Some(s)) if s.code() == Some(78) => {
                    self.lock().refused_until = Some(Instant::now() + cfg.refuse_for);
                    return Err("Basalt refused its settings (exit 78: the context, slots or KV floor don't fit); see gate-basalt.log".into());
                }
                Ok(Some(s)) => return Err(format!("Basalt exited while loading (code {:?}); see gate-basalt.log", s.code())),
                Err(e) => return Err(format!("couldn't watch Basalt's process: {e}")),
            }
            if stop_req() {
                return Err("Basalt's start was stopped".into());
            }
            if let Ok((200, body)) = crate::http::get_quick(cfg.inner, "/health")
                && loaded_true(&body)
            {
                return Ok(run);
            }
            if t0.elapsed() > cfg.start_timeout {
                return Err(format!("Basalt didn't load within {} s", cfg.start_timeout.as_secs()));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// After the unload no llama-server.exe may be alive (a model of the user's, or one still exiting): Basalt beside a
    /// llama model froze the PC. Waits up to 10 s for the unloaded ones to exit, then refuses the start.
    fn llama_gone(&self) -> Result<(), String> {
        let t0 = Instant::now();
        let mut now = Vec::new();
        loop {
            // an unreadable process list is not "gone", but it must not block every start either: logged, then go on
            if !images::pids_of("llama-server.exe", &mut now) {
                self.log("the process list couldn't be read: the llama-server.exe check was skipped");
                return Ok(());
            }
            if now.is_empty() {
                return Ok(());
            }
            if t0.elapsed() > Duration::from_secs(10) || self.lock().stop_req {
                let e = format!("llama-server.exe (pid {}) still runs: Basalt won't load beside a llama.cpp model (two models in VRAM hang the PC); unload it, then send again", now[0]);
                self.log(&format!("start refused: {e}"));
                return Err(e);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// Free RAM and VRAM against their floors (`room_check`). An unload just done frees its memory as llama-server
    /// exits, so a shortfall is measured again for up to 10 s before the start is refused.
    fn check_room(&self) -> Result<(), String> {
        let cfg = &self.cfg;
        if cfg.min_free_ram_mib == 0 && cfg.min_free_vram_mib == 0 {
            return Ok(());
        }
        let t0 = Instant::now();
        loop {
            let ram = crate::sys::avail_ram_mib();
            let vram = if cfg.min_free_vram_mib > 0 { crate::sys::free_vram_mib() } else { None };
            let r = room_check(ram, vram, cfg.min_free_ram_mib, cfg.min_free_vram_mib);
            if r.is_ok() || t0.elapsed() > Duration::from_secs(10) || self.lock().stop_req {
                if ram.is_none() || (cfg.min_free_vram_mib > 0 && vram.is_none()) {
                    self.log(&format!("free memory not fully measurable (RAM {ram:?} MiB, VRAM {vram:?} MiB): that check was skipped"));
                }
                if let Err(e) = &r {
                    self.log(&format!("start refused: {e}"));
                }
                return r;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// KIT_BASALT_YIELD_HARD, from the tick: a llama-server.exe that started after Basalt's spawn (pid), while Basalt
    /// starts or runs. One process-list snapshot (about a millisecond) into a reused list.
    fn llama_appeared(&self) -> Option<u32> {
        if !self.cfg.yield_hard {
            return None;
        }
        let mut g = self.lock();
        if !g.llama_watch || !matches!(g.phase, Phase::Starting | Phase::Running) {
            return None;
        }
        let St { llama_base, llama_now, .. } = &mut *g;
        if !images::pids_of("llama-server.exe", llama_now) {
            return None;
        }
        // a baseline process that exited is forgotten, so its id coming back on a new process counts as new
        llama_base.retain(|p| llama_now.contains(p));
        new_pid(llama_base, llama_now)
    }

    /// Stops Basalt and loads Bionic's models back, without holding the lock meanwhile. `cond` is checked under the
    /// lock first and again after any wait (the reason may have gone). Returns whether it stopped (or found nothing).
    /// `give`: load Bionic's models back (false when the user loaded one: their choice stands).
    fn stop(&self, why: &str, give: bool, cond: impl Fn(&Gate, &mut St) -> bool) -> bool {
        let mut g = self.lock();
        loop {
            if !cond(self, &mut g) {
                return false;
            }
            match g.phase {
                Phase::Starting => {
                    g.stop_req = true;
                    g = self.wait(g);
                }
                Phase::Stopping => g = self.wait(g),
                Phase::Stopped if g.unloaded.is_empty() => return true,
                Phase::Running | Phase::Stopped => {
                    g.phase = Phase::Stopping;
                    g.llama_watch = false;
                    let run = g.run.take();
                    let list = std::mem::take(&mut g.unloaded);
                    drop(g);
                    self.remove_switch();
                    if let Some(run) = run {
                        if self.cfg.graceful {
                            // lets Basalt release the model in order; the job ends the tree right after either way.
                            // A hard yield waits 3 s at most: the other model is loading into the same VRAM.
                            let wait = Duration::from_secs(if why == HARD_YIELD { 3 } else { 15 });
                            let _ = crate::http::request(self.cfg.inner, "POST", "/pause", Some("{\"unload\":true}"), wait);
                        }
                        drop(run);
                        self.log(&format!("Basalt stopped ({why})"));
                    }
                    // what a game (or a waiting prompt, or the image server) kept from loading back stays listed, for
                    // the idle loop's next pass
                    let later = if give {
                        self.give_back(list)
                    } else {
                        if !list.is_empty() {
                            self.log(&format!("not loading {} back: {why}", list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(", ")));
                        }
                        Vec::new()
                    };
                    g = self.lock();
                    g.unloaded.extend(later);
                    g.phase = Phase::Stopped;
                    g.want_start = false;
                    self.cv.notify_all();
                    return true;
                }
            }
        }
    }

    /// Loads Bionic's models back (KIT_BASALT_RESTORE=0: forgets them, as before). Returns the ones left for later:
    /// a prompt waits for Basalt (KIT_BASALT_PREEMPT), the Images server holds the handoff lock or runs sd-server,
    /// or a game has the screen.
    fn give_back(&self, list: Vec<Llm>) -> Vec<Llm> {
        if !self.cfg.restore {
            return Vec::new();
        }
        if list.is_empty() {
            return list;
        }
        let wanted = || self.cfg.preempt && self.lock().want_start;
        if wanted() {
            self.log("a prompt is waiting for Basalt: Bionic's models stay unloaded for now");
            return list;
        }
        let gpu = if self.cfg.gpu_lock {
            match images::gpu_lock(images::GPU_LOCK, Duration::from_secs(60)) {
                Ok(l) => l,
                Err(()) => return list, // the Images server is mid-handoff: next pass
            }
        } else {
            None
        };
        if self.cfg.imagescheck && images::running("sd-server.exe") {
            if !self.sd_logged.swap(true, Ordering::Relaxed) {
                self.log("the Images page's image server runs: Bionic's models are loaded back once it stops");
            }
            return list;
        }
        self.sd_logged.store(false, Ordering::Relaxed);
        let later = images::restore_llms(list, log_global, self.cfg.gamecheck, &self.cfg.fs_exempt, self.cfg.keep_loaded, &wanted);
        drop(gpu);
        later
    }

    fn idle_reason(&self, st: &mut St, user_llm: bool) -> Option<&'static str> {
        let up = self.alive(st);
        idle_step(st.phase, up, st.active, st.last.elapsed(), self.cfg.idle, !st.unloaded.is_empty(), user_llm, self.cfg.yield_hard)
    }

    /// Whether the user loaded a model in Bionic while Basalt is up and idle. lms is asked at most every 30 s, and
    /// only while Bionic and llama-server run (a process-list read, about a millisecond, otherwise).
    fn user_llm_loaded(&self) -> bool {
        if !self.cfg.yield_llm {
            return false;
        }
        {
            let mut g = self.lock();
            // with the hard yield, a model loaded mid-generation counts too
            if g.phase != Phase::Running || (g.active != 0 && !self.cfg.yield_hard) || g.llm_check.is_some_and(|t| t.elapsed() < Duration::from_secs(30)) {
                return false;
            }
            if !images::running("llama-server.exe") || !images::running("Bionic.exe") {
                return false;
            }
            g.llm_check = Some(Instant::now());
        }
        images::loaded_llms().is_ok_and(|v| !v.is_empty())
    }

    /// One pass of the idle loop.
    /// The hard yield, every second from `serve` (a process-list read, about a millisecond). True if it stopped Basalt.
    fn hard_yield(&self) -> bool {
        let Some(pid) = self.llama_appeared() else { return false };
        let (phase, active) = {
            let g = self.lock();
            (g.phase.name(), g.active)
        };
        self.log(&format!(
            "!!! llama-server.exe (pid {pid}) started while Basalt is {phase} with {active} request(s) in flight: two models in VRAM hang the PC. Stopping Basalt NOW (KIT_BASALT_YIELD_HARD=0 turns this off)"
        ));
        // Bionic's models are not loaded back: one is loading already. A stop during Starting only asks the start to
        // end, so what it unloaded is dropped here, after it ended (or it would be loaded back beside the new model).
        self.stop(HARD_YIELD, false, |_, st| matches!(st.phase, Phase::Starting | Phase::Running));
        self.drop_unloaded(HARD_YIELD);
        true
    }

    /// Forgets the models the gate unloaded (logged): the user's own model owns the GPU now.
    fn drop_unloaded(&self, why: &str) {
        let list = std::mem::take(&mut self.lock().unloaded);
        if !list.is_empty() {
            self.log(&format!("not loading {} back: {why}", list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(", ")));
        }
    }

    fn tick(&self) {
        if self.hard_yield() {
            return;
        }
        let user_llm = self.user_llm_loaded();
        let why = {
            let mut g = self.lock();
            let why = self.idle_reason(&mut g, user_llm);
            // a hand-started launcher deletes the file at its start: put it back while ours runs
            if why.is_none()
                && g.phase == Phase::Running
                && let Some(p) = &self.cfg.switch
                && !p.exists()
            {
                self.write_switch();
            }
            why
        };
        if let Some(why) = why {
            let why = match (why, self.cfg.idle) {
                ("idle", Some(d)) if d.as_secs() >= 60 => format!("idle {} min", d.as_secs() / 60),
                ("idle", Some(d)) => format!("idle {} s", d.as_secs()),
                (w, _) => w.to_string(),
            };
            self.stop(&why, why != YIELD, |gate, st| gate.idle_reason(st, user_llm).is_some());
        }
    }

    fn status_json(&self) -> String {
        let mut g = self.lock();
        let up = self.alive(&mut g);
        let pid = g.run.as_ref().map_or(0, |r| r.child.id());
        let unloaded = g.unloaded.iter().map(|m| json::quote(&m.id)).collect::<Vec<_>>().join(",");
        // what Basalt runs with (or will, on the next prompt), from its command line: the Agents panel shows the
        // backend's capacity while Basalt is stopped. 0 / "" for what the line doesn't set.
        let num = |k: &str| arg_value(&self.cfg.args, k).parse::<u64>().unwrap_or(0);
        format!(
            "{{\"phase\":\"{}\",\"up\":{up},\"pid\":{pid},\"active\":{},\"idleSeconds\":{},\"idleLimitSeconds\":{},\"unloaded\":[{unloaded}],\"error\":{},\"model\":{},\"label\":{},\"slots\":{},\"context\":{},\"kv\":{},\"port\":{},\"basaltPort\":{}}}",
            g.phase.name(),
            g.active,
            g.last.elapsed().as_secs(),
            self.cfg.idle.map_or(0, |d| d.as_secs()),
            g.err.as_deref().map_or("null".to_string(), json::quote),
            json::quote(&self.cfg.model_id),
            json::quote(&crate::basalt::label_of(&self.cfg.model_id)),
            num("--max-running"),
            num("--max-context"),
            json::quote(arg_value(&self.cfg.args, "--kv")),
            self.cfg.port,
            self.cfg.inner
        )
    }

    fn model_json(&self) -> String {
        format!("{{\"id\":{},\"object\":\"model\",\"created\":0,\"owned_by\":\"basalt\"}}", json::quote(&self.cfg.model_id))
    }

    // ---------- HTTP ----------

    fn accept(&'static self, l: TcpListener) {
        loop {
            let mut c = match l.accept() {
                Ok((c, _)) => c,
                Err(_) => {
                    // no sockets or memory left: don't spin a core
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                }
            };
            if self.conns.try_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < self.cfg.max_conns).then_some(n + 1)).is_err() {
                let _ = c.set_write_timeout(Some(Duration::from_secs(1)));
                respond(&mut c, 503, "{\"error\":{\"message\":\"the Basalt gate is at its connection limit\"}}");
                if self.cfg.drain {
                    // on the accept thread: a short, bounded read (a full gate can wait 200 ms more for a free slot)
                    let mut small = [0u8; 4096];
                    drain(&mut c, &mut small, Duration::from_millis(200));
                }
                continue;
            }
            let slot = Slot(&self.conns);
            // a failed spawn drops the closure, and with it the slot and the connection
            if std::thread::Builder::new()
                .stack_size(512 << 10)
                .spawn(move || {
                    let _slot = slot;
                    self.handle(c);
                })
                .is_err()
            {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    fn handle(&'static self, mut c: TcpStream) {
        let _ = c.set_read_timeout(Some(Duration::from_secs(30)));
        let _ = c.set_write_timeout(Some(Duration::from_secs(60)));
        let _ = c.set_nodelay(true);
        let mut buf = vec![0u8; BUF]; // the connection's one buffer: head, body and stream
        let Some((end, filled)) = read_head(&mut c, &mut buf) else {
            respond(&mut c, 400, "{\"error\":{\"message\":\"bad request head\"}}");
            return;
        };
        let Ok(head) = std::str::from_utf8(&buf[..end]) else {
            respond(&mut c, 400, "{\"error\":{\"message\":\"request head is not UTF-8\"}}");
            return;
        };
        let h = parse_head(head);
        if self.cfg.origin_check && !local_ok(h.host, h.origin) {
            self.log(&format!("refused {} {}: foreign Host/Origin (host {:?}, origin {:?})", h.method, h.path, h.host, h.origin));
            respond(&mut c, 403, "{\"error\":{\"message\":\"the Basalt gate answers this PC's apps only\"}}");
            return;
        }
        if h.chunked {
            respond(&mut c, 501, "{\"error\":{\"message\":\"chunked request bodies aren't supported; send Content-Length\"}}");
            return;
        }
        let Some(len) = h.len else {
            respond(&mut c, 400, "{\"error\":{\"message\":\"bad Content-Length\"}}");
            return;
        };
        let route = route(h.method, h.path);
        let expect = h.expect;
        let up_head = upstream_head(head, self.cfg.inner);
        let have = filled - (end + 4);
        let what = format!("{} {}", h.method, h.path);
        let (post, null_origin, json_body) = (h.method == "POST", h.origin.is_some_and(|o| o.eq_ignore_ascii_case("null")), h.json);
        // an early answer reads the body first: Windows resets a socket closed with unread bytes, and the client
        // would see the reset instead of the answer
        let mut answer = |c: &mut TcpStream, code: u16, body: &str| {
            if expect {
                let _ = c.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
            }
            discard(c, &mut buf, have, len);
            respond(c, code, body);
        };
        if self.cfg.strict && post {
            // a sandboxed iframe or a data:/file: page sends Origin: null; a web page can only send JSON after a CORS
            // preflight, which the gate never grants
            if null_origin {
                self.log(&format!("refused {what}: Origin null"));
                return answer(&mut c, 403, &error_json("the Basalt gate doesn't take POSTs from pages without an origin (Origin: null)"));
            }
            if matches!(route, Route::Work | Route::Start | Route::Stop) && !json_body {
                self.log(&format!("refused {what}: Content-Type is not application/json"));
                return answer(&mut c, 415, &error_json("send Content-Type: application/json"));
            }
        }
        let mut _active = None;
        match route {
            Route::Status => return answer(&mut c, 200, &self.status_json()),
            Route::Stop => {
                self.stop("asked by /gate/stop", true, |_, _| true);
                return answer(&mut c, 200, &self.status_json());
            }
            Route::Start => {
                let r = self.ensure().map(drop);
                return match r {
                    Ok(()) => answer(&mut c, 200, &self.status_json()),
                    Err(e) => answer(&mut c, 503, &error_json(&e)),
                };
            }
            Route::Models if !self.running() => return answer(&mut c, 200, &format!("{{\"object\":\"list\",\"data\":[{}]}}", self.model_json())),
            Route::Model if !self.running() => return answer(&mut c, 200, &self.model_json()),
            Route::Health if !self.running() => {
                let phase = self.lock().phase.name();
                return answer(&mut c, 200, &format!("{{\"status\":\"ok\",\"loaded\":false,\"gate\":\"{phase}\"}}"));
            }
            Route::Work => match self.ensure() {
                Ok(a) => {
                    // held through a start, the client may have hung up meanwhile; with its whole body read already,
                    // an end of stream now can only mean that: don't hand Basalt a prompt nobody waits for
                    if self.cfg.watch_client && have >= len && client_gone(&c) {
                        return;
                    }
                    _active = Some(a)
                }
                Err(e) => return answer(&mut c, 503, &error_json(&e)),
            },
            _ if !self.running() => return answer(&mut c, 503, &error_json("Basalt isn't running; the gate starts it on a chat request")),
            _ => {}
        }
        if expect {
            let _ = c.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        }
        if let Err(e) = self.proxy(&mut c, &mut buf, end + 4, filled, &up_head, len) {
            respond(&mut c, 502, &error_json(&e));
            if self.cfg.drain {
                // the client may still be sending its body: read it off, so the close doesn't reset the 502 away
                drain(&mut c, &mut buf, Duration::from_secs(2));
            }
        }
        let _ = c.shutdown(Shutdown::Write);
    }

    /// Sends the request on to Basalt and its answer back, byte for byte apart from the hop-by-hop headers. `buf`
    /// holds `filled` bytes, the body beginning at `body_at`. Err only while nothing was sent to the client yet.
    fn proxy(&self, c: &mut TcpStream, buf: &mut [u8], body_at: usize, filled: usize, up_head: &str, len: usize) -> Result<(), String> {
        let addr = SocketAddr::from(([127, 0, 0, 1], self.cfg.inner));
        let mut u = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|e| format!("can't reach Basalt on port {}: {e}", self.cfg.inner))?;
        let _ = u.set_nodelay(true);
        let _ = u.set_write_timeout(Some(Duration::from_secs(60)));
        let _ = u.set_read_timeout(Some(self.cfg.upstream_timeout));
        let sent = |e: std::io::Error| format!("couldn't send the request to Basalt: {e}");
        u.write_all(up_head.as_bytes()).map_err(sent)?;
        let first = (filled - body_at).min(len);
        u.write_all(&buf[body_at..body_at + first]).map_err(sent)?;
        let mut left = len - first;
        while left > 0 {
            let n = match c.read(&mut buf[..left.min(BUF)]) {
                Ok(0) | Err(_) => return Ok(()), // the client gone mid-body: drop both
                Ok(n) => n,
            };
            u.write_all(&buf[..n]).map_err(sent)?;
            left -= n;
        }
        // a long prompt's prefill can take minutes: a client that hangs up meanwhile (Bionic's stop button) closes
        // the upstream connection, so Basalt drops the request instead of filling a slot for nobody
        if self.cfg.watch_client && client_left(c, &u, self.cfg.upstream_timeout) {
            return Ok(());
        }
        // the answer's head, rewritten for one request per connection
        let mut got = 0;
        let end = loop {
            let n = u.read(&mut buf[got..]).map_err(|e| format!("Basalt didn't answer: {e}"))?;
            if n == 0 {
                return Err("Basalt closed the connection without an answer".into());
            }
            let from = got.saturating_sub(3);
            got += n;
            if let Some(p) = find(&buf[from..got], b"\r\n\r\n") {
                break from + p;
            }
            if got == BUF {
                return Err("Basalt's answer head is too large".into());
            }
        };
        let head = client_head(&String::from_utf8_lossy(&buf[..end]));
        if c.write_all(head.as_bytes()).and_then(|_| c.write_all(&buf[end + 4..got])).is_err() {
            return Ok(());
        }
        // the stream: every read goes out as it arrives (Nagle is off), no allocation per chunk
        loop {
            match u.read(buf) {
                Ok(0) | Err(_) => return Ok(()),
                Ok(n) => {
                    if c.write_all(&buf[..n]).is_err() {
                        return Ok(()); // Bionic stopped reading (the stop button): dropping `u` stops the generation
                    }
                }
            }
        }
    }
}

/// A taken connection slot, given back when dropped (also when the handler panics).
struct Slot(&'static AtomicUsize);
impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Route {
    Models,
    Model,
    Health,
    Status,
    Start,
    Stop,
    Work,
    Pass,
}

fn route(method: &str, path: &str) -> Route {
    match (method, path) {
        ("GET", "/v1/models") => Route::Models,
        ("GET", p) if p.starts_with("/v1/models/") => Route::Model,
        ("GET", "/health" | "/api/health") => Route::Health,
        ("GET", "/gate/status") => Route::Status,
        ("POST", "/gate/start") => Route::Start,
        ("POST", "/gate/stop") => Route::Stop,
        ("POST", p) if WORK.contains(&p) => Route::Work,
        _ => Route::Pass,
    }
}

struct Head<'a> {
    method: &'a str,
    path: &'a str,
    /// None: a Content-Length that isn't a number
    len: Option<usize>,
    chunked: bool,
    expect: bool,
    host: Option<&'a str>,
    origin: Option<&'a str>,
    /// Content-Type is application/json
    json: bool,
}

fn parse_head(head: &str) -> Head<'_> {
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let method = first.next().unwrap_or("");
    let target = first.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or("/");
    let mut h = Head { method, path, len: Some(0), chunked: false, expect: false, host: None, origin: None, json: false };
    for l in lines {
        let Some((k, v)) = l.split_once(':') else { continue };
        let (k, v) = (k.trim(), v.trim());
        if k.eq_ignore_ascii_case("content-length") {
            h.len = v.parse().ok();
        } else if k.eq_ignore_ascii_case("transfer-encoding") {
            h.chunked = !v.eq_ignore_ascii_case("identity");
        } else if k.eq_ignore_ascii_case("expect") {
            h.expect = v.eq_ignore_ascii_case("100-continue");
        } else if k.eq_ignore_ascii_case("host") {
            h.host = Some(v);
        } else if k.eq_ignore_ascii_case("origin") {
            h.origin = Some(v);
        } else if k.eq_ignore_ascii_case("content-type") {
            h.json = v.split(';').next().is_some_and(|t| t.trim().eq_ignore_ascii_case("application/json"));
        }
    }
    h
}

fn local_host(hostport: &str) -> bool {
    let host = if hostport.starts_with('[') { hostport.split(']').next().map(|h| &h[1..]).unwrap_or("") } else { hostport.split(':').next().unwrap_or("") };
    matches!(host.to_ascii_lowercase().as_str(), "127.0.0.1" | "localhost" | "::1")
}

/// A request a web page could send (a foreign Origin, or a Host a rebound DNS name gives) must not load a 48 GB model.
/// Bionic's main process sends Host 127.0.0.1:<port> and no web Origin.
fn local_ok(host: Option<&str>, origin: Option<&str>) -> bool {
    let host_ok = host.is_none_or(local_host);
    let origin_ok = match origin {
        None => true,
        Some(o) => match o.strip_prefix("http://").or_else(|| o.strip_prefix("https://")) {
            Some(rest) => local_host(rest.split('/').next().unwrap_or("")),
            None => true, // "null", file://, app schemes: a local app, not a web page
        },
    };
    host_ok && origin_ok
}

fn is_hop(line: &str) -> bool {
    let name = line.split(':').next().unwrap_or("").trim();
    HOP.iter().any(|h| name.eq_ignore_ascii_case(h))
}

/// The request head for Basalt: the request line and headers as sent, the hop-by-hop ones replaced.
fn upstream_head(head: &str, inner: u16) -> String {
    let mut out = String::with_capacity(head.len() + 64);
    let mut lines = head.split("\r\n");
    out.push_str(lines.next().unwrap_or(""));
    out.push_str("\r\n");
    for l in lines.filter(|l| !l.is_empty() && !is_hop(l)) {
        out.push_str(l);
        out.push_str("\r\n");
    }
    out.push_str(&format!("Host: 127.0.0.1:{inner}\r\nConnection: close\r\n\r\n"));
    out
}

/// Basalt's answer head for the client, with `Connection: close` (the gate serves one request per connection).
fn client_head(head: &str) -> String {
    let mut out = String::with_capacity(head.len() + 24);
    for l in head.split("\r\n").filter(|l| !l.is_empty()) {
        if out.is_empty() || !is_hop(l) {
            out.push_str(l);
            out.push_str("\r\n");
        }
    }
    out.push_str("Connection: close\r\n\r\n");
    out
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

/// Reads until the end of the head; (index of the blank line's "\r\n\r\n", bytes in `buf`).
fn read_head(c: &mut TcpStream, buf: &mut [u8]) -> Option<(usize, usize)> {
    let mut filled = 0;
    loop {
        if filled == buf.len() {
            return None;
        }
        let n = c.read(&mut buf[filled..]).ok().filter(|&n| n > 0)?;
        let from = filled.saturating_sub(3);
        filled += n;
        if let Some(p) = find(&buf[from..filled], b"\r\n\r\n") {
            return Some((from + p, filled));
        }
    }
}

/// Reads and drops the rest of a body (`have` of `len` bytes already read), up to 64 MiB; past that the
/// connection is simply closed.
fn discard(c: &mut TcpStream, buf: &mut [u8], have: usize, len: usize) {
    let mut left = len.saturating_sub(have);
    if left > 64 << 20 {
        return;
    }
    while left > 0 {
        let want = left.min(buf.len());
        match c.read(&mut buf[..want]) {
            Ok(0) | Err(_) => return,
            Ok(n) => left -= n.min(left),
        }
    }
}

/// After an answer sent with the client possibly still sending (`respond` shut the write side): reads what it still
/// sends, for at most `limit` and 64 MiB, until it closes. Windows resets a socket closed with unread bytes, and a
/// reset can throw away the answer before the client reads it.
fn drain(c: &mut TcpStream, buf: &mut [u8], limit: Duration) {
    let t0 = Instant::now();
    let mut total = 0usize;
    loop {
        let left = limit.saturating_sub(t0.elapsed());
        if left.is_zero() || total > 64 << 20 || c.set_read_timeout(Some(left)).is_err() {
            return;
        }
        match c.read(buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => total += n,
        }
    }
}

/// Whether the client closed its side (or reset), without waiting and without taking a byte.
fn client_gone(c: &TcpStream) -> bool {
    if c.set_nonblocking(true).is_err() {
        return false;
    }
    let mut b = [0u8; 1];
    let gone = match c.peek(&mut b) {
        Ok(0) => true,
        Ok(_) => false,
        Err(e) => e.kind() != std::io::ErrorKind::WouldBlock,
    };
    let _ = c.set_nonblocking(false);
    gone
}

/// Waits (up to `limit`) until Basalt `u` has something to read; true if the client `c` hung up first. One WSAPoll
/// on both sockets: no thread, no polling delay on the first byte. Bytes the client sends meanwhile (none are
/// expected) stop the watch; a failed poll falls back to the plain blocking read.
fn client_left(c: &TcpStream, u: &TcpStream, limit: Duration) -> bool {
    let t0 = Instant::now();
    let mut watch = true;
    loop {
        let left = limit.saturating_sub(t0.elapsed());
        if left.is_zero() {
            return false;
        }
        let mut fds = [
            PollFd { fd: u.as_raw_socket() as usize, events: POLLRDNORM, revents: 0 },
            PollFd { fd: c.as_raw_socket() as usize, events: POLLRDNORM, revents: 0 },
        ];
        // SAFETY: `fds` is a valid array of at least the length passed; both sockets live for the call.
        let r = unsafe { WSAPoll(fds.as_mut_ptr(), if watch { 2 } else { 1 }, left.as_millis().min(i32::MAX as u128) as i32) };
        if r < 0 || fds[0].revents != 0 {
            return false;
        }
        if watch && fds[1].revents != 0 {
            let mut b = [0u8; 1];
            match c.peek(&mut b) {
                Ok(0) => return true,
                Ok(_) => watch = false,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => return true,
            }
        }
    }
}

/// Binds 127.0.0.1:`port`; a busy port is tried again every `retry` (logged once), or None at once without one.
fn bind_listener(port: u16, log_path: &Path, retry: Option<Duration>) -> Option<TcpListener> {
    let mut logged = false;
    loop {
        match TcpListener::bind(("127.0.0.1", port)) {
            Ok(l) => {
                if logged {
                    log_to(log_path, &format!("port {port} is free now"));
                }
                return Some(l);
            }
            Err(e) => {
                let Some(every) = retry else {
                    log_to(log_path, &format!("port {port} is taken ({e}): another gate, or a Basalt started by hand; exiting"));
                    return None;
                };
                if !logged {
                    logged = true;
                    log_to(log_path, &format!("port {port} is taken ({e}): another gate, or a Basalt started by hand; trying again every {} s", every.as_secs().max(1)));
                }
                std::thread::sleep(every);
            }
        }
    }
}

fn error_json(msg: &str) -> String {
    format!("{{\"error\":{{\"message\":{},\"type\":\"basalt_gate\"}}}}", json::quote(msg))
}

fn respond(c: &mut TcpStream, code: u16, body: &str) {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        415 => "Unsupported Media Type",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = c.write_all(head.as_bytes()).and_then(|_| c.write_all(body.as_bytes()));
    let _ = c.shutdown(Shutdown::Write);
}

/// `kit --basalt`: the gate on 127.0.0.1:8080, until the process ends.
pub fn serve() {
    let cfg = Cfg::from_env();
    let _ = LOG.set(cfg.log_path.clone());
    let Some(listener) = bind_listener(cfg.port, &cfg.log_path, cfg.bind_retry) else { return };
    let gate: &'static Gate = Box::leak(Box::new(Gate::new(cfg)));
    // the port is ours, so a switch file naming it is a crashed gate's
    gate.remove_switch();
    gate.log(&format!(
        "Basalt gate on http://127.0.0.1:{} (Basalt on :{} when needed; idle stop {})",
        gate.cfg.port,
        gate.cfg.inner,
        gate.cfg.idle.map_or("off".to_string(), |d| format!("{} min", d.as_secs() / 60))
    ));
    // every second the hard yield (cheap), every `cfg.tick` the whole pass. A panic is logged and the loop goes on:
    // without it the idle stop and the hard yield would end silently.
    std::thread::spawn(move || {
        let every = gate.cfg.tick.as_secs().max(1);
        let mut n = 0u64;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            n += 1;
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if n % every == 0 {
                    gate.tick();
                } else {
                    gate.hard_yield();
                }
            }));
            if let Err(p) = r {
                let msg = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_default();
                gate.log(&format!("!!! the tick thread panicked ({msg}); it goes on"));
            }
        }
    });
    gate.accept(listener);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_steps() {
        let (m, s) = (Duration::from_secs(60), Duration::from_secs(1));
        assert_eq!(idle_step(Phase::Running, true, 0, 2 * m, Some(m), false, false, false), Some("idle"));
        assert_eq!(idle_step(Phase::Running, true, 1, 2 * m, Some(m), false, false, false), None, "a stream in flight keeps it");
        assert_eq!(idle_step(Phase::Running, true, 0, s, Some(m), false, false, false), None);
        assert_eq!(idle_step(Phase::Running, true, 0, 99 * m, None, false, false, false), None, "idle stop off");
        assert_eq!(idle_step(Phase::Running, false, 3, s, Some(m), false, false, false), Some("Basalt exited"));
        assert_eq!(idle_step(Phase::Stopped, false, 0, s, Some(m), true, false, false), Some("loading Bionic's model back"));
        assert_eq!(idle_step(Phase::Stopped, false, 0, s, Some(m), false, false, false), None);
        assert_eq!(idle_step(Phase::Starting, false, 0, 99 * m, Some(m), true, false, false), None);
        // the user loaded a model in Bionic: Basalt yields once nothing runs on it
        assert_eq!(idle_step(Phase::Running, true, 0, s, None, false, true, false), Some(YIELD));
        assert_eq!(idle_step(Phase::Running, true, 2, s, None, false, true, false), None, "not mid-generation");
        assert_eq!(idle_step(Phase::Stopped, false, 0, s, None, false, true, false), None);
        // KIT_BASALT_YIELD_HARD: mid-generation too (2026-12-19: Basalt waited 2 min for active == 0 and the PC hung)
        assert_eq!(idle_step(Phase::Running, true, 2, s, None, false, true, true), Some(YIELD));
        assert_eq!(idle_step(Phase::Running, true, 2, s, None, false, false, true), None, "no model loaded: nothing to yield to");
    }

    #[test]
    fn a_new_llama_server_is_told_apart_from_the_one_the_unload_left() {
        assert_eq!(new_pid(&[], &[]), None);
        assert_eq!(new_pid(&[40], &[40]), None, "the process the unload left exiting");
        assert_eq!(new_pid(&[40], &[40, 46756]), Some(46756));
        assert_eq!(new_pid(&[], &[46756]), Some(46756), "none at the spawn: any one is new");
        assert_eq!(new_pid(&[40, 41], &[41]), None);
    }

    #[test]
    fn room_check_refuses_with_the_numbers() {
        assert_eq!(room_check(Some(46_230), Some(15_177), 40_000, 14_000), Ok(()));
        let e = room_check(Some(30_000), Some(15_177), 40_000, 14_000).unwrap_err();
        assert!(e.contains("30000 MiB of RAM free, it needs 40000") && !e.contains("VRAM"), "{e}");
        let e = room_check(Some(46_000), Some(1_200), 40_000, 14_000).unwrap_err();
        assert!(e.contains("1200 MiB of VRAM free, it needs 14000") && !e.contains("of RAM"), "{e}");
        let e = room_check(Some(1), Some(1), 40_000, 14_000).unwrap_err();
        assert!(e.contains("RAM") && e.contains("VRAM"), "both named: {e}");
        assert_eq!(room_check(None, None, 40_000, 14_000), Ok(()), "not measurable: skipped (logged by the caller)");
        assert_eq!(room_check(Some(1), Some(1), 0, 0), Ok(()), "floors of 0 turn the checks off");
    }

    #[test]
    fn the_safety_preset_parses_with_comments_and_two_flags_on_a_line() {
        // basalt\preset-flags.txt as written 2026-12-19
        let preset = "# Flags kit's Basalt gate adds or replaces at start\n#  --ram-reserve-mib 12288  : leave 12 GB\n#  --vram-reserve-mib 1536  : leave 1.5 GB\n--ram-reserve-mib 12288 --vram-reserve-mib 1536\n";
        let f = Flags { kv: "nvfp4", ple_io: "ram", spec: None, preset: Some(preset), extra: None };
        let a = basalt_args(Path::new("m"), 8081, 262_144, 20, &f);
        assert_eq!((arg_value(&a, "--ram-reserve-mib"), arg_value(&a, "--vram-reserve-mib")), ("12288", "1536"));
        assert_eq!(a.iter().filter(|x| x.starts_with("--ram-reserve") || x.starts_with("--vram-reserve")).count(), 2, "comment lines add nothing: {a:?}");
    }

    #[test]
    fn basalt_args_and_spec() {
        let f = |spec, preset, extra| Flags { kv: "nvfp4", ple_io: "ram", spec, preset, extra };
        let a = basalt_args(Path::new("m.basalt"), 8081, 1024, 20, &f(None, None, None));
        assert!(!a.iter().any(|x| x == "--spec"), "no --spec by default: Basalt's own drafter");
        assert_eq!(&a[..6], ["serve", "m.basalt", "--host", "127.0.0.1", "--port", "8081"]);
        assert_eq!((arg_value(&a, "--max-running"), arg_value(&a, "--max-context")), ("20", "1024"));
        assert_eq!((arg_value(&a, "--kv"), arg_value(&a, "--ple-io")), ("nvfp4", "ram"), "KV and PLE I/O defaults");
        assert!(!basalt_args(Path::new("m"), 1, 1, 1, &f(Some("  "), None, None)).iter().any(|x| x == "--spec"), "empty = default drafter");
        let a = basalt_args(Path::new("m"), 1, 1, 1, &f(Some("0"), None, Some("--foo 1")));
        assert_eq!(&a[a.len() - 4..], ["--spec", "0", "--foo", "1"]);
        // KIT_BASALT_KV / KIT_BASALT_PLEIO
        let a = basalt_args(Path::new("m"), 1, 1, 1, &Flags { kv: "int8", ple_io: "vram", spec: None, preset: None, extra: None });
        assert_eq!((arg_value(&a, "--kv"), arg_value(&a, "--ple-io")), ("int8", "vram"));
    }

    #[test]
    fn preset_and_extra_flags_replace_built_ins_instead_of_duplicating() {
        let count = |a: &[String], n: &str| a.iter().filter(|x| flag_name(x) == Some(n)).count();
        let f = |preset, extra| Flags { kv: "nvfp4", ple_io: "ram", spec: Some("2"), preset, extra };
        // preset-flags.txt: comments, several lines, both flag forms, a new flag with no value, a multi-value flag
        let preset = "# tuned tonight\n--kv int8 --max-running 16\n--top-k=40   # sampler\n--cuda-graphs\n--gpus 0 1\n";
        let a = basalt_args(Path::new("m"), 8081, 262_144, 20, &f(Some(preset), None));
        assert_eq!((arg_value(&a, "--kv"), arg_value(&a, "--max-running"), arg_value(&a, "--top-k")), ("int8", "16", "40"));
        for n in ["--kv", "--max-running", "--top-k", "--spec", "--max-context"] {
            assert_eq!(count(&a, n), 1, "{n} once: {a:?}");
        }
        // replaced where it stood; new flags at the end in their order, with all their values
        let at = |n: &str| a.iter().position(|x| flag_name(x) == Some(n)).unwrap();
        assert!(at("--kv") < at("--temperature") && at("--max-running") < at("--kv"));
        assert_eq!(&a[a.len() - 4..], ["--cuda-graphs", "--gpus", "0", "1"]);
        // KIT_BASALT_ARGS after the preset: its flag wins over both the preset's and the built-in, still once
        let a = basalt_args(Path::new("m"), 8081, 262_144, 20, &f(Some(preset), Some("--kv fp8 --spec 0 --max-running=12 --new x")));
        assert_eq!((arg_value(&a, "--kv"), arg_value(&a, "--spec"), arg_value(&a, "--max-running")), ("fp8", "0", "12"));
        assert_eq!((count(&a, "--kv"), count(&a, "--spec"), count(&a, "--max-running"), count(&a, "--new")), (1, 1, 1, 1));
        // the gate's own address can't be moved (it proxies there)
        let a = basalt_args(Path::new("m"), 8081, 1, 1, &f(Some("--port 9999 --host 0.0.0.0"), Some("--port=1")));
        assert_eq!(&a[2..6], ["--host", "127.0.0.1", "--port", "8081"]);
        assert_eq!((count(&a, "--port"), count(&a, "--host")), (1, 1));
        // nothing given: the built-in line
        assert_eq!(basalt_args(Path::new("m"), 1, 1, 1, &f(Some(""), Some("  "))), basalt_args(Path::new("m"), 1, 1, 1, &f(None, None)));
        // arg_value reads the last value, either form; a flag with no value reads ""
        let v: Vec<String> = ["--a", "1", "--b=2", "--c", "--a", "3"].iter().map(|s| s.to_string()).collect();
        assert_eq!((arg_value(&v, "--a"), arg_value(&v, "--b"), arg_value(&v, "--c"), arg_value(&v, "--z")), ("3", "2", "", ""));
    }

    #[test]
    fn a_busy_port_is_tried_again_until_free() {
        let blocker = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = blocker.local_addr().unwrap().port();
        let dir = std::env::temp_dir().join(format!("kit-gate-test-bind-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let log = dir.join("gate.log");
        let _ = std::fs::remove_file(&log);
        assert!(bind_listener(port, &log, None).is_none(), "no retry: give up at once (the old way)");
        let l2 = log.clone();
        let t = std::thread::spawn(move || bind_listener(port, &l2, Some(Duration::from_millis(100))).is_some());
        std::thread::sleep(Duration::from_millis(450));
        drop(blocker);
        assert!(t.join().unwrap());
        let text = std::fs::read_to_string(&log).unwrap();
        assert_eq!(text.matches("trying again").count(), 1, "logged once: {text}");
        assert!(text.contains("is free now"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn routes() {
        assert_eq!(route("GET", "/v1/models"), Route::Models);
        assert_eq!(route("GET", "/v1/models/x.basalt"), Route::Model);
        assert_eq!(route("POST", "/v1/chat/completions"), Route::Work);
        assert_eq!(route("POST", "/v1/messages/count_tokens"), Route::Work);
        assert_eq!(route("GET", "/props"), Route::Pass);
        assert_eq!(route("GET", "/v1/chat/completions"), Route::Pass);
        assert_eq!(route("POST", "/v1/load"), Route::Pass);
    }

    #[test]
    fn origins() {
        assert!(local_ok(Some("127.0.0.1:8080"), None));
        assert!(local_ok(Some("localhost:8080"), Some("http://localhost:3000")));
        assert!(local_ok(Some("[::1]:8080"), Some("null")));
        assert!(local_ok(None, Some("file://")));
        assert!(!local_ok(Some("127.0.0.1:8080"), Some("https://evil.example")));
        assert!(!local_ok(Some("rebound.example:8080"), None));
    }

    #[test]
    fn heads() {
        let h = "POST /v1/chat/completions?x=1 HTTP/1.1\r\nHost: 127.0.0.1:8080\r\nconnection: keep-alive\r\nContent-Type: application/json\r\nContent-Length: 12\r\nExpect: 100-continue";
        let p = parse_head(h);
        assert_eq!((p.method, p.path, p.len, p.chunked, p.expect, p.json), ("POST", "/v1/chat/completions", Some(12), false, true, true));
        assert!(parse_head("POST / HTTP/1.1\r\ncontent-type: Application/JSON; charset=utf-8").json);
        assert!(!parse_head("POST / HTTP/1.1\r\nContent-Type: text/plain").json);
        assert_eq!(
            upstream_head(h, 8081),
            "POST /v1/chat/completions?x=1 HTTP/1.1\r\nContent-Type: application/json\r\nContent-Length: 12\r\nHost: 127.0.0.1:8081\r\nConnection: close\r\n\r\n"
        );
        assert_eq!(
            client_head("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: keep-alive\r\nKeep-Alive: timeout=5"),
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n"
        );
        assert_eq!(parse_head("POST / HTTP/1.1\r\nContent-Length: x").len, None);
        assert!(parse_head("POST / HTTP/1.1\r\nTransfer-Encoding: chunked").chunked);
        assert!(loaded_true("{\"status\":\"ok\",\"loaded\":true}"));
        assert!(!loaded_true("{\"loaded\":false}") && !loaded_true("nope"));
    }

    // ---------- a fake Basalt: this test binary, run again with the ignored test below ----------

    /// Serves as a fake Basalt when FAKE_BASALT_PORT is set (the gate tests start it as Basalt's exe); otherwise does
    /// nothing. FAKE_BASALT_EXIT=n exits at once with code n; FAKE_BASALT_LOAD_MS = how long /health says not loaded.
    #[test]
    #[ignore]
    fn fake_basalt() {
        let Some(port) = std::env::var("FAKE_BASALT_PORT").ok().and_then(|p| p.parse::<u16>().ok()) else { return };
        if let Some(code) = std::env::var("FAKE_BASALT_EXIT").ok().and_then(|c| c.parse().ok()) {
            std::process::exit(code);
        }
        let load = Duration::from_millis(std::env::var("FAKE_BASALT_LOAD_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0));
        // how long a chat request "prefills" before its answer head
        let head_ms = Duration::from_millis(std::env::var("FAKE_BASALT_HEAD_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0));
        let t0 = Instant::now();
        let l = TcpListener::bind(("127.0.0.1", port)).expect("fake bind");
        for c in l.incoming().flatten() {
            std::thread::spawn(move || {
                let mut c = c;
                let mut buf = vec![0u8; 1 << 20];
                let Some((end, mut filled)) = read_head(&mut c, &mut buf) else { return };
                let head = String::from_utf8_lossy(&buf[..end]).into_owned();
                let h = parse_head(&head);
                let len = h.len.unwrap_or(0);
                if h.path == "/v1/drop" {
                    return; // closes with the body unread: the gate's send fails
                }
                if h.path == "/v1/chat/completions" {
                    println!("fake: chat request");
                }
                while filled - (end + 4) < len {
                    let n = c.read(&mut buf[filled..]).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    filled += n;
                }
                let host_ok = h.host == Some(format!("127.0.0.1:{port}").as_str());
                let reply = |c: &mut TcpStream, ctype: &str, body: &str| {
                    // keep-alive on purpose: the gate must turn it into close
                    let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}", body.len());
                };
                match (h.method, h.path) {
                    ("GET", "/health") => reply(&mut c, "application/json", &format!("{{\"status\":\"ok\",\"loaded\":{}}}", t0.elapsed() >= load)),
                    ("GET", "/props") => reply(&mut c, "application/json", "{\"total_slots\":16}"),
                    ("POST", "/pause") => reply(&mut c, "application/json", "{\"status\":\"paused\"}"),
                    ("POST", "/v1/chat/completions") => {
                        if !head_ms.is_zero() {
                            // a client gone meanwhile shows as the gate's end of stream
                            let _ = c.set_read_timeout(Some(head_ms));
                            let mut b = [0u8; 1];
                            if matches!(c.read(&mut b), Ok(0)) {
                                println!("fake: chat cancelled");
                                return;
                            }
                        }
                        let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: keep-alive\r\n\r\n");
                        for i in 0..3 {
                            let _ = write!(c, "data: {{\"i\":{i},\"len\":{len},\"host_ok\":{host_ok}}}\n\n");
                            let _ = c.flush();
                            std::thread::sleep(Duration::from_millis(20));
                        }
                        let _ = write!(c, "data: [DONE]\n\n");
                    }
                    _ => {
                        let _ = write!(c, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    }
                }
            });
        }
    }

    fn free_port() -> u16 {
        TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port()
    }

    /// A gate on a free port whose "Basalt" is the fake above; returns it and its port.
    fn test_gate(name: &str, env: &[(&str, &str)], idle: Option<Duration>) -> (&'static Gate, u16) {
        test_gate_with(name, env, idle, |_| {})
    }

    fn test_gate_with(name: &str, env: &[(&str, &str)], idle: Option<Duration>, tweak: impl FnOnce(&mut Cfg)) -> (&'static Gate, u16) {
        let dir = std::env::temp_dir().join(format!("kit-gate-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let inner = free_port();
        let l = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = l.local_addr().unwrap().port();
        let mut envs = vec![("FAKE_BASALT_PORT".to_string(), inner.to_string())];
        envs.extend(env.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        let cfg = Cfg {
            port,
            inner,
            idle,
            start_timeout: Duration::from_secs(20),
            tick: Duration::from_millis(100),
            upstream_timeout: Duration::from_secs(20),
            exe: std::env::current_exe().unwrap(),
            args: ["gate::tests::fake_basalt", "--exact", "--ignored", "--nocapture", "--test-threads=1"].iter().map(|s| s.to_string()).collect(),
            cwd: dir.clone(),
            env: envs,
            venv_check: false,
            model_id: "Fake-Model.basalt".into(),
            log_path: dir.join("gate.log"),
            out_path: dir.join("gate-basalt.log"),
            switch: Some(dir.join("kit-use-basalt.txt")),
            // never lms, Toolhelp checks or the screen state in tests
            unload: false,
            restore: false,
            gamecheck: false,
            imagescheck: false,
            graceful: true,
            origin_check: true,
            max_conns: 16,
            refuse_for: Duration::from_secs(60),
            hold: Some(Duration::from_secs(20)),
            quick_fail: true,
            preempt: true,
            keep_loaded: true,
            // never lms, the named GPU lock or the foreground window in tests either
            yield_llm: false,
            // nor this PC's real llama-server.exe, RAM or nvidia-smi
            yield_hard: false,
            min_free_ram_mib: 0,
            min_free_vram_mib: 0,
            fs_exempt: Vec::new(),
            watch_client: true,
            strict: true,
            drain: true,
            gpu_lock: false,
            bind_retry: None,
        };
        let mut cfg = cfg;
        tweak(&mut cfg);
        let gate: &'static Gate = Box::leak(Box::new(Gate::new(cfg)));
        std::thread::spawn(move || gate.accept(l));
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(gate.cfg.tick);
                gate.tick();
            }
        });
        (gate, port)
    }

    /// One raw HTTP exchange: the whole answer as text. A POST without a Content-Type in `extra` gets the JSON one.
    fn call(port: u16, method: &str, path: &str, extra: &str, body: &str) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let ct = if method == "POST" && !extra.to_ascii_lowercase().contains("content-type:") { "Content-Type: application/json\r\n" } else { "" };
        write!(s, "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: keep-alive\r\n{extra}{ct}Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
        let t0 = Instant::now();
        while !f() {
            assert!(t0.elapsed() < Duration::from_secs(20), "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn models_and_health_answer_without_starting_basalt() {
        // never spawned here: the command line only feeds /gate/status
        let (gate, port) = test_gate_with("models", &[], None, |c| c.args.extend(["--max-running", "20", "--max-context=262144", "--kv", "nvfp4"].map(String::from)));
        let r = call(port, "GET", "/gate/status", "", "");
        for want in [r#""phase":"stopped""#, r#""slots":20"#, r#""context":262144"#, r#""kv":"nvfp4""#, r#""model":"Fake-Model.basalt""#, r#""label":"Fake Model""#] {
            assert!(r.contains(want), "{want} in {r}");
        }
        let r = call(port, "GET", "/v1/models", "", "");
        assert!(r.starts_with("HTTP/1.1 200") && r.contains("\"id\":\"Fake-Model.basalt\""), "{r}");
        assert!(call(port, "GET", "/v1/models/Fake-Model.basalt", "", "").contains("\"object\":\"model\""));
        assert!(call(port, "GET", "/health", "", "").contains("\"loaded\":false"));
        let r = call(port, "GET", "/props", "", "");
        assert!(r.starts_with("HTTP/1.1 503"), "status polls never start Basalt: {r}");
        let r = call(port, "POST", "/v1/chat/completions", "Origin: https://evil.example\r\n", "{}");
        assert!(r.starts_with("HTTP/1.1 403"), "{r}");
        let g = gate.lock();
        assert_eq!((g.phase, g.starts), (Phase::Stopped, 0), "nothing started");
    }

    #[test]
    fn starts_on_a_prompt_streams_and_stops_when_idle() {
        let (gate, port) = test_gate("lifecycle", &[("FAKE_BASALT_LOAD_MS", "400")], Some(Duration::from_millis(1500)));
        let switch = gate.cfg.switch.clone().unwrap();
        // four prompts at once share one start; a body bigger than the gate's buffer goes through whole
        let big = format!("{{\"messages\":\"{}\"}}", "x".repeat(300_000));
        let workers: Vec<_> = (0..4)
            .map(|i| {
                let body = if i == 0 { big.clone() } else { "{}".to_string() };
                std::thread::spawn(move || (body.len(), call(port, "POST", "/v1/chat/completions", "Content-Type: application/json\r\n", &body)))
            })
            .collect();
        for w in workers {
            let (len, r) = w.join().unwrap();
            assert!(r.starts_with("HTTP/1.1 200"), "{r}");
            assert!(r.contains("Connection: close") && !r.to_ascii_lowercase().contains("keep-alive"), "hop headers rewritten: {r}");
            assert!(r.contains(&format!("\"len\":{len},")) && r.contains("\"host_ok\":true"), "body and Host forwarded: {}", &r[..r.len().min(400)]);
            assert!(r.ends_with("data: [DONE]\n\n"), "the stream comes through whole");
        }
        assert_eq!(gate.lock().starts, 1, "one start for all four");
        assert!(switch_names(&switch, port), "switch file names the gate's port while Basalt is up");
        // up: other routes go through to Basalt
        assert!(call(port, "GET", "/props", "", "").contains("total_slots"));
        assert!(call(port, "GET", "/health", "", "").contains("\"loaded\":true"));
        let pid = gate.lock().run.as_ref().map(|r| r.child.id()).unwrap();
        // idle: stopped, switch file gone, process gone
        wait_for("the idle stop", || gate.lock().phase == Phase::Stopped);
        assert!(!switch.exists());
        assert!(gate.lock().run.is_none());
        let log = std::fs::read_to_string(&gate.cfg.log_path).unwrap();
        assert!(log.contains("Basalt ready in") && log.contains("Basalt stopped (idle"), "{log}");
        assert!(call(port, "GET", "/props", "", "").starts_with("HTTP/1.1 503"));
        let _ = pid;
        // and a new prompt starts it again
        let r = call(port, "POST", "/v1/chat/completions", "", "{}");
        assert!(r.contains("data: [DONE]"), "{r}");
        assert_eq!(gate.lock().starts, 2);
        assert!(call(port, "POST", "/gate/stop", "", "").contains("\"phase\":\"stopped\""));
        assert!(!switch.exists());
    }

    #[test]
    fn a_refused_start_exit_78_is_not_retried_at_once() {
        let (gate, port) = test_gate("refused", &[("FAKE_BASALT_EXIT", "78")], None);
        let r = call(port, "POST", "/v1/chat/completions", "", "{}");
        assert!(r.starts_with("HTTP/1.1 503") && r.contains("exit 78"), "{r}");
        let r = call(port, "POST", "/v1/chat/completions", "", "{}");
        assert!(r.starts_with("HTTP/1.1 503") && r.contains("tries again in"), "{r}");
        let g = gate.lock();
        assert_eq!((g.phase, g.starts), (Phase::Stopped, 1), "the second prompt didn't spawn");
        assert!(!gate.cfg.switch.as_ref().unwrap().exists());
    }

    #[test]
    fn a_crashed_basalt_is_noticed_and_cleaned_up() {
        let (gate, port) = test_gate("crash", &[], None);
        assert!(call(port, "POST", "/gate/start", "", "").contains("\"phase\":\"running\""));
        let switch = gate.cfg.switch.clone().unwrap();
        assert!(switch.exists());
        // kill the fake behind the gate's back
        let pid = gate.lock().run.as_ref().map(|r| r.child.id()).unwrap();
        let _ = Command::new("taskkill").args(["/F", "/PID", &pid.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        wait_for("the crash cleanup", || gate.lock().phase == Phase::Stopped);
        assert!(!switch.exists());
    }

    #[test]
    fn strict_posts_need_json_and_an_origin() {
        let (gate, port) = test_gate("strict", &[], None);
        let r = call(port, "POST", "/v1/chat/completions", "Origin: null\r\n", "{}");
        assert!(r.starts_with("HTTP/1.1 403") && r.contains("Origin: null"), "{r}");
        let r = call(port, "POST", "/v1/chat/completions", "Content-Type: text/plain\r\n", "{}");
        assert!(r.starts_with("HTTP/1.1 415"), "{r}");
        let r = call(port, "POST", "/gate/start", "Content-Type: text/plain\r\n", "");
        assert!(r.starts_with("HTTP/1.1 415"), "{r}");
        assert!(call(port, "GET", "/v1/models", "Origin: null\r\n", "").starts_with("HTTP/1.1 200"), "reads stay open to local apps");
        assert_eq!(gate.lock().starts, 0, "nothing started");
    }

    #[test]
    fn a_held_request_gives_up_at_the_hold_limit_while_the_start_goes_on() {
        let (gate, port) = test_gate_with("hold", &[("FAKE_BASALT_LOAD_MS", "2500")], None, |c| c.hold = Some(Duration::from_millis(700)));
        let t0 = Instant::now();
        let r = call(port, "POST", "/v1/chat/completions", "", "{}");
        assert!(r.starts_with("HTTP/1.1 503") && r.contains("still loading"), "{r}");
        assert!(t0.elapsed() < Duration::from_secs(2), "answered at the limit, not after the load: {:?}", t0.elapsed());
        wait_for("the start to finish by itself", || gate.lock().phase == Phase::Running);
        assert!(call(port, "POST", "/v1/chat/completions", "", "{}").contains("data: [DONE]"));
        assert_eq!(gate.lock().starts, 1, "the retry used the start already made");
    }

    #[test]
    fn a_failed_start_answers_at_once_and_leaves_the_reload_to_the_idle_loop() {
        // the idle loop parked, so what the failure leaves behind can be looked at
        let (gate, port) = test_gate_with("quickfail", &[("FAKE_BASALT_EXIT", "1")], None, |c| c.tick = Duration::from_secs(3600));
        gate.lock().unloaded.push(images::fake_llm("bionic-model"));
        let r = call(port, "POST", "/v1/chat/completions", "", "{}");
        assert!(r.starts_with("HTTP/1.1 503") && r.contains("exited while loading"), "{r}");
        {
            let g = gate.lock();
            assert_eq!(g.phase, Phase::Stopped);
            assert_eq!(g.unloaded.len(), 1, "kept for the idle loop, not loaded back while the request waited");
        }
        gate.tick(); // restore is off in tests: the list is let go, as the old path did
        assert!(gate.lock().unloaded.is_empty());
    }

    #[test]
    fn a_hard_yield_drops_what_the_unload_took() {
        let (gate, _port) = test_gate_with("hardyield", &[], None, |c| c.tick = Duration::from_secs(3600));
        gate.lock().unloaded = vec![images::fake_llm("mistral"), images::fake_llm("other")];
        gate.drop_unloaded(HARD_YIELD);
        assert!(gate.lock().unloaded.is_empty(), "not left for the idle loop to load beside the new model");
        gate.drop_unloaded(HARD_YIELD); // nothing listed: no panic, nothing logged
    }

    #[test]
    fn the_hold_default_ends_before_bionic_aborts_at_240_s() {
        // env unset in tests (an override would be the user's own choice)
        if std::env::var_os("KIT_BASALT_HOLD_SECS").is_none() {
            assert_eq!(Cfg::from_env().hold, Some(Duration::from_secs(230)));
        }
    }

    #[test]
    fn a_prompt_during_a_stop_skips_loading_back() {
        // restore on, but a waiting prompt returns before any lms call (nothing here may reach lms)
        let (gate, _port) = test_gate_with("preempt", &[], None, |c| {
            c.tick = Duration::from_secs(3600);
            c.restore = true;
        });
        gate.lock().want_start = true;
        let back = gate.give_back(vec![images::fake_llm("a"), images::fake_llm("b")]);
        assert_eq!(back.len(), 2, "kept listed for later, not loaded back to be unloaded again");
        // the stop that saw the prompt keeps them listed, and clears the flag for the next stop
        gate.lock().unloaded = back;
        assert!(gate.stop("test", true, |_, _| true));
        let g = gate.lock();
        assert_eq!((g.phase, g.unloaded.len(), g.want_start), (Phase::Stopped, 2, false));
    }

    #[test]
    fn a_client_that_hangs_up_during_prefill_cancels_upstream() {
        let (gate, port) = test_gate("abandon", &[("FAKE_BASALT_HEAD_MS", "8000")], None);
        assert!(call(port, "POST", "/gate/start", "", "").contains("\"phase\":\"running\""));
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "POST /v1/chat/completions HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}").unwrap();
        wait_for("the request to reach Basalt", || std::fs::read_to_string(&gate.cfg.out_path).is_ok_and(|t| t.contains("fake: chat request")));
        assert_eq!(gate.lock().active, 1);
        drop(s);
        let t0 = Instant::now();
        wait_for("the gate to let go", || gate.lock().active == 0);
        assert!(t0.elapsed() < Duration::from_secs(3), "not after the 8 s prefill: {:?}", t0.elapsed());
        wait_for("Basalt to see the cancel", || std::fs::read_to_string(&gate.cfg.out_path).is_ok_and(|t| t.contains("fake: chat cancelled")));
    }

    #[test]
    fn a_client_gone_during_the_start_is_not_sent_on() {
        let (gate, port) = test_gate("gone", &[("FAKE_BASALT_LOAD_MS", "1500")], None);
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(s, "POST /v1/chat/completions HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{}}").unwrap();
        wait_for("the start", || gate.lock().phase == Phase::Starting);
        drop(s);
        wait_for("Basalt up", || gate.lock().phase == Phase::Running);
        wait_for("the request to end", || gate.lock().active == 0);
        std::thread::sleep(Duration::from_millis(300));
        let out = std::fs::read_to_string(&gate.cfg.out_path).unwrap_or_default();
        assert!(!out.contains("fake: chat request"), "a prompt nobody waits for wasn't sent: {out}");
    }

    /// Sends a request with a `body_len` body from another thread and returns the whole answer.
    fn send_big(port: u16, path: &str, body_len: usize) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let mut w = s.try_clone().unwrap();
        let path = path.to_string();
        let writer = std::thread::spawn(move || {
            let _ = write!(w, "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {body_len}\r\n\r\n");
            let chunk = vec![b'x'; 64 << 10];
            let mut left = body_len;
            while left > 0 {
                let n = left.min(chunk.len());
                if w.write_all(&chunk[..n]).is_err() {
                    return;
                }
                left -= n;
            }
        });
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        let _ = writer.join();
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn the_connection_limit_answer_reaches_the_client() {
        let (_gate, port) = test_gate_with("limit", &[], None, |c| c.max_conns = 1);
        let _hog = TcpStream::connect(("127.0.0.1", port)).unwrap(); // takes the one slot, sends nothing
        std::thread::sleep(Duration::from_millis(200));
        let r = send_big(port, "/v1/chat/completions", 300_000);
        assert!(r.starts_with("HTTP/1.1 503") && r.contains("connection limit"), "{r:?}");
    }

    #[test]
    fn a_502_after_a_partial_body_reaches_the_client() {
        let (_gate, port) = test_gate("drop", &[], None);
        assert!(call(port, "POST", "/gate/start", "", "").contains("\"phase\":\"running\""));
        let r = send_big(port, "/v1/drop", 4 << 20);
        assert!(r.starts_with("HTTP/1.1 502"), "{r:?}");
    }
}
