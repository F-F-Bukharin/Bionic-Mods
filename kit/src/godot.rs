//! `kit.exe --godot`: a small MCP server for the Godot engine (4.x). Four tools: version,
//! new_project, check (import the project, report script errors) and run (run it headless or
//! in a window for a few seconds and return its prints and errors). Scripts and scenes are
//! written with kit's own `write` tool.
//!
//! Godot is found through KIT_GODOT (its .exe, or the folder holding it), PATH, or a search
//! of the usual folders (Downloads, Desktop, Documents, Programs, Steam). The console build
//! (Godot_*_console.exe) is preferred: it passes Godot's output through to kit.

use crate::json::{self, Json};
use crate::{files::clean_path, head_tail, sys};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

const TOOLS: &str = r#"{"tools":[
{"name":"version","description":"The Godot version kit runs.","inputSchema":{"type":"object","properties":{}}},
{"name":"new_project","description":"Create an empty Godot project in a folder (writes project.godot).","inputSchema":{"type":"object","properties":{"folder":{"type":"string"},"name":{"type":"string"},"main_scene":{"type":"string","description":"e.g. res://main.tscn"}},"required":["folder","name"]}},
{"name":"check","description":"Check a Godot project for script and scene errors. Pass script (e.g. res://player.gd) for a fast single-file parse check; set reimport=true to force --editor --quit even when .godot already exists.","inputSchema":{"type":"object","properties":{"project":{"type":"string","description":"the folder with project.godot"},"script":{"type":"string","description":"optional single .gd path (e.g. res://scripts/player.gd) to check fast without scanning the whole project"},"reimport":{"type":"boolean","description":"force full headless editor import even when .godot already exists (default: only when .godot is missing)"}},"required":["project"]}},
{"name":"run","description":"Run a Godot project (or one scene) for a few seconds; returns its prints and errors.","inputSchema":{"type":"object","properties":{"project":{"type":"string"},"scene":{"type":"string","description":"e.g. res://level.tscn; default: the main scene"},"seconds":{"type":"integer","description":"default 8, max 60"},"window":{"type":"boolean","description":"show the game window (default: headless, no window)"}},"required":["project"]}}
]}"#;

/// Godot's executable, found once.
fn godot() -> Result<&'static PathBuf, String> {
    static G: OnceLock<Option<PathBuf>> = OnceLock::new();
    G.get_or_init(find).as_ref().ok_or_else(|| "Godot wasn't found. Set KIT_GODOT to Godot's .exe (or its folder) in the MCP server's settings.".into())
}

/// The best Godot exe in a folder: the console build first.
fn pick(dir: &Path, depth: usize) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((d, lvl)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if p.is_dir() {
                if lvl < depth && (lvl == 0 || name.contains("godot")) {
                    stack.push((p, lvl + 1));
                }
            } else if name.starts_with("godot") && name.ends_with(".exe") {
                found.push(p);
            }
        }
    }
    found.sort_by_key(|p| {
        let n = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        (!n.contains("console"), std::cmp::Reverse(n)) // console first, newest version name first
    });
    found.into_iter().next()
}

fn find() -> Option<PathBuf> {
    if let Some(v) = std::env::var_os("KIT_GODOT") {
        let p = PathBuf::from(v);
        if p.is_file() {
            return Some(p);
        }
        if let Some(x) = pick(&p, 2) {
            return Some(x);
        }
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for d in std::env::split_paths(&paths) {
            for n in ["godot.exe", "godot4.exe", "Godot.exe"] {
                if d.join(n).is_file() {
                    return Some(d.join(n));
                }
            }
        }
    }
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(h) = env("USERPROFILE") {
        roots.extend(["Downloads", "Desktop", "Documents", "Games", "Tools"].map(|d| h.join(d)));
    }
    if let Some(l) = env("LOCALAPPDATA") {
        roots.push(l.join("Programs"));
    }
    roots.extend([env("ProgramFiles"), env("ProgramFiles(x86)")].into_iter().flatten());
    for drive in ["C", "D", "E", "F"] {
        roots.push(PathBuf::from(format!(r"{drive}:\SteamLibrary\steamapps\common\Godot Engine")));
        roots.push(PathBuf::from(format!(r"{drive}:\Program Files (x86)\Steam\steamapps\common\Godot Engine")));
        roots.push(PathBuf::from(format!(r"{drive}:\Godot")));
    }
    roots.iter().filter(|r| r.is_dir()).find_map(|r| pick(r, 2))
}

fn run_godot(args: &[&str], seconds: u64) -> Result<(String, Option<i32>, bool), String> {
    let exe = godot()?;
    let o = sys::exec(&exe.to_string_lossy(), args, None, Duration::from_secs(seconds))?;
    let mut text = String::from_utf8_lossy(&o.stdout).into_owned();
    let err = String::from_utf8_lossy(&o.stderr);
    if !err.trim().is_empty() {
        text.push('\n');
        text.push_str(&err);
    }
    Ok((text, o.code, o.timed_out))
}

