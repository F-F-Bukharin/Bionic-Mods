//! `kit --images`: the local server behind Bionic's Images page.
//!
//! - Serves the page from %USERPROFILE%\.lmstudio\image-gen\ui (plain files Qwen can mod).
//! - Keeps image sessions on disk in image-gen\sessions\<id>\ (session.json + media).
//! - Starts stable-diffusion.cpp's sd-server on demand (127.0.0.1:7861) and proxies its API, so
//!   the page never talks to it directly. It stops after 5 idle minutes, or 15 s after you
//!   leave the page.
//! - Gives the image model the GPU: unless "share" is on, an idle chat model is unloaded with
//!   lms and loaded back when images stop. lms runs only while llama-server or Bionic runs
//!   (lms with Bionic closed starts a headless Bionic). While a fullscreen game or a
//!   presentation has the screen, the chat model stays unloaded and the idle loop looks again.
//! - A job that finishes while the page is closed is saved by the server itself: the page
//!   registers the item to store right after the submit (POST /api/job), and the idle loop stores
//!   the result when it sees the job completed. A job is stored once, whoever saves it first (a
//!   job is known by its id and the sd-server run that issued it: sd-server may reuse ids after a restart).
//! - A job poll may carry `since=<preview key>` and `brief=1`: the answer then leaves out the
//!   preview frame the page already has, and the result (the page asks /api/save for that).
//! - Switches (environment): KIT_IMAGES_AUTOSAVE=0, KIT_IMAGES_OLD_AGE=1, KIT_IMAGES_GAMECHECK=0,
//!   KIT_IMAGES_TOOLHELP=0, KIT_IMAGES_ELIDE=0, KIT_IMAGES_ACCEPT=0, KIT_IMAGES_BASALTCHECK=0 each bring back the old code.
//!
//! Listens on 127.0.0.1:7860 only. Every data call needs the token in image-gen\token.js,
//! which local files (Bionic's window) can read and web pages can't.

use crate::json::{self, Json};
use std::ffi::c_void;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const UI_PORT: u16 = 7860;
const SD_PORT: u16 = 7861;
const IDLE: Duration = Duration::from_secs(5 * 60);
const LEAVE_GRACE: Duration = Duration::from_secs(15);
/// The old rule (KIT_IMAGES_OLD_AGE=1): a job still queued or generating keeps sd-server up
/// past the idle and leave stops, but only this long after it was submitted.
const MAX_JOB_AGE: Duration = Duration::from_secs(20 * 60);
/// The new rule: a job is given up on after this long with no progress change (a stuck job
/// must not hold the GPU for good), and never kept past JOB_CEILING in all. A 193-frame Wan
/// clip took 16.3 minutes, so a flat age cap is too tight; progress that moves is not stuck.
const JOB_QUIET: Duration = Duration::from_secs(10 * 60);
const JOB_CEILING: Duration = Duration::from_secs(90 * 60);
/// If nobody looked at a job's progress for this long (the page was polling it and left, or
/// kit slept), the quiet clock restarts: a stage that took long while the page watched must
/// not count against the job the moment the page is gone.
const OBS_GAP: Duration = Duration::from_secs(30);
/// Jobs remembered for those checks; the page runs one at a time.
const MAX_JOBS: usize = 8;
/// A job's saved item (the page's settings) can't be bigger than this.
const MAX_ITEM: usize = 256 << 10;
/// Connections served at once (one thread each); more are answered 503 and closed.
const MAX_CONNS: usize = 32;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAX_BODY: usize = 64 << 20;
/// Body limit for a request without the X-Kit-Token header.
const MAX_BODY_NO_TOKEN: usize = 64 << 10;

/// Run-time switches, read once from the environment. Each change since the 2026-12-12
/// snapshot has one; turning it off runs the old code.
struct Flags {
    /// KIT_IMAGES_AUTOSAVE=0: no autosave of a finished job when the page is gone, no dedupe by
    /// job id.
    autosave: bool,
    /// KIT_IMAGES_OLD_AGE=1: give up on a job 20 minutes after submit instead of by heartbeat.
    old_age: bool,
    /// KIT_IMAGES_GAMECHECK=0: load the chat model back even while a fullscreen game runs.
    gamecheck: bool,
    /// KIT_IMAGES_TOOLHELP=0: ask tasklist.exe whether a process runs.
    toolhelp: bool,
    /// KIT_IMAGES_ELIDE=0: send the page every job answer whole (preview and result included).
    elide: bool,
    /// KIT_IMAGES_ACCEPT=0: the old accept loop (no sleep on errors, no connection cap).
    accept: bool,
    /// KIT_IMAGES_BASALTCHECK=0: start sd-server (exclusive GPU) even while Basalt (basalt.exe) runs.
    basalt: bool,
    /// KIT_GPU_LOCK=0: no cross-process lock between this server and the Basalt gate around the GPU handoff (lms
    /// unload up to the spawn, and lms load back).
    gpulock: bool,
}

fn flags() -> &'static Flags {
    static F: OnceLock<Flags> = OnceLock::new();
    F.get_or_init(|| {
        let on = |name: &str| std::env::var(name).map_or(true, |v| v.trim() != "0");
        Flags {
            autosave: on("KIT_IMAGES_AUTOSAVE"),
            old_age: std::env::var("KIT_IMAGES_OLD_AGE").is_ok_and(|v| v.trim() == "1"),
            gamecheck: on("KIT_IMAGES_GAMECHECK"),
            toolhelp: on("KIT_IMAGES_TOOLHELP"),
            elide: on("KIT_IMAGES_ELIDE"),
            accept: on("KIT_IMAGES_ACCEPT"),
            basalt: on("KIT_IMAGES_BASALTCHECK"),
            gpulock: on("KIT_GPU_LOCK"),
        }
    })
}

#[link(name = "bcrypt")]
unsafe extern "system" {
    fn BCryptGenRandom(alg: *mut c_void, buf: *mut u8, len: u32, flags: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateJobObjectW(attr: *mut c_void, name: *const u16) -> isize;
    fn SetInformationJobObject(job: isize, class: i32, info: *const c_void, len: u32) -> i32;
    fn AssignProcessToJobObject(job: isize, process: *mut c_void) -> i32;
    fn CloseHandle(h: isize) -> i32;
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
    fn Process32FirstW(snap: isize, e: *mut ProcEntry) -> i32;
    fn Process32NextW(snap: isize, e: *mut ProcEntry) -> i32;
    fn CreateMutexW(attr: *mut c_void, initial_owner: i32, name: *const u16) -> isize;
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
    fn ReleaseMutex(h: isize) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn QueryFullProcessImageNameW(process: isize, flags: u32, name: *mut u16, len: *mut u32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetForegroundWindow() -> isize;
    fn GetWindowThreadProcessId(wnd: isize, pid: *mut u32) -> u32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    /// Fills in a QUERY_USER_NOTIFICATION_STATE; returns an HRESULT (0 = S_OK).
    fn SHQueryUserNotificationState(state: *mut i32) -> i32;
}

/// PROCESSENTRY32W.
#[repr(C)]
struct ProcEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    pri: i32,
    flags: u32,
    exe: [u16; 260],
}
const _: () = assert!(std::mem::size_of::<ProcEntry>() == 568);

#[repr(C)]
#[derive(Default)]
pub(crate) struct JobLimits {
    user_time_per_process: i64,
    user_time_per_job: i64,
    pub(crate) flags: u32,
    min_ws: usize,
    max_ws: usize,
    active_processes: u32,
    affinity: usize,
    priority_class: u32,
    scheduling_class: u32,
    io: [u64; 6],
    process_memory: usize,
    job_memory: usize,
    peak_process_memory: usize,
    peak_job_memory: usize,
}
const _: () = assert!(std::mem::size_of::<JobLimits>() == 144);
pub(crate) const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION: i32 = 9;
pub(crate) const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;

pub fn root() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join(r".lmstudio\image-gen")
}

fn random_hex(bytes: usize) -> String {
    let mut b = vec![0u8; bytes];
    // SAFETY: valid buffer of `bytes` bytes; flag 2 = BCRYPT_USE_SYSTEM_PREFERRED_RNG.
    let status = unsafe { BCryptGenRandom(std::ptr::null_mut(), b.as_mut_ptr(), bytes as u32, 2) };
    // a failed call leaves the buffer all zeros: never hand that out as a token or key
    assert!(status == 0, "BCryptGenRandom failed ({status:#x})");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn log(line: &str) {
    let t = crate::sys::local_time();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(root().join("images.log")) {
        let _ = writeln!(f, "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {line}", t.year, t.month, t.day, t.hour, t.minute, t.second);
    }
}

/// Writes through a temp file, so a reader never sees half a file. Each call gets its own temp
/// name (`<name>.<pid>-<n>.tmp`), so two writes never share one; a failed write removes its temp.
fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}-{}.tmp", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    let tmp = path.with_file_name(name);
    std::fs::write(&tmp, data).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("couldn't write {}: {e}", path.display())
    })
}

// ---------- processes and the chat model ----------

/// Whether a process named `exe` runs. Reads the process list in-process (a snapshot is about
/// a millisecond); only if that fails, or KIT_IMAGES_TOOLHELP=0, does it start tasklist.exe.
pub(crate) fn running(exe: &str) -> bool {
    if flags().toolhelp {
        if let Some(r) = running_toolhelp(exe) {
            return r;
        }
    }
    running_tasklist(exe)
}

fn running_tasklist(exe: &str) -> bool {
    let filter = format!("IMAGENAME eq {exe}");
    crate::sys::exec("tasklist", &["/FI", &filter, "/NH", "/FO", "CSV"], None, Duration::from_secs(10))
        .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains(&exe.to_ascii_lowercase()))
        .unwrap_or(false)
}

/// None if the process list can't be read.
fn running_toolhelp(exe: &str) -> Option<bool> {
    const TH32CS_SNAPPROCESS: u32 = 2;
    // SAFETY: plain Win32 calls; `e` is a zero-initialised PROCESSENTRY32W with its size set, and
    // the snapshot handle is closed on every path after it was made.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == -1 {
            return None; // INVALID_HANDLE_VALUE
        }
        let mut e: ProcEntry = std::mem::zeroed();
        e.size = std::mem::size_of::<ProcEntry>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        let first = ok;
        let mut found = false;
        while ok {
            if wide_name_is(&e.exe, exe) {
                found = true;
                break;
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
        first.then_some(found)
    }
}

/// The ids of every process named `exe`, into `out` (cleared first; the caller reuses it). One snapshot, about a
/// millisecond, no allocation once `out` has room. False if the process list can't be read.
pub(crate) fn pids_of(exe: &str, out: &mut Vec<u32>) -> bool {
    const TH32CS_SNAPPROCESS: u32 = 2;
    out.clear();
    // SAFETY: as in running_toolhelp: a zero-initialised PROCESSENTRY32W with its size set, the snapshot closed once.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == -1 {
            return false;
        }
        let mut e: ProcEntry = std::mem::zeroed();
        e.size = std::mem::size_of::<ProcEntry>() as u32;
        let mut ok = Process32FirstW(snap, &mut e) != 0;
        let first = ok;
        while ok {
            if wide_name_is(&e.exe, exe) {
                out.push(e.pid);
            }
            ok = Process32NextW(snap, &mut e) != 0;
        }
        CloseHandle(snap);
        first
    }
}

/// Whether the NUL-terminated UTF-16 `w` is `name`, ignoring ASCII case (what tasklist's
/// IMAGENAME filter does for the names this file asks about).
fn wide_name_is(w: &[u16], name: &str) -> bool {
    let n = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    let mut it = name.encode_utf16();
    let lower = |c: u16| if (b'A' as u16..=b'Z' as u16).contains(&c) { c + 32 } else { c };
    w[..n].iter().all(|&c| it.next().is_some_and(|d| lower(c) == lower(d))) && it.next().is_none()
}

