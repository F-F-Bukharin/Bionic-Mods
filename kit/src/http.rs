//! A minimal HTTP/1.1 client for the local model server: plain HTTP to 127.0.0.1 only, one
//! request per connection (Connection: close), chunked bodies decoded.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

pub fn request(port: u16, method: &str, path: &str, body: Option<&str>, timeout: Duration) -> Result<(u16, String), String> {
    request_with(port, method, path, body, timeout, "")
}

/// `request` with extra header lines, each ending in "\r\n" (e.g. an API key).
pub fn request_with(port: u16, method: &str, path: &str, body: Option<&str>, timeout: Duration, extra: &str) -> Result<(u16, String), String> {
    request_in(port, method, path, body, Duration::from_secs(3), timeout, extra)
}

/// A GET for a status poll that runs inline in a ticker: half a second to connect, a second per read, so a
/// server that is off or stuck costs the ticker a moment, not seconds.
pub fn get_quick(port: u16, path: &str) -> Result<(u16, String), String> {
    request_in(port, "GET", path, None, Duration::from_millis(500), Duration::from_secs(1), "")
}

fn request_in(port: u16, method: &str, path: &str, body: Option<&str>, connect: Duration, timeout: Duration, extra: &str) -> Result<(u16, String), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, connect).map_err(|e| format!("can't reach the model server on port {port}: {e}"))?;
    let _ = s.set_read_timeout(Some(timeout));
    let _ = s.set_write_timeout(Some(Duration::from_secs(30)));
    let b = body.unwrap_or("");
    let head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nAccept: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n",
        b.len()
    );
    s.write_all(head.as_bytes()).and_then(|_| s.write_all(b.as_bytes())).map_err(|e| format!("send failed: {e}"))?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => format!("the model didn't answer within {} s", timeout.as_secs()),
        _ => format!("read failed: {e}"),
    })?;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("bad HTTP response")?;
    let head = String::from_utf8_lossy(&raw[..split]).to_ascii_lowercase();
    let code = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).ok_or("bad HTTP status line")?;
    let body = &raw[split + 4..];
    let body = if head.contains("transfer-encoding: chunked") { dechunk(body) } else { body.to_vec() };
    Ok((code, String::from_utf8_lossy(&body).into_owned()))
}

/// A streamed POST (server-sent events): calls `on_data` with each `data:` payload as it
/// arrives, until `[DONE]`, the connection closes, or `on_data` returns false (which drops the
/// connection, so the server stops generating). HTTP/1.0, so the body isn't chunked.
/// While the server is silent (reading a long prompt), `on_data("")` is called every STREAM_TICK, so the caller
/// can stop a request that hasn't produced a token yet; `timeout` is the longest silence allowed.
pub fn stream(port: u16, path: &str, body: &str, timeout: Duration, on_data: &mut dyn FnMut(&str) -> bool) -> Result<(), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).map_err(|e| format!("can't reach the model server on port {port}: {e}"))?;
    let _ = s.set_read_timeout(Some(STREAM_TICK.min(timeout)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(30)));
    let head = format!(
        "POST {path} HTTP/1.0\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nAccept: text/event-stream\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    s.write_all(head.as_bytes()).and_then(|_| s.write_all(body.as_bytes())).map_err(|e| format!("send failed: {e}"))?;
    let mut buf: Vec<u8> = Vec::with_capacity(16 << 10);
    let mut chunk = [0u8; 8192];
    let mut in_body = false;
    let mut status = 0u16;
    let mut err_body = String::new();
    let mut quiet = std::time::Instant::now();
    loop {
        let n = match s.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                if quiet.elapsed() >= timeout {
                    return Err(format!("the model didn't answer within {} s", timeout.as_secs()));
                }
                if !on_data("") {
                    return Ok(());
                }
                continue;
            }
            Err(e) => return Err(format!("read failed: {e}")),
        };
        quiet = std::time::Instant::now();
        buf.extend_from_slice(&chunk[..n]);
        if !in_body {
            let Some(split) = buf.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
            let head = String::from_utf8_lossy(&buf[..split]).to_string();
            status = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
            buf.drain(..split + 4);
            in_body = true;
        }
        if status != 200 {
            err_body.push_str(&String::from_utf8_lossy(&buf));
            buf.clear();
            continue;
        }
        // hand over each complete line; keep a partial line for the next read
        while let Some(nl) = buf.iter().position(|&b| b == b'\n') {
            let line = String::from_utf8_lossy(&buf[..nl]).trim_end_matches('\r').to_string();
            buf.drain(..=nl);
            if let Some(data) = line.strip_prefix("data:") {
                let data = data.trim_start();
                if data == "[DONE]" {
                    return Ok(());
                }
                if !on_data(data) {
                    return Ok(());
                }
            }
        }
    }
    if status != 200 {
        return Err(format!("HTTP {status}: {}", crate::cut(err_body.trim(), 300)));
    }
    Ok(())
}

/// How often `stream` looks up from a silent connection.
const STREAM_TICK: Duration = Duration::from_millis(500);

fn dechunk(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let Some(nl) = b[i..].windows(2).position(|w| w == b"\r\n") else { break };
        let line = String::from_utf8_lossy(&b[i..i + nl]);
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        i += nl + 2;
        if size == 0 {
            break;
        }
        let end = (i + size).min(b.len());
        out.extend_from_slice(&b[i..end]);
        i = end + 2;
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn dechunks() {
        assert_eq!(super::dechunk(b"4\r\nWiki\r\n5;x=1\r\npedia\r\n0\r\n\r\n"), b"Wikipedia");
    }

    /// A server that is silent before its first token and between two: nothing is lost across the idle ticks,
    /// and a tick can stop the request before any token came.
    #[test]
    fn a_silent_stream_ticks_and_loses_nothing() {
        use std::io::{Read, Write};
        use std::time::{Duration, Instant};
        let serve = |pauses: [u64; 2]| {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let h = std::thread::spawn(move || {
                let (mut c, _) = l.accept().unwrap();
                let mut b = [0u8; 2048];
                let _ = c.read(&mut b);
                std::thread::sleep(Duration::from_millis(pauses[0]));
                let _ = c.write_all(b"HTTP/1.0 200 OK\r\n\r\ndata: one\n");
                std::thread::sleep(Duration::from_millis(pauses[1]));
                let _ = c.write_all(b"data: two\ndata: [DONE]\n");
            });
            (port, h)
        };
        let (port, h) = serve([1200, 700]);
        let (mut got, mut ticks) = (Vec::new(), 0);
        super::stream(port, "/x", "{}", Duration::from_secs(10), &mut |d| {
            if d.is_empty() { ticks += 1 } else { got.push(d.to_string()) }
            true
        })
        .unwrap();
        h.join().unwrap();
        assert_eq!(got, ["one", "two"]);
        assert!(ticks >= 2, "{ticks}");
        // stopped from a tick, before the first token
        let (port, h) = serve([3000, 0]);
        let t = Instant::now();
        let mut seen = 0;
        super::stream(port, "/x", "{}", Duration::from_secs(10), &mut |d| {
            seen += usize::from(!d.is_empty());
            false
        })
        .unwrap();
        assert!(t.elapsed() < Duration::from_millis(1500) && seen == 0, "{:?} {seen}", t.elapsed());
        h.join().unwrap();
        // silence past the limit is still the old error
        let (port, h) = serve([2500, 0]);
        let e = super::stream(port, "/x", "{}", Duration::from_secs(1), &mut |_| true).unwrap_err();
        assert!(e.contains("didn't answer within 1 s"), "{e}");
        h.join().unwrap();
    }
}
