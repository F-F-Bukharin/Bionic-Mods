//! kit: an MCP server of everyday tools for a local model (Qwen in Bionic / LM Studio).
//!
//! Every tool schema goes into every prompt, and a small model picks tools better from a
//! short list, so: 10 tools (11 with --run), one-line descriptions, flat arguments, and plain-text results
//! with hard caps (a long result says how to get the next part).
//!
//! `kit.exe` serves MCP over stdin/stdout. `--run` adds the `run` tool (PowerShell).

mod agents;
mod basalt;
mod bionic;
mod calc;
mod extras;
mod files;
mod gate;
mod godot;
mod http;
mod images;
mod json;
mod meter;
mod sys;
mod web;

use json::Json;
use std::io::{BufRead, Write};
use std::path::PathBuf;

pub(crate) const READ: &str = r#"{"name":"read","description":"Read a text file (numbered lines) or list a folder.","inputSchema":{"type":"object","properties":{"path":{"type":"string"},"from":{"type":"integer","description":"first line, default 1"},"lines":{"type":"integer","description":"default 200, max 1000"}},"required":["path"]}}"#;
pub(crate) const FIND: &str = r#"{"name":"find","description":"Search the files in a folder and its subfolders for text (any case). Also matches file names.","inputSchema":{"type":"object","properties":{"text":{"type":"string"},"folder":{"type":"string"},"name":{"type":"string","description":"only files named like this, e.g. *.log"}},"required":["text","folder"]}}"#;
pub(crate) const WRITE: &str = r#"{"name":"write","description":"Edit a file: replace old (exact text, found once) with text. Without old it creates a new file; whole=true replaces the whole file. Keeps a backup.","inputSchema":{"type":"object","properties":{"path":{"type":"string"},"text":{"type":"string","description":"the new text"},"old":{"type":"string"},"whole":{"type":"boolean"}},"required":["path","text"]}}"#;
pub(crate) const RUN: &str = r#"{"name":"run","description":"Run a PowerShell command and get its output.","inputSchema":{"type":"object","properties":{"command":{"type":"string"},"folder":{"type":"string","description":"working folder"},"seconds":{"type":"integer","description":"time limit, default 60, max 600"}},"required":["command"]}}"#;
pub(crate) const WEB: &str = r#"{"name":"web","description":"Search the web, or read a page when given a link.","inputSchema":{"type":"object","properties":{"query":{"type":"string","description":"search words, or an http(s) link"},"page":{"type":"integer","description":"next part of a long page, default 1"}},"required":["query"]}}"#;
pub(crate) const PC: &str = r#"{"name":"pc","description":"This PC right now: date and time, RAM, GPU, disks, biggest apps.","inputSchema":{"type":"object","properties":{}}}"#;
pub(crate) const CALC: &str = r#"{"name":"calc","description":"Exact math: + - * / % ^ ( ) sqrt abs round floor ceil ln log sin cos tan min max pi e","inputSchema":{"type":"object","properties":{"expr":{"type":"string"}},"required":["expr"]}}"#;
pub(crate) const NOTES: &str = r#"{"name":"notes","description":"Your notes, kept between chats. No arguments: list them.","inputSchema":{"type":"object","properties":{"add":{"type":"string"},"remove":{"type":"integer","description":"note number"}}}}"#;

pub(crate) const AGENTS: &str = r#"{"name":"agents","description":"__AGENTS_HEAD__ in the background, each on its own task with its own context __AGENTS_CTX__, kit's read, find, web, pc and calc tools, the Bionic skills and your other MCP servers. They work while you do your own part; then call agents_wait for their reports. Use it for independent parts of a big job.__EXTRAS__","inputSchema":{"type":"object","properties":{"tasks":{"type":"array","items":{"type":"string"},"description":"__AGENTS_TASKS__, each with everything its agent needs to know"},"names":{"type":"array","items":{"type":"string"},"description":"a short name for each agent, e.g. Pixel, Coder"},"use":{"type":"array","items":{"type":"string"},"description":"tool servers or skills to give every agent (a task that names one gets it anyway)"},"edit":{"type":"boolean","description":"also let them edit files and run commands"},"minutes":{"type":"integer","description":"time limit, default 4, max 20"},"effort":{"type":"string","enum":["low","medium","high"],"description":"how hard they think: low (default, fastest); medium or high for code, math or pixel art"}},"required":["tasks"]}}"#;

