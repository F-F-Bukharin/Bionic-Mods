"""Mistral 5 Nano llama-server bench (stdlib only).

usage: python bench.py LABEL BUILD [--np N] [--conc 1,2,4] [--long] -- <extra llama-server args>
BUILD: cuda | cuda12 | cuda13 (LM Studio 2.87.1 backends)
Starts its own llama-server on 127.0.0.1:18181 (Bionic untouched), measures, stops it.
Appends one JSON line per config to results.jsonl. Prompts are synthetic (no user data).
"""
import json, os, subprocess, sys, threading, time, urllib.request, re

HERE = os.path.dirname(os.path.abspath(__file__))
LMS = r"C:\Users\Huntress\.lmstudio"
MODEL = LMS + r"\models\detectivevoke\Mistral-5-Nano-Concise-GGUF\Mistral-5-Nano-Concise-v2-Q3_K-00001-of-00002.gguf"
BUILDS = {
    "cuda": ("llama.cpp-win-x86_64-nvidia-cuda-avx2-2.87.1", "win-llama-cuda-vendor-v2"),
    "cuda12": ("llama.cpp-win-x86_64-nvidia-cuda12-avx2-2.87.1", "win-llama-cuda12-vendor-v2"),
    "cuda13": ("llama.cpp-win-x86_64-nvidia-cuda13-avx2-2.87.1", "win-llama-cuda13-vendor-v1"),
}
PORT = 18181
URL = f"http://127.0.0.1:{PORT}"
SAMPLING = {"temperature": 1.0, "top_k": 0, "top_p": 1.0, "min_p": 0.005, "repeat_penalty": 1.0}


def http(path, body=None, timeout=3600):
    data = None if body is None else json.dumps(body).encode()
    req = urllib.request.Request(URL + path, data=data, headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read())


def short_prompt(i):
    return (f"Note {i}. Below is a short technical explanation of how a hash map handles collisions, "
            "written for a junior developer. It covers open addressing, chaining, load factor and resizing, "
            "with one small example in Python.\n\nExplanation:\n")


def long_prompt(i, target_chars=32000):
    parts = [f"# file revision {i} {time.time_ns()}\n"]
    n = 0
    while sum(map(len, parts)) < target_chars:
        parts.append(f"def handler_{i}_{n}(items, limit={n % 97}):\n"
                     f"    \"\"\"Filter items for bucket {n} and return the first {n % 13} matches.\"\"\"\n"
                     f"    out = []\n    for x in items:\n        if x % {n % 7 + 2} == {n % 3} and len(out) < limit:\n"
                     f"            out.append(x * {n % 11 + 1})\n    return out\n\n")
        n += 1
    parts.append("\n# Summarize what the functions above have in common:\n")
    return "".join(parts)


def complete(prompt, n_predict):
    body = {"prompt": prompt, "n_predict": n_predict, "ignore_eos": True, "cache_prompt": False,
            "seed": 1234, "stream": False, **SAMPLING}
    t0 = time.perf_counter()
    r = http("/completion", body)
    t = r["timings"]
    return {"wall": time.perf_counter() - t0, "pp_n": t["prompt_n"], "pp_ms": t["prompt_ms"],
            "pp_tps": t["prompt_per_second"], "tg_n": t["predicted_n"], "tg_tps": t["predicted_per_second"],
            "t0": t0}


def needle_test(depth):
    """Long-context recall: 6 facts spread through about `depth` tokens of code, then ask for each (greedy)."""
    import random
    rnd = random.Random(depth)
    facts = {f"SECRET_{k}": str(rnd.randint(100000, 999999)) for k in range(6)}
    body = long_prompt(depth, int(depth / 0.3507))
    cut = [int(len(body) * f) for f in (0.05, 0.2, 0.4, 0.6, 0.8, 0.95)]
    parts, last = [], 0
    for (name, val), c in zip(facts.items(), cut):
        c = body.rfind("\n\n", 0, c) + 2
        parts += [body[last:c], f"# config note: {name} = {val}\n\n"]
        last = c
    parts.append(body[last:])
    doc = "".join(parts)
    hits, tg = 0, []
    for name, val in facts.items():
        body2 = {"prompt": doc + f"\n# Question: what number was {name} set to in the config notes above?\n# Answer: {name} = ",
                 "n_predict": 8, "temperature": 0, "cache_prompt": True, "seed": 1}
        r = http("/completion", body2)
        hits += val in r.get("content", "")
        tg.append(r["timings"]["predicted_per_second"])
    return {"recall": f"{hits}/6", "prompt_n": r["timings"]["prompt_n"] + 0}


def proc_mem(pid):
    out = subprocess.run(["powershell", "-NoProfile", "-Command",
                          f"$p=Get-Process -Id {pid}; '{{0}} {{1}}' -f $p.WorkingSet64,$p.PrivateMemorySize64"],
                         capture_output=True, text=True).stdout.split()
    return {"ws_gib": round(int(out[0]) / 2**30, 2), "priv_gib": round(int(out[1]) / 2**30, 2)} if len(out) == 2 else {}


def vram_mib():
    out = subprocess.run(["nvidia-smi", "--query-gpu=memory.used", "--format=csv,noheader,nounits"],
                         capture_output=True, text=True).stdout.strip()
    return int(out.split()[0]) if out else None


def cpu_seconds(pid):
    out = subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-Process -Id {pid}).CPU"],
                         capture_output=True, text=True).stdout.strip().replace(",", ".")
    try:
        return float(out)
    except ValueError:
        return None


