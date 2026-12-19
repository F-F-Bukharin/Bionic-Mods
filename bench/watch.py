"""Prints one line per finished bench run (results.jsonl) and a progress line for the running one every ~3 min."""
import glob, json, os, re, sys, time

os.chdir(os.path.dirname(os.path.abspath(__file__)))
seen = sum(1 for _ in open("results.jsonl", encoding="utf-8")) if os.path.exists("results.jsonl") else 0
last_prog, last_log = 0.0, None
EVAL = re.compile(r"\s+eval time = +[\d.]+ ms / +(\d+) tokens \( +[\d.]+ ms per token, +([\d.]+) tokens per second\)")


def summary(r):
    out = [r.get("label", "?")]
    for k, v in r.items():
        if k.startswith("conc") and isinstance(v, dict):
            out.append(f"{k}: slot {v.get('slot_tps_median')} comb {v.get('comb_median')}")
        elif k.startswith("conc") and k.endswith("combined_tps"):
            out.append(f"{k[:-13]}: comb {v}")
        elif k in ("tg_tps_median", "slot_tps_median", "vram_loaded_mib"):
            out.append(f"{k} {v}")
        elif k.startswith(("depth", "needle")):
            out.append(f"{k} {v}")
    d = r.get("draft") or {}
    for k, v in d.items():
        if isinstance(v, dict) and "mean" in json.dumps(v):
            out.append(f"draft {k} {json.dumps(v)[:80]}")
    if r.get("error"):
        out.append("ERROR " + str(r["error"])[:100])
    return " | ".join(out)[:600]


while True:
    try:
        lines = open("results.jsonl", encoding="utf-8").read().splitlines()
        for l in lines[seen:]:
            try:
                print("DONE " + summary(json.loads(l)), flush=True)
            except Exception as e:
                print(f"DONE (unparsed line: {e})", flush=True)
        seen = len(lines)
        logs = sorted(glob.glob("log-*.txt"), key=os.path.getmtime)
        cur = logs[-1] if logs else None
        if cur and time.time() - os.path.getmtime(cur) < 120 and (cur != last_log or time.time() - last_prog > 180):
            ev = EVAL.findall(open(cur, encoding="utf-8", errors="replace").read()[-20000:])
            tail = ", ".join(f"{float(t):.0f}" for _, t in ev[-4:]) or "loading/prefill"
            print(f"RUNNING {cur[4:-4]}: last decode tok/s {tail}", flush=True)
            last_prog, last_log = time.time(), cur
    except Exception as e:
        print(f"watch error: {e}", flush=True)
    time.sleep(20)
