"""good-enough MCP, stdlib-only. Same tool as server.py (review_work), no FastMCP/pydantic/uvicorn/httpx.

Line-delimited JSON-RPC 2.0 on stdin/stdout (UTF-8). Startup imports only json; server.py (the real tool code,
run with a stand-in for FastMCP) is loaded on the first tools/call. tools/list is hardcoded and must stay
byte-identical to FastMCP's: test_lite.py checks it. Env vars are the same as server.py/judge.py.
Switch: ng-mcp.json args -> server_lite.py (new) or server.py (old, needs the mcp package).
"""
import _thread
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
# mcp 1.6.0 FastMCP answers 2024-11-05 whatever the client asks; add newer versions here to echo them.
SUPPORTED = ("2024-11-05",)
INIT = {
    "capabilities": {"experimental": {}, "prompts": {"listChanged": False},
                     "resources": {"subscribe": False, "listChanged": False}, "tools": {"listChanged": False}},
    "serverInfo": {"name": "good-enough", "version": "1.6.0"},  # FastMCP reports the mcp package version
    "instructions": "Before telling the user a fix, diagnosis or draft is done, call review_work and follow its verdict.",
}
TOOL = {
    "name": "review_work",
    "description": (
        "Good-enough check before you tell the user something is done. Claude judges it against the .bak originals, "
        "alternatives and your previous attempt; or you ask the user if Claude is unavailable. task: short id, same on "
        "every retry. goal: the bug, error or request. files: what you changed or produced. kind: code|mod|text|other. "
        "notes: your conclusion or what you did. alternatives: other versions to compare. PASS: report done. FIX: make "
        "only the listed changes, then call again."),
    "inputSchema": {
        "properties": {
            "task": {"title": "Task", "type": "string"},
            "goal": {"title": "Goal", "type": "string"},
            "files": {"items": {"type": "string"}, "title": "Files", "type": "array"},
            "kind": {"default": "code", "title": "Kind", "type": "string"},
            "notes": {"default": "", "title": "Notes", "type": "string"},
            "alternatives": {"anyOf": [{"items": {"type": "string"}, "type": "array"}, {"type": "null"}],
                             "default": None, "title": "Alternatives"}},
        "required": ["task", "goal", "files"], "title": "review_workArguments", "type": "object"},
}
RESULTS = {"ping": {}, "tools/list": {"tools": [TOOL]}, "resources/list": {"resources": []},
           "resources/templates/list": {"resourceTemplates": []}, "prompts/list": {"prompts": []}}

out = sys.stdout.buffer
sys.stdout = sys.stderr  # nothing but protocol lines may reach stdout, even a stray print() in server.py
_lock = _thread.allocate_lock()  # tool calls reply from threads, so a long review never blocks ping
_tool = None


def send(msg):
    data = (json.dumps(msg, separators=(",", ":"), ensure_ascii=False) + "\n").encode("utf-8", "replace")
    with _lock:
        try:
            out.write(data)
            out.flush()
        except OSError:  # the client is gone: nobody left to answer
            os._exit(0)


def reply(rid, result=None, error=None):
    send({"jsonrpc": "2.0", "id": rid, **({"error": error} if error else {"result": result})})


def load_tool():
    """server.py's own review_work (same ledger, same code); a stand-in replaces FastMCP, which stdio never needs."""
    global _tool
    if _tool is None:
        fake = type(sys)("mcp.server.fastmcp")
        fake.FastMCP = type("FastMCP", (), {"__init__": lambda self, *a, **k: None, "tool": lambda self, **k: lambda f: f})
        sys.modules["mcp.server.fastmcp"] = fake
        sys.path.insert(0, HERE)
        try:
            import asyncio
            import server
        finally:
            del sys.modules["mcp.server.fastmcp"]
        _tool = lambda **kw: asyncio.run(server.review_work(**kw))  # noqa: E731
    return _tool


def pre_parse(a):
    """FastMCP's pre_parse_json: a string argument holding JSON (local models send '["a.py"]' for a list) is
    replaced by its value, unless that value is itself a str, int or float."""
    for k in TOOL["inputSchema"]["properties"]:
        v = a.get(k)
        if isinstance(v, str):
            try:
                p = json.loads(v)
            except (ValueError, RecursionError):
                continue
            if not isinstance(p, (str, int, float)):
                a[k] = p
    return a


def invalid(a):
    """First schema violation in the tool arguments, or None (what pydantic did for FastMCP)."""
    for k in ("task", "goal", "files"):
        if k not in a:
            return f"{k}: field required"
    for k in ("task", "goal", "kind", "notes"):
        if k in a and not isinstance(a[k], str):
            return f"{k}: must be a string"
    for k in ("files", "alternatives"):
        v = a.get(k)
        if (v is not None or k == "files") and not (isinstance(v, list) and all(isinstance(x, str) for x in v)):
            return f"{k}: must be a list of strings"


def done(rid, text, is_error):
    reply(rid, {"content": [{"type": "text", "text": text}], "isError": is_error})


_cancelled = set()  # request ids the client gave up on (notifications/cancelled): FastMCP sends them no reply


def finish(rid, fn, args):
    try:
        text, err = fn(**args), False
    except Exception as e:  # FastMCP wraps tool errors the same way
        text, err = f"Error executing tool review_work: {e}", True
    with _lock:
        gone = rid in _cancelled
        _cancelled.discard(rid)
    if not gone:
        done(rid, text, err)


def call(rid, params):
    name, args = params.get("name"), params.get("arguments") or {}
    if name != "review_work":
        return done(rid, f"Unknown tool: {name}", True)
    bad = invalid(pre_parse(args)) if isinstance(args, dict) else "arguments: must be an object"
    try:
        fn = None if bad else load_tool()
    except Exception as e:
        bad = str(e)
    if bad:
        return done(rid, f"Error executing tool review_work: {bad}", True)
    import threading
    kw = {k: args[k] for k in TOOL["inputSchema"]["properties"] if k in args}  # extra arguments are ignored
    threading.Thread(target=finish, args=(rid, fn, kw)).start()


def main():
    for line in sys.stdin.buffer:  # EOF ends the loop; in-flight tool threads finish and answer, then we exit 0
        if not line.strip():
            continue
        try:
            msg = json.loads(line)
        except (ValueError, RecursionError):  # FastMCP drops a line it cannot parse, with no reply
            continue
        # notifications (initialized, cancelled...) and stray responses get no reply
        if not isinstance(msg, dict) or "id" not in msg or not isinstance(msg.get("method"), str):
            if isinstance(msg, dict) and msg.get("method") == "notifications/cancelled":
                rid = (msg.get("params") or {}).get("requestId") if isinstance(msg.get("params"), dict) else None
                if rid is not None:
                    with _lock:
                        if len(_cancelled) > 256:  # cancels for calls that had already answered never get collected
                            _cancelled.clear()
                        _cancelled.add(rid)
            continue
        method, rid, params = msg["method"], msg["id"], msg.get("params")
        params = params if isinstance(params, dict) else {}
        if method == "initialize":
            ver = params.get("protocolVersion")
            reply(rid, {"protocolVersion": ver if ver in SUPPORTED else SUPPORTED[-1], **INIT})
        elif method == "tools/call":
            call(rid, params)
        elif method in RESULTS:
            reply(rid, RESULTS[method])
        else:
            reply(rid, error={"code": -32601, "message": f"Method not found: {method}"})


if __name__ == "__main__":
    main()
