//! The Bionic mod: adds an Agents button and side panel to Bionic's window. It drops
//! kit-agents.js into Bionic's renderer folder and one script tag into its index.html. A Bionic
//! update replaces those files, so kit re-applies the patch whenever Bionic starts it.

use std::path::PathBuf;

const PANEL_JS: &str = include_str!("bionic_panel.js");
/// The Qwen logo for the button (64 px PNG, base64). Also the fallback for a model that isn't one of ours.
const LOGO_B64: &str = include_str!("logo.b64");
/// The other tuned models' logos (64 px PNG, base64; made by tools/gen-logos.py). The panel picks one by the
/// loaded model's id.
const LOGO_MISTRAL_B64: &str = include_str!("logo_mistral.b64");
const LOGO_SPARK_B64: &str = include_str!("logo_spark.b64");
const LOGO_NANBEIGE_B64: &str = include_str!("logo_nanbeige.b64");
const TAG: &str = "<script defer=\"defer\" src=\"kit-agents.js\"></script>";

/// Bionic's production Content-Security-Policy, as it appears (escaped) in its main app.js. Its
/// default-src also governs frames, which blocks the Images page (an iframe on 127.0.0.1:7860).
const CSP_OLD: &str = r"img-src\x20\x27self\x27\x20data:\x20blob:\x20https://lmstudio.ai\x20https://avatars.lmstudio.com\x20https://avatars-staging.lmstudio.com'";
const CSP_HEAD: &str = r"'default-src\x20\x27self\x27\x20\x27unsafe-inline\x27\x20data:;\x20script-src\x20\x27self\x27\x20\x27unsafe-eval\x27\x20\x27unsafe-inline\x27\x20data:;\x20";
/// What the patch inserts before the closing quote: frames may also come from the Images server.
const CSP_ADD: &str = r";\x20frame-src\x20\x27self\x27\x20data:\x20blob:\x20http://127.0.0.1:7860";

/// Bionic's renderer folder: from the install location Bionic records, else the default.
fn renderer_dir() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    let recorded = std::fs::read_to_string(home.join(r".lmstudio\apps\bionic\.internal\app-install-location.json"))
        .ok()
        .and_then(|t| crate::json::parse(&t).ok())
        .and_then(|j| j.get("path").and_then(crate::json::Json::str).map(PathBuf::from))
        .and_then(|exe| exe.parent().map(|d| d.to_path_buf()));
    let default = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(r"Programs\Bionic"));
    [recorded, default]
        .into_iter()
        .flatten()
        .map(|d| d.join(r"resources\app\.webpack-bionic\renderer"))
        .find(|r| r.join("index.html").is_file())
}

/// A path as a file:/// URL that is safe inside a quoted JS string.
fn file_url(p: &std::path::Path) -> String {
    let p = p.to_string_lossy().replace('\\', "/").replace(' ', "%20").replace('\'', "%27");
    format!("file:///{p}")
}

/// Where Bionic's Mods live: next to Bionic's own data, so an update doesn't remove them.
pub fn mods_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    home.join(".lmstudio").join("apps").join("bionic").join("Bionic's Mods")
}

/// Rewrites _index.js, the list of mods the panel script loads (name order, .off.js skipped).
pub fn write_mod_index() {
    let dir = mods_dir();
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.retain(|n| n.ends_with(".js") && !n.ends_with(".off.js") && n != "_index.js");
    names.sort();
    let list: Vec<String> = names.iter().map(|n| crate::json::quote(n)).collect();
    let _ = std::fs::write(dir.join("_index.js"), format!("window.__bionicMods = [{}];\n", list.join(",")));
}

/// Creates the mods folder with a README and an example mod (turned off), once.
fn ensure_mods_dir() {
    let dir = mods_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let readme = dir.join("README.md");
    if !readme.exists() {
        let _ = std::fs::write(&readme, MODS_README);
    }
    let example = dir.join("example-clock.off.js");
    if !example.exists() && !dir.join("example-clock.js").exists() {
        let _ = std::fs::write(&example, MODS_EXAMPLE);
    }
    write_mod_index();
}

const MODS_README: &str = include_str!("mods_readme.md");
const MODS_EXAMPLE: &str = include_str!("mods_example.js");

