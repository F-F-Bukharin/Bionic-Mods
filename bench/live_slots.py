"""Live view of the benchmark llama-server's slots (127.0.0.1:18181): one line per agent, refreshed every second."""
import json, os, time, urllib.request

prev, prev_t = {}, time.time()
while True:
    try:
        slots = json.loads(urllib.request.urlopen("http://127.0.0.1:18181/slots", timeout=2).read())
    except Exception:
        os.system("cls")
        print("Waiting for the bench server on 127.0.0.1:18181 (between runs or loading)...")
        time.sleep(2)
        continue
    now = time.time()
    dt = max(now - prev_t, 1e-3)
    rows, total = [], 0.0
    for s in slots:
        nt = (s.get("next_token") or [{}])
        nt = nt[0] if isinstance(nt, list) and nt else (nt if isinstance(nt, dict) else {})
        dec = nt.get("n_decoded", 0) or 0
        key = (s["id"], s.get("id_task"))
        rate = max(dec - prev.get(key, dec), 0) / dt
        prev[key] = dec
        busy = s.get("is_processing")
        np_, done = s.get("n_prompt_tokens", 0) or 0, s.get("n_prompt_tokens_processed", 0) or 0
        if not busy:
            state = "idle"
        elif dec == 0:
            state = f"reading prompt {done:,}/{np_:,}"
        else:
            state = f"writing  {dec:>5} tokens"
            total += rate
        bar = "#" * min(int(rate / 5), 40)
        rows.append(f" agent {s['id']:>2} | {state:<32} | {rate:6.0f} tok/s {bar}")
    prev_t = now
    os.system("cls")
    print(f" Spark bench server - {sum(1 for s in slots if s.get('is_processing'))} of {len(slots)} agents busy"
          f" - combined {total:,.0f} tok/s   ({time.strftime('%H:%M:%S')}, Ctrl+C to stop)\n")
    print("\n".join(rows))
    time.sleep(1)
