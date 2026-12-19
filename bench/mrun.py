"""mrun: driver for the M- sets (NemoChonk NEW vs Mistral BASE). usage: python mrun.py SET [SET ...]   (create STOP-M here to stop after the
current start). Each start = one `python bench3.py` subprocess (fresh llama-server on 127.0.0.1:18181). After every start one summary line
is appended to mistral-progress.log; rc 4 (foreign llama-server / basalt running) or a busy GPU stops everything."""
import json, os, statistics, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
RES = os.path.join(HERE, "results.jsonl")
PROG = os.path.join(HERE, "mistral-progress.log")
sys.path.insert(0, HERE)
import bench3

NEW, BASE = bench3.NEW, bench3.BASE
OPT = ["--kv-unified", "-c", "65536", "-b", "2048", "-t", "10", "--moe-cache-mib", "6144", "-ctk", "q8_0", "-ctv", "q8_0", "-fa", "on", "-lm", "mmap"]


def log(setname, msg):
    line = f"{time.strftime('%H:%M:%S')} {setname}: {msg}"
    print(line, flush=True)
    open(PROG, "a", encoding="utf-8").write(line + "\n")


def S(label, setname, model=NEW, build="cuda", np_=3, conc="1,3", extra=None, ub="512", hard="", deep="", reps=3, n_predict=400, ctx=None):
    ex = list(OPT) if extra is None else list(extra)
    if ctx:
        ex[ex.index("-c") + 1] = str(ctx)
    if "-ub" not in ex:
        ex += ["-ub", str(ub)]
    return dict(label=label, set=setname, model=model, build=build, np=np_, conc=conc, extra=ex, hard=hard, deep=deep, reps=reps, n_predict=n_predict)


def with_(extra, **kw):
    """replace/append flag values: with_(OPT, **{'--moe-cache-mib': '4096'})"""
    ex = list(extra)
    for k, v in kw.items():
        k = k.replace("_", "-") if not k.startswith("-") else k
        if k in ex:
            ex[ex.index(k) + 1] = str(v)
        else:
            ex += [k, str(v)]
    return ex


def last_row(label):
    row = None
    for l in open(RES, encoding="utf-8"):
        if l.startswith("{") and f'"label": "{label}"' in l:
            row = json.loads(l)
    return row


def summ(r):
    if r is None:
        return "no result row"
    parts = [f"load {r.get('load_s')}s"]
    for k in sorted(k for k in r if k.startswith("conc") and isinstance(r[k], dict)):
        v = r[k]
        parts.append(f"{k} {v['slot_tps_median']}/slot {v['comb_median']} comb")
    for k in sorted(k for k in r if k.startswith("hard") and isinstance(r[k], dict)):
        h = r[k]
        parts.append(f"{k}: " + (h.get("error", "") or f"{h['recall']} decoys {h['decoy_taken']} miss {h['missing']} prompt {h['prompt_n']} prefill {h['prefill_s']}s ({h['pp_tps']} t/s) decode {h['decode_tps']} t/s n={h['n_gen']} {h['stop']}"))
    for k in sorted(k for k in r if k.startswith("deep") and isinstance(r[k], dict)):
        d = r[k]
        parts.append(f"{k}: prefill {d.get('prefill_s')}s decode {d.get('tps_median')} t/s")
    parts.append(f"VRAM {r.get('vram_after_load_mib')}MiB peak {max((r.get('vram_peak_mib') or {0: 0}).values())} shared {(r.get('gpu_shared_mib') or {}).get('max')} ram_min {r.get('free_ram_gib_min')}GiB cpu {r.get('cpu_s_per_tok')}s/tok")
    if r.get("draft", {}).get("all_measured"):
        parts.append(f"draft acc {r['draft']['all_measured'].get('accept_pooled')} len {r['draft']['all_measured'].get('mean_len')}")
    if r.get("error"):
        parts.append("ERROR: " + str(r["error"])[:120])
    return " | ".join(parts)


def gpu_busy():
    m = bench3.b2.gpu_mem()
    return m is not None and m > 3500


def wait_ram(min_gib, limit_s=600):
    t0 = time.time()
    while bench3.avail_gib() < min_gib and time.time() - t0 < limit_s:
        time.sleep(10)
    return bench3.avail_gib() >= min_gib


def run_start(s):
    if os.path.exists(os.path.join(HERE, "STOP-M")):
        log(s["set"], f"{s['label']} skipped: STOP-M present")
        return "stop"
    if gpu_busy():
        log(s["set"], f"{s['label']} STOP: GPU memory {bench3.b2.gpu_mem()} MiB in use (another model loaded?)")
        return "stop"
    if not wait_ram(20):
        log(s["set"], f"{s['label']} skipped: free RAM {bench3.avail_gib():.1f} GiB < 20 after 10 min")
        return "skip"
    cmd = [sys.executable, "-I", os.path.join(HERE, "bench3.py"), s["label"], s["build"], "--model", s["model"], "--np", str(s["np"]),
           "--conc", s["conc"], "--reps", str(s["reps"]), "--n-predict", str(s["n_predict"])]
    if s["hard"]:
        cmd += ["--hard", s["hard"]]
    if s["deep"]:
        cmd += ["--deep", s["deep"]]
    cmd += ["--"] + s["extra"]
    outp = os.path.join(HERE, f"out-{s['label']}.txt")
    with open(outp, "w", encoding="utf-8") as f:
        rc = subprocess.run(cmd, stdout=f, stderr=subprocess.STDOUT, cwd=HERE).returncode
    r = last_row(s["label"])
    log(s["set"], f"{s['label']} [{s['build']} np{s['np']} {' '.join(x for x in s['extra'] if x not in ('-lm', 'mmap'))}] rc={rc}: {summ(r)}")
    return "stop" if rc == 4 else "ok"


def SETS():
    out = {}
    # set 0: pretest, ALL of Mistral 5 Nano Optimal's settings on NEW (and on BASE for a like-for-like): 3 slots, ctx 65536, q8 KV, mmap, -b 2048 -ub 512, t10, moe 6144, fit on
    out["0"] = [S("M-0-new", "set0 NEW-pretest", NEW, conc="1,2,3", ub=512), S("M-0-base", "set0 BASE-ref", BASE, conc="1,2,3", ub=512)]
    # set 1: A/B, np4 ub2048, conc 1-4, 3 alternated starts
    ab = lambda m, tag, i: S(f"M-1-{tag}-s{i}", "set1", m, np_=4, conc="1,2,3,4", ub=2048)
    out["1"] = [ab(m, t, i) for i in (1, 2, 3) for m, t in ((NEW, "new"), (BASE, "base"))]
    return out


if __name__ == "__main__":
    allsets = SETS()
    for name in sys.argv[1:]:
        for s in allsets[name]:
            if run_start(s) == "stop":
                log(name, "stopping")
                sys.exit(0)
        log(name, "set finished")
