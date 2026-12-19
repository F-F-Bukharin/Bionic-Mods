"""Measure an already-running Basalt (or any OpenAI-compatible) server over /v1/chat/completions streaming. stdlib only.
usage: python basalt_bench.py LABEL [--base http://127.0.0.1:8080] [--conc 1,2,4,8] [--reps 3] [--max-tokens 512] [--prefill-tokens 8000]
It never starts or stops anything: the user (or whoever launched the server) owns the process. Appends one JSON line to results.jsonl.
Per request: TTFT, completion tokens (from usage if the server sends it, else SSE chunks), decode tok/s = tokens / (last - first token).
Combined = sum(tokens) / (max end - min start). Prefill = prompt_tokens / TTFT on a long code prompt. Also records nvidia-smi memory,
the server pid's RAM (found by listening port) and its shared GPU memory (Windows counters)."""
import argparse, json, os, statistics, subprocess, sys, threading, time, urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bench2  # PROMPTS, long_prompt

HERE = os.path.dirname(os.path.abspath(__file__))


def stream_chat(base, model, content, max_tokens, temperature=1.0, top_p=0.95, seed=None):
    body = {"model": model, "messages": [{"role": "user", "content": content}], "max_tokens": max_tokens, "temperature": temperature,
            "top_p": top_p, "stream": True, "stream_options": {"include_usage": True}}
    if seed is not None:
        body["seed"] = seed
    req = urllib.request.Request(base + "/v1/chat/completions", data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
    t0 = time.perf_counter()
    first = last = None
    chunks, usage = 0, None
    with urllib.request.urlopen(req, timeout=3600) as r:
        for raw in r:
            line = raw.decode("utf-8", "replace").strip()
            if not line.startswith("data:") or line.endswith("[DONE]"):
                continue
            try:
                ev = json.loads(line[5:])
            except ValueError:
                continue
            if ev.get("usage"):
                usage = ev["usage"]
            ch = (ev.get("choices") or [{}])[0].get("delta") or {}
            if ch.get("content") or ch.get("reasoning_content") or ch.get("reasoning"):
                now = time.perf_counter()
                first = first or now
                last = now
                chunks += 1
    t1 = time.perf_counter()
    n = (usage or {}).get("completion_tokens") or chunks
    dec = (n - 1) / (last - first) if first and last and last > first and n > 1 else None
    return {"t0": t0, "t1": t1, "ttft": (first - t0) if first else None, "n": n, "prompt_n": (usage or {}).get("prompt_tokens"), "tps": dec}


def level(base, model, n, rep, max_tokens):
    out, errs = [None] * n, []
    bar = threading.Barrier(n)

    def go(k):
        try:
            bar.wait(60)
            out[k] = stream_chat(base, model, bench2.PROMPTS[(rep * n + k) % 5], max_tokens, seed=1000 + (rep * n + k) % 5)
        except Exception as e:
            errs.append(repr(e)[:200])

    ts = [threading.Thread(target=go, args=(k,)) for k in range(n)]
    [t.start() for t in ts]
    [t.join() for t in ts]
    if errs:
        raise RuntimeError(errs[0])
    wall = max(o["t1"] for o in out) - min(o["t0"] for o in out)
    return {"n": [o["n"] for o in out], "tps": [round(o["tps"], 2) if o["tps"] else None for o in out], "ttft": [round(o["ttft"], 2) for o in out if o["ttft"]],
            "comb": round(sum(o["n"] for o in out) / wall, 2), "wall": round(wall, 2)}


def ps(cmd):
    return subprocess.run(["powershell", "-NoProfile", "-Command", cmd], capture_output=True, text=True).stdout.split()


def listener_pid(port):
    o = ps(f"(Get-NetTCPConnection -LocalPort {port} -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1).OwningProcess")
    return int(o[0]) if o else None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("label")
    ap.add_argument("--base", default="http://127.0.0.1:8080")
    ap.add_argument("--conc", default="1,2,4,8")
    ap.add_argument("--reps", type=int, default=3)
    ap.add_argument("--max-tokens", type=int, default=512)
    ap.add_argument("--prefill-tokens", type=int, default=8000)
    ap.add_argument("--no-prefill", action="store_true", help="skip the long-prompt prefill measurement")
    a = ap.parse_args()
    res = {"label": a.label, "harness": "basalt_bench", "base": a.base, "t_start": time.strftime("%Y-%m-%d %H:%M:%S")}
    port = int(a.base.rsplit(":", 1)[1])
    pid = listener_pid(port)
    res["listener_pid"] = pid
    big = ps("(Get-Process -Name basalt -ErrorAction SilentlyContinue | Sort-Object WorkingSet64 -Descending | Select-Object -First 1).Id")
    if big:  # the engine process (the listener may be a small launcher)
        pid = int(big[0])
    res["server_pid"] = pid
    try:
        model = json.loads(urllib.request.urlopen(a.base + "/v1/models", timeout=30).read())["data"][0]["id"]
        res["model"] = model
        stream_chat(a.base, model, bench2.PROMPTS[3], 256)  # warm-up
        for n in [int(x) for x in a.conc.split(",")]:
            reps = [level(a.base, model, n, r, a.max_tokens) for r in range(a.reps)]
            slot = [x for rp in reps for x in rp["tps"] if x]
            res[f"conc{n}"] = {"reps": reps, "slot_tps_median": round(statistics.median(slot), 2), "comb_median": round(statistics.median(rp["comb"] for rp in reps), 2),
                               "ttft_median": round(statistics.median(x for rp in reps for x in rp["ttft"]), 2)}
        if not a.no_prefill:
            doc = "```python\n" + bench2.long_prompt(1, int(a.prefill_tokens * 2.8), 1) + "```\n\nSummarize what the code above does in two sentences."
            r = stream_chat(a.base, model, doc, 64)
            res["prefill"] = {"prompt_n": r["prompt_n"], "ttft_s": round(r["ttft"], 2), "pp_tps": round((r["prompt_n"] or 0) / r["ttft"], 1) if r["ttft"] else None}
    except Exception as e:
        res["error"] = repr(e)[:300]
    if pid:
        o = ps(f"$p=Get-Process -Id {pid}; '{{0}} {{1}}' -f $p.WorkingSet64,$p.PrivateMemorySize64")
        if len(o) == 2:
            res["ws_gib"], res["priv_gib"] = round(int(o[0]) / 2**30, 2), round(int(o[1]) / 2**30, 2)
        res["gpu"] = bench2.gpu()
        s = ps(f"$s=(Get-Counter '\\GPU Process Memory(*)\\Shared Usage','\\GPU Process Memory(*)\\Dedicated Usage').CounterSamples | Where-Object {{ $_.InstanceName -like 'pid_{pid}_*' }}; "
               "'{0} {1}' -f [int](($s | Where-Object { $_.Path -like '*shared usage' } | Measure-Object CookedValue -Sum).Sum/1MB),[int](($s | Where-Object { $_.Path -like '*dedicated usage' } | Measure-Object CookedValue -Sum).Sum/1MB)")
        if len(s) == 2:
            res["gpu_shared_mib"], res["gpu_dedicated_mib"] = int(s[0]), int(s[1])
    res["t_end"] = time.strftime("%Y-%m-%d %H:%M:%S")
    with open(os.path.join(HERE, "results.jsonl"), "a", encoding="utf-8") as f:
        f.write(json.dumps(res) + "\n")
    print(json.dumps({k: v for k, v in res.items() if not isinstance(v, dict) or k in ("gpu", "prefill")}, indent=1)[:3000])


if __name__ == "__main__":
    main()
