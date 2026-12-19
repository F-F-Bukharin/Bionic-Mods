//! pc and run, and running hidden child processes with a time limit. The few kernel32
//! functions used are declared here by hand.

use crate::{files::size, head_tail};
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const RUN_CAP_HEAD: usize = 4_000;
const RUN_CAP_TAIL: usize = 8_000;

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct SysTime {
    pub year: u16,
    pub month: u16,
    pub dow: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
    pub ms: u16,
}

#[repr(C)]
#[derive(Default)]
struct MemStatus {
    len: u32,
    load: u32,
    total_phys: u64,
    avail_phys: u64,
    total_page: u64,
    avail_page: u64,
    total_virt: u64,
    avail_virt: u64,
    avail_ext: u64,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(t: *mut SysTime);
    fn GetSystemTime(t: *mut SysTime);
    fn GlobalMemoryStatusEx(m: *mut MemStatus) -> i32;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetDiskFreeSpaceExW(root: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    fn GetTickCount64() -> u64;
}

pub fn local_time() -> SysTime {
    let mut t = SysTime::default();
    unsafe { GetLocalTime(&mut t) };
    t
}

/// What a child process printed, and how it ended.
pub struct Out {
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub timed_out: bool,
}

type Sink = Arc<(Mutex<Vec<u8>>, AtomicBool)>;

/// Reads a pipe into a shared buffer as it arrives (kept up to 4 MB), so the output is there
/// even if a grandchild keeps the pipe open after the process ends.
fn pump(mut r: impl Read + Send + 'static) -> Sink {
    let s: Sink = Arc::new((Mutex::new(Vec::new()), AtomicBool::new(false)));
    let s2 = s.clone();
    thread::spawn(move || {
        let mut chunk = [0u8; 8192];
        while let Ok(n) = r.read(&mut chunk) {
            if n == 0 {
                break;
            }
            if let Ok(mut v) = s2.0.lock() {
                if v.len() < 4 << 20 {
                    v.extend_from_slice(&chunk[..n]);
                }
            }
        }
        s2.1.store(true, Ordering::Release);
    });
    s
}

fn take(s: &Sink, wait_until: Instant) -> Vec<u8> {
    while !s.1.load(Ordering::Acquire) && Instant::now() < wait_until {
        thread::sleep(Duration::from_millis(10));
    }
    s.0.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default()
}

/// Starts a program with no window and stdin closed; its output is pumped into the two sinks.
fn launch(exe: &str, args: &[&str], cwd: Option<&Path>) -> Result<(std::process::Child, Sink, Sink), String> {
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(CREATE_NO_WINDOW);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    let mut child = cmd.spawn().map_err(|e| format!("couldn't start {exe}: {e}"))?;
    let (Some(so), Some(se)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return Err("no output pipes".into());
    };
    Ok((child, pump(so), pump(se)))
}

/// Waits for `child` at most `limit`; past it the whole process tree is stopped. (exit code, timed out).
fn wait_limit(child: &mut std::process::Child, limit: Duration) -> Result<(Option<i32>, bool), String> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return Ok((s.code(), false)),
            Ok(None) => {}
            Err(e) => return Err(e.to_string()),
        }
        if start.elapsed() >= limit {
            let _ = Command::new("taskkill")
                .args(["/T", "/F", "/PID", &child.id().to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            let _ = child.kill();
            return Ok((child.wait().ok().and_then(|s| s.code()), true));
        }
        thread::sleep(Duration::from_millis(15));
    }
}

/// Runs a program with no window, stdin closed, for at most `limit`; on time-out the whole
/// process tree is stopped.
pub fn exec(exe: &str, args: &[&str], cwd: Option<&Path>, limit: Duration) -> Result<Out, String> {
    let (mut child, so, se) = launch(exe, args, cwd)?;
    let (code, timed_out) = wait_limit(&mut child, limit)?;
    let until = Instant::now() + Duration::from_secs(1);
    Ok(Out { code, stdout: take(&so, until), stderr: take(&se, until), timed_out })
}

fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        o.push(T[(n >> 18) as usize & 63] as char);
        o.push(T[(n >> 12) as usize & 63] as char);
        o.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        o.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    o
}

/// The folder a `run` starts in, checked.
fn run_dir(folder: Option<&str>) -> Result<Option<std::path::PathBuf>, String> {
    let dir = folder.map(crate::files::clean_path);
    match &dir {
        Some(d) if !d.is_dir() => Err(format!("{} isn't a folder", d.display())),
        _ => Ok(dir),
    }
}

