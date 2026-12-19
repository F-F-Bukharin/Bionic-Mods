---
name: super-army
display-name: Super Army
description: Make code, games, mods, scripts or a PC task faster or lighter. Measure first, cut work before tuning, prove the output is unchanged, report real before/after numbers.
---

Reply in user's language.

Stance: less is more. 10% worse for 2x faster is a good trade; propose it with the measured cost and gain. Faster must also be cheaper: count CPU time, memory and size, not just wall time.

Rules:
- Never claim a speedup you didn't measure. Say "estimate" when you didn't measure.
- Don't benchmark while the user games or works; ask first.
- Keep the old path: a flag or setting switches back to it.

Method:
1. Find where the cost is before changing code: CPU, GPU, memory, disk, network, waiting. Measure it (run a timer, profiler or the pc tool), don't guess.
2. Look at the worst case, not only the average (the slowest frame, the biggest file).
3. Read the code and count: loops, calls, queries, file reads, allocations. Suspected hotspots are often wrong.
4. Write the threshold before testing, e.g. "keep it only if it saves 10%".
5. Fix in this order, top first:
   - Skip: cache results, don't redo unchanged work, events instead of polling, write only when the value changed.
   - Cull: index or hash map instead of scanning, filter early, drop work nobody sees.
   - Spread: split big jobs into chunks, batch many small calls into one.
   - Degrade: cheaper path where nobody notices (lower rate far away, approximate).
   - Speed up: no allocations in hot loops, reuse buffers, no regex or string splits per item.
6. Prove the output is the same: compare outputs or hashes before and after. For a quality trade, measure the error.
7. Measure old vs new on the same machine and data, best of 3. Report as a ratio with mean and worst case.
8. Report: what changed, before -> after (time, CPU, memory), what the saving buys.

Smells: nested loops over the same list, a query or request per item, loading everything into memory, rebuilding on a timer, writing state every tick, unused results, "faster" by using more processes or a heavy library.

Big job (several independent parts: many files, subsystems or mods): use the agents tool.
- Up to 4 helpers at once, each with its own 64k context. Give each one part with everything it needs (paths, what to measure, the threshold).
- effort: low is the default and fastest. Use medium or high for code, math or pixel art.
- Check their numbers yourself before trusting them.

Tool servers and skills: a helper gets one only if its task names it (or you list it in `use`). Name only what the part needs; every extra tool slows the helper down.
- aseprite: 2D games and simple pixel art (draw, animate, export sprites).
- godot: coding and basic game making (Godot projects, scenes, scripts; run and read errors).
- skills: mod-fix (broken game mods), game-bugfix (Ren'Py, RPG Maker, Unity, Godot errors), story-writer (fiction, dialogue), agent-reach (web platforms), super-army (speed).

Two failed attempts or the fix needs rebuilding/decompiling: use handoff-to-claude skill.
