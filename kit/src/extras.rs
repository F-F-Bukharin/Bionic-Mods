//! Skills and other MCP servers for helper agents, behind two small tools: `skill` loads a
//! Bionic skill's instructions by name, `mcp` lists or calls the tools of another MCP server
//! configured in Bionic (aseprite, godot, ...). Two generic tools instead of every server's
//! schemas: a small model's prompt stays short and it fetches what it needs.

use crate::json::{self, Json};
use crate::{cut, head_tail};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

/// Servers agents may not use: kit itself (no agents inside agents) and the reviewer that
/// spends Claude usage.
const SKIP: [&str; 2] = ["kit", "good-enough"];

fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default()
}

/// (name, one-line description) of each Bionic skill.
pub fn skills() -> Vec<(String, String)> {
    let mut v = Vec::new();
    let Ok(rd) = std::fs::read_dir(home().join(r".lmstudio\skills")) else { return v };
    for e in rd.flatten() {
        let Ok(text) = std::fs::read_to_string(e.path().join("SKILL.md")) else { continue };
        let field = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|s| s.trim().trim_matches('"').to_string());
        let name = field("name:").unwrap_or_else(|| e.file_name().to_string_lossy().into_owned());
        v.push((name, field("description:").unwrap_or_default()));
    }
    v.sort();
    v
}