/// `command` as powershell.exe's -EncodedCommand, so no quoting can break it.
fn ps_encoded(command: &str) -> String {
    // errors become plain lines in order with the output (PowerShell would send them to
    // stderr as CLIXML); a native program's stderr lines pass through unlabelled
    let script = format!(
        "$ProgressPreference='SilentlyContinue'\n[Console]::OutputEncoding=[Text.Encoding]::UTF8\n$global:LASTEXITCODE=0\n\
         try {{ & {{\n{command}\n}} 2>&1 | ForEach-Object {{ if ($_ -is [System.Management.Automation.ErrorRecord]) {{ \
         if ($_.FullyQualifiedErrorId -like 'NativeCommandError*') {{ $_.Exception.Message }} else {{ 'ERROR: ' + $_.Exception.Message }} }} else {{ $_ }} }} \
         | Out-String -Width 200 -Stream }} catch {{ 'ERROR: ' + $_.Exception.Message; exit 1 }}\nexit $LASTEXITCODE"
    );
    let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64(&utf16)
}

const PS_ARGS: [&str; 7] = ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-OutputFormat", "Text", "-EncodedCommand"];

/// What `run` answers: `head`, then the output (its middle cut when long) with the errors after it.
fn run_text(head: &str, stdout: &[u8], stderr: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(stdout).trim_end().to_string();
    let err = clixml(&String::from_utf8_lossy(stderr));
    let err = err.trim();
    if !err.is_empty() {
        text.push_str("\n[errors]\n");
        text.push_str(err);
    }
    let body = head_tail(text.trim(), RUN_CAP_HEAD, RUN_CAP_TAIL);
    if body.is_empty() { format!("{head}, no output") } else { format!("{head}\n{body}") }
}

fn end_head(code: Option<i32>, timed_out: bool, seconds: usize) -> String {
    if timed_out { format!("stopped after {seconds} s (time limit)") } else { format!("exit code {}", code.map_or("?".into(), |c| c.to_string())) }
}

/// The `run` tool: a PowerShell command, waited for.
pub fn run(command: &str, folder: Option<&str>, seconds: usize) -> Result<String, String> {
    let dir = run_dir(folder)?;
    let enc = ps_encoded(command);
    let mut args = PS_ARGS.to_vec();
    args.push(&enc);
    let o = exec("powershell.exe", &args, dir.as_deref(), Duration::from_secs(seconds as u64))?;
    Ok(run_text(&end_head(o.code, o.timed_out, seconds), &o.stdout, &o.stderr))
}

/// A `run` that outlives its tool call (the lead's client gives a call about a minute): the command keeps going on
/// its own thread, and its output is handed out in parts.
struct Job {
    id: u64,
    so: Sink,
    se: Sink,
    /// (exit code, timed out) once it ended
    end: Arc<Mutex<Option<(Option<i32>, bool)>>>,
    seconds: usize,
    started: Instant,
    /// bytes of stdout already handed out
    sent: usize,
}

/// How long one `run` call waits on a background job before answering with the output so far.
pub const JOB_WAIT: Duration = Duration::from_secs(50);
const MAX_JOBS: usize = 8;

fn jobs() -> &'static Mutex<Vec<Job>> {
    static J: Mutex<Vec<Job>> = Mutex::new(Vec::new());
    &J
}

/// `run` as a background job: starts the command, waits up to `wait` for it, and answers with its result or, when
/// it is still going, the output so far and the job id to ask again with.
pub fn run_job(command: &str, folder: Option<&str>, seconds: usize, wait: Duration) -> Result<String, String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let dir = run_dir(folder)?;
    if jobs().lock().map_err(|_| "jobs state poisoned")?.len() >= MAX_JOBS {
        return Err(format!("{MAX_JOBS} background jobs are still running or unread: call run with job=<id> to collect one first"));
    }
    let enc = ps_encoded(command);
    let mut args = PS_ARGS.to_vec();
    args.push(&enc);
    let (mut child, so, se) = launch("powershell.exe", &args, dir.as_deref())?;
    let end = Arc::new(Mutex::new(None));
    let end2 = end.clone();
    let limit = Duration::from_secs(seconds as u64);
    let watcher = thread::Builder::new().name("kit-job".into()).spawn(move || {
        // an error while waiting still ends the job (no exit code), so it never stays "running" for ever
        let r = wait_limit(&mut child, limit).unwrap_or_else(|_| {
            let _ = child.kill();
            let _ = child.wait();
            (None, false)
        });
        if let Ok(mut g) = end2.lock() {
            *g = Some(r);
        }
    });
    if let Err(e) = watcher {
        return Err(format!("couldn't start the job's thread: {e}")); // the closure (and the child in it) was dropped
    }
    let id = NEXT.fetch_add(1, Ordering::SeqCst);
    jobs().lock().map_err(|_| "jobs state poisoned")?.push(Job { id, so, se, end, seconds, started: Instant::now(), sent: 0 });
    job_more(id, wait)
}

