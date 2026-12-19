// Theme picker: "/theme" in the chat box, like Claude Code desktop's /custom-theme.
//   /theme               a card of every theme, under the kind of window each is made for
//   /theme list          the same card as a list
//   /theme <name>        apply by id or title, any case; a mistyped name takes the nearest
//   /theme off           clear
//   /theme motion still|on
// The engine (window.__bionicTheme) paints; this file only picks. Caught on Enter (or the Send button) when the
// chat box holds exactly a /theme command: the send is stopped and the box emptied the way a person would.
// The card is built when opened and dropped when closed. No timers.
(() => {
  if (window.__themePicker) return;

  const eng = () => window.__bionicTheme;
  const esc = s => String(s == null ? '' : s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

  const style = document.createElement('style');
  style.textContent = `
#tp-veil { position: fixed; inset: 0; z-index: 90; background: rgba(0,0,0,.22); }
#tp-card { position: fixed; z-index: 91; transform: translate(-50%, -50%); display: flex; flex-direction: column;
  background: #1c1c1c; border: 1px solid #333; border-radius: 14px; box-shadow: 0 12px 40px rgba(0,0,0,.5);
  color: #e4e4e7; font-size: 14px; overflow: hidden; }
#tp-card .tp-head { flex: none; display: flex; align-items: center; gap: 8px; padding: 12px 14px 10px; border-bottom: 1px solid #2a2a2a; }
#tp-card .tp-head b { font-weight: 600; margin-right: auto; }
#tp-card .tp-head button { background: #262626; border: 0; color: #a1a1aa; border-radius: 8px; padding: 4px 10px; font-size: 12.5px; cursor: pointer; }
#tp-card .tp-head button.tp-on { background: #2f2f2f; color: #f4f4f5; }
#tp-card .tp-head .tp-x { background: none; font-size: 17px; line-height: 1; padding: 0 4px; }
#tp-card .tp-body { flex: 1 1 auto; min-height: 0; overflow-y: auto; padding: 4px 14px 14px; }
#tp-card .tp-h { color: #a1a1aa; font-size: 12px; font-weight: 600; letter-spacing: .04em; text-transform: uppercase; margin: 14px 0 8px; }
#tp-card .tp-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(148px, 1fr)); gap: 10px; }
#tp-card .tp-t { position: relative; display: block; text-align: left; background: #232323; border: 1px solid transparent; border-radius: 10px;
  padding: 6px; color: #e4e4e7; font: inherit; cursor: pointer; min-width: 0; outline: none; }
#tp-card .tp-t:hover, #tp-card .tp-t.tp-sel { background: #2c2c2c; border-color: #3a3a3a; }
#tp-card .tp-t.tp-sel { border-color: #6b6b75; }
#tp-card .tp-t.tp-cur { border-color: #8b5cf6; background: rgba(139,92,246,.14); }
#tp-card .tp-pv { aspect-ratio: 16 / 10; border-radius: 6px; background: #111; overflow: hidden; }
#tp-card .tp-pv img { width: 100%; height: 100%; object-fit: cover; display: block; }
#tp-card .tp-off .tp-pv { display: flex; align-items: center; justify-content: center; color: #71717a; font-size: 12px;
  background: repeating-linear-gradient(135deg, #161616 0 8px, #1a1a1a 8px 16px); }
#tp-card .tp-n { display: block; margin-top: 6px; font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
#tp-card .tp-cur .tp-n::before { content: '\\2713  '; color: #c4b5fd; }
#tp-card .tp-i { position: absolute; top: 10px; right: 10px; background: rgba(20,20,20,.78); color: #c4b5fd; border-radius: 6px; padding: 1px 6px; font-size: 11px; }
#tp-card .tp-list { display: flex; flex-direction: column; gap: 2px; }
#tp-card .tp-list .tp-t { display: flex; align-items: baseline; gap: 10px; padding: 7px 10px; }
#tp-card .tp-list .tp-pv { display: none; }
#tp-card .tp-list .tp-n { margin: 0; flex: none; font-size: 14px; }
#tp-card .tp-list .tp-i { position: static; flex: none; }
#tp-card .tp-d { display: none; color: #a1a1aa; font-size: 12.5px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
#tp-card .tp-list .tp-d { display: block; }
#tp-card .tp-foot { flex: none; border-top: 1px solid #2a2a2a; padding: 8px 14px; color: #a1a1aa; font-size: 12.5px; line-height: 1.45; min-height: 37px; box-sizing: border-box; }
#tp-card .tp-foot b { color: #f4f4f5; font-weight: 600; }
#tp-card .tp-keys { color: #71717a; }
#tp-toast { position: fixed; z-index: 92; left: 50%; bottom: 140px; transform: translateX(-50%); max-width: min(560px, 90vw);
  background: #1c1c1c; border: 1px solid #333; border-radius: 10px; padding: 8px 14px; color: #e4e4e7; font-size: 13.5px;
  box-shadow: 0 8px 28px rgba(0,0,0,.45); pointer-events: none; animation: tp-toast 3.6s ease forwards; }
#tp-toast span { color: #a1a1aa; }
@keyframes tp-toast { 0% { opacity: 0; margin-bottom: -6px; } 7% { opacity: 1; margin-bottom: 0; } 85% { opacity: 1; } 100% { opacity: 0; } }`;
  document.head.appendChild(style);

  // ---- names (ported from theme-examples' themes.ts / register.tsx) ----
  const keyOf = t => String(t).toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
  function editsBetween(a, b) {
    let row = Array.from({ length: b.length + 1 }, (_, i) => i);
    for (let i = 1; i <= a.length; i++) {
      const next = [i];
      for (let j = 1; j <= b.length; j++) next.push(Math.min(row[j - 1] + (a[i - 1] === b[j - 1] ? 0 : 1), row[j] + 1, next[j - 1] + 1));
      row = next;
    }
    return row[b.length];
  }
  const themeNamed = (list, text) => { const k = keyOf(text); return list.find(t => t.id === k || keyOf(t.title) === k); };
  // A few edits away speaks first; else the longest id the name starts with; else the first id that starts with the name.
  function nearestTheme(list, text) {
    const k = keyOf(text);
    if (!k || !list.length) return undefined;
    let best, bestN = Infinity;
    for (const t of list) { const n = editsBetween(k, t.id); if (n < bestN) bestN = n, best = t; }
    if (bestN <= Math.max(2, Math.floor(k.length / 3))) return best;
    let long;
    for (const t of list) if (k.startsWith(t.id) && (!long || t.id.length > long.id.length)) long = t;
    return long || list.find(t => t.id.startsWith(k));
  }
  const themes = () => { try { return (eng() && eng().list()) || []; } catch { return []; } };
  const byId = id => themes().find(t => t.id === id);
  const current = () => { try { return eng() ? eng().current() : null; } catch { return null; } };

  // ---- toast: one at a time, gone when its CSS animation ends ----
  function toast(html) {
    document.getElementById('tp-toast')?.remove();
    const t = document.createElement('div');
    t.id = 'tp-toast';
    t.innerHTML = html;
    t.addEventListener('animationend', () => t.remove());
    document.body.appendChild(t);
  }

  function apply(id) {
    const T = eng();
    if (!T) return toast('Themes are still loading. Try again in a moment.'), false;
    try { T.apply(id || null); } catch (e) { return toast('Could not apply: <span>' + esc(e && e.message || e) + '</span>'), false; }
    if (!id) return toast('Theme off.'), true;
    const t = byId(id), tw = t && t.twin && byId(t.twin);
    toast('<b>' + esc(t ? t.title : id) + '</b>' + (tw ? ' <span>· Also comes in ' + esc(tw.window) + ': ' + esc(tw.title) + '</span>' : ''));
    return true;
  }

  // ---- the chat box ----
  const isOurs = el => el.closest('#tp-card, #kit-ask, #kit-agents-panel, #sp-pop');
  const chatBox = () => [...document.querySelectorAll('[contenteditable="true"], textarea')].filter(e => e.offsetParent !== null && !isOurs(e)).pop();
  const boxText = b => (b.tagName === 'TEXTAREA' ? b.value : b.innerText || '').replace(/[\s ​]+/g, ' ').trim();
  // Empty the box as a person would, so the app's editor state follows.
  function emptyBox(b) {
    b.focus();
    if (b.tagName === 'TEXTAREA') b.setSelectionRange(0, b.value.length); else document.execCommand('selectAll', false);
    document.execCommand('insertText', false, '');
    if (boxText(b)) document.execCommand('delete', false);
  }

  const CMD = /^\/theme(?: (.+))?$/i;
  const norm = t => String(t).replace(/[\s ​]+/g, ' ').trim();
  // Runs one command; returns false for text that is not a /theme command (it must then be sent as usual).
  function run(text) {
    const m = CMD.exec(norm(text));
    if (!m) return false;
    const arg = (m[1] || '').trim(), low = arg.toLowerCase();
    if (!arg) open('grid');
    else if (low === 'list') open('list');
    else if (low === 'off') apply(null);
    else if (/^motion\b/.test(low)) {
      const v = low.split(' ')[1];
      if (v !== 'still' && v !== 'on') toast('Use <b>/theme motion still</b> or <b>/theme motion on</b>.');
      else {
        localStorage.setItem('bionicThemeMotion', v);
        const T = eng(), id = current(); // the engine reads motion on each paint
        if (T && id) try { T.apply(id); } catch {}
        toast('Theme motion: <b>' + v + '</b>');
      }
    } else if (!eng()) toast('Themes are still loading. Try again in a moment.');
    else {
      const list = themes(), t = themeNamed(list, arg) || nearestTheme(list, arg);
      if (!t) toast('No theme named "' + esc(arg) + '". <span>Type /theme to see them all.</span>');
      else if (apply(t.id) && keyOf(arg) !== t.id && keyOf(arg) !== keyOf(t.title)) {
        const tw = t.twin && byId(t.twin);
        toast('No theme named "' + esc(arg) + '": applied the nearest, <b>' + esc(t.title) + '</b>' + (tw ? ' <span>· Also comes in ' + esc(tw.window) + ': ' + esc(tw.title) + '</span>' : ''));
      }
    }
    return true;
  }

  // Capture on window: before the app, and before skill-picker's document listener (which would take Enter).
  function intercept(e, b) {
    const text = b && boxText(b);
    if (!text || !CMD.test(text)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    emptyBox(b); // first: the card takes focus from the box
    if (boxText(b)) console.warn('[theme-picker] could not empty the chat box');
    run(text);
  }
  addEventListener('keydown', e => {
    if (e.key !== 'Enter' || e.shiftKey || e.altKey || e.ctrlKey || e.metaKey || e.isComposing || card) return;
    const b = e.target;
    if (!(b && (b.isContentEditable || b.tagName === 'TEXTAREA')) || isOurs(b)) return;
    intercept(e, b.isContentEditable ? b.closest('[contenteditable="true"]') || b : b);
  }, true);
  // Bionic's Send button: aria-label or title starting with "Send" ("Send", "Send message"; not "Resend")
  const SEND = /^send\b/i;
  addEventListener('click', e => {
    const b = !card && e.target.closest && e.target.closest('button');
    if (!b || isOurs(b) || !SEND.test(b.getAttribute('aria-label') || b.title || '')) return;
    intercept(e, chatBox());
  }, true);

  // ---- the card ----
  let card = null, veil = null, mode = 'grid', tiles = [], sel = 0, io = null, back = null;

  function svgUrl(id) {
    let s;
    try { s = eng().still(id); } catch { return ''; }
    if (!s) return '';
    s = String(s);
    if (!/^\s*<svg[^>]*\sxmlns=/.test(s)) s = s.replace(/<svg\b/, '<svg xmlns="http://www.w3.org/2000/svg"');
    // previews hold still: no CSS animation, no SMIL
    s = s.replace(/<(animate|animateTransform|animateMotion|set)\b[^>]*?(\/>|>[\s\S]*?<\/\1>)/g, '')
      .replace(/(<svg\b[^>]*>)/, '$1<style>*{animation:none!important;transition:none!important}</style>');
    return 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(s);
  }

  function tileHtml(t, cur) {
    return `<button class="tp-t${t.id === cur ? ' tp-cur' : ''}" data-id="${esc(t.id)}" tabindex="-1" title="${esc(t.blurb)}">` +
      `<div class="tp-pv"><img alt="" decoding="async" loading="lazy"></div>` +
      `<span class="tp-n">${esc(t.title)}</span><span class="tp-d">${esc(t.blurb)}</span>` +
      (t.shader ? '<span class="tp-i">interactive</span>' : '') + '</button>';
  }

  function render() {
    const list = themes(), cur = current(), keep = tiles[sel] && tiles[sel].dataset.id;
    const off = `<button class="tp-t tp-off${cur ? '' : ' tp-cur'}" data-id="" tabindex="-1" title="No backdrop"><div class="tp-pv">No theme</div><span class="tp-n">Off</span><span class="tp-d">No backdrop</span></button>`;
    const group = (w, name) => {
      const ts = list.filter(t => t.window === w);
      return ts.length ? `<div class="tp-h">${name}</div><div class="tp-${mode}">${ts.map(t => tileHtml(t, cur)).join('')}</div>` : '';
    };
    const body = card.querySelector('.tp-body');
    body.innerHTML = (list.length ? '' : '<div class="tp-h">Themes are still loading</div>') +
      `<div class="tp-${mode}" style="margin-top:10px">${off}</div>` + group('dark', 'Dark windows') + group('light', 'Light windows');
    card.querySelectorAll('.tp-head [data-mode]').forEach(b => b.classList.toggle('tp-on', b.dataset.mode === mode));
    tiles = [...body.querySelectorAll('.tp-t')];
    const at = tiles.findIndex(t => t.dataset.id === (keep !== undefined ? keep : cur || ''));
    io && io.disconnect();
    io = null;
    if (mode === 'grid' && eng()) {
      // a preview is encoded only when its tile scrolls into view
      io = new IntersectionObserver(es => es.forEach(x => {
        if (!x.isIntersecting) return;
        io.unobserve(x.target);
        const img = x.target.querySelector('img');
        const u = img && svgUrl(x.target.dataset.id);
        if (u) img.src = u;
      }), { root: body, rootMargin: '120px' });
      tiles.forEach(t => t.dataset.id && io.observe(t));
    }
    select(at < 0 ? 0 : at);
  }

  function select(i) {
    if (!tiles.length) return;
    if (tiles[sel]) tiles[sel].classList.remove('tp-sel'), tiles[sel].tabIndex = -1;
    sel =Math.max(0, Math.min(tiles.length - 1, i));
    const t = tiles[sel];
    t.classList.add('tp-sel');
    t.tabIndex = 0;
    t.focus({ preventScroll: true });
    t.scrollIntoView({ block: 'nearest' });
    foot(t.dataset.id);
  }

  function foot(id) {
    const f = card.querySelector('.tp-foot'), t = id && byId(id), tw = t && t.twin && byId(t.twin);
    f.innerHTML = t
      ? `<b>${esc(t.title)}</b> · ${esc(t.blurb)}${t.shader ? ' · answers the pointer' : ''}<br><span class="tp-keys">Made for ${esc(t.window)} windows${tw ? ' · also in ' + esc(tw.window) + ': ' + esc(tw.title) : ''} · <code>/theme ${esc(t.id)}</code></span>`
      : '<b>Off</b> · no backdrop<br><span class="tp-keys">Arrows move · Enter applies · Esc closes</span>';
  }

  // Up/Down: the nearest tile in the next row, by position.
  function step(key) {
    if (key === 'ArrowLeft' || key === 'ArrowRight') return select(sel + (key === 'ArrowRight' ? 1 : -1));
    const a = tiles[sel].getBoundingClientRect(), down = key === 'ArrowDown';
    let best = -1, bd = Infinity, row = null;
    tiles.forEach((t, i) => {
      const r = t.getBoundingClientRect();
      if (down ? r.top <= a.top + 2 : r.top >= a.top - 2) return;
      if (row === null || (down ? r.top < row - 2 : r.top > row + 2)) row = r.top, best = -1, bd = Infinity;
      if (Math.abs(r.top - row) > 2) return;
      const d = Math.abs(r.left - a.left);
      if (d < bd) bd = d, best = i;
    });
    if (best >= 0) select(best);
  }

  function place() {
    const b = chatBox();
    let el = b, r = null;
    // the chat pane: the first ancestor of the chat box that is most of the window's height
    while (el && el !== document.body) {
      const q = el.getBoundingClientRect(), top = Math.max(0, q.top), h = Math.min(innerHeight, q.bottom) - top; // on screen only
      if (h > innerHeight * 0.6 && q.width >= 360) { r = { left: q.left, top, width: q.width, height: h }; break; }
      el = el.parentElement;
    }
    r = r || { left: 0, top: 0, width: innerWidth, height: innerHeight };
    card.style.left = (r.left + r.width / 2) + 'px';
    card.style.top = (r.top + r.height / 2) + 'px';
    card.style.width = Math.min(820, r.width - 32) + 'px';
    card.style.maxHeight = Math.min(680, r.height - 48) + 'px';
  }

  function open(m) {
    mode = m;
    if (card) return render();
    back = chatBox();
    veil = document.createElement('div');
    veil.id = 'tp-veil';
    card = document.createElement('div');
    card.id = 'tp-card';
    card.setAttribute('role', 'dialog');
    card.setAttribute('aria-label', 'Themes');
    card.innerHTML = '<div class="tp-head"><b>Themes</b><button data-mode="grid">Previews</button><button data-mode="list">List</button><button class="tp-x" aria-label="Close">×</button></div><div class="tp-body"></div><div class="tp-foot"></div>';
    veil.addEventListener('mousedown', e => { e.preventDefault(); close(); });
    card.addEventListener('click', e => {
      const t = e.target.closest('.tp-t');
      if (t) { apply(t.dataset.id); close(); return; }
      const h = e.target.closest('.tp-head button');
      if (!h) return;
      if (h.classList.contains('tp-x')) close(); else { mode = h.dataset.mode; render(); }
    });
    card.addEventListener('mouseover', e => { const t = e.target.closest('.tp-t'); if (t) foot(t.dataset.id); });
    card.addEventListener('mouseleave', () => tiles[sel] && foot(tiles[sel].dataset.id));
    card.addEventListener('keydown', e => {
      if (e.key.startsWith('Arrow')) step(e.key);
      else if (e.key === 'Enter' || e.key === ' ') { apply(tiles[sel].dataset.id); close(); }
      else if (e.key === 'Escape') close();
      else if (e.key === 'Tab') select(sel + (e.shiftKey ? -1 : 1));
      else return;
      e.preventDefault();
      e.stopPropagation();
    });
    document.body.append(veil, card);
    place();
    render();
  }

  function close() {
    if (!card) return;
    io && io.disconnect();
    card.remove();
    veil.remove();
    card = veil = io = null;
    tiles = [];
    sel = 0;
    if (back && back.isConnected) back.focus();
    back = null;
  }
  addEventListener('keydown', e => { if (card && e.key === 'Escape') { e.preventDefault(); e.stopImmediatePropagation(); close(); } }, true);
  addEventListener('resize', () => card && place());

  // ---- the engine: may load after this file; its scene list fills in later ----
  let hooked = null;
  function hook() {
    const T = eng();
    if (!T || hooked === T) return;
    hooked = T;
    try {
      T.onChange(() => {
        if (!card) return;
        const cur = current() || '';
        tiles.forEach(t => t.classList.toggle('tp-cur', t.dataset.id === cur));
      });
    } catch {}
    if (card) render();
  }
  hook();
  addEventListener('bionic-theme-ready', hook);
  addEventListener('bionic-theme-scenes', () => card && render());

  window.__themePicker = { run, open, close, nearest: t => nearestTheme(themes(), t), keyOf, editsBetween };
})();
