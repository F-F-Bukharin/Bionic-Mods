//! Tokens generated today, for the Agents panel's counter ("685 tok/s · 1.2M today"). The Images ticker feeds it once
//! a second and writes the total into agents\gpu.js (`today`). Kept in agents\tokens.json: counts, a log path and read
//! positions only, never chat text. A kit restart neither loses nor counts twice.
//!
//! Both sources are exact counts of finished requests (the live rate in gpu.js covers the one still running):
//! - Bionic's llama-server log: each finished request prints `... print_timing: ... eval time = X ms / N tokens`.
//!   Only the bytes added since the last read are scanned, in 64 KB pieces through one reused buffer.
//! - Basalt: the rise of its lifetime counter `basalt_generation_tokens_total` since the last read.
//!
//! The read position is saved only together with a count change. Bytes past a saved position held no finished
//! request when it was saved (any would have changed the count and saved again), so re-reading them after a restart
//! adds nothing.
//!
//! KIT_METER_FIX=0 brings back the old rules: one read position (a log followed again, after another, is read anew),
//! a state saved on another day keeps its read positions and Basalt baseline, and a Basalt that stops answering
//! keeps its baseline.

use crate::json::{self, Json};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const CHUNK: usize = 64 * 1024;

pub struct Meter {
    /// local date the count belongs to, yyyymmdd
    day: u32,
    pub today: u64,
    /// the llama-server log followed, and the byte after the last whole line read
    log: PathBuf,
    off: u64,
    /// Basalt: the model of the last counter read and that read (None: no baseline yet)
    bmodel: String,
    bw: Option<u64>,
    buf: Vec<u8>,
    /// something worth saving changed (see the module note: not a read position alone)
    dirty: bool,
    /// KIT_METER_FIX (default on): the rules below
    fix: bool,
    /// read positions of the logs followed before this one (newest last, at most LOGS), so a log that becomes the
    /// newest again (its time touched) is read on from where it was left, not again from its start
    logs: Vec<(PathBuf, u64)>,
    /// Basalt reads that failed in a row; at MISSES the baseline goes (a Basalt started later counts from its own)
    misses: u8,
}

const LOGS: usize = 8;
const MISSES: u8 = 3;

pub fn day_of(t: &crate::sys::SysTime) -> u32 {
    t.year as u32 * 10_000 + t.month as u32 * 100 + t.day as u32
}

impl Meter {
    /// The saved state (agents\tokens.json), or a fresh one; a count from another day starts again at 0.
    pub fn load(raw: Option<&str>, day: u32) -> Meter {
        let fix = std::env::var("KIT_METER_FIX").map_or(true, |v| v.trim() != "0");
        let mut m = Meter { day, today: 0, log: PathBuf::new(), off: 0, bmodel: String::new(), bw: None, buf: Vec::new(), dirty: false, fix, logs: Vec::new(), misses: 0 };
        let Some(j) = raw.and_then(|r| json::parse(r).ok()) else { return m };
        let num = |k: &str| j.get(k).and_then(Json::num).filter(|n| n.is_finite() && *n >= 0.0).map(|n| n as u64);
        let same_day = num("day") == Some(day as u64);
        if same_day {
            m.today = num("today").unwrap_or(0);
        }
        m.bmodel = j.get("bmodel").and_then(Json::str).unwrap_or("").to_string();
        // a state saved on another day is stale: what the logs and Basalt's counter got while kit was off belongs to
        // that day, so each log is picked up as one not seen before (today's from its start, older ones from their
        // end) and Basalt's next read only sets the baseline
        if fix && !same_day {
            return m;
        }
        m.log = PathBuf::from(j.get("log").and_then(Json::str).unwrap_or(""));
        m.off = num("off").unwrap_or(0);
        m.bw = num("bw");
        if fix && let Some(Json::Arr(items)) = j.get("logs") {
            for it in items.iter().rev().take(LOGS).rev() {
                let (Some(p), Some(o)) = (it.get("p").and_then(Json::str), it.get("o").and_then(Json::num)) else { continue };
                if !p.is_empty() && o.is_finite() && o >= 0.0 && Path::new(p) != m.log {
                    m.logs.push((PathBuf::from(p), o as u64));
                }
            }
        }
        m
    }

    /// A new local day starts the count again at 0 (read positions and the Basalt baseline carry over).
    pub fn roll(&mut self, day: u32) {
        if day != self.day {
            self.day = day;
            self.today = 0;
            self.dirty = true;
        }
    }

