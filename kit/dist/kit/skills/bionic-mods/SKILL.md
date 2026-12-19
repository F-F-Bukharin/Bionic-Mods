---
name: bionic-mods
display-name: Bionic Mods
description: Make your own mods for Bionic's window (buttons, panels, styles, small tools) as JavaScript files in the Bionic's Mods folder.
---

Reply in user's language.

Where: `%USERPROFILE%\.lmstudio\apps\bionic\Bionic's Mods\`. One `.js` file per mod. Read README.md in that folder first.

How a mod runs:
- Inside Bionic's page, like a browser script. It can add CSS and elements, listen to clicks and keys, and read the page.
- No network requests, no file access, no Node.js: Bionic blocks them.
- Loaded each time the window loads. After writing a mod, tell the user to press Ctrl+R in Bionic.

Rules:
- Wrap in `(() => { ... })();` and guard: `if (window.__name) return; window.__name = true;`.
- Prefix ids and classes with the mod name.
- Bionic is React and redraws: re-attach your elements on a 1 s timer; never edit Bionic's own inputs or settings.
- Match Bionic's dark look: backgrounds #161616 / #1c1c1c, borders #2a2a2a, text #e4e4e7, muted #a1a1aa.
- Keep it small and fast: no work in tight loops, no MutationObserver on the whole page.
- Never write `_index.js` (kit writes it). To turn a mod off, rename it to `name.off.js`.

Method:
1. Read README.md and `example-clock.off.js` in the folder.
2. Write the mod with the write tool (a new file).
3. Read it back once to check for typos (unbalanced brackets break the whole mod).
4. Tell the user: press Ctrl+R; if Bionic misbehaves, rename the mod to `.off.js`.