pub(crate) const AGENTS_WAIT: &str = r#"{"name":"agents_wait","description":"Wait for the helper agents started with agents and get their reports (or where they are so far).","inputSchema":{"type":"object","properties":{"seconds":{"type":"integer","description":"how long to wait, default 240"}}}}"#;

pub(crate) const AGENTS_COMPACT: &str = r#"{"name":"agents_compact","description":"Force all currently running helper agents to compact their micro-contexts before their next round (freeing shared KV space), or return a compact status digest of the latest run if none are running.","inputSchema":{"type":"object","properties":{"note":{"type":"string","description":"optional short focus/reminder to include in each helper's compacted summary"}}}}"#;

pub(crate) const AGENTS_STATUS: &str = r#"{"name":"agents_status","description":"Non-blocking instant status check of running or finished helper agents (rounds, context, action, git handoff). Set reports=true to re-read the last finished run's reports non-destructively (even after timeout or compaction).","inputSchema":{"type":"object","properties":{"reports":{"type":"boolean","description":"include saved reports from the latest finished run (default false)"}}}}"#;

pub(crate) const AGENTS_KILL: &str = r#"{"name":"agents_kill","description":"Terminate one running helper agent early (by name, slot number, or all) to free its KV slot and GPU immediately. Marks it Killed (not Wrapped) and preserves partial output + git dirty state.","inputSchema":{"type":"object","properties":{"agent":{"type":"string","description":"agent name, slot number, or all"}},"required":["agent"]}}"#;

pub(crate) const ASK_USER: &str = r#"{"name":"ask_user","description":"Ask the user 1-4 multiple-choice questions, shown as a card in Bionic. Then stop and wait: the answers arrive as their next message.","inputSchema":{"type":"object","properties":{"questions":{"type":"array","items":{"type":"object","properties":{"question":{"type":"string"},"options":{"type":"array","items":{"type":"string"},"description":"2-4 short choices; the user can also type their own"},"multi":{"type":"boolean","description":"allow several choices"}},"required":["question","options"]}}},"required":["questions"]}}"#;

pub(crate) struct State {
    pub run: bool,
    /// The last page `web` read (url, text), so asking for its next part doesn't fetch again.
    pub web: Option<(String, String)>,
    /// Characters `read` shows before it stops at a line (files::READ_CAP for the lead; less for
    /// a helper, whose tool results are capped lower).
    pub read_cap: usize,
}

/// KIT_SERIAL=1: the old loop, every call answered in turn on the main thread.
pub(crate) fn serial() -> bool {
    static S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *S.get_or_init(|| std::env::var_os("KIT_SERIAL").is_some_and(|v| v == "1"))
}

/// %LOCALAPPDATA%\qwen-kit: notes and backups.
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("qwen-kit")
}

fn arg_str<'a>(a: &'a Json, k: &str) -> Result<&'a str, String> {
    match a.get(k) {
        Some(Json::Str(s)) => Ok(s),
        _ => Err(format!("missing argument: {k}")),
    }
}

/// An optional text argument; empty counts as absent.
fn opt<'a>(a: &'a Json, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Json::str).filter(|s| !s.trim().is_empty())
}

