// kit agents panel for Bionic. Injected by `kit.exe --patch-bionic` (and again by kit itself
// after a Bionic update). Adds an Agents button beside the right-panel button; it opens a side
// panel showing kit's helper agents live. Data comes from a file kit writes (live.js), loaded
// with a script tag: Bionic's window isn't allowed to make network requests to localhost.
(() => {
  if (window.__kitPanel) return;
  window.__kitPanel = true;
  const LIVE = '__LIVE_URL__';
  const GPU_URL = '__GPU_URL__';
  const TOKEN_URL = '__TOKEN_URL__';
  let data = null, gpu = null, open = false, timer = 0, polled = 0, gpuN = 0;
  const expanded = {};
  // Perf switch, read once at load: localStorage bionicPerfLegacy = '1' puts every old timer, poll rate and page
  // search back exactly as they were. Default (unset): the background work below runs only while this window is in
  // front and visible, polls back off, and the nodes found by page-wide searches are kept while they stay valid.
  const LEGACY = (() => { try { return localStorage.getItem('bionicPerfLegacy') === '1'; } catch (e) { return false; } })();
  // the window is in front and visible (always true in legacy mode, so the gates below do nothing there)
  const hot = () => LEGACY || (document.hasFocus() && !document.hidden);

  const style = document.createElement('style');
  style.textContent = `
#kit-agents-btn { position: relative; }
#kit-agents-btn.kit-floating { position: fixed; top: 8px; right: 180px; z-index: 60; width: 26px; height: 26px; border: 0; border-radius: 6px; background: transparent; color: #a1a1aa; -webkit-app-region: no-drag; display: inline-flex; align-items: center; justify-content: center; }
#kit-agents-btn img, #kit-agents-panel .kit-logo { width: 18px; height: 18px; display: block; }
#kit-agents-btn.kit-spin img, #kit-agents-panel .kit-logo.kit-spin { animation: kit-rot 1.6s linear infinite; }
@keyframes kit-rot { to { transform: rotate(360deg); } }
#kit-agents-btn .kit-dot { position: absolute; top: 3px; right: 3px; width: 7px; height: 7px; border-radius: 50%; background: #f5b301; display: none; box-shadow: 0 0 0 2px #121212; }
#kit-agents-btn.kit-ask .kit-dot { display: block; background: #a78bfa; }
#kit-agents-btn.kit-open { color: #fafafa; background: rgba(255,255,255,0.08); }
@keyframes kit-pulse { 50% { opacity: .35; } }
#kit-agents-panel { position: fixed; top: 42px; right: 0; bottom: 0; width: 660px; max-width: calc(100vw - 120px); z-index: 55; background: #161616; border-left: 1px solid #2a2a2a; color: #e4e4e7; font-size: 13px; box-shadow: -8px 0 24px rgba(0,0,0,.35); -webkit-app-region: no-drag; }
#kit-agents-panel .kit-body { position: absolute; inset: 0; overflow-y: auto; padding: 14px 16px 24px; }
#kit-agents-panel .kit-grip { position: absolute; left: -3px; top: 0; bottom: 0; width: 7px; cursor: ew-resize; z-index: 2; }
#kit-agents-panel .kit-grip:hover, #kit-agents-panel .kit-grip.kit-drag { background: rgba(245,179,1,.35); }
#kit-agents-panel .kit-head { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; row-gap: 6px; margin-bottom: 4px; }
#kit-agents-panel .kit-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(132px, 1fr)); gap: 6px; margin-bottom: 8px; }
#kit-agents-panel .kit-chip { display: flex; align-items: center; gap: 6px; min-width: 0; background: #1c1c1c; border: 1px solid #262626; border-radius: 8px; padding: 5px 7px; font-size: 12px; }
#kit-agents-panel .kit-chip.kit-off { opacity: .5; }
#kit-agents-panel .kit-chip .kit-av { width: 16px; height: 16px; }
#kit-agents-panel .kit-chip b { flex: 1; min-width: 0; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
#kit-agents-panel .kit-chip .kit-cx { flex: none; color: #71717a; font-size: 11px; font-variant-numeric: tabular-nums; }
#kit-agents-panel .kit-card.kit-dense { padding: 7px 10px; margin-bottom: 6px; }
#kit-agents-panel .kit-card.kit-dense .kit-meta { margin: 4px 0 4px 30px; }
#kit-agents-panel .kit-head b { font-size: 15px; }
#kit-agents-panel .kit-tps { margin-left: 6px; padding: 1px 8px; border-radius: 99px; background: rgba(251,191,36,.12); color: #fbbf24; font-size: 12px; font-weight: 600; font-variant-numeric: tabular-nums; }
#kit-agents-panel .kit-count { margin-left: auto; padding: 1px 8px; border-radius: 99px; background: rgba(251,191,36,.12); color: #fbbf24; font-size: 12px; font-weight: 600; font-variant-numeric: tabular-nums; white-space: nowrap; }
#kit-agents-panel .kit-count i { font-style: normal; font-weight: 500; color: #d4d4d8; }
#kit-agents-panel .kit-count + .kit-refresh { margin-left: 6px; }
#kit-agents-panel .kit-refresh { margin-left: auto; background: rgba(255,255,255,.06); border: 1px solid rgba(255,255,255,.12); color: #d4d4d8; border-radius: 7px; font-size: 12px; padding: 2px 9px; cursor: pointer; }
#kit-agents-panel .kit-refresh:hover { background: rgba(255,255,255,.12); }
#kit-agents-panel .kit-clear { margin-left: 5px; background: rgba(255,255,255,.06); border: 1px solid rgba(255,255,255,.14); color: #d4d4d8; border-radius: 7px; font-size: 12px; padding: 2px 9px; cursor: pointer; }
#kit-agents-panel .kit-clear:hover { background: rgba(255,255,255,.14); color: #fafafa; }
#kit-agents-panel .kit-compact { margin-left: 5px; background: rgba(167,139,250,.14); border: 1px solid rgba(167,139,250,.32); color: #c4b5fd; border-radius: 7px; font-size: 12px; padding: 2px 9px; cursor: pointer; }
#kit-agents-panel .kit-compact:hover { background: rgba(167,139,250,.24); }
#kit-agents-panel .kit-stat.kit-warn { border: 1px solid rgba(251,191,36,.45); }
#kit-agents-panel .kit-stat.kit-warn b { color: #fbbf24; }
#kit-agents-panel .kit-stat.kit-hot { border: 1px solid rgba(248,113,113,.6); }
#kit-agents-panel .kit-stat.kit-hot b { color: #f87171; }
#kit-agents-panel .kit-kv { background: #1f1f1f; border: 1px solid #282828; border-radius: 8px; padding: 6px 9px; margin: -4px 0 12px; }
#kit-agents-panel .kit-kv.kit-warn { border-color: rgba(251,191,36,.45); }
#kit-agents-panel .kit-kv.kit-hot { border-color: rgba(248,113,113,.65); }
#kit-agents-panel .kit-kv-top { display: flex; justify-content: space-between; align-items: center; font-size: 11px; color: #a1a1aa; margin-bottom: 5px; font-variant-numeric: tabular-nums; }
#kit-agents-panel .kit-kv-top b { color: #e4e4e7; font-weight: 600; }
#kit-agents-panel .kit-kv.kit-warn .kit-kv-top b { color: #fbbf24; }
#kit-agents-panel .kit-kv.kit-hot .kit-kv-top b { color: #f87171; }
#kit-agents-panel .kit-kv-bar { display: flex; height: 6px; background: #2a2a2a; border-radius: 99px; overflow: hidden; }
#kit-agents-panel .kit-kv-lead { height: 100%; background: #8b5cf6; transition: width .35s; }
#kit-agents-panel .kit-kv-help { height: 100%; background: #f5b301; transition: width .35s; }
#kit-agents-panel .kit-kv.kit-hot .kit-kv-help { background: #ef4444; }
#kit-agents-panel .kit-pingnote { font-size: 12.5px; color: #d4d4d8; background: rgba(255,255,255,.05); border-radius: 8px; padding: 7px 10px; margin: 4px 0 8px; }
#kit-agents-panel .kit-x { margin-left: 6px; background: none; border: 0; color: #a1a1aa; font-size: 18px; cursor: pointer; line-height: 1; }
#kit-agents-panel .kit-sub { color: #a1a1aa; font-size: 12px; margin-bottom: 12px; }
#kit-agents-panel .kit-stats { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; margin-bottom: 12px; }
#kit-agents-panel .kit-stat { background: #1f1f1f; border-radius: 8px; padding: 7px 9px; }
#kit-agents-panel .kit-stat span { display: block; color: #a1a1aa; font-size: 11px; }
#kit-agents-panel .kit-stat b { font-size: 15px; }
#kit-agents-panel .kit-card { background: #1c1c1c; border: 1px solid #262626; border-radius: 10px; padding: 10px 11px; margin-bottom: 8px; cursor: pointer; }
#kit-agents-panel .kit-card:hover { border-color: #3a3a3a; }
#kit-agents-panel .kit-row { display: flex; align-items: center; gap: 8px; }
#kit-agents-panel .kit-n { width: 22px; height: 22px; border-radius: 6px; background: #2a2a2a; display: inline-flex; align-items: center; justify-content: center; font-weight: 600; font-size: 12px; flex: none; }
#kit-agents-panel .kit-title { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; flex: 1; }
#kit-agents-panel .kit-pill { font-size: 11px; padding: 1px 7px; border-radius: 99px; flex: none; }
#kit-agents-panel .s-work { background: rgba(245,179,1,.15); color: #f5b301; }
#kit-agents-panel .s-done { background: rgba(34,197,94,.15); color: #4ade80; }
#kit-agents-panel .s-wrap { background: rgba(96,165,250,.15); color: #93c5fd; }
#kit-agents-panel .s-ask { background: rgba(167,139,250,.15); color: #c4b5fd; }
#kit-agents-panel .s-queue { background: #262626; color: #a1a1aa; }
#kit-agents-panel .kit-autopost { margin-left: 5px; background: none; border: 1px solid #3a3a3a; color: #a1a1aa; border-radius: 7px; font-size: 12px; padding: 2px 9px; cursor: pointer; }
#kit-agents-panel .kit-autopost.on { color: #86efac; border-color: rgba(74,222,128,.35); }
#kit-agents-panel .kit-bar.b-ask div { background: #a78bfa; }
#kit-agents-panel .s-fail { background: rgba(239,68,68,.15); color: #f87171; }
#kit-agents-panel .s-kill { background: rgba(244,63,94,.16); color: #fda4af; }
#kit-agents-panel .s-stale { background: rgba(245,158,11,.22); color: #fbbf24; border: 1px solid rgba(245,158,11,.5); font-weight: 600; }
#kit-agents-panel .kit-kill { margin-left: 4px; width: 20px; height: 20px; border-radius: 5px; border: 1px solid rgba(248,113,113,.3); background: rgba(239,68,68,.12); color: #fca5a5; font-size: 12px; line-height: 1; cursor: pointer; display: inline-flex; align-items: center; justify-content: center; flex: none; padding: 0; }
#kit-agents-panel .kit-kill:hover { background: rgba(239,68,68,.28); color: #fff; border-color: rgba(248,113,113,.6); }
#kit-agents-panel .kit-card.kit-term { background: #181818; border-color: #222; opacity: .66; }
#kit-agents-panel .kit-card.kit-term:hover { opacity: .88; border-color: #343434; }
#kit-agents-panel .kit-preview { margin: 5px 0 0 30px; color: #a1a1aa; font-size: 12px; line-height: 1.4; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
#kit-agents-panel .kit-git { margin: 5px 0 0 30px; display: inline-flex; align-items: center; gap: 6px; font-family: ui-monospace, Consolas, monospace; font-size: 11px; padding: 2px 7px; border-radius: 6px; background: rgba(255,255,255,.04); border: 1px solid #2b2b2b; color: #a1a1aa; cursor: copy; max-width: calc(100% - 34px); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
#kit-agents-panel .kit-git.g-clean { color: #86efac; border-color: rgba(74,222,128,.22); }
#kit-agents-panel .kit-git.g-dirty { color: #fcd34d; border-color: rgba(251,191,36,.32); }
#kit-agents-panel .kit-openlog { background: none; border: 0; padding: 0; color: #93c5fd; font-size: 11px; text-decoration: underline; cursor: pointer; text-align: left; word-break: break-all; }
#kit-agents-panel .kit-openlog:hover { color: #bfdbfe; }
#kit-agents-panel .kit-showcleared { background: none; border: 0; padding: 0 0 0 6px; color: #a78bfa; font-size: 11px; text-decoration: underline; cursor: pointer; }
#kit-agents-panel .kit-meta { color: #a1a1aa; font-size: 12px; margin: 6px 0 5px 30px; display: flex; gap: 10px; }
#kit-agents-panel .kit-bar { height: 4px; background: #2a2a2a; border-radius: 4px; overflow: hidden; margin-left: 30px; }
#kit-agents-panel .kit-bar div { height: 100%; background: #f5b301; transition: width .4s; }
#kit-agents-panel .kit-bar.b-done div { background: #4ade80; }
#kit-agents-panel .kit-bar.b-wrap div { background: #60a5fa; }
#kit-agents-panel .kit-bar.b-fail div { background: #f87171; }
#kit-agents-panel .kit-act { color: #d4d4d8; font-size: 12px; margin: 6px 0 0 30px; font-family: ui-monospace, Consolas, monospace; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
#kit-agents-panel .kit-think { margin: 5px 0 0 30px; color: #8b8b94; font-style: italic; font-size: 12px; line-height: 1.4; display: -webkit-box; -webkit-line-clamp: 3; -webkit-box-orient: vertical; overflow: hidden; }
#kit-agents-panel .kit-thinkfull { margin: 8px 0 0 30px; color: #9a9aa3; font-style: italic; font-size: 12px; line-height: 1.45; white-space: pre-wrap; max-height: 220px; overflow-y: auto; background: #151515; border-radius: 8px; padding: 8px 10px; cursor: text; user-select: text; }
#kit-agents-panel .kit-feed { margin: 8px 0 0 30px; padding-left: 8px; border-left: 2px solid #2a2a2a; color: #a1a1aa; font-family: ui-monospace, Consolas, monospace; font-size: 11.5px; }
#kit-agents-panel .kit-feed div { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; padding: 1px 0; }
#kit-agents-panel .kit-report { margin: 8px 0 0 30px; white-space: pre-wrap; color: #e4e4e7; font-size: 12.5px; line-height: 1.45; background: #151515; border-radius: 8px; padding: 8px 10px; cursor: text; user-select: text; }
#kit-agents-panel .kit-card.kit-off { opacity: .5; cursor: default; }
#kit-agents-panel .kit-card.kit-off:hover { border-color: #262626; }
#kit-agents-panel .kit-grey, #kit-agents-btn.kit-grey img { filter: grayscale(1); }
#kit-agents-btn.kit-grey img { opacity: .6; }
#kit-agents-panel .kit-av { width: 22px; height: 22px; flex: none; }
#kit-agents-panel .kit-av.kit-spin { animation: kit-rot 1.6s linear infinite; }
#kit-agents-panel .kit-who { flex: 1; min-width: 0; display: flex; flex-direction: column; }
#kit-agents-panel .kit-who b { font-size: 13.5px; }
#kit-agents-panel .kit-task { color: #a1a1aa; font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
#kit-agents-panel .s-off { background: #262626; color: #a1a1aa; }
#kit-agents-panel .kit-empty { color: #a1a1aa; line-height: 1.5; padding: 24px 4px; }
#kit-agents-panel .kit-logs { color: #71717a; font-size: 11px; margin-top: 10px; word-break: break-all; user-select: text; }
`;
  document.head.appendChild(style);

  const esc = s => String(s ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  // Bionic's chat box: the last visible one. Bionic keeps other tabs' boxes mounted but hidden
  // (aria-hidden / inert), so those don't count. Query it fresh each time: React remounts it.
  const composerNow = () => [...document.querySelectorAll('textarea, [contenteditable="true"]')]
    .filter(e => e.offsetParent !== null && !e.closest('#kit-ask, #kit-agents-panel, #kit-draft, [hidden], [aria-hidden="true"], [inert]')).pop() || null;
  // The page-wide search above ran on every call (several times a second). The box found is kept while it is still
  // connected, visible and not excluded (a tab switch hides the old box, so that fails too), and searched for again
  // after a click, route or title change (compAt = 0) or every RECHECK ms at most.
  const RECHECK = 4000;
  const NOT_BOX = '#kit-ask, #kit-agents-panel, #kit-draft, [hidden], [aria-hidden="true"], [inert]';
  let compCache = null, compAt = 0;
  const composer = () => {
    if (LEGACY) return composerNow();
    const c = compCache, t = performance.now();
    if (c && t - compAt < RECHECK && c.isConnected && c.offsetParent !== null && !c.closest(NOT_BOX)) return c;
    compAt = t;
    return compCache = composerNow();
  };
  const clock = s => `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  const kind = st => /^done/.test(st) ? 'done' : /^killed/i.test(st) ? 'kill' : /^failed/.test(st) ? 'fail' : /^(wrapped|stopped|timed out)/.test(st) ? 'wrap' : /^question/.test(st) ? 'ask' : /^queued/.test(st) ? 'queue' : 'work';
  // a card that isn't over: working, waiting in the run's queue, or waiting for the lead's answer (agents_answer)
  const pendingCard = a => { const k = kind(a.status); return k === 'work' || k === 'queue' || k === 'ask'; };
  const label = { work: 'Working', done: 'Done', wrap: 'Stopped', fail: 'Failed', kill: 'Killed', ask: 'Question', queue: 'Queued', idle: 'Idle', unloaded: 'Not loaded' };
  const LOGO = 'data:image/png;base64,__LOGO__';
  // kit's most helpers at once (agents.rs MAX_HELPERS): a 20-slot model is the lead + 19 helpers
  const MAX_HELPERS = 19;
  // Branding per tuned model. The loaded model's id (data.model, e.g. "local/mistral-5-nano-optimal") is matched by
  // case-insensitive substring, first row wins, so raw GGUF ids match too. An unknown model gets Qwen's logo and the
  // neutral word "Model". Qwen is last so a finetune named after its own brand isn't taken for a Qwen.
  const BRANDS = [
    { match: 'mistral', name: 'Mistral', logo: 'data:image/png;base64,__LOGO_MISTRAL__' },
    { match: 'spark', name: 'Spark', logo: 'data:image/png;base64,__LOGO_SPARK__' },
    { match: 'nanbeige', name: 'Nanbeige', logo: 'data:image/png;base64,__LOGO_NANBEIGE__' },
    { match: 'qwen', name: 'Qwen', logo: LOGO },
  ];
  const OTHER = { match: '', name: 'Model', logo: LOGO };
  let brand = OTHER;
  const brandOf = id => { const m = String(id || '').toLowerCase(); return BRANDS.find(b => m.includes(b.match)) || OTHER; };
  // "Qwen" in a sentence, or "the model" when the model isn't one of ours
  const who = () => brand.match ? brand.name : 'the model';
  // the logo once, as a CSS variable: every .kit-q (panel, cards, question box) paints it, so a redraw doesn't repeat the
  // image and a model switch is one small style rewrite (plus the button's img src), no reload and no timer
  const logoCss = b => ':root { --kit-logo: url("' + b.logo + '"); }';
  const brandStyle = document.createElement('style');
  brandStyle.textContent = logoCss(brand);
  document.head.appendChild(brandStyle);
  style.textContent += `#kit-agents-panel .kit-q { background: var(--kit-logo) center / contain no-repeat; display: inline-block; }`;
  // the logo spins while any agent works; it stops when they finish, stop, or wait on a question
  // kit refreshes "updated" every 5 s while a run is active; 20 s of silence means its kit is gone
  // (Bionic closed or kit crashed mid-run) and the run will never finish
  const stale = () => !!(data && data.active && Date.now() - (data.updated || 0) > 20000);
  // Spin speed from tok/s: 6/sqrt(rate) s per turn, 0.2-3 s (16 tok/s = 1.5 s, 100 = 0.6 s, 700 = 0.23 s).
  let lastRate = 0;
  const spinDur = tps => (tps > 0.5 ? Math.min(3, Math.max(0.2, 6 / Math.sqrt(tps))) : 1.6).toFixed(2);
  const spinStyle = tps => ` style="animation-duration:${spinDur(tps)}s"`;
  const working = () => !!(data && data.active && !stale() && data.agents && data.agents.some(a => kind(a.status) === 'work'));
  let pingNote = '';

  // P1/P2/P3/P4 state: cleared finished cards (persisted per run), auto-clear timers, per-card
  // stale tracker (45 s without token/output progress), optimistic kill state, and iframe IPC
  // to kit's local server (127.0.0.1:7860, already whitelisted in Bionic's frame-src CSP).
  const CLEAR_KEY = 'kitClearedCardsV1';
  // Auto-post (see autoPost): on unless the user turned it off with the panel's "Notify lead" button
  const POST_KEY = 'kitAutoPost';
  const autoPostOn = () => { try { return localStorage.getItem(POST_KEY) !== '0'; } catch (e) { return true; } };
  const AUTO_CLEAR_MS = 60_000;
  const STALE_CARD_MS = 45_000;
  let termAt = {}, progAt = {}, killingAt = {}, showAllRun = '';
  const loadCleared = () => {
    try {
      const o = JSON.parse(localStorage.getItem(CLEAR_KEY) || '{}');
      return (o && typeof o.run === 'string' && Array.isArray(o.slots)) ? o : { run: '', slots: [] };
    } catch (e) { return { run: '', slots: [] }; }
  };
  const saveCleared = (run, slots) => {
    try { localStorage.setItem(CLEAR_KEY, JSON.stringify({ run, slots: [...new Set(slots)] })); } catch (e) {}
  };
  let tokenLoading = false;
  function ensureToken(cb) {
    if (window.__kitImagesToken) return cb(window.__kitImagesToken);
    // an unpatched copy still holds the placeholder (a name between double underscores). Test its start, never the
    // whole name again: kit's patcher replaces every occurrence of the name, so such a guard would match the real URL
    if (!TOKEN_URL || TOKEN_URL.startsWith('__')) return cb(null);
    if (tokenLoading) return setTimeout(() => cb(window.__kitImagesToken || null), 250);
    tokenLoading = true;
    const s = document.createElement('script');
    s.src = TOKEN_URL + '?t=' + Date.now();
    const finish = () => { tokenLoading = false; s.remove(); cb(window.__kitImagesToken || null); };
    s.onload = finish;
    s.onerror = finish;
    document.head.appendChild(s);
  }
  function kitIpc(pathAndQuery, onDone) {
    ensureToken(tok => {
      if (!tok) return onDone && onDone(false);
      const sep = pathAndQuery.includes('?') ? '&' : '?';
      const f = document.createElement('iframe');
      f.style.cssText = 'position:fixed;width:0;height:0;border:0;opacity:0;pointer-events:none';
      f.src = 'http://127.0.0.1:7860' + pathAndQuery + sep + 'token=' + encodeURIComponent(tok);
      document.body.appendChild(f);
      setTimeout(() => { f.remove(); if (onDone) onDone(true); }, 1500);
    });
  }
  function toast(msg, ms = 3200) {
    pingNote = msg;
    render();
    setTimeout(() => { if (pingNote === msg) { pingNote = ''; render(); } }, ms);
  }

  const btn = document.createElement('button');
  btn.id = 'kit-agents-btn';
  btn.type = 'button';
  btn.title = 'Agents';
  btn.setAttribute('aria-label', 'Agents');
  const btnImg = document.createElement('img');
  btnImg.alt = '';
  btnImg.src = brand.logo;
  const btnDot = document.createElement('span');
  btnDot.className = 'kit-dot';
  btn.append(btnImg, btnDot);
  btn.addEventListener('click', () => { open = !open; render(); poll(); });
  // Called with each live update's model id: only when the brand changes does it touch the DOM. The panel's words are
  // built from `brand` on every render, which follows at once, so they change with it.
  function setBrand(id) {
    const b = brandOf(id);
    if (b === brand) return;
    brand = b;
    brandStyle.textContent = logoCss(b);
    btnImg.src = b.logo;
  }
  // What kit says is loaded (agents\gpu.js: loadedModel '' = nothing, null = the server didn't answer, parallel = slots,
  // pool = shared KV tokens, `gate` = the backend `kit --basalt` serves), or null when it hasn't said lately (an older
  // kit, or gone: it rewrites the file at least every 15 s).
  const MODEL_FRESH = 45000;
  const modelInfo = () => (gpu && (typeof gpu.loadedModel === 'string' || gpu.gate || gpu.fixed) && Date.now() - (gpu.updated || 0) < MODEL_FRESH) ? gpu : null;
  // What the panel says about the model, from gpu.js alone, so any model (a new hub entry, a new external one) works
  // without a code change:
  //  live - a model is loaded: llama.cpp (slots and pool from the server) or Basalt (engine 'basalt': /props, /metrics)
  //  gate - nothing loaded, but `kit --basalt` answers: the backend Bionic's external entry starts on its first prompt
  //  none - kit says nothing is loaded, or doesn't know: no numbers and no made-up cards
  //  old  - KIT_AGENTS_FIXED=1 (kit writes "fixed"): the old fixed numbers, 4 slots / 131k when the model's aren't known
  // grey = known not to be ready; spin = it is starting; slots / pool / share 0 = not known (shown as "—").
  const PHASE = { stopped: 'stopped (starts on first prompt)', starting: 'starting…', stopping: 'stopping…', running: 'ready', ready: 'ready' };
  const plural = (n, w) => `${n} ${w}${n === 1 ? '' : 's'}`;
  const kOf = t => Math.round(t / 1024) + 'k';
  function describe(mi) {
    const g = mi && mi.gate && typeof mi.gate === 'object' ? mi.gate : null;
    if (mi && mi.fixed) {
      const slots = mi.parallel > 0 ? mi.parallel : 4, pool = mi.pool > 0 ? mi.pool : 131072, basalt = mi.engine === 'basalt';
      // as before: loadedModel null (server silent) = not known, so a loaded model is assumed and nothing is claimed
      return {
        kind: 'old', grey: mi.loadedModel === '', spin: false, slots, pool, basalt, lead: !(basalt && mi.lead === false),
        helpers: basalt && mi.helpers >= 0 ? mi.helpers : Math.max(0, slots - 1),
        shareK: basalt && mi.cap > 0 ? kOf(mi.cap) : Math.max(1, Math.floor(pool / slots / 1024)) + 'k',
        line: typeof mi.loadedModel !== 'string' ? '' : !mi.loadedModel ? 'No model loaded'
          : basalt ? `${esc(mi.label || mi.loadedModel)} · Basalt · ${plural(slots, 'slot')} · ${kOf(mi.ctx || pool)}`
          : `${esc(mi.loadedModel)} · ${plural(slots, 'slot')} · ${Math.max(1, Math.round(pool / 1024))}k pool`,
        brandId: mi.loadedModel || null,
      };
    }
    const slotsTxt = n => n > 0 ? plural(n, 'slot') : 'slots —';
    if (mi && mi.loadedModel) {
      const basalt = mi.engine === 'basalt', slots = mi.parallel > 0 ? mi.parallel : 0, pool = mi.pool > 0 ? mi.pool : 0;
      const share = basalt && mi.cap > 0 ? mi.cap : slots > 0 && pool > 0 ? pool / slots : 0;
      const name = basalt ? (g && g.name) || mi.label || mi.loadedModel : mi.loadedModel;
      return {
        kind: 'live', grey: false, spin: false, slots, pool, basalt, lead: !(basalt && mi.lead === false),
        helpers: basalt && mi.helpers >= 0 ? mi.helpers : Math.max(0, slots - 1),
        shareK: share > 0 ? (basalt ? kOf(share) : Math.max(1, Math.floor(share / 1024)) + 'k') : '—',
        line: basalt ? `${esc(name)} · Basalt · ${slotsTxt(slots)} · ${mi.ctx || pool ? kOf(mi.ctx || pool) : 'context —'}`
          : `${esc(name)} · ${slotsTxt(slots)} · ${pool ? Math.max(1, Math.round(pool / 1024)) + 'k pool' : 'pool —'}`,
        brandId: basalt ? [g && g.name, mi.label, mi.loadedModel].filter(Boolean).join(' ') : mi.loadedModel,
      };
    }
    if (g) {
      const ready = g.phase === 'running' || g.phase === 'ready', slots = g.slots > 0 ? g.slots : 0;
      return {
        kind: 'gate', grey: !ready && g.phase !== 'starting', spin: g.phase === 'starting', slots, pool: g.pool > 0 ? g.pool : 0, basalt: true,
        lead: g.lead !== false, helpers: g.helpers > 0 ? g.helpers : 0, shareK: g.cap > 0 ? kOf(g.cap) : '—', phase: g.phase,
        line: `${esc(g.name || g.label || g.model || 'Basalt')} · Basalt · ${slotsTxt(slots)} · ${esc(PHASE[g.phase] || g.phase)}`,
        brandId: [g.name, g.label, g.model].filter(Boolean).join(' '),
      };
    }
    // kit says none is loaded (''): grey and neutral; not known (server silent, or no gpu.js): neither grey nor claimed
    const none = !!mi && mi.loadedModel === '';
    return {
      kind: 'none', grey: none, spin: false, slots: 0, pool: 0, basalt: false, lead: true, helpers: 0, shareK: '—',
      line: none ? 'No model loaded' : mi ? 'Model server not answering' : '', brandId: none ? '' : null,
    };
  }
  // describe() of the gpu.js read last: recomputed only when a new file was read or it went stale
  let capFor = undefined, capMemo = null;
  const capNow = () => {
    const mi = modelInfo();
    if (mi !== capFor || !capMemo) { capFor = mi; capMemo = describe(mi); }
    return capMemo;
  };
  // The brand follows what kit says the model is (the gate's backend too); with nothing loaded it is neutral. With
  // kit silent (or the server not answering) it stays on the last run's model, else as it was.
  function syncBrand() {
    const id = capNow().brandId;
    if (id !== null && id !== undefined) return setBrand(id);
    const mi = modelInfo();
    const old = mi && mi.loadedModel ? mi.loadedModel : data && data.model;
    if (old) setBrand(old);
  }

  const panel = document.createElement('div');
  panel.id = 'kit-agents-panel';
  panel.style.display = 'none';
  const saved = parseInt(localStorage.getItem('kitPanelWidth'), 10);
  if (saved > 0) panel.style.width = saved + 'px';
  const grip = document.createElement('div');
  grip.className = 'kit-grip';
  grip.title = 'Drag to resize';
  const body = document.createElement('div');
  body.className = 'kit-body';
  panel.append(grip, body);
  // drag the left edge to resize; the width is remembered
  grip.addEventListener('mousedown', e => {
    e.preventDefault();
    grip.classList.add('kit-drag');
    const move = ev => { panel.style.width = Math.max(320, Math.min(innerWidth - 120, innerWidth - ev.clientX)) + 'px'; };
    const up = () => {
      grip.classList.remove('kit-drag');
      removeEventListener('mousemove', move);
      removeEventListener('mouseup', up);
      localStorage.setItem('kitPanelWidth', parseInt(panel.style.width, 10));
    };
    addEventListener('mousemove', move);
    addEventListener('mouseup', up);
  });
  body.addEventListener('click', e => {
    if (e.target.closest('.kit-x')) { open = false; render(); return; }
    if (e.target.closest('.kit-autopost')) {
      const on = !autoPostOn();
      try { localStorage.setItem(POST_KEY, on ? '1' : '0'); } catch (err) {}
      lastHtml = '';
      toast(on ? 'Notify lead on: a [kit] message is posted in this chat when helpers finish or ask.' : 'Notify lead off: nothing is posted; the lead has to call agents_wait itself.', 4000);
      return;
    }
    if (e.target.closest('.kit-refresh')) { refresh(); return; }
    if (e.target.closest('.kit-clear')) {
      if (data && data.run && data.agents) {
        const cur = loadCleared();
        const slots = cur.run === data.run ? [...cur.slots] : [];
        data.agents.forEach((a, i) => {
          if (!pendingCard(a) || !data.active || stale()) slots.push(i);
        });
        showAllRun = '';
        saveCleared(data.run, slots);
        lastHtml = '';
        render();
      }
      return;
    }
    if (e.target.closest('.kit-showcleared')) {
      if (data && data.run) {
        showAllRun = data.run;
        saveCleared(data.run, []);
        lastHtml = '';
        render();
      }
      return;
    }
    const killBtn = e.target.closest('.kit-kill');
    if (killBtn && killBtn.dataset.kill !== undefined && data && data.run) {
      e.stopPropagation();
      const idx = +killBtn.dataset.kill;
      const a = data.agents && data.agents[idx];
      const nm = (a && a.name) || `Agent ${idx + 1}`;
      killingAt[data.run + ':' + idx] = Date.now();
      render();
      kitIpc(`/kit/kill?run=${encodeURIComponent(data.run)}&slot=${idx}`, ok => {
        if (ok) {
          toast(`Kill signal sent to ${nm} (slot ${idx + 1}).`);
          poll();
        } else {
          toast(`Images server off — telling Lead to run agents_kill on ${nm}…`);
          sendToChat(`Run agents_kill on "${nm}" (slot ${idx + 1}) now.`);
        }
      });
      return;
    }
    const openLog = e.target.closest('.kit-openlog');
    if (openLog && data) {
      e.stopPropagation();
      if (navigator.clipboard && data.logs) navigator.clipboard.writeText(data.logs);
      if (data.run) {
        kitIpc(`/kit/open?run=${encodeURIComponent(data.run)}`, ok => {
          toast(ok ? 'Opened log folder in Explorer (path copied).' : 'Log folder path copied to clipboard.');
        });
      } else {
        toast('Log folder path copied to clipboard.');
      }
      return;
    }
    const gitEl = e.target.closest('.kit-git');
    if (gitEl && gitEl.dataset.copyPath) {
      e.stopPropagation();
      if (navigator.clipboard) navigator.clipboard.writeText(gitEl.dataset.copyPath);
      toast('Copied worktree path: ' + gitEl.dataset.copyPath, 2400);
      return;
    }
    if (e.target.closest('.kit-compact')) {
      runNativeCompact();
      return;
    }
    if (e.target.closest('.kit-report, .kit-thinkfull')) return; // let the report and thinking be selected
    if (selecting()) return; // the click ended a text selection: don't collapse the card
    const card = e.target.closest('.kit-card');
    if (card && card.dataset.i !== undefined) { expanded[card.dataset.i] = !expanded[card.dataset.i]; render(); }
  });

  // keep the button beside Bionic's right-panel button (React re-renders the bar), or float it
  // The chat screen has Bionic's right-panel button or a visible chat box; settings, Library
  // and other screens have neither, and there the button and panel hide (open state is kept).
  let onChat = true, lastSig = null;
  const anchorOld = () => [...document.querySelectorAll('button[aria-label]')].find(b => b !== btn && /right panel/i.test(b.getAttribute('aria-label')));
  // the same search as one native query (first button whose label has "right panel", any case; the Agents button is
  // labelled "Agents" so it never matches); the node is kept while it is connected and still labelled so
  let anchorEl = null, anchorAt = 0;
  const anchorFast = () => {
    const a = anchorEl, t = performance.now();
    if (a && t - anchorAt < RECHECK && a.isConnected && /right panel/i.test(a.getAttribute('aria-label') || '')) return a;
    anchorAt = t;
    return anchorEl = document.querySelector('button[aria-label*="right panel" i]');
  };
  // Only track actual route / top-level session tab switches — never chat accordions, tool
  // tabs ([data-state="active"]), or document.title updates that fire while Qwen works.
  const sigOld = () => location.href + '|' + [...document.querySelectorAll('.bionic-session-tab-strip [aria-selected="true"], .bionic-session-tab-strip [data-state="active"]')]
    .map(e => (e.textContent || '').slice(0, 40)).join('|');
  let sigVal = '', sigAt = 0, sigHot = 0, sigDirty = true;
  const sigFast = () => {
    const t = performance.now();
    if (sigDirty || t < sigHot || t - sigAt > 2000) { sigVal = sigOld(); sigAt = t; sigDirty = false; }
    return sigVal;
  };
  function place() {
    const anchor = LEGACY ? anchorOld() : anchorFast();
    onChat = !!anchor || [...document.querySelectorAll('[contenteditable="true"]')].some(e => e.offsetParent !== null && !e.closest('#kit-ask, #kit-agents-panel, #kit-draft, [hidden], [aria-hidden="true"], [inert]'));
    // the brand logo and its panel belong to chats only: not over the Images page
    const ov = document.getElementById('im-ov');
    if (ov && ov.style.display === 'block') onChat = false; // fixed elements have no offsetParent; images.js sets display
    // switching tab, chat or screen closes the panel (the agents button opens it again)
    const sig = LEGACY ? sigOld() : sigFast();
    if (lastSig !== null && sig !== lastSig) open = false;
    lastSig = sig;
    btn.style.display = onChat ? '' : 'none';
    panel.style.display = open && onChat ? 'block' : 'none';
    if (anchor && anchor.parentElement) {
      if (btn.parentElement !== anchor.parentElement || btn.nextElementSibling !== anchor) {
        btn.className = anchor.className;
        anchor.parentElement.insertBefore(btn, anchor);
      }
    } else if (!btn.isConnected) {
      btn.className = 'kit-floating';
      document.body.appendChild(btn);
    }
    if (!panel.isConnected) document.body.appendChild(panel);
    const cap = capNow(), grey = cap.grey && !cap.spin; // kit says no model is ready (a starting one spins instead)
    btn.classList.toggle('kit-grey', grey);
    btn.classList.toggle('kit-spin', (working() && !grey) || cap.spin);
    // the button's logo spins with the live rate (user's idea, 2026-12-19): faster model, faster spin
    const bimg = btn.querySelector('img');
    if (bimg) bimg.style.animationDuration = spinDur(lastRate) + 's';
    // the question dot: only for a recent run whose results the coordinator hasn't collected yet
    const fresh = data && !data.collected && Date.now() - (data.updated || 0) < 15 * 60 * 1000;
    btn.classList.toggle('kit-ask', !!(fresh && data.agents && data.agents.some(a => kind(a.status) === 'ask')));
    btn.classList.toggle('kit-open', open);
  }

  // text selected inside the panel right now (rebuilding the panel would wipe it)
  const selecting = () => {
    const s = getSelection();
    return !!(s && !s.isCollapsed && s.rangeCount && panel.contains(s.getRangeAt(0).commonAncestorContainer));
  };
  // the clocks that tick while a run works: filled in after each render, so a second that only
  // moves the clock doesn't rebuild the panel (which would wipe a selection and reset scrolling)
  let lastHtml = '', elapsedNow = 0;
  const tick = () => {
    const t = clock(elapsedNow);
    body.querySelectorAll('.kit-el').forEach(e => { if (e.textContent !== t) e.textContent = t; });
  };

  // Keep each working helper's last decode tok/s across short tool/prefill gaps (8 s max so
  // long shell commands don't pad the live total), and track Lead (main chat) as the 5th slot.
  let lastRunId = '', lastTps = {}, lastTpsAt = {};
  let leadWin = [], leadLastTps = 0, leadLastAt = 0, leadLastLen = 0;
  function sampleLead(now) {
    const reg = document.querySelector('[data-bionic-session-transcript-region="true"]');
    const stopBtn = document.querySelector('button[aria-label*="stop" i], button[title*="stop" i]');
    const stopActive = !!(stopBtn && stopBtn.offsetParent !== null && !stopBtn.disabled);
    const len = reg ? (reg.textContent || '').length : 0;
    if (leadLastLen > 0) {
      const d = len - leadLastLen;
      if (d < 0 || d > 280) { leadWin = []; }
      else if (d > 0) {
        leadWin.push([now, d]);
        leadLastAt = now;
      }
    }
    leadLastLen = len;
    const cutoff = now - 4000;
    while (leadWin.length && leadWin[0][0] < cutoff) leadWin.shift();
    let tps = 0;
    if (leadWin.length >= 3) {
      const span = (leadWin[leadWin.length - 1][0] - leadWin[0][0]) / 1000;
      const chars = leadWin.slice(1).reduce((s, p) => s + p[1], 0);
      if (span >= 1.2 && chars > 0) tps = Math.min(90, (chars / 4.2) / span);
    }
    if (tps > 1) leadLastTps = leadLastTps > 0 ? (leadLastTps * 0.4 + tps * 0.6) : tps;
    const streaming = tps > 1 || (now - leadLastAt < 2500);
    const active = streaming || stopActive;
    if (!active && now - leadLastAt > 4000) leadLastTps = 0;
    let ctxK = null;
    for (const el of document.querySelectorAll('footer, [class*="status"], [class*="footer"], span, div')) {
      if (el.childNodes.length === 1 && el.firstChild.nodeType === 3) {
        const m = /^Context:\s*([\d.]+)\s*([kKmM]?)$/.exec(el.firstChild.nodeValue.trim());
        if (m) { ctxK = m[1] + (m[2] ? m[2].toLowerCase() : 'k'); break; }
      }
    }
    return { active, streaming, tps, shownTps: active ? (tps > 1 ? tps : leadLastTps) : 0, ctxK };
  }

  // One card for the Lead (main chat) and one per helper slot: the model's slots minus the Lead's (see describe: none
  // when nothing is known, only the run's own cards then). A logo that spins = working or starting; in colour and still
  // = the model is loaded and that slot idle; grey = no model loaded / Basalt stopped (or the run belongs to another model).
  function render() {
    place();
    if (!open || !onChat) { lastHtml = ''; return; }
    const top = body.scrollTop;
    const agents = (data && data.agents) || [];
    const now = Date.now();
    if (data && data.run !== lastRunId) {
      lastRunId = data.run || '';
      lastTps = {}; lastTpsAt = {};
      termAt = {}; progAt = {}; killingAt = {};
      if (showAllRun && showAllRun !== lastRunId) showAllRun = '';
    }
    const lead = sampleLead(now);
    const elapsed = data ? Math.round(((data.active ? now : data.updated) - data.started) / 1000) : 0;
    elapsedNow = elapsed;
    // slots, shared KV pool and state from the model server via kit (describe): the live model, else the gate's backend,
    // else nothing (no numbers, no made-up cards). On Basalt every slot reaches the whole context, the lead chat keeps a
    // slot unless it runs elsewhere, and kit's own helper count and per-helper context are shown, so the cards match
    // what `agents` will start. KIT_AGENTS_FIXED=1: the old fixed numbers.
    const mi = modelInfo(), cap = capNow(), old = cap.kind === 'old';
    const loaded = !cap.grey; // ready, starting, or not known (then nothing is greyed)
    const slots = cap.slots;
    const poolTok = cap.pool;
    const poolMax = poolTok > 0 ? Math.max(1, Math.round(poolTok / 1024)) : 0; // k tokens, 0 = not known
    const basalt = cap.basalt;
    const helperSlots = cap.helpers;
    // the run on the cards was made on another model than the one loaded now: those agents are gone
    const runOther = !!(data && mi && mi.loadedModel && data.model && String(data.model).toLowerCase() !== mi.loadedModel.toLowerCase());
    const runLoaded = loaded && !runOther;
    // an idle slot's share of the pool; a run's cards show the cap kit gave them
    const shareK = cap.shareK;
    const capK = data && data.ctxCap ? Math.round(data.ctxCap / 1024) + 'k' : shareK;
    const isStaleRun = stale();
    const runId = (data && data.run) || '';
    const clearedRec = loadCleared();
    const clearedSet = new Set(clearedRec.run === runId ? clearedRec.slots : []);
    // Track terminal timestamps (for 60 s auto-clear) and per-card progress timestamps (for 45 s STALE? badge)
    let visibleTermCount = 0, hiddenTermCount = 0;
    const cardHidden = [];
    for (let i = 0; i < agents.length; i++) {
      const a = agents[i];
      const isTerm = !pendingCard(a) || !data.active || isStaleRun;
      const key = runId + ':' + i;
      if (isTerm) {
        if (!termAt[key]) termAt[key] = (!data.active && data.updated) ? data.updated : now;
        const autoCleared = showAllRun !== runId && !expanded[i] && (now - termAt[key] >= AUTO_CLEAR_MS);
        if (clearedSet.has(i) || autoCleared) {
          cardHidden[i] = true;
          hiddenTermCount++;
        } else {
          visibleTermCount++;
        }
      } else {
        delete termAt[key];
        const pSig = `${a.tokens || 0}|${a.rounds || 0}|${(a.think || '').length}|${a.action || ''}|${(a.feed || []).length}`;
        if (!progAt[key] || progAt[key].sig !== pSig || (a.tps || 0) > 0.5) {
          progAt[key] = { sig: pSig, at: now };
        }
      }
    }
    const runVisible = agents.some((a, i) => !cardHidden[i]);
    const busy = (data && data.active && !isStaleRun) ? agents.filter(a => kind(a.status) === 'work').length : 0;
    const totalBusy = busy + (lead.active ? 1 : 0);
    // Only count live helpers toward active KV pool when run is active; finished runs released their slots
    const activeHelperTokens = (data && data.active && !isStaleRun)
      ? agents.reduce((s, a) => s + (kind(a.status) === 'work' ? (a.tokens || 0) : 0), 0)
      : 0;
    const tokens = activeHelperTokens;
    const queuedN = (data && data.active && !isStaleRun) ? agents.filter(a => kind(a.status) === 'queue').length : 0;
    const state = !data ? (lead.active ? 'lead working' : 'idle') : isStaleRun ? 'not responding' : data.active ? `${totalBusy} working${queuedN ? `, ${queuedN} queued` : ''}` : data.interrupted ? 'interrupted' : 'finished';
    let helperTps = 0;
    for (let i = 0; i < agents.length; i++) {
      const a = agents[i];
      if (kind(a.status) === 'work' && data && data.active && !isStaleRun) {
        if (a.tps > 0) { lastTps[i] = a.tps; lastTpsAt[i] = now; }
        const freshHold = lastTps[i] > 0 && (now - (lastTpsAt[i] || 0) <= 8000);
        helperTps += a.tps > 0 ? a.tps : (freshHold ? lastTps[i] : 0);
      } else {
        lastTps[i] = 0;
        lastTpsAt[i] = 0;
      }
    }
    const freshGpu = gpu && (now - (gpu.updated || 0) < 10000) && (gpu.tps || 0) > 0.1 ? gpu : null;
    // Basalt (the gate): the lead's chat is invisible to Bionic's own log, so take Basalt's live rate and its running
    // requests: more running than working helpers means the lead is writing (2026-12-19: the card said Idle at 265 tok/s)
    const gB = gpu && (now - (gpu.updated || 0) < 10000) ? gpu : null;
    const bTps = gB ? (gB.btps || 0) : 0;
    const bRun = gB ? (gB.brun || 0) : 0;
    const gpuTps = freshGpu ? freshGpu.tps : bTps > 0.1 ? bTps : ((data && data.active && !isStaleRun && data.gpuTps > 0) ? data.gpuTps : 0);
    const gpuSlots = freshGpu ? freshGpu.slots : bRun > 0 ? bRun : ((data && data.gpuSlots) || '?');
    const leadActive = lead.active || (!!freshGpu && busy === 0) || bRun > busy;
    const totalBusy2 = busy + (leadActive ? 1 : 0);
    const leadEst = gpuTps > 0
      ? (leadActive ? Math.max(0, gpuTps - helperTps) : 0)
      : (lead.shownTps || 0);
    const totalTps = gpuTps > 0 ? Math.max(gpuTps, helperTps) : (helperTps + leadEst);
    const tpsTip = gpuTps > 0
      ? `GPU total (llama-server tg_3s across ${gpuSlots} active slot(s)): ${Math.round(gpuTps)} tok/s · Helpers: ${Math.round(helperTps)} · Lead: ${Math.round(leadEst)}`
      : `Helpers (active): ${Math.round(helperTps)} tok/s · Lead: ~${Math.round(leadEst)} tok/s`;
    const leadCtxNum = lead.ctxK ? parseFloat(lead.ctxK) * (/m$/i.test(lead.ctxK) ? 1024 : 1) : 0;
    const helperK = tokens / 1000;
    // on Basalt its own count of the tokens the running requests hold is the truer figure when it is the larger
    const poolK = Math.round(Math.max(helperK + leadCtxNum, basalt && mi ? (mi.kvUsed || 0) / 1000 : 0));
    // a pool not known (nothing loaded, or Basalt not seen running yet): no percentages, no warnings
    const poolDiv = poolMax || Infinity;
    const poolPct = Math.min(100, Math.round(poolK / poolDiv * 100));
    const leadPct = Math.min(100, (leadCtxNum / poolDiv) * 100);
    const helpPct = Math.min(Math.max(0, 100 - leadPct), (helperK / poolDiv) * 100);
    const poolTxt = poolMax ? `${poolMax}k` : '—';
    // "high" from 70% of the pool (92k of 131k), "compact!" from 88% (115k of 131k)
    const poolHot = !!poolMax && poolK >= poolMax * 115 / 131, poolWarn = !!poolMax && poolK >= poolMax * 92 / 131;
    const poolCls = poolHot ? ' kit-hot' : poolWarn ? ' kit-warn' : '';
    const poolLabel = poolHot ? 'Context · COMPACT!' : poolWarn ? 'Context · high' : 'Context';
    // Token counter beside Refresh: tok/s of every slot (Bionic's llama-server tg_3s + Basalt's live decode rate, both
    // from gpu.js; else the estimate above) and the tokens kit counted today (finished requests, agents\tokens.json)
    const g = gpu && now - (gpu.updated || 0) < 10000 ? gpu : null;
    const measTps = g ? (g.tps || 0) + (g.btps || 0) : 0;
    const rateTps = measTps > 0.5 ? measTps : totalTps;
    const today = gpu && now - (gpu.updated || 0) < 60000 && gpu.today >= 0 ? gpu.today : -1;
    const fmtTok = n => n < 1e3 ? String(n) : n < 1e6 ? (n / 1e3).toFixed(n < 1e4 ? 1 : 0) + 'k' : (n / 1e6).toFixed(n < 1e7 ? 1 : 0) + 'M';
    const countTip = `${tpsTip}${g && g.btps > 0 ? ` · Basalt: ${Math.round(g.btps)} tok/s` : ''}${today >= 0 ? ` · Today: ${today.toLocaleString()} tokens generated (finished requests)` : ''}`;
    // a rate that rounds to 0 is no rate: then just "N today"
    const rateOn = Math.round(rateTps) > 0;
    lastRate = rateOn ? rateTps : 0;
    const counter = rateOn || today >= 0
      ? `<span class="kit-count" title="${esc(countTip)}">${rateOn ? `⚡ ${Math.round(rateTps)} tok/s` : ''}${rateOn && today >= 0 ? ' · ' : ''}${today >= 0 ? `<i>${fmtTok(today)} today</i>` : ''}</span>`
      : '';
    const clearBtn = visibleTermCount > 0 ? `<button class="kit-clear" title="Clear all finished/stopped/failed cards">Clear finished</button>` : '';
    let h =`<div class="kit-head"><span class="kit-q kit-logo${cap.spin ? ' kit-spin' : !loaded ? ' kit-grey' : working() || lead.active ? ' kit-spin' : ''}"></span><b>Agents</b><span style="color:#a1a1aa">${state}</span>${counter}<button class="kit-refresh" title="Reload live agent data and refresh speeds now">Refresh</button><button class="kit-autopost${autoPostOn() ? ' on' : ''}" title="When helpers finish or ask a question, post a short [kit] message in this chat so the lead collects them instead of waiting in agents_wait. Never while you are typing. Click to turn ${autoPostOn() ? 'off' : 'on'}.">Notify lead: ${autoPostOn() ? 'on' : 'off'}</button>${clearBtn}<button class="kit-compact" title="Ask Lead${brand.match ? ' ' + brand.name : ''} to write a compact handoff so you can open a fresh 0k chat">Compact</button><button class="kit-x" title="Close">×</button></div>`;
    if (pingNote) h += `<div class="kit-pingnote">${esc(pingNote)}</div>`;
    // the model line: what is loaded (with its slots and pool), else the last run's model; the effort belongs to the run
    const subParts = [];
    if (cap.line) subParts.push(cap.line);
    if (old) {
      if (data && (!mi || runOther || !mi.loadedModel)) subParts.push(mi ? `last run on ${esc(data.model)}` : esc(data.model));
    } else if (data && data.model && (runOther || !mi || !mi.loadedModel) && runVisible) {
      // the last run's model, only while its cards are on screen (no stale name over an empty panel)
      subParts.push(`last run on ${esc(data.model)}`);
    }
    if (data && data.effort && !runOther && (old || runVisible || (mi && mi.loadedModel))) subParts.push(`${esc({ none: 'no', off: 'no', low: 'low', high: 'medium', xhigh: 'high' }[data.effort] || data.effort)} reasoning`);
    if (subParts.length) h += `<div class="kit-sub">${subParts.join(' · ')}</div>`;
    if (!data) h += `<div class="kit-sub">Waiting for the coordinator. Ask ${who()} to split a big job, or say "use the agents tool".</div>`;
    h += `<div class="kit-stats"><div class="kit-stat"><span>Working</span><b>${totalBusy2} / ${slots > 0 ? Math.max(slots, totalBusy2) : '—'}</b></div><div class="kit-stat${poolCls}" title="Shared ${poolTxt} unified KV pool (live helpers + Lead)"><span>${poolLabel}</span><b>${Math.round(helperK)}k${lead.ctxK ? ` + ${esc(lead.ctxK)}` : ''}</b></div><div class="kit-stat"><span>Time</span><b class="kit-el"></b></div></div>`;
    // P5 — Shared KV pressure gauge bar (violet = Lead, amber/red = live helpers)
    h += `<div class="kit-kv${poolCls}" title="Unified ${poolTxt} KV cache: Lead ${Math.round(leadCtxNum)}k + live helpers ${Math.round(helperK)}k"><div class="kit-kv-top"><span>KV Pool · Lead ${Math.round(leadCtxNum)}k + Helpers ${Math.round(helperK)}k</span><b>${poolK}k / ${poolTxt}${poolMax ? ` (${poolPct}%)` : ''}${poolHot ? ' · KILL OR COMPACT!' : ''}</b></div><div class="kit-kv-bar"><div class="kit-kv-lead" style="width:${leadPct.toFixed(1)}%"></div><div class="kit-kv-help" style="width:${helpPct.toFixed(1)}%"></div></div></div>`;
    // a slot that isn't ready: the gate's phase (Basalt stopped / stopping), else "Not loaded"; a starting one says so
    const offWord = cap.kind === 'gate' ? (cap.phase === 'stopped' ? 'Stopped' : cap.phase === 'stopping' ? 'Stopping…' : label.unloaded) : label.unloaded;
    const leadPill = cap.spin ? '<span class="kit-pill s-work">Starting…</span>' : !loaded ? `<span class="kit-pill s-off">${offWord}</span>` : leadActive ? '<span class="kit-pill s-work">Working</span>' : '<span class="kit-pill s-off">Idle</span>';
    const leadSpeed = leadActive
      ? (leadEst > 1 ? `<span style="color:#fbbf24">${gpuTps > 0 ? '' : '~'}${Math.round(leadEst)} tok/s</span>`
        : '<span style="color:#71717a">thinking / prefill…</span>')
      : '<span>idle</span>';
    const leadTask = basalt && !cap.lead ? `Coordinator in this window (not on Basalt: all ${slots > 0 ? plural(slots, 'slot') : 'slots'} go to helpers)`
      : slots > 0 ? `Coordinator in this window (shares the ${slots} GPU slot${slots === 1 ? '' : 's'} with helpers)` : 'Coordinator in this window';
    h += `<div class="kit-card${loaded ? '' : ' kit-off'}" style="cursor:default"><div class="kit-row"><span class="kit-q kit-av${cap.spin ? ' kit-spin' : !loaded ? ' kit-grey' : leadActive ? ' kit-spin' : ''}"${leadActive ? spinStyle(leadEst) : ''}></span><div class="kit-who"><b>Lead (Main Chat)</b><span class="kit-task">${leadTask}</span></div>${leadPill}</div>`;
    h += `<div class="kit-meta">${lead.ctxK ? `<span>ctx ${esc(lead.ctxK)}</span>` : ''}${leadSpeed}</div></div>`;
    // a card per helper slot (the Lead takes one), at most MAX_HELPERS, and never fewer than the agents of the run on disk.
    // Free slots beyond the model's (a cleared card of an older, bigger run) aren't drawn; many free slots (a 12- or
    // 20-slot model) become a grid of small chips after the run's cards, so 19 helpers + the Lead fit one screen.
    const helperCards = Math.min(helperSlots, MAX_HELPERS);
    const freeIdx = [];
    let runShown = 0;
    for (let i = 0; i < agents.length; i++) if (!cardHidden[i]) runShown++;
    const dense = !old && runShown > 6; // many live cards: drop the previews (an expanded card still shows everything)
    const freeWord = cap.spin ? 'Starting…' : loaded ? 'Free slot' : `Status: ${offWord}`;
    const freePill = cap.spin ? 'Starting' : loaded ? label.idle : offWord;
    for (let i = 0, cards = Math.max(helperCards, agents.length); i < cards; i++) {
      const a = agents[i];
      const name = esc((a && !cardHidden[i] && a.name) || `Agent ${i + 1}`);
      if (!a || cardHidden[i]) {
        if (!old && i >= helperCards) continue;
        if (!old && helperCards > 4) { freeIdx.push(i); continue; }
        h += `<div class="kit-card${loaded ? '' : ' kit-off'}"><div class="kit-row"><span class="kit-q kit-av${cap.spin ? ' kit-spin' : loaded ? '' : ' kit-grey'}"></span><div class="kit-who"><b>${name}</b><span class="kit-task">${freeWord}</span></div><span class="kit-pill s-off">${freePill}</span></div>`;
        h += `<div class="kit-meta"><span>idle</span><span>ctx 0k / ${shareK}</span></div></div>`;
        continue;
      }
      const rawK = kind(a.status);
      // P1: if backend says run is inactive or heartbeat is stale, never show a card as "Working"
      const k = ((rawK === 'work' || rawK === 'queue') && (!data.active || isStaleRun)) ? 'wrap' : rawK;
      const ticking = k === 'work' && data.active && !isStaleRun;
      // queued, or waiting for the lead's answer: not working, but not over either
      const waiting = (k === 'queue' || k === 'ask') && data.active && !isStaleRun;
      const isTerm = !ticking && !waiting;
      const key = runId + ':' + i;
      const pct = Math.min(100, Math.round((a.tokens || 0) / (a.cap || data.ctxCap || 65536) * 100));
      const capKi = a.cap ? Math.round(a.cap / 1024) + 'k' : capK; // each helper's own cap (a queued one starts later, with its own)
      const freshHold = lastTps[i] > 0 && (now - (lastTpsAt[i] || 0) <= 8000);
      const tpsBadge = !ticking ? ''
        : a.tps > 0 ? `<span style="color:#fbbf24">${Math.round(a.tps)} tok/s</span>`
        : freshHold ? `<span style="color:#a1a1aa" title="Between rounds (tool / prefill); last decode speed">~${Math.round(lastTps[i])} tok/s</span>`
        : lastTps[i] > 0 ? `<span style="color:#71717a" title="Waiting on tool execution (excluded from live total)">tool (last ${Math.round(lastTps[i])} tok/s)</span>`
        : '<span style="color:#71717a">prefill…</span>';
      const pillText = k !== 'wrap' ? label[k]
        : isStaleRun && rawK === 'work' ? 'Stopped · stale'
        : !data.active && rawK === 'work' ? 'Stopped'
        : /^timed out/i.test(a.status) ? 'Timed out'
        : /round limit/i.test(a.status) ? 'Wrapped · rounds'
        : /context/i.test(a.status) ? 'Wrapped · ctx'
        : /time limit/i.test(a.status) ? 'Wrapped · time'
        : /token cap/i.test(a.status) ? 'Wrapped · cap'
        : /^wrapped/i.test(a.status) ? 'Wrapped' : 'Stopped';
      // P3: STALE? badge when live card has no token/output progress for >= 45 s
      const staleAge = (ticking && progAt[key]) ? Math.floor((now - progAt[key].at) / 1000) : 0;
      const staleBadge = (ticking && staleAge * 1000 >= STALE_CARD_MS)
        ? `<span class="kit-pill s-stale" title="No token or progress change for ${staleAge}s">STALE? ${staleAge}s</span>`
        : '';
      // P2: Per-card ✕ kill button on live cards
      const killHtml = (ticking || waiting)
        ? (killingAt[key]
          ? `<span class="kit-pill s-kill">Killing…</span>`
          : `<button class="kit-kill" data-kill="${i}" title="Kill ${name} now (marks Killed, frees KV slot)">✕</button>`)
        : '';
      h += `<div class="kit-card${isTerm ? ' kit-term' : ''}${dense && !expanded[i] ? ' kit-dense' : ''}" data-i="${i}">`;
      h += `<div class="kit-row"><span class="kit-q kit-av${ticking ? ' kit-spin' : runLoaded ? '' : ' kit-grey'}"${ticking ? spinStyle(a.tps > 0 ? a.tps : lastTps[i]) : ''}></span><div class="kit-who"><b>${name}</b><span class="kit-task" title="${esc(a.title)}">${esc(a.title)}</span></div>${staleBadge}<span class="kit-pill s-${k}" title="${esc(a.status)}">${pillText}</span>${killHtml}</div>`;
      h += `<div class="kit-meta"><span>${a.rounds} rounds</span><span>ctx ${Math.round((a.tokens || 0) / 1000)}k / ${capKi}</span>${ticking ? '<span class="kit-el"></span>' : `<span>${clock(a.secs)}</span>`}${tpsBadge}${a.uses && a.uses.length ? `<span style="color:#c4b5fd">+ ${esc(a.uses.join(', '))}</span>` : ''}</div>`;
      // P1: Only render progress bars on LIVE cards (terminal cards drop their bar so dead != alive)
      if (ticking) {
        h += `<div class="kit-bar"><div style="width:${pct}%"></div></div>`;
      }
      // P6: Git worktree handoff pill (branch + clean/dirty + click-to-copy path)
      if (a.git && a.git.branch && (!dense || expanded[i])) {
        const g = a.git;
        const leaf = String(g.path || '').replace(/\\/g, '/').split('/').filter(Boolean).slice(-2).join('/');
        const gCls = g.dirty > 0 ? 'g-dirty' : 'g-clean';
        const gText = `${g.branch} · ${g.dirty > 0 ? `${g.dirty} dirty` : 'clean'}${leaf ? ` · ${leaf}` : ''}`;
        h += `<div class="kit-git ${gCls}" data-copy-path="${esc(g.path || '')}" title="Click to copy worktree path: ${esc(g.path || '')}">⎇ ${esc(gText)}</div>`;
      }
      if ((ticking || waiting) && a.action) h += `<div class="kit-act">› ${esc(a.action)}</div>`;
      else if (k === 'fail') h += `<div class="kit-act" style="color:#f87171">${esc(a.status)}</div>`;
      // P4: Show concise report preview on collapsed terminal cards so timeouts never hide summaries
      if ((isTerm || k === 'ask') && a.report && !expanded[i] && !dense) h += `<div class="kit-preview">${esc(a.report.slice(0, 220))}</div>`;
      // the model's reasoning as it's written (Qwen's thinking is open text)
      if (ticking && a.think && !expanded[i] && !dense) h += `<div class="kit-think">${esc(a.think.slice(-320))}</div>`;
      if (expanded[i] && a.think) h += `<div class="kit-thinkfull">${esc(a.think)}</div>`;
      if (expanded[i]) {
        if (a.feed && a.feed.length) h += `<div class="kit-feed">${a.feed.map(f => `<div title="${esc(f)}">${esc(f)}</div>`).join('')}</div>`;
        if (a.report) h += `<div class="kit-report">${esc(a.report)}</div>`;
      }
      h += '</div>';
    }
    if (freeIdx.length) {
      // the free slots as chips: the same words in the tooltip, the context share beside the name
      h += '<div class="kit-grid">';
      for (const i of freeIdx) {
        h += `<div class="kit-chip${loaded ? '' : ' kit-off'}" title="Agent ${i + 1} · ${freeWord} · ${freePill} · ctx 0k / ${shareK}"><span class="kit-q kit-av${cap.spin ? ' kit-spin' : loaded ? '' : ' kit-grey'}"></span><b>Agent ${i + 1}</b><span class="kit-cx">${shareK}</span></div>`;
      }
      h += '</div>';
    }
    if (data) {
      const hiddenNote = hiddenTermCount > 0 ? ` · ${hiddenTermCount} finished cleared<button class="kit-showcleared">Show</button>` : '';
      h += `<div class="kit-logs">Click an agent for steps/report${hiddenNote}<br>Logs: <button class="kit-openlog" title="Open log folder in Explorer and copy path">${esc(data.logs)}</button></div>`;
    }
    // rebuild only when something but the clock changed, and never under the user's selection
    if (h !== lastHtml && !selecting()) {
      lastHtml = h;
      body.innerHTML = h;
      body.scrollTop = top;
      body.querySelectorAll('.kit-thinkfull').forEach(t => { t.scrollTop = t.scrollHeight; });
    }
    tick();
  }

  // poll the file: every second while open or while agents work, else every 4 s (for the dot)
  // Refresh: force-reload live.js and ask.js immediately, reset stale speed caches, and redraw.
  function refresh() {
    lastTps = {};
    lastTpsAt = {};
    leadWin = [];
    leadLastTps = 0;
    lastHtml = '';
    askDelay = 1500;
    pingNote = 'Refreshing…';
    render();
    poll();
    if (!askBusy) pollAsk();
    setTimeout(() => {
      const age = data ? Math.round((Date.now() - (data.updated || 0)) / 1000) : null;
      pingNote = !data ? 'No agent run on disk.'
        : stale() ? `Stale: no update for ${age} s (kit stopped).`
        : data.active ? `Updated (${age} s ago).`
        : data.interrupted ? 'Last run was interrupted.'
        : 'Updated (last run finished).';
      render();
      setTimeout(() => { pingNote = ''; render(); }, 3000);
    }, 500);
  }

  function pollGpu() {
    if (!GPU_URL || GPU_URL.startsWith('__')) return; // the placeholder, as in ensureToken
    const g = document.createElement('script');
    g.src = GPU_URL + '?t=' + Date.now();
    const fin = () => { g.remove(); gpu = window.__kitGpu || null; syncBrand(); };
    g.onload = fin;
    g.onerror = fin;
    document.head.appendChild(g);
  }

  function poll() {
    clearTimeout(timer);
    polled = Date.now();
    // gpu.js (speed, and which model is loaded): every poll while open, else every 3rd (the button's logo follows the model)
    if (open || (!LEGACY && gpuN++ % 3 === 0)) pollGpu();
    const s = document.createElement('script');
    s.src = LIVE + '?t=' + Date.now();
    const done = () => {
      s.remove();
      data = window.__kitAgents || null;
      syncBrand(); // no model said and no data (no run on disk, or a read error): the brand shown stays
      render();
      try { autoPost(); } catch (e) {} // a page it can't read must not stop the polling
      // away (not in front): every 10 s, or every 2 s while agents work (coming back polls at once)
      timer = setTimeout(poll, hot() ? (open || (data && data.active) ? 1000 : 4000) : (data && data.active ? 2000 : 10000));
    };
    s.onload = done;
    s.onerror = () => { window.__kitAgents = null; done(); };
    document.head.appendChild(s);
  }

  // Effort labels. Qwen has no native medium, so Bionic shows its levels as Off / Low / High /
  // Extra high. Show them as Low / Medium / High instead (Medium = the model's high, High = its
  // xhigh) wherever Bionic draws them: the effort menu, the chip in the chat box, and the model
  // menu's effort row. Only the words change, by editing the text node React owns (never
  // replacing it), and each element remembers what it showed so a second pass can't relabel twice.
  const RENAME = { 'Extra high': 'High', 'High': 'Medium' };
  const effortLeaves = root =>
    [...root.querySelectorAll('*')].filter(e => e.childNodes.length === 1 && e.firstChild.nodeType === 3 && (e.textContent.trim() in RENAME || e.dataset.kitShown));
  const rename = el => {
    const now = el.firstChild.nodeValue.trim();
    if (el.dataset.kitShown === now) return; // already ours
    const to = RENAME[now];
    if (!to) return;
    el.firstChild.nodeValue = el.firstChild.nodeValue.replace(now, to);
    el.dataset.kitShown = to;
  };
  // the chat box's area, where the model chip sits
  const composerArea = () => {
    let el = composer();
    for (let k = 0; el && k < 5; k++) el = el.parentElement;
    return el;
  };
  // Event driven (the old 500 ms poll walked every <body> child and each menu's whole subtree): Bionic mounts its menus
  // and dialogs as <body> children, so watch the body's child list, and each new child's own subtree while it is
  // open (a menu can fill or change after it mounts). Only those nodes are searched, never the whole page. The relabel
  // itself is unchanged and idempotent, so running it more often than needed changes nothing.
  const popRoots = new Set();
  const OWN = /^(kit|im|sp|tp|bionic-theme)-/;
  const POPUP = '[role="menu"], [role="listbox"], [role="dialog"]';
  const popups = () => {
    const out = [];
    for (const e of popRoots) {
      if (!e.isConnected) popRoots.delete(e);
      else if (e.getAttribute('data-radix-popper-content-wrapper') !== null || e.querySelector(POPUP)) out.push(e);
    }
    return out;
  };
  let relabelQueued = false;
  const queueRelabel = () => {
    if (relabelQueued || !hot()) return; // away: wake() relabels when the window comes back
    relabelQueued = true;
    requestAnimationFrame(() => { relabelQueued = false; relabelEffort(); });
  };
  function relabelEffort() {
    const area = composerArea();
    // Qwen is selected: its chip shows a Qwen model name
    const qwen = !!(area && /qwen/i.test(area.textContent));
    const roots = LEGACY ? [...document.body.children].filter(e => e.getAttribute && (e.getAttribute('data-radix-popper-content-wrapper') !== null || e.querySelector('[role="menu"], [role="listbox"], [role="dialog"]'))) : popups();
    // the effort menu itself: Off / Low / High / Extra high with no Medium
    for (const r of roots) {
      const words = [...r.querySelectorAll('*')].filter(e => e.childNodes.length === 1 && e.firstChild.nodeType === 3).map(e => e.dataset.kitShown ? '' : e.textContent.trim());
      const isEffortMenu = words.includes('Low') && words.includes('Off') && !words.includes('Medium');
      if (isEffortMenu || qwen) effortLeaves(r).forEach(rename);
    }
    if (area && qwen) effortLeaves(area).forEach(rename);
  }
  if (LEGACY) setInterval(relabelEffort, 500);
  else if (document.body) {
    const popWatch = new MutationObserver(queueRelabel); // one observer for the subtree of every open menu
    const trackPop = n => {
      popRoots.add(n);
      popWatch.observe(n, { childList: true, subtree: true, characterData: true });
    };
    new MutationObserver(recs => {
      let added = false;
      for (const r of recs) {
        for (const n of r.removedNodes) popRoots.delete(n);
        for (const n of r.addedNodes) {
          if (n.nodeType !== 1 || OWN.test(n.id)) continue; // not our own overlays
          trackPop(n);
          added = true;
        }
      }
      if (added) queueRelabel();
    }).observe(document.body, { childList: true });
    // Menus and dialogs that were already mounted when this script was injected (a reload, or Bionic opened with one
    // up) are body children too, and the observer above never saw them added. Seed with those once, skipping our own
    // overlays and the main app root: Bionic's <div id="root">, or (if that id ever changes) the child that holds the
    // chat box. The app root must never be watched: its subtree changes all the time and it is not a menu.
    const CHAT_BOX = 'textarea, [contenteditable="true"]';
    for (const n of document.body.children) {
      if (n.nodeType !== 1 || OWN.test(n.id) || n.id === 'root' || n.querySelector(CHAT_BOX)) continue;
      trackPop(n);
    }
    queueRelabel();
  }
  // Bionic redraws the chat box area often: watch just that area and relabel right after
  let watched = null, queued = false;
  const watcher = new MutationObserver(() => {
    if (queued || !hot()) return; // away: wake() relabels when the window comes back
    queued = true;
    requestAnimationFrame(() => { queued = false; relabelEffort(); });
  });
  const watchArea = () => {
    const area = composerArea();
    if (area && area !== watched) {
      watcher.disconnect();
      watcher.observe(area, { subtree: true, childList: true, characterData: true });
      watched = area;
    }
  };
  // every second while in front; every third tick also relabels, a slow safety net behind the observers
  let k3 = 0;
  setInterval(LEGACY ? watchArea : () => { if (!hot()) return; watchArea(); if (++k3 % 3 === 0) relabelEffort(); }, 1000);

  // Bionic's Mods: small scripts Qwen (or you) write, loaded into this window in name order. kit
  // lists them in _index.js. A file ending .off.js is skipped; an error in one doesn't stop others.
  const MODS = '__MODS_URL__';
  const idx = document.createElement('script');
  idx.src = MODS + '/_index.js?t=' + Date.now();
  idx.onload = () => {
    idx.remove();
    for (const f of window.__bionicMods || []) {
      const m = document.createElement('script');
      m.src = MODS + '/' + encodeURIComponent(f) + '?t=' + Date.now();
      m.onerror = () => console.warn('[Bionic\'s Mods] could not load', f);
      document.head.appendChild(m);
    }
  };
  idx.onerror = () => idx.remove();
  document.head.appendChild(idx);

  // Questionnaires: kit's ask_user tool writes ask.js; we show it as a card above the chat box.
  // The answers go back as the user's next chat message (this window can't reach kit directly).
  const ASK = '__ASK_URL__';
  style.textContent += `
#kit-ask { position: fixed; left: 50%; bottom: 150px; transform: translateX(-50%); width: min(720px, 92vw); max-height: 55vh; overflow-y: auto; z-index: 70; background: #1c1c1c; border: 1px solid #333; border-radius: 14px; padding: 14px 16px 12px; color: #e4e4e7; font-size: 14px; box-shadow: 0 12px 40px rgba(0,0,0,.5); }
#kit-ask .ka-head { display: flex; align-items: center; gap: 8px; font-weight: 600; font-size: 14px; margin-bottom: 8px; }
#kit-ask .ka-head span.kit-q { width: 18px; height: 18px; background: var(--kit-logo) center / contain no-repeat; display: inline-block; }
#kit-ask .ka-q { margin: 0 0 12px; line-height: 1.5; color: #b4b4bb; font-size: 14px; }
#kit-ask .ka-opts { display: flex; flex-direction: column; gap: 4px; }
#kit-ask .ka-opt { text-align: left; background: #232323; border: 1px solid transparent; color: #f4f4f5; border-radius: 10px; padding: 9px 13px; cursor: pointer; font-size: 14px; line-height: 1.35; }
#kit-ask .ka-opt:hover { background: #2c2c2c; border-color: #3a3a3a; }
#kit-ask .ka-opt.ka-on { border-color: #8b5cf6; background: rgba(139,92,246,.14); }
#kit-ask .ka-else { color: #c4b5fd; background: transparent; border: 1px dashed #333; }
#kit-ask.ka-docked { transform: none; }
#kit-ask .ka-x { background: none; border: 0; color: #a1a1aa; font-size: 17px; cursor: pointer; line-height: 1; margin-left: 10px; padding: 0 2px; }
#kit-ask .ka-step { color: #a1a1aa; font-weight: 400; margin-left: auto; font-size: 12px; }
#kit-ask .ka-other { width: 100%; box-sizing: border-box; margin-top: 4px; background: #151515; border: 1px solid #3a3a3a; border-radius: 10px; padding: 9px 13px; color: #e4e4e7; font-size: 14px; outline: none; }
#kit-ask .ka-foot { display: flex; justify-content: flex-end; gap: 8px; margin-top: 12px; }
#kit-ask .ka-foot button { border: 0; border-radius: 9px; padding: 6px 14px; cursor: pointer; font-size: 13px; }
#kit-ask .ka-skip { background: #262626; color: #a1a1aa; }
#kit-ask .ka-cancel { margin-right: auto; } /* Cancel on the left, Skip and Send on the right */
#kit-ask .ka-send { background: #7c3aed; color: #fff; }
#kit-ask .ka-send:disabled { opacity: .4; cursor: default; }
`;
  let shownAsk = 0;
  // the chat box's visible frame: the first ancestor clearly taller than the text field
  function composerFrame() {
    const box = composer();
    let el = box;
    while (el && el.parentElement && el.getBoundingClientRect().height < (box ? box.getBoundingClientRect().height + 40 : 0)) el = el.parentElement;
    const r = el && el.getBoundingClientRect();
    return r && r.width >= 300 ? r : null;
  }
  // dock the card just above the chat box, as wide as it; centered if the box isn't found
  function placeAsk() {
    const r = composerFrame();
    if (!r) { askCard.classList.remove('ka-docked'); askCard.style.left = askCard.style.width = askCard.style.bottom = ''; return; }
    askCard.classList.add('ka-docked');
    askCard.style.left = r.left + 'px';
    askCard.style.width = r.width + 'px';
    askCard.style.bottom = (innerHeight - r.top + 10) + 'px';
  }
  addEventListener('resize', () => { if (askCard.style.display !== 'none') placeAsk(); if (draftChip.style.display !== 'none') placeChip(); });
  const askCard = document.createElement('div');
  askCard.id = 'kit-ask';
  askCard.style.display = 'none';

  // The user's draft, never lost: when an answer goes through the chat box, what the user had
  // typed is kept here (and in localStorage, so a reload keeps it too) until it's safely back in
  // an empty chat box. If it can't go back on its own, a chip above the chat box holds it.
  style.textContent += `
#kit-draft { position: fixed; left: 50%; bottom: 150px; transform: translateX(-50%); z-index: 71; display: flex; align-items: center; gap: 8px; max-width: min(720px, 92vw); background: #1c1c1c; border: 1px solid #8b5cf6; border-radius: 10px; padding: 7px 10px; color: #e4e4e7; font-size: 13px; box-shadow: 0 8px 24px rgba(0,0,0,.45); }
#kit-draft.kd-docked { transform: none; }
#kit-draft .kd-msg { flex: 1; min-width: 0; line-height: 1.4; }
#kit-draft .kd-msg i { color: #a1a1aa; font-style: normal; display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
#kit-draft button { border: 0; border-radius: 7px; padding: 4px 10px; cursor: pointer; font-size: 12.5px; background: #262626; color: #e4e4e7; flex: none; }
#kit-draft .kd-restore { background: #7c3aed; color: #fff; }
#kit-draft .kd-x { background: none; color: #a1a1aa; font-size: 16px; padding: 0 2px; }
`;
  const DRAFT_KEY = 'kitDraftSaved';
  const draftChip = document.createElement('div');
  draftChip.id = 'kit-draft';
  draftChip.style.display = 'none';
  const boxText = b => (b.tagName === 'TEXTAREA' ? b.value : b.innerText).replace(/​/g, '');
  const same = (a, b) => a.replace(/\s+/g, ' ').trim() === b.replace(/\s+/g, ' ').trim();
  const savedDraft = () => localStorage.getItem(DRAFT_KEY) || '';
  const forgetDraft = () => { localStorage.removeItem(DRAFT_KEY); draftChip.style.display = 'none'; };
  // the Send button that belongs to this chat box (Bionic can keep more than one box mounted)
  function sendButton(box) {
    for (let el = box, k = 0; el && k < 10; el = el.parentElement, k++) {
      const b = [...el.querySelectorAll('button')].find(x => /send/i.test(x.getAttribute('aria-label') || x.title || ''));
      if (b) return b;
    }
    return null;
  }
  // Put `text` into an EMPTY chat box, as a paste: the editor (ProseMirror) inserts it as one
  // change, so a multi-line draft can't look like an Enter press and send itself.
  function fillEmpty(box, text) {
    box.focus();
    if (box.tagName === 'TEXTAREA') {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(box, text);
      box.dispatchEvent(new Event('input', { bubbles: true }));
      return;
    }
    const dt = new DataTransfer();
    dt.setData('text/plain', text);
    const ev = new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true });
    box.dispatchEvent(ev);
    if (!ev.defaultPrevented) document.execCommand('insertText', false, text);
  }
  function placeChip() {
    const r = composerFrame();
    if (!r) { draftChip.classList.remove('kd-docked'); draftChip.style.left = draftChip.style.bottom = ''; return; }
    draftChip.classList.add('kd-docked');
    draftChip.style.left = r.left + 'px';
    draftChip.style.bottom = (innerHeight - r.top + 10) + 'px';
  }
  // show the chip: `why` says what happened; the saved draft is offered back
  function showChip(why) {
    const d = savedDraft();
    if (!d.trim() && !why) return forgetDraft();
    draftChip.innerHTML = `<div class="kd-msg">${esc(why || 'Your draft was saved.')}${d.trim() ? `<i title="${esc(d)}">${esc(d.slice(0, 140))}</i>` : ''}</div>`
      + (d.trim() ? '<button class="kd-restore" title="Put your draft back in the chat box (when it is empty), or at its end">Restore draft</button><button class="kd-copy">Copy</button>' : '')
      + '<button class="kd-x" title="Close (the draft is discarded)">×</button>';
    if (!draftChip.isConnected) document.body.appendChild(draftChip);
    draftChip.style.display = 'flex';
    placeChip();
  }
  draftChip.addEventListener('click', e => {
    const d = savedDraft();
    if (e.target.closest('.kd-x')) return forgetDraft();
    if (e.target.closest('.kd-copy')) { navigator.clipboard && navigator.clipboard.writeText(d); return; }
    if (!e.target.closest('.kd-restore')) return;
    const box = composer();
    if (!box) return;
    if (!boxText(box).trim()) { fillEmpty(box, d); return forgetDraft(); }
    // the box has text: add the draft at its end, never over it
    box.focus();
    if (box.tagName === 'TEXTAREA') {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(box, box.value + '\n' + d);
      box.dispatchEvent(new Event('input', { bubbles: true }));
      return forgetDraft();
    }
    const sel = getSelection(), range = document.createRange();
    range.selectNodeContents(box);
    range.collapse(false);
    sel.removeAllRanges();
    sel.addRange(range);
    // let the editor see the caret move before the paste lands
    setTimeout(() => {
      const dt = new DataTransfer();
      dt.setData('text/plain', '\n' + d);
      const ev = new ClipboardEvent('paste', { clipboardData: dt, bubbles: true, cancelable: true });
      box.dispatchEvent(ev);
      if (ev.defaultPrevented) forgetDraft();
      else showChip('Couldn\'t add it automatically: copy it and paste it into the chat box.');
    }, 50);
  });
  // a draft saved before a reload: offer it again
  setTimeout(() => { if (savedDraft().trim()) showChip('Your draft from before was saved.'); }, 1500);

  // Trigger Bionic's REAL native `/compact` slash command (lmstudio/context-compaction-v1),
  // which summarizes and actually replaces the session's context via appendRedirect.
  function runNativeCompact() {
    const box = composer();
    if (!box) {
      toast('Chat composer not found — open a chat tab first.');
      return;
    }
    const existing = boxText(box).trim();
    if (existing && !/^\/comp/i.test(existing)) {
      const old = savedDraft();
      localStorage.setItem(DRAFT_KEY, old.trim() && !same(old, existing) ? old + '\n\n' + existing : existing);
    }
    // Suppress custom skill-picker.js while we open & trigger Bionic's native slash-command menu.
    window.__kitSuppressPicker = true;
    const sp = document.getElementById('sp-pop');
    if (sp) sp.style.display = 'none';
    box.focus();
    if (box.tagName === 'TEXTAREA') {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(box, '/compact');
      box.dispatchEvent(new Event('input', { bubbles: true }));
    } else {
      document.execCommand('selectAll', false);
      document.execCommand('insertText', false, '/compact');
    }
    let tries = 0;
    const finish = ok => {
      setTimeout(() => { window.__kitSuppressPicker = false; }, 350);
      if (ok) toast('Triggered Bionic native compaction…', 3000);
      else toast('Typed /compact — press Enter in the chat box to compact.', 4000);
    };
    const attempt = () => {
      tries++;
      // Look for Bionic's native slash-command menu option ("Summarize and replace older context")
      const candidates = [...document.querySelectorAll('button, [role="option"], [role="menuitem"], [data-radix-collection-item], div')]
        .filter(el => el.offsetParent !== null && !el.closest('#kit-agents-panel, #sp-pop, #kit-ask, #kit-draft'));
      const hit = candidates.find(el => {
        const t = (el.textContent || '').trim();
        return t.length < 120 && /Summarize and replace older context/i.test(t) && el.children.length <= 5;
      });
      if (hit) {
        const btn = hit.closest('button, [role="option"], [role="menuitem"]') || hit;
        btn.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, cancelable: true, button: 0 }));
        btn.dispatchEvent(new MouseEvent('mousedown', { bubbles: true, cancelable: true, button: 0 }));
        btn.click();
        return finish(true);
      }
      if (tries < 12) return setTimeout(attempt, 50);
      // Fallback: dispatch Enter on the composer so ProseMirror's native handleEntrySearchKeyDown runs /compact
      const cur = composer();
      if (cur) {
        cur.focus();
        cur.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true, cancelable: true }));
        return finish(true);
      }
      finish(false);
    };
    setTimeout(attempt, 90);
  }
  window.__kitRunNativeCompact = runNativeCompact;

  // Put text in Bionic's chat box and send it; copy it instead if the box isn't found. The user's
  // draft is saved first and only ever put back into an empty box: if Send is missing or
  // disabled (Qwen busy), nothing is sent or cleared, the answer stays in the box, and the
  // draft waits in the chip.
  function sendToChat(text) {
    const box = composer();
    if (!box) {
      navigator.clipboard && navigator.clipboard.writeText(text);
      alert('Answers copied: paste them into the chat and send.');
      return;
    }
    const draft = boxText(box);
    if (draft.trim()) {
      // an older draft still waiting in the chip is kept too, never overwritten
      const old = savedDraft();
      localStorage.setItem(DRAFT_KEY, old.trim() && !same(old, draft) && !same(old, text) ? old + '\n\n' + draft : draft);
    }
    box.focus();
    if (box.tagName === 'TEXTAREA') {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(box, text);
      box.dispatchEvent(new Event('input', { bubbles: true }));
    } else {
      document.execCommand('selectAll', false);
      document.execCommand('insertText', false, text);
    }
    setTimeout(() => {
      const now = composer(); // React may have remounted it
      const send = now && sendButton(now);
      if (!send || send.disabled) {
        showChip(`Not sent: Bionic's Send button isn't available (${who()} may be busy). Your answers are in the chat box; press Send when it's ready.`);
        return;
      }
      send.click();
      if (!draft.trim()) return;
      // wait for the box to empty after sending, then put the draft back, unless the user has
      // started typing something new (then the chip keeps the draft)
      const t0 = Date.now();
      const check = () => {
        const b = composer();
        const cur = b ? boxText(b) : null;
        if (b && !cur.trim()) { fillEmpty(b, savedDraft() || draft); return forgetDraft(); }
        if (b && !same(cur, text)) return showChip('Your draft was saved: you typed something new, so it wasn\'t put back.');
        if (Date.now() - t0 > 4000) return showChip(b ? 'The answers may not have been sent: they are still in the chat box. Your draft was saved.' : 'Your draft was saved.');
        setTimeout(check, 150);
      };
      setTimeout(check, 150);
    }, 120);
  }

  // Auto-post: when helpers finish or ask, tell the lead in its own chat, so it needn't sit in agents_wait (its
  // tool text says: don't poll, kit posts a message). One message per batch (events that land within POST_BATCH_MS
  // of each other), each event once (kept in localStorage, so a reload doesn't repeat it), only into the chat the
  // run was first seen in, only while the lead is idle and the chat box is empty.
  const POSTED_KEY = 'kitPostedV1', POST_BATCH_MS = 5000;
  const loadPosted = () => {
    try {
      const o = JSON.parse(localStorage.getItem(POSTED_KEY) || '{}');
      return o && typeof o.run === 'string' && o.said && typeof o.said === 'object' ? o : { run: '', chat: '', said: {} };
    } catch (e) { return { run: '', chat: '', said: {} }; }
  };
  const savePosted = o => { try { localStorage.setItem(POSTED_KEY, JSON.stringify(o)); } catch (e) {} };
  // the open chat: Bionic's own session id when the page shows one, else the route and the selected tab
  const chatKey = () => {
    const el = [...document.querySelectorAll('[data-bionic-session-id]')].filter(e => e.offsetParent !== null && !e.closest(NOT_BOX)).pop();
    const id = el && el.getAttribute('data-bionic-session-id');
    return id ? 'id:' + id : 'sig:' + sigOld();
  };
  // what there is to say about an agent now: 'ask', 'end', or '' while it works or waits in the queue
  const postWord = a => { const k = kind(a.status); return k === 'ask' ? 'ask' : k === 'work' || k === 'queue' ? '' : 'end'; };
  let postSince = 0, postLen = -1, postLenAt = 0;
  function autoPost() {
    if (!data || !data.run || !Array.isArray(data.agents)) return;
    const now = Date.now();
    const liveRun = !!data.active && !stale();
    let rec = loadPosted();
    if (rec.run !== data.run) {
      // a run seen for the first time belongs to the chat that is open now. One that is already over (an old live.js
      // when Bionic starts) has nothing left to announce.
      rec = { run: data.run, chat: onChat ? chatKey() : '', said: {} };
      if (!liveRun) data.agents.forEach((a, i) => { rec.said[i] = postWord(a); });
      savePosted(rec);
    }
    let changed = false;
    const due = [];
    data.agents.forEach((a, i) => {
      const w = postWord(a);
      if (w === (rec.said[i] || '')) return;
      // working again (continued, answered), or the lead already has it from agents_wait: nothing to post
      if (!w || a.told || data.collected) { rec.said[i] = w; changed = true; return; }
      due.push(i);
    });
    if (!rec.chat && onChat && liveRun) { rec.chat = chatKey(); changed = true; }
    if (changed) savePosted(rec);
    if (!due.length) { postSince = 0; return; }
    if (!autoPostOn()) return;
    if (!postSince) postSince = now;
    // the lead's chat is quiet when its text hasn't grown for 3 s and no Stop button shows
    const reg = document.querySelector('[data-bionic-session-transcript-region="true"]');
    const len = reg ? (reg.textContent || '').length : 0;
    if (len !== postLen) { postLen = len; postLenAt = now; }
    if (now - postSince < POST_BATCH_MS) return; // let the events of the same moment gather into one message
    if (!onChat || chatKey() !== rec.chat) return; // another chat or screen is open: wait until the run's chat is back
    const stopBtn = document.querySelector('button[aria-label*="stop" i], button[title*="stop" i]');
    if ((stopBtn && stopBtn.offsetParent !== null && !stopBtn.disabled) || now - postLenAt < 3000) return;
    // Basalt: more requests running than helpers working means the lead is writing. gpu.js is read less often while
    // the panel is closed, so ask for it and give it a few seconds; without it the page's own signs above decide.
    const g = gpu && now - (gpu.updated || 0) < 10000 ? gpu : null;
    if (!g && now - postSince < POST_BATCH_MS + 6000) { pollGpu(); return; }
    const busy = liveRun ? data.agents.filter(a => kind(a.status) === 'work').length : 0;
    if (g && (g.brun || 0) > busy) return;
    const box = composer();
    if (!box || boxText(box).trim()) return; // the user is typing: never over their text; try again at the next poll
    const list = w => due.filter(i => postWord(data.agents[i]) === w).map(i => {
      const a = data.agents[i], nm = a.name || `Agent ${i + 1}`;
      return w === 'end' && kind(a.status) !== 'done' ? `${nm}: ${String(a.status).split(/[(:]/)[0].trim()}` : nm;
    });
    const ended = list("end"), asks = list("ask");
    const parts = [];
    if (ended.length) parts.push(`${ended.length} helper${ended.length === 1 ? '' : 's'} finished (${ended.join(', ')})`);
    if (asks.length) parts.push(`${asks.length} ${asks.length === 1 ? 'has' : 'have'} a question (${asks.join(', ')})`);
    const left = data.agents.filter(a => !postWord(a)).length;
    due.forEach(i => { rec.said[i] = postWord(data.agents[i]); });
    savePosted(rec); // before sending, so a reload in between can't post it twice
    postSince = 0;
    sendToChat(`[kit] ${parts.join('; ')}${left ? `; ${left} still working or queued` : ''}. Collect with agents_wait (seconds 5)${asks.length ? ', answer with agents_answer,' : ''} and continue.`);
  }

  // One question at a time, like a quiz: clicking an answer moves on (a multi-choice question
  // has Next); "Something else" opens a text box; after the last answer, they're sent.
  function showAsk(ask) {
    shownAsk = ask.id;
    const answers = ask.questions.map(() => []);
    let i = 0, typing = false;
    const multiPick = new Set();
    const finish = text => {
      localStorage.setItem('kitAskDone', String(ask.id));
      askCard.style.display = 'none';
      sendToChat(text);
    };
    const next = () => {
      i += 1;
      typing = false;
      multiPick.clear();
      if (i < ask.questions.length) return draw();
      const lines = ask.questions.map((q, k) => ask.questions.length === 1 ? answers[k].join('; ') : `${k + 1}. ${q.question}\n-> ${answers[k].join('; ')}`);
      finish(lines.join('\n'));
    };
    const draw = () => {
      const q = ask.questions[i];
      let h = `<div class="ka-head"><span class="kit-q"></span>${brand.name} asks${ask.questions.length > 1 ? `<span class="ka-step">${i + 1} of ${ask.questions.length}</span>` : '<span class="ka-step"></span>'}<button class="ka-x" title="Close without answering">×</button></div>`;
      h += `<div class="ka-q">${esc(q.question)}${q.multi ? ' <span style="color:#a1a1aa">(pick any)</span>' : ''}</div><div class="ka-opts">`;
      q.options.forEach((o, j) => { h += `<button class="ka-opt${multiPick.has(j) ? ' ka-on' : ''}" data-o="${j}">${esc(o)}</button>`; });
      h += typing
        ? '<input class="ka-other" placeholder="Type your answer, then press Enter">'
        : '<button class="ka-opt ka-else">Something else…</button>';
      h += `</div><div class="ka-foot"><button class="ka-skip ka-cancel" title="Close without answering">Cancel</button><button class="ka-skip" title="Let ${who()} decide">Skip</button>`;
      if (q.multi) h += `<button class="ka-send ka-next"${multiPick.size ? '' : ' disabled'}>${i + 1 < ask.questions.length ? 'Next' : 'Send'}</button>`;
      h += '</div>';
      askCard.innerHTML = h;
      const box = askCard.querySelector('.ka-other');
      if (box) box.focus();
    };
    askCard.onclick = e => {
      const q = ask.questions[i];
      if (e.target.closest('.ka-x, .ka-cancel')) { localStorage.setItem('kitAskDone', String(ask.id)); askCard.style.display = 'none'; return; }
      if (e.target.closest('.ka-skip')) return finish('(I skipped your questions: use your best judgment.)');
      if (e.target.closest('.ka-else')) { typing = true; return draw(); }
      if (e.target.closest('.ka-next')) { answers[i] = [...multiPick].map(j => q.options[j]); return next(); }
      const o = e.target.closest('.ka-opt');
      if (!o || o.dataset.o === undefined) return;
      const j = +o.dataset.o;
      if (q.multi) { multiPick.has(j) ? multiPick.delete(j) : multiPick.add(j); return draw(); }
      answers[i] = [q.options[j]];
      next();
    };
    askCard.onkeydown = e => {
      const box = e.target.closest('.ka-other');
      if (!box || e.key !== 'Enter' || !box.value.trim()) return;
      e.preventDefault();
      answers[i] = [...[...multiPick].map(j => ask.questions[i].options[j]), box.value.trim()];
      next();
    };
    askCard.oninput = null;
    draw();
    if (!askCard.isConnected) document.body.appendChild(askCard);
    askCard.style.display = 'block';
    placeAsk();
  }

  // ask.js usually doesn't exist (nobody is asking), so most loads fail. Backoff: after consecutive load errors the
  // wait grows 1.5 -> 3 -> 6 -> 12 s (the cap); a load that works, or the window coming back to the front, resets it
  // to 1.5 s. While the window is in front (hot) the wait stops at 3 s, so a question card never shows up more than
  // about 3 s late; 12 s is only for a window that is away (coming back polls at once). (bionicPerfLegacy = '1': a flat 1.5 s.)
  let askTimer = 0, askDelay = 1500, askBusy = false;
  const askWait = ok => {
    if (ok) return askDelay = 1500;
    const w = askDelay;
    askDelay = Math.min(12000, askDelay * 2);
    return hot() ? Math.min(w, 3000) : w;
  };
  function pollAsk() {
    clearTimeout(askTimer);
    askBusy = true;
    const s = document.createElement('script');
    s.src = ASK + '?t=' + Date.now();
    const done = ok => {
      askBusy = false;
      s.remove();
      const a = window.__kitAsk;
      window.__kitAsk = null;
      // the question was withdrawn (file gone): close the card
      if (!a && askCard.style.display !== 'none') askCard.style.display = 'none';
      if (askCard.style.display !== 'none') placeAsk();
      // new, unanswered, and asked in the last 30 minutes
      if (a && a.id && a.id !== shownAsk && String(a.id) !== localStorage.getItem('kitAskDone') && Date.now() - a.id < 30 * 60 * 1000) showAsk(a);
      askTimer = setTimeout(pollAsk, LEGACY ? 1500 : askWait(ok));
    };
    s.onload = () => done(true);
    s.onerror = () => done(false);
    document.head.appendChild(s);
  }

  // Ctrl+R / F5 reload the window (Bionic has no reload key): picks up a new kit panel or mod
  addEventListener('keydown', e => {
    if ((e.ctrlKey && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'r') || e.key === 'F5') { e.preventDefault(); location.reload(); }
  }, true);

  setInterval(LEGACY ? place : () => { if (hot()) place(); }, 400); // quick enough to hide the panel as you switch screens
  place();
  poll();
  pollAsk();

  if (!LEGACY) {
    // A click, a key that is not typing, a route or a title change: the screen may have changed, so look again at
    // its tab signature and at the nodes kept above (Bionic redraws a moment later, hence the 600 ms window).
    const noteNav = () => { sigDirty = true; sigHot = performance.now() + 600; compAt = 0; anchorAt = 0; };
    addEventListener('click', noteNav, true);
    addEventListener('keydown', e => { if (e.key.length > 1 || e.ctrlKey || e.metaKey || e.altKey) noteNav(); }, true);
    addEventListener('popstate', noteNav);
    if (window.navigation) navigation.addEventListener('currententrychange', noteNav);
    const ttl = document.querySelector('title');
    if (ttl) new MutationObserver(noteNav).observe(ttl, { childList: true, subtree: true, characterData: true });
    // Back in front (focus, or the window turned visible): everything the gates skipped runs once at once.
    const wake = () => {
      if (!hot()) return;
      noteNav();
      place();
      relabelEffort();
      watchArea();
      askDelay = 1500;
      if (!askBusy) pollAsk();
      if (Date.now() - polled > 1500) poll();
    };
    addEventListener('focus', wake);
    document.addEventListener('visibilitychange', wake);
  }
})();
