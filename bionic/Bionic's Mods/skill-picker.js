// Skill picker: type "/" in the chat box to pick a skill, like Claude Code.
// Up/Down choose, Enter or Tab insert "/skill-name ", Esc closes. The list comes from
// skills-list.js (window.__kitSkills), rebuilt from C:\Users\Huntress\.lmstudio\skills\*\SKILL.md.
// The master prompt tells Qwen to load the skill named after a "/". Built-in commands of other mods
// (BUILTIN: /theme from theme-picker.js) are listed first.
(() => {
  if (window.__skillPicker) return;
  window.__skillPicker = true;

  const style = document.createElement('style');
  style.textContent = `
#sp-pop { position: fixed; z-index: 80; display: none; background: #1c1c1c; border: 1px solid #333; border-radius: 12px;
  box-shadow: 0 12px 40px rgba(0,0,0,.5); color: #e4e4e7; font-size: 13.5px; overflow: hidden; }
#sp-pop .sp-row { display: flex; max-height: 300px; }
#sp-pop .sp-list { width: 250px; flex: none; overflow-y: auto; padding: 6px; border-right: 1px solid #2a2a2a; }
#sp-pop .sp-item { padding: 7px 10px; border-radius: 8px; cursor: pointer; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; color: #d4d4d8; }
#sp-pop .sp-item b { color: #fff; font-weight: 600; }
#sp-pop .sp-item.sp-on { background: #2c2c2c; color: #fff; }
#sp-pop .sp-desc { flex: 1; padding: 10px 14px; line-height: 1.5; color: #b4b4bb; overflow-y: auto; min-width: 0; }
#sp-pop .sp-desc .sp-title { color: #f4f4f5; font-weight: 600; margin-bottom: 4px; }
#sp-pop .sp-foot { border-top: 1px solid #2a2a2a; padding: 6px 12px; color: #71717a; font-size: 12px; }
#sp-pop .sp-none { padding: 10px 12px; color: #a1a1aa; }`;
  document.head.appendChild(style);

  const pop = document.createElement('div');
  pop.id = 'sp-pop';
  pop.innerHTML = '<div class="sp-row"><div class="sp-list"></div><div class="sp-desc"></div></div><div class="sp-foot">↑↓ choose · Enter or Tab insert · Esc close</div>';
  document.body.appendChild(pop);
  const list = pop.querySelector('.sp-list'), desc = pop.querySelector('.sp-desc');

  let shown = [], sel = 0, tok = null; // tok: where the "/word" sits, to replace it

  const isBox = el => el && (el.isContentEditable || el.tagName === 'TEXTAREA') && !el.closest('#kit-ask, #kit-agents-panel, #sp-pop');
  const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

  // The "/word" right before the caret, if any.
  function token() {
    const a = document.activeElement;
    if (!isBox(a)) return null;
    if (a.tagName === 'TEXTAREA') {
      const end = a.selectionStart;
      if (end !== a.selectionEnd) return null;
      const m = /(^|\s)\/([\w-]*)$/.exec(a.value.slice(0, end));
      return m ? { box: a, start: end - m[2].length - 1, end, q: m[2] } : null;
    }
    const s = getSelection();
    if (!s.rangeCount || !s.isCollapsed || s.anchorNode.nodeType !== 3 || !a.contains(s.anchorNode)) return null;
    const end = s.anchorOffset, m = /(^|\s)\/([\w-]*)$/.exec(s.anchorNode.data.slice(0, end));
    return m ? { box: a, node: s.anchorNode, start: end - m[2].length - 1, end, q: m[2] } : null;
  }

  // Commands other mods run in the chat box; listed before the skills. `on` says whether that mod is loaded.
  // `run` (optional): execute directly instead of inserting "/name " text (used for Bionic's native /compact).
  const BUILTIN = [
    { name: 'compact', title: 'Compact (Bionic native)', desc: 'Summarize and actually replace older context in this chat using Bionic\'s native compaction.', on: () => typeof window.__kitRunNativeCompact === 'function', run: () => window.__kitRunNativeCompact() },
    { name: 'theme', title: 'Theme (built-in)', desc: 'Pick a backdrop for Bionic\'s window. /theme list shows them as a list, /theme <name> applies one, /theme off clears it, /theme motion still|on.', on: () => !!window.__themePicker },
  ];

  function matches(q) {
    q = q.toLowerCase();
    const score = k => {
      const n = k.name.toLowerCase();
      if (n.startsWith(q)) return 0;
      if (n.includes(q)) return 1;
      if (((k.title || '') + ' ' + (k.desc || '')).toLowerCase().includes(q)) return 2;
      return 9;
    };
    const pick = list => list.map(k => [score(k), k]).filter(x => x[0] < 9)
      .sort((x, y) => x[0] - y[0] || x[1].name.localeCompare(y[1].name)).map(x => x[1]);
    const built = pick(BUILTIN.filter(b => b.on())), names = new Set(built.map(b => b.name));
    return built.concat(pick((window.__kitSkills || []).filter(k => !names.has(k.name)))).slice(0, 8);
  }

  function place() {
    // above the chat box's visible frame, aligned to its left edge
    let el = tok.box;
    while (el.parentElement && el.getBoundingClientRect().height < tok.box.getBoundingClientRect().height + 40) el = el.parentElement;
    const r = el.getBoundingClientRect();
    pop.style.left = Math.max(8, r.left) + 'px';
    pop.style.width = Math.min(680, r.width) + 'px';
    pop.style.bottom = (innerHeight - r.top + 8) + 'px';
  }

  function render() {
    if (!shown.length) {
      list.innerHTML = '<div class="sp-none">No skill matches</div>';
      desc.textContent = '';
      return;
    }
    const q = tok.q;
    list.innerHTML = shown.map((k, i) => {
      const n = esc(k.name), cut = k.name.toLowerCase().startsWith(q.toLowerCase()) ? q.length : 0;
      return `<div class="sp-item${i === sel ? ' sp-on' : ''}" data-i="${i}">/${cut ? '<b>' + esc(k.name.slice(0, cut)) + '</b>' + esc(k.name.slice(cut)) : n}</div>`;
    }).join('');
    const k = shown[sel];
    desc.innerHTML = `<div class="sp-title">${esc(k.title || k.name)}</div>${esc(k.desc)}`;
    list.children[sel]?.scrollIntoView({ block: 'nearest' });
  }

  function update() {
    // While kit is triggering Bionic's own native /compact menu, stay out of the way completely.
    if (window.__kitSuppressPicker) return close();
    tok = token();
    if (!tok) return close();
    const next = matches(tok.q);
    // Never cover Bionic's own native slash commands (/rename, /archive, /fork, /install-skill...)
    // with an empty "No skill matches" popup.
    if (!next.length) return close();
    if (next.map(k => k.name).join() !== shown.map(k => k.name).join()) sel = 0;
    shown = next;
    pop.style.display = 'block';
    place();
    render();
  }

  function close() {
    pop.style.display = 'none';
    shown = [];
    tok = null;
  }

  // the token still in the page: React may have remounted the composer (or its text node) since it was read
  const alive = t => t && t.box.isConnected && (!t.node || (t.node.isConnected && t.end <= t.node.data.length));

  function choose(i) {
    const k = shown[i];
    const t = alive(tok) ? tok : token(); // read it again from the caret when the old one went stale
    if (!k || !alive(t)) return close();
    t.box.focus();
    // select the "/word" and type over it: execCommand keeps the app's editor (and undo) in sync
    if (t.node) {
      const r = document.createRange();
      r.setStart(t.node, t.start);
      r.setEnd(t.node, t.end);
      const s = getSelection();
      s.removeAllRanges();
      s.addRange(r);
    } else {
      t.box.setSelectionRange(t.start, t.end);
    }
    if (typeof k.run === 'function') {
      close();
      k.run();
      return;
    }
    document.execCommand('insertText', false, '/' + k.name + ' ');
    close();
  }

  document.addEventListener('keydown', e => {
    if (pop.style.display !== 'block' || !shown.length) {
      if (e.key === 'Escape') close();
      return;
    }
    const keys = { ArrowDown: 1, ArrowUp: -1 };
    if (e.key in keys) sel = (sel + keys[e.key] + shown.length) % shown.length, render();
    else if (e.key === 'Enter' || e.key === 'Tab') choose(sel);
    else if (e.key === 'Escape') close();
    else return;
    e.preventDefault();
    e.stopImmediatePropagation(); // Enter must not send the message
  }, true);
  document.addEventListener('input', e => { if (isBox(e.target)) update(); }, true);
  document.addEventListener('click', e => {
    const it = e.target.closest && e.target.closest('#sp-pop .sp-item');
    if (it) { e.preventDefault(); choose(+it.dataset.i); return; }
    if (!e.target.closest || !e.target.closest('#sp-pop')) close();
  }, true);
  pop.addEventListener('mousedown', e => e.preventDefault()); // keep the caret in the chat box
  addEventListener('resize', () => { if (tok) tok.box.isConnected ? place() : close(); });
})();