/// More of job `id`: waits up to `wait` for it to end, then its new output with the exit code (the job is then
/// forgotten), or the new output so far.
pub fn job_more(id: u64, wait: Duration) -> Result<String, String> {
    let until = Instant::now() + wait;
    loop {
        {
            let mut g = jobs().lock().map_err(|_| "jobs state poisoned")?;
            let Some(k) = g.iter().position(|j| j.id == id) else {
                return Err(format!("there is no job {id} (a job is forgotten once its exit code was given)"));
            };
            let ended = *g[k].end.lock().map_err(|_| "jobs state poisoned")?;
            if let Some((code, timed_out)) = ended {
                let j = g.remove(k);
                drop(g);
                // the pipes may still hold the last lines for a moment
                let grace = Instant::now() + Duration::from_secs(1);
                let (out, err) = (take(&j.so, grace), take(&j.se, grace));
                let head = format!("{}{}", end_head(code, timed_out, j.seconds), if j.sent > 0 { format!(" (job {id}, the rest of its output)") } else { String::new() });
                return Ok(run_text(&head, &out[j.sent.min(out.len())..], &err));
            }
            if Instant::now() >= until {
                let j = &mut g[k];
                let new = {
                    let buf = j.so.0.lock().map_err(|_| "jobs state poisoned")?;
                    let from = j.sent.min(buf.len());
                    // whole lines only, so no character is cut in half between two parts
                    let to = buf[from..].iter().rposition(|&b| b == b'\n').map_or(buf.len(), |p| from + p + 1);
                    j.sent = to;
                    buf[from..to].to_vec()
                };
                let head = format!("job {id} is still running after {} s (limit {} s): call run with job={id} for the rest and the exit code. Output so far:", j.started.elapsed().as_secs(), j.seconds);
                return Ok(run_text(&head, &new, b""));
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
}

/// PowerShell's CLIXML error stream (a parse error, say) as plain text; other text as is.
fn clixml(s: &str) -> String {
    let Some(rest) = s.trim_start().strip_prefix("#< CLIXML") else { return s.to_string() };
    let mut out = String::new();
    let mut r = rest;
    while let Some(i) = r.find("<S S=\"Error\">") {
        r = &r[i + 13..];
        let Some(e) = r.find("</S>") else { break };
        out.push_str(&r[..e]);
        r = &r[e + 4..];
    }
    out.replace("_x000D__x000A_", "\n")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Physical RAM free now (GlobalMemoryStatusEx's ullAvailPhys), in MiB; None if Windows doesn't say.
pub fn avail_ram_mib() -> Option<u64> {
    let mut m = MemStatus { len: std::mem::size_of::<MemStatus>() as u32, ..Default::default() };
    // SAFETY: `m` is a correctly sized MEMORYSTATUSEX with its length set.
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m.avail_phys >> 20)
}

/// Free VRAM of the first GPU in MiB, from nvidia-smi (one short process, ~0.1-0.3 s: for a start, not a loop);
/// None without nvidia-smi or a number.
pub fn free_vram_mib() -> Option<u64> {
    let o = exec("nvidia-smi", &["--query-gpu=memory.free", "--format=csv,noheader,nounits"], None, Duration::from_secs(5)).ok()?;
    parse_first_number(&String::from_utf8_lossy(&o.stdout))
}

fn parse_first_number(s: &str) -> Option<u64> {
    s.lines().next()?.trim().parse().ok()
}

fn gb(n: u64) -> String {
    format!("{:.1}", n as f64 / (1u64 << 30) as f64)
}

/// The `pc` tool.
pub fn pc() -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    let l = local_time();
    let mut u = SysTime::default();
    unsafe { GetSystemTime(&mut u) };
    // local minus UTC, in minutes (the dates differ by at most one day)
    let mut dd = l.day as i32 - u.day as i32;
    if dd > 1 {
        dd = -1; // local is the last day of a month, UTC already the 1st
    } else if dd < -1 {
        dd = 1;
    }
    let off = dd * 1440 + (l.hour as i32 * 60 + l.minute as i32) - (u.hour as i32 * 60 + u.minute as i32);
    let tz = if off == 0 {
        "UTC".to_string()
    } else if off % 60 == 0 {
        format!("UTC{:+}", off / 60)
    } else {
        format!("UTC{:+}:{:02}", off / 60, (off % 60).abs())
    };
    let up = unsafe { GetTickCount64() } / 1000;
    let mut s = format!(
        "{} {:04}-{:02}-{:02} {:02}:{:02} ({tz}), up {} h {} min\n",
        DAYS[l.dow as usize % 7],
        l.year,
        l.month,
        l.day,
        l.hour,
        l.minute,
        up / 3600,
        up / 60 % 60
    );
    let mut m = MemStatus { len: std::mem::size_of::<MemStatus>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 {
        let used = m.total_phys - m.avail_phys;
        s.push_str(&format!("RAM: {} of {} GB used ({}%)\n", gb(used), gb(m.total_phys), m.load));
    }
    if let Ok(o) = exec(
        "nvidia-smi",
        &["--query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu", "--format=csv,noheader,nounits"],
        None,
        Duration::from_secs(5),
    ) {
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            let f: Vec<&str> = line.split(',').map(str::trim).collect();
            if f.len() == 5 {
                let mb = |x: &str| x.parse::<f64>().map(|v| format!("{:.1}", v / 1024.0)).unwrap_or_else(|_| x.into());
                s.push_str(&format!("GPU: {}, {}% busy, {} of {} GB VRAM, {} °C\n", f[0], f[1], mb(f[2]), mb(f[3]), f[4]));
            }
        }
    }
    let drives = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if drives & (1 << i) == 0 {
            continue;
        }
        let root: Vec<u16> = format!("{}:\\", (b'A' + i as u8) as char).encode_utf16().chain([0]).collect();
        if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 {
            continue; // fixed disks only
        }
        let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(root.as_ptr(), &mut avail, &mut total, &mut free) } != 0 {
            s.push_str(&format!("Disk {}: {} GB free of {} GB\n", (b'A' + i as u8) as char, avail >> 30, total >> 30));
        }
    }
    // biggest apps by memory, all of an app's processes together
    if let Ok(o) = exec("tasklist", &["/fo", "csv", "/nh"], None, Duration::from_secs(10)) {
        let mut apps: Vec<(String, u64, u32)> = Vec::new();
        for line in String::from_utf8_lossy(&o.stdout).lines() {
            let f: Vec<&str> = line.split("\",\"").collect();
            if f.len() < 5 {
                continue;
            }
            let name = f[0].trim_start_matches('"');
            // "123.456 K" or "123,456 K" depending on the locale: keep the digits
            let kb: u64 = f[4].chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
            match apps.iter_mut().find(|a| a.0.eq_ignore_ascii_case(name)) {
                Some(a) => {
                    a.1 += kb << 10;
                    a.2 += 1;
                }
                None => apps.push((name.to_string(), kb << 10, 1)),
            }
        }
        apps.sort_by(|a, b| b.1.cmp(&a.1));
        let top: Vec<String> = apps
            .iter()
            .filter(|a| !["memory compression", "system", "registry"].contains(&a.0.to_lowercase().as_str()))
            .take(8)
            .map(|a| if a.2 > 1 { format!("{} {} ({} processes)", a.0, size(a.1), a.2) } else { format!("{} {}", a.0, size(a.1)) })
            .collect();
        if !top.is_empty() {
            s.push_str(&format!("Biggest apps (memory in use): {}\n", top.join(", ")));
        }
    }
    s.trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_smi_free_vram_parses() {
        assert_eq!(parse_first_number("15177\r\n"), Some(15177));
        assert_eq!(parse_first_number(" 801 \n12000\n"), Some(801), "the first GPU");
        assert_eq!(parse_first_number("[N/A]\n"), None);
        assert_eq!(parse_first_number(""), None);
        assert!(avail_ram_mib().is_some_and(|m| m > 0));
    }

    #[test]
    fn base64_matches_known_values() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
        assert_eq!(base64(b""), "");
    }

    #[test]
    fn a_long_run_becomes_a_job_whose_output_comes_in_parts() {
        // done within the wait: the plain result, and the job is forgotten
        let r = run_job("'quick'", None, 60, Duration::from_secs(20)).unwrap();
        assert!(r.starts_with("exit code 0") && r.contains("quick") && !r.contains("job "), "{r}");
        // still going after the wait: the output so far and a job id; asking again gives the rest and the exit code
        let r = run_job("'first'; Start-Sleep -Seconds 4; 'second'; exit 3", None, 60, Duration::from_millis(2500)).unwrap();
        assert!(r.starts_with("job ") && r.contains("still running") && r.contains("first") && !r.contains("second"), "{r}");
        let id: u64 = r[4..].split(' ').next().unwrap().parse().unwrap();
        let r = job_more(id, Duration::from_secs(20)).unwrap();
        assert!(r.starts_with("exit code 3") && r.contains("second") && !r.contains("first"), "{r}");
        assert!(job_more(id, Duration::from_millis(10)).unwrap_err().contains("no job"));
        // the time limit still stops it
        let r = run_job("Start-Sleep -Seconds 30", None, 1, Duration::from_secs(20)).unwrap();
        assert!(r.starts_with("stopped after 1 s (time limit)"), "{r}");
        assert!(run_job("'x'", Some("C:\\no\\such\\folder"), 60, Duration::from_secs(1)).is_err());
    }
}