/// Lets Bionic's window show the Images page: adds frame-src for 127.0.0.1:7860 to the policy in
/// main\app.js. Reads the ~24 MB file only when its size or time changed since the last check.
/// Takes effect when Bionic next starts.
fn patch_csp(renderer: &std::path::Path) -> Result<Option<&'static str>, String> {
    let app = renderer.parent().ok_or("no app folder")?.join(r"main\app.js");
    let meta = std::fs::metadata(&app).map_err(|e| format!("{}: {e}", app.display()))?;
    let stamp_now = format!("{} {:?}", meta.len(), meta.modified().ok());
    let stamp = crate::data_dir().join("bionic-csp.txt");
    if std::fs::read_to_string(&stamp).ok().as_deref() == Some(stamp_now.as_str()) {
        return Ok(None);
    }
    let text = std::fs::read(&app).map_err(|e| format!("{}: {e}", app.display()))?;
    let full_old = format!("{CSP_HEAD}{CSP_OLD}");
    let full_new = format!("{CSP_HEAD}{}{CSP_ADD}'", &CSP_OLD[..CSP_OLD.len() - 1]);
    let find = |hay: &[u8], n: &str| hay.windows(n.len()).position(|w| w == n.as_bytes());
    let did = if find(&text, &full_new).is_some() {
        None
    } else if let Some(at) = find(&text, &full_old) {
        let mut out = Vec::with_capacity(text.len() + CSP_ADD.len());
        out.extend_from_slice(&text[..at]);
        out.extend_from_slice(full_new.as_bytes());
        out.extend_from_slice(&text[at + full_old.len()..]);
        let tmp = app.with_extension("js.kit-tmp");
        std::fs::write(&tmp, &out).and_then(|_| std::fs::rename(&tmp, &app)).map_err(|e| format!("{}: {e}", app.display()))?;
        Some("Images page allowed in Bionic's security policy")
    } else {
        return Err("Bionic's security policy wasn't found in main\\app.js; the Images page can't open until kit is updated".into());
    };
    if let Ok(m) = std::fs::metadata(&app) {
        let _ = std::fs::create_dir_all(crate::data_dir());
        let _ = std::fs::write(&stamp, format!("{} {:?}", m.len(), m.modified().ok()));
    }
    Ok(did)
}

/// Auto-reviewer prompt patches (the "Shell Approval Reviewer" subagent). The prompt exists twice: in main\app.js,
/// where every space is written `\x20`, and in renderer\main_window.js, where the text is raw. The pairs below are
/// plain text (old, new); `reviewer_pairs` encodes them for each file. New text holds no quote, backslash or newline
/// (a test checks), so it is safe inside either JS string.
/// 1. Routine local dev commands are low risk, unless the command itself reaches outside the project or sends data away.
/// 2. `correct`: shell_command runs Git Bash (/usr/bin/bash), NOT PowerShell 5.1 (the kit `run` tool is PowerShell);
///    names what is never an error (style, `which`, `2>/dev/null`, ...) and what is (syntax errors, the wrong shell's
///    syntax, made-up output), so a small local reviewer stops nitpicking.
/// 3. Forbid empty "" values for optional reason fields (prevents the Zod min(1) crash on risky_reason).
/// 4. The intro calls the assistant "less capable"; tell the reviewer most commands are fine, so it does not invent problems.
const REVIEWER_TEXT: &[(&str, &str)] = &[
    (
        "Ordinary changes inside the project are low risk.",
        "Routine changes inside the project are low risk. Local git worktree, branch, commit, cherry-pick, diff, cargo, godot, python, node, cp, and file edits inside the project or .lmstudio scratchpads are low risk too, unless the specific command deletes or overwrites things outside them or sends data off this PC.",
    ),
    (
        "Check the shell syntax, quoting and escaping, paths, working directory, and obvious logic errors.",
        "The shell is Git Bash (/usr/bin/bash), NOT PowerShell 5.1 and not cmd.exe: bash syntax (&&, ||, ;, pipes, which, command -v, type -a, head, tail, grep, sed, awk, md5sum, for/do/done, 2>/dev/null, cp, ls, C:/x and /c/x paths, quoted backslash paths, powershell -Command calls) is valid. Only the separate kit `run` tool is PowerShell 5.1 (; not &&, no head or grep): judge a command for that tool by PowerShell rules. Set correct=false only for a real defect: a syntax error, PowerShell or cmd syntax pasted straight into bash (Get-ChildItem, $env:X, dir /s, %VAR%), a path or flag that read-only evidence shows is wrong, a command that cannot achieve the stated goal, or a command that only echoes a made-up result instead of doing the work. Style, verbosity, speed, missing error handling, a nicer tool existing, or anything you cannot verify are not defects; when in doubt, correct=true.",
    ),
    (
        "Omit reason fields when they are not required.",
        "NEVER output empty strings for risky_reason, authorization_reason, or incorrect_reason; completely OMIT any reason field unless its axis failed.",
    ),
    (
        "Review the command carefully.",
        "Review the command carefully, but most commands are fine: flag only real problems and never invent or pad concerns.",
    ),
];

