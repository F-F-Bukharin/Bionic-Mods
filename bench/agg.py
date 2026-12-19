"""Aggregate R- results: per-start medians, overall (pooled) median, start-to-start spread, A-vs-B verdicts.
usage: python agg.py [SET ...]   e.g. python agg.py 1a 1b 1c 2 3a 3b   (default: all found)"""
import collections, json, os, re, statistics, sys

HERE = os.path.dirname(os.path.abspath(__file__))
excl = set()
if os.path.exists(os.path.join(HERE, "exclude.txt")):
    excl = {l.strip() for l in open(os.path.join(HERE, "exclude.txt")) if l.strip()}
rows = {}
for line in open(os.path.join(HERE, "results.jsonl"), encoding="utf-8"):
    r = json.loads(line)
    if r.get("label", "").startswith("R-") and r.get("harness") == "bench2":
        if r["label"] not in excl:
            rows[r["label"]] = r  # last one per label wins

groups = collections.OrderedDict()  # (set, tag) -> [(start, result)]
for lab, r in rows.items():
    m = re.match(r"R-(\w+?)-([\w]+?)-s(\d+)$", lab)
    if m:
        groups.setdefault((m.group(1), m.group(2)), []).append((int(m.group(3)), r))
    elif lab == "R-1c-final":
        groups.setdefault(("1c", "final"), []).append((1, r))


def f(x, d=1):
    return "-" if x is None else f"{x:.{d}f}"


def paired(startsA, startsB, lvl, kind):
    """Per-round ratios B/A using start i of each config (rounds share the same system state)."""
    ma, _, _ = level_vals(startsA, lvl, kind)
    mb, _, _ = level_vals(startsB, lvl, kind)
    return [b / a for a, b in zip(ma, mb) if a and b]


def level_vals(starts, lvl, kind):
    """-> per-start medians, pooled values. kind: slot | comb"""
    meds, pooled, errs = [], [], []
    for s, r in sorted(starts):
        if r.get("error"):
            errs.append(f"s{s}:{r['error'][:60]}")
        L = r.get(lvl)
        if not L:
            meds.append(None); continue
        vals = [x for rp in L["reps"] for x in rp["tps"]] if kind == "slot" else [rp["comb"] for rp in L["reps"]]
        meds.append(statistics.median(vals)); pooled += vals
    return meds, pooled, errs


def table(setname, lvl, kind):
    cfgs = [(t, st) for (s, t), st in groups.items() if s == setname]
    if not any(lvl in r for _, st in cfgs for _, r in st):
        return
    print(f"\n== {setname} {lvl} {'per-slot decode tok/s' if kind == 'slot' else 'combined tok/s'} ==")
    summ = {}
    for tag, st in cfgs:
        meds, pooled, errs = level_vals(st, lvl, kind)
        good = [m for m in meds if m is not None]
        if not good:
            print(f"  {tag:8s} no data {errs}")
            continue
        om = statistics.median(pooled)
        summ[tag] = (good, om)
        print(f"  {tag:8s} starts={[f(m) for m in meds]} overall_median={f(om)} range={f(max(good) - min(good))} ({(max(good) - min(good)) / om * 100:.1f}%) n_req={len(pooled)} {errs or ''}")
    tags = list(summ) if setname != "6" else []  # sets 6/7: no A-vs-B verdict
    for t in tags[1:]:
        base = tags[0]
        (ga, oa), (gb, ob) = summ[base], summ[t]
        sep = min(gb) > max(ga) or min(ga) > max(gb)
        spread = max(max(ga) - min(ga), max(gb) - min(gb))
        cfg = dict(cfgs)
        pr = paired(cfg[base], cfg[t], lvl, kind)
        if pr:
            print(f"  {t} vs {base} paired per-round ratios: {[round(x, 3) for x in pr]} (min {min(pr):.3f} / median {statistics.median(pr):.3f} / max {max(pr):.3f})")
        print(f"  {t} vs {base}: {(ob - oa) / oa * 100:+.1f}%  |delta|={abs(ob - oa):.1f} vs start-range {spread:.1f} -> "
              f"{'EXCEEDS spread' if abs(ob - oa) > spread else 'within spread'}; start ranges {'do not overlap' if sep else 'overlap'}")