fn lms(args: &[&str], secs: u64) -> Result<String, String> {
    let exe = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join(r".lmstudio\bin\lms.exe");
    let o = crate::sys::exec(&exe.to_string_lossy(), args, None, Duration::from_secs(secs))?;
    if o.timed_out || o.code != Some(0) {
        return Err(format!("lms {} failed: {}", args.first().unwrap_or(&""), String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// A loaded chat model, enough to load it back the same way.
#[derive(Clone)]
pub(crate) struct Llm {
    key: String,
    pub(crate) id: String,
    parallel: u64,
    idle: bool,
}

#[cfg(test)]
pub(crate) fn fake_llm(id: &str) -> Llm {
    Llm { key: id.into(), id: id.into(), parallel: 1, idle: true }
}

pub(crate) fn loaded_llms() -> Result<Vec<Llm>, String> {
    if !running("llama-server.exe") {
        return Ok(Vec::new());
    }
    let Json::Arr(items) = json::parse(lms(&["ps", "--json"], 30)?.trim())? else { return Err("lms ps: not a list".into()) };
    let s = |j: &Json, k: &str| j.get(k).and_then(Json::str).unwrap_or("").to_string();
    Ok(items
        .iter()
        .filter(|m| m.get("type").and_then(Json::str) == Some("llm"))
        .map(|m| Llm {
            key: s(m, "modelKey"),
            id: s(m, "identifier"),
            parallel: m.get("parallel").and_then(Json::num).unwrap_or(1.0) as u64,
            idle: m.get("status").and_then(Json::str) == Some("idle") && m.get("queued").and_then(Json::num).unwrap_or(0.0) == 0.0,
        })
        .filter(|m| !m.key.is_empty() && !m.id.is_empty())
        .collect())
}

/// Unloads every chat model so the image model gets the GPU. Refuses while one is answering.
/// Each unloaded model goes into `freed` at once, so a later failure can't lose the ones
/// already unloaded (they are still loaded back).
/// `log` is the caller's log (images.log here, gate.log for `kit --basalt`).
pub(crate) fn unload_llms(freed: &mut Vec<Llm>, log: fn(&str)) -> Result<(), String> {
    let models = loaded_llms()?;
    if models.iter().any(|m| !m.idle) {
        return Err("your chat model is answering right now; try again when it's done, or turn on Share GPU".into());
    }
    for m in models {
        lms(&["unload", &m.id], 60)?;
        log(&format!("unloaded {} to free the GPU", m.id));
        freed.push(m);
    }
    Ok(())
}

/// What `restore_llms` does, from what it sees.
#[derive(PartialEq, Debug)]
enum Restore {
    /// Load the models back now.
    Load,
    /// Bionic is closed: lms would start a headless Bionic, so don't (the models stay unloaded).
    BionicClosed,
    /// A fullscreen game or a presentation has the screen: loading a model into VRAM now would
    /// hitch or crash it. Keep the models listed and look again on the next idle-loop pass.
    Game,
}

/// `user_state` is Windows' QUERY_USER_NOTIFICATION_STATE: 2 = QUNS_BUSY (a fullscreen app or
/// Presentation Settings), 3 = QUNS_RUNNING_D3D_FULL_SCREEN, 4 = QUNS_PRESENTATION_MODE. None
/// (the query failed, or wasn't made) never defers: a broken query must not strand the model.
fn restore_step(bionic_open: bool, user_state: Option<i32>, gamecheck: bool) -> Restore {
    if !bionic_open {
        Restore::BionicClosed
    } else if gamecheck && matches!(user_state, Some(2..=4)) {
        Restore::Game
    } else {
        Restore::Load
    }
}

/// The fullscreen/presentation state of the user's session, or None if the query failed.
pub(crate) fn user_state() -> Option<i32> {
    let mut s = 0i32;
    // SAFETY: `s` is a valid out-pointer for the call.
    (unsafe { SHQueryUserNotificationState(&mut s) } == 0).then_some(s)
}

/// The file name of the process that owns the foreground window, lowercased ASCII, written into `buf`; None if
/// there is no foreground window or its process can't be asked.
fn foreground_exe(buf: &mut [u16; 260]) -> Option<&[u16]> {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    // SAFETY: plain Win32 calls; `buf` is a valid buffer of `len` UTF-16 units, and the process handle is closed on
    // every path after it was opened.
    unsafe {
        let wnd = GetForegroundWindow();
        if wnd == 0 {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(wnd, &mut pid);
        if pid == 0 {
            return None;
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return None;
        }
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(h);
        if !ok {
            return None;
        }
        let path = &buf[..len as usize];
        let start = path.iter().rposition(|&c| c == b'\\' as u16).map_or(0, |i| i + 1);
        Some(&buf[start..len as usize])
    }
}

/// The default foreground apps whose QUNS_BUSY (2) is not a game (KIT_BASALT_FS_EXEMPT replaces it, `..._EXTRA` adds
/// to it). Windows reports 2 for any maximized or fullscreen window of some desktop apps (Claude's, a terminal, an
/// editor), which made the gate refuse to start Basalt.
pub(crate) const FS_EXEMPT: &str = "bionic.exe,lm studio.exe,claude.exe,code.exe,explorer.exe,discord.exe,zen.exe,firefox.exe,chrome.exe,msedge.exe,brave.exe,opera.exe,vivaldi.exe,windowsterminal.exe,powershell.exe,pwsh.exe,conhost.exe";

/// Of the listed apps, the ones whose D3D fullscreen (3) is not a game either, as before: Bionic and the browsers (a
/// fullscreen video). Any other app in D3D fullscreen blocks, listed or not.
const D3D_EXEMPT: [&str; 8] = ["bionic.exe", "chrome.exe", "msedge.exe", "firefox.exe", "zen.exe", "brave.exe", "opera.exe", "vivaldi.exe"];

/// The exempt list from KIT_BASALT_FS_EXEMPT (`base`: None = FS_EXEMPT, "0" = none) and KIT_BASALT_FS_EXEMPT_EXTRA
/// (`extra`, comma-separated exe names), lowercase, without blanks or repeats.
pub(crate) fn fs_exempt_list(base: Option<&str>, extra: Option<&str>) -> Vec<String> {
    let base = match base.map(str::trim) {
        Some("0") => "",
        Some(b) if !b.is_empty() => b,
        _ => FS_EXEMPT,
    };
    let mut out: Vec<String> = Vec::new();
    for n in base.split(',').chain(extra.unwrap_or_default().split(',')).map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()) {
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

/// Whether a fullscreen state keeps a model out of VRAM, from what is seen: `state` is `user_state()`, `fg` the
/// foreground process's file name (any case). QUNS_BUSY (2) owned by a listed process doesn't count; D3D fullscreen
/// (3) doesn't count only for a listed Bionic or browser (D3D_EXEMPT); presentation mode (4) always does.
pub(crate) fn fullscreen_blocks(state: Option<i32>, fg: Option<&[u16]>, exempt: &[String]) -> bool {
    let listed = |only_d3d: bool| fg.is_some_and(|f| exempt.iter().any(|e| (!only_d3d || D3D_EXEMPT.contains(&e.as_str())) && wide_name_is_exact(f, e)));
    match state {
        Some(2) => !listed(false),
        Some(3) => !listed(true),
        Some(4) => true,
        _ => false,
    }
}

/// `wide_name_is` for a slice without a NUL.
fn wide_name_is_exact(w: &[u16], name: &str) -> bool {
    let mut it = name.encode_utf16();
    let lower = |c: u16| if (b'A' as u16..=b'Z' as u16).contains(&c) { c + 32 } else { c };
    w.iter().all(|&c| it.next().is_some_and(|d| lower(c) == lower(d))) && it.next().is_none()
}

/// A fullscreen game or presentation has the screen now (a listed foreground process excepted).
pub(crate) fn game_has_screen(exempt: &[String]) -> Option<i32> {
    let state = user_state();
    if !matches!(state, Some(2..=4)) {
        return None;
    }
    let mut buf = [0u16; 260];
    let fg = if exempt.is_empty() { None } else { foreground_exe(&mut buf) };
    fullscreen_blocks(state, fg, exempt).then(|| state.unwrap_or(0))
}

/// The name of the lock the Images server and the Basalt gate take around the GPU handoff.
pub(crate) const GPU_LOCK: &str = r"Local\kit-gpu-handoff";

/// A held named mutex, released (by the thread that took it: a Windows mutex belongs to its thread) when dropped.
pub(crate) struct GpuLock(isize, std::marker::PhantomData<*const ()>);

impl Drop for GpuLock {
    fn drop(&mut self) {
        // SAFETY: a mutex handle this guard owns and holds; released and closed once, here.
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

/// Takes the named mutex `name`, waiting up to `wait`. Ok(None): the lock couldn't be made (run without it, as
/// before). Err: another process held it all that time. A holder that died leaves it abandoned, which counts as taken.
pub(crate) fn gpu_lock(name: &str, wait: Duration) -> Result<Option<GpuLock>, ()> {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is NUL-terminated; the handle is closed on every path where it isn't handed to the guard.
    unsafe {
        let h = CreateMutexW(std::ptr::null_mut(), 0, wide.as_ptr());
        if h == 0 {
            return Ok(None);
        }
        match WaitForSingleObject(h, wait.as_millis().min(u32::MAX as u128 - 1) as u32) {
            0 | 0x80 => Ok(Some(GpuLock(h, std::marker::PhantomData))),
            0x102 => {
                CloseHandle(h);
                Err(())
            }
            _ => {
                CloseHandle(h);
                Ok(None)
            }
        }
    }
}

/// `restore_llms` under the GPU lock (KIT_GPU_LOCK=0: without it). Waits up to 3 minutes for the Basalt gate's
/// handoff; if it is still busy, the models stay listed for the idle loop's next pass.
fn restore_locked(list: Vec<Llm>) -> Vec<Llm> {
    if list.is_empty() || !flags().gpulock {
        return restore_llms(list, log, flags().gamecheck, &[], false, &|| false);
    }
    match gpu_lock(GPU_LOCK, Duration::from_secs(180)) {
        Ok(l) => {
            let later = restore_llms(list, log, flags().gamecheck, &[], false, &|| false);
            drop(l);
            later
        }
        Err(()) => {
            log("the Basalt gate holds the GPU handoff lock: loading the chat model back on the next pass");
            list
        }
    }
}

/// Set once the deferral for a game was logged, so the 5 s retry writes one line, not thousands.
static GAME_LOGGED: AtomicBool = AtomicBool::new(false);

/// What the restore does with one model it unloaded, from what `lms ps` shows now: `cur` is None when that id is
/// not loaded, else whether it is idle.
#[derive(PartialEq, Debug)]
enum Back {
    Load,
    /// Bionic loaded it again meanwhile (while the GPU was taken, so with a poor fit): unload, then load
    Reload,
    Skip,
}

static LLAMA_LOGGED: AtomicBool = AtomicBool::new(false);

/// Loading back is held off while a llama-server.exe runs, for the Basalt gate (`skip_loaded`) only.
fn load_blocked(skip_loaded: bool, llama_running: bool) -> bool {
    skip_loaded && llama_running
}

fn back_step(cur: Option<bool>, skip_loaded: bool) -> Back {
    match cur {
        None => Back::Load,
        Some(false) => Back::Skip, // answering: leave it alone
        Some(true) if skip_loaded => Back::Skip,
        Some(true) => Back::Reload,
    }
}

/// Loads back what `unload_llms` took. A model Bionic already loaded again meanwhile (while the
/// image model held the GPU, so with a poor fit) is reloaded if it's idle, unless `skip_loaded`
/// (the Basalt gate: the user loaded it and may be chatting with it). Never
/// --context-length: it turns llama.cpp's fit off (0 GPU layers); the saved config has it.
/// `gamecheck` defers while a fullscreen game has the screen (a foreground process in `exempt`
/// excepted); `cancel` is asked before each model (a prompt for Basalt is waiting).
/// Returns the models it left for later (a game has the screen, or cancelled): the caller keeps
/// them in `unloaded`, and the idle loop calls again.
pub(crate) fn restore_llms(list: Vec<Llm>, log: fn(&str), gamecheck: bool, exempt: &[String], skip_loaded: bool, cancel: &dyn Fn() -> bool) -> Vec<Llm> {
    if list.is_empty() {
        return list;
    }
    let bionic = running("Bionic.exe");
    let state = if bionic && gamecheck { game_has_screen(exempt) } else { None };
    match restore_step(bionic, state, gamecheck) {
        Restore::BionicClosed => {
            // lms with Bionic closed would start a headless Bionic
            log(&format!("Bionic is closed: not loading {} back", list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(", ")));
            return Vec::new();
        }
        Restore::Game => {
            if !GAME_LOGGED.swap(true, Ordering::Relaxed) {
                log(&format!(
                    "a fullscreen game or presentation is running (state {}): keeping {} unloaded until it ends",
                    state.unwrap_or(0),
                    list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(", ")
                ));
            }
            return list;
        }
        Restore::Load => GAME_LOGGED.store(false, Ordering::Relaxed),
    }
    // the Basalt gate: a llama-server.exe is running (the user's model, or one still exiting), so loading the old
    // models back could put two big ones in memory (69 GB in 61.7 GB RAM froze the PC). Keep them listed for the next pass.
    if load_blocked(skip_loaded, running("llama-server.exe")) {
        if !LLAMA_LOGGED.swap(true, Ordering::Relaxed) {
            log(&format!("llama-server.exe runs: keeping {} unloaded until it ends", list.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(", ")));
        }
        return list;
    }
    LLAMA_LOGGED.store(false, Ordering::Relaxed);
    let now = loaded_llms().unwrap_or_default();
    let mut it = list.into_iter();
    while let Some(m) = it.next() {
        if cancel() {
            let mut later = vec![m];
            later.extend(it);
            log(&format!("not loading {} back now: Basalt is wanted again", later.iter().map(|m| m.id.as_str()).collect::<Vec<_>>().join(", ")));
            return later;
        }
        match back_step(now.iter().find(|c| c.id == m.id).map(|c| c.idle), skip_loaded) {
            Back::Skip => {
                if skip_loaded {
                    log(&format!("{} is loaded already: leaving it as it is", m.id));
                }
                continue;
            }
            Back::Reload => {
                let _ = lms(&["unload", &m.id], 60);
            }
            Back::Load => {}
        }
        let par = m.parallel.max(1).to_string();
        match lms(&["load", &m.key, "-y", "--identifier", &m.id, "--parallel", &par], 300) {
            Ok(_) => log(&format!("loaded {} back", m.id)),
            Err(e) => log(&format!("couldn't load {} back: {e}", m.id)),
        }
    }
    Vec::new()
}

// ---------- sd-server ----------
//
// A small state machine: Stopped -> Starting -> Running -> Stopping -> Stopped. The SD lock is
// held only for the short transitions. The slow parts (lms unload, up to 60 s; lms load, up to
// 300 s; sd-server's start, up to 90 s) run without it, so /api/state, /api/leave and the proxy
// always answer at once. Only one transition (Starting or Stopping) runs at a time, so lms
// calls never overlap; everyone else who needs the outcome waits on SD_CV.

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

struct Sd {
    phase: Phase,
    child: Option<Child>,
    key: String,
    /// The GPU mode sd-server runs (or is starting) in.
    shared: bool,
    unloaded: Vec<Llm>,
    last: Instant,
    left: Option<Instant>,
    /// Jobs submitted through the proxy, oldest first: the idle and leave stops ask about them.
    jobs: Vec<JobRec>,
    /// Counts starts, so a caller that waited on one knows when it ended, and how. It begins at the
    /// clock (ms) when kit starts, so it differs across kit restarts too: a stored item records
    /// it next to its job id, because sd-server's job ids may begin again when it starts again.
    start_gen: u64,
    start_err: Option<String>,
    /// /api/stop came while starting: the start gives up at its next step.
    stop_req: bool,
}

/// A job's progress heartbeat: a fingerprint of its progress, and when it last changed.
#[derive(Clone, Copy)]
struct Beat {
    sig: u64,
    /// When `sig` last changed (or the clock restarted after a gap).
    moved: Instant,
    /// When someone last looked.
    seen: Instant,
}

impl Beat {
    fn new(now: Instant) -> Beat {
        Beat { sig: 0, moved: now, seen: now }
    }
    /// A look at the job's progress. The quiet clock restarts when the fingerprint changed, or
    /// when nobody had looked for more than OBS_GAP.
    fn note(&mut self, sig: u64, now: Instant) {
        if sig != self.sig || now.saturating_duration_since(self.seen) > OBS_GAP {
            self.sig = sig;
            self.moved = now;
        }
        self.seen = now;
    }
    /// A look that got no answer. Not "no progress": the server may be busy in a long blocking
    /// stage and not answer HTTP at all, so the quiet clock restarts and only the ceiling (or the
    /// old 20 minutes since the submit) bounds a job whose server stays silent. When it answers
    /// again, the 10 minutes begin from the last unanswered look.
    fn miss(&mut self, now: Instant) {
        self.seen = now;
        self.moved = now;
    }
    fn quiet(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.moved)
    }
}

/// A job the page submitted through the proxy.
#[derive(Clone)]
struct JobRec {
    id: String,
    /// The sd-server run (`Sd::start_gen`) that issued the id.
    run: u64,
    submitted: Instant,
    beat: Beat,
    /// Where to store the result if the page isn't there to: (session id, the item as JSON),
    /// sent by the page right after the submit.
    save: Option<(String, String)>,
    /// Failed attempts to store it.
    tries: u8,
}

impl JobRec {
    fn new(id: String, run: u64) -> JobRec {
        let now = Instant::now();
        JobRec { id, run, submitted: now, beat: Beat::new(now), save: None, tries: 0 }
    }
}

static SD: Mutex<Option<Sd>> = Mutex::new(None);
/// Signalled whenever the phase changes.
static SD_CV: Condvar = Condvar::new();

fn lock_sd() -> MutexGuard<'static, Option<Sd>> {
    SD.lock().unwrap_or_else(|p| p.into_inner())
}

fn sd_of(g: &mut Option<Sd>) -> &mut Sd {
    g.get_or_insert_with(|| Sd {
        phase: Phase::Stopped,
        child: None,
        key: String::new(),
        shared: false,
        unloaded: Vec::new(),
        last: Instant::now(),
        left: None,
        jobs: Vec::new(),
        start_gen: now_ms(),
        start_err: None,
        stop_req: false,
    })
}

fn wait_sd(g: MutexGuard<'static, Option<Sd>>) -> MutexGuard<'static, Option<Sd>> {
    SD_CV.wait(g).unwrap_or_else(|p| p.into_inner())
}

fn with_sd<T>(f: impl FnOnce(&mut Sd) -> T) -> T {
    let mut g = lock_sd();
    f(sd_of(&mut g))
}

fn alive(sd: &mut Sd) -> bool {
    match sd.child.as_mut().map(|c| c.try_wait()) {
        Some(Ok(None)) => true,
        Some(_) => {
            sd.child = None;
            false
        }
        None => false,
    }
}

fn sd_call(key: &str, method: &str, path: &str, body: Option<&str>, timeout: Duration) -> Result<(u16, String), String> {
    crate::http::request_with(SD_PORT, method, path, body, timeout, &format!("X-Api-Key: {key}\r\n"))
}

fn kill(mut c: Child, why: &str) {
    let _ = c.kill();
    let _ = c.wait();
    log(&format!("image server stopped ({why})"));
}

/// What `ensure` does next, from what it sees under the lock.
#[derive(PartialEq, Debug)]
enum StartStep {
    /// Running in the wanted mode.
    Ready,
    /// Another start or stop is under way: wait for it, then look again.
    Wait,
    /// Running in the other mode: stop first.
    Switch,
    /// Not running (or it exited): start it.
    Start,
}

fn start_step(phase: Phase, alive: bool, shared: bool, want: bool) -> StartStep {
    match phase {
        Phase::Starting | Phase::Stopping => StartStep::Wait,
        Phase::Running if alive && shared == want => StartStep::Ready,
        Phase::Running if alive => StartStep::Switch,
        Phase::Running | Phase::Stopped => StartStep::Start,
    }
}

/// What `stop_sd` does next.
#[derive(PartialEq, Debug)]
enum StopStep {
    Done,
    Wait,
    /// Starting: ask the start to give up, then wait for it.
    CancelStart,
    Stop,
}

fn stop_step(phase: Phase, has_unloaded: bool) -> StopStep {
    match phase {
        Phase::Starting => StopStep::CancelStart,
        Phase::Stopping => StopStep::Wait,
        Phase::Running => StopStep::Stop,
        // models left unloaded with no server (it crashed): load them back
        Phase::Stopped if has_unloaded => StopStep::Stop,
        Phase::Stopped => StopStep::Done,
    }
}

/// Stops sd-server and loads the chat model back, without holding the lock while it does.
/// `cond` is checked under the lock first, and again after any wait: the reason to stop may
/// have gone meanwhile. Returns whether it got to stop (or found nothing to stop).
fn stop_sd(why: &str, cond: impl Fn(&mut Sd) -> bool) -> bool {
    let mut g = lock_sd();
    loop {
        let sd = sd_of(&mut g);
        if !cond(sd) {
            return false;
        }
        match stop_step(sd.phase, !sd.unloaded.is_empty()) {
            StopStep::Done => return true,
            StopStep::Wait => g = wait_sd(g),
            StopStep::CancelStart => {
                sd.stop_req = true;
                g = wait_sd(g);
            }
            StopStep::Stop => {
                sd.phase = Phase::Stopping;
                let child = sd.child.take();
                let list = std::mem::take(&mut sd.unloaded);
                sd.jobs.clear();
                sd.left = None;
                drop(g);
                if let Some(c) = child {
                    kill(c, why);
                }
                // what a game kept from loading back stays listed, for the idle loop's next pass
                let later = restore_locked(list);
                let mut g = lock_sd();
                let sd = sd_of(&mut g);
                sd.unloaded.extend(later);
                sd.phase = Phase::Stopped;
                SD_CV.notify_all();
                return true;
            }
        }
    }
}

/// Makes sure sd-server runs in the wanted mode: exclusive (chat model unloaded, all of the
/// GPU) or shared (chat model stays; image weights live in RAM and visit the GPU per stage).
/// Calls that arrive while a start runs wait for that start and share its outcome.
fn ensure(shared: bool) -> Result<(), String> {
    let mut g = lock_sd();
    let mut waited_on: Option<u64> = None;
    loop {
        let sd = sd_of(&mut g);
        sd.last = Instant::now();
        sd.left = None;
        // the start this call waited on failed: share its error, don't try again
        if let Some(waited) = waited_on.take()
            && sd.start_gen == waited
            && sd.phase != Phase::Starting
            && let Some(e) = &sd.start_err
        {
            return Err(e.clone());
        }
        let up = alive(sd);
        match start_step(sd.phase, up, sd.shared, shared) {
            StartStep::Ready => return Ok(()),
            StartStep::Wait => {
                if sd.phase == Phase::Starting {
                    waited_on = Some(sd.start_gen);
                }
                g = wait_sd(g);
            }
            StartStep::Switch => {
                drop(g);
                stop_sd("switching GPU mode", |sd| sd.phase == Phase::Running && sd.shared != shared);
                g = lock_sd();
            }
            StartStep::Start => {
                sd.phase = Phase::Starting;
                sd.shared = shared;
                sd.child = None;
                sd.start_gen += 1;
                sd.start_err = None;
                sd.stop_req = false;
                sd.jobs.clear();
                drop(g);
                return start(shared);
            }
        }
    }
}

/// Ends the Starting phase if `start` unwinds, so no caller waits for good. Models it unloaded
/// stay in `unloaded`; the idle loop loads them back.
struct StartGuard(bool);
impl Drop for StartGuard {
    fn drop(&mut self) {
        if !self.0 {
            let mut g = lock_sd();
            let sd = sd_of(&mut g);
            sd.phase = Phase::Stopped;
            sd.start_err = Some("the image server failed to start".into());
            sd.stop_req = false;
            SD_CV.notify_all();
        }
    }
}

/// The Starting phase, run by the caller that began it, without the lock.
fn start(shared: bool) -> Result<(), String> {
    let mut guard = StartGuard(false);
    let launched = launch(shared);
    let mut g = lock_sd();
    let sd = sd_of(&mut g);
    let r = match launched {
        Ok((child, key)) if !sd.stop_req => {
            sd.child = Some(child);
            sd.key = key;
            sd.phase = Phase::Running;
            sd.last = Instant::now();
            Ok(())
        }
        Ok((child, _)) => {
            drop(g);
            kill(child, "stopped from the page");
            g = lock_sd();
            Err("stopped from the page".to_string())
        }
        Err(e) => Err(e),
    };
    let sd = sd_of(&mut g);
    if let Err(e) = &r {
        // give the chat model back while still Starting, so no other lms call overlaps
        let list = std::mem::take(&mut sd.unloaded);
        drop(g);
        let later = restore_locked(list);
        g = lock_sd();
        let sd = sd_of(&mut g);
        sd.unloaded.extend(later);
        sd.phase = Phase::Stopped;
        sd.start_err = Some(e.clone());
    }
    sd_of(&mut g).stop_req = false;
    guard.0 = true;
    SD_CV.notify_all();
    r
}

fn stop_requested() -> bool {
    with_sd(|sd| sd.stop_req)
}

/// The job object that ends sd-server when this server ends, however it ends. Made once.
fn job_object() -> isize {
    static JOB: OnceLock<isize> = OnceLock::new();
    *JOB.get_or_init(|| {
        // SAFETY: plain Win32 calls with a correctly sized, zero-initialised struct; the handle
        // is closed if it can't be set up.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null_mut(), std::ptr::null());
            if job == 0 {
                log("couldn't create a job object: sd-server may outlive this server");
                return 0;
            }
            let lim = JobLimits { flags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, ..Default::default() };
            if SetInformationJobObject(job, JOB_OBJECT_EXTENDED_LIMIT_INFORMATION, (&lim as *const JobLimits).cast(), 144) == 0 {
                CloseHandle(job);
                log("couldn't set up the job object: sd-server may outlive this server");
                return 0;
            }
            job
        }
    })
}

/// Frees the GPU (unless shared), starts sd-server and waits until it answers.
fn launch(shared: bool) -> Result<(Child, String), String> {
    // held from the Basalt check up to the spawn (dropped when launch returns, after sd-server answers): the gate
    // takes the same lock around its own check, unload and spawn, and around loading Bionic's models back, so the two
    // never pass each other's checks at once
    let _gpu = if !shared && flags().gpulock {
        gpu_lock(GPU_LOCK, Duration::from_secs(120))
            .map_err(|_| "the Basalt gate is handing the GPU over (starting Basalt, or loading Bionic's model back): try again in a minute".to_string())?
    } else {
        None
    };
    if !shared {
        let mut freed = Vec::new();
        // Basalt (kit --basalt, or start-basalt.ps1) holds ~15 GB of VRAM that lms can't unload: both would not fit
        if flags().basalt && running("basalt.exe") {
            return Err("Basalt is running and holds the GPU (Bionic's Basalt model): it stops by itself when idle, or POST http://127.0.0.1:8080/gate/stop; or turn on Share GPU".into());
        }
        let r = unload_llms(&mut freed, log);
        // recorded even when a later unload failed, so they are all loaded back
        if !freed.is_empty() {
            with_sd(|sd| {
                // one a game kept from loading back may be loaded by Bionic and unloaded again here:
                // list it once, so it is loaded back once
                freed.retain(|m| !sd.unloaded.iter().any(|u| u.id == m.id));
                sd.unloaded.append(&mut freed);
            });
        }
        r?;
    }
    if stop_requested() {
        return Err("stopped from the page".into());
    }
    let r = root();
    let exe = r.join(r"runtime\sd-server.exe");
    if !exe.is_file() {
        return Err(format!("sd-server not found at {}", exe.display()));
    }
    let key = random_hex(16);
    let key_file = r.join(".sdkey");
    std::fs::write(&key_file, &key).map_err(|e| format!("couldn't write the server key: {e}"))?;
    let logf = std::fs::OpenOptions::new().create(true).append(true).open(r.join("sd-server.log")).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&exe);
    let models = r.join("models");
    let out = r.join("sd-output");
    cmd.args(["--listen-ip", "127.0.0.1", "--listen-port", &SD_PORT.to_string(), "--log-level", "warn", "--no-media-view"])
        .arg("--model-dir")
        .arg(&models)
        .arg("--output-dir")
        .arg(&out)
        .arg("--api-key-file")
        .arg(&key_file)
        // weights wait in RAM and visit the GPU per stage (text encoder, then diffusion,
        // then VAE), so a 12 GB model set fits next to whatever else uses the GPU
        .arg("--offload-to-cpu");
    if shared {
        cmd.args(["--max-vram", "0"]); // only what is free right now
    }
    cmd.current_dir(&r).stdin(Stdio::null()).stdout(Stdio::from(logf.try_clone().map_err(|e| e.to_string())?)).stderr(Stdio::from(logf)).creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|e| format!("couldn't start sd-server: {e}"))?;
    let job = job_object();
    // SAFETY: the child's process handle is valid while `child` lives.
    if job != 0 && unsafe { AssignProcessToJobObject(job, child.as_raw_handle()) } == 0 {
        log("couldn't add sd-server to the job object: it may outlive this server");
    }
    let start = Instant::now();
    loop {
        if !matches!(child.try_wait(), Ok(None)) {
            return Err("sd-server exited while starting; see image-gen\\sd-server.log".into());
        }
        if stop_requested() {
            kill(child, "stopped from the page");
            return Err("stopped from the page".into());
        }
        if let Ok((200, _)) = sd_call(&key, "GET", "/sdcpp/v1/capabilities", None, Duration::from_secs(5)) {
            break;
        }
        if start.elapsed() > Duration::from_secs(90) {
            kill(child, "didn't start in 90 s");
            return Err("sd-server didn't answer within 90 s".into());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    log(&format!("image server ready in {} ms ({})", start.elapsed().as_millis(), if shared { "shared GPU" } else { "chat model unloaded" }));
    Ok((child, key))
}

/// Why the idle loop should stop sd-server now, if it should. `left` and `idle` are the times
/// since the page was left and since it was last used.
fn idle_reason(phase: Phase, alive: bool, has_unloaded: bool, left: Option<Duration>, idle: Duration) -> Option<&'static str> {
    match phase {
        Phase::Running if !alive => Some("it exited"), // crashed: give the chat model back
        Phase::Running if left.is_some_and(|l| l > LEAVE_GRACE) => Some("you left the Images page"),
        Phase::Running if idle > IDLE => Some("idle 5 minutes"),
        Phase::Stopped if has_unloaded => Some("loading the chat model back"),
        _ => None,
    }
}

fn idle_reason_of(sd: &mut Sd) -> Option<&'static str> {
    let up = alive(sd);
    idle_reason(sd.phase, up, !sd.unloaded.is_empty(), sd.left.map(|t| t.elapsed()), sd.last.elapsed())
}

/// Whether sd-server's answer for a job says it's still queued or generating. A byte scan for
/// the top-level "status" (the first one; the answer may hold megabytes of base64).
fn job_active(body: &str) -> bool {
    let Some(i) = body.find("\"status\"") else { return false };
    let Some(rest) = body[i + 8..].trim_start().strip_prefix(':') else { return false };
    let rest = rest.trim_start();
    rest.starts_with("\"queued\"") || rest.starts_with("\"generating\"")
}

/// The job id in sd-server's answer to a submission (`{"id":..., "poll_url":...}`).
fn submitted_job(body: &str) -> Option<String> {
    if body.len() > 4096 || !body.contains("\"poll_url\"") {
        return None;
    }
    let j = json::parse(body).ok()?;
    j.get("id").and_then(Json::str).filter(|id| safe_name(id)).map(str::to_string)
}

/// Whether sd-server's answer says the job finished (a byte scan like `job_active`).
fn job_completed(body: &str) -> bool {
    job_status(body) == Some("completed")
}

// ---------- byte scans of sd-server's job answers ----------
//
// A job answer holds megabytes of base64 (the preview about 1-2 MB, a finished clip 28 MB), so
// these read the few small members they need and skip a string with one memchr instead of
// building a JSON tree. They tolerate any member order (sd-server may sort or not). Base64 has
// no quotes or backslashes, so a string end is found by a plain search; anything else with a
// backslash in it takes the slow, escape-aware path.

fn skip_ws(b: &[u8], mut i: usize) -> usize {
    while b.get(i).is_some_and(|c| c.is_ascii_whitespace()) {
        i += 1;
    }
    i
}

/// The index of the closing quote of the string whose opening quote is `s[open]`.
fn str_close(s: &str, open: usize) -> Option<usize> {
    let b = s.as_bytes();
    let rest = s.get(open + 1..)?;
    let q = rest.find('"')?;
    if !b[open + 1..open + 1 + q].contains(&b'\\') {
        return Some(open + 1 + q);
    }
    let mut i = open + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// The end (exclusive) of the JSON value that starts at `s[i]`.
fn skip_value(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    match *b.get(i)? {
        b'"' => str_close(s, i).map(|e| e + 1),
        b'{' | b'[' => {
            let mut depth = 0usize;
            let mut j = i;
            while j < b.len() {
                match b[j] {
                    b'"' => j = str_close(s, j)?,
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            return Some(j + 1);
                        }
                    }
                    _ => {}
                }
                j += 1;
            }
            None
        }
        _ => {
            let mut j = i;
            while j < b.len() && !matches!(b[j], b',' | b'}' | b']') && !b[j].is_ascii_whitespace() {
                j += 1;
            }
            Some(j)
        }
    }
}

/// Where the value is, after the first `pat` (a key with its quotes, like `"preview"`) that is
/// followed by a colon, searching `s[from..to]`. Returns (key start, value start).
fn value_after(s: &str, pat: &str, from: usize, to: usize) -> Option<(usize, usize)> {
    let b = s.as_bytes();
    let mut from = from;
    while from < to {
        let k = from + s[from..to].find(pat)?;
        let i = skip_ws(b, k + pat.len());
        if b.get(i) == Some(&b':') {
            return Some((k, skip_ws(b, i + 1)));
        }
        from = k + pat.len();
    }
    None
}

/// The index of the `{` of the object that is the value of the first `pat` key that has one.
fn find_obj(s: &str, pat: &str) -> Option<usize> {
    let mut from = 0;
    while let Some((_, v)) = value_after(s, pat, from, s.len()) {
        if s.as_bytes().get(v) == Some(&b'{') {
            return Some(v);
        }
        from = v;
    }
    None
}

/// Calls `f(key, value start, value end)` for each member of the object that opens at `s[open]`;
/// returns the index after its closing brace.
fn walk_obj(s: &str, open: usize, mut f: impl FnMut(&str, usize, usize)) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = open + 1;
    loop {
        i = skip_ws(b, i);
        match *b.get(i)? {
            b'}' => return Some(i + 1),
            b',' => {
                i += 1;
                continue;
            }
            b'"' => {}
            _ => return None,
        }
        let kend = str_close(s, i)?;
        let key = &s[i + 1..kend];
        i = skip_ws(b, kend + 1);
        if b.get(i) != Some(&b':') {
            return None;
        }
        let vs = skip_ws(b, i + 1);
        let ve = skip_value(s, vs)?;
        f(key, vs, ve);
        i = ve;
    }
}

/// The job's top-level `status` ("queued", "generating", "completed", ...).
fn job_status(body: &str) -> Option<&str> {
    let (_, v) = value_after(body, "\"status\"", 0, body.len())?;
    let e = str_close(body, v).filter(|_| body.as_bytes().get(v) == Some(&b'"'))?;
    Some(&body[v + 1..e])
}

fn fnv(h: &mut u64, bytes: &[u8]) {
    for &c in bytes {
        *h = (*h ^ c as u64).wrapping_mul(0x100_0000_01b3);
    }
    *h = (*h ^ 0xff).wrapping_mul(0x100_0000_01b3); // a member boundary, so "ab","c" differs from "a","bc"
}

/// A fingerprint of a job's progress for the heartbeat: its status, queue position and the
/// progress members that move with the work (stage, detail, pass, completed, total, unit), not
/// the elapsed times, which tick even when nothing advances.
fn progress_sig(body: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    fnv(&mut h, job_status(body).unwrap_or("").as_bytes());
    if let Some((_, v)) = value_after(body, "\"queue_position\"", 0, body.len()) {
        if let Some(e) = skip_value(body, v) {
            fnv(&mut h, body[v..e].as_bytes());
        }
    }
    if let Some(open) = find_obj(body, "\"progress\"") {
        walk_obj(body, open, |k, vs, ve| {
            if k != "stage_elapsed_ms" && k != "elapsed_ms" {
                fnv(&mut h, k.as_bytes());
                fnv(&mut h, body[vs..ve].as_bytes());
            }
        });
    }
    h.max(1)
}

/// The preview object of a job answer: its `pass:step` key (what the page keeps as `pk`), the
/// content range of its base64, and the object's own span.
struct Preview {
    key: Option<String>,
    b64: Option<(usize, usize)>,
    span: (usize, usize),
}

fn preview_of(body: &str) -> Option<Preview> {
    let open = find_obj(body, "\"preview\"")?;
    let (mut pass, mut step, mut b64) = (None, None, None);
    let unquote = |t: &str| t.trim_matches('"').to_string();
    let end = walk_obj(body, open, |k, vs, ve| match k {
        "pass" => pass = Some(unquote(&body[vs..ve])),
        "step" => step = Some(unquote(&body[vs..ve])),
        "b64_json" if body.as_bytes()[vs] == b'"' => b64 = Some((vs + 1, ve - 1)),
        _ => {}
    })?;
    let key = pass.zip(step).map(|(p, s)| format!("{p}:{s}"));
    Some(Preview { key, b64, span: (open, end) })
}

/// A copy of a job answer without what the page doesn't need, or None if there is nothing to
/// drop (send the answer as it is). The base64 of the preview is blanked when the page already
/// has that frame (`since` is its `pass:step`); with `brief`, the base64 of the result (a
/// finished image or clip, tens of MB the page ignores: it asks kit to save the job) is blanked
/// too. Blanked, not removed: `"b64_json":""` keeps the JSON's shape, and the page treats an
/// empty preview as "no new frame".
fn elide_job(body: &str, since: Option<&str>, brief: bool) -> Option<String> {
    let pv = preview_of(body);
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    if let Some(Preview { key: Some(key), b64: Some(b64), .. }) = &pv {
        if since == Some(key.as_str()) && b64.1 > b64.0 {
            cuts.push(*b64);
        }
    }
    if brief {
        // everything outside the preview object (its base64 is the page's call, above)
        let wins = match &pv {
            Some(p) => [(0, p.span.0), (p.span.1, body.len())],
            None => [(0, body.len()), (0, 0)],
        };
        for (lo, hi) in wins {
            let mut from = lo;
            while let Some((_, v)) = value_after(body, "\"b64_json\"", from, hi) {
                if body.as_bytes().get(v) != Some(&b'"') {
                    from = v;
                    continue;
                }
                let Some(e) = str_close(body, v) else { break };
                if e > v + 1 {
                    cuts.push((v + 1, e));
                }
                from = e + 1;
            }
        }
    }
    if cuts.is_empty() {
        return None;
    }
    cuts.sort_unstable();
    let removed: usize = cuts.iter().map(|c| c.1 - c.0).sum();
    let mut out = String::with_capacity(body.len() - removed);
    let mut at = 0;
    for (a, b) in cuts {
        out.push_str(&body[at..a]);
        at = b;
    }
    out.push_str(&body[at..]);
    Some(out)
}

/// What the page tells kit about a job poll: `since=<last preview key>` and `brief=1`. Returns
/// them and the query without them (sd-server gets neither).
fn poll_hints(query: &str) -> (Option<String>, bool, String) {
    let (mut since, mut brief) = (None, false);
    let mut rest = String::with_capacity(query.len());
    for kv in query.split('&').filter(|kv| !kv.is_empty()) {
        if let Some(v) = kv.strip_prefix("since=") {
            since = Some(url_decode(v)).filter(|s| !s.is_empty());
        } else if let Some(v) = kv.strip_prefix("brief=") {
            brief = v == "1";
        } else {
            if !rest.is_empty() {
                rest.push('&');
            }
            rest.push_str(kv);
        }
    }
    (since, brief, rest)
}

/// Whether to stop waiting for a job. Old rule (`old_age`): 20 minutes since it was submitted.
/// New rule: 10 minutes with no progress change (`quiet`), and never past 90 minutes in all. A
/// look that got no answer is not a change but restarts `quiet` (see `Beat::miss`), so a silent
/// server is bounded by the 90 minutes only.
fn job_expired(old_age: bool, age: Duration, quiet: Duration) -> bool {
    if old_age { age > MAX_JOB_AGE } else { age > JOB_CEILING || quiet > JOB_QUIET }
}

/// Stores a completed job from sd-server's answer in hand, with the item its page registered.
fn autosave(rec: &JobRec, body: &str) -> Result<(), String> {
    let (session, item) = rec.save.as_ref().ok_or("no item was registered for this job")?;
    let item = json::parse(item)?;
    store_result(session, &rec.id, rec.run, item, body).map(|_| ())
}

/// The page polled a job that is now completed, and kit has sd-server's whole answer in hand:
/// store it now, if the page registered its item. The page's /api/save then finds it stored, and
/// the result (tens of MB for a clip) is read from sd-server once, not twice. A failure is left
/// for /api/save to try again and report.
fn store_polled(id: &str, body: &str) {
    let Some(rec) = with_sd(|sd| sd.jobs.iter().find(|r| r.id == id && r.save.is_some()).cloned()) else { return };
    if autosave(&rec, body).is_ok() {
        with_sd(|sd| sd.jobs.retain(|r| r.id != id));
    }
}

/// Asks sd-server about the jobs the page submitted. Returns whether one is still queued or
/// generating and not given up on (see `job_expired`); the ones that are done go into `done`. A
/// finished job whose page registered its item is stored here (the page may be gone), after
/// which it is done too; a store that fails three times is given up on.
fn jobs_busy(key: &str, jobs: &mut [JobRec], done: &mut Vec<String>) -> bool {
    let f = flags();
    let mut busy = false;
    for rec in jobs.iter_mut() {
        let now = Instant::now();
        let age = now.saturating_duration_since(rec.submitted);
        // too old to ask about (the quiet clock needs an answer first)
        if job_expired(f.old_age, age, Duration::ZERO) {
            if !f.old_age {
                log(&format!("giving up on job {}: it ran for over {} minutes", rec.id, JOB_CEILING.as_secs() / 60));
            }
            done.push(rec.id.clone());
            continue;
        }
        match sd_call(key, "GET", &format!("/sdcpp/v1/jobs/{}", rec.id), None, Duration::from_secs(10)) {
            Ok((200, b)) if job_active(&b) => {
                if !f.old_age {
                    rec.beat.note(progress_sig(&b), now);
                }
                if job_expired(f.old_age, age, rec.beat.quiet(now)) {
                    log(&format!("giving up on job {}: no progress for {} minutes", rec.id, JOB_QUIET.as_secs() / 60));
                    done.push(rec.id.clone());
                } else {
                    busy = true;
                }
            }
            Ok((200, b)) if f.autosave && rec.save.is_some() && job_completed(&b) => match autosave(rec, &b) {
                Ok(()) => {
                    log(&format!("job {} finished while the page was away: saved by the server", rec.id));
                    done.push(rec.id.clone());
                }
                Err(e) => {
                    rec.tries += 1;
                    if rec.tries >= 3 {
                        log(&format!("couldn't save job {}: {e}; giving up", rec.id));
                        done.push(rec.id.clone());
                    } else {
                        busy = true; // look again on the next pass
                    }
                }
            },
            Ok(_) => done.push(rec.id.clone()), // finished, or gone (404/410)
            Err(_) => {
                // no answer: assume it's working. The look restarts the quiet clock (an unanswered
                // poll is not "no progress"), so only JOB_CEILING (or MAX_JOB_AGE) bounds this
                rec.beat.miss(now);
                if job_expired(f.old_age, age, rec.beat.quiet(now)) {
                    log(&format!("giving up on job {}: the image server doesn't answer", rec.id));
                    done.push(rec.id.clone());
                } else {
                    busy = true;
                }
            }
        }
    }
    busy
}

fn idle_loop() {
    let mut deferred = false;
    let mut done = Vec::new();
    loop {
        std::thread::sleep(Duration::from_secs(5));
        let Some((why, check)) = with_sd(|sd| {
            let why = idle_reason_of(sd)?;
            let check = sd.phase == Phase::Running && sd.child.is_some() && !sd.jobs.is_empty();
            Some((why, check.then(|| (sd.key.clone(), sd.jobs.clone()))))
        }) else {
            deferred = false;
            continue;
        };
        // a job still queued or generating keeps it up: don't kill a render in progress
        if let Some((key, mut jobs)) = check {
            done.clear();
            let busy = jobs_busy(&key, &mut jobs, &mut done);
            // keep what the look learned (heartbeats, failed stores) and drop the finished
            with_sd(|sd| {
                for j in &jobs {
                    if let Some(r) = sd.jobs.iter_mut().find(|r| r.id == j.id) {
                        r.beat = j.beat;
                        r.tries = j.tries;
                    }
                }
                sd.jobs.retain(|j| !done.contains(&j.id));
            });
            if busy {
                if !deferred {
                    log(&format!("not stopping yet ({why}): a job is still running"));
                    deferred = true;
                }
                continue;
            }
        }
        deferred = false;
        // stop only if the reason still holds (the page may have come back meanwhile) and no
        // job was submitted since the check (the finished ones were just removed)
        stop_sd(why, |sd| idle_reason_of(sd).is_some() && (sd.child.is_none() || sd.jobs.is_empty()));
    }
}

// ---------- sessions ----------

fn sessions_dir() -> PathBuf {
    root().join("sessions")
}

fn safe_name(s: &str) -> bool {
    !s.is_empty() && s.len() < 96 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.') && !s.starts_with('.')
}

fn read_session(id: &str) -> Result<Json, String> {
    if !safe_name(id) {
        return Err("bad session id".into());
    }
    let t = std::fs::read_to_string(sessions_dir().join(id).join("session.json")).map_err(|_| "no such session".to_string())?;
    json::parse(&t)
}

fn save_session(id: &str, s: &Json) -> Result<(), String> {
    write_atomic(&sessions_dir().join(id).join("session.json"), json::write(s).as_bytes())
}

fn set(obj: &mut Json, key: &str, v: Json) {
    if let Json::Obj(kv) = obj {
        match kv.iter_mut().find(|(k, _)| k == key) {
            Some(e) => e.1 = v,
            None => kv.push((key.to_string(), v)),
        }
    }
}

static SESSIONS: Mutex<()> = Mutex::new(());

fn new_session(title: &str) -> Result<String, String> {
    let t = crate::sys::local_time();
    let id = format!("{:04}{:02}{:02}-{:02}{:02}{:02}-{}", t.year, t.month, t.day, t.hour, t.minute, t.second, random_hex(2));
    std::fs::create_dir_all(sessions_dir().join(&id)).map_err(|e| e.to_string())?;
    let now = now_ms() as f64;
    let title = if title.trim().is_empty() { "New image session" } else { title.trim() };
    let s = Json::Obj(vec![
        ("id".into(), Json::Str(id.clone())),
        ("title".into(), Json::Str(title.into())),
        ("created".into(), Json::Num(now)),
        ("updated".into(), Json::Num(now)),
        ("items".into(), Json::Arr(Vec::new())),
    ]);
    save_session(&id, &s)?;
    Ok(id)
}

/// Newest first: id, title, updated, item count and the newest image as a cover.
fn list_sessions() -> String {
    let mut out: Vec<(f64, String)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(sessions_dir()) {
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            let Ok(s) = read_session(&id) else { continue };
            let items = match s.get("items") {
                Some(Json::Arr(a)) => a.as_slice(),
                _ => &[],
            };
            let cover = items.iter().rev().find(|i| i.get("kind").and_then(Json::str) == Some("image")).and_then(|i| i.get("file")).and_then(Json::str).unwrap_or("");
            let updated = s.get("updated").and_then(Json::num).unwrap_or(0.0);
            out.push((
                updated,
                format!(
                    "{{\"id\":{},\"title\":{},\"updated\":{},\"count\":{},\"cover\":{},\"project\":{}}}",
                    json::quote(&id),
                    json::quote(s.get("title").and_then(Json::str).unwrap_or("")),
                    updated as u64,
                    items.len(),
                    json::quote(cover),
                    json::quote(s.get("project").and_then(Json::str).unwrap_or(""))
                ),
            ));
        }
    }
    out.sort_by(|a, b| b.0.total_cmp(&a.0));
    format!("[{}]", out.into_iter().map(|x| x.1).collect::<Vec<_>>().join(","))
}

/// Bionic's window may load only local files (its security policy blocks http scripts and
/// images), so the sidebar reads the session list from image-gen\sessions.js, rewritten on every
/// change, and shows covers from the sessions folder directly.
/// One writer at a time, and each reads the list inside the lock, so the last write always
/// holds the newest list.
fn write_sessions_js() {
    static WRITING: Mutex<()> = Mutex::new(());
    let _g = WRITING.lock().unwrap_or_else(|p| p.into_inner());
    let dir = sessions_dir().to_string_lossy().replace('\\', "/");
    let js = format!(
        "window.__kitImages={{sessions:{},projects:{},dir:{}}};window.dispatchEvent(new Event('kit-images'));\n",
        list_sessions(),
        json::write(&Json::Arr(read_projects())),
        json::quote(&format!("file:///{dir}"))
    );
    let _ = write_atomic(&root().join("sessions.js"), js.as_bytes());
}

// ---------- projects: folders for image sessions (image-gen\projects.json) ----------

fn projects_path() -> PathBuf {
    root().join("projects.json")
}

/// `[{id, name, created}]`, oldest first.
fn read_projects() -> Vec<Json> {
    std::fs::read_to_string(projects_path()).ok().and_then(|t| json::parse(&t).ok()).and_then(|j| if let Json::Arr(a) = j { Some(a) } else { None }).unwrap_or_default()
}

fn save_projects(p: &[Json]) -> Result<(), String> {
    write_atomic(&projects_path(), json::write(&Json::Arr(p.to_vec())).as_bytes())
}

fn clean_name(n: &str) -> Result<String, String> {
    let n: String = n.trim().chars().filter(|c| !c.is_control()).take(60).collect();
    if n.is_empty() { Err("the name is empty".into()) } else { Ok(n) }
}

/// Project calls: POST /api/projects {name} creates; POST /api/project/<id> {name} renames;
/// DELETE /api/project/<id> removes it (its sessions stay, outside any project).
fn project_call(method: &str, id: Option<&str>, body: &str) -> Result<String, String> {
    let _g = SESSIONS.lock().unwrap_or_else(|p| p.into_inner());
    let mut list = read_projects();
    let name = || json::parse(body).ok().and_then(|j| j.get("name").and_then(Json::str).map(str::to_string)).unwrap_or_default();
    let r = match (method, id) {
        ("POST", None) => {
            let id = format!("p-{}", random_hex(4));
            list.push(Json::Obj(vec![("id".into(), Json::Str(id.clone())), ("name".into(), Json::Str(clean_name(&name())?)), ("created".into(), Json::Num(now_ms() as f64))]));
            save_projects(&list)?;
            format!("{{\"id\":{}}}", json::quote(&id))
        }
        ("POST", Some(id)) => {
            let n = clean_name(&name())?;
            let p = list.iter_mut().find(|p| p.get("id").and_then(Json::str) == Some(id)).ok_or("no such project")?;
            set(p, "name", Json::Str(n));
            save_projects(&list)?;
            "{}".into()
        }
        ("DELETE", Some(id)) => {
            let before = list.len();
            list.retain(|p| p.get("id").and_then(Json::str) != Some(id));
            if list.len() == before {
                return Err("no such project".into());
            }
            save_projects(&list)?;
            // its sessions leave the project
            if let Ok(rd) = std::fs::read_dir(sessions_dir()) {
                for e in rd.flatten() {
                    let sid = e.file_name().to_string_lossy().into_owned();
                    if let Ok(mut sess) = read_session(&sid) {
                        if sess.get("project").and_then(Json::str) == Some(id) {
                            set(&mut sess, "project", Json::Str(String::new()));
                            let _ = save_session(&sid, &sess);
                        }
                    }
                }
            }
            "{}".into()
        }
        _ => return Err("unsupported".into()),
    };
    Ok(r)
}

/// Rewrites sessions.js when dropped.
struct RewriteList;
impl Drop for RewriteList {
    fn drop(&mut self) {
        write_sessions_js();
    }
}

fn b64_decode(s: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' => continue,
            _ => return Err("bad base64".into()),
        } as u32;
        acc = acc << 6 | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

/// The item already stored in `session` for sd-server job `job` of sd-server run `run`, if any
/// (items carry their `job` and, as `sdrun`, the run). Both must match: sd-server starts again
/// after every idle stop, and a job id it issues again must not find the old run's item. An item
/// with no `sdrun` (stored before this was recorded) never matches.
fn stored_item<'a>(session: &'a Json, job: &str, run: u64) -> Option<&'a Json> {
    match session.get("items") {
        Some(Json::Arr(a)) => a.iter().find(|i| i.get("job").and_then(Json::str) == Some(job) && i.get("sdrun").and_then(Json::num) == Some(run as f64)),
        _ => None,
    }
}

