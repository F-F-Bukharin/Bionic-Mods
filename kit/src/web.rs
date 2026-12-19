//! web: DuckDuckGo's HTML results for a search, or a page as plain text for a link. Fetched
//! with Windows' own curl.exe (no TLS library in kit). Pages are cut into 8,000-character parts.

use crate::{cut, sys};
use std::time::Duration;

const PART: usize = 8_000;
const RESULTS: usize = 8;
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Safari/537.36";

fn curl() -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    format!(r"{root}\System32\curl.exe")
}

/// Body, HTTP status and content type of a GET.
fn get(url: &str) -> Result<(Vec<u8>, u16, String), String> {
    let o = sys::exec(
        &curl(),
        &[
            "-sS", "-L", "--compressed", "--max-time", "20", "--max-filesize", "10000000", "-A", UA, "-H", "Accept-Language: en-US,en;q=0.8",
            "-w", "%{stderr}\n%{http_code} %{content_type}", url,
        ],
        None,
        Duration::from_secs(25),
    )?;
    let err = String::from_utf8_lossy(&o.stderr);
    let last = err.trim().lines().last().unwrap_or("").to_string();
    let (code, ctype) = last.split_once(' ').map_or((last.as_str(), ""), |(a, b)| (a, b));
    let code: u16 = code.parse().unwrap_or(0);
    if code == 0 {
        let why = err.lines().find(|l| l.starts_with("curl:")).unwrap_or("no answer").trim();
        return Err(format!("couldn't reach {url}: {why}"));
    }
    Ok((o.stdout, code, ctype.to_ascii_lowercase()))
}

pub fn url_encode(s: &str) -> String {
    let mut o = String::with_capacity(s.len() * 3);
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            b' ' => o.push('+'),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() => {
                let hex = |c: u8| (c as char).to_digit(16).unwrap_or(0) as u8;
                o.push(hex(b[i + 1]) << 4 | hex(b[i + 2]));
                i += 3;
                continue;
            }
            b'+' => o.push(b' '),
            c => o.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&o).into_owned()
}

fn entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        o.push_str(&rest[..i]);
        let after = &rest[i..];
        let end = after[..after.len().min(12)].find(';');
        let rep = end.and_then(|e| {
            let name = &after[1..e];
            let c = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" | "#39" => Some('\''),
                "nbsp" => Some(' '),
                "mdash" => Some('—'),
                "ndash" => Some('–'),
                "hellip" => Some('…'),
                "rsquo" | "lsquo" => Some('\''),
                "ldquo" | "rdquo" => Some('"'),
                "copy" => Some('©'),
                n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16).ok().and_then(char::from_u32),
                n if n.starts_with('#') => n[1..].parse().ok().and_then(char::from_u32),
                _ => None,
            };
            c.map(|c| (c, e + 1))
        });
        match rep {
            Some((c, len)) => {
                o.push(c);
                rest = &after[len..];
            }
            None => {
                o.push('&');
                rest = &after[1..];
            }
        }
    }
    o.push_str(rest);
    o
}

/// Text inside tags, without the tags.
fn strip_tags(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => o.push(c),
            _ => {}
        }
    }
    entities(o.split_whitespace().collect::<Vec<_>>().join(" ").as_str())
}

/// (title, url, snippet) from DuckDuckGo's HTML results page; ads skipped.
pub fn parse_results(html: &str) -> Vec<(String, String, String)> {
    let mut v = Vec::new();
    let mut rest = html;
    while let Some(i) = rest.find("class=\"result__a\"") {
        rest = &rest[i + 17..];
        let Some(h) = rest.find("href=\"") else { break };
        let after = &rest[h + 6..];
        let Some(he) = after.find('"') else { break };
        let href = entities(&after[..he]);
        let Some(gt) = after.find('>') else { break };
        let Some(end) = after[gt..].find("</a>") else { break };
        let title = strip_tags(&after[gt + 1..gt + end]);
        rest = &after[gt + end..];
        // the snippet sits before the next result
        let next = rest.find("class=\"result__a\"").unwrap_or(rest.len());
        let snippet = rest[..next]
            .find("class=\"result__snippet\"")
            .and_then(|s| {
                let a = &rest[s..next];
                let gt = a.find('>')?;
                let end = a[gt..].find("</a>").or_else(|| a[gt..].find("</div>"))?;
                Some(strip_tags(&a[gt + 1..gt + end]))
            })
            .unwrap_or_default();
        let url = match href.find("uddg=") {
            Some(u) => url_decode(href[u + 5..].split('&').next().unwrap_or("")),
            None if href.starts_with("//") => format!("https:{href}"),
            None => href,
        };
        if url.contains("duckduckgo.com/y.js") || url.contains("ad_domain=") {
            continue; // an ad (wrapped in the same redirect as real results)
        }
        v.push((title, url, snippet));
        if v.len() >= RESULTS {
            break;
        }
    }
    v
}

