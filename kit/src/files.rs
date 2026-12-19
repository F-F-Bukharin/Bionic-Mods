//! read, find and write. Files are streamed or read once into a reused buffer; results are
//! capped so one call can't flood the model's context.

use crate::{cut, data_dir, sys};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(crate) const READ_CAP: usize = 20_000; // characters of file text per read
const LINE_CAP: usize = 2_000; // characters of one line (minified files)
const LIST_CAP: usize = 300; // folder entries
const HITS_CAP: usize = 60; // find result lines
const PER_FILE: usize = 5; // matches shown per file
const FIND_FILE_MAX: u64 = 32 << 20; // files bigger than this aren't searched
const FIND_TIME: Duration = Duration::from_secs(20);
const SKIP_DIRS: [&str; 9] = [".git", "node_modules", "target", "__pycache__", ".venv", "venv", "$recycle.bin", "system volume information", ".cache"];

/// A path as a model writes it: quotes and spaces trimmed, `~` and %VARS% expanded.
pub fn clean_path(p: &str) -> PathBuf {
    let p = p.trim().trim_matches(|c| c == '"' || c == '\'' || c == '`').trim();
    let mut s = String::with_capacity(p.len());
    let mut rest = p;
    while let Some(i) = rest.find('%') {
        s.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('%').and_then(|j| std::env::var(&after[..j]).ok().map(|v| (j, v))) {
            Some((j, v)) => {
                s.push_str(&v);
                rest = &after[j + 1..];
            }
            None => {
                s.push('%');
                rest = after;
            }
        }
    }
    s.push_str(rest);
    if s == "~" || s.starts_with("~/") || s.starts_with("~\\") {
        if let Some(home) = std::env::var_os("USERPROFILE") {
            let tail = slashes(s[1..].trim_start_matches(['/', '\\']));
            return PathBuf::from(home).join(tail);
        }
    }
    PathBuf::from(slashes(&s))
}

/// A path with Windows separators: `C:/a/b` and Git Bash's `/c/a/b` become `C:\a\b` (the Windows-folder check in
/// `write` and every message then see one spelling).
fn slashes(s: &str) -> String {
    let b = s.as_bytes();
    if b.len() >= 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && (b.len() == 2 || b[2] == b'/') {
        return format!("{}:\\{}", (b[1] as char).to_ascii_uppercase(), s[2..].trim_start_matches('/').replace('/', "\\"));
    }
    s.replace('/', "\\")
}

/// `p` as a helper with a project folder means it: cleaned, and resolved against `root` when it is relative
/// (an absolute path stays as it is; `\x` keeps root's drive).
pub fn at(root: &Path, p: &str) -> String {
    root.join(clean_path(p)).to_string_lossy().into_owned()
}

fn io_why(p: &Path, e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => format!("{} doesn't exist", p.display()),
        std::io::ErrorKind::PermissionDenied => format!("{}: access denied", p.display()),
        _ => format!("{}: {e}", p.display()),
    }
}

pub fn size(n: u64) -> String {
    match n {
        n if n >= 1 << 30 => format!("{:.1} GB", n as f64 / (1u64 << 30) as f64),
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1u64 << 20) as f64),
        n if n >= 1 << 10 => format!("{} KB", n >> 10),
        n => format!("{n} B"),
    }
}

/// Decodes UTF-16 LE bytes (after a FF FE byte-order mark).
fn utf16le(b: &[u8]) -> String {
    let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&u)
}

fn push_line(out: &mut String, n: usize, line: &str) {
    let line = line.trim_end_matches(['\r', '\n']);
    out.push_str(&n.to_string());
    out.push('\t');
    if line.len() > LINE_CAP {
        out.push_str(cut(line, LINE_CAP));
        out.push_str(" ...(line cut)");
    } else {
        out.push_str(line);
    }
    out.push('\n');
}

fn footer(out: &mut String, from: usize, last: usize, total: usize, capped: bool) {
    if total == 0 {
        out.push_str("(empty file)");
    } else if from > total {
        out.push_str(&format!("(the file has {total} lines)"));
    } else if from > 1 || last < total {
        out.push_str(&format!("(lines {from}-{last} of {total}"));
        if last < total {
            out.push_str(&format!("; more: read from={}", last + 1));
        }
        out.push(')');
    }
    if capped {
        out.push_str(" (stopped at the size limit)");
    }
}

#[cfg(test)]
pub fn read(path: &str, from: usize, lines: usize) -> Result<String, String> {
    read_cap(path, from, lines, READ_CAP)
}

