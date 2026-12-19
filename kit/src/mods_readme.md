# Bionic's Mods

Small JavaScript mods for Bionic's window. kit (the MCP server) loads every `.js` file in this
folder each time Bionic's window loads. After adding or changing a mod, press Ctrl+R in Bionic.

- One `.js` file per mod. They load in name order.
- To turn a mod off, rename it to `name.off.js`. `example-clock.off.js` is an example: rename it to `example-clock.js` to try it.
- A mod runs inside Bionic's page. It can add styles and elements, react to clicks and read what's on the page.
- It can't make network requests or read files (Bionic's window blocks both), and it has no Node.js.
- Wrap each mod in `(() => { ... })();` and guard against running twice (`if (window.__myMod) return; window.__myMod = true;`).
- Prefix your element ids and CSS classes with the mod's name, so mods don't clash with Bionic or each other.
- Bionic's page is a React app that redraws itself: re-attach your elements on a timer (every second or so), and don't edit Bionic's own inputs or settings.
- An error in one mod doesn't stop the others. If Bionic misbehaves, rename the newest mod to `.off.js` and press Ctrl+R.

`_index.js` is written by kit (the list of mods to load). Don't edit it.