/// `{job, session, item}` from the page, right after it submitted a job: what to store if the
/// job finishes while the page is gone (see `jobs_busy`). Best effort: the page ignores errors.
fn register_job(body: &str) -> Result<String, String> {
    if !flags().autosave {
        return Ok("{}".into());
    }
    let j = json::parse(body)?;
    let job = j.get("job").and_then(Json::str).filter(|s| safe_name(s)).ok_or("bad job id")?;
    let session = j.get("session").and_then(Json::str).filter(|s| safe_name(s)).ok_or("bad session id")?;
    let item = j.get("item").filter(|i| matches!(i, Json::Obj(_))).ok_or("missing item")?;
    let text = json::write(item);
    if text.len() > MAX_ITEM {
        return Err("item too large".into());
    }
    with_sd(|sd| match sd.jobs.iter_mut().find(|r| r.id == job) {
        Some(r) => {
            r.save = Some((session.to_string(), text));
            Ok("{}".to_string())
        }
        None => Err("unknown job".into()),
    })
}

/// Fetches a finished sd-server job and stores its picture or video in the session, with the
/// settings the page sent in `item`. Returns the stored item. A job the server already stored
/// (the page was away when it finished) comes back as stored, without a second fetch.
fn save_result(body: &str) -> Result<String, String> {
    let req = json::parse(body)?;
    let id = req.get("session").and_then(Json::str).ok_or("missing session")?.to_string();
    let job = req.get("job").and_then(Json::str).ok_or("missing job")?;
    if !safe_name(job) {
        return Err("bad job id".into());
    }
    let autosave = flags().autosave;
    // the run that issued this job id: its record's, else the current one (a record is gone once
    // the server stored the job)
    let run = if autosave { with_sd(|sd| sd.jobs.iter().find(|r| r.id == job).map_or(sd.start_gen, |r| r.run)) } else { 0 };
    if autosave {
        if let Some(it) = read_session(&id).ok().as_ref().and_then(|s| stored_item(s, job, run)) {
            return Ok(json::write(it));
        }
    }
    let key = with_sd(|sd| {
        sd.last = Instant::now();
        sd.key.clone()
    });
    let (code, text) = sd_call(&key, "GET", &format!("/sdcpp/v1/jobs/{job}"), None, Duration::from_secs(60))?;
    if code != 200 {
        return Err(format!("the image server answered {code} for that job"));
    }
    let mut item = req.get("item").cloned().unwrap_or(Json::Obj(Vec::new()));
    if !matches!(item, Json::Obj(_)) {
        item = Json::Obj(Vec::new());
    }
    let r = store_result(&id, job, run, item, &text)?;
    if autosave {
        // stored: the idle loop has nothing left to fetch for it
        with_sd(|sd| sd.jobs.retain(|r| r.id != job || r.run != run));
    }
    Ok(r)
}