/// `read` that stops at whole lines once `cap` characters are shown (it may pass `cap` by one
/// line of at most LINE_CAP, plus the footer). The lead's read uses READ_CAP; a helper's a cap
/// that fits its tool-result limit, so its "more: read from=N" footer stays true.
pub fn read_cap(path: &str, from: usize, lines: usize, cap: usize) -> Result<String, String> {
    let p = clean_path(path);
    let meta = fs::metadata(&p).map_err(|e| io_why(&p, &e))?;
    if meta.is_dir() {
        return list(&p);
    }
    let f = fs::File::open(&p).map_err(|e| io_why(&p, &e))?;
    let mut r = BufReader::with_capacity(64 << 10, f);
    let head = r.fill_buf().map_err(|e| io_why(&p, &e))?;
    let mut out = String::new();
    if head.starts_with(&[0xFF, 0xFE]) {
        // UTF-16 (some Windows logs and game configs): decode it whole, up to 64 MB
        let mut b = Vec::new();
        r.take(64 << 20).read_to_end(&mut b).map_err(|e| io_why(&p, &e))?;
        let text = utf16le(&b[2..]);
        let (mut total, mut last, mut capped) = (0, from.saturating_sub(1), false);
        for (i, l) in text.lines().enumerate() {
            total = i + 1;
            if total >= from && total < from + lines && !capped {
                push_line(&mut out, total, l);
                last = total;
                capped = out.len() >= cap;
            }
        }
        footer(&mut out, from, last, total, capped);
        return Ok(out);
    }
    if head[..head.len().min(8192)].contains(&0) {
        return Ok(format!("{} is a binary file ({}); it can't be shown as text.", p.display(), size(meta.len())));
    }
    let skip_bom = head.starts_with(&[0xEF, 0xBB, 0xBF]);
    if skip_bom {
        r.consume(3);
    }
    let (mut n, mut last, mut capped) = (0usize, from.saturating_sub(1), false);
    let mut buf = Vec::with_capacity(256);
    loop {
        buf.clear();
        match r.read_until(b'\n', &mut buf) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => return Err(io_why(&p, &e)),
        }
        n += 1;
        if n >= from && n < from + lines && !capped {
            push_line(&mut out, n, &String::from_utf8_lossy(&buf));
            last = n;
            capped = out.len() >= cap;
        } else if n >= from + lines || capped {
            // past what we show: count the remaining lines without copying them. Each newline
            // ends one line; a last line without one still counts.
            let mut partial = false;
            loop {
                let chunk = match r.fill_buf() {
                    Ok(c) if !c.is_empty() => c,
                    Ok(_) => break,
                    Err(e) => return Err(io_why(&p, &e)),
                };
                n += chunk.iter().filter(|&&b| b == b'\n').count();
                partial = chunk.last() != Some(&b'\n');
                let len = chunk.len();
                r.consume(len);
            }
            n += partial as usize;
            break;
        }
    }
    footer(&mut out, from, last, n, capped);
    Ok(out)
}

fn list(dir: &Path) -> Result<String, String> {
    let rd = fs::read_dir(dir).map_err(|e| io_why(dir, &e))?;
    let mut items: Vec<(bool, String, u64)> = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let (is_dir, len) = match e.metadata() {
            Ok(m) => (m.is_dir(), m.len()),
            Err(_) => (false, 0),
        };
        items.push((is_dir, name, len));
    }
    items.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    let mut out = format!("{}  ({} items)\n", dir.display(), items.len());
    for (is_dir, name, len) in items.iter().take(LIST_CAP) {
        if *is_dir {
            out.push_str(&format!("{name}\\\n"));
        } else {
            out.push_str(&format!("{name}  {}\n", size(*len)));
        }
    }
    if items.len() > LIST_CAP {
        out.push_str(&format!("... and {} more", items.len() - LIST_CAP));
    }
    Ok(out)
}

/// Case-insensitive search of a lowercase ASCII needle in bytes.
fn find_ci(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let n = needle.len();
    if n == 0 || n > hay.len() {
        return (n == 0).then_some(0);
    }
    let first = needle[0];
    let first_up = first.to_ascii_uppercase();
    (0..=hay.len() - n).find(|&i| (hay[i] == first || hay[i] == first_up) && hay[i..i + n].eq_ignore_ascii_case(needle))
}

