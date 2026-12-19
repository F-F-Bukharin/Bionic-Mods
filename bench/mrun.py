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


def S(label, setname, model=NEW, build="cuda", np_=3, conc="1,3", extra=None, ub="512", hard="", deep="", reps=3, n_predict=400, ctx=None, min_ram=20, wait=60):
    ex = list(OPT) if extra is None else list(extra)
    if ctx:
        ex[ex.index("-c") + 1] = str(ctx)
    if "-ub" not in ex:
        ex += ["-ub", str(ub)]
    return dict(label=label, set=setname, model=model, build=build, np=np_, conc=conc, extra=ex, hard=hard, deep=deep, reps=reps, n_predict=n_predict,
                min_ram=min_ram, wait=wait)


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
    gu = r.get("gpu_util") or {}
    for lv in sorted(k for k in gu if k.startswith(("conc", "hard"))):
        parts.append(f"GPU {lv} util {gu[lv]['util_avg']}% mem {gu[lv]['mem_avg_mib']}MiB")
    parts.append(f"ram_after_load {r.get('free_ram_gib_after_load')}GiB")
    parts.append(f"proc_dedicated {r.get('gpu_dedicated_mib_max')}MiB")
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
    strict = s["min_ram"] > 20  # a hard start condition (e.g. RAM-loaded mode): wait 60 s only, then skip and report the number
    if not wait_ram(s["min_ram"], s.get("wait", 60) if strict else 600):
        log(s["set"], f"{s['label']} skipped: available RAM {bench3.avail_gib():.1f} GiB < {s['min_ram']} (wait {'1' if strict else '10'} min)")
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
    # set 3: NEW fully RAM-loaded (-lm none), otherwise the set-0 flags; only if available RAM >= 46 GiB
    out["3"] = [S("M-3-new-lmnone", "set3 NEW-RAMload", NEW, conc="1,2,3", ub=512, extra=with_(OPT, **{"-lm": "none"}), min_ram=46)]
    # tournament screens: RAM-loaded (-lm none) set-3 flags are the baseline; 1 start, conc 1 and 3, ~200 tokens out
    RL = with_(OPT, **{"-lm": "none"})
    T = lambda lab, build="cuda", ex=None, **kw: S("M-T-" + lab, "screen " + lab, NEW, build=build, np_=3, conc="1,3", reps=3, n_predict=200, ub=512,
                                                   extra=ex if ex is not None else RL, **kw)
    out["T0"] = [T("base")]
    out["Ta"] = [T("a-256k-q8", ex=with_(RL, **{"-c": "262144"}))]
    out["Tb"] = [T("b-256k-q4", ex=with_(RL, **{"-c": "262144", "-ctk": "q4_0", "-ctv": "q4_0"}))]
    out["Tc"] = [T("c-cuda12-289", build="cuda12-289"), T("c-cuda13-289", build="cuda13-289")]
    out["Td"] = [T("d-moe4096", ex=with_(RL, **{"--moe-cache-mib": "4096"})), T("d-moe8192", ex=with_(RL, **{"--moe-cache-mib": "8192"}))]
    out["Te"] = [T("e-ub2048", ex=with_(RL, **{"-ub": "2048"}))]
    out["Tf"] = [T("f-t8", ex=with_(RL, **{"-t": "8"})), T("f-t12", ex=with_(RL, **{"-t": "12"}))]
    # (g) GPU-light / (h) GPU-heavy. --fit on always refills VRAM with static expert layers, so the curve is measured with --fit off:
    # all layers on GPU (-ngl 99), expert tensors on CPU (-cmoe or -ncmoe N = first N layers on CPU), GPU expert cache c MiB.
    # VRAM(process) ~ 4.4 GiB dense + 0.5 KV/state + ~1.0 compute + c + 0.84 GiB per layer of static experts.
    def FO(cache, ncmoe=None, kv="q8_0"):
        ex = with_(RL, **{"--moe-cache-mib": str(cache), "-ctk": kv, "-ctv": kv})
        return ex + ["--fit", "off", "-ngl", "99"] + (["-cmoe"] if ncmoe is None else ["-ncmoe", str(ncmoe)])
    out["Tg"] = [T("g-base-util")] + [T(f"g-cmoe-c{c}", ex=FO(c)) for c in (0, 2048, 4096, 6144)]
    out["Tg2"] = [S(f"M-B-cmoe-c{c}", f"B cmoe c{c}", NEW, build="cuda12-289", np_=3, conc="1,2,3", reps=3, n_predict=200, ub=512, extra=FO(c), min_ram=20) for c in (0, 2048, 6144)]
    out["Tg3"] = [S(f"M-B-cmoe-c{c}", f"B cmoe c{c}", NEW, build="cuda12-289", np_=3, conc="1,2,3", reps=3, n_predict=200, ub=512, extra=FO(c), min_ram=20) for c in (4096, 7168, 8192)]
    # C: threads in the cmoe config
    out["C"] = [S(f"M-C-t{t}", f"C cmoe t{t}", NEW, build="cuda12-289", np_=3, conc="1,2,3", reps=3, n_predict=200, ub=512, extra=with_(FO(6144), **{"-t": str(t)}), min_ram=20) for t in (4, 8, 12)]
    # D: final, np4, conc 1-4, alternated starts
    def FD(kind, ctx, kv="q4_0", c=6144):
        ex = with_(RL, **{"-c": str(ctx), "-ctk": kv, "-ctv": kv, "--moe-cache-mib": str(c)})
        return ex if kind == "fit" else ex + ["--fit", "off", "-ngl", "99", "-cmoe"]
    def D_(kind, ctx, i):
        return S(f"M-D-{kind}-{ctx//1024}k-s{i}", f"D {kind} {ctx//1024}k", NEW, build="cuda12-289", np_=4, conc="1,2,3,4", reps=3, n_predict=200, ub=512, extra=FD(kind, ctx), min_ram=20)
    out["D1"] = [D_(k, 262144, i) for i in (1, 2, 3) for k in ("fit", "cmoe")]
    out["D2"] = [D_("cmoe", 131072, i) for i in (1, 2, 3)]
    out["E"] = [S(f"M-E-hard-{kv[:2]}", f"E hard {kv}", NEW, build="cuda12-289", np_=3, conc="1", reps=1, n_predict=64, ub=512, hard="100000,200000",
                  extra=FD("cmoe", 262144, kv=kv), min_ram=20) for kv in ("q4_0", "q8_0")]
    out["E8"] = [S("M-E-hard-q8", "E hard q8_0", NEW, build="cuda12-289", np_=3, conc="1", reps=1, n_predict=64, ub=512, hard="100000,200000", extra=FD("cmoe", 262144, kv="q8_0"), min_ram=20)]
    out["N6"] = [S("M-N6-np6", "N6 np6", NEW, build="cuda12-289", np_=6, conc="4,5,6", reps=2, n_predict=200, ub=512, extra=FD("cmoe", 262144), min_ram=20)]
    IQ2 = r"C:\Users\Huntress\.lmstudio\models\onemunanoyo\NemoChonk-Nano-95B-A7B-Preview-UD-Abliterated-GGUF\NemoChonk-Nano-95B-A7B-Preview-Abliterated-UD-IQ2_XXS.gguf"
    Qf = lambda tag, m, i: S(f"M-Q-{tag}-s{i}", f"Q {tag}", m, build="cuda12-289", np_=3, conc="1,2,3", reps=3, n_predict=200, ub=512, extra=FD("cmoe", 262144), min_ram=20)
    out["Q"] = [Qf(t, m, i) for i in (1, 2) for t, m in (("iq3", NEW), ("iq2", IQ2))]
    out["QH"] = [S("M-QH-iq2-hard", "QH iq2 hard", IQ2, build="cuda12-289", np_=3, conc="1", reps=1, n_predict=64, ub=512, hard="100000,200000", extra=FD("cmoe", 262144), min_ram=20)]
    out["Th"] = [T("h-fit-q4-c8192", ex=with_(with_(RL, **{"-ctk": "q4_0", "-ctv": "q4_0"}), **{"--moe-cache-mib": "8192"})),
                 T("h-fit-q4-c9216", ex=with_(with_(RL, **{"-ctk": "q4_0", "-ctv": "q4_0"}), **{"--moe-cache-mib": "9216"})),
                 T("h-cmoe-q4-c8192", ex=FO(8192, kv="q4_0")), T("h-cmoe-q4-c9216", ex=FO(9216, kv="q4_0")),
                 T("h-ncmoe37-c6144", ex=FO(6144, ncmoe=37)), T("h-ncmoe38-c4096", ex=FO(4096, ncmoe=38))]
    out["Tm"] = [T(f"c-mtp{n}-cuda12-289", build="cuda12-289", ex=RL + ["--spec-type", "draft-mtp", "--spec-draft-n-max", str(n)]) for n in (1, 2, 3)]
    # hard-recall smoke + prefill-speed comparison ub 512 vs 2048 (recall at 8k/32k, greedy, chat template)
    out["Tsm"] = [S("M-S-hard-ub512", "smoke hard ub512", NEW, conc="1", reps=1, n_predict=64, hard="8000,32000", extra=RL, ub=512),
                  S("M-S-hard-ub2048", "smoke hard ub2048", NEW, conc="1", reps=1, n_predict=64, hard="32000", extra=RL, ub=2048)]
    # 256k pool, hard recall at ~200k depth, q8 and q4_0 KV (conc 1,3 short-prompt speed too)
    out["H256"] = [S(f"M-H-256k-{kv[:2]}", f"256k {kv}", NEW, conc="1,3", reps=3, n_predict=400, hard="200000",
                     extra=with_(RL, **{"-c": "262144", "-ctk": kv, "-ctv": kv}), ub=512) for kv in ("q8_0", "q4_0")]
    # ---- final round (agent run 2026-12-19) ----
    B = lambda lab, ex, mr=44.8, **kw: S("M-B-" + lab, "B " + lab, NEW, build="cuda12-289", np_=3, conc="1,2,3", reps=3, n_predict=200, ub=512, extra=ex, min_ram=mr, wait=300, **kw)
    out["B1"] = [B("moe2048", with_(RL, **{"--moe-cache-mib": "2048"})), B("moe0", with_(RL, **{"--moe-cache-mib": "0"}))]
    out["D"] = [S("M-D-fit", "diag fit", NEW, np_=3, conc="1", reps=1, n_predict=64, ub=512, extra=RL + ["-lv", "4"])]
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
