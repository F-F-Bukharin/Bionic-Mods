"""Load diagnostic: start a llama-server (mine), wait up to N s for /health, print the load time and key log lines, kill it."""
import os, subprocess, sys, time, urllib.request
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bench2
build, limit, label = sys.argv[1], int(sys.argv[2]), sys.argv[3]
extra = sys.argv[sys.argv.index("--") + 1:]
bdir, vdir = bench2.BUILDS[build]
exe = os.path.join(bench2.LMS, "extensions", "backends", bdir, "llama-server.exe")
env = dict(os.environ)
env["PATH"] = os.path.join(bench2.LMS, "extensions", "backends", "vendor", vdir) + ";" + os.path.dirname(exe) + ";" + env["PATH"]
logp = os.path.join(os.path.dirname(os.path.abspath(__file__)), f"log-{label}.txt")
f = open(logp, "w", encoding="utf-8")
p = subprocess.Popen([exe, "-m", bench2.MODEL, "--host", "127.0.0.1", "--port", "18181", "--no-webui", "-np", "1"] + extra, env=env, stdout=f, stderr=subprocess.STDOUT)
t0 = time.time(); ok = False
while time.time() - t0 < limit and p.poll() is None:
    try:
        if bench2.http("http://127.0.0.1:18181", "/health", timeout=3).get("status") == "ok":
            ok = True; break
    except Exception:
        pass
    time.sleep(2)
print(f"{label}: loaded={ok} after {time.time() - t0:.0f}s exited={p.poll()}")
p.terminate()
try:
    p.wait(20)
except Exception:
    p.kill()
f.close()
for l in open(logp, encoding="utf-8", errors="replace"):
    if any(k in l.lower() for k in ("nextn", "mtp", "fit", "error", "failed")):
        print("  ", l.strip()[:170])