/// Whether a file name passes the `name` filter: `*.ext`, a `*` pattern, or a substring.
fn name_ok(name: &str, filter: &str) -> bool {
    let (n, f) = (name.to_lowercase(), filter.trim().to_lowercase());
    if !f.contains('*') {
        return n.contains(&f);
    }
    // simple wildcard: the pieces between '*' appear in order; anchored at the ends
    let parts: Vec<&str> = f.split('*').collect();
    let mut pos = 0;
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if i == 0 {
            if !n.starts_with(part) {
                return false;
            }
            pos = part.len();
        } else if i == parts.len() - 1 {
            return n.len() >= pos + part.len() && n.ends_with(part);
        } else {
            match n[pos..].find(part) {
                Some(j) => pos += j + part.len(),
                None => return false,
            }
        }
    }
    true
}

/// Characters shown on each side of a match inside a long line.
const SNIP: usize = 100;

/// Where the (lowercase) `needle` is in `l`, any case: the byte range in `l`.
fn match_span(l: &str, needle: &str, ascii: bool) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    if ascii {
        // an ASCII match starts and ends on character boundaries
        return find_ci(l.as_bytes(), needle.as_bytes()).map(|i| (i, i + needle.len()));
    }
    // lowercase once, remembering which character of `l` each lowercase byte came from
    let mut low = String::with_capacity(l.len());
    let mut from: Vec<usize> = Vec::with_capacity(l.len());
    for (i, c) in l.char_indices() {
        let k = low.len();
        low.extend(c.to_lowercase());
        from.resize(from.len() + (low.len() - k), i);
    }
    let p = low.find(needle)?;
    let last = from[p + needle.len() - 1];
    Some((from[p], last + l[last..].chars().next().map_or(0, char::len_utf8)))
}

/// A matching line as `find` shows it: whole when short, else about SNIP characters on each side
/// of the match (so a match far into a minified line is still shown).
fn snippet(l: &str, needle: &str, ascii: bool) -> String {
    if l.len() <= 300 {
        return l.to_string();
    }
    let Some((s, e)) = match_span(l, needle, ascii) else { return cut(l, 300).to_string() };
    let a = l[..s].char_indices().rev().nth(SNIP - 1).map_or(0, |(i, _)| i);
    let b = l[e..].char_indices().nth(SNIP).map_or(l.len(), |(i, _)| e + i);
    format!("{}{}{}", if a > 0 { "…" } else { "" }, &l[a..b], if b < l.len() { "…" } else { "" })
}

pub fn find(text: &str, folder: &str, name: Option<&str>) -> Result<String, String> {
    // KIT_FIND_OLD=1: the old shape, `path:line: first 300 characters` on every hit
    find_as(text, folder, name, std::env::var_os("KIT_FIND_OLD").is_some_and(|v| v == "1"))
}

