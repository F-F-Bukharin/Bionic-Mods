"""Builds app.js.fixed and main_window.js.fixed from the live Bionic bundle using the very same
REVIEWER_TEXT / REVIEWER_V1 constants that kit's bionic.rs carries (parsed from the source, so the two cannot drift).
Reads the live files and the backups; writes only into the archive folder."""
import hashlib, json, re, sys

RS = r"C:/Users/Huntress/.claude/mod-sources/qwen-kit/src/bionic.rs"
ARCH = r"C:/Users/Huntress/.lmstudio/archive/auto-reviewer-fix-2026-12-19/"
B = r"C:/Users/Huntress/AppData/Local/Programs/Bionic/resources/app/.webpack-bionic/"
LIVE_APP, LIVE_WIN = B + "main/app.js", B + "renderer/main_window.js"


def block(src, name):
    m = re.search(r"const " + name + r": &\[\(&str, &str\)\] = &\[(.*?)\n\];", src, re.S)
    assert m, name
    lits = re.findall(r'"((?:[^"\\])*)"', m.group(1))
    assert len(lits) % 2 == 0
    return [(lits[i], lits[i + 1]) for i in range(0, len(lits), 2)]


src = open(RS, encoding="utf-8").read()
TEXT = block(src, "REVIEWER_TEXT")
V1 = block(src, "REVIEWER_V1")
assert len(TEXT) == 4 and len(V1) == 2, (len(TEXT), len(V1))
for a, b in TEXT + V1:
    assert not any(c in a + b for c in "'\"\\\n\r"), a


def enc(s, escaped):
    return s.replace(" ", "\\x20") if escaped else s


def pairs(ps, escaped):
    return [(enc(a, escaped).encode(), enc(b, escaped).encode()) for a, b in ps]


def apply(data, ps, skip_if_present):
    changed = False
    for old, new in ps:
        if skip_if_present and new in data:
            continue
        at = data.find(old)
        if at >= 0:
            data = data[:at] + new + data[at + len(old):]
            changed = True
    return data if changed else None


def update(data, escaped):
    v1_reverted = apply(data, pairs(V1, escaped), False)
    base = v1_reverted if v1_reverted is not None else data
    out = apply(base, pairs(TEXT, escaped), True)
    return out if out is not None else v1_reverted


def remove(data, escaped):
    back = [(n, o) for o, n in pairs(TEXT, escaped)]
    undone = apply(data, back, False)
    base = undone if undone is not None else data
    out = apply(base, pairs(V1, escaped), False)
    return out if out is not None else undone


def sha(b):
    return hashlib.sha256(b).hexdigest()


report = {}
for name, live_path, escaped in (("app.js", LIVE_APP, True), ("main_window.js", LIVE_WIN, False)):
    live = open(live_path, "rb").read()
    fixed = update(live, escaped)
    assert fixed is not None, name
    assert update(fixed, escaped) is None, name + ": not idempotent"
    # undoing the fix and re-applying the v1 wording must give back today's live bytes exactly
    undone = remove(fixed, escaped)
    assert undone is not None
    to_v1 = [(o, n) for n, o in pairs(V1, escaped)]
    v1_again = apply(undone, to_v1, False) if escaped else undone
    if escaped:
        v1_again = apply(v1_again, pairs(TEXT[2:3], escaped), False)
    assert v1_again == live, name + ": undo does not return today's file"
    open(ARCH + name + ".fixed", "wb").write(fixed)
    report[name] = {"before_sha256": sha(live), "before_size": len(live), "fixed_sha256": sha(fixed), "fixed_size": len(fixed)}
    print(name, len(live), "->", len(fixed), "bytes (+%d)" % (len(fixed) - len(live)))

json.dump(report, open(ARCH + "hashes.json", "w"), indent=2)
print(json.dumps(report, indent=2))