/// Stores the picture or video of a finished job, from sd-server's answer `text`, as the next
/// item of session `id` with the settings in `item`. Returns the stored item. With autosave on,
/// the item records its `job` and the sd-server `run` that issued it, and a job already stored
/// (same job id and run) comes back as stored: the page and the server both save a job, and
/// whichever comes second must not add it again.
fn store_result(id: &str, job: &str, run: u64, mut item: Json, text: &str) -> Result<String, String> {
    let j = json::parse(text)?;
    let result = j.get("result").ok_or("that job has no result yet")?;
    let (b64, ext, kind) = if let Some(Json::Arr(imgs)) = result.get("images") {
        let fmt = result.get("output_format").and_then(Json::str).unwrap_or("png");
        (imgs.first().and_then(|i| i.get("b64_json")).and_then(Json::str).ok_or("no image in the result")?, if fmt == "jpeg" { "jpg" } else { fmt }, "image")
    } else {
        let fmt = result.get("output_format").and_then(Json::str).unwrap_or("webm");
        (result.get("b64_json").and_then(Json::str).ok_or("no media in the result")?, fmt, "video")
    };
    if !safe_name(ext) {
        return Err("bad output format".into());
    }
    let bytes = b64_decode(b64)?;
    let secs = match (j.get("started").and_then(Json::num), j.get("completed").and_then(Json::num)) {
        (Some(a), Some(b)) => (b - a) / 1000.0,
        _ => 0.0,
    };
    let _guard = SESSIONS.lock().unwrap_or_else(|p| p.into_inner());
    let mut s = read_session(id)?;
    let autosave = flags().autosave;
    if autosave {
        // checked again under the lock: the other saver may have finished while this one decoded
        if let Some(it) = stored_item(&s, job, run) {
            return Ok(json::write(it));
        }
    }
    let n = match s.get("items") {
        Some(Json::Arr(a)) => a.len(),
        _ => 0,
    };
    let file = format!("{:04}.{ext}", n + 1);
    write_atomic(&sessions_dir().join(id).join(&file), &bytes)?;
    set(&mut item, "file", Json::Str(file.clone()));
    set(&mut item, "kind", Json::Str(kind.into()));
    set(&mut item, "secs", Json::Num((secs * 10.0).round() / 10.0));
    set(&mut item, "created", Json::Num(now_ms() as f64));
    if autosave {
        set(&mut item, "job", Json::Str(job.to_string()));
        set(&mut item, "sdrun", Json::Num(run as f64));
    }
    if let Some(Json::Arr(a)) = match &mut s {
        Json::Obj(kv) => kv.iter_mut().find(|(k, _)| k == "items").map(|e| &mut e.1),
        _ => None,
    } {
        a.push(item.clone());
    }
    // the first prompt names a new session
    if n == 0 && s.get("title").and_then(Json::str) == Some("New image session") {
        if let Some(p) = item.get("prompt").and_then(Json::str) {
            let t: String = p.chars().take(48).collect();
            set(&mut s, "title", Json::Str(t.trim().to_string()));
        }
    }
    set(&mut s, "updated", Json::Num(now_ms() as f64));
    save_session(id, &s)?;
    log(&format!("saved {id}/{file} ({kind}, {} KB, {secs:.1} s)", bytes.len() / 1024));
    drop(_guard);
    write_sessions_js();
    Ok(json::write(&item))
}