def deep_table(setname):
    cfgs = [(t, st) for (s, t), st in groups.items() if s == setname]
    keys = sorted({k for _, st in cfgs for _, r in st for k in r if k.startswith("deep") and isinstance(r[k], dict)}, key=lambda k: int(k[4:]))
    for k in keys:
        print(f"\n== {setname} {k} decode tok/s (generation of ~512-768 tokens after the long prompt) ==")
        summ = {}
        for tag, st in cfgs:
            meds, pooled, info = [], [], []
            for sn, r in sorted(st):
                d = r.get(k)
                if not d:
                    meds.append(None); continue
                meds.append(d["tps_median"]); pooled += [q["tps"] for q in d["reqs"]]
                acc = r.get("draft", {}).get(k, {}).get("accept_mean")
                info.append(f"s{sn}[{d['mode']}] prompt_n={d['prompt_total']} gen={[q['n'] for q in d['reqs']]} "
                            f"prefill={d.get('prefill_s', '-')}s@{d.get('prefill_tps', '-')}t/s restore={d.get('restore_s', '-')}s "
                            f"measured_pp_n={[q['pp_n'] for q in d['reqs']]} accept={acc}" + (" RESTORE_FAILED" if d.get("restore_failed") else "")
                            + (" CACHE_MISS" if d.get("cache_miss") else ""))
            good = [m for m in meds if m is not None]
            if not good:
                continue
            om = statistics.median(pooled)
            summ[tag] = (good, om)
            print(f"  {tag:8s} starts={[f(m, 2) for m in meds]} overall_median={f(om, 2)} range={f(max(good) - min(good), 2)}")
            for i in info:
                print("      " + i)
        tags = list(summ)
        for t in tags[1:]:
            (ga, oa), (gb, ob) = summ[tags[0]], summ[t]
            spread = max(max(ga) - min(ga), max(gb) - min(gb))
            print(f"  {t} vs {tags[0]}: {(ob - oa) / oa * 100:+.1f}%  |delta|={abs(ob - oa):.1f} vs start-range {spread:.1f} -> "
                  f"{'EXCEEDS spread' if abs(ob - oa) > spread else 'within spread'}")


def growth(setname):
    """Per config: combined tok/s per level (median over starts) and where it stops growing (<5% gain over the previous level)."""
    for (s_, tag), st in groups.items():
        if s_ != setname:
            continue
        lv = sorted({int(k[4:]) for _, r in st for k in r if re.fullmatch(r"conc\d+", k)})
        comb = {}
        for n in lv:
            vals = [r[f"conc{n}"]["comb_median"] for _, r in st if f"conc{n}" in r]
            slot = [r[f"conc{n}"]["slot_tps_median"] for _, r in st if f"conc{n}" in r]
            if vals:
                comb[n] = (statistics.median(vals), statistics.median(slot))
        if len(comb) < 2:
            continue
        print(f"\n== {setname}/{tag}: combined vs per-stream tok/s by level ==")
        prev, knee = None, None
        for n, (c, sl) in comb.items():
            note = ""
            if prev is not None and c < 1.05 * prev[1] and knee is None:
                knee = prev[0]
                note = "  <- <5% gain over previous level"
            print(f"  conc {n:2d}: combined {c:7.1f}  per-stream {sl:6.1f}{note}")
            prev = (n, c)
        print(f"  combined stops growing after conc {knee}" if knee else "  combined still growing at the top level")


