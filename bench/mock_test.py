"""Offline test of bench2.measure / accept_stats against a fake HTTP server on port 18199 (no GPU, no llama-server)."""
import json, os, sys, threading, time, types, tempfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MODE = sys.argv[1] if len(sys.argv) > 1 else 'none'
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bench2


class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/tokenize":
            c = body["content"]
            toks = ([1] if body.get("add_special") else []) + [ord(ch) % 200 for ch in c[:50]]
            out = {"tokens": toks}
        elif self.path == "/apply-template":
            out = {"prompt": "<s>[INST] " + body["messages"][0]["content"] + " [/INST]"}
        elif self.path == "/completion":
            n = 100 + (body["seed"] % 7) * 10
            time.sleep(0.05)
            out = {"content": "x", "stop_type": "eos", "timings": {"predicted_n": n, "predicted_per_second": 30.0 + body["seed"] % 5,
                                                                    "prompt_n": 20, "prompt_per_second": 500.0, "prompt_ms": 40.0}}
        elif self.path.startswith("/slots/"):
            out = {"n_saved": 5, "n_written": 123, "n_restored": 5}
        else:
            out = {}
        b = json.dumps(out).encode()
        self.send_response(200); self.send_header("Content-Length", str(len(b))); self.end_headers(); self.wfile.write(b)


srv = ThreadingHTTPServer(("127.0.0.1", 18199), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()
a = types.SimpleNamespace(conc=[1, 3], reps=3, top_p=0.95, n_predict=64, depth=[], needle=[], needle_seed=1, deep=[64000, 120000], deep_n_predict=100, slot_mode=MODE, slot_name='t', pad_chars=900, shared=0)
res = {}
counts = bench2.measure("http://127.0.0.1:18199", res, a, "none", None)
print(counts, res["prompt_mode"], res["prompt_tokens"]); print(res["deep64000"], res["deep120000"])
for k in ("conc1", "conc3"):
    print(k, {x: v for x, v in res[k].items() if x != "reps"}, res[k]["reps"][0])
# accept_stats: 1 warm + 3 + 9 + deep lines
fd, lp = tempfile.mkstemp(suffix=".txt")
with os.fdopen(fd, "w") as f:
    for i in range(1 + sum(counts.values())):
        f.write(f"0.01.0 I slot print_timing: id  0 | task {i} | draft acceptance = 0.{20 + i}000 (  {10 + i} accepted /   {50 + i} generated), mean len =  2.{i}\n")
print(bench2.accept_stats(lp, counts))
os.remove(lp)
print(bench2.needle_test("http://127.0.0.1:18199", 2000, 5))
srv.shutdown()
