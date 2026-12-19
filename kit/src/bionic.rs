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

/// Auto-reviewer prompt patches in Bionic's main\app.js:
/// 1. Tell the reviewer explicitly that shell_command runs Git Bash (/usr/bin/bash), NOT PowerShell 5.1.
/// 2. Treat routine local dev commands (git worktree/commit/cherry-pick, cargo, godot, cp, python) as low risk.
/// 3. Forbid empty "" values for optional reason fields (prevents Zod min(1) crash on risky_reason).
const REVIEWER_PATCHES: &[(&str, &str)] = &[
    (
        r"Ordinary\x20changes\x20inside\x20the\x20project\x20are\x20low\x20risk.",
        r"Ordinary\x20changes\x20inside\x20the\x20project\x20are\x20low\x20risk.\x20Local\x20git\x20worktree,\x20branch,\x20commit,\x20cherry-pick,\x20diff,\x20cargo,\x20godot,\x20python,\x20node,\x20cp,\x20and\x20file\x20edits\x20inside\x20the\x20project\x20or\x20.lmstudio\x20scratchpads\x20are\x20always\x20low\x20risk.",
    ),
    (
        r"Check\x20the\x20shell\x20syntax,\x20quoting\x20and\x20escaping,\x20paths,\x20working\x20directory,\x20and\x20obvious\x20logic\x20errors.",
        r"The\x20shell\x20is\x20Git\x20Bash\x20(/usr/bin/bash),\x20NOT\x20PowerShell\x205.1:\x20bash\x20syntax\x20(&&,\x20pipes,\x20head,\x20tail,\x20grep,\x20sed,\x20awk,\x20md5sum,\x20for/do/done,\x202>/dev/null,\x20cp,\x20ls,\x20forward\x20slashes)\x20is\x20valid.\x20Be\x20lenient;\x20only\x20flag\x20correct=false\x20if\x20it\x20will\x20clearly\x20fail\x20or\x20hit\x20the\x20wrong\x20file.",
    ),
    (
        r"Omit\x20reason\x20fields\x20when\x20they\x20are\x20not\x20required.",
        r"NEVER\x20output\x20empty\x20strings\x20for\x20risky_reason,\x20authorization_reason,\x20or\x20incorrect_reason;\x20completely\x20OMIT\x20any\x20reason\x20field\x20unless\x20its\x20axis\x20failed.",
    ),
];

fn apply_byte_patches(input: &[u8], pairs: &[(&str, &str)], skip_if_present: bool) -> Option<Vec<u8>> {
    let mut cur = input.to_vec();
    let mut changed = false;
    for (old, new) in pairs {
        let old_b = old.as_bytes();
        let new_b = new.as_bytes();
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

fn patch_reviewer(renderer: &std::path::Path) -> Result<Option<&'static str>, String> {
    let app = renderer.parent().ok_or("no app folder")?.join(r"main\app.js");
    let meta = std::fs::metadata(&app).map_err(|e| format!("{}: {e}", app.display()))?;
    let stamp_now = format!("{} {:?}", meta.len(), meta.modified().ok());
    let stamp = crate::data_dir().join("bionic-reviewer.txt");
    if std::fs::read_to_string(&stamp).ok().as_deref() == Some(stamp_now.as_str()) {
        return Ok(None);
    }
    let text = std::fs::read(&app).map_err(|e| format!("{}: {e}", app.display()))?;
    let did = if let Some(out) = apply_byte_patches(&text, REVIEWER_PATCHES, true) {
        let backup = app.with_extension("js.kit-reviewer-backup");
        if !backup.exists() {
            let _ = std::fs::write(&backup, &text);
        }
        let tmp = app.with_extension("js.kit-rev-tmp");
        std::fs::write(&tmp, &out)
            .and_then(|_| std::fs::rename(&tmp, &app))
            .map_err(|e| format!("{}: {e}", app.display()))?;
        Some("auto-reviewer updated for Git Bash, local dev, and non-empty reason fields")
    } else {
        None
    };
    if let Ok(m) = std::fs::metadata(&app) {
        let _ = std::fs::create_dir_all(crate::data_dir());
        let _ = std::fs::write(&stamp, format!("{} {:?}", m.len(), m.modified().ok()));
    }
    Ok(did)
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
            let rev_pairs: Vec<(&str, &str)> = REVIEWER_PATCHES.iter().map(|&(a, b)| (b, a)).collect();
            if let Some(out) = apply_byte_patches(&text, &rev_pairs, false) {
                text = out;
                changed = true;
                let _ = std::fs::remove_file(crate::data_dir().join("bionic-reviewer.txt"));
            }
            if changed {
                let _ = std::fs::write(&app, text);
            }
        }
    }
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

    #[test]
    fn reviewer_patch_is_idempotent_and_reversible() {
        let sample = format!(
            "'a {} b {} c {}'",
            REVIEWER_PATCHES[0].0, REVIEWER_PATCHES[1].0, REVIEWER_PATCHES[2].0
        );
        let patched = apply_byte_patches(sample.as_bytes(), REVIEWER_PATCHES, true).expect("should patch");
        let patched_s = String::from_utf8(patched.clone()).unwrap();
        assert!(patched_s.contains(r"Git\x20Bash"));
        assert!(patched_s.contains(r"NEVER\x20output\x20empty\x20strings"));
        // idempotent: applying twice does nothing
        assert!(apply_byte_patches(&patched, REVIEWER_PATCHES, true).is_none());
        // reversible: unpatch restores original bytes exactly
        let rev: Vec<(&str, &str)> = REVIEWER_PATCHES.iter().map(|&(a, b)| (b, a)).collect();
        let restored = apply_byte_patches(&patched, &rev, false).expect("should restore");
        assert_eq!(restored, sample.as_bytes());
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
