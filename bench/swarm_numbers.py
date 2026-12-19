"""Samples Basalt's live metrics every 3 s during a swarm run and exits with a summary once the run ends
(running requests back to 0 for 60 s after at least 3 ran at once), or after 45 min. Read-only."""
import time, urllib.request, statistics

URL = "http://127.0.0.1:8081/metrics?format=prometheus"


def sample():
    try:
        with urllib.request.urlopen(URL, timeout=3) as r:
            body = r.read().decode("utf-8", "replace")
    except Exception:
        return None
    tps = run = 0.0
    for l in body.splitlines():
        if l.startswith("basalt_decode_tokens_per_second{"):
            tps += float(l.rsplit(" ", 1)[1])
        elif l.startswith("basalt_requests_running{"):
            run += float(l.rsplit(" ", 1)[1])
    return tps, int(run)


t0 = time.time()
rows, peak_run, idle_since, down = [], 0, None, 0
while time.time() - t0 < 45 * 60:
    s = sample()
    now = time.time()
    if s is None:
        down += 1
    else:
        tps, run = s
        rows.append((now, tps, run))
        peak_run = max(peak_run, run)
        if run == 0 and peak_run >= 3:
            idle_since = idle_since or now
            if now - idle_since >= 60:
                break
        else:
            idle_since = None
    time.sleep(3)


def stats(sel, label):
    v = [t for _, t, _ in sel if t > 1]
    if not v:
        return f"{label}: no samples"
    return f"{label}: median {statistics.median(v):.0f} tok/s, peak {max(v):.0f} tok/s ({len(v)} samples)"


print(f"swarm sampled {(rows[-1][0] - rows[0][0]) / 60 if rows else 0:.1f} min, peak running at once: {peak_run}, Basalt unreachable samples: {down}")
for n in range(max(peak_run, 1), 0, -1):
    print(stats([r for r in rows if r[2] == n], f"{n} running"))
print(stats([r for r in rows if r[2] >= 4], "4+ running (all helpers or lead + 3)"))
