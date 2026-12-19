"""Wait until the S-1M-q8 result line exists and no llama-server (port 18181) is running.
Exit 0 = clear to start. Exit 2 = the other test seems dead without writing S-1M-q8 (needs a human look)."""
import json, os, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
RES = os.path.join(HERE, "results.jsonl")
PS = ("Get-CimInstance Win32_Process | Where-Object { $_.CommandLine -and ($_.Name -in 'llama-server.exe','python.exe') } | "
      "ForEach-Object { '{0}|{1}|{2}' -f $_.ProcessId,$_.Name,$_.CommandLine }")


def procs():
    out = subprocess.run(["powershell", "-NoProfile", "-Command", PS], capture_output=True, text=True).stdout
    server = [l for l in out.splitlines() if l.startswith(tuple("0123456789")) and "|llama-server.exe|" in l and "18181" in l]
    runner = [l for l in out.splitlines() if "|python.exe|" in l and "bench" in l.lower() and "waitgpu" not in l.lower()]
    return server, runner


def has_label():
    if not os.path.exists(RES):
        return False
    for line in open(RES, encoding="utf-8"):
        try:
            if json.loads(line).get("label") == "S-1M-q8":
                return True
        except ValueError:
            pass
    return False


idle_since = None
last = None
while True:
    server, runner = procs()
    done = has_label()
    state = (done, bool(server), bool(runner))
    if state != last:
        print(time.strftime("%H:%M:%S"), "label S-1M-q8:", done, "| server running:", bool(server), "| bench runner:", bool(runner), flush=True)
        last = state
    if done and not server:
        print("CLEAR", flush=True)
        sys.exit(0)
    if not done and not server and not runner:
        idle_since = idle_since or time.time()
        if time.time() - idle_since > 300:
            print("DEAD: no server, no runner, no S-1M-q8 label for 5 min", flush=True)
            sys.exit(2)
    else:
        idle_since = None
    time.sleep(30)
