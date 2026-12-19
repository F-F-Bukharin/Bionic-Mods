"""Driver: runs the R- benchmark sets with bench2.py, alternating configs A/B/A/B/A/B, one fresh server per start.
usage: python run_sets.py SET [SET ...] [--dry]
  SET = smoke | 2 | 3a | 3b | 4 | 6 | 7 | 7b | 8 | 1a | 1b | 1c | 5 | 5b | all   (all = 7c, 9, 8, 3b, 6; Mistral sets 1a-1c/5 and set 4 are skipped unless named explicitly)
Failed start -> one retry, then recorded and skipped. Create a file named STOP here to stop after the current start.
Guard: Mistral starts (-lm none, ~53 GB RAM) are paused while a foreign llama-server (not on port 18181, e.g. Bionic's) exists
or free RAM < 55 GiB; after a 10 min wait the start is skipped and recorded as PAUSED. Other starts only log foreign servers."""
import json, os, shutil, statistics, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
RES = os.path.join(HERE, "results.jsonl")
LOG = os.path.join(HERE, "driver.log")
SPARK = "C:/Users/Huntress/.lmstudio/models/SC117/Spark-X2.6-4B-abliterated-FIT-GGUF/Spark-X2.6-4B-abliterated-FIT-QUALITY-3G-Q5_K_M.gguf"
NANB = "C:/Users/Huntress/.lmstudio/models/onemunanoyo/Nanbeige4.3-3B-Abliterated-GGUF/Nanbeige4.3-Abliterated-Q6_K_XL.gguf"
DRAFTER = "C:/Users/Huntress/.lmstudio/drafters/Spark-X2.6-4B-DSpark.gguf"
SLOT_DIR = os.path.join(HERE, "slots4")
MIN_FREE_RAM_GIB = 55.0