def log_facts(path):
    s = open(path, encoding="utf-8", errors="replace").read()
    pick = []
    for pat in [r"general\.architecture\s+str\s+=\s+\S+", r"offloaded \d+/\d+ layers to GPU",
                r"\S+ model buffer size =\s+[\d.]+ MiB", r"KV buffer size =\s+[\d.]+ MiB",
                r"compute buffer size =\s+[\d.]+ MiB", r"llama_params_fit\S*: .{0,120}", r"n_ctx\s+=\s+\d+",
                r"moe[_ ]cache.{0,100}", r"error.{0,160}", r"RS buffer size =\s+[\d.]+ MiB"]:
        pick += re.findall(pat, s)[:12]
    return pick


def main():
    a = sys.argv[1:]
    label, build = a[0], a[1]
    extra = a[a.index("--") + 1:] if "--" in a else []
    np_ = int(a[a.index("--np") + 1]) if "--np" in a else 1
    conc = [int(x) for x in a[a.index("--conc") + 1].split(",")] if "--conc" in a else []
    do_long = "--long" in a
    needles = [int(x) for x in a[a.index("--needle") + 1].split(",")] if "--needle" in a else []
    depths = [int(x) for x in a[a.index("--depth") + 1].split(",")] if "--depth" in a else []
    bdir, vdir = BUILDS[build]
    exe = os.path.join(LMS, "extensions", "backends", bdir, "llama-server.exe")
    env = dict(os.environ)
    env["PATH"] = os.path.join(LMS, "extensions", "backends", "vendor", vdir) + ";" + os.path.dirname(exe) + ";" + env["PATH"]
    model = a[a.index("--model") + 1] if "--model" in a else MODEL
    args = [exe, "-m", model, "--host", "127.0.0.1", "--port", str(PORT), "--no-webui", "-np", str(np_)] + extra
    logp = os.path.join(HERE, f"log-{label}.txt")
    vram0 = vram_mib()
    t0 = time.perf_counter()
    p = subprocess.Popen(args, env=env, stdout=open(logp, "w", encoding="utf-8"), stderr=subprocess.STDOUT)
    res = {"label": label, "build": build, "np": np_, "args": extra, "vram_before_mib": vram0}
    try:
        while True:
            if p.poll() is not None:
                res["error"] = "server exited"; break
            try:
                if http("/health", timeout=5).get("status") == "ok":
                    break
            except Exception:
                pass
            if time.perf_counter() - t0 > 900:
                res["error"] = "load timeout"; break
            time.sleep(2)
        res["load_s"] = round(time.perf_counter() - t0, 1)
        if "error" not in res:
            complete(short_prompt(0), 256)  # warm: fills the expert cache and pages in the hot experts
            cpu0 = cpu_seconds(p.pid)
            runs = [complete(short_prompt(i + 1), 256) for i in range(5)]
            cpu1 = cpu_seconds(p.pid)
            tg = [r["tg_tps"] for r in runs]
            res["tg_tps_mean"] = round(sum(tg) / len(tg), 2)
            res["tg_tps_median"] = round(sorted(tg)[len(tg) // 2], 2)
            res["tg_tps_worst"] = round(min(tg), 2)
            res["tg_tps_all"] = [round(x, 2) for x in tg]
            res["short_pp_tps"] = round(sum(r["pp_tps"] for r in runs) / len(runs), 1)
            if cpu0 is not None and cpu1 is not None:
                res["cpu_s_per_tok"] = round((cpu1 - cpu0) / sum(r["tg_n"] for r in runs), 4)
            if do_long:
                lr = [complete(long_prompt(i), 16) for i in range(2)]
                res["long_pp_n"] = lr[0]["pp_n"]
                res["long_pp_tps"] = [round(r["pp_tps"], 1) for r in lr]
                res["long_ttft_s"] = [round(r["pp_ms"] / 1000, 2) for r in lr]
            for d in depths:  # decode speed after a prompt of about d tokens (9,332 tokens per 32,000 chars)
                r = complete(long_prompt(d, int(d / 0.3507)), 128)
                res[f"depth{d}"] = {"prompt_n": r["pp_n"], "pp_tps": round(r["pp_tps"], 1), "ttft_s": round(r["pp_ms"] / 1000, 1), "tg_tps": round(r["tg_tps"], 2)}
            for d in needles:
                res[f"needle{d}"] = needle_test(d)
            for n in conc:
                out = [None] * n
                def go(k):
                    out[k] = complete(short_prompt(100 + k), 256)
                ths = [threading.Thread(target=go, args=(k,)) for k in range(n)]
                s = time.perf_counter()
                [t.start() for t in ths]
                [t.join() for t in ths]
                w = time.perf_counter() - s
                res[f"conc{n}_combined_tps"] = round(sum(o["tg_n"] for o in out) / w, 1)
                res[f"conc{n}_each_tps"] = [round(o["tg_tps"], 1) for o in out]
            res["vram_loaded_mib"] = vram_mib()
            res.update(proc_mem(p.pid))
    except Exception as e:
        res["error"] = repr(e)[:300]
    finally:
        p.terminate()
        try:
            p.wait(30)
        except Exception:
            p.kill()
        res["log"] = log_facts(logp)
        with open(os.path.join(HERE, "results.jsonl"), "a", encoding="utf-8") as f:
            f.write(json.dumps(res) + "\n")
        print(json.dumps(res, indent=1))


if __name__ == "__main__":
    main()
