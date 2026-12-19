"""bench3: M- benchmark for NemoChonk / Mistral-5-Nano on a private llama-server (127.0.0.1:18181). Reuses bench2 helpers.

usage: python bench3.py LABEL BUILD [--model PATH] [--np N] [--conc 1,2,3] [--reps 3] [--n-predict 400]
                        [--repeat-penalty 1.02] [--presence-penalty 0.05] [--hard 32000,64000] [--deep N]
                        [--ram-floor 6] -- <llama-server args>
BUILD: cuda | cuda12 | cuda13 (2.87.1) | cuda-289 | cuda12-289 | cuda13-289 (2.89.0)

Differences to bench2: Mistral sampling (temp 1, top_k 0, top_p 1, min_p 0.005, repeat 1.02, presence 0.05) sent in every
/completion request; --hard = hard recall (30 secrets, 10 superseded decoys, greedy, chat template via /apply-template, ported from
basalt_recall.run_hard); a watchdog that kills OUR server when free RAM < --ram-floor GiB for 3 samples (record "RAM limit"), or
when a foreign llama-server / basalt appears (record "foreign model"); load timeout 300 s = "hang". Never touches port 8080.
Results: one JSON line appended to results.jsonl, server log in log-LABEL.txt.
"""
import argparse, ctypes, json, os, random, re, statistics, subprocess, sys, threading, time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import bench2 as b2

LMS = b2.LMS
b2.BUILDS["cuda12-289"] = ("llama.cpp-win-x86_64-nvidia-cuda12-avx2-2.89.0", "win-llama-cuda12-vendor-v2")
NEW = LMS + r"\models\Xylolabs\NemoChonk-Nano-95B-A7B-Preview-Uncensored-GGUF\NemoChonk-Nano-95B-A7B-Preview-Uncensored-IQ3_XXS.gguf"
BASE = b2.MODEL


class _MS(ctypes.Structure):
    _fields_ = [("l", ctypes.c_ulong), ("load", ctypes.c_ulong), ("tp", ctypes.c_ulonglong), ("ap", ctypes.c_ulonglong),
                ("tpf", ctypes.c_ulonglong), ("apf", ctypes.c_ulonglong), ("tv", ctypes.c_ulonglong), ("av", ctypes.c_ulonglong),
                ("ave", ctypes.c_ulonglong)]


def avail_gib():
    m = _MS(); m.l = ctypes.sizeof(_MS)
    ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(m))
    return m.ap / 2 ** 30


def foreign_models(own_pid):
    """PIDs of llama-server.exe (not ours) or basalt.exe currently running."""
    out = subprocess.run(["tasklist", "/FO", "CSV", "/NH"], capture_output=True, text=True).stdout.splitlines()
    bad = []
    for l in out:
        f = [x.strip('"') for x in l.split('","')]
        if len(f) > 1 and f[0].lower() in ("llama-server.exe", "basalt.exe") and f[1].strip('"') != str(own_pid):
            bad.append(f[0] + ":" + f[1].strip('"'))
    return bad


class GpuSampler(b2.VramSampler):
    """1 Hz nvidia-smi: GPU utilization % and memory.used per phase (b2.phase() sets .level before conc1 / conc3 / hard...)."""
    def __init__(self):
        super().__init__()
        self.util, self.mem = {}, {}

    def run(self):
        while not self.stop_ev.wait(1.0):
            try:
                o = subprocess.run(["nvidia-smi", "--query-gpu=utilization.gpu,memory.used", "--format=csv,noheader,nounits"],
                                   capture_output=True, text=True, timeout=5).stdout.strip().split(",")
                u, m = int(float(o[0])), int(float(o[1]))
            except Exception:
                continue
            lv = self.level
            self.peak[lv] = max(self.peak.get(lv, 0), m)
            self.util.setdefault(lv, []).append(u)
            self.mem.setdefault(lv, []).append(m)

    def summary(self):
        return {lv: {"util_avg": round(statistics.mean(v), 1), "util_max": max(v), "mem_avg_mib": int(statistics.mean(self.mem[lv])),
                     "mem_peak_mib": max(self.mem[lv]), "n": len(v)} for lv, v in self.util.items()}