M_COMMON = ["-lm", "none", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0", "-b", "2048", "-ctxcp", "32", "-c", "65536"]
S_BASE = ["-ngl", "999", "--fit", "off", "-fa", "on", "-c", "65536", "-t", "6", "-b", "2048", "-ub", "512", "-ctxcp", "32", "--kv-unified"]
S_LONG = ["-ngl", "999", "--fit", "off", "-fa", "on", "-c", "262144", "-t", "6", "-b", "2048", "-ub", "2048", "-ctxcp", "32",
          "-ctk", "q8_0", "-ctv", "q8_0", "--slot-save-path", SLOT_DIR]
SMALL_Q8 = ["-ngl", "999", "--fit", "off", "-fa", "on", "-t", "6", "-b", "2048", "-ub", "512", "-ctxcp", "32", "-ctk", "q8_0", "-ctv", "q8_0",
            "--kv-unified"]


def draft(n):
    return ["-md", DRAFTER, "-ngld", "999", "--spec-type", "draft-dspark", "--spec-draft-sampling", "greedy",
            "--spec-draft-p-min", "0", "-ctkd", "f16", "-ctvd", "f16", "--spec-draft-n-max", str(n)]


def S(label, build, np_, conc, extra, model=None, top_p=None, needle=None, seed=None, reps=3, deep=None, slot_mode=None, bargs=None):
    return dict(label=label, build=build, np=np_, conc=conc, extra=extra, model=model, top_p=top_p, needle=needle, seed=seed,
                reps=reps, deep=deep, slot_mode=slot_mode, bargs=bargs or [])


def alternate(cfgs, n=3):
    """cfgs: list of (set, tag, kwargs). Returns A,B,(C,)A,B,(C,)... starts."""
    return [S(f"R-{pre}-{tag}-s{i}", **kw) for i in range(1, n + 1) for pre, tag, kw in cfgs]


def mistral(extra, np_, conc):
    return dict(build="cuda", np_=np_, conc=conc, extra=M_COMMON + extra)


def is_mistral(s):
    return "-lm" in s["extra"]


def sets():
    out = {}
    lg = lambda ex: dict(build="cuda13", np_=1, conc="1", extra=S_LONG + ex, model=SPARK, top_p=0.95, seed=1)
    # smoke: 16k-token slot save / restore round trip with and without the drafter (validates set 4's method in ~2 min)
    sm = lambda lab, ex, mode: S(lab, deep="16000", slot_mode=mode, reps=1, **lg(ex))
    out["smoke"] = [sm("R-smoke-a", [], "save"), sm("R-smoke-b", draft(3), "none"), sm("R-smoke-c", draft(3), "restore")]
    a = lambda cache: mistral(["--moe-cache-mib", str(cache), "-t", "10", "-ub", "2048", "--kv-unified"], 3, "1,3")
    out["1a"] = alternate([("1a", "m6144", a(6144)), ("1a", "m8192", a(8192))])
    b = lambda t: mistral(["--moe-cache-mib", "6144", "-ub", "2048", "-t", str(t)], 1, "1")
    out["1b"] = alternate([("1b", "t8", b(8)), ("1b", "t10", b(10))])
    c = lambda ub: mistral(["--moe-cache-mib", "6144", "-t", "10", "-ub", str(ub)], 1, "1")
    out["1c"] = alternate([("1c", "ub512", c(512)), ("1c", "ub2048", c(2048))]) + [
        S("R-1c-final", **mistral(["--moe-cache-mib", "6144", "-t", "10", "-ub", "2048", "--kv-unified"], 3, "1,3,4"))]
    sp = lambda ex: dict(build="cuda13", np_=4, conc="1,4", extra=S_BASE + ex, model=SPARK, top_p=0.95)
    out["2"] = alternate([("2", "nodraft", sp([])), ("2", "n3", sp(draft(3))), ("2", "n4", sp(draft(4)))])
    e = lambda build: dict(build=build, np_=1, conc="1", extra=S_BASE, model=SPARK, top_p=0.95)
    out["3a"] = alternate([("3a", "cuda", e("cuda")), ("3a", "cuda13", e("cuda13"))])
    k = lambda ex: dict(build="cuda13", np_=1, conc="1", extra=["-ngl", "999", "--fit", "off", "-fa", "on", "-c", "131072", "-t", "6",
                        "-b", "2048", "-ub", "2048", "-ctxcp", "32", "--kv-unified"] + ex, model=SPARK, top_p=0.95, needle="32000,64000,120000")
    out["3b"] = []
    for i, seed in ((1, 11), (2, 22)):
        out["3b"] += [S(f"R-3b-q8-s{i}", seed=seed, **k(["-ctk", "q8_0", "-ctv", "q8_0"])), S(f"R-3b-f16-s{i}", seed=seed, **k([]))]
    # set 4: A1 prefills+saves, drafter configs prefill normally on their first start and restore on their second (verified vs the first)
    mk = lambda tag, i, ex, mode: S(f"R-4-{tag}-s{i}", slot_mode=mode, deep="64000,120000,250000", **lg(ex))
    out["4"] = [mk("nodraft", 1, [], "save"), mk("n3", 1, draft(3), "none"), mk("n4", 1, draft(4), "none"),
                mk("nodraft", 2, [], "restore"), mk("n3", 2, draft(3), "restore"), mk("n4", 2, draft(4), "restore")]
    # set 5: Mistral at 256k context, one start (5b = second start, only if time allows)
    m5 = lambda: dict(build="cuda", np_=3, conc="1,3", extra=["-lm", "none", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0", "-b", "2048", "-ub", "2048",
                      "-ctxcp", "32", "-t", "10", "--moe-cache-mib", "6144", "--kv-unified", "-c", "262144"],
                      deep="64000,120000,250000", needle="120000,250000", seed=1)
    out["5"] = [S("R-5-m256k-s1", **m5())]
    out["5b"] = [S("R-5-m256k-s2", **m5())]
    # set 6: concurrency of the two small models, conc 1..4 (and Nanbeige np 8 with conc 6,8), 3 repeats per level
    out["6"] = [
        S("R-6-spark4-s1", "cuda13", 4, "1,2,3,4", ["-ngl", "999", "--fit", "off", "-fa", "on", "-c", "262144", "-t", "6", "-b", "2048", "-ub", "512",
                                                    "-ctxcp", "32", "-ctk", "q8_0", "-ctv", "q8_0", "--kv-unified"], model=SPARK, top_p=0.95),
        S("R-6-nanb4-s1", "cuda", 4, "1,2,3,4", SMALL_Q8 + ["-c", "92160"], model=NANB, top_p=0.95),
        S("R-6-nanb8-s1", "cuda", 8, "6,8", SMALL_Q8 + ["-c", "92160"], model=NANB, top_p=0.95),
    ]
    # set 7: 1-16 concurrent SMALL tasks (a few hundred tokens in, up to ~512 out), 256k pool, each slot capped at 64k
    s7 = ["-ngl", "999", "--fit", "off", "-fa", "on", "-t", "6", "-b", "2048", "-ub", "512", "-ctxcp", "32", "-ctk", "q8_0", "-ctv", "q8_0",
          "-np", "16", "--kv-unified", "-c", "262144", "--kv-unified-per-slot", "65536"]
    s7 = [x for i, x in enumerate(s7) if not (x == "-np" or (i and s7[i - 1] == "-np"))]  # -np is passed by bench2 itself
    b7 = ["--n-predict", "512", "--pad-chars", "900"]
    mk7 = lambda tag, i, ex: S(f"R-7-{tag}-s{i}", "cuda13", 16, "1,2,4,6,8,12,16", s7 + ex, model=SPARK, top_p=0.95, bargs=b7)
    out["7"] = [mk7("nodraft", 1, []), mk7("n3", 1, draft(3))]
    out["7b"] = [mk7("nodraft", 2, []), mk7("n3", 2, draft(3))]
    # set 7c: same small prompts at the real 16-slot size: 512k pool, no drafter (7cfb = np 12 fallback)
    s7c = [("524288" if x == "262144" else x) for x in s7]
    out["7c"] = [S("R-7c-nodraft-s1", "cuda13", 16, "1,4,8,12,16", s7c, model=SPARK, top_p=0.95, bargs=b7)]
    out["7c2"] = [S("R-7c-nodraft-s2", "cuda13", 16, "1,4,8,12,16", s7c, model=SPARK, top_p=0.95, bargs=b7)]
    out["7cfb"] = [S("R-7c-np12-s1", "cuda13", 12, "1,4,8,12", s7c, model=SPARK, top_p=0.95, bargs=b7)]
    # set 9: GPT4chan 8B vs 24B (speed + samples written to a markdown file for the user; outputs are not reported)
    G8 = "C:/Users/Huntress/.lmstudio/models/mradermacher/GPT4chan-8B-GGUF/GPT4chan-8B.Q4_K_M.gguf"
    G24 = "C:/Users/Huntress/.lmstudio/models/mradermacher/GPT4chan-24B-i1-GGUF/GPT4chan-24B.i1-IQ4_XS.gguf"
    meme = ["--meme-out", "C:/Users/Huntress/.lmstudio/archive/gpt4chan-meme-test-2026-12-18.md"]
    g = ["-fa", "on", "-c", "16384", "-t", "6", "-b", "2048", "-ub", "512", "-ctk", "q8_0", "-ctv", "q8_0"]
    out["9"] = [S("R-9-gpt8b-s1", "cuda13", 1, "", ["-ngl", "999", "--fit", "off"] + g, model=G8, bargs=meme),
                S("R-9-gpt24b-s1", "cuda13", 1, "", ["-ngl", "999", "--fit", "off"] + g, model=G24, bargs=meme)]
    meme2 = meme + ["--meme-round", "2"]
    out["9b"] = [S("R-9b-gpt8b-s1", "cuda13", 1, "", ["-ngl", "999", "--fit", "off"] + g, model=G8, bargs=meme2),
                 S("R-9b-gpt24b-s1", "cuda13", 1, "", ["-ngl", "999", "--fit", "off"] + g, model=G24, bargs=meme2)]
    out["9bfb"] = [S("R-9b-gpt24bfit-s1", "cuda13", 1, "", ["--fit", "on"] + g, model=G24, bargs=meme2)]
    # set 11: Mistral 5 Nano Q3_K (tuned) vs official MXFP4, both file-backed (no -lm none), 512-token warm-up, 8k prefill
    MQ3 = "C:/Users/Huntress/.lmstudio/models/detectivevoke/Mistral-5-Nano-Concise-GGUF/Mistral-5-Nano-Concise-v2-Q3_K-00001-of-00002.gguf"
    MXF = "C:/Users/Huntress/.lmstudio/models/lmstudio-community/NemoChonk-Nano-95B-A7B-Preview-GGUF/NemoChonk-Nano-95B-A7B-Preview-MXFP4_MOE-00001-of-00002.gguf"
    m11 = ["-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0", "-t", "10", "-b", "2048", "-ub", "2048", "-ctxcp", "32", "--moe-cache-mib", "6144",
           "--kv-unified", "-c", "65536"]
    b11 = ["--warm-tokens", "512", "--n-predict", "256", "--pad-chars", "900"]
    out["11"] = [S(f"R-11-{tag}-s1", "cuda", 3, "1,3", m11, model=m, bargs=b11, reps=2) for tag, m in (("q3k", MQ3), ("mxfp4", MXF))]
    out["9fb"] = [S("R-9-gpt24bfit-s1", "cuda13", 1, "", ["--fit", "on"] + g, model=G24, bargs=meme)]
    # set 7d: quick pool check at 384k with 12 slots, short prompts (decides 384k vs 512k); shared GPU memory recorded per phase
    s7d = [("393216" if x == "262144" else x) for x in s7]
    out["7d"] = [S("R-7d-np12c384k-s1", "cuda13", 12, "1,12", s7d, model=SPARK, top_p=0.95, reps=2,
                   bargs=["--n-predict", "256", "--pad-chars", "900"])]
    # set 7e: same quick check at np 12 with the 256k and 512k pools (3-point pool-size comparison with 7d)
    b7e = ["--n-predict", "256", "--pad-chars", "900"]
    out["7e"] = [S("R-7e-np12c256k-s1", "cuda13", 12, "1,12", s7, model=SPARK, top_p=0.95, reps=2, bargs=b7e),
                 S("R-7e-np12c512k-s1", "cuda13", 12, "1,12", s7c, model=SPARK, top_p=0.95, reps=2, bargs=b7e)]
    # set 14: LM Studio llama.cpp 2.87.1 vs 2.89.0 (A/B alternated, 2 starts each, short prompts)
    QW = "C:/Users/Huntress/.lmstudio/models/SC117/Qwen4-35B-A3B-abliterated-GSQ-RCO-GGUF/Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-00001-of-00002.gguf"
    bsh = ["--n-predict", "256", "--pad-chars", "900"]
    s14a = [("393216" if x == "262144" else x) for x in s7]
    q14 = ["-fa", "on", "-c", "131072", "--kv-unified", "-ctk", "q8_0", "-ctv", "q8_0", "-t", "10", "-b", "2048", "-ub", "512", "-ctxcp", "32"]
    out["14a"] = alternate([("14a", "v2871", dict(build="cuda13", np_=12, conc="1,12", extra=s14a, model=SPARK, top_p=0.95, reps=2, bargs=bsh)),
                            ("14a", "v2890", dict(build="cuda13-289", np_=12, conc="1,12", extra=s14a, model=SPARK, top_p=0.95, reps=2, bargs=bsh))], n=2)
    out["14a3"] = alternate([("14a", "v2871", dict(build="cuda13", np_=12, conc="1,12", extra=s14a, model=SPARK, top_p=0.95, reps=2, bargs=bsh)),
                             ("14a", "v2890", dict(build="cuda13-289", np_=12, conc="1,12", extra=s14a, model=SPARK, top_p=0.95, reps=2, bargs=bsh))], n=3)[4:]
    out["14b"] = alternate([("14b", "v2871", dict(build="cuda", np_=3, conc="1,3", extra=m11, model=MQ3, reps=2, bargs=b11)),
                            ("14b", "v2890", dict(build="cuda-289", np_=3, conc="1,3", extra=m11, model=MQ3, reps=2, bargs=b11))], n=2)
    out["14c"] = alternate([("14c", "v2871", dict(build="cuda", np_=4, conc="1,4", extra=q14, model=QW, reps=2, bargs=bsh)),
                            ("14c", "v2890", dict(build="cuda-289", np_=4, conc="1,4", extra=q14, model=QW, reps=2, bargs=bsh))], n=2)
    # set 8: one ~500k-token document split into 16 ~31k-token snippets read by 16 agents at once (shared 512k pool, 64k cap per slot)
    s8 = lambda ub: ["-ngl", "999", "--fit", "off", "-fa", "on", "-t", "6", "-b", "2048", "-ub", str(ub), "-ctxcp", "32", "-ctk", "q8_0", "-ctv", "q8_0",
                     "--kv-unified", "-c", "524288", "--kv-unified-per-slot", "65536"]
    b8 = ["--shared", "16", "--shared-total", "500000", "--shared-n-predict", "256", "--shared-reps", "2"]
    out["8"] = [S("R-8-shared16-s1", "cuda13", 16, "1", s8(2048), model=SPARK, top_p=0.95, reps=2, bargs=b8)]
    s8b = [("8192" if (i and s8(2048)[i - 1] == "-b") else ("4096" if (i and s8(2048)[i - 1] == "-ub") else x)) for i, x in enumerate(s8(2048))]
    out["8b"] = [S("R-8-shared16ub4096-s1", "cuda13", 16, "1", s8b, model=SPARK, top_p=0.95, reps=2, bargs=b8)]
    s8c = [("393216" if x == "524288" else x) for x in s8(512)]
    b8c = ["--shared", "16", "--shared-total", "370000", "--shared-n-predict", "256", "--shared-reps", "2"]
    out["8c"] = [S("R-8-shared16c384k-s1", "cuda13", 16, "1", s8c, model=SPARK, top_p=0.95, reps=2, bargs=b8c)]
    out["8fb"] = [S("R-8-shared16ub512-s1", "cuda13", 16, "1", s8(512), model=SPARK, top_p=0.95, reps=2, bargs=b8)]
    return out


def say(msg):
    line = f"{time.strftime('%H:%M:%S')} {msg}"
    print(line, flush=True)
    with open(LOG, "a", encoding="utf-8") as f:
        f.write(line + "\n")


def ps(cmd):
    return subprocess.run(["powershell", "-NoProfile", "-Command", cmd], capture_output=True, text=True).stdout


def foreign_servers():
    out = ps("Get-CimInstance Win32_Process -Filter \"Name='llama-server.exe'\" | ForEach-Object { '{0}|{1}' -f $_.ProcessId,$_.CommandLine }")
    return [l.split("|")[0] for l in out.splitlines() if "|" in l and "--port 18181" not in l]


def free_ram_gib():
    o = ps("(Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory").split()
    return round(int(o[0]) / 2 ** 20, 1) if o else 0.0


def guard(s):
    """Reasons not to start this run now (empty list = go). Only Mistral (-lm none) starts are guarded."""
    why = []
    if is_mistral(s):
        fs = foreign_servers()
        if fs:
            why.append(f"foreign llama-server pid {','.join(fs)}")
        fr = free_ram_gib()
        if fr < MIN_FREE_RAM_GIB:
            why.append(f"free RAM {fr} GiB < {MIN_FREE_RAM_GIB}")
    return why


def last_result(label):
    got = None
    if os.path.exists(RES):
        for line in open(RES, encoding="utf-8"):
            try:
                r = json.loads(line)
            except ValueError:
                continue
            if r.get("label") == label:
                got = r
    return got


def cmd_for(s):
    c = [sys.executable, os.path.join(HERE, "bench2.py"), s["label"], s["build"], "--np", str(s["np"]), "--conc", s["conc"],
         "--reps", str(s["reps"])]
    if s["model"]:
        c += ["--model", s["model"]]
    if s["top_p"] is not None:
        c += ["--top-p", str(s["top_p"])]
    if s["needle"]:
        c += ["--needle", s["needle"], "--needle-seed", str(s["seed"])]
    if s["deep"]:
        c += ["--deep", s["deep"], "--needle-seed", str(s["seed"])]
    if s["slot_mode"]:
        c += ["--slot-mode", s["slot_mode"], "--slot-name", "r4"]
    return c + s["bargs"] + ["--"] + s["extra"]


def summary(r):
    if r is None:
        return "no result line"
    bits = [f"{k}={v['slot_tps_median']}/{v['comb_median']}" for k, v in r.items() if k.startswith("conc") and isinstance(v, dict)]
    d = r.get("draft", {}).get("all_measured")
    if d:
        bits.append(f"accept={d['accept_mean']}")
    for k, v in r.items():
        if k.startswith("needle"):
            bits.append(f"{k}={v['recall']}")
        if k == "shared":
            bits.append(f"shared: wall={[x['wall_s'] for x in v['reps']]}s agg_prefill={[x['agg_prefill_tps'] for x in v['reps']]} tok/s "
                        f"decode_comb={[x['decode_comb_wall'] for x in v['reps']]} tokens={v['total_prompt_tokens']}")
        if k.startswith("deep") and isinstance(v, dict):
            bits.append(f"{k}:n={v['prompt_total']} {v['mode']} tps={[q['tps'] for q in v['reqs']]} gen={[q['n'] for q in v['reqs']]} pp_n={[q['pp_n'] for q in v['reqs']]}")
    return f"load={r.get('load_s')}s " + " ".join(bits) + (f" ERROR={r['error']}" if r.get("error") else "") + \
        f" vram={r.get('gpu', {}).get('mem_mib')} priv={r.get('priv_gib')} peak_priv={r.get('peak_priv_gib')}"


def basalt_busy():
    """True while the user's basalt-autorun.ps1 has a config active (current-config.txt not empty/done) or basalt.exe runs: the GPU is Basalt's."""
    cfgf = r"C:\Users\Huntress\.lmstudio\basalt\current-config.txt"
    try:
        if os.path.exists(cfgf) and open(cfgf).read().strip() not in ("", "done"):
            return True
    except OSError:
        pass
    return bool(ps("Get-Process -Name basalt -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Id").strip())


PAUSED = []  # starts skipped by the guard
BLOCKED = {"mistral": False}  # after one guard timeout later Mistral starts are only checked once (no 10 min wait each)


def run_start(s):
    prev = last_result(s["label"])
    if prev and not prev.get("error"):
        say(f"skip {s['label']} (already done)")
        return
    told = False
    while basalt_busy():  # Basalt has priority on the GPU: wait for it
        if not told:
            say(f"{s['label']}: waiting, Basalt is using the GPU")
            told = True
        time.sleep(20)
    why = guard(s)
    waited = 0
    limit = 0 if (BLOCKED["mistral"] and is_mistral(s)) else 600
    while why and waited < limit:
        if waited == 0:
            say(f"{s['label']}: guard says wait: {'; '.join(why)}")
        time.sleep(60)
        waited += 60
        why = guard(s)
    if is_mistral(s):
        BLOCKED["mistral"] = bool(why)
    if why:
        say(f"{s['label']}: PAUSED, not started ({'; '.join(why)})")
        PAUSED.append(f"{s['label']}: {'; '.join(why)}")
        return
    for attempt in (1, 2):
        for _ in range(40):  # port busy -> something else is running; wait
            p = subprocess.run(cmd_for(s), capture_output=True, text=True)
            if p.returncode == 3:
                say(f"{s['label']}: port busy, waiting 60 s")
                time.sleep(60)
                continue
            break
        r = last_result(s["label"])
        say(f"{s['label']} try{attempt} rc={p.returncode} :: {summary(r)}")
        if p.returncode != 0 and (r is None or r.get("error")):
            say("   stderr tail: " + p.stderr[-300:].replace("\n", " | "))
        if r is not None and not r.get("error"):
            return
        if os.path.exists(os.path.join(HERE, "STOP")):
            return
        time.sleep(10)
    say(f"{s['label']}: FAILED twice, moving on")


def verify_restore(tag):
    """Compare the restore start (s2) with the normal-prefill start (s1) of one set-4 config. Returns a list of problems."""
    r1, r2 = last_result(f"R-4-{tag}-s1"), last_result(f"R-4-{tag}-s2")
    if not r1 or not r2 or r1.get("error") or r2.get("error"):
        return ["start missing/failed"]
    problems = []
    for d in (64000, 120000, 250000):
        k = f"deep{d}"
        a, b = r1.get(k), r2.get(k)
        if not a or not b:
            problems.append(f"{k} missing")
            continue
        if b.get("restore_failed") or b.get("cache_miss"):
            continue  # normal prefill happened in s2 (or the cache did not hold): numbers are normal-prefill numbers
        if b["tps_median"] < 0.85 * a["tps_median"]:
            problems.append(f"{k} decode {b['tps_median']} vs {a['tps_median']} tok/s")
        aa, ab = r1.get("draft", {}).get(k), r2.get("draft", {}).get(k)
        if aa and ab and ab["accept_mean"] < 0.8 * aa["accept_mean"]:
            problems.append(f"{k} acceptance {ab['accept_mean']} vs {aa['accept_mean']}")
    return problems


def clean_slots():
    files = os.listdir(SLOT_DIR) if os.path.isdir(SLOT_DIR) else []
    size = sum(os.path.getsize(os.path.join(SLOT_DIR, x)) for x in files)
    if os.path.abspath(SLOT_DIR) == os.path.join(os.path.abspath(HERE), "slots4"):
        shutil.rmtree(SLOT_DIR, ignore_errors=True)
    say(f"deleted slot dir ({len(files)} files, {size / 2**30:.1f} GiB)")


def run_slot_set(specs, verify):
    os.makedirs(SLOT_DIR, exist_ok=True)
    try:
        for s in specs:
            if os.path.exists(os.path.join(HERE, "STOP")):
                return
            run_start(s)
            if verify and s["slot_mode"] == "restore":
                tag = s["label"].split("-")[2]
                bad = verify_restore(tag)
                say(f"verify restore {s['label']}: " + ("OK" if not bad else "BROKEN -> " + "; ".join(bad)))
                if bad:
                    with open(os.path.join(HERE, "exclude.txt"), "a") as f:
                        f.write(s["label"] + "\n")
                    run_start(dict(s, label=f"R-4-{tag}-s3", slot_mode="none"))
    finally:
        clean_slots()


def run_set7c():
    """512k pool with 16 slots, no drafter. If it fails or is clearly slower than set 7's 256k numbers, also run -np 12."""
    allsets = sets()
    run_start(allsets["7c"][0])
    r = last_result("R-7c-nodraft-s1") or {"error": "no result"}
    base = last_result("R-7-nodraft-s1") or {}
    slow = [lvl for lvl in ("conc1", "conc4", "conc8", "conc12", "conc16") if lvl in r and lvl in base
            and r[lvl]["comb_median"] < 0.85 * base[lvl]["comb_median"]]
    if r.get("error") or slow:
        say(f"R-7c-nodraft-s1: {'failed: ' + r['error'][:80] if r.get('error') else 'clearly slower at ' + ','.join(slow)} -> also running -np 12")
        run_start(allsets["7cfb"][0])


def run_set9(key="9", tag="R-9"):
    """GPT4chan 8B then 24B (fit off, -ngl 999); if the 24B fails, once more with --fit on."""
    allsets = sets()
    for s in allsets[key]:
        run_start(s)
    r = last_result(f"{tag}-gpt24b-s1") or {"error": "no result"}
    if r.get("error"):
        say(f"{tag}-gpt24b-s1 failed ({r['error'][:80]}) -> retrying with --fit on")
        run_start(allsets[key + "fb"][0])


def g24(label, ctx=32768, place="off", kv="q8", ub=512, build="cuda13", extra=None):
    """One GPT4chan-24B start (short): raw greentext openers, temp 0.9 / top_p 0.95, 256 tokens, 2 reps, np 1."""
    G24 = "C:/Users/Huntress/.lmstudio/models/mradermacher/GPT4chan-24B-i1-GGUF/GPT4chan-24B.i1-IQ4_XS.gguf"
    pl = ["-ngl", "999", "--fit", "off"] if place == "off" else ["--fit", "on"]
    kvargs = ["-ctk", "q8_0", "-ctv", "q8_0"] if kv == "q8" else []
    args = pl + ["-fa", "on", "-t", "6", "-b", "2048", "-ub", str(ub), "-c", str(ctx)] + kvargs + (extra or [])
    return S(label, build, 1, "1", args, model=G24, bargs=["--raw-meme", "--n-predict", "256"], reps=2)


def decode_of(label):
    r = last_result(label)
    return None if (not r or r.get("error") or "conc1" not in r) else r["conc1"]["slot_tps_median"]


def field_of(label, fn):
    r = last_result(label)
    try:
        return fn(r)
    except Exception:
        return None


def run_pair(part, tagA, kwA, tagB, kwB):
    """One start each (A then B)."""
    starts = {tagA: [], tagB: []}
    for tag, kw in ((tagA, kwA), (tagB, kwB)):
        lab = f"R-{part}-{tag}-s1"
        run_start(g24(lab, **kw))
        starts[tag].append(lab)
    med = {t: decode_of(labs[0]) for t, labs in starts.items()}
    say(f"pair {part}: " + ", ".join(f"{t}={('%.1f' % m) if m else 'FAILED'}" for t, m in med.items()))
    return med, starts


def run_set10():
    """Short tuning of GPT4chan 24B, one change at a time, one start per config, np 1: a placement, b context, c KV type, d build,
    g does 64k load + speed (plain and YaRN x2). No long prompts."""
    best = dict(ctx=32768, place="off", kv="q8", ub=512, build="cuda13")
    notes = []
    med, st = run_pair("10a", "fitoff", dict(best, place="off"), "fiton", dict(best, place="on"))
    best["place"] = "off" if (med["fitoff"] or 0) >= (med["fiton"] or 0) else "on"
    notes.append(f"a placement: fit off {med['fitoff']} vs fit on {med['fiton']} -> {best['place']}")
    med, st = run_pair("10b", "c16k", dict(best, ctx=16384), "c32k", dict(best, ctx=32768))
    best["ctx"] = 32768 if (med["c32k"] and (not med["c16k"] or med["c32k"] >= 0.9 * med["c16k"])) else 16384
    notes.append(f"b context: 16k {med['c16k']} vs 32k {med['c32k']} -> {best['ctx']}")
    ctxc = best["ctx"]
    med, st = run_pair("10c", "q8", dict(best, kv="q8", ctx=ctxc), "f16", dict(best, kv="f16", ctx=ctxc))
    f16_vram = field_of(st["f16"][0], lambda r: r["gpu"]["mem_mib"])
    best["kv"] = "f16" if (med["f16"] and med["q8"] and med["f16"] >= 1.03 * med["q8"] and (f16_vram or 99999) < 15500) else "q8"
    notes.append(f"c KV: q8 {med['q8']} vs f16 {med['f16']} (f16 VRAM {f16_vram}) -> {best['kv']}")
    med, st = run_pair("10d", "cuda13", dict(best, build="cuda13"), "cuda", dict(best, build="cuda"))
    best["build"] = "cuda" if (med["cuda"] and med["cuda13"] and med["cuda"] >= 1.03 * med["cuda13"]) else "cuda13"
    notes.append(f"d build: cuda13 {med['cuda13']} vs cuda {med['cuda']} -> {best['build']}")
    place64 = best["place"]
    for tag, extra in (("plain64k", []), ("yarn64k", ["--rope-scaling", "yarn", "--rope-scale", "2", "--yarn-orig-ctx", "32768"])):
        lab = f"R-10g-{tag}-s1"
        run_start(g24(lab, extra=extra, **dict(best, ctx=65536)))
        r = last_result(lab)
        if (not r or r.get("error")) and best["place"] == "off":
            say(f"{lab} failed with --fit off; retrying with --fit on")
            run_start(g24(f"R-10g-{tag}fit-s1", extra=extra, **dict(best, ctx=65536, place="on")))
            place64 = "on"
    notes.append(f"g: 64k runs used place={place64}")
    kvtxt = "-ctk q8_0 -ctv q8_0" if best["kv"] == "q8" else "(KV f16)"
    place_txt = "-ngl 999 --fit off" if best["place"] == "off" else "--fit on"
    reco = f"recommended: build {best['build']} {place_txt} -fa on -t 6 -b 2048 -ub {best['ub']} -c {best['ctx']} {kvtxt} -np 1"
    for n in notes + [reco]:
        say("SET10 " + n)
    open(os.path.join(HERE, "set10_reco.txt"), "w").write("\n".join(notes + [reco]) + "\n")


def run_set8():
    """Shared 512k read by 16 agents at -ub 2048; if that start fails (VRAM), retry once with -ub 512 and say so."""
    allsets = sets()
    run_start(allsets["8"][0])
    r = last_result("R-8-shared16-s1") or {"error": "no result"}
    if r.get("error"):
        say(f"R-8-shared16-s1 failed ({r['error'][:80]}) -> retrying with -ub 512")
        run_start(allsets["8fb"][0])


def main():
    want = [a for a in sys.argv[1:] if not a.startswith("--")]
    allsets = sets()
    if "all" in want:
        want = ["7d", "11", "9b", "10"]  # short tests only (user order: no sets 4, 5, 8)  # Mistral sets (1a-1c, 5) paused and set 4 dropped on the coordinator's order
    for name in want:
        if name in ("7c", "8", "9", "9b", "10") and "--dry" not in sys.argv:
            {"7c": run_set7c, "8": run_set8, "9": run_set9, "9b": lambda: run_set9("9b", "R-9b"), "10": run_set10}[name]()
            continue
        if name in ("4", "smoke") and "--dry" not in sys.argv:
            run_slot_set(allsets[name], verify=(name == "4"))
            continue
        for s in allsets[name]:
            if "--dry" in sys.argv:
                print(" ".join(cmd_for(s)))
                continue
            if os.path.exists(os.path.join(HERE, "STOP")):
                say("STOP file found, exiting")
                return
            run_start(s)
    say(f"done: {' '.join(want)}" + (f" | PAUSED: {PAUSED}" if PAUSED else ""))


if __name__ == "__main__":
    main()