def shared_table():
    ref = next((r for r in rows.values() if r["label"] == "S-512k-q8"), None)
    base = None
    for line in open(os.path.join(HERE, "results.jsonl"), encoding="utf-8"):
        r = json.loads(line)
        if r.get("label") == "S-512k-q8":
            base = r.get("depth500000")
    for lab, r in rows.items():
        sh = r.get("shared")
        if not sh:
            continue
        print(f"\n== {lab}: 16 agents x ~{statistics.mean(sh['snippet_tokens']):.0f}-token snippets = {sh['total_prompt_tokens']} prompt tokens ==")
        for i, x in enumerate(sh["reps"]):
            print(f"  rep{i + 1}: wall {x['wall_s']} s  aggregate prefill {x['agg_prefill_tps']} tok/s  per-request prefill median {statistics.median(x['pp_tps_each']):.0f} tok/s"
                  f" (prefill s: min {min(x['pp_s_each'])} max {max(x['pp_s_each'])})  decode per-stream median {statistics.median(x['tps_each']):.1f} tok/s"
                  f"  combined decode {x['decode_comb_wall']} tok/s (sum of per-stream {x['decode_sum_slot_tps']})  gen {x['n_each']}")
        print(f"  VRAM after: {sh.get('gpu_after', {}).get('mem_mib')} MiB; load {r.get('load_s')} s; priv {r.get('priv_gib')} GiB")
        if base:
            print(f"  single-agent reference S-512k-q8: {base['prompt_n']} tokens in {base['ttft_s']} s ({base['pp_tps']} tok/s), then decode {base['tg_tps']} tok/s")
            print(f"  speedup of reading: {base['ttft_s'] / sh['wall_median_s']:.1f}x wall (median of reps, incl. the 256-token answers)")


def extras(setname):
    for (s, t), st in groups.items():
        if s != setname:
            continue
        for sn, r in sorted(st):
            bits = [f"load={r.get('load_s')}s", f"priv={r.get('priv_gib')}GiB", f"peak_priv={r.get('peak_priv_gib')}", f"ws={r.get('ws_gib')}",
                    f"free_before={r.get('free_ram_gib_before')}", f"foreign_llama={r.get('foreign_llama')}", f"vram={r.get('gpu', {}).get('mem_mib')}MiB",
                    f"gpu={r.get('gpu', {}).get('sm_mhz')}MHz/{r.get('gpu', {}).get('temp_c')}C", f"cpu_s/tok={r.get('cpu_s_per_tok')}"]
            d = r.get("draft", {})
            for k in ("conc1", "conc4", "conc3"):
                if k in d:
                    bits.append(f"accept_{k}={d[k]['accept_mean']}(len {d[k]['mean_len']})")
            if "mismatch" in d:
                bits.append("accept:" + d["mismatch"])
            for k, v in r.items():
                if k.startswith("depth") and isinstance(v, dict):
                    bits.append(f"{k}: n={v['prompt_n']} prefill {v['pp_tps']} t/s, decode {v['tg_tps']}")
                if k.startswith("meme_speed_tps_median"):
                    bits.append(f"meme_decode_median={v}")
                if k.startswith("needle"):
                    bits.append(f"{k}={v['recall']} pf={v['prefill_s']}s")
            if r.get("error"):
                bits.append("ERROR " + r["error"][:80])
            bits.append(f"mode={r.get('prompt_mode')}")
            print(f"  {r['label']}: " + " ".join(map(str, bits)))


for setname in (sys.argv[1:] or sorted({s for s, _ in groups})):
    print(f"\n######## SET {setname}")
    lvls = sorted({k for (s_, _), st in groups.items() if s_ == setname for _, r in st for k in r if re.fullmatch(r"conc\d+", k)}, key=lambda k: int(k[4:]))
    for lvl in lvls:
        table(setname, lvl, "slot")
        if lvl != "conc1":
            table(setname, lvl, "comb")
    deep_table(setname)
    if setname in ("6", "7"):
        growth(setname)
    if setname == "8":
        shared_table()
    extras(setname)