/// Why `run` refuses a recursive search over a whole drive or the user folder (2026-12-19: helpers ran
/// `Get-ChildItem C:\ -Recurse` and `where /r` across the disk hunting one file; it stalls for minutes and eats RAM next
/// to a model that needs it).
pub(crate) const BROAD_SCAN_REFUSED: &str = "Refused: a recursive search over a whole drive or the user folder is too slow and can exhaust RAM next to the model. Search inside the project folder (e.g. -Path .\\docs), or ask the lead for the exact path.";

/// Whether a PowerShell/cmd command searches recursively from a drive root or the user folder itself (deeper,
/// project paths are fine). A plain byte/token scan: recursion flag + a token that is `C:`, `C:\`, `~`, `$HOME`,
/// `$env:USERPROFILE` or `C:\Users[\name]`.
pub(crate) fn broad_recursive_scan(cmd: &str) -> bool {
    let c = cmd.to_ascii_lowercase();
    let recursive = c.contains("-recurse") || c.contains("where /r") || c.contains("where.exe /r") || c.split_whitespace().any(|w| w == "/s");
    if !recursive {
        return false;
    }
    c.split(|ch: char| ch.is_whitespace() || "\"'`,;()[]{}=@|".contains(ch)).any(|t| {
        let t = t.trim_end_matches(['\\', '/']);
        let b = t.as_bytes();
        let drive = b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
        let users = b.len() > 3 && b[0].is_ascii_alphabetic() && t[1..].starts_with(":\\users") && t[3..].split('\\').filter(|s| !s.is_empty()).count() <= 2;
        drive || users || matches!(t, "~" | "$home" | "$env:userprofile" | "${env:userprofile}" | "%userprofile%")
    })
}

