"""Proves server_lite.py (stdlib) behaves like server.py (FastMCP), and measures the startup cost of both.

  python test_lite.py            equivalence suite (old server.py on the venv python vs server_lite.py on the venv
                                 python and on the base python); exit code = number of failed checks
  python test_lite.py --bench 5  startup cost, old vs new interleaved, N rounds (Windows job object: all processes)

Offline: the reviewer is REVIEWER=user, or a stub `claude` (CLAUDE_PATH) that logs the exact prompt it was given,
so the prompts sent to Claude are compared too. Runs at below-normal priority.
"""
import ctypes
import json
import os
import queue
import re
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from ctypes import wintypes as w
from pathlib import Path

HERE = Path(__file__).resolve().parent
VENV_PY = HERE.parent / "aseprite-mcp" / "aseprite-mcp-main" / ".venv" / "Scripts" / "python.exe"
BASE_PY = None
for line in (VENV_PY.parent.parent / "pyvenv.cfg").read_text().splitlines():
    if line.startswith("home") and (Path(line.split("=", 1)[1].strip()) / "python.exe").exists():
        BASE_PY = Path(line.split("=", 1)[1].strip()) / "python.exe"
OLD, NEW = HERE / "server.py", HERE / "server_lite.py"
BELOW_NORMAL, NO_WINDOW, SUSPENDED = 0x4000, 0x08000000, 0x4

STUB = r'''import json, os, sys, time
prompt = sys.stdin.buffer.read().decode("utf-8", "replace")
with open(os.environ["STUB_LOG"], "a", encoding="utf-8") as f:
    f.write(json.dumps({"argv": sys.argv[1:], "prompt": prompt}) + "\n")
if "SLOWTEST" in prompt:
    time.sleep(3)
if "NOVERDICT" in prompt:
    print(json.dumps({"result": "I decline", "is_error": False}))
elif "ERRORTEST" in prompt:
    print(json.dumps({"result": "boom", "is_error": True}))
else:
    best = "B" if "=== Candidate B ===" in prompt else "A"
    v = {"best": best, "verdict": "FIX", "fixes": ["do x", "do y"]} if "FIXME" in prompt else {"best": best, "verdict": "PASS"}
    print(json.dumps({"result": json.dumps(v), "is_error": False}))
'''


