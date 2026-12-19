# Atlas card format (every card follows this)

Readers: Claude, Gemini and Qwen (Qwen reads with kit `read`: 200 lines per call, so keep a card under ~180 lines).

```
# <Topic>
Owner: <Claude | Gemini | user> · Last verified: YYYY-MM-DD · Sources: <files read>

TL;DR (3 lines max): what it is, where it lives, the one trap.

## Where
| Path | What |            (absolute paths)
## How it works
Short numbered steps or bullets. Plain words. One fact per line.
## Facts and numbers
Every fact tagged: (M) measured/seen on this PC · (C) official docs or source code · (E) estimate · (U) unverified. Cite file:line when from source.
## Traps
What bit us, why, how to avoid.
## How to change it safely
Who may change it, what to close first, backup, how to verify.
## See also
Other atlas cards (`atlas/<card>.md`) and deep docs (link, don't copy).
```

Rules
- Link to existing deep docs instead of copying them. The atlas is a map, not a second manual.
- Never write secrets: no tokens, keys, passwords, `--api-key` values, HF tokens. Never open any `credentials` folder.
- Never quote chat content from `conversations\`, `projects\` or `server-logs\` (they hold the user's private text). Structure and counts only.
- Mark anything likely to change with a Bionic update as [volatile].