/// Godot's output without the banner and blank lines; errors first if there are many lines.
fn tidy(out: &str) -> String {
    let lines: Vec<&str> = out.lines().map(str::trim_end).filter(|l| !l.trim().is_empty() && !l.starts_with("Godot Engine v")).collect();
    let errs: Vec<&str> = lines.iter().copied().filter(|l| l.contains("ERROR") || l.contains("Error") || l.contains("error:") || l.trim_start().starts_with("at:")).collect();
    let body = lines.join("\n");
    if body.len() > 6000 && !errs.is_empty() {
        return format!("{} error lines:\n{}\n\nfull output (cut):\n{}", errs.len(), head_tail(&errs.join("\n"), 4000, 1000), head_tail(&body, 1500, 1500));
    }
    head_tail(&body, 5000, 3000)
}

fn project_dir(a: &Json) -> Result<PathBuf, String> {
    let p = clean_path(a.get("project").or_else(|| a.get("folder")).and_then(Json::str).ok_or("missing argument: project")?);
    let dir = if p.file_name().is_some_and(|n| n == "project.godot") { p.parent().map(Path::to_path_buf).unwrap_or(p) } else { p };
    if !dir.join("project.godot").is_file() {
        return Err(format!("{} has no project.godot (create one with new_project)", dir.display()));
    }
    Ok(dir)
}

fn call(name: &str, a: &Json) -> Result<String, String> {
    match name {
        "version" => run_godot(&["--version"], 30).map(|(t, _, _)| format!("{} ({})", t.trim(), godot().map(|p| p.display().to_string()).unwrap_or_default())),
        "new_project" => {
            let dir = clean_path(a.get("folder").and_then(Json::str).ok_or("missing argument: folder")?);
            let name = a.get("name").and_then(Json::str).unwrap_or("New Game").replace('"', "'");
            let file = dir.join("project.godot");
            if file.exists() {
                return Err(format!("{} already exists", file.display()));
            }
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            // the feature tag is the engine's major.minor, from `--version` (e.g. 4.8.stable...)
            let ver = run_godot(&["--version"], 30).ok().map(|(t, _, _)| t.trim().split('.').take(2).collect::<Vec<_>>().join(".")).filter(|v| v.contains('.')).unwrap_or_else(|| "4.8".into());
            let main = a.get("main_scene").and_then(Json::str).map(|s| format!("run/main_scene=\"{s}\"\n")).unwrap_or_default();
            let body = format!(
                "; Engine configuration file.\n\nconfig_version=5\n\n[application]\n\nconfig/name=\"{name}\"\n{main}config/features=PackedStringArray(\"{ver}\")\n\n[rendering]\n\nrenderer/rendering_method=\"gl_compatibility\"\n"
            );
            std::fs::write(&file, body).map_err(|e| format!("{}: {e}", file.display()))?;
            Ok(format!("created {} (Godot {ver}). Write scenes (.tscn) and scripts (.gd) in that folder, then use check and run.", file.display()))
        }
        "check" => {
            let dir = project_dir(a)?;
            let d = dir.to_string_lossy().into_owned();
            // Fast single-script mode: skip full import & 60-script scan when caller names one .gd file
            if let Some(single) = a.get("script").and_then(Json::str).map(str::trim).filter(|s| !s.is_empty()) {
                let res = if single.starts_with("res://") {
                    single.to_string()
                } else {
                    let p = clean_path(single);
                    let rel = p.strip_prefix(&dir).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                    format!("res://{}", rel.trim_start_matches('/'))
                };
                let (o, code, timed_out) = run_godot(&["--headless", "--path", &d, "--check-only", "--script", &res], 30)?;
                let o = tidy(&o);
                let bad = code.unwrap_or(0) != 0 || o.contains("ERROR") || o.contains("Error");
                return Ok(if timed_out {
                    format!("{res}: timed out after 30 s\n{o}")
                } else if bad {
                    format!("{res}:\n{o}")
                } else {
                    format!("ok: {res}{}", if o.is_empty() { String::new() } else { format!("\n{o}") })
                });
            }
            let force_import = matches!(a.get("reimport"), Some(Json::Bool(true)));
            let need_import = force_import || !dir.join(".godot").is_dir();
            let (mut t, timed_out) = if need_import {
                let (out, _, to) = run_godot(&["--headless", "--path", &d, "--editor", "--quit"], 120)?;
                (tidy(&out), to)
            } else {
                (String::new(), false)
            };
            // Parse every .gd script in parallel (up to 4 workers) instead of serial cold starts.
            let mut scripts: Vec<String> = Vec::new();
            let mut stack = vec![dir.clone()];
            while let Some(p) = stack.pop() {
                let Ok(rd) = std::fs::read_dir(&p) else { continue };
                for e in rd.flatten() {
                    let path = e.path();
                    let name = e.file_name().to_string_lossy().into_owned();
                    if path.is_dir() {
                        if !name.starts_with('.') && name != "addons" {
                            stack.push(path);
                        }
                    } else if name.ends_with(".gd") && scripts.len() < 60 {
                        let rel = path.strip_prefix(&dir).unwrap_or(&path).to_string_lossy().replace('\\', "/");
                        scripts.push(format!("res://{rel}"));
                    }
                }
            }
            scripts.sort();
            let t0 = std::time::Instant::now();
            let workers = scripts.len().min(4).max(1);
            let next = std::sync::atomic::AtomicUsize::new(0);
            let stopped = std::sync::atomic::AtomicBool::new(false);
            let errs = std::sync::Mutex::new(Vec::<(usize, String)>::new());
            std::thread::scope(|scope| {
                for _ in 0..workers {
                    scope.spawn(|| loop {
                        if t0.elapsed() > Duration::from_secs(90) {
                            stopped.store(true, std::sync::atomic::Ordering::Relaxed);
                            break;
                        }
                        let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(res) = scripts.get(idx) else { break };
                        if let Ok((o, code, _)) = run_godot(&["--headless", "--path", &d, "--check-only", "--script", res], 30) {
                            let o = tidy(&o);
                            if code.unwrap_or(0) != 0 || o.contains("ERROR") || o.contains("Error") {
                                if let Ok(mut g) = errs.lock() {
                                    g.push((idx, format!("{res}:\n{o}")));
                                }
                            }
                        }
                    });
                }
            });
            if let Ok(mut g) = errs.into_inner() {
                g.sort_by_key(|(idx, _)| *idx);
                for (_, msg) in g {
                    if !t.is_empty() {
                        t.push('\n');
                    }
                    t.push_str(&msg);
                }
            }
            if stopped.load(std::sync::atomic::Ordering::Relaxed) {
                t.push_str("\n(stopped checking scripts after 90 s)");
            }
            let bad = t.contains("ERROR") || t.contains("Error");
            Ok(if timed_out {
                format!("the import didn't finish within 120 s\n{t}")
            } else if bad {
                t
            } else {
                format!("no errors found in {} ({} scripts checked){}", dir.display(), scripts.len(), if t.is_empty() { String::new() } else { format!("\n{t}") })
            })
        }
        "run" => {
            let dir = project_dir(a)?;
            let secs = a.get("seconds").and_then(Json::num).unwrap_or(8.0).clamp(1.0, 60.0) as u64;
            let window = matches!(a.get("window"), Some(Json::Bool(true)));
            let d = dir.to_string_lossy().into_owned();
            let frames = (secs * 60).to_string();
            let mut args: Vec<&str> = Vec::new();
            if !window {
                args.push("--headless");
            }
            args.extend(["--path", d.as_str()]);
            let scene = a.get("scene").and_then(Json::str).filter(|s| !s.trim().is_empty());
            if let Some(s) = scene {
                args.push(s);
            }
            args.extend(["--quit-after", frames.as_str()]);
            let (out, code, timed_out) = run_godot(&args, secs + 30)?;
            let t = tidy(&out);
            let head = if timed_out { format!("stopped after {} s", secs + 30) } else { format!("ran {secs} s, exit code {}", code.map_or("?".into(), |c| c.to_string())) };
            Ok(if t.is_empty() { format!("{head}, no output") } else { format!("{head}\n{t}") })
        }
        _ => Err(format!("unknown tool {name}; the tools are version, new_project, check, run")),
    }
}