/// A skill's instructions (its SKILL.md without the frontmatter).
pub fn skill(name: &str) -> Result<String, String> {
    let dir = home().join(r".lmstudio\skills");
    let want = name.trim().to_ascii_lowercase();
    let list = skills();
    let found = list.iter().find(|(n, _)| n.to_ascii_lowercase() == want).map(|(n, _)| n.clone());
    let Some(n) = found else {
        return Err(format!("no skill {name:?}; skills: {}", list.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ")));
    };
    // the folder usually has the skill's name; else search for it
    let path = std::fs::read_dir(&dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("SKILL.md"))
        .find(|p| std::fs::read_to_string(p).is_ok_and(|t| t.lines().any(|l| l.strip_prefix("name:").is_some_and(|v| v.trim().trim_matches('"') == n))))
        .ok_or("skill file not found")?;
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let body = match text.strip_prefix("---") {
        Some(rest) => rest.split_once("\n---").map(|(_, b)| b.trim_start()).unwrap_or(rest),
        None => &text,
    };
    Ok(head_tail(body, 6000, 1500))
}

struct ServerCfg {
    name: String,
    description: String,
    command: String,
    args: Vec<String>,
}

/// The enabled stdio MCP servers, minus SKIP: Bionic's list, else LM Studio's mcp.json.
fn servers() -> Vec<ServerCfg> {
    let path = home().join(r".lmstudio\apps\bionic\.internal\ng-mcp.json");
    let Some(j) = std::fs::read_to_string(path).ok().and_then(|t| json::parse(&t).ok()) else { return lmstudio_servers() };
    let Some(Json::Arr(list)) = j.get("servers") else { return Vec::new() };
    list.iter()
        .filter(|s| s.get("enabled") != Some(&Json::Bool(false)))
        .filter_map(|s| {
            let name = s.get("name")?.str()?.to_string();
            let c = s.get("connection")?;
            if c.get("type").and_then(Json::str) != Some("stdio") || SKIP.contains(&name.as_str()) {
                return None;
            }
            let args = match c.get("args") {
                Some(Json::Arr(a)) => a.iter().filter_map(|x| x.str().map(str::to_string)).collect(),
                _ => Vec::new(),
            };
            Some(ServerCfg { name, description: s.get("description").and_then(Json::str).unwrap_or("").to_string(), command: c.get("command")?.str()?.to_string(), args })
        })
        .collect()
}

/// LM Studio's ~/.lmstudio/mcp.json: {"mcpServers": {"name": {"command", "args"}}}.
fn lmstudio_servers() -> Vec<ServerCfg> {
    let Some(j) = std::fs::read_to_string(home().join(r".lmstudio\mcp.json")).ok().and_then(|t| json::parse(&t).ok()) else { return Vec::new() };
    let Some(Json::Obj(list)) = j.get("mcpServers") else { return Vec::new() };
    list.iter()
        .filter(|(name, _)| !SKIP.contains(&name.as_str()))
        .filter_map(|(name, s)| {
            let args = match s.get("args") {
                Some(Json::Arr(a)) => a.iter().filter_map(|x| x.str().map(str::to_string)).collect(),
                _ => Vec::new(),
            };
            Some(ServerCfg { name: name.clone(), description: String::new(), command: s.get("command")?.str()?.to_string(), args })
        })
        .collect()
}

/// (name, description) of each server agents can be given.
pub fn servers_brief() -> Vec<(String, String)> {
    servers().into_iter().map(|s| (s.name, s.description)).collect()
}

struct Conn {
    child: Child,
    stdin: ChildStdin,
    out: BufReader<ChildStdout>,
    next: u64,
}

impl Conn {
    fn start(cfg: &ServerCfg) -> Result<Conn, String> {
        let mut child = Command::new(&cfg.command)
            .args(&cfg.args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(0x0800_0000) // no console window
            .spawn()
            .map_err(|e| format!("couldn't start {}: {e}", cfg.name))?;
        let (Some(stdin), Some(out)) = (child.stdin.take(), child.stdout.take()) else { return Err("no pipes".into()) };
        let mut c = Conn { child, stdin, out: BufReader::new(out), next: 0 };
        c.request("initialize", r#"{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"kit-agents","version":"1"}}"#)?;
        writeln!(c.stdin, r#"{{"jsonrpc":"2.0","method":"notifications/initialized"}}"#).map_err(|e| e.to_string())?;
        Ok(c)
    }

    /// Sends a request and reads lines until its reply (skipping notifications).
    fn request(&mut self, method: &str, params: &str) -> Result<Json, String> {
        self.next += 1;
        let id = self.next;
        writeln!(self.stdin, r#"{{"jsonrpc":"2.0","id":{id},"method":"{method}","params":{params}}}"#).and_then(|_| self.stdin.flush()).map_err(|e| format!("server closed: {e}"))?;
        let mut line = String::new();
        loop {
            line.clear();
            if self.out.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err("the server stopped".into());
            }
            let Ok(m) = json::parse(line.trim()) else { continue };
            if m.get("id").and_then(Json::num) != Some(id as f64) {
                continue;
            }
            if let Some(e) = m.get("error") {
                return Err(e.get("message").and_then(Json::str).unwrap_or("error").to_string());
            }
            return m.get("result").cloned().ok_or_else(|| "empty reply".into());
        }
    }
}

type Pool = Mutex<HashMap<String, Arc<Mutex<Conn>>>>;

fn pool() -> &'static Pool {
    static P: OnceLock<Pool> = OnceLock::new();
    P.get_or_init(|| Mutex::new(HashMap::new()))
}

fn conn(server: &str) -> Result<Arc<Mutex<Conn>>, String> {
    let list = servers();
    let cfg = list.iter().find(|s| s.name.eq_ignore_ascii_case(server.trim())).ok_or_else(|| format!("no tool server named {server:?}"))?;
    let mut p = pool().lock().map_err(|_| "pool poisoned")?;
    if let Some(c) = p.get(&cfg.name) {
        return Ok(c.clone());
    }
    let c = Arc::new(Mutex::new(Conn::start(cfg)?));
    p.insert(cfg.name.clone(), c.clone());
    Ok(c)
}

/// A server's tools as OpenAI function definitions named `server__tool`, so an agent sees real
/// parameters (small models call typed tools more reliably than a generic pass-through).
pub fn tool_defs(server: &str) -> Result<Vec<String>, String> {
    let c = conn(server)?;
    let mut c = c.lock().map_err(|_| "server busy")?;
    let r = c.request("tools/list", "{}")?;
    let Some(Json::Arr(tools)) = r.get("tools") else { return Err("no tools".into()) };
    let prefix: String = server.chars().map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' }).collect();
    Ok(tools
        .iter()
        .filter_map(|t| {
            let name = t.get("name").and_then(Json::str)?;
            let desc = t.get("description").and_then(Json::str).unwrap_or("");
            let schema = t.get("inputSchema").map(json::write).unwrap_or_else(|| r#"{"type":"object","properties":{}}"#.into());
            Some(format!(
                "{{\"type\":\"function\",\"function\":{{\"name\":{},\"description\":{},\"parameters\":{schema}}}}}",
                json::quote(&format!("{prefix}__{name}")),
                json::quote(cut(desc, 300))
            ))
        })
        .collect())
}

/// Calls `tool` on `server` and returns its text output.
pub fn call_tool(server: &str, tool: &str, args: &Json) -> Result<String, String> {
    let c = conn(server)?;
    let mut c = c.lock().map_err(|_| "server busy")?;
    let r = c.request("tools/call", &format!(r#"{{"name":{},"arguments":{}}}"#, json::quote(tool), json::write(args)))?;
    let mut out = String::new();
    if let Some(Json::Arr(items)) = r.get("content") {
        for it in items {
            match it.get("type").and_then(Json::str) {
                Some("text") => out.push_str(it.get("text").and_then(Json::str).unwrap_or("")),
                Some(t) => out.push_str(&format!("[{t}]")),
                None => {}
            }
            out.push('\n');
        }
    }
    let out = out.trim().to_string();
    if r.get("isError") == Some(&Json::Bool(true)) {
        Err(out)
    } else {
        Ok(if out.is_empty() { "(done, no output)".into() } else { out })
    }
}

/// Stops every server started for agents.
pub fn shutdown() {
    if let Ok(mut p) = pool().lock() {
        for (_, c) in p.drain() {
            if let Ok(mut c) = c.lock() {
                let _ = c.child.kill();
                let _ = c.child.wait();
            }
        }
    }
}