class Watchdog(threading.Thread):
    def __init__(self, proc, floor, check_foreign=True):
        super().__init__(daemon=True)
        self.p, self.floor, self.stop_ev, self.flag = proc, floor, threading.Event(), None
        self.min_avail, self.low, self.check_foreign, self.tick = 1e9, 0, check_foreign, 0

    def run(self):
        while not self.stop_ev.wait(2):
            a = avail_gib()
            self.min_avail = min(self.min_avail, a)
            self.low = self.low + 1 if a < self.floor else 0
            self.tick += 1
            if self.low >= 3:
                self.flag = f"RAM limit (avail {a:.1f} GiB < {self.floor})"
            elif self.check_foreign and self.tick % 5 == 0:
                try:
                    bad = foreign_models(self.p.pid)
                except Exception:
                    bad = []
                if bad:
                    self.flag = "foreign model appeared: " + ",".join(bad)
            if self.flag:
                try:
                    self.p.kill()
                except Exception:
                    pass
                return


def hard_recall(url, depth, sampling_greedy, n=30, n_decoy=10, n_predict=1500, dump=None):
    """Ported from basalt_recall.run_hard: 30 secrets spread evenly, 10 with an earlier superseded decoy; ask for all 30 FINAL values.
    Chat template via /apply-template, greedy /completion. Returns recall, decoys taken, prefill and decode timings."""
    sample = b2.long_prompt(0, 60000, 11)
    ntok = len(b2.http(url, "/tokenize", {"content": sample, "add_special": False}, 120)["tokens"])
    cpt = len(sample) / max(ntok, 1)
    bos = b2.http(url, "/tokenize", {"content": "", "add_special": True}, 60).get("tokens", [])
    rnd = random.Random(depth * 7 + 11)
    vals, used = {}, set()
    while len(vals) < n:
        v = str(rnd.randint(100000, 999999))
        if v not in used:
            used.add(v); vals[f"SECRET_{len(vals):02d}"] = v
    decoys = {}
    for k in rnd.sample(sorted(vals), n_decoy):
        v = str(rnd.randint(100000, 999999))
        while v in used:
            v = str(rnd.randint(100000, 999999))
        used.add(v); decoys[k] = v
    target, last_err = depth, None
    for attempt in range(3):
        body = b2.long_prompt(depth, int(target * 0.97 * cpt), 11)
        notes, keys, rnd2 = [], list(vals), random.Random(depth)
        rnd2.shuffle(keys)
        for i, k in enumerate(keys):
            f = 0.03 + 0.94 * (i + 0.5) / n
            notes.append((f, f"# config note: {k} = {vals[k]}\n\n"))
            if k in decoys:
                notes.append((max(0.01, f - rnd2.uniform(0.05, 0.25)), f"# config note (draft, superseded later): {k} = {decoys[k]}\n\n"))
        notes.sort()
        parts, last = [], 0
        for f, line in notes:
            c = max(last, body.rfind("\n\n", 0, int(len(body) * f)) + 2)
            parts += [body[last:c], line]
            last = c
        parts.append(body[last:])
        q = ("".join(parts) + f"\n\nThe code above contains '# config note' lines for SECRET_00 to SECRET_{n-1:02d}. Some keys "
             "have an earlier draft value that was superseded later; give only each key's FINAL value. Reply with exactly "
             f"{n} lines `SECRET_NN = value`, in order, no explanation.")
        try:
            text = b2.http(url, "/apply-template", {"messages": [{"role": "user", "content": q}]}, 900)["prompt"]
            toks = b2.http(url, "/tokenize", {"content": text, "add_special": False, "parse_special": True}, 900)["tokens"]
            if bos and toks[:1] != bos[:1]:
                toks = bos[:1] + toks
            t0 = time.perf_counter()
            r = b2.http(url, "/completion", {"prompt": toks, "n_predict": n_predict, "cache_prompt": False, "seed": 1, "stream": False,
                                             **sampling_greedy})
            secs = time.perf_counter() - t0
            break
        except Exception as e:
            last_err = repr(e)[:160]
            target = int(target * 0.92)
    else:
        return {"error": "failed 3 times: " + str(last_err)}
    out = r.get("content", "")
    t = r["timings"]
    got = dict(re.findall(r"(SECRET_\d\d)\s*[=:]\s*(\d{6})", out))
    ok = sum(got.get(k) == v for k, v in vals.items())
    fooled = sum(got.get(k) == d for k, d in decoys.items())
    if dump:
        open(dump, "w", encoding="utf-8").write(out)
    return {"recall": f"{ok}/{n}", "decoy_taken": f"{fooled}/{n_decoy}", "missing": sum(k not in got for k in vals),
            "prompt_n": t["prompt_n"], "prefill_s": round(t["prompt_ms"] / 1000, 1), "pp_tps": round(t["prompt_per_second"], 1),
            "n_gen": t["predicted_n"], "decode_tps": round(t["predicted_per_second"], 2), "stop": r.get("stop_type"),
            "secs": round(secs, 1), "target_tokens": depth}