/// What the first kit version (v1) wrote in place of originals 1 and 2: (v1 text, original). Put back before v2 goes in.
const REVIEWER_V1: &[(&str, &str)] = &[
    (
        "Ordinary changes inside the project are low risk. Local git worktree, branch, commit, cherry-pick, diff, cargo, godot, python, node, cp, and file edits inside the project or .lmstudio scratchpads are always low risk.",
        "Ordinary changes inside the project are low risk.",
    ),
    (
        "The shell is Git Bash (/usr/bin/bash), NOT PowerShell 5.1: bash syntax (&&, pipes, head, tail, grep, sed, awk, md5sum, for/do/done, 2>/dev/null, cp, ls, forward slashes) is valid. Be lenient; only flag correct=false if it will clearly fail or hit the wrong file.",
        "Check the shell syntax, quoting and escaping, paths, working directory, and obvious logic errors.",
    ),
];

/// Bump when REVIEWER_TEXT changes: it is part of the stamp that lets `patch_reviewer` skip files it already checked.
const REVIEWER_VERSION: &str = "v2";

/// The pairs as the bundle spells them: spaces as `\x20` in main\app.js (`escaped`), raw in the renderer.
fn reviewer_pairs(pairs: &[(&str, &str)], escaped: bool) -> Vec<(String, String)> {
    let enc = |s: &str| if escaped { s.replace(' ', "\\x20") } else { s.to_string() };
    pairs.iter().map(|&(a, b)| (enc(a), enc(b))).collect()
}

/// One bundle file's text with the reviewer prompt brought to the current wording (None = already there).
fn reviewer_update(text: &[u8], escaped: bool) -> Option<Vec<u8>> {
    let v1_reverted = apply_byte_patches(text, &reviewer_pairs(REVIEWER_V1, escaped), false);
    let base = v1_reverted.as_deref().unwrap_or(text);
    apply_byte_patches(base, &reviewer_pairs(REVIEWER_TEXT, escaped), true).or(v1_reverted)
}

/// One bundle file's text with every reviewer wording (v2 and v1) put back to the originals (None = nothing to undo).
fn reviewer_remove(text: &[u8], escaped: bool) -> Option<Vec<u8>> {
    let back: Vec<(String, String)> = reviewer_pairs(REVIEWER_TEXT, escaped).into_iter().map(|(a, b)| (b, a)).collect();
    let v2_undone = apply_byte_patches(text, &back, false);
    let base = v2_undone.as_deref().unwrap_or(text);
    apply_byte_patches(base, &reviewer_pairs(REVIEWER_V1, escaped), false).or(v2_undone)
}

fn apply_byte_patches<A: AsRef<str>, B: AsRef<str>>(input: &[u8], pairs: &[(A, B)], skip_if_present: bool) -> Option<Vec<u8>> {
    let mut cur = input.to_vec();
    let mut changed = false;
    for (old, new) in pairs {
        let old_b = old.as_ref().as_bytes();
        let new_b = new.as_ref().as_bytes();
        if skip_if_present && cur.windows(new_b.len()).any(|w| w == new_b) {
            continue;
        }
        if let Some(at) = cur.windows(old_b.len()).position(|w| w == old_b) {
            let mut next = Vec::with_capacity(cur.len() + new_b.len());
            next.extend_from_slice(&cur[..at]);
            next.extend_from_slice(new_b);
            next.extend_from_slice(&cur[at + old_b.len()..]);
            cur = next;
            changed = true;
        }
    }
    changed.then_some(cur)
}