    fn add(&mut self, n: u64) {
        if n > 0 {
            self.today = self.today.saturating_add(n);
            self.dirty = true;
        }
    }

    /// Follows the newest llama-server log (`path`, now `len` bytes). A log not seen before is read from its start
    /// when its name says today (`2026-12-18.1.log`: everything in it is today's), else from its end.
    pub fn llama(&mut self, path: &Path, len: u64) {
        if path != self.log {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let d = self.day;
            let today = format!("{:04}-{:02}-{:02}", d / 10_000, d / 100 % 100, d % 100);
            let mut seen = None;
            if self.fix {
                if let Some(i) = self.logs.iter().position(|(p, _)| p == path) {
                    seen = Some(self.logs.remove(i).1);
                }
                if !self.log.as_os_str().is_empty() {
                    if self.logs.len() == LOGS {
                        self.logs.remove(0);
                    }
                    self.logs.push((std::mem::take(&mut self.log), self.off));
                }
            }
            self.off = seen.unwrap_or(if name.starts_with(&today) { 0 } else { len });
            self.log = path.to_path_buf();
            self.dirty = true;
        }
        if len < self.off {
            self.off = 0; // the file was replaced or cut
        }
        if len > self.off {
            let n = self.scan(len);
            self.add(n);
        }
    }

    /// Counts the finished requests in the log bytes off..len, moving `off` to the end of the last whole line.
    /// A line longer than CHUNK (a prompt dumped into the log) is skipped whole.
    fn scan(&mut self, len: u64) -> u64 {
        let Ok(mut f) = File::open(&self.log) else { return 0 };
        if f.seek(SeekFrom::Start(self.off)).is_err() {
            return 0;
        }
        let mut buf = std::mem::take(&mut self.buf);
        buf.resize(CHUNK, 0);
        let (mut have, mut rd, mut done, mut total) = (0usize, self.off, self.off, 0u64);
        while rd < len {
            let want = (CHUNK - have).min((len - rd) as usize);
            let n = match f.read(&mut buf[have..have + want]) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            have += n;
            rd += n as u64;
            match buf[..have].iter().rposition(|&b| b == b'\n') {
                Some(nl) => {
                    let whole = nl + 1;
                    total += count_eval(&buf[..whole]);
                    buf.copy_within(whole..have, 0);
                    have -= whole;
                    done += whole as u64;
                }
                None if have == CHUNK => {
                    done += have as u64;
                    have = 0;
                }
                None => {}
            }
        }
        self.off = done;
        self.buf = buf;
        total
    }

    /// Basalt's lifetime counter read now (`written`) for `model`. The rise since the last read is today's; a counter
    /// that went down is a restart that kept no totals (all of it is new); a new model, or the first read, only sets
    /// the baseline (its counter says nothing about today).
    pub fn basalt(&mut self, model: &str, written: u64) {
        self.misses = 0;
        match self.bw {
            Some(w) if self.bmodel == model => self.add(if written >= w { written - w } else { written }),
            _ => {
                self.bmodel = model.to_string();
                self.dirty = true;
            }
        }
        if self.bw != Some(written) {
            self.bw = Some(written);
            self.dirty = true;
        }
    }

    /// Basalt didn't answer (or isn't the model server): after MISSES in a row its baseline goes, so a Basalt
    /// started later (its counter restored from a totals file a little behind, or started at 0 and already past the
    /// old value) is not compared with this one's.
    pub fn basalt_gone(&mut self) {
        if !self.fix || self.bw.is_none() {
            return;
        }
        self.misses += 1;
        if self.misses >= MISSES {
            self.misses = 0;
            self.bw = None;
            self.dirty = true;
        }
    }

    /// The JSON to save when something changed since the last call.
    pub fn take_save(&mut self) -> Option<String> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        let mut logs = String::new();
        for (p, o) in &self.logs {
            if !logs.is_empty() {
                logs.push(',');
            }
            logs.push_str(&format!("{{\"p\":{},\"o\":{o}}}", json::quote(&p.to_string_lossy())));
        }
        Some(format!(
            "{{\"day\":{},\"today\":{},\"log\":{},\"off\":{},\"bmodel\":{},\"bw\":{},\"logs\":[{logs}]}}\n",
            self.day,
            self.today,
            json::quote(&self.log.to_string_lossy()),
            self.off,
            json::quote(&self.bmodel),
            self.bw.map_or("null".to_string(), |w| w.to_string())
        ))
    }

    /// The save `take_save` gave couldn't be written: keep it due, so the next call gives it again.
    pub fn save_failed(&mut self) {
        self.dirty = true;
    }
}