def measure(url, res, a, pid, logp):
    sampling = {"temperature": 1.0, "top_k": 0, "top_p": 1.0, "min_p": 0.005, "repeat_penalty": a.repeat_penalty,
                "presence_penalty": a.presence_penalty}
    res["sampling"] = sampling
    prompts, mode = b2.prep_prompts(url)
    res["prompt_mode"] = mode
    b2.complete(url, prompts[3], 3, a.warm_tokens, sampling)  # warm: expert cache / CUDA graphs / pages
    cpu0 = b2.cpu_seconds(pid)
    levels, counts, ntok = {}, {}, 0
    for n in a.conc:
        b2.phase(f"conc{n}")
        tl0 = time.time()
        reps = [b2.run_level(url, prompts, n, r, a.n_predict, sampling) for r in range(a.reps)]
        res.setdefault("t_levels", {})[f"conc{n}"] = [tl0, time.time()]
        slot = [x for rp in reps for x in rp["tps"]]
        levels[f"conc{n}"] = {"reps": reps, "slot_tps_median": round(statistics.median(slot), 2),
                              "slot_tps_mean": round(statistics.mean(slot), 2), "slot_tps_min": min(slot),
                              "comb_median": round(statistics.median(rp["comb"] for rp in reps), 2),
                              "pred_n_mean": round(statistics.mean(x for rp in reps for x in rp["n"]), 1)}
        counts[f"conc{n}"] = n * a.reps
        ntok += sum(x for rp in reps for x in rp["n"])
        res["free_ram_gib_min"] = round(WD.min_avail, 1)
    cpu1 = b2.cpu_seconds(pid)
    res.update(levels)
    res["prompt_tokens"] = [len(t) for t in prompts]
    if cpu0 is not None and cpu1 is not None and ntok:
        res["cpu_s_per_tok"] = round((cpu1 - cpu0) / ntok, 4)
    greedy = {"temperature": 0.0, "top_k": 0, "top_p": 1.0, "min_p": 0.0, "repeat_penalty": 1.0}
    for d in a.hard:
        b2.phase(f"hard{d}")
        res[f"hard{d}"] = hard_recall(url, d, greedy, dump=os.path.join(HERE, f"hard-{a.label}-{d}.txt"))
        res["free_ram_gib_min"] = round(WD.min_avail, 1)
    for d in a.deep:
        b2.phase(f"deep{d}")
        r = res[f"deep{d}"] = b2.deep_test(url, d, 1, a.deep_n_predict, sampling, "none", a.label)
        counts[f"deep{d}"] = len(r["reqs"])
    return counts


