// Images: an "Images" section under the chats in Bionic's left sidebar, a chat-style image page that
// opens over the main area, and a filter that keeps non-chat models out of the chat model pickers.
//
// Bionic's Content-Security-Policy allows only local files (and data:) for scripts and images, and no
// fetch to http://127.0.0.1. kit's Bionic patch adds frame-src http://127.0.0.1:7860, so the page itself
// runs in an iframe; everything else comes from files kit writes:
//   DIR/token.js           sets window.__kitImagesToken (loaded fresh every time)
//   DIR/sessions.js        sets window.__kitImages = { sessions: [{id,title,updated,count,cover,project}], projects, dir }
//                          (kit rewrites it on every change; dir is the sessions folder)
//   <dir>/<id>/<cover>     cover thumbnails (<img>)
//   /#token=T[&session=ID] the page (iframe)
// DIR is window.__kitImagesDir when kit sets it, else <.lmstudio>/image-gen found from this file's own address.
//
// PAGE CONTRACT. The iframe URL hash carries everything; the page reads it on load and on hashchange:
//   #token=T                                      a new session
//   #token=T&session=ID                           open session ID
//   #token=T&session=ID&action=rename&title=NEW   rename session ID to NEW (URL-encoded), then post "changed"
//   #token=T&session=ID&action=delete             delete session ID, then post "deleted" (or "changed")
// The page tells this mod what happened with
//   window.parent.postMessage({ type: 'kit-images', event, id, title }, '*')
//   event "ready":   the page is up (posted once per load); later addresses only change its hash
//   event "changed": a session was created, renamed or updated (the list refreshes; with a title, or for a
//                    session just created, id is the one on show and gets the highlight)
//   event "deleted": session id is gone (the list refreshes; the overlay closes if it showed id)
// Switching sessions, rename and delete change only the hash of a live page: no reload, so a running job
// keeps going. The page drops the action from its address itself once done. A rename or delete started
// while the overlay is closed runs in the hidden iframe, which goes back to about:blank once it settles
// (message, or 8 s without one): the chat is never covered.
// Leaving (another sidebar item, a Bionic tab, a route change) sets the iframe to about:blank, so the
// page's pagehide handler tells the server and the server frees the GPU. Esc is left to the page.
(() => {
  if (window.__kitImagesMod) return;
  window.__kitImagesMod = true;

  const HOME = 'file:///C:/Users/Huntress/.lmstudio/image-gen'; // last resort only (a copy pasted into DevTools)
  const ME = document.currentScript && document.currentScript.src; // <.lmstudio>/apps/bionic/Bionic's Mods/images.js
  const DIR = String(window.__kitImagesDir || (ME && ME.startsWith('file:') ? new URL('../../../image-gen', ME).href : HOME)).replace(/\/+$/, '');
  const BASE = 'http://127.0.0.1:7860';
  const BLANK = 'about:blank';
  const BAR = 42; // Bionic's title bar height (a layout constant in its bundle): the page starts below it
  const SHOW = 8;
  // Perf switch, read once: localStorage bionicPerfLegacy = '1' restores the old behaviour exactly (the 3 s ensure
  // timer always runs, every refresh redraws the list). Default: the timer runs only while the window is in front and
  // visible, and a refresh whose list is unchanged leaves the rows and thumbnails alone.
  const LEGACY = (() => { try { return localStorage.getItem('bionicPerfLegacy') === '1'; } catch (e) { return false; } })();
  const hot = () => LEGACY || (document.hasFocus() && !document.hidden);

  const ICON = {
    plus: '<path d="M5 12h14M12 5v14"/>',
    more: '<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>',
    pic: '<rect width="18" height="18" x="3" y="3" rx="2"/><circle cx="9" cy="9" r="2"/><path d="m21 15-3.1-3.1a2 2 0 0 0-2.8 0L6 21"/>',
    chev: '<path d="m6 9 6 6 6-6"/>',
    folder: '<path d="m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2"/>',
  };
  const svg = (k, cls) => '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"' + (cls ? ` class="${cls}"` : '') + '>' + ICON[k] + '</svg>';
  // Bionic's sidebar headers, "New Project" row and project rows (classes copied from its live DOM), so the
  // Images section is drawn by Bionic's own CSS: Chats' disclosure header with its chevron, "+" on the right.
  const FOCUS = 'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2';
  const HEAD = {
    row: 'group relative flex w-full items-center',
    btn: `overflow-visible whitespace-nowrap relative ring-offset-background transition-none ${FOCUS} disabled:pointer-events-none duration-150 ease-in-out pointer-events-auto bg-transparent data-[interaction=enabled]:active:shadow-none border border-transparent group/sidebar-disclosure flex min-h-[30px] w-full flex-none select-none items-center justify-start gap-1 rounded-[8px] pl-[7px] text-left text-[13px] font-normal text-bio-foreground-4 disabled:opacity-100 pr-10`,
    chev: 'h-3.5 w-3.5 flex-none translate-y-px transition-[transform,opacity]',
    chevOpen: 'opacity-0 group-hover/sidebar-disclosure:opacity-100 group-focus-visible/sidebar-disclosure:opacity-100',
    // the "+" of Chats' header, always shown (Chats shows its button on hover only)
    plus: `overflow-visible inline-flex items-center justify-center whitespace-nowrap ring-offset-background ${FOCUS} disabled:pointer-events-none disabled:opacity-50 duration-150 ease-in-out pointer-events-auto bg-transparent text-neutral-contrast border border-transparent w-[20px] h-[20px] flex-none text-[12px] rounded-[5px] z-10 transition-[background-color,color,opacity] hover:bg-bio-sheet-3 absolute right-2 top-1/2 -translate-y-1/2`,
    // the same button on a project row: shown on hover, like Bionic's "Create session in <project>"
    rowPlus: `overflow-visible inline-flex items-center justify-center whitespace-nowrap relative ring-offset-background ${FOCUS} disabled:pointer-events-none disabled:opacity-50 duration-150 ease-in-out pointer-events-auto bg-transparent text-neutral-contrast border border-transparent w-[20px] h-[20px] flex-none text-[12px] rounded-[5px] z-10 opacity-0 transition-[background-color,color,opacity] hover:bg-bio-sheet-3 focus-visible:opacity-100 group-hover:opacity-100 group-focus-within:opacity-100`,
    icon: 'h-3.5 w-3.5 flex-none opacity-75',
    newProj: 'inline-flex items-center whitespace-nowrap border active:opacity-100 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-inset focus-visible:ring-bio-ring disabled:pointer-events-none disabled:opacity-bio-muted border-transparent bg-transparent [&_svg]:h-4 [&_svg]:w-4 mb-1 h-auto min-h-[30px] w-full flex-none select-none justify-start gap-2 rounded-[8px] px-[7px] py-1 text-left text-[13px] font-normal text-bio-foreground-2 transition-colors hover:bg-bio-sheet-2 hover:text-bio-foreground',
    projRow: 'group relative flex w-full items-center rounded-[8px] hover:bg-bio-sheet-2',
    projBtn: `overflow-visible justify-center whitespace-nowrap relative ring-offset-background transition-none ${FOCUS} disabled:pointer-events-none duration-150 ease-in-out pointer-events-auto bg-transparent data-[interaction=enabled]:active:shadow-none border border-transparent flex min-h-[30px] min-w-0 flex-1 items-center gap-2 rounded-[8px] py-1 pl-[7px] pr-2 text-left text-[13px] font-normal text-bio-foreground disabled:opacity-100`,
  };
  // Bionic's own chat item classes (from its bundle); native() prefers the live ones so themes follow
  const NAT = {
    row: 'group/session-row relative flex items-center gap-0.5 @container/session-row pr-2',
    btn: 'flex h-auto min-h-[30px] min-w-0 flex-1 items-center justify-start gap-1.5 rounded-[8px] border border-transparent text-left text-[13px] font-normal leading-5 text-inherit hover:bg-transparent hover:text-inherit active:bg-none active:shadow-none disabled:opacity-70 group-focus-within/session-row:pr-0 group-hover/session-row:pr-0 pl-2 pr-1 py-1 cursor-pointer',
  };

  const style = document.createElement('style');
  style.textContent = `
[data-im-hide] { display: none !important; }
#im-sec { flex: 0 0 auto; max-height: 40vh; overflow: hidden auto; padding: 0 0 6px; scrollbar-width: thin; }
#im-sec .im-sep { height: 1px; margin: 10px 7px 0; background: rgb(var(--bio-border, 64 64 64)); }
#im-sec .im-opt svg { width: 14px; height: 14px; }
#im-sec .im-opt { display: none; flex: none; align-items: center; justify-content: center; width: 24px; height: 24px; border-radius: 6px; color: rgb(var(--bio-foreground-3)); }
#im-sec .im-opt:hover { color: rgb(var(--bio-foreground)); }
#im-sec [data-id]:hover .im-opt, #im-sec .im-opt:focus-visible { display: inline-flex; }
#im-sec .im-thumb { flex: none; width: 18px; height: 18px; border-radius: 4px; overflow: hidden; display: inline-flex; align-items: center; justify-content: center; background: rgb(var(--bio-sheet-2)); opacity: .85; }
#im-sec .im-thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
#im-sec .im-thumb svg { width: 12px; height: 12px; }
#im-sec .im-more { display: block; width: 100%; text-align: left; font-size: 12px; padding: 4px 9px; border-radius: 8px; color: rgb(var(--bio-foreground-4)); }
#im-sec .im-more:hover { background: rgb(var(--bio-sheet-2)); color: rgb(var(--bio-foreground-2)); }
#im-sec .im-note { font-size: 12px; padding: 4px 9px 6px; color: rgb(var(--bio-foreground-4)); }
#im-sec .im-rename { flex: 1; min-width: 0; margin: 2px 4px; padding: 3px 7px; font-size: 13px; border-radius: 7px; outline: none; color: inherit; background: rgb(var(--bio-sheet-2)); border: 1px solid rgb(var(--bio-border)); }
#im-ov { position: fixed; z-index: 45; display: none; background: rgb(var(--bio-background, 18 18 18)); }
#im-ov iframe { position: absolute; inset: 0; width: 100%; height: 100%; border: 0; background: rgb(var(--bio-background, 18 18 18)); }
#im-ov .im-off { position: absolute; inset: 0; display: none; flex-direction: column; align-items: center; justify-content: center; gap: 10px; font-size: 13px; color: rgb(var(--bio-foreground-3, 160 160 168)); background: rgb(var(--bio-background, 18 18 18)); }
html body div#im-ov.im-glass { background: rgb(var(--im-g) / var(--im-ga)) !important; backdrop-filter: blur(var(--im-gb)) saturate(1.2) !important; }
#im-ov.im-glass iframe, #im-ov.im-glass .im-off { background: transparent; }
#im-ov .im-off button { padding: 5px 12px; border-radius: 8px; color: rgb(var(--bio-foreground, 230 230 230)); background: rgb(var(--bio-sheet-2)); }
#im-menu { position: fixed; z-index: 60; min-width: 150px; max-width: 260px; padding: 4px; border-radius: 10px; font-size: 13px; color: rgb(var(--bio-foreground)); background: rgb(var(--bio-background)); border: 1px solid rgb(var(--bio-border)); box-shadow: 0 8px 28px rgba(0,0,0,.4); }
#im-menu .im-mi { display: block; width: 100%; text-align: left; padding: 6px 10px; border-radius: 7px; }
#im-menu .im-mi:hover { background: rgb(var(--bio-sheet-2)); }
#im-menu .im-danger { color: #f87171; }
#im-menu .im-mq { padding: 6px 10px; color: rgb(var(--bio-foreground-3)); overflow-wrap: anywhere; }`;
  document.head.appendChild(style);

  const el = (tag, cls, text) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  };
  const btn = (cls, text, a, label) => {
    const b = el('button', cls, text);
    b.type = 'button';
    if (a) b.dataset.a = a;
    if (label) { b.title = label; b.setAttribute('aria-label', label); }
    return b;
  };
  const leftPanel = () => document.querySelector('[data-bionic-shell-panel="left"]');
  const load = src => new Promise(done => {
    const s = document.createElement('script');
    const end = ok => { clearTimeout(t); s.remove(); done(ok); };
    const t = setTimeout(end, 5000, false);
    s.onload = () => end(true);
    s.onerror = () => end(false);
    s.src = src;
    document.head.appendChild(s);
  });

  // ---------- the image server: token and session list ----------
  let token = '', sessions = [], sdir = DIR + '/sessions', off = false, ready = false, last = 0, busy = null;
  let active = null;               // null: page hidden; '': new session; otherwise the session id on show
  let projects = [];               // image projects: [{id,name,created}]
  let expanded = false, renaming = null, pending = null, navSig = '', menuEl = null;
  let naming = false;              // the "New project" row is an input
  const folded = new Set();        // project ids folded shut
  let closed = false;              // the whole section folded under its header (kept across reloads)
  try { closed = localStorage.getItem('kitImages.closed') === '1'; } catch (e) { /* storage blocked */ }

  function refresh() {
    if (busy) return busy;
    window.__kitImagesToken = '';
    window.__kitImages = null;
    return busy = (async () => {
      try {
        const tok = (await load(`${DIR}/token.js?t=${Date.now()}`)) && window.__kitImagesToken;
        // Bionic's CSP blocks http scripts and images in this window: kit writes the list to a local file
        const ok = tok && (await load(`${DIR}/sessions.js?t=${Date.now()}`)) && window.__kitImages && Array.isArray(window.__kitImages.sessions);
        off = !ok;
        if (ok) {
          token = tok;
          sessions = window.__kitImages.sessions;
          projects = Array.isArray(window.__kitImages.projects) ? window.__kitImages.projects : [];
          if (typeof window.__kitImages.dir === 'string' && window.__kitImages.dir) sdir = window.__kitImages.dir.replace(/\/+$/, '');
        }
      } catch (e) { off = true; }
      ready = true;
      last = Date.now();
      // compare before write: the same list, server state and row classes as the last draw leaves the DOM (rows and
      // thumbnail <img>s) alone; only the open-session highlight is refreshed, as draw() would have done
      if (LEGACY || listSig(native()) !== drawnSig) draw(); else mark();
    })().finally(() => { busy = null; });
  }

  // What draw() shows, as one string: everything draw() reads that a refresh can change (the loaded list, the
  // folder names, the thumbnails' folder, the server state, whether a thumbnail can load, Bionic's row classes).
  // The other things draw() reads (fold, expand, rename, new project) always redraw by themselves when they change.
  // rename() edits a session in place before the server answers; that edit is part of this string, so the server's
  // answer is compared with what is on screen, not with what was loaded last.
  let drawnSig = null;
  const listSig = L => (off ? '0' : '1') + (ready ? '1' : '0') + (token ? '1' : '0') + '|' + L.row + '|' + L.btn + '|' + sdir + '|' + JSON.stringify(sessions) + JSON.stringify(projects);

  // ---------- the sidebar section ----------
  const sec = el('section');
  sec.id = 'im-sec';
  sec.setAttribute('role', 'group');
  sec.setAttribute('aria-label', 'Images');

  // classes of a live chat item, so the rows look like Bionic's own
  function native() {
    const b = document.querySelector('[data-bionic-shell-panel="left"] button[data-bionic-session-id]');
    return b && b.parentElement ? { row: b.parentElement.className || NAT.row, btn: b.className || NAT.btn } : NAT;
  }

  function thumb(s) {
    const t = el('span', 'im-thumb');
    if (s.cover && token) {
      const i = new Image();
      i.loading = 'lazy';
      i.decoding = 'async';
      i.alt = '';
      i.onerror = () => { t.innerHTML = svg('pic'); if (!LEGACY) drawnSig = null; }; // a failed thumbnail is retried by the next refresh
      i.src = `${sdir}/${encodeURIComponent(s.id)}/${String(s.cover).split('/').map(encodeURIComponent).join('/')}`;
      t.append(i);
    } else t.innerHTML = svg('pic');
    return t;
  }

  function row(s, L) {
    const name = s.title || 'Untitled';
    const w = el('div', 'group relative flex items-start rounded-[8px] hover:bg-bio-sheet-2');
    w.dataset.id = s.id;
    const box = el('div', 'min-w-0 flex-1'), r = el('div', L.row);
    if (renaming === s.id) {
      r.append(field(s.title || '', 'Rename image session', v => rename(s.id, v), () => { if (renaming === s.id) { renaming = null; draw(); } }));
    } else {
      const b = btn(L.btn, null, 'open', `Open image session ${name}`);
      const n = el('span', 'min-w-0 flex-1 text-left'), n2 = el('span', 'flex min-w-0 items-center gap-1');
      n2.append(el('span', 'bionic-cap-centered-text min-w-0 flex-1 truncate', name));
      n.append(n2);
      b.append(thumb(s), n);
      b.title = s.count ? `${name} (${s.count})` : name;
      const o = btn('im-opt', null, 'menu', `Image options for ${name}`);
      o.innerHTML = svg('more');
      r.append(b, o);
    }
    box.append(r);
    w.append(box);
    return w;
  }

  // an input in the list (rename, new project name): Enter commits, Esc or leaving it cancels
  function field(value, label, commit, cancel) {
    const i = el('input', 'im-rename');
    i.value = value;
    i.setAttribute('aria-label', label);
    let done = false;
    i.addEventListener('keydown', e => {
      e.stopPropagation();
      if (e.key === 'Enter') { done = true; commit(i.value); } else if (e.key === 'Escape') { done = true; cancel(); }
    });
    i.addEventListener('blur', () => { if (!done) { done = true; cancel(); } });
    setTimeout(() => { i.focus(); i.select(); });
    return i;
  }

  // Bionic's header: "Images" and a chevron (folds the section), "+" (a new image session) on the right
  function header() {
    const h = el('div', HEAD.row);
    const t = btn(HEAD.btn, 'Images', 'fold');
    t.setAttribute('aria-expanded', String(!closed));
    t.insertAdjacentHTML('beforeend', svg('chev', HEAD.chev + ' ' + (closed ? '-rotate-90' : HEAD.chevOpen)));
    const plus = btn(HEAD.plus, null, 'new', 'New image session');
    plus.innerHTML = svg('plus', HEAD.icon);
    h.append(t, plus);
    return h;
  }

  // a project: Bionic's folder row (folder icon, name in medium weight, "+" on hover), its sessions indented
  function folder(p, list, L) {
    const s = el('section', 'flex flex-col gap-1');
    s.dataset.pid = p.id;
    const r = el('div', HEAD.projRow), open = !folded.has(p.id);
    const b = btn(HEAD.projBtn, null, 'proj', null);
    b.setAttribute('aria-expanded', String(open));
    b.innerHTML = svg('folder', HEAD.icon);
    b.append(el('span', 'min-w-0 flex-1 truncate font-medium', p.name || 'Untitled project'));
    const tools = el('div', 'flex flex-none items-center gap-1 pr-2');
    const plus = btn(HEAD.rowPlus, null, 'projnew', `New image session in ${p.name || 'this project'}`);
    plus.innerHTML = svg('plus', HEAD.icon);
    tools.append(plus);
    r.append(b, tools);
    s.append(r);
    if (open && list.length) {
      const g = el('div', 'pl-[21px]');
      g.setAttribute('role', 'group');
      g.setAttribute('aria-label', p.name || 'Untitled project');
      for (const x of list) g.append(row(x, L));
      s.append(g);
    }
    return s;
  }

  function draw() {
    if ((renaming !== null || naming) && sec.querySelector('.im-rename')) return; // keep what is being typed
    const L = native(), f = document.createDocumentFragment();
    f.append(el('div', 'im-sep'));
    const body = el('div', 'pt-3');
    body.append(header());
    if (!closed) {
      if (!off) {
        if (naming) body.append(field('', 'New image project name', v => { naming = false; draw(); const t = v.trim(); if (t) act('', 'new-project', '&action=new-project&name=' + encodeURIComponent(t)); }, () => { naming = false; draw(); }));
        else {
          const np = btn(HEAD.newProj, null, 'newproj', null);
          np.innerHTML = svg('plus', HEAD.icon);
          np.append(el('span', 'min-w-0 flex-1 truncate', 'New project'));
          body.append(np);
        }
      }
      const known = new Set(projects.map(p => p.id)), loose = sessions.filter(s => !s.project || !known.has(s.project));
      if (projects.length) {
        const g = el('div', 'flex flex-col gap-1');
        for (const p of projects) g.append(folder(p, sessions.filter(s => s.project === p.id), L));
        body.append(g);
      }
      for (const s of loose.slice(0, expanded ? loose.length : SHOW)) body.append(row(s, L));
      if (loose.length > SHOW) body.append(btn('im-more', expanded ? 'Show less' : `Show all (${loose.length})`, 'more'));
      if (off) body.append(el('div', 'im-note', 'Image server not running'));
      else if (ready && !sessions.length) body.append(el('div', 'im-note', 'No image sessions yet'));
    }
    f.append(body);
    sec.replaceChildren(f);
    mark();
    if (!LEGACY) drawnSig = listSig(L);
  }

  // highlight the open session (the topic-selected look of Bionic's own list)
  function mark() {
    for (const w of sec.querySelectorAll('[data-id]')) {
      const on = w.dataset.id === active;
      w.classList.toggle('bg-bio-sheet-3', on);
      w.classList.toggle('text-bio-foreground', on);
      w.classList.toggle('hover:bg-bio-sheet-2', !on);
    }
  }

  sec.addEventListener('click', e => {
    const b = e.target.closest('[data-a]');
    if (!b) return;
    const w = b.closest('[data-id]'), id = w && w.dataset.id;
    const pw = b.closest('[data-pid]'), pid = pw && pw.dataset.pid;
    switch (b.dataset.a) {
      case 'fold':
        closed = !closed;
        try { localStorage.setItem('kitImages.closed', closed ? '1' : '0'); } catch (e) { /* storage blocked */ }
        draw();
        break;
      case 'new': open(''); break;
      case 'newproj': naming = true; draw(); break;
      case 'proj': if (folded.has(pid)) folded.delete(pid); else folded.add(pid); draw(); break;
      case 'projnew': open('', '&project=' + encodeURIComponent(pid)); break;
      case 'open': open(id); break;
      case 'menu': { const r = b.getBoundingClientRect(); menu(id, r.left, r.bottom + 4); break; }
      case 'more': expanded = !expanded; draw(); break;
    }
  });
  sec.addEventListener('contextmenu', e => {
    const w = e.target.closest('[data-id]');
    if (!w) return;
    e.preventDefault();
    e.stopPropagation();
    menu(w.dataset.id, e.clientX, e.clientY);
  });
  sec.addEventListener('mouseenter', () => { if (Date.now() - last > 15000) refresh(); });

  // Put the section right under the Chats section (the only element with data-collapsed), as a sibling
  // of the box that holds Projects + Chats, so Bionic's own height maths shrinks that box to make room.
  let panel = null;
  const mo = new MutationObserver(() => {
    if (mo.q) return;
    mo.q = requestAnimationFrame(() => { mo.q = 0; ensure(); });
  });
  function ensure() {
    const p = leftPanel();
    if (!p) return;
    if (p !== panel) { panel = p; mo.disconnect(); mo.observe(p, { childList: true, subtree: true }); }
    const chats = p.querySelector('section[data-collapsed]');
    const host = chats && chats.parentElement, col = host && host.parentElement;
    if (col && (sec.parentElement !== col || sec.previousElementSibling !== host)) col.insertBefore(sec, host.nextSibling);
  }

  // ---------- the page overlay ----------
  const ov = el('div');
  ov.id = 'im-ov';
  const frame = document.createElement('iframe');
  frame.title = 'Images';
  frame.setAttribute('allow', 'clipboard-write; fullscreen');
  const msg = el('div', 'im-off');
  const retry = btn(null, 'Try again');
  retry.onclick = () => open(active === null ? '' : active);
  msg.append(el('div', null, 'Image server not running'), retry);
  ov.append(frame, msg);
  document.body.appendChild(ov);

  // cur: the address the iframe was sent to. live: the page said "ready" since its last full load.
  let cur = BLANK, live = false, page = BASE + '/';
  const focusPage = () => { try { frame.contentWindow.focus(); } catch (e) { /* cross-origin focus is best effort */ } };
  // h: the page's hash (#token=...), or null for about:blank (leaving: the page's pagehide tells the server).
  // A live page only changes its hash: a fragment navigation, no reload, the page gets a hashchange and a
  // running job keeps going. A page that never came up (kit not running: an error page) is loaded afresh;
  // a new query string forces that, since a hash-only change would not.
  // location.replace, not src: no history entries, so Bionic's back button keeps its own history.
  function nav(h) {
    if (h == null) {
      if (cur === BLANK) return;
      cur = BLANK;
      live = false;
      page = BASE + '/';
    } else {
      if (cur !== BLANK && !live) page = BASE + '/?r=' + Date.now();
      cur = page + h;
    }
    try { frame.contentWindow.location.replace(cur); } catch (e) { frame.src = cur; }
  }
  frame.addEventListener('load', () => { if (cur !== BLANK) focusPage(); });

  const hash = (id, more) => `#token=${token}${id ? '&session=' + encodeURIComponent(id) : ''}${more || ''}`;
  const sig = () => location.href + '|' + document.title;

  // the region right of the sidebar, below the title bar: Bionic's <main>, else the sidebar's edge
  let main = null;
  const ro = new ResizeObserver(() => place());
  function place() {
    const m = document.querySelector('main');
    if (m !== main) { ro.disconnect(); main = m; if (m) ro.observe(m); }
    let r = m && m.getBoundingClientRect();
    if (!r || !r.width) {
      const p = leftPanel(), l = p ? p.getBoundingClientRect().right : 0;
      r = { left: l, top: 0, width: innerWidth - l, height: innerHeight };
    }
    ov.style.left = r.left + 'px';
    ov.style.top = r.top + BAR + 'px';
    ov.style.width = r.width + 'px';
    ov.style.height = Math.max(0, r.height - BAR) + 'px';
  }

  // id '' opens a new session. Always sends the address, also for the session on show: the page may have
  // moved on by itself (a new session from its own button), and the same hash is a no-op for it.
  async function open(id, more) { // more: &project=ID for a new session in a project
    if (pending) { clearTimeout(pending.t); pending = null; } // moved on from a rename/delete
    closeMenu();
    active = id;
    mark();
    ov.style.display = 'block';
    msg.style.display = 'none';
    place();
    navSig = sig();
    await refresh(); // fresh token and list
    if (active !== id) return; // the user moved on while the server answered
    if (off) { nav(null); msg.style.display = 'flex'; return; }
    const was = cur;
    nav(hash(id, more));
    if (was !== BLANK) focusPage(); // no load event after a hash change
  }

  function leave() {
    if (active === null) return;
    active = null;
    if (pending) { clearTimeout(pending.t); pending = null; }
    closeMenu();
    ov.style.display = 'none';
    ro.disconnect();
    main = null;
    nav(null);
    mark();
    refresh(); // pick up what changed while the page was open
  }

  // any route or title change, or a click on another sidebar item or tab, leaves the page
  const onNav = () => { if (active !== null && sig() !== navSig) leave(); };
  if (window.navigation) navigation.addEventListener('currententrychange', onNav);
  addEventListener('popstate', onNav);
  addEventListener('hashchange', onNav);
  const title = document.querySelector('title');
  if (title) new MutationObserver(onNav).observe(title, { childList: true, subtree: true, characterData: true });
  document.addEventListener('click', e => {
    if (active === null || !e.target.closest || e.target.closest('#im-sec, #im-ov, #im-menu')) return;
    const p = leftPanel();
    if (e.target.closest('[role="tab"]') || (p && p.contains(e.target) && e.clientY > BAR && e.target.closest('button, a, [role="button"], [role="treeitem"]'))) leave();
  }, true);

  // ---------- rename and delete: the page does the work (the CSP rules out fetch) ----------
  // With the overlay open the live page gets the action as a hash change. With it closed (the user is in a
  // chat) the action runs in the hidden iframe, which settle() sends back to about:blank: the chat stays.
  async function act(id, kind, more) {
    closeMenu();
    if (pending) clearTimeout(pending.t);
    const p = pending = { id, kind, bg: active === null, t: setTimeout(settle, 8000) };
    if (!p.bg && kind === 'rename') { active = id; mark(); } // the page shows the session it renamed
    if (!token) await refresh(); // no fresh list here: it would undo the new title shown meanwhile
    if (pending !== p) return; // the user moved on
    if (off || !token) {
      clearTimeout(p.t);
      pending = null;
      if (!p.bg) { nav(null); msg.style.display = 'flex'; }
      return;
    }
    nav(hash(id, more));
  }
  function rename(id, text) {
    renaming = null;
    const s = sessions.find(v => v.id === id), t = text.trim();
    if (!s || !t || t === s.title) return draw();
    s.title = t; // shown at once; the refresh after the action brings the server's truth
    draw();
    act(id, 'rename', '&action=rename&title=' + encodeURIComponent(t));
  }
  function settle() {
    const p = pending;
    if (!p) return;
    clearTimeout(p.t);
    pending = null;
    refresh().then(() => {
      if (p.bg) { if (active === null) nav(null); return; } // done in the hidden page: unload it
      if (p.kind === 'delete' && p.id === active && !sessions.some(v => v.id === p.id)) leave();
    });
  }

  addEventListener('message', e => {
    const d = e.data;
    if (e.origin !== BASE || !d || d.type !== 'kit-images') return;
    if (e.source === frame.contentWindow) live = true; // the page is up: from now on only its hash changes
    if (d.event === 'ready') return sendTheme();
    if (d.event !== 'changed' && d.event !== 'deleted') return; // events this mod doesn't know
    const id = d.id == null ? null : String(d.id);
    if (pending && (id === null || id === pending.id || d.event === 'deleted')) return settle();
    if (d.event === 'deleted') {
      refresh().then(() => { if (active && !sessions.some(v => v.id === active)) leave(); });
      return;
    }
    // highlight the session on show: one just created, or one the page names with its title. A job that
    // finished in a session the user left posts only its id: the highlight stays where it is.
    if (id !== null && active !== null && (active === '' || d.title != null)) active = id;
    refresh();
  });

  // ---------- themes (theme-engine.js): the Images page as glass over the scene ----------
  // An iframe can't blur what lies behind it, so the overlay does: a transparent tint of the theme's glass
  // colour with its blur. The page gets the theme ({type:'bionic-theme'}) on every change and when it says
  // "ready", and turns its own panels into glass. No theme: the opaque look.
  let theme = null;
  function themeNow() {
    try {
      const T = window.__bionicTheme, id = T && T.current(), t = id && T.list().find(x => x.id === id);
      return t ? { id: t.id, window: t.window, glass: t.glass } : null;
    } catch (e) { return null; }
  }
  function sendTheme() {
    if (cur !== BLANK) try { frame.contentWindow.postMessage({ type: 'bionic-theme', theme }, BASE); } catch (e) { /* page gone */ }
  }
  function paintTheme(t) {
    theme = t && typeof t === 'object' ? t : null;
    ov.classList.toggle('im-glass', !!theme);
    frame.style.colorScheme = theme ? (theme.window === 'light' ? 'light' : 'dark') : ''; // same as the page: else Chrome backs it opaque
    if (theme) {
      const g = theme.glass || {}, light = theme.window === 'light';
      let tint = typeof g.tint === 'string' ? g.tint.trim() : '';
      if (/^#[0-9a-f]{3}$/i.test(tint)) tint = '#' + [...tint.slice(1)].map(c => c + c).join('');
      const rgb = /^#[0-9a-f]{6}$/i.test(tint) ? [1, 3, 5].map(i => parseInt(tint.slice(i, i + 2), 16)) : null;
      // a tint that fights the window kind falls back to the default, as the page does
      const ok = rgb && (rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722) / 255 > 0.4 === light;
      ov.style.setProperty('--im-g', (ok ? rgb : light ? [244, 244, 245] : [23, 23, 23]).join(' '));
      ov.style.setProperty('--im-ga', String(Math.min(0.9, Math.max(0.2, Number.isFinite(+g.opacity) ? +g.opacity : 0.5))));
      ov.style.setProperty('--im-gb', Math.min(40, Math.max(0, Number.isFinite(+g.blur) ? +g.blur : 16)) + 'px');
    }
    sendTheme();
  }
  addEventListener('bionic-theme-change', e => paintTheme(e.detail));
  addEventListener('bionic-theme-ready', () => paintTheme(themeNow()));
  paintTheme(themeNow());

  // ---------- the "..." menu: Rename, Delete ----------
  function closeMenu() { if (menuEl) { menuEl.remove(); menuEl = null; } }
  function menu(id, x, y) {
    closeMenu();
    const s = sessions.find(v => v.id === id);
    if (!s) return;
    const m = menuEl = el('div');
    m.id = 'im-menu';
    const item = (text, fn, cls) => { const b = btn('im-mi' + (cls ? ' ' + cls : ''), text); b.onclick = fn; return b; };
    m.append(
      item('Rename', () => { closeMenu(); renaming = id; draw(); }),
      item('Delete', () => m.replaceChildren(
        el('div', 'im-mq', `Delete "${s.title || 'Untitled'}"?`),
        item('Delete', () => { closeMenu(); act(id, 'delete', '&action=delete'); }, 'im-danger'),
        item('Cancel', closeMenu)), 'im-danger'));
    document.body.appendChild(m);
    m.style.left = Math.max(8, Math.min(x, innerWidth - m.offsetWidth - 8)) + 'px';
    m.style.top = Math.max(8, Math.min(y, innerHeight - m.offsetHeight - 8)) + 'px';
  }
  document.addEventListener('mousedown', e => { if (menuEl && !menuEl.contains(e.target)) closeMenu(); }, true);
  document.addEventListener('keydown', e => { if (e.key === 'Escape') closeMenu(); }, true);

  // ---------- chat model filter ----------
  // window.__kitChatOnly = { hide: [...], chat: [...], order: [...] } (chat-models.js). When a dropdown, listbox
  // or menu opens, options matching `hide` are hidden, but only in a picker that also lists a `chat` model, so
  // the Voice settings picker keeps Parakeet and Qwen3 ASR. Bionic's chat model picker is a virtualised
  // list (react-window: rows at translateY(index * 24px)), so the rows below a hidden one are moved up.
  // `order` pins models to the top in that order (Bionic sorts by last-loaded time, so it would shuffle):
  // each row gets a display slot, the same way, and only when every row is rendered. localStorage
  // bionicModelOrder = '0' turns the reorder off (read each time a picker opens).
  const OPT = '[data-bionic-model-picker-option-row],[role="option"],[role="menuitem"],[role="menuitemradio"],[role="menuitemcheckbox"]';
  const BOX = '[role="list"],[role="listbox"],[role="menu"],[role="dialog"]';
  const POP = OPT + ',[data-radix-popper-content-wrapper],[role="listbox"],[role="menu"]'; // what is worth watching
  let cfgSrc = null, cfg = null;
  const nrm = s => String(s).toLowerCase().replace(/[-_\s]+/g, ' ').trim();
  function lists() {
    const c = window.__kitChatOnly;
    if (c !== cfgSrc) {
      cfgSrc = c;
      const low = a => (Array.isArray(a) ? a : []).map(x => { const s = String(x); return s.charCodeAt(0) === 61 ? '=' + nrm(s.slice(1)) : nrm(s); });
      cfg = c && { hide: low(c.hide), chat: low(c.chat), order: low(c.order) };
    }
    return cfg;
  }
  const orderOn = () => { try { return localStorage.getItem('bionicModelOrder') !== '0'; } catch (e) { return true; } };
  // An entry matches a row when the row's text holds it (case ignored). An entry starting with '=' matches only a row
  // whose model name is exactly the rest ('=Qwen 4 Optimal' never matches "Qwen 4 Optimal-B"). The name is the row's
  // name span (Bionic's marquee text, span.truncate) without the quant/format labels; a row without that span is
  // compared by its whole text, which then holds the labels too: no match, so the row is shown (fails safe).
  const hit = (txt, nm, k) => (k.charCodeAt(0) === 61 ? nm === k.slice(1).trim() : txt.includes(k));
  // Names compare case-, hyphen- and underscore-blind: Bionic shows the key "Qwen 4 Optimal-B" as "Qwen 4 Optimal B".
  const nameOf = (r, t) => { const s = r.querySelector && r.querySelector('span.truncate'); return s ? nrm(s.textContent) : t.trim(); };
  // index of the first `order` entry the row matches, o.length when none (rows with no entry follow the pinned ones)
  const rank = (t, nm, o) => { for (let k = 0; k < o.length; k++) if (hit(t, nm, o[k])) return k; return o.length; };

  // Bionic opens the list scrolled (react-window scrollToRow centres the selected row; its overscan of 15 renders
  // every row of a short list, so 12 rows in the 10-row window can sit up to 2 rows down), and a later focus or
  // scrollToRow can scroll it again. Moving the rows never moved that offset, so with the order applied the
  // first slots (the pinned models) could sit above the viewport. While the order is applied the list is held
  // at the top until the first wheel, key, press or touch; then the user scrolls freely.
  // The hold is kept per scroll container (several lists can share one Radix viewport) and ends for all of them at
  // once: every user input counts in `inputs`, and a container is held only while `inputs` is still what it was when
  // the container was first seen. So a hold can never start after user input and none can be left behind.
  let inputs = 0;
  const release = e => { if (!(e && e.repeat)) inputs++; }; // a held key repeating is not a new input
  for (const ev of ['wheel', 'keydown', 'pointerdown', 'touchstart']) document.addEventListener(ev, release, { capture: true, passive: true });
  const scrollers = new WeakMap(); // scroll container -> { in0: `inputs` when first seen, on: the lists in it that are ordered }
  function holdTop(box, st) {
    const sc = st.sc || (st.sc = box.closest('[data-radix-scroll-area-viewport]') || box); // Radix's viewport is what scrolls
    let rec = scrollers.get(sc);
    if (!rec) {
      rec = { in0: inputs, on: new Set() };
      scrollers.set(sc, rec);
      sc.addEventListener('scroll', () => { if (rec.in0 === inputs && rec.on.size && sc.scrollTop) sc.scrollTop = 0; }, { passive: true });
    }
    if (st.on) rec.on.add(st); else rec.on.delete(st);
    if (st.on && rec.in0 === inputs && sc.scrollTop) sc.scrollTop = 0;
  }

  // Recomputed from the rows on screen every time (no memory of rows scrolled away): typing in the picker's
  // search reuses rows for other models, so what a position holds can change at any moment.
  function filter(box) {
    const c = lists();
    const rows = c && box.querySelectorAll(OPT);
    if (!rows || !rows.length) return;
    const txt = Array.from(rows, r => nrm(r.textContent));
    const st = box.__imf || (box.__imf = { chat: false, size: '', ours: '', order: orderOn() }); // marks a processed picker
    const nms = Array.from(rows, (r, i) => nameOf(r, txt[i]));
    if (!st.chat) st.chat = txt.some((t, i) => c.chat.some(k => hit(t, nms[i], k))); // stays a chat picker while it is open
    if (!st.chat) return;
    const hid = txt.map((t, i) => c.hide.some(k => hit(t, nms[i], k)));
    rows.forEach((r, i) => { if (r.hasAttribute('data-im-hide') !== hid[i]) r.toggleAttribute('data-im-hide', hid[i]); });
    if (!rows[0].hasAttribute('aria-posinset')) return;
    // react-window: the row at position p sits at translateY((p - 1) * h). The gaps are closed only when
    // every row is rendered. With part of a long list rendered, react-window picks the rows to draw by
    // their real position, so moved-up rows would scroll out of view and the tail could not be reached:
    // there the hidden rows leave gaps instead, and every row stays where react-window put it.
    const n = +rows[0].getAttribute('aria-setsize') || rows.length, h = parseFloat(rows[0].style.height) || 24;
    const pos = Array.from(rows, r => +r.getAttribute('aria-posinset'));
    // "every row rendered" = exactly n rows holding the positions 1..n once each (a stray option without a
    // position, or two rows recycled onto one position, is not)
    let all = rows.length === n;
    if (all) {
      const seen = new Uint8Array(n + 1);
      for (const p of pos) if (!Number.isInteger(p) || p < 1 || p > n || seen[p]++) { all = false; break; }
    }
    // Ordered or not is decided once per open picker, at its first pass (react-window renders the rows around the
    // scroll offset, overscan 15: a list of about 26-40 rows is wholly rendered only mid-scroll). A picker that
    // opens with part of its list rendered stays in Bionic's order, so rows never jump under a scrolling user.
    if (st.ord === undefined) st.ord = all && st.order && c.order.length > 0;
    const gone = all ? pos.filter((p, i) => hid[i]) : [];
    // With every row rendered and an `order`: the display slot of a shown row is its place after the hidden rows
    // are removed and the pinned ones are moved up (by their `order` entry, then Bionic's own position).
    let slot = null;
    if (all && st.ord) {
      const grp = txt.map((t, i) => rank(t, nms[i], c.order)), vis = [];
      rows.forEach((r, i) => { if (!hid[i]) vis.push(i); });
      vis.sort((a, b) => grp[a] - grp[b] || pos[a] - pos[b]);
      slot = [];
      vis.forEach((i, s) => { slot[i] = s; });
    }
    rows.forEach((r, i) => {
      if (hid[i] || !(pos[i] >= 1)) return; // hidden, or an option that is not a list row (no position): not moved
      const t = `translateY(${(slot ? slot[i] : pos[i] - 1 - gone.filter(x => x < pos[i]).length) * h}px)`;
      if (r.style.transform !== t) r.style.transform = t; // only real changes: our writes are observed too
    });
    const sizer = box.querySelector('[data-react-window-sizer]');
    if (sizer) {
      if (sizer.style.height !== st.ours) st.size = sizer.style.height; // react-window set it: its own height
      st.ours = all ? (n - gone.length) * h + 'px' : st.size;
      if (sizer.style.height !== st.ours) sizer.style.height = st.ours;
    }
    st.on = slot !== null;
    holdTop(box, st);
  }

  // filter the picker (box) of every option that appeared, changed its text, moved, or lost a sibling
  const boxOf = o => o.closest(BOX) || o.parentElement;
  function onRows(recs) {
    const boxes = new Set(), done = new Set();
    const scan = n => {
      if (!n || n.nodeType !== 1 || done.has(n)) return;
      done.add(n);
      const o = n.closest(OPT);
      if (o) boxes.add(boxOf(o));
      else for (const x of n.querySelectorAll(OPT)) boxes.add(boxOf(x));
    };
    for (const r of recs) {
      const t = r.target;
      if (r.type === 'attributes') { if (t.matches(OPT)) boxes.add(boxOf(t)); continue; }
      if (t) scan(t.nodeType === 3 ? t.parentNode : t); // a row's text edited or replaced, rows removed from a list
      if (r.addedNodes) for (const n of r.addedNodes) scan(n);
    }
    boxes.forEach(b => b && filter(b));
  }

  // Popups are portalled to <body>: watch its direct children only. A popup that holds options gets
  // its own observer for as long as it is open (rows appear later: virtual scroll, typing a filter).
  const seen = new WeakMap();
  function watch(root) {
    if (seen.has(root)) return;
    const w = new MutationObserver(onRows);
    w.observe(root, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ['style', 'aria-posinset', 'aria-setsize'] });
    seen.set(root, w);
    onRows([{ addedNodes: [root] }]);
  }
  new MutationObserver(recs => {
    for (const r of recs) {
      for (const n of r.removedNodes) {
        const w = seen.get(n);
        if (w) { w.disconnect(); seen.delete(n); }
      }
      for (const n of r.addedNodes) if (n.nodeType === 1 && (n.matches(POP) || n.querySelector(POP))) watch(n);
    }
  }).observe(document.body, { childList: true });
  load(`${DIR}/chat-models.js?t=${Date.now()}`);

  // ---------- start ----------
  addEventListener('focus', () => { if (Date.now() - last > 5000) refresh(); });
  document.addEventListener('visibilitychange', () => { if (!document.hidden && Date.now() - last > 5000) refresh(); });
  draw();
  refresh();
  // Bionic's sidebar appears a moment after the mods load: look for it for 15 s, then every 3 s
  // (a slow safety net: the panel being replaced, the page region moving)
  let tries = 0;
  (function boot() { ensure(); if (!panel && ++tries < 30) setTimeout(boot, 500); })();
  const tick = () => { ensure(); if (active !== null) { onNav(); place(); } };
  setInterval(LEGACY ? tick : () => { if (hot()) tick(); }, 3000);
  // back in front (focus, or the window turned visible): the skipped tick runs once at once
  if (!LEGACY) {
    addEventListener('focus', tick);
    document.addEventListener('visibilitychange', () => { if (hot()) tick(); });
  }
})();
