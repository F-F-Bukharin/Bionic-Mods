"""Live tracker for the Basalt game test: gate phase changes, gate.log lines, and every 10 s while Basalt generates:
decode tok/s (from basalt_generation_tokens_total), running requests, tokens so far. Client only, read-only."""
import json, re, time, urllib.request

GATE = "http://127.0.0.1:8080/gate/status"
METRICS = "http://127.0.0.1:8081/metrics?format=prometheus"
LOG = r"C:\Users\Huntress\.lmstudio\basalt\gate.log"


def get(url, t=3):
    with urllib.request.urlopen(url, timeout=t) as r:
        return r.read().decode("utf-8", "replace")


def metric(text, name):
    tot = None
    for line in text.splitlines():
        if (line.startswith(name + "{") or line.startswith(name + " ")) and not line.startswith("#"):
            try:
                v = float(line.rsplit(" ", 1)[1])
            except ValueError:
                continue
            tot = (tot or 0) + v
    return tot


def say(m):
    print(f"{time.strftime('%H:%M:%S')} {m}", flush=True)


phase, logpos = None, 0
try:
    logpos = len(open(LOG, encoding="utf-8", errors="replace").read())
except OSError:
    pass
start_tok, t0, last_tok, last_t, last_print, peak = None, None, None, None, 0, 0.0
while True:
    try:
        s = json.loads(get(GATE))
        if s.get("phase") != phase:
            phase = s.get("phase")
            key = (phase, s.get("error"))
            if phase != "starting" and key != getattr(say, "lastgate", None):
                say.lastgate = key
                say(f"GATE {phase}" + (f" (error: {s['error']})" if s.get("error") else ""))
    except Exception:
        if phase != "down":
            phase = "down"
            say("GATE not answering")
    try:
        txt = open(LOG, encoding="utf-8", errors="replace").read()
        for line in txt[logpos:].splitlines():
            msg = line[20:200]
            if line.strip() and msg != getattr(say, "lastlog", None):
                say.lastlog = msg
                say("LOG " + msg)
        logpos = len(txt)
    except OSError:
        pass
    if phase in ("ready", "up", "running", "loaded") or (phase and "start" not in phase and phase not in ("stopped", "down")):
        try:
            m = get(METRICS)
            tok = metric(m, "basalt_generation_tokens_total")
            run = metric(m, "basalt_requests_running") or 0
            kv = metric(m, "basalt_kv_cache_used_tokens") or 0
            now = time.time()
            if tok is not None:
                if start_tok is None:
                    start_tok, t0 = tok, now
                if last_tok is not None and now - last_print >= 10:
                    rate = (tok - last_tok) / max(now - last_t, 1e-6)
                    new_peak = rate > peak + 1
                    peak = max(peak, rate)
                    changed = int(run) != getattr(say, "run", -1)
                    if (rate > 0 or run) and (new_peak or changed or now - getattr(say, "t", 0) >= 60):
                        say.run, say.t = int(run), now
                        say(f"{rate:7.0f} tok/s now | peak {peak:5.0f} | running {int(run):2d} | {int(tok):,} tokens since Basalt started | KV {int(kv/1000)}k")
                    last_print, last_tok, last_t = now, tok, now
                elif last_tok is None:
                    last_tok, last_t, last_print = tok, now, now
        except Exception:
            pass
    time.sleep(2)