/// A whole number, also when the model sends it as text ("5").
fn int(a: &Json, k: &str) -> Option<usize> {
    match a.get(k)? {
        Json::Num(n) if *n >= 0.0 => Some(*n as usize),
        Json::Str(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn flag(a: &Json, k: &str) -> bool {
    match a.get(k) {
        Some(Json::Bool(b)) => *b,
        Some(Json::Num(n)) => *n != 0.0,
        Some(Json::Str(s)) => matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes"),
        _ => false,
    }
}

pub(crate) fn call(name: &str, a: &Json, st: &mut State) -> Result<String, String> {
    match name {
        "read" => files::read_cap(arg_str(a, "path")?, int(a, "from").unwrap_or(1).max(1), int(a, "lines").unwrap_or(200).clamp(1, 1000), st.read_cap),
        "find" => files::find(arg_str(a, "text")?, arg_str(a, "folder")?, opt(a, "name")),
        "write" => files::write(arg_str(a, "path")?, arg_str(a, "text")?, opt(a, "old"), flag(a, "whole")),
        "run" if st.run => sys::run(arg_str(a, "command")?, opt(a, "folder"), int(a, "seconds").unwrap_or(60).clamp(1, 600)),
        "web" => web::web(arg_str(a, "query")?, int(a, "page").unwrap_or(1).max(1), &mut st.web),
        "pc" => Ok(sys::pc()),
        "calc" => calc::eval(arg_str(a, "expr")?).map(calc::fmt),
        "notes" => notes(opt(a, "add"), int(a, "remove")),
        "ask_user" => ask_user(a),
        // a slow call for the tests of the threaded loop
        #[cfg(test)]
        "__sleep" => {
            std::thread::sleep(std::time::Duration::from_millis(int(a, "ms").unwrap_or(0) as u64));
            Ok("slept".into())
        }
        _ => Err(format!("unknown tool {name}; the tools are read, find, write,{} web, pc, calc, notes, ask_user, agents, agents_wait, agents_compact, agents_status, agents_kill", if st.run { " run," } else { "" })),
    }
}

/// Writes the questions to ask.js, which Bionic's panel shows as a card; the user's answers come
/// back as their next chat message (Bionic's window can't send anything to kit directly).
fn ask_user(a: &Json) -> Result<String, String> {
    let Some(Json::Arr(qs)) = a.get("questions") else { return Err("give questions: [{question, options}]".into()) };
    let mut items = Vec::new();
    for q in qs.iter().take(4) {
        let text = q.get("question").and_then(Json::str).unwrap_or("").trim();
        let opts: Vec<String> = match q.get("options") {
            Some(Json::Arr(o)) => o.iter().filter_map(|x| x.str()).map(|x| json::quote(cut(x.trim(), 120))).take(6).collect(),
            _ => Vec::new(),
        };
        if text.is_empty() {
            continue;
        }
        let multi = matches!(q.get("multi"), Some(Json::Bool(true)));
        items.push(format!("{{\"question\":{},\"options\":[{}],\"multi\":{multi}}}", json::quote(cut(text, 300)), opts.join(",")));
    }
    if items.is_empty() {
        return Err("no questions given".into());
    }
    let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("ask.js"), format!("window.__kitAsk = {{\"id\":{id},\"questions\":[{}]}};\n", items.join(",")))
        .map_err(|e| format!("couldn't show the questions: {e}"))?;
    Ok(format!("{} question(s) shown to the user as a card in Bionic. Stop here and end your turn: their answers arrive as their next message.", items.len()))
}

/// One note per line in notes.txt.
fn notes(add: Option<&str>, remove: Option<usize>) -> Result<String, String> {
    let path = data_dir().join("notes.txt");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut list: Vec<String> = text.lines().filter(|l| !l.trim().is_empty()).map(str::to_string).collect();
    let mut changed = false;
    if let Some(n) = remove {
        if n == 0 || n > list.len() {
            return Err(format!("there is no note {n}; there are {} notes", list.len()));
        }
        list.remove(n - 1);
        changed = true;
    }
    if let Some(a) = add {
        if list.len() >= 200 {
            return Err("200 notes already: remove some first".into());
        }
        list.push(a.split_whitespace().collect::<Vec<_>>().join(" "));
        changed = true;
    }
    if changed {
        let _ = std::fs::create_dir_all(data_dir());
        let mut body = list.join("\n");
        body.push('\n');
        std::fs::write(&path, body).map_err(|e| format!("couldn't save notes: {e}"))?;
    }
    if list.is_empty() {
        return Ok("No notes yet.".into());
    }
    Ok(list.iter().enumerate().map(|(i, n)| format!("{}. {n}", i + 1)).collect::<Vec<_>>().join("\n"))
}

pub(crate) fn tool_result(text: &str, error: bool) -> String {
    format!("{{\"content\":[{{\"type\":\"text\",\"text\":{}}}],\"isError\":{error}}}", json::quote(text))
}

fn main() {
    if std::env::args().any(|a| a == "--godot") {
        godot::serve();
        return;
    }
    if std::env::args().any(|a| a == "--images") {
        images::serve();
        return;
    }
    if std::env::args().any(|a| a == "--basalt") {
        gate::serve(); // Basalt on demand for Bionic (src/gate.rs)
        return;
    }
    for (flag, f) in [("--patch-bionic", bionic::patch as fn() -> Result<String, String>), ("--unpatch-bionic", bionic::unpatch)] {
        if std::env::args().any(|a| a == flag) {
            match f() {
                Ok(m) => println!("{m}"),
                Err(e) => {
                    eprintln!("{e}");
                    std::process::exit(1);
                }
            }
            return;
        }
    }
    // Bionic starts kit: put the agents button back if a Bionic update removed it
    std::thread::spawn(|| {
        let _ = bionic::patch();
        agents::clear_stale_run(); // a run left "active" by a kit that died with Bionic
    });
    let st = State { run: std::env::args().any(|a| a == "--run"), web: None, read_cap: files::READ_CAP };
    let tools = {
        let mut t = vec![READ, FIND, WRITE];
        if st.run {
            t.push(RUN);
        }
        // name the tool servers and skills an agent can be given, so the coordinator knows them
        let servers: Vec<String> = extras::servers_brief().into_iter().map(|(n, _)| n).collect();
        let skills: Vec<String> = extras::skills().into_iter().map(|(n, _)| n).collect();
        let mut x = String::new();
        if !servers.is_empty() || !skills.is_empty() {
            x = format!(" Name a tool server or skill in a task to give it to that agent. Servers: {}. Skills: {}.", servers.join(", "), skills.join(", "));
        }
        let agents = AGENTS.replace("__EXTRAS__", &x.replace('\\', "").replace('"', ""));
        t.extend([WEB, PC, CALC, NOTES, ASK_USER, agents.as_str(), AGENTS_WAIT, AGENTS_COMPACT, AGENTS_STATUS, AGENTS_KILL]);
        format!("{{\"tools\":[{}]}}", t.join(","))
    };
    if serial() {
        serve_serial(st, tools);
    } else {
        serve_threaded(st, tools);
    }
}

/// What the per-call threads share. One kit serves every Bionic chat.
struct Shared {
    run: bool,
    read_cap: usize,
    /// `web`'s last page; taken out while a call uses it, so the lock is never held over a fetch
    web: std::sync::Mutex<Option<(String, String)>>,
}

/// Writes one JSON-RPC line to the client; false when the client is gone.
type Sink = std::sync::Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// One whole line per write: stdout's lock keeps the threads' replies from interleaving.
fn send_line(s: &str) -> bool {
    let mut o = std::io::stdout().lock();
    writeln!(o, "{s}").and_then(|_| o.flush()).is_ok()
}

fn reply_line(id: &Json, r: Result<String, (i32, String)>) -> String {
    match r {
        Ok(res) => format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{res}}}", json::write(id)),
        Err((code, m)) => format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":{code},\"message\":{}}}}}", json::write(id), json::quote(&m)),
    }
}