// ---------- HTTP ----------

struct Req {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Req {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
    fn param(&self, name: &str) -> Option<String> {
        self.query.split('&').find_map(|kv| kv.strip_prefix(name).and_then(|r| r.strip_prefix('=')).map(url_decode))
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    fn header_token_ok(&self, token: &str) -> bool {
        self.header("x-kit-token").is_some_and(|t| same(t.as_bytes(), token.as_bytes()))
    }
    /// The token, as the X-Kit-Token header, or as ?token= where a page can't send a header.
    fn authorized(&self, token: &str) -> bool {
        self.header_token_ok(token) || (query_token_ok(&self.method, &self.path) && self.param("token").is_some_and(|t| same(t.as_bytes(), token.as_bytes())))
    }
}

/// Compares in time that doesn't depend on where the bytes differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Where ?token= stands in for the header: media URLs (<img>, <video>), the sidebar script,
/// and sendBeacon's /api/leave. Everything else needs X-Kit-Token.
fn query_token_ok(method: &str, path: &str) -> bool {
    match method {
        "GET" => path.starts_with("/media/") || path == "/sidebar.js" || path == "/api/leave" || path == "/kit/kill" || path == "/kit/open",
        "POST" => path == "/api/leave",
        _ => false,
    }
}

/// A proxied path goes into sd-server's request line as it is, so it must stay one path under
/// /sdcpp/v1/: no "..", no spaces or control bytes (a new header or request), no second query.
fn proxy_path_ok(p: &str) -> bool {
    p.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'?' | b'#' | b'%' | b'\\')) && !p.split('/').any(|seg| seg == "..")
}

/// sd-server's target for a proxied request: the path without "/sd", and the query without
/// token= (no "?" at all when nothing is left). None if either isn't safe for a request line.
fn proxy_target(path: &str, query: &str) -> Option<String> {
    let rest = path.strip_prefix("/sd").filter(|r| r.starts_with("/sdcpp/v1/"))?;
    if !proxy_path_ok(path) || !query.bytes().all(|b| b.is_ascii_graphic() && b != b'#') {
        return None;
    }
    let mut out = String::with_capacity(rest.len() + query.len() + 1);
    out.push_str(rest);
    let mut sep = '?';
    for kv in query.split('&').filter(|kv| !kv.is_empty() && !kv.starts_with("token=")) {
        out.push(sep);
        out.push_str(kv);
        sep = '&';
    }
    Some(out)
}

