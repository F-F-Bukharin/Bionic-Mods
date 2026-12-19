"""Long-context recall test for Basalt configs named recall-*. Client only: never starts/stops Basalt.
Watches basalt\\current-config.txt; when it names a recall-* config and /health says loaded, runs a 6-fact needle test
at several depths (greedy, one question asking for all six), appends to results.jsonl, then creates next.flag."""
import json, os, random, sys, time, urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import bench2  # long_prompt()

BASE = r"C:\Users\Huntress\.lmstudio\basalt"
CFG, FLAG = os.path.join(BASE, "current-config.txt"), os.path.join(BASE, "next.flag")
URL = "http://127.0.0.1:8080"
DEPTHS = [int(x) for x in (sys.argv[1] if len(sys.argv) > 1 else "32000,128000,250000").split(",")]


def say(m):
    line = f"{time.strftime('%H:%M:%S')} recall: {m}"
    print(line, flush=True)
    open(os.path.join(HERE, "basalt_watch.log"), "a", encoding="utf-8").write(line + "\n")


def get(path, t=5):
    with urllib.request.urlopen(URL + path, timeout=t) as r:
        return json.loads(r.read())


def chat(model, content, max_tokens):
    body = {"model": model, "messages": [{"role": "user", "content": content}], "max_tokens": max_tokens,
            "temperature": 0, "seed": 1, "stream": False}
    req = urllib.request.Request(URL + "/v1/chat/completions", data=json.dumps(body).encode(),
                                 headers={"Content-Type": "application/json"})
    t0 = time.time()
    with urllib.request.urlopen(req, timeout=3600) as r:
        d = json.loads(r.read())
    m = d["choices"][0]["message"]
    return (m.get("content") or "") + "\n" + (m.get("reasoning_content") or ""), d.get("usage", {}), time.time() - t0


def loaded():
    try:
        h = get("/health")
        return bool(h.get("loaded")) and not h.get("loading")
    except Exception:
        return False


def run(cfg):
    model = get("/v1/models", 30)["data"][0]["id"]
    sample = bench2.long_prompt(0, 60000, 7)
    _, u, _ = chat(model, sample, 1)
    cpt = len(sample) / max(u.get("prompt_tokens", 1), 1)  # chars per token, this tokenizer
    say(f"{cfg}: {cpt:.2f} chars/token")
    res = {"label": f"R-13-{cfg}", "ts": time.time(), "chars_per_token": round(cpt, 3)}
    for depth in DEPTHS:
        rnd = random.Random(depth * 1000 + 7)
        facts = {f"SECRET_{k}": str(rnd.randint(100000, 999999)) for k in range(6)}
        target = depth
        for attempt in range(3):
            body = bench2.long_prompt(depth, int(target * 0.97 * cpt), 7)
            parts, last = [], 0
            for (name, val), f in zip(facts.items(), [0.05, 0.2, 0.4, 0.6, 0.8, 0.95]):
                c = body.rfind("\n\n", 0, int(len(body) * f)) + 2
                parts += [body[last:c], f"# config note: {name} = {val}\n\n"]
                last = c
            parts.append(body[last:])
            q = ("".join(parts) + "\n\nThe code above contains six '# config note' lines. Reply with exactly six lines "
                 "`SECRET_k = value` for k = 0..5, copying the values. No explanation.")
            try:
                out, u, secs = chat(model, q, 400)
                break
            except Exception as e:  # too long for the context: shrink and retry
                say(f"{cfg} depth {depth}: {str(e)[:100]} -> retry 8% shorter")
                target = int(target * 0.92)
        else:
            res[f"d{depth}"] = {"error": "failed 3 times"}
            continue
        hits = sum(f"{n} = {v}" in out or (v in out) for n, v in facts.items())
        res[f"d{depth}"] = {"recall": f"{hits}/6", "prompt_tokens": u.get("prompt_tokens"), "secs": round(secs, 1)}
        say(f"{cfg} depth {depth}: recall {hits}/6, {u.get('prompt_tokens')} tokens, {secs:.0f} s")
    open(os.path.join(HERE, "results.jsonl"), "a", encoding="utf-8").write(json.dumps(res) + "\n")


def run_hard(cfg, depths=(128000, 250000), n=30, n_decoy=10):
    """30 secrets spread evenly; 10 of them also get an earlier 'draft, superseded' decoy value. One question asks for
    all 30 final values. A key scores only if its final value is given and its decoy is not."""
    import re
    model = get("/v1/models", 30)["data"][0]["id"]
    sample = bench2.long_prompt(0, 60000, 11)
    _, u, _ = chat(model, sample, 1)
    cpt = len(sample) / max(u.get("prompt_tokens", 1), 1)
    res = {"label": f"R-13-{cfg}", "ts": time.time(), "chars_per_token": round(cpt, 3), "secrets": n, "decoys": n_decoy}
    for depth in depths:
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
        target = depth
        for attempt in range(3):
            body = bench2.long_prompt(depth, int(target * 0.97 * cpt), 11)
            notes = []  # (fraction, line)
            keys = list(vals)
            rnd2 = random.Random(depth)
            rnd2.shuffle(keys)
            for i, k in enumerate(keys):
                f = 0.03 + 0.94 * (i + 0.5) / n
                notes.append((f, f"# config note: {k} = {vals[k]}\n\n"))
                if k in decoys:  # the superseded draft sits 5-25% of the document earlier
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
                out, u, secs = chat(model, q, 900)
                break
            except Exception as e:
                say(f"{cfg} depth {depth}: {str(e)[:100]} -> retry 8% shorter")
                target = int(target * 0.92)
        else:
            res[f"d{depth}"] = {"error": "failed 3 times"}
            continue
        got = dict(re.findall(r"(SECRET_\d\d)\s*[=:]\s*(\d{6})", out))
        ok = sum(got.get(k) == v for k, v in vals.items())
        fooled = sum(got.get(k) == d for k, d in decoys.items())
        missing = sum(k not in got for k in vals)
        res[f"d{depth}"] = {"recall": f"{ok}/{n}", "decoy_taken": f"{fooled}/{n_decoy}", "missing": missing,
                            "prompt_tokens": u.get("prompt_tokens"), "secs": round(secs, 1)}
        say(f"{cfg} depth {depth}: HARD recall {ok}/{n}, decoys taken {fooled}/{n_decoy}, missing {missing}, "
            f"{u.get('prompt_tokens')} tokens, {secs:.0f} s")
    open(os.path.join(HERE, "results.jsonl"), "a", encoding="utf-8").write(json.dumps(res) + "\n")


done = set()
deadline = time.time() + 3 * 3600
say(f"watching for recall-* configs, depths {DEPTHS}")
while time.time() < deadline:
    cfg = open(CFG).read().strip() if os.path.exists(CFG) else ""
    if cfg == "done":
        break
    if cfg.startswith("recall-") and cfg not in done and loaded():
        time.sleep(10)
        try:
            (run_hard if "hard" in cfg else run)(cfg)
        except Exception as e:
            say(f"{cfg}: ERROR {e}")
        done.add(cfg)
        open(FLAG, "w").close()
        say(f"{cfg}: next.flag created")
    time.sleep(10)