/// Serves the Godot tools over MCP on stdin/stdout.
pub fn serve() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = json::parse(line.trim_start_matches('\u{feff}').trim()) else { continue };
        let Some(id) = msg.get("id").cloned() else { continue }; // notifications need no reply
        let method = msg.get("method").and_then(Json::str).unwrap_or("");
        let result = match method {
            "initialize" => {
                let pv = msg.get("params").and_then(|p| p.get("protocolVersion")).and_then(Json::str).unwrap_or("2025-06-18");
                format!("{{\"protocolVersion\":{},\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"godot\",\"version\":\"{}\"}}}}", json::quote(pv), env!("CARGO_PKG_VERSION"))
            }
            "tools/list" => TOOLS.replace('\n', ""),
            "tools/call" => {
                let p = msg.get("params");
                let name = p.and_then(|p| p.get("name")).and_then(Json::str).unwrap_or("");
                let empty = Json::Obj(Vec::new());
                let args = p.and_then(|p| p.get("arguments")).unwrap_or(&empty);
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(name, args))).unwrap_or_else(|_| Err(format!("{name} failed inside kit")));
                match r {
                    Ok(t) => crate::tool_result(&t, false),
                    Err(e) => crate::tool_result(&e, true),
                }
            }
            "ping" => "{}".into(),
            _ => {
                let _ = writeln!(out, "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":-32601,\"message\":\"unknown method\"}}}}", json::write(&id));
                let _ = out.flush();
                continue;
            }
        };
        if writeln!(out, "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{result}}}", json::write(&id)).and_then(|_| out.flush()).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tool_list_is_valid_json() {
        let v = crate::json::parse(&super::TOOLS.replace('\n', "")).expect("TOOLS parses");
        assert!(v.get("tools").is_some());
    }
}