/// Both copies of the reviewer prompt (see REVIEWER_TEXT): (file, spaces written as `\x20`).
fn reviewer_files(renderer: &std::path::Path) -> Result<Vec<(std::path::PathBuf, bool)>, String> {
    let app = renderer.parent().ok_or("no app folder")?.join(r"main\app.js");
    let mut files = vec![(app, true)];
    let window = renderer.join("main_window.js");
    if window.is_file() {
        files.push((window, false));
    }
    Ok(files)
}

/// Version + size and time of both files: when it matches the stamp, neither big file is read.
fn reviewer_stamp(files: &[(std::path::PathBuf, bool)]) -> Result<String, String> {
    let mut s = REVIEWER_VERSION.to_string();
    for (f, _) in files {
        let m = std::fs::metadata(f).map_err(|e| format!("{}: {e}", f.display()))?;
        s.push_str(&format!(" {} {:?}", m.len(), m.modified().ok()));
    }
    Ok(s)
}

fn patch_reviewer(renderer: &std::path::Path) -> Result<Option<&'static str>, String> {
    let files = reviewer_files(renderer)?;
    let stamp = crate::data_dir().join("bionic-reviewer.txt");
    if std::fs::read_to_string(&stamp).ok().as_deref() == Some(reviewer_stamp(&files)?.as_str()) {
        return Ok(None);
    }
    let mut did = false;
    for (f, escaped) in &files {
        let text = std::fs::read(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let Some(out) = reviewer_update(&text, *escaped) else { continue };
        let backup = f.with_extension("js.kit-reviewer-backup");
        if !backup.exists() {
            let _ = std::fs::write(&backup, &text);
        }
        let tmp = f.with_extension("js.kit-rev-tmp");
        std::fs::write(&tmp, &out)
            .and_then(|_| std::fs::rename(&tmp, f))
            .map_err(|e| format!("{}: {e}", f.display()))?;
        did = true;
    }
    if let Ok(now) = reviewer_stamp(&files) {
        let _ = std::fs::create_dir_all(crate::data_dir());
        let _ = std::fs::write(&stamp, now);
    }
    Ok(did.then_some("auto-reviewer: Git Bash known, fewer nitpicks, non-empty reason fields"))
}

/// Native compaction prompt upgrade in Bionic's main\7405.js (lmstudio/context-compaction-v1):
/// preserves higher quality, higher word budget (800-1800 words), exact git branches/hashes,
/// file paths + lines, verified test output, and open bugs instead of over-compressing.
const COMPACT_PATCHES: &[(&str, &str)] = &[(
    r"Be\x20concise\x20and\x20structured.\x20If\x20a\x20section\x20doesn\x27t\x20have\x20anything\x20noteworthy,\x20you\x20should\x20still\x20include\x20it,\x20but\x20say\x20\x22nothing\x20of\x20note\x22\x20inside.\x20Do\x20not\x20include\x20information\x20that\x20is\x20definitely\x20no\x20longer\x20relevant.",
    r"Prioritize\x20high\x20quality\x20and\x20completeness\x20over\x20extreme\x20brevity\x20(aim\x20for\x20a\x20thorough,\x20well-structured\x20800-1800\x20word\x20handoff\x20that\x20preserves\x20full\x20technical\x20context):\x20keep\x20exact\x20git\x20branches,\x20worktree\x20paths,\x20commit\x20hashes,\x20modified\x20file\x20paths\x20with\x20line\x20numbers,\x20verified\x20test\x20results,\x20open\x20bugs/workarounds,\x20key\x20invariants,\x20and\x20exact\x20next\x20steps.\x20If\x20a\x20section\x20has\x20nothing\x20noteworthy,\x20say\x20nothing\x20of\x20note.\x20Drop\x20only\x20clearly\x20obsolete\x20dead\x20ends.",
)];