/// The generated tokens of the finished requests in whole log lines: the N of each
/// `print_timing: ... eval time = X ms / N tokens` line (not `prompt eval time`). A byte scan, no allocation.
fn count_eval(text: &[u8]) -> u64 {
    const EVAL: &[u8] = b"eval time =";
    let mut total = 0u64;
    for line in text.split(|&b| b == b'\n') {
        let Some(at) = find(line, EVAL) else { continue };
        if line[..at].ends_with(b"prompt ") || find(&line[..at], b"print_timing").is_none() {
            continue;
        }
        let rest = &line[at + EVAL.len()..];
        let Some(slash) = rest.iter().position(|&b| b == b'/') else { continue };
        let digits = rest[slash + 1..].iter().skip_while(|&&b| b == b' ');
        let mut n = 0u64;
        let mut any = false;
        for &b in digits {
            if !b.is_ascii_digit() {
                break;
            }
            n = n.saturating_mul(10).saturating_add((b - b'0') as u64);
            any = true;
        }
        if any {
            total += n;
        }
    }
    total
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const LOG: &str = "[2026-12-18 20:03:29][DEBUG] 7.07.376.867 I slot print_timing: id  0 | task 647 | n_gen =    100, tg =  17.52 t/s, tg_3s =  17.70 t/s\n\
[2026-12-18 20:03:32][DEBUG] 7.09.837.746 I slot print_timing: id  0 | task 647 | prompt eval time =     997.98 ms /    12 tokens (   83.17 ms per token,    12.02 tokens per second)\n\
7.09.837.751 I slot print_timing: id  0 | task 647 |        eval time =    8110.24 ms /   141 tokens (   57.93 ms per token,    17.26 tokens per second)\n\
7.09.837.752 I slot print_timing: id  0 | task 647 |       total time =    9108.23 ms /   153 tokens\n\
[2026-12-18 20:03:32][DEBUG] 7.09.837.985 I slot      release: id  0 | task 647 | stop processing: n_tokens = 9881, truncated = 0\n";

    #[test]
    fn counts_eval_lines_only() {
        assert_eq!(count_eval(LOG.as_bytes()), 141);
        assert_eq!(count_eval(b"user said: eval time = 5 ms / 900 tokens\n"), 0); // not a print_timing line
        assert_eq!(count_eval(b""), 0);
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("kit-meter-{}-{name}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        d.join("2026-12-18.1.log")
    }

    #[test]
    fn follows_the_log_counts_each_request_once_and_survives_a_restart() {
        let p = tmp("follow");
        std::fs::write(&p, LOG).unwrap();
        let mut m = Meter::load(None, 20261218);
        m.llama(&p, std::fs::metadata(&p).unwrap().len());
        assert_eq!(m.today, 141, "today's log is read from its start");
        // half a line written: not counted until the line is whole
        let half = "7.10.0 I slot print_timing: id  1 | task 9 |        eval time =    10.00 ms /   ";
        std::fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(half.as_bytes()).unwrap();
        m.llama(&p, std::fs::metadata(&p).unwrap().len());
        assert_eq!(m.today, 141);
        let saved = m.take_save().unwrap();
        assert!(m.take_save().is_none(), "nothing new: nothing to save");
        std::fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(b"59 tokens (x)\n").unwrap();
        m.llama(&p, std::fs::metadata(&p).unwrap().len());
        assert_eq!(m.today, 200);
        // a restart from the state saved before the last request: that request is counted once, not twice
        let mut r = Meter::load(Some(&saved), 20261218);
        assert_eq!(r.today, 141);
        r.llama(&p, std::fs::metadata(&p).unwrap().len());
        assert_eq!(r.today, 200);
        r.llama(&p, std::fs::metadata(&p).unwrap().len());
        assert_eq!(r.today, 200, "no new bytes: nothing added");
        // the next day starts at 0; a saved count of another day is not today's
        r.roll(20261219);
        assert_eq!(r.today, 0);
        assert_eq!(Meter::load(Some(&saved), 20261219).today, 0);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn a_log_of_another_day_is_followed_from_its_end_and_long_lines_are_skipped() {
        let p = tmp("old").with_file_name("2026-12-17.1.log");
        std::fs::write(&p, LOG).unwrap();
        let mut m = Meter::load(None, 20261218);
        m.llama(&p, std::fs::metadata(&p).unwrap().len());
        assert_eq!(m.today, 0, "yesterday's requests are not today's");
        let mut big = vec![b'x'; CHUNK * 2 + 7];
        big.push(b'\n');
        let mut f = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        f.write_all(&big).unwrap();
        f.write_all(LOG.as_bytes()).unwrap();
        drop(f);
        m.llama(&p, std::fs::metadata(&p).unwrap().len());
        assert_eq!(m.today, 141, "a line longer than the buffer is skipped, the lines after it counted");
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn basalt_counter_rises_restarts_and_model_changes() {
        let mut m = Meter::load(None, 20261218);
        m.basalt("Qwen4-35B-A3B", 1_000_000);
        assert_eq!(m.today, 0, "the first read only sets the baseline");
        m.basalt("Qwen4-35B-A3B", 1_000_685);
        assert_eq!(m.today, 685);
        m.basalt("Qwen4-35B-A3B", 40); // restarted without a totals file
        assert_eq!(m.today, 725);
        m.basalt("Other", 9_000_000); // another model: new baseline
        assert_eq!(m.today, 725);
        m.basalt("Other", 9_000_010);
        assert_eq!(m.today, 735);
        let s = m.take_save().unwrap();
        let mut r = Meter::load(Some(&s), 20261218);
        r.basalt("Other", 9_000_020);
        assert_eq!(r.today, 745, "the baseline survives a kit restart");
    }

    #[test]
    fn a_log_followed_again_goes_on_from_where_it_was_left() {
        let p1 = tmp("perfile");
        let p2 = p1.with_file_name("2026-12-18.2.log");
        std::fs::write(&p1, LOG).unwrap();
        std::fs::write(&p2, LOG).unwrap();
        let len = |p: &Path| std::fs::metadata(p).unwrap().len();
        let mut m = Meter::load(None, 20261218);
        m.llama(&p1, len(&p1));
        m.llama(&p2, len(&p2));
        assert_eq!(m.today, 282);
        // .1 touched (it becomes the newest by time), then .2 again: neither is read from its start again
        m.llama(&p1, len(&p1));
        m.llama(&p2, len(&p2));
        assert_eq!(m.today, 282, "no log counted twice");
        // and that survives a restart
        let s = m.take_save().unwrap();
        let mut r = Meter::load(Some(&s), 20261218);
        r.llama(&p1, len(&p1));
        r.llama(&p2, len(&p2));
        assert_eq!(r.today, 282);
        std::fs::OpenOptions::new().append(true).open(&p1).unwrap().write_all(LOG.as_bytes()).unwrap();
        r.llama(&p1, len(&p1));
        assert_eq!(r.today, 423, "new lines of an older log still count");
        let _ = std::fs::remove_dir_all(p1.parent().unwrap());
    }

    #[test]
    fn a_state_from_another_day_doesnt_count_the_tail_written_while_kit_was_off() {
        let p = tmp("stale").with_file_name("2026-12-17.1.log");
        std::fs::write(&p, LOG).unwrap();
        let mut m = Meter::load(None, 20261217);
        m.llama(&p, std::fs::metadata(&p).unwrap().len());
        m.basalt("Q", 100);
        let s = m.take_save().unwrap();
        // kit off; yesterday's log gets one more request; kit starts the next day
        std::fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(LOG.as_bytes()).unwrap();
        let mut r = Meter::load(Some(&s), 20261218);
        r.llama(&p, std::fs::metadata(&p).unwrap().len());
        assert_eq!(r.today, 0, "yesterday's tail is not today's");
        r.basalt("Q", 900);
        assert_eq!(r.today, 0, "a stale Basalt baseline is not used");
        r.basalt("Q", 950);
        assert_eq!(r.today, 50);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn a_basalt_that_stops_answering_loses_its_baseline_and_a_failed_save_stays_due() {
        let mut m = Meter::load(None, 20261218);
        m.basalt("Q", 1_000_000);
        m.basalt("Q", 1_000_100);
        assert_eq!(m.today, 100);
        m.basalt_gone();
        m.basalt("Q", 1_000_150); // one missed read: same server
        assert_eq!(m.today, 150);
        for _ in 0..MISSES {
            m.basalt_gone();
        }
        // restarted with a totals file a little behind: not a million new tokens
        m.basalt("Q", 999_990);
        assert_eq!(m.today, 150);
        m.basalt("Q", 1_000_000);
        assert_eq!(m.today, 160);
        assert!(m.take_save().is_some());
        assert!(m.take_save().is_none());
        m.basalt("Q", 1_000_005);
        let s = m.take_save().unwrap();
        m.save_failed();
        assert_eq!(m.take_save().as_deref(), Some(s.as_str()), "the write failed: given again");
    }
}