fn url_decode(s: &str) -> String {
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() && hex(b[i + 1]).is_some() && hex(b[i + 2]).is_some() => {
                out.push(hex(b[i + 1]).unwrap_or(0) << 4 | hex(b[i + 2]).unwrap_or(0));
                i += 2;
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reads one request. Without the X-Kit-Token header only a small body is read, so a web page
/// can't make the server buffer 64 MB per connection. An error carries the status to answer
/// with (0: the client is gone, answer nothing).
fn read_req(s: &mut impl Read, token: &str) -> Result<Req, (u16, &'static str)> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 8192];
    let head_end = loop {
        let n = s.read(&mut chunk).map_err(|_| (0, "read failed"))?;
        if n == 0 {
            return Err((0, "closed"));
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p;
        }
        if buf.len() > 64 << 10 {
            return Err((400, "headers too large"));
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let method = first.next().unwrap_or("").to_string();
    let target = first.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))).collect();
    let mut req = Req { method, path: url_decode(path), query: query.to_string(), headers, body: Vec::new() };
    // chunked bodies aren't decoded here; the page and fetch() always send Content-Length
    if req.header("transfer-encoding").is_some_and(|v| !v.eq_ignore_ascii_case("identity")) {
        return Err((501, "chunked request bodies aren't supported; send Content-Length"));
    }
    let len: usize = match req.header("content-length") {
        Some(v) => v.parse().map_err(|_| (400, "bad Content-Length"))?,
        None => 0,
    };
    if len > if req.header_token_ok(token) { MAX_BODY } else { MAX_BODY_NO_TOKEN } {
        return Err((413, "body too large"));
    }
    let mut body = buf[head_end + 4..].to_vec();
    while body.len() < len {
        let n = s.read(&mut chunk).map_err(|_| (0, "read failed"))?;
        if n == 0 {
            return Err((400, "truncated body")); // the client closed before sending it all
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(len);
    req.body = body;
    Ok(req)
}

fn respond(s: &mut TcpStream, code: u16, ctype: &str, body: &[u8], extra: &str) {
    let reason = match code {
        200 => "OK",
        204 => "No Content",
        206 => "Partial Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Content Too Large",
        416 => "Range Not Satisfiable",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let head = format!("HTTP/1.1 {code} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n{extra}Connection: close\r\n\r\n", body.len());
    let _ = s.write_all(head.as_bytes()).and_then(|_| s.write_all(body));
}

fn json_reply(s: &mut TcpStream, r: Result<String, String>) {
    match r {
        Ok(b) => respond(s, 200, "application/json", b.as_bytes(), ""),
        Err(e) => respond(s, 400, "application/json", format!("{{\"error\":{}}}", json::quote(&e)).as_bytes(), ""),
    }
}

fn content_type(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webm" => "video/webm",
        "mp4" => "video/mp4",
        "avi" => "video/x-msvideo",
        _ => "application/octet-stream",
    }
}

/// A file, streamed, with byte ranges so videos can seek. Media never changes once written
/// (new results get new names), so browsers may cache it; the page's own files never are.
fn send_file(s: &mut TcpStream, req: &Req, path: &Path) {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return respond(s, 404, "text/plain", b"not found", "") };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let ct = content_type(&path.to_string_lossy());
    let cache = if req.path.starts_with("/media/") { "private, max-age=31536000, immutable" } else { "no-store" };
    let (code, start, end) = match req.header("range").and_then(|r| r.strip_prefix("bytes=")) {
        Some(r) => {
            let (a, b) = r.split_once('-').unwrap_or((r, ""));
            let last = len.saturating_sub(1);
            let (start, end) = if a.is_empty() {
                // "bytes=-N": the last N bytes
                (len.saturating_sub(b.parse().unwrap_or(0)), last)
            } else {
                (a.parse().unwrap_or(0), b.parse().unwrap_or(last).min(last))
            };
            if len == 0 || start > end {
                return respond(s, 416, "text/plain", b"", &format!("Content-Range: bytes */{len}\r\n"));
            }
            (206, start, end)
        }
        None => (200, 0, len.saturating_sub(1)),
    };
    let n = if len == 0 { 0 } else { end - start + 1 };
    let range = if code == 206 { format!("Content-Range: bytes {start}-{end}/{len}\r\n") } else { String::new() };
    let head = format!(
        "HTTP/1.1 {code} {}\r\nContent-Type: {ct}\r\nContent-Length: {n}\r\nAccept-Ranges: bytes\r\n{range}Cache-Control: {cache}\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        if code == 206 { "Partial Content" } else { "OK" }
    );
    if s.write_all(head.as_bytes()).is_err() || f.seek(SeekFrom::Start(start)).is_err() {
        return;
    }
    let _ = std::io::copy(&mut f.take(n), s);
}

/// models.json for the page, checked: a typo in it must not turn /api/state into invalid JSON.
fn registry_json(text: Option<&str>) -> String {
    let Some(t) = text.map(|t| t.trim_start_matches('\u{feff}')) else { return "{\"models\":[]}".into() };
    match json::parse(t) {
        Ok(_) => t.trim().to_string(),
        Err(e) => format!("{{\"models\":[],\"error\":{}}}", json::quote(&format!("invalid models.json: {e}"))),
    }
}

/// Answers at once, whatever is under way: `state` is stopped, starting, running or stopping.
fn state_json() -> String {
    let (state, running, shared, unloaded) = with_sd(|sd| {
        let up = alive(sd);
        let running = sd.phase == Phase::Running && up;
        let state = if sd.phase == Phase::Running && !up { "stopped" } else { sd.phase.name() };
        (state, running, sd.shared, sd.unloaded.iter().map(|m| json::quote(&m.id)).collect::<Vec<_>>())
    });
    let models = registry_json(std::fs::read_to_string(root().join("models.json")).ok().as_deref());
    format!("{{\"server\":{{\"state\":\"{state}\",\"running\":{running},\"shared\":{shared},\"unloaded\":[{}]}},\"registry\":{models}}}", unloaded.join(","))
}

fn handle(mut s: TcpStream, token: &str) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(30)));
    // a client that stops reading must not hold a thread and an open media file for good
    let _ = s.set_write_timeout(Some(Duration::from_secs(30)));
    let req = match read_req(&mut s, token) {
        Ok(r) => r,
        Err((0, _)) => return,
        Err((code, why)) => return respond(&mut s, code, "text/plain", why.as_bytes(), ""),
    };
    let p = req.path.as_str();
    // the page itself holds no data: no token needed
    if req.method == "GET" && (p == "/" || p.starts_with("/ui/")) {
        let name = if p == "/" { "index.html" } else { &p[4..] };
        if !name.split('/').all(safe_name) {
            return respond(&mut s, 404, "text/plain", b"not found", "");
        }
        return send_file(&mut s, &req, &root().join("ui").join(name));
    }
    if !req.authorized(token) {
        return respond(&mut s, 401, "text/plain", b"token required", "");
    }
    match (req.method.as_str(), p) {
        ("GET", "/sidebar.js") => {
            let js = format!("window.__kitImages={{sessions:{}}};window.dispatchEvent(new Event('kit-images'));", list_sessions());
            respond(&mut s, 200, "text/javascript; charset=utf-8", js.as_bytes(), "")
        }
        ("GET", "/api/state") => json_reply(&mut s, Ok(state_json())),
        ("POST", "/api/start") => {
            let shared = json::parse(&req.text()).ok().and_then(|j| j.get("shared").cloned()) == Some(Json::Bool(true));
            json_reply(&mut s, ensure(shared).map(|_| state_json()))
        }
        ("POST", "/api/stop") => {
            stop_sd("stopped from the page", |_| true);
            json_reply(&mut s, Ok(state_json()))
        }
        ("POST", "/api/leave") | ("GET", "/api/leave") => {
            with_sd(|sd| sd.left = Some(Instant::now()));
            respond(&mut s, 204, "text/plain", b"", "")
        }
        ("GET", "/kit/kill") => {
            let run = req.param("run").unwrap_or_default();
            let slot = req.param("slot").and_then(|v| v.parse::<usize>().ok());
            match slot {
                Some(idx) if crate::agents::write_kill_signal(&run, idx).is_ok() => respond(&mut s, 204, "text/plain", b"", ""),
                _ => respond(&mut s, 400, "text/plain", b"bad run or slot", ""),
            }
        }
        // Bionic's Loaded Instances page (mod basalt-instances.js): eject / load the Basalt model behind the gate. The gate
        // only takes JSON POSTs (a page can't send those), so the page asks here, behind this server's token.
        ("GET", "/kit/basalt-stop") | ("GET", "/kit/basalt-start") => {
            let what = if p.ends_with("stop") { "/gate/stop" } else { "/gate/start" };
            let port = crate::basalt::switch().map_or(crate::basalt::DEFAULT_PORT, |sw| sw.port);
            match crate::http::request(port, "POST", what, Some("{}"), Duration::from_secs(if what == "/gate/stop" { 30 } else { 150 })) {
                Ok((code, _)) if code < 300 => respond(&mut s, 204, "text/plain", b"", ""),
                Ok((code, body)) => respond(&mut s, 502, "text/plain", format!("gate answered {code}: {body}").as_bytes(), ""),
                Err(e) => respond(&mut s, 502, "text/plain", format!("gate unreachable: {e}").as_bytes(), ""),
            }
        }
        ("GET", "/kit/open") => {
            let run = req.param("run").unwrap_or_default();
            let dir = crate::data_dir().join("agents").join(&run);
            if crate::agents::is_run_name(&run) && dir.is_dir() {
                let _ = Command::new("explorer.exe").arg(&dir).spawn();
                respond(&mut s, 204, "text/plain", b"", "")
            } else {
                respond(&mut s, 404, "text/plain", b"run folder not found", "")
            }
        }
        ("GET", "/api/sessions") => json_reply(&mut s, Ok(list_sessions())),
        ("POST", "/api/sessions") => {
            let body = json::parse(&req.text()).ok();
            let title = body.as_ref().and_then(|j| j.get("title").and_then(Json::str).map(str::to_string)).unwrap_or_default();
            let project = body.as_ref().and_then(|j| j.get("project").and_then(Json::str).map(str::to_string)).unwrap_or_default();
            let _g = SESSIONS.lock().unwrap_or_else(|p| p.into_inner());
            let r = new_session(&title).map(|id| {
                if !project.is_empty() && read_projects().iter().any(|x| x.get("id").and_then(Json::str) == Some(project.as_str())) {
                    if let Ok(mut sess) = read_session(&id) {
                        set(&mut sess, "project", Json::Str(project.clone()));
                        let _ = save_session(&id, &sess);
                    }
                }
                format!("{{\"id\":{}}}", json::quote(&id))
            });
            drop(_g);
            write_sessions_js();
            json_reply(&mut s, r)
        }
        ("POST", "/api/save") => json_reply(&mut s, save_result(&req.text())),
        ("POST", "/api/job") => json_reply(&mut s, register_job(&req.text())),
        ("GET", "/api/projects") => json_reply(&mut s, Ok(json::write(&Json::Arr(read_projects())))),
        (m, _) if p == "/api/projects" || p.starts_with("/api/project/") => {
            let id = p.strip_prefix("/api/project/");
            // a bad id must not fall through to "create a project"
            if id.is_some_and(|i| !safe_name(i)) {
                return json_reply(&mut s, Err("bad project id".into()));
            }
            let r = project_call(m, id, &req.text());
            write_sessions_js();
            json_reply(&mut s, r)
        }
        (m, _) if p.starts_with("/api/session/") => {
            let id = &p["/api/session/".len()..];
            let _g = SESSIONS.lock().unwrap_or_else(|p| p.into_inner());
            // rename and delete change the list: rewrite sessions.js when this arm ends
            let _after = (m != "GET").then_some(RewriteList);
            match m {
                "GET" => json_reply(&mut s, read_session(id).map(|j| json::write(&j))),
                // {title} renames, {project: id or ""} moves it into a project or out of one
                "POST" => json_reply(&mut s, (|| {
                    let mut sess = read_session(id)?;
                    let body = json::parse(&req.text())?;
                    let title = body.get("title").and_then(Json::str).map(|t| t.trim().chars().take(80).collect::<String>());
                    let project = body.get("project").and_then(Json::str).map(str::to_string);
                    if title.is_none() && project.is_none() {
                        return Err("send a title or a project".into());
                    }
                    if let Some(t) = title {
                        set(&mut sess, "title", Json::Str(t));
                    }
                    if let Some(p) = project {
                        if !p.is_empty() && !read_projects().iter().any(|x| x.get("id").and_then(Json::str) == Some(p.as_str())) {
                            return Err("no such project".into());
                        }
                        set(&mut sess, "project", Json::Str(p));
                    }
                    save_session(id, &sess)?;
                    Ok(json::write(&sess))
                })()),
                // deleted sessions go to image-gen\trash, not away for good
                "DELETE" => json_reply(&mut s, (|| {
                    read_session(id)?;
                    let trash = root().join("trash");
                    std::fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
                    std::fs::rename(sessions_dir().join(id), trash.join(id)).map_err(|e| e.to_string())?;
                    log(&format!("session {id} moved to trash"));
                    Ok("{}".to_string())
                })()),
                _ => respond(&mut s, 404, "text/plain", b"", ""),
            }
        }
        ("GET", _) if p.starts_with("/media/") => {
            let mut parts = p["/media/".len()..].split('/');
            match (parts.next(), parts.next(), parts.next()) {
                (Some(id), Some(f), None) if safe_name(id) && safe_name(f) => send_file(&mut s, &req, &sessions_dir().join(id).join(f)),
                _ => respond(&mut s, 404, "text/plain", b"", ""),
            }
        }
        (m, _) if p.starts_with("/sd/sdcpp/v1/") => {
            // a job poll may say what the page already has (since=<preview key>) or doesn't need
            // (brief=1: the result); sd-server gets neither, and the answer is trimmed below
            let poll = flags().elide && m == "GET" && p.starts_with("/sd/sdcpp/v1/jobs/");
            let (since, brief, query) = if poll { poll_hints(&req.query) } else { (None, false, req.query.clone()) };
            // the method and target go into sd-server's request line as they are
            let Some(path) = proxy_target(p, &query).filter(|_| matches!(m, "GET" | "POST" | "DELETE")) else {
                return respond(&mut s, 400, "application/json", b"{\"error\":\"bad proxy request\"}", "");
            };
            let (alive, key, run) = with_sd(|sd| {
                sd.last = Instant::now();
                sd.left = None;
                (sd.phase == Phase::Running && alive(sd), sd.key.clone(), sd.start_gen)
            });
            if !alive {
                return respond(&mut s, 503, "application/json", b"{\"error\":\"the image server isn't running\"}", "");
            }
            let body = (!req.body.is_empty()).then(|| req.text());
            let r = sd_call(&key, m, &path, body.as_deref(), Duration::from_secs(120));
            // a submitted job is remembered, so the idle and leave stops wait for it; and the
            // call counts as use when it ends too (a long one must not look idle)
            let job = match (&r, m) {
                (Ok((200..=299, b)), "POST") => submitted_job(b),
                _ => None,
            };
            with_sd(|sd| {
                sd.last = Instant::now();
                if let Some(id) = job {
                    if sd.jobs.len() >= MAX_JOBS {
                        sd.jobs.remove(0);
                    }
                    sd.jobs.push(JobRec::new(id, run));
                }
            });
            match r {
                Ok((code, b)) => {
                    if poll && code == 200 && flags().autosave {
                        if let Some(id) = p.strip_prefix("/sd/sdcpp/v1/jobs/").filter(|i| safe_name(i)) {
                            if job_completed(&b) {
                                store_polled(id, &b);
                            }
                        }
                    }
                    let cut = if code == 200 && (since.is_some() || brief) { elide_job(&b, since.as_deref(), brief) } else { None };
                    respond(&mut s, code, "application/json", cut.as_deref().unwrap_or(&b).as_bytes(), "")
                }
                Err(e) => respond(&mut s, 503, "application/json", format!("{{\"error\":{}}}", json::quote(&e)).as_bytes(), ""),
            }
        }
        _ => respond(&mut s, 404, "text/plain", b"not found", ""),
    }
}