def main():
    argv = sys.argv[1:]
    sep = argv.index("--") if "--" in argv else len(argv)
    extra = argv[sep + 1:]
    ap = argparse.ArgumentParser()
    ap.add_argument("label"); ap.add_argument("build", choices=list(b2.BUILDS))
    ap.add_argument("--model", default=NEW)
    ap.add_argument("--np", type=int, default=1)
    ap.add_argument("--conc", default="1")
    ap.add_argument("--reps", type=int, default=3)
    ap.add_argument("--n-predict", type=int, default=400)
    ap.add_argument("--warm-tokens", type=int, default=128)
    ap.add_argument("--repeat-penalty", type=float, default=1.02)
    ap.add_argument("--presence-penalty", type=float, default=0.05)
    ap.add_argument("--hard", default="")
    ap.add_argument("--deep", default="")
    ap.add_argument("--deep-n-predict", type=int, default=256)
    ap.add_argument("--ram-floor", type=float, default=6.0)
    ap.add_argument("--load-timeout", type=int, default=300)
    ap.add_argument("--port", type=int, default=18181)
    a = ap.parse_args(argv[:sep])
    a.extra = extra
    a.conc = [int(x) for x in a.conc.split(",") if x]
    a.hard = [int(x) for x in a.hard.split(",") if x]
    a.deep = [int(x) for x in a.deep.split(",") if x]
    url = f"http://127.0.0.1:{a.port}"
    if a.port == 8080 or b2.port_busy(a.port):
        print(f"port {a.port} is busy or forbidden: not starting", file=sys.stderr)
        sys.exit(3)
    bdir, vdir = b2.BUILDS[a.build]
    exe = os.path.join(LMS, "extensions", "backends", bdir, "llama-server.exe")
    env = dict(os.environ)
    env["PATH"] = os.path.join(LMS, "extensions", "backends", "vendor", vdir) + ";" + os.path.dirname(exe) + ";" + env["PATH"]
    args = [exe, "-m", a.model, "--host", "127.0.0.1", "--port", str(a.port), "--no-webui", "-np", str(a.np)] + extra
    logp = os.path.join(HERE, f"log-{a.label}.txt")
    res = {"label": a.label, "harness": "bench3", "build": a.build, "model": os.path.basename(a.model), "np": a.np, "args": extra,
           "n_predict": a.n_predict, "reps": a.reps, "free_ram_gib_before": round(avail_gib(), 1), "gpu_before": b2.gpu(),
           "foreign": foreign_models(-1), "t_start": time.strftime("%Y-%m-%d %H:%M:%S")}
    if res["foreign"]:
        res["error"] = "foreign model running before start: " + ",".join(res["foreign"])
        open(os.path.join(HERE, "results.jsonl"), "a", encoding="utf-8").write(json.dumps(res) + "\n")
        print(json.dumps(res)); sys.exit(4)
    t0 = time.perf_counter()
    logf = open(logp, "w", encoding="utf-8")
    p = subprocess.Popen(args, env=env, stdout=logf, stderr=subprocess.STDOUT)
    global WD
    WD = Watchdog(p, a.ram_floor); WD.start()
    gm_path = os.path.join(HERE, f"gpushared-{a.label}.txt")
    if os.path.exists(gm_path):
        os.remove(gm_path)
    gm = subprocess.Popen(["powershell", "-NoProfile", "-File", os.path.join(HERE, "gpumem.ps1"), "-ProcId", str(p.pid), "-Out", gm_path, "-Every", "2"],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    counts = {}
    try:
        while True:
            if WD.flag:
                res["error"] = WD.flag; break
            if p.poll() is not None:
                res["error"] = f"server exited rc={p.returncode}"; break
            try:
                if b2.http(url, "/health", timeout=5).get("status") == "ok":
                    break
            except Exception:
                pass
            if time.perf_counter() - t0 > a.load_timeout:
                res["error"] = "HANG: load timeout %ds" % a.load_timeout; break
            time.sleep(2)
        res["load_s"] = round(time.perf_counter() - t0, 1)
        if "error" not in res:
            res["vram_after_load_mib"] = b2.gpu_mem()
            res["free_ram_gib_after_load"] = round(avail_gib(), 1)
            res["t_load_done"] = time.time()
            b2.SAMPLER = GpuSampler(); b2.SAMPLER.start()
            counts = measure(url, res, a, p.pid, logp)
            res["gpu"] = b2.gpu()
            res.update(b2.proc_mem(p.pid))
    except Exception as e:
        res["error"] = (WD.flag + " | " if WD.flag else "") + repr(e)[:300]
        try:
            res.update(b2.proc_mem(p.pid))
        except Exception:
            pass
    finally:
        WD.stop_ev.set()
        res["free_ram_gib_min"] = round(WD.min_avail, 1)
        if WD.flag and "error" not in res:
            res["error"] = WD.flag
        if b2.SAMPLER:
            b2.SAMPLER.stop_ev.set()
            res["vram_peak_mib"] = b2.SAMPLER.peak
            res["gpu_util"] = b2.SAMPLER.summary()
        p.terminate()
        try:
            p.wait(30)
        except Exception:
            p.kill()
        logf.close()
        try:
            rows = [l.strip().split(",") for l in open(gm_path) if l.count(",") == 2]
            sh = [int(r[1]) for r in rows]; de = [int(r[2]) for r in rows]
            if sh:
                res["gpu_shared_mib"] = {"max": max(sh), "median": int(statistics.median(sh)), "last": sh[-1], "samples": len(sh)}
                res["gpu_dedicated_mib_max"] = max(de)
        except Exception as e:
            res["gpu_shared_err"] = repr(e)[:80]
        if gm.poll() is None:
            gm.terminate()
        res["log"] = b2.log_facts(logp)
        try:
            res["draft"] = b2.accept_stats(logp, counts)
        except Exception as e:
            res["draft_err"] = repr(e)[:100]
        res["t_end"] = time.strftime("%Y-%m-%d %H:%M:%S")
        with open(os.path.join(HERE, "results.jsonl"), "a", encoding="utf-8") as f:
            f.write(json.dumps(res) + "\n")
        print(json.dumps({k: v for k, v in res.items() if k not in ("log", "t_levels")}, indent=1)[:5000])
        time.sleep(3)


if __name__ == "__main__":
    main()
