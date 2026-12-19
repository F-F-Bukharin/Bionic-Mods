"""Watches C:\\Users\\Huntress\\.lmstudio\\basalt\\current-config.txt (written by the user's basalt-autorun.ps1). For each config, once 127.0.0.1:8080
answers, runs basalt_bench.py (client only, never starts/stops Basalt), then creates basalt\\next.flag so the script moves on. Exits on "done"."""
import json, os, subprocess, sys, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
BASE = r"C:\Users\Huntress\.lmstudio\basalt"
CFG, FLAG = os.path.join(BASE, "current-config.txt"), os.path.join(BASE, "next.flag")
LOG = os.path.join(HERE, "basalt_watch.log")


def say(m):
    line = f"{time.strftime('%H:%M:%S')} {m}"
    print(line, flush=True)
    open(LOG, "a", encoding="utf-8").write(line + "\n")


def answers():
    """True once Basalt's /health says the model is loaded (the page is up at once while the weights still load)."""
    try:
        with urllib.request.urlopen("http://127.0.0.1:8080/health", timeout=5) as r:
            h = json.loads(r.read())
            return bool(h.get("loaded")) and not h.get("loading")
    except Exception:
        return False


def last(label):
    got = None
    for l in open(os.path.join(HERE, "results.jsonl"), encoding="utf-8"):
        d = json.loads(l)
        if d.get("label") == label:
            got = d
    return got


def bench(label, conc, reps, max_tokens):
    subprocess.run([sys.executable, os.path.join(HERE, "basalt_bench.py"), label, "--conc", conc, "--reps", str(reps), "--max-tokens", str(max_tokens), "--no-prefill"],
                   capture_output=True, text=True)
    r = last(label)
    say(f"{label}: " + (("ERROR " + r["error"][:120]) if r and r.get("error") else ("no result" if not r else
        " ".join(f"{k}={v['slot_tps_median']}/{v['comb_median']}" for k, v in r.items() if k.startswith("conc")) + f" gpu={r.get('gpu')} shared={r.get('gpu_shared_mib')} ws={r.get('ws_gib')}")))
    return r


done = set()
say("watching for Basalt")
while True:
    cfg = open(CFG).read().strip() if os.path.exists(CFG) else ""
    if cfg == "done":
        say("autorun says done")
        break
    if cfg and cfg not in done and answers():
        say(f"config {cfg}: model loaded, measuring")
        time.sleep(10)
        for attempt in (1, 2):
            r = bench(f"R-12-{cfg}" + ("" if attempt == 1 else "-retry"), "1,2,4,8", 2, 400)
            if r and not r.get("error"):
                break
            time.sleep(30)
        if "dflash2" in cfg:
            bench(f"R-12-{cfg}-c8long", "8", 1, 1024)
        done.add(cfg)
        open(FLAG, "w").close()
        say(f"config {cfg}: next.flag created")
    time.sleep(10)
