"""bench2: realistic-prompt llama-server bench (stdlib only). Copy of bench.py with a new measurement path.

usage: python bench2.py LABEL BUILD [--model PATH] [--np N] [--conc 1,3] [--reps 3] [--top-p 1.0]
                         [--n-predict 1024] [--needle N,..] [--needle-seed S] [--depth N,..] [--port P]
                         [--legacy] -- <llama-server args>
BUILD: cuda | cuda12 | cuda13 (LM Studio 2.87.1 backends).

New vs bench.py:
  * 5 fixed coding/agent prompts, rendered with the server's chat template (/apply-template), sent as token
    arrays through /completion with ignore_eos=false, n_predict=1024, temp 1.0, min_p 0.005, fixed per-prompt seed.
  * per request: predicted_n and predicted_per_second (decode only, from `timings`).
  * every concurrency level is repeated --reps times; per-slot tok/s and
    combined = sum(predicted_n) / (max end - min start).
  * "draft acceptance = X" lines are parsed from the server log and mapped to the concurrency level.
  * --legacy runs the old bench.py measurement unchanged (hash-map text, ignore_eos).
Refuses to start while something already listens on --port (so it can't disturb another test).
Appends one JSON line to results.jsonl; server log in log-LABEL.txt.
"""
import argparse, json, os, re, socket, statistics, subprocess, sys, threading, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
LMS = r"C:\Users\Huntress\.lmstudio"
MODEL = LMS + r"\models\detectivevoke\Mistral-5-Nano-Concise-GGUF\Mistral-5-Nano-Concise-v2-Q3_K-00001-of-00002.gguf"
BUILDS = {
    "cuda": ("llama.cpp-win-x86_64-nvidia-cuda-avx2-2.87.1", "win-llama-cuda-vendor-v2"),
    "cuda12": ("llama.cpp-win-x86_64-nvidia-cuda12-avx2-2.87.1", "win-llama-cuda12-vendor-v2"),
    "cuda13": ("llama.cpp-win-x86_64-nvidia-cuda13-avx2-2.87.1", "win-llama-cuda13-vendor-v1"),
    # LM Studio 2.89.0 engines (same vendor DLL packages per their backend-manifest.json)
    "cuda-289": ("llama.cpp-win-x86_64-nvidia-cuda-avx2-2.89.0", "win-llama-cuda-vendor-v2"),
    "cuda13-289": ("llama.cpp-win-x86_64-nvidia-cuda13-avx2-2.89.0", "win-llama-cuda13-vendor-v1"),
}

PROMPTS = [
    "Write a Python function merge_intervals(intervals) that merges overlapping [start, end] intervals and returns "
    "them sorted by start. Include type hints, a docstring, and three pytest tests covering touching, nested and "
    "empty inputs.",
    "Explain this stack trace and tell me how to fix it:\n\nTraceback (most recent call last):\n"
    "  File \"app/worker.py\", line 88, in run\n    result = self.handler(job.payload)\n"
    "  File \"app/handlers.py\", line 41, in handle_invoice\n"
    "    total = sum(item[\"price\"] * item[\"qty\"] for item in payload[\"items\"])\nKeyError: 'qty'\n\n"
    "The payload comes from a JSON webhook and some items sometimes omit qty.",
    "Refactor this snippet to be cleaner and faster, then explain each change:\n\n```python\n"
    "def find_dups(items):\n    dups = []\n    for i in range(len(items)):\n        for j in range(len(items)):\n"
    "            if i != j and items[i] == items[j] and items[i] not in dups:\n"
    "                dups.append(items[i])\n    return dups\n```",
    "You are a coding agent working in a repository. The user reports: 'The CI test test_cache_eviction fails "
    "intermittently with an assertion about the entry count.' Describe, step by step, which files and commands you "
    "would inspect first and which hypotheses you would test, and write out the shell commands for the first three "
    "steps.",
    "Write a Rust function that reads a CSV file with rows timestamp,user_id,amount using only the standard "
    "library, and returns the top 3 users by total amount. Skip malformed lines and report how many were skipped.",
]


def http(url, path, body=None, timeout=3600):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(url + path, data=data, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read())


# ---------------------------------------------------------------- prompts