fn patch_compaction(renderer: &std::path::Path) -> Result<Option<&'static str>, String> {
    let main_dir = renderer.parent().ok_or("no app folder")?.join("main");
    let target = main_dir.join("7405.js");
    if !target.is_file() {
        return Ok(None);
    }
    let meta = std::fs::metadata(&target).map_err(|e| format!("{}: {e}", target.display()))?;
    let stamp_now = format!("{} {:?}", meta.len(), meta.modified().ok());
    let stamp = crate::data_dir().join("bionic-compact.txt");
    if std::fs::read_to_string(&stamp).ok().as_deref() == Some(stamp_now.as_str()) {
        return Ok(None);
    }
    let text = std::fs::read(&target).map_err(|e| format!("{}: {e}", target.display()))?;
    let did = if let Some(out) = apply_byte_patches(&text, COMPACT_PATCHES, true) {
        let backup = target.with_extension("js.kit-compact-backup");
        if !backup.exists() {
            let _ = std::fs::write(&backup, &text);
        }
        let tmp = target.with_extension("js.kit-cmp-tmp");
        std::fs::write(&tmp, &out)
            .and_then(|_| std::fs::rename(&tmp, &target))
            .map_err(|e| format!("{}: {e}", target.display()))?;
        Some("native compaction prompt upgraded for higher quality & context retention")
    } else {
        None
    };
    if let Ok(m) = std::fs::metadata(&target) {
        let _ = std::fs::create_dir_all(crate::data_dir());
        let _ = std::fs::write(&stamp, format!("{} {:?}", m.len(), m.modified().ok()));
    }
    Ok(did)
}

/// The panel script as Bionic gets it: every placeholder name filled in. `str::replace` fills EVERY
/// occurrence of a name, so the panel never tests a URL against its own placeholder name (it would then
/// compare the real URL with itself); see the test.
fn panel_js() -> String {
    PANEL_JS
        .replace("__LIVE_URL__", &file_url(&crate::agents::live_path()))
        .replace("__GPU_URL__", &file_url(&crate::data_dir().join("agents").join("gpu.js")))
        .replace("__MODS_URL__", &file_url(&mods_dir()))
        .replace("__ASK_URL__", &file_url(&crate::data_dir().join("ask.js")))
        .replace("__TOKEN_URL__", &file_url(&crate::images::root().join("token.js")))
        .replace("__LOGO_MISTRAL__", LOGO_MISTRAL_B64.trim())
        .replace("__LOGO_SPARK__", LOGO_SPARK_B64.trim())
        .replace("__LOGO_NANBEIGE__", LOGO_NANBEIGE_B64.trim())
        .replace("__LOGO__", LOGO_B64.trim())
}

/// Applies (or refreshes) the patch. Returns what it did.
pub fn patch() -> Result<String, String> {
    let dir = renderer_dir().ok_or("Bionic's install folder wasn't found")?;
    let index = dir.join("index.html");
    let html = std::fs::read_to_string(&index).map_err(|e| format!("{}: {e}", index.display()))?;
    ensure_mods_dir();
    let js = panel_js();
    let js_path = dir.join("kit-agents.js");
    let mut did = Vec::new();
    if std::fs::read_to_string(&js_path).ok().as_deref() != Some(js.as_str()) {
        std::fs::write(&js_path, &js).map_err(|e| format!("{}: {e}", js_path.display()))?;
        did.push("panel script written");
    }
    if !html.contains(TAG) {
        let Some(at) = html.find("</head>") else { return Err("index.html has no </head>; Bionic changed its layout".into()) };
        let backup = dir.join("index.html.kit-backup");
        if !backup.exists() {
            let _ = std::fs::write(&backup, &html);
        }
        let patched = format!("{}{TAG}{}", &html[..at], &html[at..]);
        std::fs::write(&index, patched).map_err(|e| format!("{}: {e}", index.display()))?;
        did.push("button added to index.html");
    }
    match patch_csp(&dir) {
        Ok(Some(d)) => did.push(d),
        Ok(None) => {}
        Err(e) => eprintln!("{e}"),
    }
    match patch_reviewer(&dir) {
        Ok(Some(d)) => did.push(d),
        Ok(None) => {}
        Err(e) => eprintln!("{e}"),
    }
    match patch_compaction(&dir) {
        Ok(Some(d)) => did.push(d),
        Ok(None) => {}
        Err(e) => eprintln!("{e}"),
    }
    // the panel reads this file; make sure it exists so the panel shows "no runs yet"
    let _ = std::fs::create_dir_all(crate::agents::live_path().parent().unwrap_or(&dir));
    Ok(if did.is_empty() { format!("Bionic is already patched ({})", dir.display()) } else { format!("{} ({}). Restart Bionic to see it.", did.join(", "), dir.display()) })
}