/// The MCP loop with a thread per tools/call, so a slow call (run up to 600 s, agents_wait up to
/// 270 s, web, find) no longer holds up every other chat's calls. initialize, tools/list and ping
/// are answered inline.
fn serve_threaded(st: State, tools: String) {
    let shared = std::sync::Arc::new(Shared { run: st.run, read_cap: st.read_cap, web: std::sync::Mutex::new(st.web) });
    let sink: Sink = std::sync::Arc::new(send_line);
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if !handle_line(&line, &shared, &tools, &sink) {
            break;
        }
    }
    // stdin ended (or a reply couldn't be written) while calls still run: leaving now would kill
    // their threads, and a write cut in the middle leaves half a file. Give them a moment.
    drain(&IN_FLIGHT, std::time::Duration::from_secs(5));
}

/// Calls running on their own threads now (see `InFlight`).
static IN_FLIGHT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// One running call, counted from before its thread starts until it has answered. The count goes
/// back down when the guard drops, which also happens when the thread panics (it unwinds), and
/// when the thread could not be started (the closure holding the guard is dropped).
struct InFlight(&'static std::sync::atomic::AtomicUsize);

impl InFlight {
    fn enter(n: &'static std::sync::atomic::AtomicUsize) -> InFlight {
        n.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        InFlight(n)
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Waits for `n` to reach 0, at most `max`; whether it did. Runs once, at exit: a short sleep loop.
fn drain(n: &std::sync::atomic::AtomicUsize, max: std::time::Duration) -> bool {
    let until = std::time::Instant::now() + max;
    while n.load(std::sync::atomic::Ordering::SeqCst) != 0 {
        if std::time::Instant::now() >= until {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    true
}

/// Handles one line from the client. False when a reply couldn't be written (the client is gone).
fn handle_line(line: &str, shared: &std::sync::Arc<Shared>, tools: &str, sink: &Sink) -> bool {
    let line = line.trim_start_matches('\u{feff}');
    if line.trim().is_empty() {
        return true;
    }
    let Ok(msg) = json::parse(line) else { return true };
    let id = msg.get("id").cloned();
    let method = msg.get("method").and_then(Json::str).unwrap_or("").to_string();
    let reply: Option<Result<String, (i32, String)>> = match method.as_str() {
        "initialize" => {
            let pv = msg.get("params").and_then(|p| p.get("protocolVersion")).and_then(Json::str).unwrap_or("2025-06-18");
            Some(Ok(format!(
                "{{\"protocolVersion\":{},\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"kit\",\"version\":\"{}\"}}}}",
                json::quote(pv),
                env!("CARGO_PKG_VERSION")
            )))
        }
        "tools/list" => Some(Ok(agents::fill_tool_text(tools))),
        "tools/call" => {
            let (sh, out) = (std::sync::Arc::clone(shared), std::sync::Arc::clone(sink));
            // counted here, before the thread exists, so the end of stdin can't slip past it.
            // agents_wait is not counted: it only waits (up to 270 s) and writes nothing.
            let counted = msg.get("params").and_then(|p| p.get("name")).and_then(Json::str) != Some("agents_wait");
            let guard = counted.then(|| InFlight::enter(&IN_FLIGHT));
            let job = move || {
                let _guard = guard;
                let res = tools_call(&msg, &sh, &out);
                if let Some(id) = msg.get("id") {
                    out(&reply_line(id, Ok(res)));
                }
            };
            match std::thread::Builder::new().name("kit-call".into()).spawn(job) {
                Ok(_) => None,
                Err(e) => Some(Err((-32603, format!("kit couldn't start the call: {e}")))),
            }
        }
        "ping" => Some(Ok("{}".into())),
        _ if id.is_some() => Some(Err((-32601, format!("unknown method {method}")))),
        _ => None, // a notification: no reply
    };
    match (id, reply) {
        (Some(id), Some(r)) => sink(&reply_line(&id, r)),
        _ => true,
    }
}

/// One tools/call, run on its own thread: the tool's result as MCP content. A panic anywhere in
/// it (agents and agents_wait included) becomes an error reply.
fn tools_call(msg: &Json, sh: &Shared, sink: &Sink) -> String {
    let params = msg.get("params");
    let name = params.and_then(|p| p.get("name")).and_then(Json::str).unwrap_or("");
    let empty = Json::Obj(Vec::new());
    let args = params.and_then(|p| p.get("arguments")).unwrap_or(&empty);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if name == "agents" || name == "agents_wait" || name == "agents_compact" || name == "agents_status" || name == "agents_kill" {
            // progress notifications while the agents work (MCP clients may use them to keep a
            // long call alive and to show what's happening)
            let token = params.and_then(|p| p.get("_meta")).and_then(|m| m.get("progressToken")).map(json::write);
            let mut n = 0u64;
            let mut emit = |m: &str| {
                n += 1;
                if let Some(tok) = &token {
                    sink(&format!("{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",\"params\":{{\"progressToken\":{tok},\"progress\":{n},\"message\":{}}}}}", json::quote(m)));
                }
            };
            agents_call(name, args, &mut emit)
        } else {
            call_shared(name, args, sh)
        }
    }))
    .unwrap_or_else(|_| Err(format!("{name} failed inside kit (a bug); try other arguments")));
    match r {
        Ok(t) => tool_result(&t, false),
        Err(e) => tool_result(&e, true),
    }
}

fn agents_call(name: &str, args: &Json, emit: &mut dyn FnMut(&str)) -> Result<String, String> {
    let tasks: Vec<String> = match args.get("tasks") {
        Some(Json::Arr(a)) => a.iter().filter_map(|t| t.str().map(str::to_string)).filter(|t| !t.trim().is_empty()).collect(),
        Some(Json::Str(s)) => vec![s.clone()],
        _ => Vec::new(),
    };
    let names: Vec<String> = match args.get("names") {
        Some(Json::Arr(a)) => a.iter().map(|t| t.str().unwrap_or("").trim().to_string()).collect(),
        _ => Vec::new(),
    };
    let uses: Vec<String> = match args.get("use") {
        Some(Json::Arr(a)) => a.iter().filter_map(|t| t.str().map(str::to_string)).collect(),
        Some(Json::Str(s)) => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        _ => Vec::new(),
    };
    let minutes = int(args, "minutes").unwrap_or(4).clamp(1, 20) as u64;
    if name == "agents" {
        agents::start(tasks, names, uses, flag(args, "edit"), minutes, opt(args, "effort").unwrap_or("low").to_string())
    } else if name == "agents_compact" {
        agents::compact_all(opt(args, "note"))
    } else if name == "agents_status" {
        agents::status(flag(args, "reports"))
    } else if name == "agents_kill" {
        agents::kill_agent(arg_str(args, "agent")?)
    } else {
        // under Bionic's tool-call time limit; the coordinator calls again if needed
        agents::wait(int(args, "seconds").unwrap_or(240).clamp(5, 270) as u64, emit)
    }
}

/// `call` for the threaded loop: each call gets its own State. The web page cache is taken out
/// of the shared one for the call and put back after, so no lock is held over a fetch; write and
/// notes (read-change-write of files) run one at a time.
fn call_shared(name: &str, a: &Json, sh: &Shared) -> Result<String, String> {
    static FILES: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let mut st = State { run: sh.run, web: None, read_cap: sh.read_cap };
    if name == "web" {
        st.web = sh.web.lock().unwrap_or_else(|e| e.into_inner()).take();
        let r = call(name, a, &mut st);
        if st.web.is_some() {
            *sh.web.lock().unwrap_or_else(|e| e.into_inner()) = st.web;
        }
        return r;
    }
    let _g = matches!(name, "write" | "notes").then(|| FILES.lock().unwrap_or_else(|e| e.into_inner()));
    call(name, a, &mut st)
}

/// The old MCP loop (KIT_SERIAL=1), unchanged: every call is answered in turn.
fn serve_serial(mut st: State, tools: String) {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let line = line.trim_start_matches('\u{feff}');
        if line.trim().is_empty() {
            continue;
        }
        let Ok(msg) = json::parse(line) else { continue };
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Json::str).unwrap_or("");
        let reply: Option<Result<String, (i32, String)>> = match method {
            "initialize" => {
                let pv = msg.get("params").and_then(|p| p.get("protocolVersion")).and_then(Json::str).unwrap_or("2025-06-18");
                Some(Ok(format!(
                    "{{\"protocolVersion\":{},\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"kit\",\"version\":\"{}\"}}}}",
                    json::quote(pv),
                    env!("CARGO_PKG_VERSION")
                )))
            }
            "tools/list" => Some(Ok(agents::fill_tool_text(&tools))),
            "tools/call" => {
                let params = msg.get("params");
                let name = params.and_then(|p| p.get("name")).and_then(Json::str).unwrap_or("");
                let empty = Json::Obj(Vec::new());
                let args = params.and_then(|p| p.get("arguments")).unwrap_or(&empty);
                // a bug in one tool becomes an error reply instead of a dead server
                let r = if name == "agents" || name == "agents_wait" || name == "agents_compact" || name == "agents_status" || name == "agents_kill" {
                    // progress notifications while the agents work (MCP clients may use them to
                    // keep a long call alive and to show what's happening)
                    let token = params.and_then(|p| p.get("_meta")).and_then(|m| m.get("progressToken")).map(json::write);
                    let tasks: Vec<String> = match args.get("tasks") {
                        Some(Json::Arr(a)) => a.iter().filter_map(|t| t.str().map(str::to_string)).filter(|t| !t.trim().is_empty()).collect(),
                        Some(Json::Str(s)) => vec![s.clone()],
                        _ => Vec::new(),
                    };
                    let names: Vec<String> = match args.get("names") {
                        Some(Json::Arr(a)) => a.iter().map(|t| t.str().unwrap_or("").trim().to_string()).collect(),
                        _ => Vec::new(),
                    };
                    let uses: Vec<String> = match args.get("use") {
                        Some(Json::Arr(a)) => a.iter().filter_map(|t| t.str().map(str::to_string)).collect(),
                        Some(Json::Str(s)) => s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
                        _ => Vec::new(),
                    };
                    let mut n = 0u64;
                    let mut emit = |m: &str| {
                        n += 1;
                        if let Some(tok) = &token {
                            let _ = writeln!(
                                out,
                                "{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",\"params\":{{\"progressToken\":{tok},\"progress\":{n},\"message\":{}}}}}",
                                json::quote(m)
                            );
                            let _ = out.flush();
                        }
                    };
                    let minutes = int(args, "minutes").unwrap_or(4).clamp(1, 20) as u64;
                    if name == "agents" {
                        agents::start(tasks, names, uses, flag(args, "edit"), minutes, opt(args, "effort").unwrap_or("low").to_string())
                    } else if name == "agents_compact" {
                        agents::compact_all(opt(args, "note"))
                    } else if name == "agents_status" {
                        agents::status(flag(args, "reports"))
                    } else if name == "agents_kill" {
                        arg_str(args, "agent").and_then(agents::kill_agent)
                    } else {
                        // under Bionic's tool-call time limit; the coordinator calls again if needed
                        agents::wait(int(args, "seconds").unwrap_or(240).clamp(5, 270) as u64, &mut emit)
                    }
                } else {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(name, args, &mut st)))
                        .unwrap_or_else(|_| Err(format!("{name} failed inside kit (a bug); try other arguments")))
                };
                Some(Ok(match r {
                    Ok(t) => tool_result(&t, false),
                    Err(e) => tool_result(&e, true),
                }))
            }
            "ping" => Some(Ok("{}".into())),
            _ if id.is_some() => Some(Err((-32601, format!("unknown method {method}")))),
            _ => None, // a notification: no reply
        };
        if let (Some(id), Some(r)) = (id, reply) {
            let body = match r {
                Ok(res) => format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{res}}}", json::write(&id)),
                Err((code, m)) => format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":{code},\"message\":{}}}}}", json::write(&id), json::quote(&m)),
            };
            if writeln!(out, "{body}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}

/// `s` cut to at most `max` bytes, on a character boundary.
pub fn cut(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut i = max;
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    &s[..i]
}

/// `s` with its middle cut out when it's longer than head + tail bytes.
pub fn head_tail(s: &str, head: usize, tail: usize) -> String {
    if s.len() <= head + tail {
        return s.to_string();
    }
    let h = cut(s, head);
    let mut t = s.len() - tail;
    while !s.is_char_boundary(t) {
        t += 1;
    }
    format!("{h}\n... ({} characters cut) ...\n{}", t - h.len(), &s[t..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schemas_are_valid_json() {
        for t in [READ, FIND, WRITE, RUN, WEB, PC, CALC, NOTES, ASK_USER, AGENTS_WAIT, AGENTS_COMPACT, AGENTS_STATUS, AGENTS_KILL] {
            let v = json::parse(t).expect(t);
            assert!(v.get("name").and_then(Json::str).is_some());
        }
    }

    /// A sink that keeps the lines, and the Shared state of a fresh kit.
    fn harness() -> (std::sync::Arc<std::sync::Mutex<Vec<String>>>, Sink, std::sync::Arc<Shared>) {
        let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let l2 = lines.clone();
        let sink: Sink = std::sync::Arc::new(move |s: &str| {
            l2.lock().unwrap().push(s.to_string());
            true
        });
        (lines, sink, std::sync::Arc::new(Shared { run: false, read_cap: files::READ_CAP, web: std::sync::Mutex::new(None) }))
    }

    fn wait_for(lines: &std::sync::Mutex<Vec<String>>, n: usize) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while lines.lock().unwrap().len() < n && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn slow_calls_run_side_by_side() {
        let (lines, sink, sh) = harness();
        let call = |id: u32, ms: u32| format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"__sleep","arguments":{{"ms":{ms}}}}}}}"#);
        let t0 = std::time::Instant::now();
        assert!(handle_line(&call(1, 400), &sh, "{}", &sink));
        assert!(handle_line(&call(2, 400), &sh, "{}", &sink));
        // answered inline while both calls still sleep
        assert!(handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#, &sh, "{}", &sink));
        assert!(handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#, &sh, "{}", &sink));
        assert_eq!(lines.lock().unwrap().first().map(String::as_str), Some(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#));
        wait_for(&lines, 3);
        let took = t0.elapsed();
        let got = lines.lock().unwrap().clone();
        assert_eq!(got.len(), 3, "{got:?}");
        // one after the other would take 800 ms
        assert!(took < std::time::Duration::from_millis(750), "{took:?}");
        for id in [1, 2] {
            let line = got.iter().find(|l| l.contains(&format!("\"id\":{id},"))).expect("a reply per call");
            let v = json::parse(line).unwrap();
            assert_eq!(v.get("result").and_then(|r| r.get("isError")), Some(&Json::Bool(false)), "{line}");
            assert!(line.contains("slept"));
        }
    }

    #[test]
    fn threaded_calls_answer_errors_and_unknown_methods() {
        let (lines, sink, sh) = harness();
        assert!(handle_line(r#"{"jsonrpc":"2.0","id":"a","method":"tools/call","params":{"name":"calc","arguments":{"expr":"6*7"}}}"#, &sh, "{}", &sink));
        assert!(handle_line(r#"{"jsonrpc":"2.0","id":"b","method":"tools/call","params":{"name":"nope"}}"#, &sh, "{}", &sink));
        assert!(handle_line(r#"{"jsonrpc":"2.0","id":"c","method":"bogus"}"#, &sh, "{}", &sink));
        assert!(handle_line("not json", &sh, "{}", &sink));
        assert!(handle_line(r#"{"jsonrpc":"2.0","id":"d","method":"tools/list"}"#, &sh, "{\"tools\":[]}", &sink));
        wait_for(&lines, 4);
        let got = lines.lock().unwrap().clone();
        assert_eq!(got.len(), 4, "{got:?}");
        let by = |id: &str| got.iter().find(|l| l.contains(&format!("\"id\":\"{id}\""))).cloned().unwrap_or_default();
        assert!(by("a").contains("\"text\":\"42\"") && by("a").contains("\"isError\":false"), "{}", by("a"));
        assert!(by("b").contains("unknown tool nope") && by("b").contains("\"isError\":true"), "{}", by("b"));
        assert!(by("c").contains("\"code\":-32601"), "{}", by("c"));
        assert_eq!(by("d"), r#"{"jsonrpc":"2.0","id":"d","result":{"tools":[]}}"#);
        // agents_wait with nothing running: an error reply from its thread, not a hang
        assert!(handle_line(r#"{"jsonrpc":"2.0","id":"e","method":"tools/call","params":{"name":"agents_wait","arguments":{"seconds":5}}}"#, &sh, "{}", &sink));
        wait_for(&lines, 5);
        let got = lines.lock().unwrap().clone();
        assert!(got.iter().any(|l| l.contains("\"id\":\"e\"") && l.contains("\"isError\":true")), "{got:?}");
    }

    #[test]
    fn calls_in_flight_are_counted_and_waited_for() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        use std::time::{Duration, Instant};
        static N: AtomicUsize = AtomicUsize::new(0);
        assert!(drain(&N, Duration::from_millis(5)), "nothing running: no wait");
        let g = InFlight::enter(&N);
        assert_eq!(N.load(SeqCst), 1);
        // a call that doesn't end: the wait gives up after its limit
        let t = Instant::now();
        assert!(!drain(&N, Duration::from_millis(60)));
        assert!(t.elapsed() >= Duration::from_millis(60) && t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        // one that ends meanwhile: the wait returns as soon as it has
        let h = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(80));
            drop(g);
        });
        let t = Instant::now();
        assert!(drain(&N, Duration::from_secs(5)));
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        h.join().unwrap();
        // a call whose thread panics still counts down (its guard drops while unwinding)
        let g = InFlight::enter(&N);
        assert_eq!(N.load(SeqCst), 1);
        assert!(std::thread::spawn(move || {
            let _g = g;
            panic!("a call that panicked");
        })
        .join()
        .is_err());
        assert_eq!(N.load(SeqCst), 0);
        assert!(drain(&N, Duration::from_millis(5)));
    }

    #[test]
    fn end_of_input_lets_a_slow_call_finish_and_answer() {
        let (lines, sink, sh) = harness();
        let call = r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"__sleep","arguments":{"ms":250}}}"#;
        assert!(handle_line(call, &sh, "{}", &sink));
        // stdin ends here: the call is still asleep and has not answered
        assert!(lines.lock().unwrap().is_empty());
        assert!(drain(&IN_FLIGHT, std::time::Duration::from_secs(5)));
        let got = lines.lock().unwrap().clone();
        assert!(got.iter().any(|l| l.contains("\"id\":9") && l.contains("slept")), "{got:?}");
    }

    #[test]
    fn cuts_on_char_boundaries() {
        assert_eq!(cut("héllo", 2), "h");
        let s = "a".repeat(10) + "é" + &"b".repeat(10);
        let r = head_tail(&s, 10, 5);
        assert!(r.starts_with("aaaaaaaaaa\n...") && r.ends_with("bbbbb"));
    }
}