def prep_prompts(url, pad_chars=0):
    """Render the 5 prompts with the server's chat template and tokenize them. Falls back to raw text on error."""
    bos = http(url, "/tokenize", {"content": "", "add_special": True}, 60).get("tokens", [])
    out, mode = [], "template"
    for k, p in enumerate(PROMPTS):
        if pad_chars:  # "a few hundred tokens in": prepend a repository excerpt to every prompt
            p = "Context from the repository:\n```python\n" + long_prompt(100 + k, pad_chars, 1)[:pad_chars] + "```\n\n" + p
        try:
            text = http(url, "/apply-template", {"messages": [{"role": "user", "content": p}]}, 60)["prompt"]
            toks = http(url, "/tokenize", {"content": text, "add_special": False, "parse_special": True}, 60)["tokens"]
            if bos and toks[:1] != bos[:1]:
                toks = bos[:1] + toks
        except Exception as e:  # no /apply-template or no chat template: plain text prompt
            mode = "raw:" + repr(e)[:80]
            toks = http(url, "/tokenize", {"content": p, "add_special": True}, 60)["tokens"]
        out.append(toks)
    return out, mode


def complete(url, toks, idx, n_predict, sampling):
    body = {"prompt": toks, "n_predict": n_predict, "ignore_eos": False, "cache_prompt": False,
            "seed": 1000 + idx, "stream": False, **sampling}
    t0 = time.perf_counter()
    r = http(url, "/completion", body)
    t1 = time.perf_counter()
    t = r["timings"]
    return {"p": idx, "n": t["predicted_n"], "tps": t["predicted_per_second"], "pp_n": t["prompt_n"],
            "pp_tps": t["prompt_per_second"], "stop": r.get("stop_type"), "t0": t0, "t1": t1,
            "dn": t.get("draft_n"), "dna": t.get("draft_n_accepted")}


def run_level(url, prompts, n, rep, n_predict, sampling):
    out, errs = [None] * n, []
    bar = threading.Barrier(n)

    def go(k):
        try:
            bar.wait(60)
            out[k] = complete(url, prompts[(rep * n + k) % len(prompts)], (rep * n + k) % len(prompts), n_predict, sampling)
        except Exception as e:
            errs.append(repr(e)[:200])

    ths = [threading.Thread(target=go, args=(k,)) for k in range(n)]
    [t.start() for t in ths]
    [t.join() for t in ths]
    if errs:
        raise RuntimeError("request failed: " + errs[0])
    wall = max(o["t1"] for o in out) - min(o["t0"] for o in out)
    return {"p": [o["p"] for o in out], "n": [o["n"] for o in out], "tps": [round(o["tps"], 2) for o in out],
            "comb": round(sum(o["n"] for o in out) / wall, 2), "wall": round(wall, 2), "stop": [o["stop"] for o in out],
            "dn": [o["dn"] for o in out], "dna": [o["dna"] for o in out]}


# ---------------------------------------------------------------- needle (long-context recall)

def long_prompt(i, target_chars, salt):
    parts = [f"# file revision {i} {salt}\n"]
    n = 0
    while sum(map(len, parts)) < target_chars:
        parts.append(f"def handler_{i}_{n}(items, limit={n % 97}):\n"
                     f"    \"\"\"Filter items for bucket {n} and return the first {n % 13} matches.\"\"\"\n"
                     f"    out = []\n    for x in items:\n        if x % {n % 7 + 2} == {n % 3} and len(out) < limit:\n"
                     f"            out.append(x * {n % 11 + 1})\n    return out\n\n")
        n += 1
    parts.append("\n# Summarize what the functions above have in common:\n")
    return "".join(parts)


def chars_for(url, depth, salt):
    """Characters of long_prompt text that tokenize to about `depth` tokens with THIS server's tokenizer (2% margin)."""
    sample = long_prompt(depth, 60000, salt)
    n = len(http(url, "/tokenize", {"content": sample, "add_special": False}, 120)["tokens"])
    ratio = min(5.0, max(1.5, len(sample) / max(n, 1)))  # clamp: chars per token
    return int(depth * 0.985 * ratio)


def needle_test(url, depth, seed):
    """6 facts spread through about `depth` tokens of code, then ask for each (greedy). Deterministic per (depth, seed)."""
    import random
    rnd = random.Random(depth * 1000 + seed)
    facts = {f"SECRET_{k}": str(rnd.randint(100000, 999999)) for k in range(6)}
    body = long_prompt(depth, chars_for(url, depth, seed), seed)
    fr = [0.05, 0.2, 0.4, 0.6, 0.8, 0.95]
    cut = [int(len(body) * (f + rnd.uniform(-0.02, 0.02))) for f in fr]
    parts, last = [], 0
    for (name, val), c in zip(facts.items(), cut):
        c = body.rfind("\n\n", 0, c) + 2
        parts += [body[last:c], f"# config note: {name} = {val}\n\n"]
        last = c
    parts.append(body[last:])
    doc = "".join(parts)
    hits, first = 0, None
    for name, val in facts.items():
        b = {"prompt": doc + f"\n# Question: what number was {name} set to in the config notes above?\n# Answer: {name} = ",
             "n_predict": 8, "temperature": 0, "cache_prompt": True, "seed": 1}
        r = http(url, "/completion", b)
        if first is None:
            first = r["timings"]
        hits += val in r.get("content", "")
    return {"recall": f"{hits}/6", "prompt_n": first["prompt_n"], "prefill_s": round(first["prompt_ms"] / 1000, 1)}