fn find_ci(low: &str, tag: &str, from: usize) -> Option<usize> {
    low[from..].find(tag).map(|i| i + from)
}

/// A web page as readable text: the article or main part when there is one, no scripts,
/// styles, menus or footers; block tags become line breaks.
pub fn html_to_text(html: &str) -> (String, String) {
    let low = html.to_ascii_lowercase(); // same byte offsets as html
    let title = find_ci(&low, "<title", 0)
        .and_then(|t| {
            let gt = find_ci(&low, ">", t)?;
            let end = find_ci(&low, "</title>", gt)?;
            Some(strip_tags(&html[gt + 1..end]))
        })
        .unwrap_or_default();
    let region = |open: &str, close: &str| -> Option<(usize, usize)> {
        let s = find_ci(&low, open, 0)?;
        let e = low.rfind(close)?;
        (e > s).then_some((s, e))
    };
    let (s, e) = region("<article", "</article>")
        .or_else(|| region("<main", "</main>"))
        .or_else(|| region("<body", "</body>"))
        .unwrap_or((0, html.len()));
    const SKIP: [&str; 9] = ["script", "style", "noscript", "svg", "template", "iframe", "nav", "footer", "head"];
    const BLOCK: [&str; 22] = [
        "p", "div", "br", "tr", "h1", "h2", "h3", "h4", "h5", "h6", "section", "article", "table", "ul", "ol", "pre", "blockquote", "hr", "dd", "dt", "header", "main",
    ];
    let mut out = String::with_capacity((e - s) / 3);
    let mut i = s;
    let b = html.as_bytes();
    while i < e {
        if b[i] == b'<' {
            // tag name
            let mut j = i + 1;
            let closing = b.get(j) == Some(&b'/');
            if closing {
                j += 1;
            }
            let ns = j;
            while j < e && b[j].is_ascii_alphanumeric() {
                j += 1;
            }
            let name = &low[ns..j];
            let Some(gt) = find_ci(&low, ">", j) else { break };
            if !closing && SKIP.contains(&name) {
                let close = format!("</{name}");
                i = match find_ci(&low, &close, gt) {
                    Some(c) => find_ci(&low, ">", c).map_or(e, |x| x + 1),
                    None => gt + 1,
                };
                continue;
            }
            if name == "li" && !closing {
                out.push_str("\n- ");
            } else if BLOCK.contains(&name) {
                out.push('\n');
            } else if name == "td" || name == "th" {
                out.push(' ');
            }
            i = gt + 1;
            continue;
        }
        let next = find_ci(&low, "<", i).unwrap_or(e).min(e);
        out.push_str(&html[i..next]);
        i = next;
    }
    let text = entities(&out);
    // tidy: trim lines, collapse spaces, drop blank lines (tokens the model doesn't need)
    let mut tidy = String::with_capacity(text.len());
    for line in text.lines() {
        let mut first = true;
        for w in line.split_whitespace() {
            if !first {
                tidy.push(' ');
            }
            tidy.push_str(w);
            first = false;
        }
        if !first {
            tidy.push('\n');
        }
    }
    (title, tidy.trim().to_string())
}

/// Part `page` (1-based) of `text`, cut on character boundaries.
fn part(text: &str, page: usize) -> (String, usize) {
    let parts = text.len().div_ceil(PART).max(1);
    let mut start = (page - 1) * PART;
    if start >= text.len() {
        return (String::new(), parts);
    }
    while !text.is_char_boundary(start) {
        start += 1;
    }
    (cut(&text[start..], PART).to_string(), parts)
}