class Server:
    """A server child process speaking line-delimited JSON-RPC."""

    def __init__(self, py, script, env=None):
        self.err = tempfile.TemporaryFile()
        self.p = subprocess.Popen([str(py), str(script)], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.err,
                                  env={**os.environ, **(env or {})}, creationflags=BELOW_NORMAL | NO_WINDOW)
        self.q = queue.Queue()
        threading.Thread(target=lambda: [self.q.put(x) for x in self.p.stdout], daemon=True).start()
        self.n = 0

    def send(self, method, params=None, note=False):
        msg = {"jsonrpc": "2.0", "method": method}
        if params is not None:
            msg["params"] = params
        if not note:
            self.n += 1
            msg["id"] = self.n
        self.p.stdin.write((json.dumps(msg) + "\n").encode())
        self.p.stdin.flush()
        return self.n

    def recv(self, timeout=60):
        try:
            return self.q.get(timeout=timeout).rstrip(b"\r\n")
        except queue.Empty:
            return None

    def rpc(self, method, params=None, timeout=60):
        self.send(method, params)
        return self.recv(timeout)

    def start(self, version="2025-03-26"):
        raw = self.rpc("initialize", {"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "t", "version": "1"}})
        self.send("notifications/initialized", note=True)
        return raw

    def call(self, args, name="review_work"):
        raw = self.rpc("tools/call", {"name": name, "arguments": args})
        return json.loads(raw)["result"] if raw else None

    def close(self, wait=8):
        """Close stdin (EOF); returns (seconds to exit, returncode), or (None, None) if it had to be killed."""
        t = time.perf_counter()
        self.p.stdin.close()
        try:
            rc = self.p.wait(wait)
            return time.perf_counter() - t, rc
        except subprocess.TimeoutExpired:
            self.p.kill()
            self.p.wait()
            return None, None


def norm(text):
    return re.sub(r"(Claude review \d+/\d+), \d+s", r"\1, Ns", text)


def fixtures(tmp):
    f = {k: tmp / k for k in ("f1.py", "f2.py", "f2.py.bak", "f3.txt", "img.png", "big.txt", "utf8.txt")}
    f["f1.py"].write_text("def a():\n    return 1\n")
    f["f2.py.bak"].write_text("x = 1\ny = 2\nprint(x + y)\n")
    f["f2.py"].write_text("x = 1\ny = 3\nprint(x + y)\n")
    f["f3.txt"].write_text("alternative version\n")
    f["img.png"].write_bytes(b"\x89PNG\r\n\x1a\n" + bytes(64))
    f["big.txt"].write_text("line of text\n" * 3000)
    f["utf8.txt"].write_text("héllo 日本語 ☃ \U0001f600\n", encoding="utf-8")
    return {k: str(v) for k, v in f.items()}


def tool_calls(f, mode):
    """(label, arguments) pairs run in order on one server; the ledger makes order part of the test."""
    if mode == "user":
        return [("user", dict(task="U1", goal="g", files=[f["f1.py"]])), ("user-missing", dict(task="U2", goal="g", files=["nope.py"])),
                ("user-nofiles", dict(task="U3", goal="g", files=[])), ("user-utf8", dict(task="U4", goal="gé", files=[f["utf8.txt"]]))]
    if mode == "noclaude":
        return [("noclaude", dict(task="N1", goal="g", files=[f["f1.py"]]))]
    return [
        ("pass", dict(task="S1", goal="g", files=[f["f1.py"]])),
        ("fix+bak", dict(task="S2", goal="g", files=[f["f2.py"]], kind="mod", notes="FIXME")),
        ("fix again (same task, other case)", dict(task=" s2 ", goal="g", files=[f["f2.py"]], kind="mod", notes="FIXME")),
        ("limit", dict(task="S2", goal="g", files=[f["f2.py"]])),
        ("alternatives", dict(task="S3", goal="g", files=[f["f1.py"]], kind="text", alternatives=[f["f3.txt"], f["f2.py"], f["f1.py"], f["f3.txt"]])),
        ("image", dict(task="S4", goal="g", files=[f["img.png"]], kind="other")),
        ("unknown kind", dict(task="S5", goal="g", files=[f["f1.py"]], kind="weird", alternatives=None)),
        ("missing file", dict(task="S6", goal="g", files=["nope.py"])),
        ("big file", dict(task="S7", goal="g", files=[f["big.txt"]])),
        ("no verdict", dict(task="S8", goal="g", files=[f["f1.py"]], notes="NOVERDICT")),
        ("claude error", dict(task="S9", goal="g", files=[f["f1.py"]], notes="ERRORTEST")),
        ("utf8", dict(task="S10", goal="gé", files=[f["utf8.txt"]], notes="héllo 日本語")),
    ]


def run_mode(label, py, script, mode, tmp, stub, f):
    """Everything one server says in one reviewer mode: raw protocol lines, tool results, and the prompts sent to Claude."""
    log = tmp / f"stub-{label}-{mode}.jsonl"
    env = {"REVIEWER": "user" if mode == "user" else "auto", "MAX_REVIEWS": "2", "STUB_LOG": str(log),
           "CLAUDE_PATH": str(tmp / "nonexistent" / "claude.exe") if mode == "noclaude" else str(stub)}
    s = Server(py, script, env)
    out = {"init": s.start(), "list": s.rpc("tools/list"), "calls": {}}
    for name, args in tool_calls(f, mode):
        r = s.call(args)
        out["calls"][name] = (r["isError"], norm(r["content"][0]["text"])) if r else None
    if mode == "user":
        out["extra"] = {k: s.rpc(k) for k in ("ping", "resources/list", "resources/templates/list", "prompts/list")}
        out["unknown tool"] = s.call({}, name="nope")
        for name, args in (("no args", {}), ("wrong type", dict(task=5, goal="g", files=[])), ("files not list", dict(task="x", goal="g", files="a"))):
            r = s.call(args)
            out[name] = (r["isError"], r["content"][0]["text"].startswith("Error executing tool review_work: ")) if r else None
        out["init versions"] = []
        for v in ("2024-11-05", "1999-01-01"):
            t = Server(py, script, env)
            out["init versions"].append(json.loads(t.start(v))["result"]["protocolVersion"])
            t.close(3)
    s.close(3)
    out["prompts"] = [json.loads(x) for x in log.read_text(encoding="utf-8").splitlines()] if log.exists() else []
    return out


def lite_only(py, script, tmp, stub, f):
    """Behaviour the old server cannot show (it dies on an unknown method) or must not be compared on."""
    r = {}
    s = Server(py, script, {"REVIEWER": "user"})
    s.start()
    s.send("notifications/cancelled", {"requestId": 9}, note=True)
    s.send("some/notification", note=True)
    n = s.send("ping")
    line = json.loads(s.recv())
    r["notifications get no reply"] = line["id"] == n
    line = json.loads(s.rpc("nope/unknown"))
    r["unknown method -> -32601"] = line.get("error", {}).get("code") == -32601 and line["id"] == s.n
    s.p.stdin.write(b"this is not json\n\n")
    s.p.stdin.flush()
    line = json.loads(s.rpc("ping"))  # FastMCP drops a line it cannot parse: the next reply is the ping's
    r["bad json gets no reply (as FastMCP)"] = line["id"] == s.n
    r["alive after errors"] = line["result"] == {}
    line = json.loads(s.rpc("tools/call", {"name": "review_work", "arguments": {"task": "PJ", "goal": "g", "files": "[\"a.py\"]", "alternatives": "null"}}))
    r["JSON-string arguments parsed (as FastMCP pre_parse_json)"] = not line["result"]["isError"]
    t, rc = s.close()
    r["clean exit on EOF (rc 0)"] = rc == 0
    r["stdout stayed pure JSON-RPC"] = True  # every line above parsed as JSON
    s = Server(py, script, {"REVIEWER": "auto", "CLAUDE_PATH": str(stub), "STUB_LOG": str(tmp / "stub-slow.jsonl"), "MAX_REVIEWS": "3"})
    s.start()
    t = time.perf_counter()
    s.send("tools/call", {"name": "review_work", "arguments": dict(task="SL", goal="g", files=[f["f1.py"]], notes="SLOWTEST")})
    time.sleep(0.4)
    s.send("ping")
    first = json.loads(s.recv(10))
    t_ping = time.perf_counter() - t
    second = json.loads(s.recv(30))
    r["ping answered during a slow review"] = first["result"] == {} and "PASS" in second["result"]["content"][0]["text"] and t_ping < 2.5
    s.send("tools/call", {"name": "review_work", "arguments": dict(task="SL2", goal="g", files=[f["f1.py"]], notes="SLOWTEST")})
    s.p.stdin.close()  # EOF while a review is running: it still answers, then exits 0
    last = s.recv(30)
    r["EOF mid-review: still answers"] = last is not None and b"PASS" in last
    r["EOF mid-review: exits 0"] = s.p.wait(30) == 0
    return r


def equivalence():
    checks = []

    def check(name, ok, detail=""):
        checks.append((name, bool(ok), detail))

    with tempfile.TemporaryDirectory() as d:
        tmp = Path(d)
        (tmp / "stub.py").write_text(STUB)
        stub = tmp / "claude.cmd"
        stub.write_text(f'@"{BASE_PY or sys.executable}" "{tmp / "stub.py"}" %*\r\n')
        f = fixtures(tmp)
        servers = [("old", VENV_PY, OLD), ("lite-venv", VENV_PY, NEW)] + ([("lite-base", BASE_PY, NEW)] if BASE_PY else [])
        for mode in ("user", "auto", "noclaude"):
            res = {lab: run_mode(lab, py, sc, mode, tmp, stub, f) for lab, py, sc in servers}
            old = res["old"]
            for lab, _, _ in servers[1:]:
                new = res[lab]
                tag = f"[{mode}] {lab}"
                check(f"{tag}: initialize result byte-identical", new["init"] == old["init"], f"{old['init']!r} vs {new['init']!r}")
                a, b = json.loads(old["list"])["result"]["tools"], json.loads(new["list"])["result"]["tools"]
                check(f"{tag}: tools/list json.dumps(sort_keys) identical", json.dumps(a, sort_keys=True) == json.dumps(b, sort_keys=True))
                check(f"{tag}: tools/list raw line byte-identical", new["list"] == old["list"])
                for k in old["calls"]:
                    check(f"{tag}: call '{k}'", old["calls"][k] is not None and new["calls"][k] == old["calls"][k],
                          f"{old['calls'][k]!r} vs {new['calls'][k]!r}")
                check(f"{tag}: prompts sent to Claude identical ({len(old['prompts'])})", new["prompts"] == old["prompts"] and (mode != "auto" or old["prompts"]))
                for k in ("extra", "init versions", "no args", "wrong type", "files not list"):
                    if k in old:
                        check(f"{tag}: {k}", new[k] == old[k], f"{old[k]!r} vs {new[k]!r}")
                if "unknown tool" in old:
                    check(f"{tag}: unknown tool", new["unknown tool"] == old["unknown tool"])
        for lab, py, sc in servers[1:]:
            for k, v in lite_only(py, sc, tmp, stub, f).items():
                check(f"[lite only] {lab}: {k}", v)
        s = Server(VENV_PY, OLD, {"REVIEWER": "user"})
        s.start()
        t, rc = s.close(8)
        print(f"info: old server.py on EOF: {'exited rc=%s after %.1fs' % (rc, t) if t is not None else 'did not exit within 8 s (killed)'}")
    bad = [c for c in checks if not c[1]]
    for name, ok, detail in checks:
        print(("PASS  " if ok else "FAIL  ") + name + ("" if ok else f"   {detail[:300]}"))
    print(f"\n{len(checks) - len(bad)}/{len(checks)} checks passed")
    return len(bad)


# ---- startup cost: spawn, initialize, tools/list, EOF; every process counted through a job object ----

k32 = ctypes.WinDLL("kernel32", use_last_error=True)
psapi, ntdll = ctypes.WinDLL("psapi"), ctypes.WinDLL("ntdll")
for fn, argt in ((k32.AssignProcessToJobObject, [w.HANDLE, w.HANDLE]), (k32.TerminateJobObject, [w.HANDLE, w.UINT]),
                 (k32.CloseHandle, [w.HANDLE]), (k32.QueryInformationJobObject, [w.HANDLE, ctypes.c_int, ctypes.c_void_p, w.DWORD, ctypes.c_void_p]),
                 (k32.OpenProcess, [w.DWORD, w.BOOL, w.DWORD]), (ntdll.NtResumeProcess, [w.HANDLE]),
                 (psapi.GetProcessMemoryInfo, [w.HANDLE, ctypes.c_void_p, w.DWORD])):
    fn.argtypes = argt
k32.CreateJobObjectW.restype = k32.OpenProcess.restype = w.HANDLE


class ACCT(ctypes.Structure):
    _fields_ = [("user", ctypes.c_int64), ("kernel", ctypes.c_int64), ("pu", ctypes.c_int64), ("pk", ctypes.c_int64),
                ("faults", w.DWORD), ("total", w.DWORD), ("active", w.DWORD), ("terminated", w.DWORD)]


class EXT(ctypes.Structure):  # JOBOBJECT_EXTENDED_LIMIT_INFORMATION (x64): peak committed memory of the whole job
    _fields_ = [("basic", ctypes.c_byte * 64), ("io", ctypes.c_ulonglong * 6), ("pm", ctypes.c_size_t), ("jm", ctypes.c_size_t),
                ("peak_proc", ctypes.c_size_t), ("peak_job", ctypes.c_size_t)]


class PMC(ctypes.Structure):  # PROCESS_MEMORY_COUNTERS_EX
    _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [(n, ctypes.c_size_t) for n in ("peak_ws", "ws", "qpp", "qp", "qnpp", "qnp", "pagefile", "peak_pagefile", "private")]


def job_cpu(job):
    a = ACCT()
    k32.QueryInformationJobObject(job, 1, ctypes.byref(a), ctypes.sizeof(a), None)
    return (a.user + a.kernel) / 1e7, a.total


def job_private_mib(job):
    """Sum of private (committed) bytes of the processes alive in the job now."""
    buf = (ctypes.c_ulonglong * 64)()  # JOBOBJECT_BASIC_PROCESS_ID_LIST: two DWORD counts, then pointer-sized pids
    k32.QueryInformationJobObject(job, 3, buf, ctypes.sizeof(buf), None)
    total = 0
    for pid in buf[1:1 + (buf[0] >> 32)]:
        h = k32.OpenProcess(0x0410, False, pid)
        m = PMC(cb=ctypes.sizeof(PMC))
        if h and psapi.GetProcessMemoryInfo(h, ctypes.byref(m), m.cb):
            total += m.private
        k32.CloseHandle(h)
    return total / 2**20


def session(py, args):
    job = k32.CreateJobObjectW(None, None)
    t0 = time.perf_counter()
    p = subprocess.Popen([str(py), *args], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                         env={**os.environ, "REVIEWER": "user"}, creationflags=BELOW_NORMAL | NO_WINDOW | SUSPENDED)
    h = k32.OpenProcess(0x1F0FFF, False, p.pid)
    if not k32.AssignProcessToJobObject(job, h):
        raise OSError(f"job assign failed ({ctypes.get_last_error()})")
    ntdll.NtResumeProcess(h)
    server = len(args) == 1
    msgs = ('{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"b","version":"1"}}}\n',
            '{"jsonrpc":"2.0","method":"notifications/initialized"}\n', '{"jsonrpc":"2.0","id":2,"method":"tools/list"}\n') if server else ()
    for m in msgs:  # a server: handshake, then it idles; the floor script just prints one line
        p.stdin.write(m.encode())
        p.stdin.flush()
        if '"id":' in m and not p.stdout.readline():
            raise OSError("server closed stdout")
    if not server:
        p.stdout.readline()
    ready = time.perf_counter() - t0
    cpu_ready, _ = job_cpu(job)
    idle = job_private_mib(job)
    call_ms = cpu_call = idle_call = 0
    if server:  # first tool call (REVIEWER=user, so no Claude is spawned): what the lazy load of server.py costs
        c0, t2 = job_cpu(job)[0], time.perf_counter()
        call = {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "review_work", "arguments": {"task": "b", "goal": "g", "files": [__file__]}}}
        p.stdin.write((json.dumps(call) + "\n").encode())
        p.stdin.flush()
        if b"No automatic reviewer" not in p.stdout.readline():
            raise OSError("unexpected tools/call answer")
        call_ms, cpu_call, idle_call = (time.perf_counter() - t2) * 1000, job_cpu(job)[0] - c0, job_private_mib(job)
    p.stdin.close()
    t1 = time.perf_counter()
    try:
        p.wait(3)
        eof = time.perf_counter() - t1
    except subprocess.TimeoutExpired:
        eof = None
        k32.TerminateJobObject(job, 1)
        p.wait()
    time.sleep(0.05)
    cpu, nproc = job_cpu(job)
    e = EXT()
    k32.QueryInformationJobObject(job, 9, ctypes.byref(e), ctypes.sizeof(e), None)
    k32.CloseHandle(h)
    k32.CloseHandle(job)
    return dict(ready=ready, cpu_ready=cpu_ready, cpu=cpu, peak=e.peak_job / 2**20, idle=idle, nproc=nproc, eof=eof,
                call_ms=call_ms, cpu_call=cpu_call, idle_call=idle_call)


def bench(rounds):
    k32.SetPriorityClass(k32.GetCurrentProcess(), BELOW_NORMAL)
    cfgs = [("python floor (venv, no imports)", VENV_PY, ["-c", "import sys;print(1,flush=True);sys.stdin.read()"]), ("OLD server.py (venv py)", VENV_PY, [str(OLD)]),
            ("NEW server_lite.py (venv py)", VENV_PY, [str(NEW)])] + ([("NEW server_lite.py (base py)", BASE_PY, [str(NEW)])] if BASE_PY else [])
    rows = {c[0]: [] for c in cfgs}
    for r in range(rounds + 1):  # round 0 warms the disk cache and is dropped
        for name, py, args in cfgs:
            x = session(py, args)
            if r:
                rows[name].append(x)
    print(f"{rounds} rounds, interleaved, below-normal priority. ready = spawn -> tools/list answered. CPU = user+kernel of every process in the job.")
    print(f"{'config':32} {'ready ms':>14} {'CPU@ready s':>13} {'CPU total s':>13} {'peak commit MiB':>16} {'idle private MiB':>17} {'procs':>5}  EOF exit")
    def col(rs, k, fmt, scale=1):
        v = [x[k] * scale for x in rs]
        return f"{fmt % statistics.mean(v)}/{fmt % max(v)}"

    for name, rs in rows.items():
        eof = [x["eof"] for x in rs]
        eof_s = "never (killed)" if None in eof else f"{statistics.mean(eof) * 1000:.0f} ms"
        print(f"{name:32} {col(rs, 'ready', '%.0f', 1000):>14} {col(rs, 'cpu_ready', '%.2f'):>13} {col(rs, 'cpu', '%.2f'):>13} "
              f"{col(rs, 'peak', '%.1f'):>16} {col(rs, 'idle', '%.1f'):>17} {rs[0]['nproc']:>5}  {eof_s}")
    print("cells are mean/worst (max) over the rounds. peak commit includes the first tool call below.")
    print("first tools/call (REVIEWER=user, no Claude spawned):")
    for name, rs in rows.items():
        if rs[0]["call_ms"]:
            print(f"{name:32} {col(rs, 'call_ms', '%.0f'):>10} ms  +{col(rs, 'cpu_call', '%.2f')} s CPU   private after {col(rs, 'idle_call', '%.1f')} MiB")


if __name__ == "__main__":
    if "--bench" in sys.argv:
        bench(int(sys.argv[sys.argv.index("--bench") + 1]))
    else:
        k32.SetPriorityClass(k32.GetCurrentProcess(), BELOW_NORMAL)
        sys.exit(equivalence())
