import json, statistics, sys
pre = sys.argv[1]
rows = {}
for l in open("results.jsonl", encoding="utf-8"):
    if l.startswith("{"):
        r = json.loads(l)
        if r["label"].startswith(pre) and "error" not in r:
            rows[r["label"]] = r  # last wins
groups = {}
for lab, r in rows.items():
    groups.setdefault(lab.rsplit("-s", 1)[0], []).append(r)
for g, rs in sorted(groups.items()):
    out = [g, f"n={len(rs)}"]
    for c in ("conc1", "conc2", "conc3", "conc4"):
        if c in rs[0]:
            sl = [r[c]["slot_tps_median"] for r in rs]; cb = [r[c]["comb_median"] for r in rs]
            out.append(f"{c} slot {statistics.median(sl):.1f} [{min(sl):.1f}-{max(sl):.1f}] comb {statistics.median(cb):.1f}")
    out.append(f"cpu {statistics.median(r['cpu_s_per_tok'] for r in rs):.3f}")
    out.append(f"ram_after {statistics.median(r['free_ram_gib_after_load'] for r in rs):.1f} ram_min {min(r['free_ram_gib_min'] for r in rs):.1f}")
    out.append(f"vram {statistics.median(r['vram_after_load_mib'] for r in rs)} peak {max(max(r['vram_peak_mib'].values()) for r in rs)}")
    print(" | ".join(out))