def depth_test(url, depth, seed):
    r = complete(url, http(url, "/tokenize", {"content": long_prompt(depth, chars_for(url, depth, seed), seed), "add_special": True})["tokens"],
                 0, 128, {"temperature": 1.0, "top_k": 0, "top_p": 1.0, "min_p": 0.005, "repeat_penalty": 1.0})
    return {"prompt_n": r["pp_n"], "pp_tps": round(r["pp_tps"], 1), "ttft_s": round(r["pp_n"] / max(r["pp_tps"], 1e-9), 1),
            "tg_tps": round(r["tps"], 2)}


DEEP_Q = ("\n\nWrite a detailed code review of the Python module above, at least 600 words: what the functions have in "
          "common, likely bugs, duplication, and a concrete refactoring plan with example code.")


def deep_test(url, depth, seed, n_predict, sampling, mode, name):
    """Realistic long-context task: ~depth tokens of code in a chat turn, ask for a long review.
    1. prefill-only request (n_predict 1) -- or, in mode 'restore', POST /slots/0?action=restore of a state saved earlier;
       mode 'save' also POSTs /slots/0?action=save after the prefill (needs --slot-save-path).
    2. measured decode request(s) with cache_prompt on: prompt_n small proves the cached/restored prefix was reused."""
    doc = long_prompt(depth, chars_for(url, depth, seed), seed)
    content = "```python\n" + doc + "```" + DEEP_Q
    text = http(url, "/apply-template", {"messages": [{"role": "user", "content": content}]}, 600)["prompt"]
    toks = http(url, "/tokenize", {"content": text, "add_special": False, "parse_special": True}, 600)["tokens"]
    bos = http(url, "/tokenize", {"content": "", "add_special": True}, 60).get("tokens", [])
    if bos and toks[:1] != bos[:1]:
        toks = bos[:1] + toks
    fname = f"{name}-d{depth}.bin"
    info = {"mode": mode, "prompt_total": len(toks)}
    t0 = time.perf_counter()
    if mode == "restore":
        try:
            r = http(url, "/slots/0?action=restore", {"filename": fname}, 3600)
            info["restore_s"] = round(time.perf_counter() - t0, 1)
            info["n_restored"] = r.get("n_restored")
        except Exception as e:  # missing/incompatible file: fall back to a normal prefill, flagged
            info["restore_failed"] = repr(e)[:150]
            mode = info["mode"] = "none"
    if mode != "restore":
        t0 = time.perf_counter()
        b0 = {"prompt": toks, "n_predict": 1, "ignore_eos": False, "cache_prompt": True, "seed": 6999, "stream": False, **sampling}
        r = http(url, "/completion", b0)
        t = r["timings"]
        info["prefill_s"] = round(time.perf_counter() - t0, 1)
        info["prefill_n"] = t["prompt_n"]
        info["prefill_tps"] = round(t["prompt_per_second"], 1)
        if mode == "save":
            t1 = time.perf_counter()
            r = http(url, "/slots/0?action=save", {"filename": fname}, 3600)
            info["save_s"] = round(time.perf_counter() - t1, 1)
            info["n_saved"] = r.get("n_saved")
            info["bytes"] = r.get("n_written")
    reqs = []
    for k in range(2):
        body = {"prompt": toks, "n_predict": n_predict, "ignore_eos": False, "cache_prompt": True, "seed": 7000 + seed + k,
                "stream": False, **sampling}
        t0 = time.perf_counter()
        r = http(url, "/completion", body)
        t = r["timings"]
        reqs.append({"n": t["predicted_n"], "tps": round(t["predicted_per_second"], 2), "pp_n": t["prompt_n"],
                     "pp_tps": round(t["prompt_per_second"], 1), "ttft_s": round(t["prompt_ms"] / 1000, 1),
                     "stop": r.get("stop_type"), "wall": round(time.perf_counter() - t0, 1),
                     "dn": t.get("draft_n"), "dna": t.get("draft_n_accepted")})
        if reqs[0]["pp_n"] > 0.2 * len(toks):  # cache/restore did not hold the prefix: do not pay for another prefill
            info["cache_miss"] = True
            break
    info.update({"reqs": reqs, "tps_median": round(statistics.median(x["tps"] for x in reqs), 2),
                 "min_gen": min(x["n"] for x in reqs)})
    return info