fn find_as(text: &str, folder: &str, name: Option<&str>, old_shape: bool) -> Result<String, String> {
    let root = clean_path(folder);
    if !root.is_dir() {
        return Err(format!("{} isn't a folder", root.display()));
    }
    let needle = text.trim().to_lowercase();
    let ascii = needle.is_ascii();
    let nb = needle.as_bytes();
    let windows_dir = std::env::var("SystemRoot").unwrap_or_default().to_lowercase();
    let start = Instant::now();
    let mut stack = vec![root.clone()];
    let mut out = String::new();
    let (mut hits, mut files_hit, mut scanned) = (0usize, 0usize, 0usize);
    let mut stopped = None;
    let mut buf: Vec<u8> = Vec::new();
    'walk: while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            if hits >= HITS_CAP {
                stopped = Some("result limit");
                break 'walk;
            }
            if start.elapsed() > FIND_TIME {
                stopped = Some("time limit");
                break 'walk;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue; // junctions and links: no loops, no double counting
            }
            let fname = e.file_name().to_string_lossy().into_owned();
            let path = e.path();
            if ft.is_dir() {
                let low = fname.to_lowercase();
                if !SKIP_DIRS.contains(&low.as_str()) && path.to_string_lossy().to_lowercase() != windows_dir {
                    stack.push(path);
                }
                continue;
            }
            if name.is_some_and(|f| !name_ok(&fname, f)) {
                continue;
            }
            let name_hit = !needle.is_empty() && fname.to_lowercase().contains(&needle);
            if needle.is_empty() || name_hit {
                out.push_str(&format!("{}  (name)\n", path.display()));
                hits += 1;
                files_hit += 1;
                if needle.is_empty() {
                    continue;
                }
            }
            let Ok(meta) = e.metadata() else { continue };
            if meta.len() == 0 || meta.len() > FIND_FILE_MAX {
                continue;
            }
            buf.clear();
            if fs::File::open(&path).and_then(|mut f| f.read_to_end(&mut buf)).is_err() {
                continue;
            }
            scanned += 1;
            let utf16 = buf.starts_with(&[0xFF, 0xFE]);
            if !utf16 && buf[..buf.len().min(8192)].contains(&0) {
                continue; // binary
            }
            let decoded;
            let bytes: &[u8] = if utf16 {
                decoded = utf16le(&buf[2..]);
                decoded.as_bytes()
            } else {
                &buf
            };
            // fast reject: most files don't contain the text at all
            let has = if ascii { find_ci(bytes, nb).is_some() } else { String::from_utf8_lossy(bytes).to_lowercase().contains(&needle) };
            if !has {
                continue;
            }
            if !name_hit {
                files_hit += 1;
            }
            let mut shown = 0;
            let mut more = 0;
            let mut headed = name_hit; // the path is already printed (as a name hit)
            for (i, line) in bytes.split(|&b| b == b'\n').enumerate() {
                let m = if ascii { find_ci(line, nb).is_some() } else { String::from_utf8_lossy(line).to_lowercase().contains(&needle) };
                if !m {
                    continue;
                }
                if shown < PER_FILE && hits < HITS_CAP {
                    let l = String::from_utf8_lossy(line);
                    let l = l.trim();
                    if old_shape {
                        out.push_str(&format!("{}:{}: {}\n", path.display(), i + 1, cut(l, 300)));
                    } else {
                        // the path once, then `  line: text` for each hit in it
                        if !headed {
                            out.push_str(&format!("{}\n", path.display()));
                            headed = true;
                        }
                        out.push_str(&format!("  {}: {}\n", i + 1, snippet(l, &needle, ascii)));
                    }
                    shown += 1;
                    hits += 1;
                } else {
                    more += 1;
                }
            }
            if more > 0 {
                out.push_str(&format!("  (+{more} more in this file)\n"));
            }
        }
    }
    if out.is_empty() {
        out.push_str(&format!("No matches in {} ({scanned} files searched).", root.display()));
    } else {
        out.push_str(&format!("({files_hit} files matched, {scanned} searched)"));
    }
    if let Some(why) = stopped {
        out.push_str(&format!(" Stopped early ({why}): search a smaller folder or add name=*.ext."));
    }
    Ok(out)
}

/// Copies `bytes` to the backups folder; keeps the newest 200 backups.
fn backup(p: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = data_dir().join("backups");
    fs::create_dir_all(&dir).map_err(|e| format!("couldn't make the backup folder: {e}"))?;
    let t = sys::local_time();
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let b = dir.join(format!("{:04}{:02}{:02}-{:02}{:02}{:02}-{:03}-{name}", t.year, t.month, t.day, t.hour, t.minute, t.second, t.ms));
    fs::write(&b, bytes).map_err(|e| format!("couldn't back up {}: {e}", p.display()))?;
    if let Ok(rd) = fs::read_dir(&dir) {
        let mut all: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        if all.len() > 200 {
            all.sort(); // names start with the time, so oldest first
            for old in &all[..all.len() - 200] {
                let _ = fs::remove_file(old);
            }
        }
    }
    Ok(b)
}

enum Enc {
    Utf8,
    Utf8Bom,
    Utf16,
}

