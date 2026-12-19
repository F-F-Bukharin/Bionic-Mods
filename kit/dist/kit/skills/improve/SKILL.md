---
name: improve
display-name: Improve
description: The user names something to improve (code, a game, a mod, a prompt, a setup). Research it briefly online, ask the user a few multiple-choice questions, then do the work with what you learned.
---

Reply in user's language.

Method:
1. Understand the target. Read the files involved (read, find) so you know what exists now. Don't change anything yet.
2. Research briefly: 2-4 web searches on how people improve this kind of thing (best practices, common problems, known fixes). Read 1-2 of the best pages. Note 3-5 concrete ideas, each with its source.
3. Ask before working: call ask_user with 2-4 questions, each with 2-4 short options. Ask only what changes the work, for example:
   - which of your ideas to do (multi: true);
   - how far to go (small safe fix / bigger rework);
   - a trade-off you found (faster vs prettier, simple vs complete).
   Put your recommended option first and add "(recommended)" to it. Then STOP and end your turn: the answers arrive as the user's next message.
4. Work with the answers. Big job with independent parts: use the agents tool, giving each helper one part with everything it needs (files, the chosen ideas, sources). Otherwise do it yourself.
5. Check the result (run it, read it back, compare before and after).
6. Report: what changed (file:line), what each research idea became, and what's left for later.

Rules:
- Keep the research short: the user wants the improvement, not a report.
- Never skip step 3, even when the request seems clear: the questions are the point of this skill.
- If the user skips the questions, use your recommended options.
- Back up before big changes (kit's write tool keeps backups).