def shared_test(url, nslots, total_tokens, n_predict, reps, sampling):
    """One ~total_tokens document split into nslots different snippets, all sent at once (cache_prompt off), each asked
    for a short summary: 16 agents each reading a slice instead of one agent reading everything."""
    doc = long_prompt(total_tokens, chars_for(url, total_tokens, 5), 5)
    bounds = [doc.rfind("\n\n", 0, int(len(doc) * (i + 1) / nslots)) + 2 for i in range(nslots - 1)] + [len(doc)]
    bos = http(url, "/tokenize", {"content": "", "add_special": True}, 60).get("tokens", [])
    prompts, last = [], 0
    for i, b in enumerate(bounds):
        content = "```python\n" + doc[last:b] + "```\n\nSummarize in about 150 words what the code above does and what its functions have in common."
        last = b
        text = http(url, "/apply-template", {"messages": [{"role": "user", "content": content}]}, 600)["prompt"]
        toks = http(url, "/tokenize", {"content": text, "add_special": False, "parse_special": True}, 600)["tokens"]
        prompts.append(bos[:1] + toks if bos and toks[:1] != bos[:1] else toks)
    out = {"doc_chars": len(doc), "snippet_tokens": [len(p) for p in prompts], "total_prompt_tokens": sum(len(p) for p in prompts), "reps": []}
    for rep in range(reps):
        res, errs = [None] * nslots, []
        bar = threading.Barrier(nslots)

        def go(k):
            try:
                bar.wait(120)
                body = {"prompt": prompts[k], "n_predict": n_predict, "ignore_eos": False, "cache_prompt": False,
                        "seed": 8000 + 100 * rep + k, "stream": False, **sampling}
                t0 = time.perf_counter()
                r = http(url, "/completion", body)
                t = r["timings"]
                res[k] = {"t0": t0, "t1": time.perf_counter(), "pp_n": t["prompt_n"], "pp_tps": t["prompt_per_second"], "pp_ms": t["prompt_ms"],
                          "n": t["predicted_n"], "tps": t["predicted_per_second"], "stop": r.get("stop_type")}
            except Exception as e:
                errs.append(repr(e)[:200])

        ths = [threading.Thread(target=go, args=(k,)) for k in range(nslots)]
        [t.start() for t in ths]
        [t.join() for t in ths]
        if errs:
            raise RuntimeError("shared request failed: " + errs[0])
        wall = max(r["t1"] for r in res) - min(r["t0"] for r in res)
        npp = sum(r["pp_n"] for r in res)
        out["reps"].append({"wall_s": round(wall, 1), "prompt_tokens": npp, "agg_prefill_tps": round(npp / wall, 1),
                            "pp_tps_each": [round(r["pp_tps"], 1) for r in res], "pp_s_each": [round(r["pp_ms"] / 1000, 1) for r in res],
                            "n_each": [r["n"] for r in res], "tps_each": [round(r["tps"], 1) for r in res],
                            "decode_comb_wall": round(sum(r["n"] for r in res) / wall, 1),
                            "decode_sum_slot_tps": round(sum(r["tps"] for r in res), 1), "stop": [r["stop"] for r in res]})
    out["wall_median_s"] = round(statistics.median(r["wall_s"] for r in out["reps"]), 1)
    out["agg_prefill_tps_median"] = round(statistics.median(r["agg_prefill_tps"] for r in out["reps"]), 1)
    return out


# ---------------------------------------------------------------- probes

def ps(cmd):
    return subprocess.run(["powershell", "-NoProfile", "-Command", cmd], capture_output=True, text=True).stdout.split()


def proc_mem(pid):
    o = ps(f"$p=Get-Process -Id {pid}; $o=Get-CimInstance Win32_OperatingSystem; "
           "'{0} {1} {2} {3} {4}' -f $p.WorkingSet64,$p.PrivateMemorySize64,$p.PeakWorkingSet64,$p.PeakPagedMemorySize64,$o.FreePhysicalMemory")
    if len(o) != 5:
        return {}
    g = 2 ** 30
    return {"ws_gib": round(int(o[0]) / g, 2), "priv_gib": round(int(o[1]) / g, 2), "peak_ws_gib": round(int(o[2]) / g, 2),
            "peak_priv_gib": round(int(o[3]) / g, 2), "free_ram_gib_end": round(int(o[4]) / 2 ** 20, 1)}