pub fn serve() {
    let r = root();
    let _ = std::fs::create_dir_all(r.join("sessions"));
    let listener = match TcpListener::bind(("127.0.0.1", UI_PORT)) {
        Ok(l) => l,
        Err(_) => return, // another copy already serves the page
    };
    let token = random_hex(16);
    let _ = write_atomic(&r.join("token.js"), format!("window.__kitImagesToken={};\n", json::quote(&token)).as_bytes());
    write_sessions_js();
    log(&format!("Images server on http://127.0.0.1:{UI_PORT}"));
    std::thread::spawn(idle_loop);
    // Lightweight 1 s hardware tok/s ticker -> agents\gpu.js so Bionic's Agents panel always
    // shows exact llama-server tg_3s (even when 0 helper agents are running and only Lead works).
    // The same file says which model is loaded (and its slots and KV pool), asked of the model server every 5th tick
    // (about a second at most when the server is off or stuck), and is rewritten at least every 15 s so the panel can
    // tell a quiet kit from a gone one. loadedModel is "" when the server says no model is loaded, and null when it
    // doesn't answer (not known: the panel then assumes the old 4 slots and a loaded model). The agents tool reads
    // these numbers back (agents::limits), so its helper limit follows the model.
    std::thread::spawn(|| {
        let dir = crate::data_dir().join("agents");
        let path = dir.join("gpu.js");
        let mut last_key = (0u32, 0usize, 0u64, 0u32, 0u64, 0u32);
        let mut last_model: Option<crate::agents::ModelStatus> = None;
        let mut last_write = Instant::now() - Duration::from_secs(60);
        let (mut watch, mut model) = (crate::agents::ModelWatch::default(), None);
        // the token counter (crate::meter): today's generated tokens, saved in agents\tokens.json; `slog` = the
        // llama-server log it follows (re-found every 10 s, its size read every second); `bport` = Basalt's port
        // while it is the model server, and `btps` its live decode rate (asked every second only while it decodes)
        let meter_path = dir.join("tokens.json");
        let mut meter = crate::meter::Meter::load(std::fs::read_to_string(&meter_path).ok().as_deref(), crate::meter::day_of(&crate::sys::local_time()));
        let (mut slog, mut bport, mut btps, mut brun) = (None::<std::path::PathBuf>, None::<u16>, 0.0f32, 0u32);
        // The gate (`kit --basalt`, its own process): what Bionic's external Basalt entry will run, known while Basalt
        // is stopped too, so the panel shows that backend's slots instead of nothing. `gate_part` is its piece of
        // gpu.js ("" = no gate, or a llama.cpp model is loaded and wins), `gname` Bionic's name for the entry (cached
        // per gate model, re-read every minute), `ceiling` Basalt's elastic KV pool as last seen running.
        // KIT_AGENTS_FIXED=1: no gate poll, and gpu.js says "fixed" so the panel keeps its old fixed numbers.
        let (fixed, gport) = (crate::agents::agents_fixed(), crate::basalt::gate_port());
        let (mut gate_part, mut last_gate_part, mut gname, mut ceiling) = (String::new(), String::new(), None::<(String, String)>, 0u64);
        for tick in 0u32.. {
            std::thread::sleep(Duration::from_secs(1));
            if tick % 5 == 0 {
                // every poll: the Basalt switch file can appear or go while kit runs (a file check), and a
                // Basalt that stops answering sends the poll back to Bionic's server (port() asks /props, kept 2-3 s)
                model = watch.poll(crate::agents::port());
                bport = crate::basalt::port().filter(|_| model.as_ref().is_some_and(|m| m.basalt.is_some()));
                if let Some(c) = model.as_ref().and_then(|m| m.basalt.as_ref()).map(|b| b.kv.ceiling).filter(|&c| c > 0) {
                    ceiling = c;
                }
                // one quick GET on the same 5 s beat, skipped while a llama.cpp model is loaded (a closed port refuses at once)
                let llama = model.as_ref().is_some_and(|m| !m.id.is_empty() && m.basalt.is_none());
                gate_part = match (!fixed && !llama).then(|| crate::basalt::gate_status(gport)).flatten() {
                    Some(g) => {
                        if tick % 60 == 0 || gname.as_ref().is_none_or(|n| n.0 != g.model) {
                            gname = Some((g.model.clone(), crate::agents::external_name(gport, &g.model).unwrap_or_default()));
                        }
                        let lead = crate::basalt::switch().is_none_or(|s| s.lead);
                        crate::agents::gate_js(&g, gname.as_ref().map_or("", |n| n.1.as_str()), ceiling, lead)
                    }
                    None => String::new(),
                };
            }
            let (tps, slots) = crate::agents::read_gpu_tps();
            let tokens = if tps > 0.1 { crate::agents::read_lead_slot_tokens() } else { 0 };
            meter.roll(crate::meter::day_of(&crate::sys::local_time()));
            if tick % 10 == 0 || slog.is_none() {
                slog = crate::agents::newest_server_log();
            }
            if let Some((p, len)) = slog.as_deref().and_then(|p| std::fs::metadata(p).ok().map(|m| (p, m.len()))) {
                meter.llama(p, len);
            }
            btps = 0.0_f32.max(match bport {
                // idle: one small GET every 5 s; decoding: every second, so the rate is live
                Some(p) if tick % 5 == 0 || btps > 0.1 => match crate::basalt::generation(p) {
                    Some(g) => {
                        meter.basalt(model.as_ref().map_or("", |m| m.id.as_str()), g.written);
                        brun = g.running;
                        g.tok_s
                    }
                    None => {
                        meter.basalt_gone();
                        brun = 0;
                        0.0
                    }
                },
                Some(_) => btps,
                None => {
                    meter.basalt_gone();
                    brun = 0;
                    0.0
                }
            });
            if let Some(body) = meter.take_save() {
                let _ = std::fs::create_dir_all(&dir);
                if write_atomic(&meter_path, body.as_bytes()).is_err() {
                    meter.save_failed(); // try again next second
                }
            }
            let key = ((tps * 10.0).round() as u32, slots, tokens / 512, (btps * 10.0).round() as u32, meter.today, brun);
            let busy = tps > 0.1 || btps > 0.1;
            if key != last_key || model != last_model || gate_part != last_gate_part || (busy && last_write.elapsed() >= Duration::from_secs(4)) || last_write.elapsed() >= Duration::from_secs(15) {
                let _ = std::fs::create_dir_all(&dir);
                let (id, parallel, pool) = match &model {
                    Some(m) => (json::quote(&m.id), m.parallel, m.pool),
                    None => ("null".to_string(), 0, 0),
                };
                // a Basalt server adds its engine, context, KV pool and lead flag (empty for llama.cpp)
                let extra = model.as_ref().map(crate::agents::gpu_js_extra).unwrap_or_default();
                let body = format!(
                    "window.__kitGpu = {{\"tps\":{:.1},\"slots\":{},\"tokens\":{},\"updated\":{},\"loadedModel\":{},\"parallel\":{},\"pool\":{},\"btps\":{:.1},\"brun\":{},\"today\":{}{}{}{}}};\n",
                    tps,
                    slots,
                    tokens,
                    now_ms(),
                    id,
                    parallel,
                    pool,
                    btps,
                    brun,
                    meter.today,
                    extra,
                    gate_part,
                    if fixed { ",\"fixed\":true" } else { "" }
                );
                let _ = write_atomic(&path, body.as_bytes());
                last_gate_part.clone_from(&gate_part);
                last_key = key;
                last_model.clone_from(&model); // only when a file is written, not on every tick
                last_write = Instant::now();
            }
        }
    });
    if !flags().accept {
        for conn in listener.incoming().flatten() {
            let t = token.clone();
            std::thread::spawn(move || handle(conn, &t));
        }
        return;
    }
    // One thread per connection, at most MAX_CONNS at once. An accept error (no sockets or
    // memory left) must not spin this loop at 100% of a core: wait a moment and try again.
    static CONNS: AtomicUsize = AtomicUsize::new(0);
    loop {
        let mut conn = match listener.accept() {
            Ok((c, _)) => c,
            Err(_) => {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
        };
        if !take_slot(&CONNS, MAX_CONNS) {
            let _ = conn.set_write_timeout(Some(Duration::from_secs(1)));
            respond(&mut conn, 503, "text/plain", b"too many connections", "Retry-After: 1\r\n");
            continue;
        }
        let (t, slot) = (token.clone(), Slot(&CONNS));
        // a failed spawn drops the closure, and with it the slot
        if std::thread::Builder::new().spawn(move || {
            let _slot = slot;
            handle(conn, &t)
        }).is_err() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Takes one of `max` connection slots; false if all are taken.
fn take_slot(n: &AtomicUsize, max: usize) -> bool {
    n.try_update(Ordering::AcqRel, Ordering::Acquire, |c| (c < max).then_some(c + 1)).is_ok()
}

/// A taken connection slot, given back when dropped (also when the handler panics).
struct Slot(&'static AtomicUsize);
impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_round_trip() {
        assert_eq!(b64_decode("aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
        assert_eq!(b64_decode("YQ==").unwrap(), b"a");
        assert!(b64_decode("a*b").is_err());
    }

    #[test]
    fn names_and_urls() {
        assert!(safe_name("20261211-213400-ab12"));
        assert!(!safe_name("../x") && !safe_name("a/b") && !safe_name(".hidden") && !safe_name(""));
        assert_eq!(url_decode("a%20b+c%2F"), "a b c/");
        assert_eq!(url_decode("100%"), "100%");
    }

    #[test]
    fn proxy_paths() {
        assert!(proxy_path_ok("/sd/sdcpp/v1/jobs/ab-12_3/cancel"));
        for bad in ["/sd/sdcpp/v1/../../sdapi/v1/txt2img", "/sd/sdcpp/v1/x HTTP/1.1\r\nX-Api-Key: k", "/sd/sdcpp/v1/a?b", "/sd/sdcpp/v1/a%2e%2e", "/sd/sdcpp/v1/a\\b"] {
            assert!(!proxy_path_ok(bad), "{bad}");
        }
    }

    #[test]
    fn proxy_targets() {
        // the path arrives URL-decoded, so %0d%0a is a real CR LF by then
        assert_eq!(proxy_target(&url_decode("/sd/sdcpp/v1/jobs/abc%0d%0aX-Injected:1"), ""), None);
        assert_eq!(proxy_target("/sd/sdcpp/v1/../../etc", ""), None);
        assert_eq!(proxy_target("/sd/sdcpp/v1/capabilities", "token=abc").as_deref(), Some("/sdcpp/v1/capabilities"));
        assert_eq!(proxy_target("/sd/sdcpp/v1/jobs/j1", "token=abc&x=1&y=2").as_deref(), Some("/sdcpp/v1/jobs/j1?x=1&y=2"));
        assert_eq!(proxy_target("/sd/sdcpp/v1/jobs/j1", "x=1\nX: y"), None);
        assert_eq!(proxy_target("/sd/other", ""), None);
    }

    #[test]
    fn query_token_only_where_needed() {
        assert!(query_token_ok("GET", "/media/s/0001.png") && query_token_ok("GET", "/sidebar.js") && query_token_ok("POST", "/api/leave"));
        assert!(!query_token_ok("POST", "/api/stop") && !query_token_ok("GET", "/api/state") && !query_token_ok("POST", "/sd/sdcpp/v1/img_gen"));
        assert!(same(b"abc", b"abc") && !same(b"abc", b"abd") && !same(b"abc", b"ab"));
        let req = |m: &str, p: &str, q: &str, h: Option<&str>| Req {
            method: m.into(),
            path: p.into(),
            query: q.into(),
            headers: h.map(|t| vec![("X-Kit-Token".to_string(), t.to_string())]).unwrap_or_default(),
            body: Vec::new(),
        };
        assert!(!req("POST", "/api/stop", "token=t", None).authorized("t"));
        assert!(req("POST", "/api/stop", "", Some("t")).authorized("t"));
        assert!(req("GET", "/media/a/b.png", "token=t", None).authorized("t"));
    }

    #[test]
    fn request_bodies() {
        let short = b"POST /api/save HTTP/1.1\r\nContent-Length: 100\r\n\r\n0123456789";
        assert!(matches!(read_req(&mut &short[..], "t"), Err((400, _))));
        let chunked = b"POST /api/save HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n";
        assert!(matches!(read_req(&mut &chunked[..], "t"), Err((501, _))));
        let big = b"POST /api/save HTTP/1.1\r\nContent-Length: 100000\r\n\r\n";
        assert!(matches!(read_req(&mut &big[..], "t"), Err((413, _))));
        let ok = b"POST /api/save?x=1 HTTP/1.1\r\nX-Kit-Token: t\r\nContent-Length: 5\r\n\r\nhello";
        let r = read_req(&mut &ok[..], "t").unwrap();
        assert_eq!((r.path.as_str(), r.query.as_str(), r.body.as_slice()), ("/api/save", "x=1", &b"hello"[..]));
    }

    #[test]
    fn registry_is_always_json() {
        assert_eq!(registry_json(Some("{\"models\":[1]}\n")), "{\"models\":[1]}");
        assert_eq!(registry_json(None), "{\"models\":[]}");
        let bad = registry_json(Some("{\"models\":[1,]}"));
        assert!(json::parse(&bad).unwrap().get("error").is_some());
    }

    #[test]
    fn start_and_stop_steps() {
        use Phase::*;
        assert_eq!(start_step(Stopped, false, false, true), StartStep::Start);
        assert_eq!(start_step(Starting, false, true, true), StartStep::Wait); // a second /api/start waits
        assert_eq!(start_step(Stopping, true, true, true), StartStep::Wait);
        assert_eq!(start_step(Running, true, true, true), StartStep::Ready);
        assert_eq!(start_step(Running, true, false, true), StartStep::Switch);
        assert_eq!(start_step(Running, false, true, true), StartStep::Start); // it exited
        assert_eq!(stop_step(Starting, false), StopStep::CancelStart);
        assert_eq!(stop_step(Stopping, false), StopStep::Wait);
        assert_eq!(stop_step(Running, false), StopStep::Stop);
        assert_eq!(stop_step(Stopped, true), StopStep::Stop);
        assert_eq!(stop_step(Stopped, false), StopStep::Done);
    }

    #[test]
    fn idle_reasons() {
        use Phase::*;
        let s = Duration::from_secs;
        assert_eq!(idle_reason(Running, true, false, Some(s(20)), s(1)), Some("you left the Images page"));
        assert_eq!(idle_reason(Running, true, false, Some(s(5)), s(1)), None);
        assert_eq!(idle_reason(Running, true, false, None, s(301)), Some("idle 5 minutes"));
        assert_eq!(idle_reason(Running, false, true, None, s(1)), Some("it exited"));
        assert_eq!(idle_reason(Starting, false, true, Some(s(60)), s(600)), None); // never mid-start
        assert_eq!(idle_reason(Stopped, false, true, None, s(1)), Some("loading the chat model back"));
        assert_eq!(idle_reason(Stopped, false, false, None, s(600)), None);
    }

    #[test]
    fn job_status() {
        assert!(job_active(r#"{"id":"j1","kind":"img_gen","status": "generating","progress":{"stage":"sampling"}}"#));
        assert!(job_active(r#"{"id":"j1","status":"queued","queue_position":2}"#));
        assert!(!job_active(r#"{"id":"j1","status":"completed","result":{"images":[]}}"#));
        assert!(!job_active(r#"{"error":"not found"}"#));
        assert_eq!(submitted_job(r#"{"id":"job_01HTX","kind":"img_gen","status":"queued","poll_url":"/sdcpp/v1/jobs/job_01HTX"}"#).as_deref(), Some("job_01HTX"));
        assert_eq!(submitted_job(r#"{"id":"../x","poll_url":"/"}"#), None);
        assert_eq!(submitted_job(r#"{"id":"j1"}"#), None);
    }

    #[test]
    fn atomic_write_temp_names() {
        let dir = std::env::temp_dir().join(format!("kit-images-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("0001.png");
        write_atomic(&f, b"a").unwrap();
        write_atomic(&dir.join("0001.jpg"), b"b").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"a");
        // no temp left behind, also after a failed rename (the target is a folder)
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        assert!(write_atomic(&dir.join("sub"), b"c").is_err());
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).collect();
        assert!(left.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn job_limits_layout() {
        assert_eq!(std::mem::size_of::<JobLimits>(), 144);
    }

    // ---------- SD-1: autosave, dedupe, heartbeat ----------

    #[test]
    fn heartbeat_rule() {
        let s = Duration::from_secs;
        // old rule: 20 minutes since the submit, progress or not
        assert!(!job_expired(true, s(19 * 60), s(99_999)));
        assert!(job_expired(true, s(21 * 60), s(0)));
        // new rule: 10 minutes without a change, or 90 minutes in all
        assert!(!job_expired(false, s(60 * 60), s(9 * 60))); // a long job that moves is fine
        assert!(job_expired(false, s(30 * 60), s(11 * 60)));
        assert!(!job_expired(false, s(89 * 60), s(0)));
        assert!(job_expired(false, s(91 * 60), s(0)));
        // a 193-frame Wan clip took 16.3 minutes (inside the old cap); one 25 minutes long that
        // keeps moving is killed by the old rule and left alone by the new one
        assert!(!job_expired(true, s(980), s(0)) && !job_expired(false, s(980), s(30)));
        assert!(job_expired(true, s(1500), s(30)) && !job_expired(false, s(1500), s(30)));
    }

    #[test]
    fn beat_quiet_clock() {
        let s = Duration::from_secs;
        let t0 = Instant::now();
        // looked at every 5 s, nothing changes: quiet grows from the first look
        let mut b = Beat::new(t0);
        for i in 1..=140u64 {
            b.note(7, t0 + s(5 * i));
        }
        assert_eq!(b.quiet(t0 + s(700)), s(695));
        assert!(job_expired(false, s(700), b.quiet(t0 + s(700))));
        // a change restarts it
        let mut b = Beat::new(t0);
        for i in 1..=140u64 {
            b.note(if i < 80 { 7 } else { 8 }, t0 + s(5 * i));
        }
        assert_eq!(b.quiet(t0 + s(700)), s(300));
        assert!(!job_expired(false, s(700), b.quiet(t0 + s(700))));
        // a gap in the looking (the page watched, then left) restarts it too
        let mut b = Beat::new(t0);
        b.note(7, t0 + s(5));
        b.note(7, t0 + s(900));
        assert_eq!(b.quiet(t0 + s(900)), s(0));
        // no answer at all is not "no progress": the server may be in a long blocking stage that
        // answers no HTTP. Every unanswered look restarts the clock, so 10+ minutes of silence
        // don't drop the job; only the ceiling does
        let mut b = Beat::new(t0);
        b.note(7, t0 + s(5));
        for i in 2..=130u64 {
            b.miss(t0 + s(5 * i));
        }
        assert_eq!(b.quiet(t0 + s(650)), s(0));
        assert!(!job_expired(false, s(650), b.quiet(t0 + s(650))));
        assert!(!job_expired(false, s(60 * 60), b.quiet(t0 + s(650))), "an hour in, still waiting");
        assert!(job_expired(false, s(91 * 60), b.quiet(t0 + s(650))), "but never past the ceiling");
        // the old rule (20 minutes since the submit) ignores the clock either way
        assert!(!job_expired(true, s(650), b.quiet(t0 + s(650))) && job_expired(true, s(21 * 60), b.quiet(t0 + s(650))));
        // the server answers again with the same progress: the 10 minutes count from the last
        // unanswered look, not from before the silence
        b.note(7, t0 + s(655));
        assert_eq!(b.quiet(t0 + s(655)), s(5));
        assert!(!job_expired(false, s(655), b.quiet(t0 + s(655))));
        for i in 132..=260u64 {
            b.note(7, t0 + s(5 * i));
        }
        assert_eq!(b.quiet(t0 + s(1300)), s(650));
        assert!(job_expired(false, s(1300), b.quiet(t0 + s(1300))), "10 minutes of answers with no change still expires");
    }

    #[test]
    fn progress_signature_ignores_elapsed_time() {
        let a = r#"{"id":"j","status":"generating","preview":{"b64_json":"AAAA","pass":1,"step":2},"progress":{"stage":"sampling","detail":"","pass":1,"completed":3,"total":9,"unit":"steps","stage_elapsed_ms":1200,"elapsed_ms":5000},"queue_position":0}"#;
        let ticked = a.replace("1200", "1700").replace("5000", "5500");
        assert_eq!(progress_sig(a), progress_sig(&ticked));
        assert_ne!(progress_sig(a), progress_sig(&a.replace("\"completed\":3", "\"completed\":4")));
        assert_ne!(progress_sig(a), progress_sig(&a.replace("sampling", "vae_decode")));
        assert_ne!(progress_sig(a), progress_sig(&a.replace("\"queue_position\":0", "\"queue_position\":1")));
        assert_ne!(progress_sig(a), progress_sig(&a.replace("generating", "completed")));
        // member order doesn't matter for finding it, and null counts are values too
        let b = r#"{"progress":{"stage":"conditioning","completed":null,"total":null,"elapsed_ms":9},"status":"generating"}"#;
        assert_ne!(progress_sig(b), progress_sig(&b.replace("conditioning", "preparing")));
        assert_ne!(progress_sig(b), 0);
        assert_ne!(progress_sig("{}"), 0);
    }

    #[test]
    fn dedupe_by_job_id_and_sd_run() {
        let s = json::parse(r#"{"id":"s1","items":[{"file":"0001.png","job":"job_a","sdrun":1765540000000},{"file":"0002.webm","job":"job_b","sdrun":1765540000000},{"file":"0003.png"},{"file":"0004.png","job":"job_c"}]}"#).unwrap();
        let run = 1_765_540_000_000u64;
        assert_eq!(stored_item(&s, "job_b", run).and_then(|i| i.get("file")).and_then(Json::str), Some("0002.webm"));
        assert!(stored_item(&s, "job_x", run).is_none());
        // sd-server started again and issued job_a again: the old run's item is not this job
        assert!(stored_item(&s, "job_a", run + 1).is_none());
        assert!(stored_item(&s, "job_a", 0).is_none());
        // an item stored with no run recorded never matches (a lost render is worse than a duplicate)
        assert!(stored_item(&s, "job_c", run).is_none() && stored_item(&s, "job_c", 0).is_none());
        assert!(stored_item(&json::parse(r#"{"id":"s2","items":[]}"#).unwrap(), "job_a", run).is_none());
        assert!(stored_item(&json::parse(r#"{"id":"s3"}"#).unwrap(), "job_a", run).is_none());
        // the same job id in two runs lives side by side, each found by its own run
        let two = json::parse(r#"{"id":"s4","items":[{"file":"0001.png","job":"job_1","sdrun":100},{"file":"0002.png","job":"job_1","sdrun":200}]}"#).unwrap();
        assert_eq!(stored_item(&two, "job_1", 100).and_then(|i| i.get("file")).and_then(Json::str), Some("0001.png"));
        assert_eq!(stored_item(&two, "job_1", 200).and_then(|i| i.get("file")).and_then(Json::str), Some("0002.png"));
        assert!(stored_item(&two, "job_1", 300).is_none());
        // the run survives the JSON round trip exactly (a millisecond clock plus a count fits an f64)
        let item = json::parse(&json::write(&Json::Obj(vec![("job".into(), Json::Str("j".into())), ("sdrun".into(), Json::Num((run + 3) as f64))]))).unwrap();
        assert_eq!(item.get("sdrun").and_then(Json::num), Some((run + 3) as f64));
        // each start of sd-server counts up from a clock-based value: kit restarts differ too
        assert!(with_sd(|sd| sd.start_gen) > 1_700_000_000_000);
    }

    #[test]
    fn registering_a_job_item() {
        let run = with_sd(|sd| sd.start_gen);
        with_sd(|sd| sd.jobs.push(JobRec::new("job_reg_test".into(), run)));
        let ok = register_job(r#"{"job":"job_reg_test","session":"20261212-101500-ab12","item":{"prompt":"a \"cat\"","seed":5}}"#);
        assert!(ok.is_ok(), "{ok:?}");
        let saved = with_sd(|sd| sd.jobs.iter().find(|r| r.id == "job_reg_test").and_then(|r| r.save.clone()));
        let (session, item) = saved.unwrap();
        assert_eq!(session, "20261212-101500-ab12");
        assert_eq!(json::parse(&item).unwrap().get("prompt").and_then(Json::str), Some("a \"cat\""));
        assert!(register_job(r#"{"job":"../x","session":"s","item":{}}"#).is_err());
        assert!(register_job(r#"{"job":"job_reg_test","session":"a/b","item":{}}"#).is_err());
        assert!(register_job(r#"{"job":"job_reg_test","session":"s","item":"no"}"#).is_err());
        assert!(register_job(r#"{"job":"job_nobody","session":"s","item":{}}"#).is_err());
        with_sd(|sd| sd.jobs.retain(|r| r.id != "job_reg_test"));
    }

    #[test]
    fn job_status_scan() {
        let big = "A".repeat(100_000);
        let done = format!(r#"{{"id":"j","preview":null,"result":{{"b64_json":"{big}"}},"status":"completed"}}"#);
        // (this module's own `job_status` test hides the function: name it with its path)
        assert_eq!(super::job_status(&done), Some("completed"));
        assert!(job_completed(&done) && !job_active(&done));
        let run = format!(r#"{{"status" : "generating","preview":{{"b64_json":"{big}","pass":1,"step":1}}}}"#);
        assert!(!job_completed(&run) && job_active(&run));
        assert_eq!(super::job_status(r#"{"id":"j"}"#), None);
    }

    // ---------- IM-1 / IM-2: not sending what the page has or ignores ----------

    #[test]
    fn string_ends() {
        assert_eq!(str_close(r#"x"abc"y"#, 1), Some(5));
        assert_eq!(str_close(r#""a\"b" "#, 0), Some(5)); // an escaped quote doesn't end it
        assert_eq!(str_close(r#""a\\" "#, 0), Some(4)); // an escaped backslash does not escape the quote
        assert_eq!(str_close(r#""open"#, 0), None);
        assert_eq!(skip_value(r#"{"a":[1,{"b":"}"}],"c":2},3"#, 0), Some(r#"{"a":[1,{"b":"}"}],"c":2}"#.len()));
        assert_eq!(skip_value("12.5,3", 0), Some(4));
    }

    #[test]
    fn elides_the_preview_the_page_has() {
        let job = |pv: &str, res: &str| format!(r#"{{"id":"j1","kind":"img_gen","status":"generating","preview":{pv},"progress":{{"stage":"sampling","completed":3,"total":9}},"result":{res}}}"#);
        let pv = r#"{"pass":1,"step":3,"total_steps":9,"b64_json":"iVBO/Rw0+KGg=="}"#;
        let body = job(pv, "null");
        // the frame the page has: blanked, and the rest untouched
        let cut = elide_job(&body, Some("1:3"), false).unwrap();
        assert_eq!(cut, body.replace("iVBO/Rw0+KGg==", ""));
        let j = json::parse(&cut).unwrap();
        assert_eq!(j.get("preview").and_then(|p| p.get("b64_json")).and_then(Json::str), Some(""));
        assert_eq!(j.get("preview").and_then(|p| p.get("step")).and_then(Json::num), Some(3.0));
        // a new frame, no hint, a hint for another frame, a bad hint: the answer goes as it is
        assert_eq!(elide_job(&body, Some("1:4"), false), None);
        assert_eq!(elide_job(&body, Some("2:3"), false), None);
        assert_eq!(elide_job(&body, None, false), None);
        assert_eq!(elide_job(&body, Some(""), false), None);
        // brief doesn't take a preview the page hasn't got
        assert_eq!(elide_job(&body, None, true), None);
        assert_eq!(elide_job(&body, Some("1:4"), true), None);
        // brief + a frame the page has
        assert_eq!(elide_job(&body, Some("1:3"), true).unwrap(), cut);
        // the base64 first in the preview, then the key
        let first = job(r#"{"b64_json":"AAAA","pass":2,"step":1}"#, "null");
        assert_eq!(elide_job(&first, Some("2:1"), false).unwrap(), first.replace("AAAA", ""));
        // no preview at all
        assert_eq!(elide_job(&job("null", "null"), Some("1:3"), true), None);
        // a preview without pass/step can't be matched: it is sent
        let odd = job(r#"{"b64_json":"AAAA"}"#, "null");
        assert_eq!(elide_job(&odd, Some("1:3"), false), None);
        assert_eq!(elide_job(&odd, None, true), None);
    }

    #[test]
    fn brief_drops_the_result() {
        let pv = r#"{"pass":1,"step":9,"total_steps":9,"b64_json":"PREVIEW=="}"#;
        // an image (the base64 in an array), in the order sd-server's docs show...
        let img = format!(r#"{{"id":"j","status":"completed","preview":{pv},"result":{{"output_format":"png","images":[{{"index":0,"b64_json":"iVBORw0KGgoAAA"}},{{"index":1,"b64_json":"SECOND"}}]}},"error":null}}"#);
        let cut = elide_job(&img, None, true).unwrap();
        assert_eq!(cut, img.replace("iVBORw0KGgoAAA", "").replace("SECOND", ""));
        assert!(cut.contains("PREVIEW==")); // the preview is the page's call, not brief's
        assert_eq!(json::parse(&cut).unwrap().get("status").and_then(Json::str), Some("completed"));
        // ... a clip, with the result before the preview (sorted keys)
        let vid = format!(r#"{{"error":null,"id":"j","preview":{pv},"result":{{"b64_json":"GkXfo59C","fps":16,"frame_count":33,"output_format":"webm"}},"status":"completed"}}"#);
        let cut = elide_job(&vid, None, true).unwrap();
        assert_eq!(cut, vid.replace("GkXfo59C", ""));
        // result first, then the preview, both blanked when the page has the frame
        let both = format!(r#"{{"result":{{"b64_json":"GkXfo59C"}},"preview":{pv},"status":"completed"}}"#);
        assert_eq!(elide_job(&both, Some("1:9"), true).unwrap(), both.replace("GkXfo59C", "").replace("PREVIEW==", ""));
        // without brief a finished job goes whole
        assert_eq!(elide_job(&vid, None, false), None);
        // a failed job (no result) goes whole
        assert_eq!(elide_job(r#"{"status":"failed","result":null,"error":{"message":"b64_json"}}"#, None, true), None);
        // a base64 with an escaped slash still ends where it should
        let esc = r#"{"result":{"b64_json":"ab\/cd\"ef"},"status":"completed"}"#;
        assert_eq!(elide_job(esc, None, true).unwrap(), r#"{"result":{"b64_json":""},"status":"completed"}"#);
    }

    #[test]
    fn poll_hint_query() {
        assert_eq!(poll_hints("since=1%3A5&brief=1&token=abc&x=2"), (Some("1:5".to_string()), true, "token=abc&x=2".to_string()));
        assert_eq!(poll_hints("brief=1"), (None, true, String::new()));
        assert_eq!(poll_hints("since=&brief=0"), (None, false, String::new()));
        assert_eq!(poll_hints(""), (None, false, String::new()));
        assert_eq!(poll_hints("token=t"), (None, false, "token=t".to_string()));
        // what is left goes to sd-server without the hints
        assert_eq!(proxy_target("/sd/sdcpp/v1/jobs/j1", &poll_hints("since=1%3A5&brief=1&x=2&token=t").2).as_deref(), Some("/sdcpp/v1/jobs/j1?x=2"));
    }

    // ---------- SD-2 / SD-3 ----------

    #[test]
    fn game_decides_the_reload() {
        for st in [2, 3, 4] {
            assert_eq!(restore_step(true, Some(st), true), Restore::Game, "state {st}");
        }
        for st in [1, 5, 6, 7] {
            assert_eq!(restore_step(true, Some(st), true), Restore::Load, "state {st}");
        }
        assert_eq!(restore_step(true, None, true), Restore::Load); // a failed query never strands the model
        assert_eq!(restore_step(true, Some(3), false), Restore::Load); // KIT_IMAGES_GAMECHECK=0
        assert_eq!(restore_step(false, Some(3), true), Restore::BionicClosed);
        assert_eq!(restore_step(false, None, true), Restore::BionicClosed);
        let _ = user_state(); // the call itself must not crash, even without an interactive session
    }

    #[test]
    fn fullscreen_exempts_listed_foreground_apps() {
        let ex = vec!["bionic.exe".to_string(), "chrome.exe".to_string()];
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let (bionic, chrome, game) = (w("Bionic.exe"), w("chrome.exe"), w("eldenring.exe"));
        assert!(!fullscreen_blocks(Some(2), Some(&bionic), &ex), "Bionic in fullscreen is not a game");
        assert!(!fullscreen_blocks(Some(3), Some(&chrome), &ex), "a browser playing fullscreen video");
        assert!(fullscreen_blocks(Some(3), Some(&game), &ex));
        assert!(fullscreen_blocks(Some(2), None, &ex), "foreground unknown: still a game");
        assert!(fullscreen_blocks(Some(4), Some(&bionic), &ex), "presentation mode always defers");
        assert!(fullscreen_blocks(Some(2), Some(&bionic), &[]), "an empty list is the old rule");
        assert!(!fullscreen_blocks(Some(1), Some(&game), &ex) && !fullscreen_blocks(None, None, &ex));
        let _ = game_has_screen(&ex); // must not crash without an interactive session
    }

    #[test]
    fn the_default_exempt_list_covers_desktop_apps_for_state_2_only() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        let ex = fs_exempt_list(None, None);
        // Windows says QUNS_BUSY while these are maximized in front: not a game, any case
        for exe in ["claude.exe", "Claude.exe", "CLAUDE.EXE", "Bionic.exe", "LM Studio.exe", "Code.exe", "explorer.exe", "Discord.exe", "zen.exe", "Firefox.exe", "chrome.exe", "msedge.exe", "brave.exe", "opera.exe", "WindowsTerminal.exe", "powershell.exe", "conhost.exe"] {
            assert!(!fullscreen_blocks(Some(2), Some(&w(exe)), &ex), "{exe} in state 2");
        }
        // a game still blocks; so does an unknown foreground
        assert!(fullscreen_blocks(Some(2), Some(&w("eldenring.exe")), &ex));
        assert!(fullscreen_blocks(Some(2), None, &ex));
        // D3D exclusive fullscreen: only Bionic and the browsers stay exempt (as before); the new desktop apps block
        assert!(fullscreen_blocks(Some(3), Some(&w("claude.exe")), &ex) && fullscreen_blocks(Some(3), Some(&w("Code.exe")), &ex));
        assert!(!fullscreen_blocks(Some(3), Some(&w("Chrome.exe")), &ex) && !fullscreen_blocks(Some(3), Some(&w("bionic.exe")), &ex));
        // presentation mode: always
        assert!(fullscreen_blocks(Some(4), Some(&w("claude.exe")), &ex));
        // KIT_BASALT_FS_EXEMPT_EXTRA adds (trimmed, lowercased, no repeats); KIT_BASALT_FS_EXEMPT replaces or ("0") empties
        let more = fs_exempt_list(None, Some(" Obsidian.exe , claude.exe,,"));
        assert_eq!(more.len(), ex.len() + 1);
        assert!(!fullscreen_blocks(Some(2), Some(&w("obsidian.EXE")), &more));
        assert_eq!(fs_exempt_list(Some("a.exe,B.exe"), Some("c.exe")), ["a.exe", "b.exe", "c.exe"]);
        assert_eq!(fs_exempt_list(Some("0"), None), Vec::<String>::new());
        assert_eq!(fs_exempt_list(Some("0"), Some("x.exe")), ["x.exe"]);
        assert_eq!(fs_exempt_list(Some(""), None), ex);
    }

    #[test]
    fn restore_skips_what_the_user_loaded() {
        assert_eq!(back_step(None, true), Back::Load);
        assert_eq!(back_step(None, false), Back::Load);
        assert_eq!(back_step(Some(true), false), Back::Reload, "Images: an idle one loaded meanwhile is reloaded");
        assert_eq!(back_step(Some(true), true), Back::Skip, "the gate: loaded already, leave it");
        assert_eq!(back_step(Some(false), false), Back::Skip, "answering: leave it");
        assert_eq!(back_step(Some(false), true), Back::Skip);
    }

    #[test]
    fn the_gate_loads_nothing_back_while_a_llama_server_runs() {
        assert!(load_blocked(true, true));
        assert!(!load_blocked(true, false));
        assert!(!load_blocked(false, true), "Images: its own rules");
    }

    #[test]
    fn the_gpu_lock_is_one_holder_at_a_time() {
        let name = format!(r"Local\kit-gpu-handoff-test-{}", std::process::id());
        let held = gpu_lock(&name, Duration::from_millis(10)).unwrap().expect("made");
        let n2 = name.clone();
        // another thread (as another process would) can't take it while it is held
        let t = std::thread::spawn(move || gpu_lock(&n2, Duration::from_millis(100)).map(|l| l.is_some()));
        assert_eq!(t.join().unwrap(), Err(()));
        drop(held);
        let n3 = name.clone();
        let t = std::thread::spawn(move || gpu_lock(&n3, Duration::from_millis(100)).map(|l| l.is_some()));
        assert_eq!(t.join().unwrap(), Ok(true));
        // a thread that died holding it leaves it abandoned, which counts as free
        let n4 = name.clone();
        std::thread::spawn(move || std::mem::forget(gpu_lock(&n4, Duration::from_millis(10)).unwrap())).join().unwrap();
        assert!(gpu_lock(&name, Duration::from_millis(500)).unwrap().is_some());
    }

    fn wide(s: &str) -> [u16; 260] {
        let mut w = [0u16; 260];
        for (i, c) in s.encode_utf16().enumerate() {
            w[i] = c;
        }
        w
    }

    #[test]
    fn process_names() {
        assert!(wide_name_is(&wide("Bionic.exe"), "Bionic.exe"));
        assert!(wide_name_is(&wide("bionic.EXE"), "Bionic.exe"));
        assert!(wide_name_is(&wide("llama-server.exe"), "llama-server.exe"));
        assert!(!wide_name_is(&wide("Bionic.exe"), "Bionic.ex"));
        assert!(!wide_name_is(&wide("Bionic.ex"), "Bionic.exe"));
        assert!(!wide_name_is(&wide("xBionic.exe"), "Bionic.exe"));
        assert!(!wide_name_is(&wide(""), "Bionic.exe"));
        assert!(wide_name_is(&wide(""), ""));
        // a full buffer with no NUL still compares (260 wide chars)
        assert!(!wide_name_is(&[b'a' as u16; 260], "a"));
    }

    #[test]
    fn process_list_sees_this_process() {
        let me = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(running_toolhelp(&me), Some(true), "{me}");
        assert_eq!(running_toolhelp("no-such-process-for-kit-tests.exe"), Some(false));
        assert!(running(&me));
    }

    // ---------- accept loop ----------

    #[test]
    fn connection_slots() {
        static N: AtomicUsize = AtomicUsize::new(0);
        assert!(take_slot(&N, 2));
        let held = Slot(&N);
        assert!(take_slot(&N, 2));
        assert!(!take_slot(&N, 2)); // the third is refused
        drop(held); // a finished handler (or a panicked one) gives its slot back
        assert!(take_slot(&N, 2));
        assert_eq!(N.load(Ordering::Relaxed), 2);
    }

    /// `cargo test --release -- --ignored --nocapture bench_elision` : kit's cost on a 2 MB
    /// preview poll and a 28 MB finished-clip poll.
    #[test]
    #[ignore]
    fn bench_elision() {
        let pv = "A".repeat(2 << 20);
        let running = format!(r#"{{"id":"j","preview":{{"b64_json":"{pv}","pass":1,"step":3,"total_steps":9}},"progress":{{"stage":"sampling","completed":3,"total":9,"elapsed_ms":1}},"result":null,"status":"generating"}}"#);
        let clip = "A".repeat(28 << 20);
        let done = format!(r#"{{"id":"j","preview":null,"result":{{"b64_json":"{clip}","output_format":"webm"}},"status":"completed"}}"#);
        let time = |name: &str, runs: u32, f: &dyn Fn() -> usize| {
            let t = Instant::now();
            let mut n = 0;
            for _ in 0..runs {
                n += f();
            }
            println!("{name}: {:.3} ms per call ({n})", t.elapsed().as_secs_f64() * 1000.0 / runs as f64);
        };
        time("elide the preview the page has (2 MB)", 20, &|| elide_job(&running, Some("1:3"), true).map_or(0, |s| s.len()));
        time("progress_sig of a 2 MB running answer", 20, &|| progress_sig(&running) as usize & 1);
        time("job_active of a 2 MB running answer", 20, &|| job_active(&running) as usize);
        time("brief a 28 MB finished answer", 5, &|| elide_job(&done, None, true).map_or(0, |s| s.len()));
        time("json::parse of the 28 MB answer (what the page path pays)", 2, &|| json::parse(&done).map_or(0, |_| 1));
    }
}