pub fn write(path: &str, text: &str, old: Option<&str>, whole: bool) -> Result<String, String> {
    let p = clean_path(path);
    if let Ok(win) = std::env::var("SystemRoot") {
        if p.to_string_lossy().to_lowercase().starts_with(&win.to_lowercase()) {
            return Err("kit doesn't write inside the Windows folder".into());
        }
    }
    if p.is_dir() {
        return Err(format!("{} is a folder", p.display()));
    }
    if !p.exists() {
        if old.is_some() {
            return Err(format!("{} doesn't exist. To create it, call write without old.", p.display()));
        }
        if let Some(d) = p.parent() {
            fs::create_dir_all(d).map_err(|e| io_why(d, &e))?;
        }
        fs::write(&p, text).map_err(|e| io_why(&p, &e))?;
        if p.starts_with(crate::bionic::mods_dir()) {
            crate::bionic::write_mod_index();
        }
        return Ok(format!("created {} ({} lines)", p.display(), text.lines().count()));
    }
    let bytes = fs::read(&p).map_err(|e| io_why(&p, &e))?;
    let (enc, content) = if bytes.starts_with(&[0xFF, 0xFE]) {
        (Enc::Utf16, utf16le(&bytes[2..]))
    } else {
        let (enc, body) = if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) { (Enc::Utf8Bom, &bytes[3..]) } else { (Enc::Utf8, &bytes[..]) };
        let s = std::str::from_utf8(body).map_err(|_| format!("{} isn't UTF-8 text, so kit won't edit it (it could garble it).", p.display()))?;
        (enc, s.to_string())
    };
    // KIT_WRITE_OLD=1: exact matches only and the old one-line errors
    let old_way = std::env::var_os("KIT_WRITE_OLD").is_some_and(|v| v == "1");
    let mut loose = false;
    let (new_content, at) = if whole {
        (text.to_string(), 1)
    } else if let Some(old) = old {
        // the model writes \n; a Windows file has \r\n
        let crlf = content.contains("\r\n") && !old.contains('\r');
        let (o, t) = if crlf { (old.replace('\n', "\r\n"), text.replace('\n', "\r\n")) } else { (old.to_string(), text.to_string()) };
        let count = content.matches(o.as_str()).count();
        if count == 0 {
            let missing = format!("old text not found in {}. Read the file again and copy the lines exactly (spaces matter).", p.display());
            if old_way {
                return Err(missing);
            }
            // spaces at line ends or mixed line endings: accept it when that's the only
            // difference and it matches once
            let Some((s, e)) = loose_find(&content, old) else { return Err(format!("{missing}{}", closest(&content, old))) };
            loose = true;
            let t = if content.contains("\r\n") && !text.contains('\r') { text.replace('\n', "\r\n") } else { text.to_string() };
            let line = content.as_bytes()[..s].iter().filter(|&&b| b == b'\n').count() + 1;
            (format!("{}{t}{}", &content[..s], &content[e..]), line)
        } else if count > 1 {
            let many = format!("old text is in {} {count} times: add nearby lines to old so it matches once.", p.display());
            if old_way {
                return Err(many);
            }
            let at: Vec<String> = match_lines(&content, &o, 10).iter().map(usize::to_string).collect();
            return Err(format!("{many} At lines {}{}.", at.join(", "), if count > 10 { ", ..." } else { "" }));
        } else {
            let i = content.find(o.as_str()).unwrap_or(0);
            let line = content[..i].matches('\n').count() + 1;
            (content.replacen(o.as_str(), &t, 1), line)
        }
    } else {
        return Err(format!("{} already exists: pass old (the exact text to change), or whole=true to replace all of it.", p.display()));
    };
    let b = backup(&p, &bytes)?;
    let out: Vec<u8> = match enc {
        Enc::Utf8 => new_content.into_bytes(),
        Enc::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], new_content.as_bytes()].concat(),
        Enc::Utf16 => {
            let mut v = vec![0xFF, 0xFE];
            for u in new_content.encode_utf16() {
                v.extend_from_slice(&u.to_le_bytes());
            }
            v
        }
    };
    fs::write(&p, out).map_err(|e| io_why(&p, &e))?;
    if p.starts_with(crate::bionic::mods_dir()) {
        crate::bionic::write_mod_index(); // a new or changed mod: Bionic loads it on its next reload
    }
    Ok(if whole {
        format!("replaced all of {} (backup: {})", p.display(), b.display())
    } else {
        format!("changed {} at line {at}{} (backup: {})", p.display(), if loose { " (matched ignoring spaces at line ends)" } else { "" }, b.display())
    })
}

/// The line numbers (1 = first) of the first `max` places `o` is in `content`.
fn match_lines(content: &str, o: &str, max: usize) -> Vec<usize> {
    let (mut v, mut line, mut from) = (Vec::new(), 1, 0);
    for (i, _) in content.match_indices(o).take(max) {
        line += content.as_bytes()[from..i].iter().filter(|&&b| b == b'\n').count();
        from = i;
        v.push(line);
    }
    v
}

/// For an `old` that isn't in the file: the lines most like old's first non-blank line, as
/// "\nClosest line(s) in the file:\nN\ttext". Lines equal to it but for spaces first (up to 3),
/// else the one sharing the longest start with it. Empty when nothing is close.
fn closest(content: &str, old: &str) -> String {
    let Some(first) = old.lines().map(str::trim).find(|l| !l.is_empty()) else { return String::new() };
    let squashed = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<Vec<char>>();
    let want = squashed(first);
    let (mut same, mut best, mut best_len) = (Vec::new(), None, 0usize);
    for (k, l) in content.lines().enumerate() {
        let t = l.trim();
        if t.is_empty() {
            continue;
        }
        // same text but for spaces, compared without building a string per line
        if t.chars().filter(|c| !c.is_whitespace()).eq(want.iter().copied()) {
            same.push((k + 1, l));
            if same.len() == 3 {
                break;
            }
            continue;
        }
        let p = t.chars().zip(first.chars()).take_while(|(a, b)| a == b).count();
        if p > best_len {
            (best, best_len) = (Some((k + 1, l)), p);
        }
    }
    // a shared start of a few characters is noise
    if same.is_empty() && best_len >= 4.min(first.chars().count()) {
        same.extend(best);
    }
    if same.is_empty() {
        return String::new();
    }
    let mut s = format!("\nClosest line{} in the file:", if same.len() > 1 { "s" } else { "" });
    for (n, l) in same {
        s.push_str(&format!("\n{n}\t{}", cut(l.trim_end(), 200)));
    }
    s
}