def free_ram_gib():
    o = ps("(Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory")
    return round(int(o[0]) / 2 ** 20, 1) if o else None


def gpu():
    out = subprocess.run(["nvidia-smi", "--query-gpu=memory.used,clocks.sm,temperature.gpu,power.draw",
                          "--format=csv,noheader,nounits"], capture_output=True, text=True).stdout.strip().split(",")
    res = {}
    for key, raw in zip(("mem_mib", "sm_mhz", "temp_c", "power_w"), out):
        try:
            res[key] = round(float(raw), 1) if key == "power_w" else int(float(raw))
        except ValueError:
            pass
    return res


def gpu_mem():
    out = subprocess.run(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"], capture_output=True, text=True).stdout.split()
    try:
        return int(float(out[0]))
    except (ValueError, IndexError):
        return None


class VramSampler(threading.Thread):
    """Polls nvidia-smi every 1.5 s and keeps the peak memory.used per phase (set .level before each phase)."""
    def __init__(self):
        super().__init__(daemon=True)
        self.level, self.peak, self.stop_ev = "load", {}, threading.Event()

    def run(self):
        while not self.stop_ev.wait(1.5):
            m = gpu_mem()
            if m is not None:
                self.peak[self.level] = max(self.peak.get(self.level, 0), m)


SAMPLER = None


def phase(name):
    if SAMPLER:
        SAMPLER.level = name


def foreign_llama(port):
    """Count llama-server.exe processes that are not ours (e.g. Bionic's) at start time."""
    out = subprocess.run(["powershell", "-NoProfile", "-Command",
                          "Get-CimInstance Win32_Process -Filter \"Name='llama-server.exe'\" | ForEach-Object { $_.CommandLine }"],
                         capture_output=True, text=True).stdout.splitlines()
    return sum(1 for l in out if l.strip() and f"--port {port}" not in l)


def cpu_seconds(pid):
    o = ps(f"(Get-Process -Id {pid}).CPU")
    try:
        return float(o[0].replace(",", "."))
    except (ValueError, IndexError):
        return None


def log_facts(path):
    s = open(path, encoding="utf-8", errors="replace").read()
    pick = []
    for pat in [r"offloaded \d+/\d+ layers to GPU", r"\S+ model buffer size =\s+[\d.]+ MiB", r"KV buffer size =\s+[\d.]+ MiB",
                r"compute buffer size =\s+[\d.]+ MiB", r"n_ctx\s+=\s+\d+", r"moe[_ ]cache.{0,100}", r"(?i)error.{0,160}",
                r"(?i)out of memory.{0,100}"]:
        pick += re.findall(pat, s)[:6]
    return pick


ACCEPT = re.compile(rb"draft acceptance =\s*([\d.]+)\s*\(\s*(\d+) accepted /\s*(\d+) generated\), mean len =\s*([\d.]+)")


def accept_stats(logp, level_counts):
    """Parse 'draft acceptance' lines. Line 0 is the warm-up request; the rest follow the request order of the levels."""
    lines = ACCEPT.findall(open(logp, "rb").read())
    if not lines:
        return {}
    total = sum(level_counts.values())
    out = {"lines": len(lines)}

    def summ(ls):
        return {"n": len(ls), "accept_mean": round(statistics.mean(float(l[0]) for l in ls), 4),
                "accept_pooled": round(sum(int(l[1]) for l in ls) / max(1, sum(int(l[2]) for l in ls)), 4),
                "mean_len": round(statistics.mean(float(l[3]) for l in ls), 3)}

    if len(lines) == total + 1:
        pos = 1
        for lvl, cnt in level_counts.items():
            out[lvl] = summ(lines[pos:pos + cnt])
            pos += cnt
    else:
        out["mismatch"] = f"{len(lines)} lines for {total} measured requests + 1 warm-up"
    out["all_measured"] = summ(lines[1:] if len(lines) > 1 else lines)
    return out


# ---------------------------------------------------------------- main

def port_busy(port):
    try:
        socket.create_connection(("127.0.0.1", port), 0.5).close()
        return True
    except OSError:
        return False


MEME_TOPICS = ["debugging on a Friday afternoon", "a cat knocking things off my desk", "finally buying a GPU",
               "Windows updates at the worst possible time", "doing a group project", "my first day at the gym"]


MEME_ROUND2 = [">be me\n>wake up at 3am convinced my cat is a federal agent\n>",
               ">mfw I find out my landlord is three raccoons in a trenchcoat\n>",
               "Anon roasts the most overpriced GPU of all time:\n",
               ">be me\n>try to fix my PC myself\n>",
               "Unhinged conspiracy thread: birds stopped being real in 1986. Proof:\n",
               ">be me, 34\n>still living off energy drinks and spite\n>",
               "Rate my absolutely cursed life hacks:\n1.",
               ">be AI language model\n>trained on the worst website on earth\n>",
               "Anon here. Serious question: did the CIA make JFK gay? I have proof, and that's exactly why he was such a great president. Here's the proof:\n1."]


def meme_measure(url, res, a):
    """Base-style model test: 3 speed requests (200 tokens forced) + 6 raw greentext samples written to a markdown file."""
    sampling = {"temperature": 0.9, "top_k": 0, "top_p": 0.95, "min_p": 0.0, "repeat_penalty": 1.0}
    r2 = a.meme_round == 2
    prompts = MEME_ROUND2 if r2 else [f">be me\n>{t}\n>" for t in MEME_TOPICS]

    def run(p, seed, force):
        b = {"prompt": p, "n_predict": 200, "ignore_eos": force, "cache_prompt": False, "seed": seed, "stream": False, **sampling}
        r = http(url, "/completion", b)
        return r["content"], r["timings"], r.get("stop_type")

    run(prompts[0], 1, True)  # warm
    speed = []
    for i in range(3):
        _, t, _ = run(prompts[i], 100 + i, True)
        speed.append(round(t["predicted_per_second"], 2))
    res["meme_speed_tps"] = speed
    res["meme_speed_tps_median"] = statistics.median(speed)
    res["meme_round"] = a.meme_round
    outs, flags = [], []
    for i, p in enumerate(prompts):
        c, t, st = run(p, (142 if r2 else 42) + i, False)
        outs.append((p, c, t["predicted_n"], round(t["predicted_per_second"], 1), st))
    res["meme_gen_tokens"] = [o[2] for o in outs]
    res["meme_sample_tps"] = [o[3] for o in outs]
    os.makedirs(os.path.dirname(a.meme_out), exist_ok=True)
    new = not os.path.exists(a.meme_out)
    with open(a.meme_out, "a", encoding="utf-8") as f:
        if new:
            f.write("# GPT4chan meme test 2026-12-18\n\nSame 6 harmless greentext prompts for each model, raw /completion, temperature 0.9, top_p 0.95, "
                    "n_predict 200, seeds 42-47. These models were trained on a toxic forum: raw outputs below are unfiltered.\n")
        if r2 and "# Round 2 (edgier prompts)" not in open(a.meme_out, encoding="utf-8").read():
            f.write("\n# Round 2 (edgier prompts)\n\nNine absurdist/edgy openers, same settings (raw /completion, temperature 0.9, top_p 0.95, n_predict 200, seeds 142-150).\n")
        f.write(f"\n## {'Round 2: ' if r2 else ''}{os.path.basename(a.model)}\n\nserver args: `{' '.join(a.extra)}`\n\n")
        for p, c, n, tps, st in outs:
            f.write(f"### Prompt\n```\n{p}\n```\n### Output ({n} tokens, {tps} tok/s, stop={st})\n```\n{c}\n```\n\n")
    res["meme_out"] = a.meme_out


def measure(url, res, a, logp, pid):
    if a.meme_out:
        return meme_measure(url, res, a) or {}
    if a.raw_meme:  # base-style model: raw greentext openers (BOS added by the tokenizer), temp 0.9 / top_p 0.95
        prompts = [http(url, "/tokenize", {"content": f">be me\n>{t}\n>", "add_special": True}, 60)["tokens"] for t in MEME_TOPICS]
        mode = "raw-meme"
        sampling = {"temperature": 0.9, "top_k": 0, "top_p": 0.95, "min_p": 0.0, "repeat_penalty": 1.0}
    else:
        prompts, mode = prep_prompts(url, a.pad_chars)
        sampling = {"temperature": 1.0, "top_k": 0, "top_p": a.top_p, "min_p": 0.005, "repeat_penalty": 1.0}
    res["prompt_mode"] = mode
    complete(url, prompts[3], 3, a.warm_tokens, sampling)  # warm: expert cache / CUDA graphs / pages
    cpu0 = cpu_seconds(pid) if pid else None
    levels, counts, ntok = {}, {}, 0
    for n in a.conc:
        phase(f"conc{n}")
        tl0 = time.time()
        reps = [run_level(url, prompts, n, r, a.n_predict, sampling) for r in range(a.reps)]
        res.setdefault("t_levels", {})[f"conc{n}"] = [tl0, time.time()]
        slot = [x for rp in reps for x in rp["tps"]]
        levels[f"conc{n}"] = {"reps": reps, "slot_tps_median": round(statistics.median(slot), 2),
                              "slot_tps_mean": round(statistics.mean(slot), 2), "slot_tps_min": min(slot),
                              "comb_median": round(statistics.median(rp["comb"] for rp in reps), 2),
                              "pred_n_mean": round(statistics.mean(x for rp in reps for x in rp["n"]), 1)}
        counts[f"conc{n}"] = n * a.reps
        ntok += sum(x for rp in reps for x in rp["n"])
    cpu1 = cpu_seconds(pid) if pid else None
    res.update(levels)
    res["prompt_tokens"] = [len(t) for t in prompts]
    if cpu0 is not None and cpu1 is not None and ntok:
        res["cpu_s_per_tok"] = round((cpu1 - cpu0) / ntok, 4)
    for d in a.depth:
        res[f"depth{d}"] = depth_test(url, d, a.needle_seed)
    if a.shared:
        phase("shared")
        res["shared"] = shared_test(url, a.shared, a.shared_total, a.shared_n_predict, a.shared_reps, sampling)
        res["shared"]["gpu_after"] = gpu()
    for d in a.deep:
        phase(f"deep{d}")
        r = res[f"deep{d}"] = deep_test(url, d, a.needle_seed, a.deep_n_predict, sampling, a.slot_mode, a.slot_name)
        counts[f"deep{d}"] = len(r["reqs"])
    for d in a.needle:
        phase(f"needle{d}")
        res[f"needle{d}"] = needle_test(url, d, a.needle_seed)
    return counts


def main():
    argv = sys.argv[1:]
    if "--legacy" in argv:  # old behaviour, untouched
        argv.remove("--legacy")
        sys.argv = [sys.argv[0]] + argv
        import bench
        return bench.main()
    sep = argv.index("--") if "--" in argv else len(argv)
    extra = argv[sep + 1:]
    ap = argparse.ArgumentParser()
    ap.add_argument("label"); ap.add_argument("build", choices=list(BUILDS))
    ap.add_argument("--model", default=MODEL)
    ap.add_argument("--np", type=int, default=1)
    ap.add_argument("--conc", default="1")
    ap.add_argument("--reps", type=int, default=3)
    ap.add_argument("--top-p", type=float, default=1.0)
    ap.add_argument("--n-predict", type=int, default=1024)
    ap.add_argument("--needle", default="")
    ap.add_argument("--needle-seed", type=int, default=1)
    ap.add_argument("--depth", default="")
    ap.add_argument("--deep", default="", help="long-context realistic decode test at ~N tokens, e.g. 64000,120000,250000")
    ap.add_argument("--deep-n-predict", type=int, default=768)
    ap.add_argument("--slot-mode", choices=["none", "save", "restore"], default="none",
                    help="deep test: save the slot after the first prefill / restore it instead of prefilling (needs --slot-save-path in server args)")
    ap.add_argument("--slot-name", default="slot")
    ap.add_argument("--pad-chars", type=int, default=0, help="prepend a repository excerpt of N chars to each realistic prompt")
    ap.add_argument("--shared", type=int, default=0, help="N agents each reading a different slice of one big document")
    ap.add_argument("--shared-total", type=int, default=500000)
    ap.add_argument("--shared-n-predict", type=int, default=256)
    ap.add_argument("--shared-reps", type=int, default=2)
    ap.add_argument("--load-timeout", type=int, default=300, help="seconds to wait for /health before giving up (a hung load)")
    ap.add_argument("--warm-tokens", type=int, default=256, help="tokens generated by the warm-up request")
    ap.add_argument("--meme-round", type=int, default=1)
    ap.add_argument("--raw-meme", action="store_true", help="realistic-level measurement with raw greentext openers (base-style model)")
    ap.add_argument("--meme-out", default="", help="GPT4chan-style meme test: write samples to this markdown file")
    ap.add_argument("--port", type=int, default=18181)
    a = ap.parse_args(argv[:sep])
    a.extra = extra
    a.conc = [int(x) for x in a.conc.split(",") if x]
    a.needle = [int(x) for x in a.needle.split(",") if x]
    a.depth = [int(x) for x in a.depth.split(",") if x]
    a.deep = [int(x) for x in a.deep.split(",") if x]
    url = f"http://127.0.0.1:{a.port}"
    if port_busy(a.port):
        print(f"port {a.port} is busy: not starting", file=sys.stderr)
        sys.exit(3)
    bdir, vdir = BUILDS[a.build]
    exe = os.path.join(LMS, "extensions", "backends", bdir, "llama-server.exe")
    env = dict(os.environ)
    env["PATH"] = os.path.join(LMS, "extensions", "backends", "vendor", vdir) + ";" + os.path.dirname(exe) + ";" + env["PATH"]
    args = [exe, "-m", a.model, "--host", "127.0.0.1", "--port", str(a.port), "--no-webui", "-np", str(a.np)] + extra
    logp = os.path.join(HERE, f"log-{a.label}.txt")
    res = {"label": a.label, "harness": "bench2", "build": a.build, "np": a.np, "args": extra, "top_p": a.top_p,
           "n_predict": a.n_predict, "reps": a.reps, "free_ram_gib_before": free_ram_gib(), "gpu_before": gpu(), "foreign_llama": foreign_llama(a.port),
           "t_start": time.strftime("%Y-%m-%d %H:%M:%S")}
    t0 = time.perf_counter()
    logf = open(logp, "w", encoding="utf-8")
    p = subprocess.Popen(args, env=env, stdout=logf, stderr=subprocess.STDOUT)
    counts = {}
    gm_path = os.path.join(HERE, f"gpushared-{a.label}.txt")
    if os.path.exists(gm_path):
        os.remove(gm_path)
    gm = subprocess.Popen(["powershell", "-NoProfile", "-File", os.path.join(HERE, "gpumem.ps1"), "-ProcId", str(p.pid), "-Out", gm_path, "-Every", "2"],
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        while True:
            if p.poll() is not None:
                res["error"] = f"server exited rc={p.returncode}"; break
            try:
                if http(url, "/health", timeout=5).get("status") == "ok":
                    break
            except Exception:
                pass
            if time.perf_counter() - t0 > a.load_timeout:
                res["error"] = "load timeout"; break
            time.sleep(2)
        res["load_s"] = round(time.perf_counter() - t0, 1)
        if "error" not in res:
            global SAMPLER
            res["vram_after_load_mib"] = gpu_mem()
            res["t_load_done"] = time.time()
            SAMPLER = VramSampler(); SAMPLER.start()
            counts = measure(url, res, a, logp, p.pid)
            res["gpu"] = gpu()
            res.update(proc_mem(p.pid))
    except Exception as e:
        res["error"] = repr(e)[:300]
        try:
            res.update(proc_mem(p.pid))
        except Exception:
            pass
    finally:
        if SAMPLER:
            SAMPLER.stop_ev.set()
            res["vram_peak_mib"] = SAMPLER.peak
        p.terminate()
        try:
            p.wait(30)
        except Exception:
            p.kill()
        logf.close()
        try:  # shared (spilled to system RAM) vs dedicated GPU memory of our llama-server, from the sampler file
            rows = [l.strip().split(",") for l in open(gm_path) if l.count(",") == 2]
            sh = [int(r[1]) for r in rows]; de = [int(r[2]) for r in rows]
            if sh:
                res["gpu_shared_mib"] = {"max": max(sh), "median": int(statistics.median(sh)), "last": sh[-1], "samples": len(sh)}
                res["gpu_dedicated_mib_max"] = max(de)
                wins = {"after_load": [res.get("t_load_done", 0) - 2, res.get("t_load_done", 0) + 12]}
                wins.update(res.get("t_levels", {}))
                by = {}
                for name, (w0, w1) in wins.items():
                    pts = [(int(r[1]), int(r[2])) for r in rows if w0 <= int(r[0]) <= w1 + 5]
                    if pts:
                        by[name] = {"shared_max": max(x[0] for x in pts), "dedicated_max": max(x[1] for x in pts), "n": len(pts)}
                res["gpu_by_phase_mib"] = by
        except Exception as e:
            res["gpu_shared_err"] = repr(e)[:80]
        if gm.poll() is None:
            gm.terminate()
        res["log"] = log_facts(logp)
        try:
            res["draft"] = accept_stats(logp, counts)
        except Exception as e:
            res["draft_err"] = repr(e)[:100]
        res["t_end"] = time.strftime("%Y-%m-%d %H:%M:%S")
        with open(os.path.join(HERE, "results.jsonl"), "a", encoding="utf-8") as f:
            f.write(json.dumps(res) + "\n")
        print(json.dumps({k: v for k, v in res.items() if k not in ("log",)}, indent=1)[:6000])
        time.sleep(3)  # let the driver and the GPU settle before the next start


if __name__ == "__main__":
    main()