#[cfg(test)]
mod broad_scan_tests {
    use super::broad_recursive_scan as b;

    #[test]
    fn drive_and_profile_wide_recursion_is_refused_project_paths_are_not() {
        for bad in [
            r#"Get-ChildItem -Path C:\ -Recurse -Filter integration-spec.md"#,
            r#"Get-ChildItem -Path C:\Users\Huntress,C:\tmp,C:\Games -Recurse -Include x.ts"#,
            r#"Get-ChildItem C:\Users\Huntress -Recurse -Directory -Filter 'sunsprite'"#,
            r#"cmd /c "where /r C:\ integration-spec.md""#,
            r#"dir C: /s /b"#,
            r#"gci $env:USERPROFILE -Recurse"#,
            r#"Get-ChildItem ~ -Recurse"#,
        ] {
            assert!(b(bad), "{bad}");
        }
        for ok in [
            r#"Get-ChildItem -Path sunsprite\src -Recurse -Filter *.ts"#,
            r#"Get-ChildItem C:\Users\Huntress\.lmstudio\apps\bionic\projects\x\sunsprite -Recurse"#,
            r#"Get-ChildItem -Path C:\ -Directory -Depth 0"#,
            r#"npm test"#,
            r#"dir C:\Users\Huntress\Documents"#,
        ] {
            assert!(!b(ok), "{ok}");
        }
    }
}