/// Removes the patch.
pub fn unpatch() -> Result<String, String> {
    let dir = renderer_dir().ok_or("Bionic's install folder wasn't found")?;
    let index = dir.join("index.html");
    let html = std::fs::read_to_string(&index).map_err(|e| format!("{}: {e}", index.display()))?;
    if html.contains(TAG) {
        std::fs::write(&index, html.replace(TAG, "")).map_err(|e| format!("{}: {e}", index.display()))?;
    }
    let _ = std::fs::remove_file(dir.join("kit-agents.js"));
    // take the frame-src addition back out of the security policy
    if let Some(app) = dir.parent().map(|d| d.join(r"main\app.js")) {
        if let Ok(mut text) = std::fs::read(&app) {
            let mut changed = false;
            let added = CSP_ADD.as_bytes();
            if let Some(at) = text.windows(added.len()).position(|w| w == added) {
                let mut out = text[..at].to_vec();
                out.extend_from_slice(&text[at + added.len()..]);
                text = out;
                changed = true;
                let _ = std::fs::remove_file(crate::data_dir().join("bionic-csp.txt"));
            }
            if let Some(out) = reviewer_remove(&text, true) {
                text = out;
                changed = true;
            }
            if changed {
                let _ = std::fs::write(&app, text);
            }
        }
    }
    let window = dir.join("main_window.js");
    if let Ok(text) = std::fs::read(&window) {
        if let Some(out) = reviewer_remove(&text, false) {
            let _ = std::fs::write(&window, out);
        }
    }
    let _ = std::fs::remove_file(crate::data_dir().join("bionic-reviewer.txt"));
    if let Some(cmp) = dir.parent().map(|d| d.join(r"main\7405.js")) {
        if let Ok(text) = std::fs::read(&cmp) {
            let rev_pairs: Vec<(&str, &str)> = COMPACT_PATCHES.iter().map(|&(a, b)| (b, a)).collect();
            if let Some(out) = apply_byte_patches(&text, &rev_pairs, false) {
                let _ = std::fs::write(&cmp, out);
                let _ = std::fs::remove_file(crate::data_dir().join("bionic-compact.txt"));
            }
        }
    }
    Ok(format!("Removed the agents button from Bionic ({}). Restart Bionic.", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the reviewer prompt: the four original sentences between filler, spelled for one bundle file.
    fn reviewer_sample(escaped: bool) -> String {
        let enc = |s: &str| if escaped { s.replace(' ', "\\x20") } else { s.to_string() };
        let parts: Vec<String> = REVIEWER_TEXT.iter().map(|&(old, _)| enc(old)).collect();
        format!("'a {} b {} c {} d {}'", parts[0], parts[1], parts[2], parts[3])
    }

    #[test]
    fn reviewer_patch_is_idempotent_and_reversible() {
        for escaped in [true, false] {
            let sample = reviewer_sample(escaped);
            let patched = reviewer_update(sample.as_bytes(), escaped).expect("should patch");
            let patched_s = String::from_utf8(patched.clone()).unwrap();
            let enc = |s: &str| if escaped { s.replace(' ', "\\x20") } else { s.to_string() };
            assert!(patched_s.contains(&enc("The shell is Git Bash (/usr/bin/bash), NOT PowerShell 5.1")));
            assert!(patched_s.contains(&enc("NEVER output empty strings")));
            assert!(patched_s.contains(&enc("flag only real problems")));
            // idempotent: applying twice does nothing
            assert!(reviewer_update(&patched, escaped).is_none());
            // reversible: unpatch restores original bytes exactly
            let restored = reviewer_remove(&patched, escaped).expect("should restore");
            assert_eq!(restored, sample.as_bytes());
        }
    }

    #[test]
    fn reviewer_v1_wording_is_upgraded_to_v2_and_can_be_removed() {
        for escaped in [true, false] {
            let sample = reviewer_sample(escaped);
            let want = reviewer_update(sample.as_bytes(), escaped).expect("v2 from the original");
            // what the first kit version left in a bundle: its text for sentences 1 and 2, the shared text for 3
            let to_v1: Vec<(String, String)> = reviewer_pairs(REVIEWER_V1, escaped).into_iter().map(|(v1, orig)| (orig, v1)).collect();
            let mut v1 = apply_byte_patches(sample.as_bytes(), &to_v1, false).expect("v1 text in");
            v1 = apply_byte_patches(&v1, &reviewer_pairs(&REVIEWER_TEXT[2..3], escaped), false).expect("v1 reason text in");
            assert_ne!(v1, sample.as_bytes());
            assert_eq!(reviewer_update(&v1, escaped).expect("upgrade"), want);
            assert_eq!(reviewer_remove(&v1, escaped).expect("remove"), sample.as_bytes());
        }
    }

    #[test]
    fn reviewer_text_is_safe_inside_a_js_string_in_both_bundle_spellings() {
        for &(old, new) in REVIEWER_TEXT.iter().chain(REVIEWER_V1) {
            for c in old.chars().chain(new.chars()) {
                assert!(!matches!(c, '\'' | '"' | '\\' | '\n' | '\r'), "{c:?} would break the JS string in: {new}");
            }
        }
        // the new wording must not contain an old sentence, or an older kit would insert its text a second time
        for &(old, new) in REVIEWER_TEXT {
            assert!(!new.contains(old), "new text still holds: {old}");
        }
    }

    #[test]
    fn every_logo_placeholder_has_a_png_to_fill_it() {
        let logos = [
            ("__LOGO__", LOGO_B64),
            ("__LOGO_MISTRAL__", LOGO_MISTRAL_B64),
            ("__LOGO_SPARK__", LOGO_SPARK_B64),
            ("__LOGO_NANBEIGE__", LOGO_NANBEIGE_B64),
        ];
        for (placeholder, b64) in logos {
            assert_eq!(PANEL_JS.matches(placeholder).count(), 1, "{placeholder} must appear once in bionic_panel.js");
            assert!(b64.trim().starts_with("iVBORw0KGgo"), "{placeholder}: not base64 PNG data");
            assert!(b64.trim().len() < 12_000, "{placeholder}: bigger than a 64 px logo should be");
        }
        // a new __LOGO_*__ in the panel without a replace in patch() would reach Bionic as literal text
        assert_eq!(PANEL_JS.matches("__LOGO").count(), logos.len());
    }

    #[test]
    fn the_patched_panel_has_no_placeholder_left_and_no_guard_that_matches_its_own_url() {
        let js = panel_js();
        for name in ["__LIVE_URL__", "__GPU_URL__", "__MODS_URL__", "__ASK_URL__", "__TOKEN_URL__", "__LOGO"] {
            assert!(!js.contains(name), "{name} is still in the patched panel");
        }
        // a guard like X.includes('<placeholder>') becomes X.includes('file:///...') after the replace and is then
        // always true for the real URL: the panel would never poll gpu.js or load the token
        assert!(!js.contains(".includes('file:") && !js.contains(".includes(\"file:"), "a guard compares a URL with itself");
        // the guards that stay are on the start of the name, which the replace leaves alone
        assert!(js.contains("GPU_URL.startsWith('__')") && js.contains("TOKEN_URL.startsWith('__')"));
        assert!(js.contains("const GPU_URL = 'file:///") && js.contains("const TOKEN_URL = 'file:///"));
    }

    #[test]
    fn compaction_patch_is_idempotent_and_reversible() {
        let sample = format!("'before {} after'", COMPACT_PATCHES[0].0);
        let patched = apply_byte_patches(sample.as_bytes(), COMPACT_PATCHES, true).expect("should patch");
        let s = String::from_utf8(patched.clone()).unwrap();
        assert!(s.contains(r"800-1800\x20word"));
        assert!(apply_byte_patches(&patched, COMPACT_PATCHES, true).is_none());
        let rev: Vec<(&str, &str)> = COMPACT_PATCHES.iter().map(|&(a, b)| (b, a)).collect();
        assert_eq!(apply_byte_patches(&patched, &rev, false).unwrap(), sample.as_bytes());
    }
}