pub fn web(query: &str, page: usize, cache: &mut Option<(String, String)>) -> Result<String, String> {
    let q = query.trim();
    if q.starts_with("http://") || q.starts_with("https://") {
        let text = match cache {
            Some((u, t)) if u == q => t.clone(),
            _ => {
                let (body, code, ctype) = get(q)?;
                if code >= 400 {
                    return Err(format!("{q} answered HTTP {code}"));
                }
                let t = if ctype.contains("html") || ctype.is_empty() && body.starts_with(b"<") {
                    let (title, t) = html_to_text(&String::from_utf8_lossy(&body));
                    if title.is_empty() { t } else { format!("{title}\n\n{t}") }
                } else if ctype.starts_with("text/") || ctype.contains("json") || ctype.contains("xml") {
                    String::from_utf8_lossy(&body).into_owned()
                } else {
                    return Err(format!("{q} is {ctype} ({} bytes), not a page kit can read as text", body.len()));
                };
                *cache = Some((q.to_string(), t.clone()));
                t
            }
        };
        let (body, parts) = part(&text, page);
        if body.is_empty() {
            return Err(format!("the page has only {parts} parts"));
        }
        let more = if page < parts { format!(" Next: web with page={}", page + 1) } else { String::new() };
        return Ok(format!("{q} (part {page} of {parts}){more}\n\n{body}"));
    }
    let (body, code, _) = get(&format!("https://html.duckduckgo.com/html/?q={}", url_encode(q)))?;
    let html = String::from_utf8_lossy(&body);
    let results = parse_results(&html);
    if results.is_empty() {
        if code >= 400 || html.contains("anomaly") {
            return Err("the search engine is refusing searches for now (rate limit); try again in a few minutes, or give a link".into());
        }
        return Ok(format!("No results for {q}."));
    }
    let mut o = String::new();
    for (n, (title, url, snip)) in results.iter().enumerate() {
        o.push_str(&format!("{}. {title}\n   {url}\n", n + 1));
        if !snip.is_empty() {
            o.push_str(&format!("   {}\n", cut(snip, 300)));
        }
    }
    o.push_str("To read one, call web with its link.");
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_search_results_and_skips_ads() {
        let html = r#"<a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fduckduckgo.com%2Fy.js%3Fad_domain%3Dudemy.com&amp;rut=1">Ad</a><a class="result__snippet">buy</a>
        <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Frust%2Dlang.org%2F&amp;rut=9a">Rust <b>Lang</b></a>
        <a class="result__snippet" href="x"><b>Rust</b> is fast &amp; safe.</a>
        <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fen.wikipedia.org%2Fwiki%2FRust_(programming_language)&amp;rut=7">Wiki</a>"#;
        let r = parse_results(html);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0], ("Rust Lang".into(), "https://rust-lang.org/".into(), "Rust is fast & safe.".into()));
        assert_eq!(r[1].1, "https://en.wikipedia.org/wiki/Rust_(programming_language)");
    }

    #[test]
    fn turns_html_into_readable_text() {
        let html = "<html><head><title>T &amp; U</title><style>x{}</style></head><body><nav>menu</nav><h1>Head</h1><p>One&nbsp;two <a href=x>link</a></p><script>bad()</script><ul><li>a</li><li>b</li></ul><footer>foot</footer></body></html>";
        let (title, text) = html_to_text(html);
        assert_eq!(title, "T & U");
        assert_eq!(text, "Head\nOne two link\n- a\n- b");
    }

    #[test]
    fn encodes_and_parts() {
        assert_eq!(url_encode("a b&ç"), "a+b%26%C3%A7");
        assert_eq!(url_decode("a%20b+c%C3%A7"), "a b cç");
        let t = "é".repeat(5000); // 10,000 bytes
        let (p1, n) = part(&t, 1);
        let (p2, _) = part(&t, 2);
        assert_eq!(n, 2);
        assert_eq!(p1.len() + p2.len(), t.len());
    }
}