/// `s` with spaces, tabs and \r cut from the end of every line.
fn strip_line_ends(s: &str) -> String {
    s.split('\n').map(|l| l.trim_end_matches([' ', '\t', '\r'])).collect::<Vec<_>>().join("\n")
}

/// Where `old` is in `content` when spaces at line ends and \r\n vs \n are ignored: the byte
/// range in `content`, only if it is there exactly once.
fn loose_find(content: &str, old: &str) -> Option<(usize, usize)> {
    let o = strip_line_ends(old);
    if o.trim().is_empty() {
        return None;
    }
    // old's last line lost spaces: then the match must end at a line end, else "x  " would
    // match the "x" of "x  y" and replace less than old meant
    let last_cut = old.rsplit('\n').next().is_some_and(|l| l.len() != l.trim_end_matches([' ', '\t', '\r']).len());
    // the stripped file, and where each of its lines starts there and in the real file (only
    // line ends were cut, so a position inside a line maps by its offset in that line)
    let (mut c, mut starts) = (String::with_capacity(content.len()), Vec::new());
    let mut orig = 0;
    for (k, l) in content.split('\n').enumerate() {
        if k > 0 {
            c.push('\n');
        }
        starts.push((c.len(), orig));
        c.push_str(l.trim_end_matches([' ', '\t', '\r']));
        orig += l.len() + 1;
    }
    let map = |p: usize| {
        let k = starts.partition_point(|&(n, _)| n <= p) - 1;
        starts[k].1 + (p - starts[k].0)
    };
    let mut found = c.match_indices(&o).map(|(s, _)| (s, s + o.len())).filter(|&(_, e)| !last_cut || e == c.len() || c.as_bytes()[e] == b'\n');
    let (s, e) = found.next()?;
    if found.next().is_some() {
        return None;
    }
    Some((map(s), map(e)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join("kit-test");
        let _ = fs::create_dir_all(&d);
        d.join(name)
    }

    #[test]
    fn reads_ranges_and_counts_lines() {
        let p = tmp("r.txt");
        let body: String = (1..=500).map(|i| format!("line {i}\n")).collect();
        fs::write(&p, &body).unwrap();
        let r = read(p.to_str().unwrap(), 1, 3).unwrap();
        assert!(r.starts_with("1\tline 1\n2\tline 2\n3\tline 3\n"), "{r}");
        assert!(r.contains("(lines 1-3 of 500; more: read from=4)"), "{r}");
        let r = read(p.to_str().unwrap(), 499, 10).unwrap();
        assert!(r.contains("500\tline 500") && r.contains("(lines 499-500 of 500)"), "{r}");
        fs::write(&p, "a\nb").unwrap(); // no final newline
        let r = read(p.to_str().unwrap(), 1, 1).unwrap();
        assert!(r.contains("(lines 1-1 of 2; more: read from=2)"), "{r}");
        let r = read(p.to_str().unwrap(), 1, 200).unwrap();
        assert_eq!(r, "1\ta\n2\tb\n");
    }

    #[test]
    fn edits_crlf_files_with_lf_text_and_keeps_utf16() {
        let p = tmp("w.ini");
        fs::write(&p, "[a]\r\nx=1\r\ny=2\r\n").unwrap();
        let r = write(p.to_str().unwrap(), "x=5\ny=6", Some("x=1\ny=2"), false).unwrap();
        assert!(r.contains("at line 2"), "{r}");
        assert_eq!(fs::read_to_string(&p).unwrap(), "[a]\r\nx=5\r\ny=6\r\n");
        assert!(write(p.to_str().unwrap(), "z", Some("nope"), false).unwrap_err().contains("not found"));
        assert!(write(p.to_str().unwrap(), "z", None, false).unwrap_err().contains("already exists"));
        let mut b = vec![0xFF, 0xFE];
        for u in "k=1\r\n".encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        let q = tmp("u16.cfg");
        fs::write(&q, &b).unwrap();
        write(q.to_str().unwrap(), "k=2", Some("k=1"), false).unwrap();
        let back = fs::read(&q).unwrap();
        assert_eq!(utf16le(&back[2..]), "k=2\r\n");
    }

    #[test]
    fn finds_text_any_case_and_filters_names() {
        let d = std::env::temp_dir().join("kit-find");
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("sub")).unwrap();
        fs::write(d.join("sub").join("game.log"), "ok\nERROR: Null reference\nok\n").unwrap();
        fs::write(d.join("notes.txt"), "an error here\n").unwrap();
        // the old shape (KIT_FIND_OLD=1)
        let r = find_as("error", d.to_str().unwrap(), Some("*.log"), true).unwrap();
        assert!(r.contains("game.log:2: ERROR: Null reference") && !r.contains("notes.txt"), "{r}");
        let r = find_as("ERROR", d.to_str().unwrap(), None, true).unwrap();
        assert!(r.contains("notes.txt:1:") && r.contains("2 files matched"), "{r}");
        // the new shape: the path once, then the hits
        let r = find_as("error", d.to_str().unwrap(), Some("*.log"), false).unwrap();
        let log = d.join("sub").join("game.log");
        assert!(r.starts_with(&format!("{}\n  2: ERROR: Null reference\n", log.display())), "{r}");
        assert!(name_ok("Player.LOG", "*.log") && !name_ok("log.txt", "*.log") && name_ok("a_mod_b.zip", "*mod*"));
    }

    #[test]
    fn find_new_shape_has_each_path_once_and_shows_far_matches() {
        let d = std::env::temp_dir().join("kit-find-shape");
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        // a minified line with the match at column 700, and a file with 7 hits (5 shown)
        let far = format!("{}NEEDLE{}", "a".repeat(700), "b".repeat(700));
        fs::write(d.join("min.js"), format!("x\n{far}\n")).unwrap();
        fs::write(d.join("many.txt"), "needle 1\nneedle 2\nneedle 3\nneedle 4\nneedle 5\nneedle 6\nneedle 7\n").unwrap();
        let (new, old) = (find_as("needle", d.to_str().unwrap(), None, false).unwrap(), find_as("needle", d.to_str().unwrap(), None, true).unwrap());
        let many = d.join("many.txt").display().to_string();
        assert_eq!(new.matches(&many).count(), 1, "{new}");
        assert_eq!(old.matches(&many).count(), 5, "{old}");
        assert!(new.contains(&format!("{many}\n  1: needle 1\n  2: needle 2\n")) && new.contains("  (+2 more in this file)"), "{new}");
        // the far match: visible now, cut off in the old shape
        assert!(!old.contains("NEEDLE"), "{old}");
        let want = format!("  2: …{}NEEDLE{}…\n", "a".repeat(SNIP), "b".repeat(SNIP));
        assert!(new.contains(&want), "{new}");
        // same hits and totals either way
        assert!(new.ends_with("(2 files matched, 2 searched)") && old.ends_with("(2 files matched, 2 searched)"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn snippets_center_on_the_match() {
        assert_eq!(snippet("short line", "line", true), "short line");
        let l = format!("{}Ünïcödé{}", "é".repeat(400), "x".repeat(400));
        let s = snippet(&l, "ünïcödé", false);
        assert_eq!(s, format!("…{}Ünïcödé{}…", "é".repeat(SNIP), "x".repeat(SNIP)));
        assert_eq!(match_span("abcDEF", "def", true), Some((3, 6)));
        assert_eq!(match_span("ééÉx", "éx", false), Some((4, 7)));
        // a match at the very start: nothing cut before it
        let l = format!("Key={}", "v".repeat(500));
        assert_eq!(snippet(&l, "key", true), format!("Key={}…", "v".repeat(SNIP - 1)));
    }

    #[test]
    fn write_misses_say_where_to_look() {
        let p = tmp("hints.rs");
        let body = "fn a() {\n    let x = 1;\n}\nfn b() {\n    let x = 1;\n}\nfn c() {\n    return  value ;\n}\n";
        fs::write(&p, body).unwrap();
        let ps = p.to_str().unwrap();
        // several matches: their line numbers
        let e = write(ps, "let y = 2;", Some("let x = 1;"), false).unwrap_err();
        assert!(e.contains("2 times") && e.ends_with("At lines 2, 5."), "{e}");
        // not found: the line that is the same but for spaces
        let e = write(ps, "z", Some("return value;\nfoo"), false).unwrap_err();
        assert!(e.contains("not found") && e.contains("\nClosest line in the file:\n8\t    return  value ;"), "{e}");
        // not found and nothing equal: the longest shared start
        let e = write(ps, "z", Some("fn b() -> u8 {"), false).unwrap_err();
        assert!(e.ends_with("Closest line in the file:\n4\tfn b() {"), "{e}");
        // nothing alike: the old message alone
        let e = write(ps, "z", Some("zzzz"), false).unwrap_err();
        assert!(e.ends_with("(spaces matter)."), "{e}");
        assert_eq!(fs::read_to_string(&p).unwrap(), body, "a failed write changed the file");
        assert_eq!(match_lines("a\nb a\n\na", "a", 10), vec![1, 2, 4]);
        assert_eq!(match_lines("aaaa", "a", 2), vec![1, 1]);
    }

    #[test]
    fn write_ignores_line_end_spaces_and_mixed_endings_when_unique() {
        let p = tmp("loose.txt");
        let ps = p.to_str().unwrap();
        // trailing spaces in the file that old doesn't have, in a mixed CRLF/LF file
        fs::write(&p, "head\r\nalpha  \r\nbeta\t\nomega\n").unwrap();
        let r = write(ps, "ALPHA\nBETA", Some("alpha\nbeta"), false).unwrap();
        assert!(r.contains("at line 2") && r.contains("ignoring spaces at line ends"), "{r}");
        assert_eq!(fs::read_to_string(&p).unwrap(), "head\r\nALPHA\r\nBETA\t\nomega\n");
        // twice when loose: not accepted
        fs::write(&p, "a \nb\na\t\nb\n").unwrap();
        assert!(write(ps, "x", Some("a\nb"), false).unwrap_err().contains("not found"));
        // old's last line has spaces the file lacks: matches only at a line end
        assert_eq!(loose_find("x  y\nx\n", "x  "), Some((5, 6)));
        assert_eq!(loose_find("x  y\n", "x  "), None);
        // positions map back past the cut line ends
        assert_eq!(loose_find("a \r\nb \r\nc", "a\nb"), Some((0, 5)));
        assert_eq!(loose_find("q", "  \n "), None);
        // an exact match is unchanged and says nothing extra
        fs::write(&p, "k=1\n").unwrap();
        assert!(!write(ps, "k=2", Some("k=1"), false).unwrap().contains("ignoring"));
    }

    #[test]
    fn capped_reads_stop_at_whole_lines_with_a_true_footer() {
        let p = tmp("cap.txt");
        let body: String = (1..=2000).map(|i| format!("{i:04} {}\n", "z".repeat(95))).collect();
        fs::write(&p, &body).unwrap();
        let cap = 9_500;
        let r = read_cap(p.to_str().unwrap(), 1, 1000, cap).unwrap();
        assert!(r.len() <= 12_000, "{}", r.len());
        let shown = r.lines().filter(|l| l.contains('\t')).count();
        assert!(r.contains(&format!("(lines 1-{shown} of 2000; more: read from={}) (stopped at the size limit)", shown + 1)), "{}", &r[r.len() - 120..]);
        assert!(r.contains(&format!("{shown}\t{shown:04} ")));
        // the lead's read is unchanged
        assert_eq!(read(p.to_str().unwrap(), 1, 1000).unwrap(), read_cap(p.to_str().unwrap(), 1, 1000, READ_CAP).unwrap());
    }

    #[test]
    fn expands_paths() {
        let home = std::env::var("USERPROFILE").unwrap();
        assert_eq!(clean_path(" \"~/x\" "), PathBuf::from(&home).join("x"));
        assert_eq!(clean_path("%USERPROFILE%\\y"), PathBuf::from(format!("{home}\\y")));
        assert_eq!(clean_path("100%"), PathBuf::from("100%"));
        // forward slashes, Git Bash drives, and a helper's project folder
        assert_eq!(clean_path("C:/Users/x/a.txt"), PathBuf::from("C:\\Users\\x\\a.txt"));
        assert_eq!(clean_path("/c/Users/x"), PathBuf::from("C:\\Users\\x"));
        assert_eq!(clean_path("/d"), PathBuf::from("D:\\"));
        assert_eq!(clean_path("src/main.rs"), PathBuf::from("src\\main.rs"));
        let root = Path::new("C:\\proj");
        assert_eq!(at(root, "src/main.rs"), "C:\\proj\\src\\main.rs");
        assert_eq!(at(root, "."), "C:\\proj\\.");
        assert_eq!(at(root, "D:/other/x"), "D:\\other\\x");
        assert_eq!(at(root, "\\win"), "C:\\win");
    }
}
