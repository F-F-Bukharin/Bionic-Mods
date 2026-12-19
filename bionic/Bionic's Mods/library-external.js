// Bionic's Mods: library-external.js
// Lists the External API models (external-api-models.json) at the bottom of Library > My Models, which only lists
// models on disk. Read-only rows: name, engine, context, vision, reasoning levels, slots, endpoint, Copy buttons.
// The data below is written by apply.ps1 (name, model id, endpoint, limits; never any API key). Re-run
// `apply.ps1 -SkipPrompt` after editing external-api-models.json to refresh it, then press Ctrl+R in Bionic.
// Turn it off: rename this file to library-external.off.js (Ctrl+R) or delete it.
(() => {
  if (window.__kitxlLib) return;
  window.__kitxlLib = true;

  const MODELS = [{"name":"Qwen 4 Optimal-B","model":"Qwen4-35B-A3B-abliterated-NVFP4.basalt","baseUrl":"http://127.0.0.1:8080/v1","apiStyle":"chatCompletions","maxContextLength":229376,"maxOutputTokens":32768,"vision":false,"reasoningLevels":["off","low","medium","xhigh"],"engine":"Basalt","slots":20}];
  const CFG_PATH = "C:\\Users\\Huntress\\.lmstudio\\apps\\bionic\\external-api-models.json";
  const HOST_ID = 'kitxl-ext-models';
  const STYLE_ID = 'kitxl-style';
  // The same classes the native rows use (they are in Bionic's stylesheet already).
  const ROW = 'group flex flex-col rounded-bio-lg px-3 py-3 transition-colors hover:bg-bio-sheet';
  const ACTIONS = 'flex flex-none items-center gap-1 opacity-100 transition-opacity sm:opacity-0 sm:group-focus-within:opacity-100 sm:group-hover:opacity-100';

  const style = document.createElement('style');
  style.id = STYLE_ID;
  style.textContent =
    '#' + HOST_ID + ' .kitxl-chip{display:inline-flex;align-items:center;border:1px solid rgba(128,128,128,.35);border-radius:999px;' +
    'padding:0 6px;font:11px/16px ui-monospace,SFMono-Regular,Consolas,monospace;opacity:.85;white-space:nowrap}' +
    '#' + HOST_ID + ' .kitxl-btn{font:inherit;font-size:11px;line-height:16px;padding:2px 8px;border-radius:6px;' +
    'border:1px solid rgba(128,128,128,.35);background:transparent;color:inherit;cursor:pointer;opacity:.8}' +
    '#' + HOST_ID + ' .kitxl-btn:hover{opacity:1}';
  document.head.appendChild(style);

  const el = (tag, cls, text) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  };

  const fmtCtx = n => (n >= 1048576 ? (n / 1048576).toFixed(n % 1048576 ? 1 : 0) + 'M' : Math.round(n / 1024) + 'K') + ' ctx';

  // Lucide "plug" icon, drawn inline so nothing has to be imported.
  const plug = () => {
    const wrap = el('div', 'flex h-5 w-5 flex-none items-center justify-center text-bio-foreground-2');
    wrap.innerHTML = '<svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="2" ' +
      'stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 22v-5"/><path d="M9 8V2"/>' +
      '<path d="M15 8V2"/><path d="M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z"/></svg>';
    return wrap;
  };

  const copyBtn = (label, text) => {
    const b = el('button', 'kitxl-btn', label);
    b.type = 'button';
    b.title = text;
    b.addEventListener('click', e => {
      e.stopPropagation();
      const done = () => { b.textContent = 'Copied'; setTimeout(() => { b.textContent = label; }, 1200); };
      try { navigator.clipboard.writeText(text).then(done, () => {}); } catch (err) { /* clipboard blocked: nothing to do */ }
    });
    return b;
  };

  const row = (m, chipClass) => {
    const art = el('article', ROW);
    const top = el('div', 'flex min-w-0 items-center justify-between gap-3');
    const left = el('div', 'flex min-w-0 flex-1 items-start gap-3');
    left.appendChild(plug());
    const body = el('div', 'min-w-0 flex-1');
    const head = el('div', 'flex min-w-0 flex-wrap items-center gap-1.5');
    head.appendChild(el('h3', 'max-w-full select-text truncate text-[13px] font-medium leading-[18px] text-bio-foreground', m.name));
    const chips = ['External API'];
    if (m.engine) chips.push(m.engine + (m.slots ? ' \u00b7 ' + m.slots + ' slots' : ''));
    if (m.maxContextLength) chips.push(fmtCtx(m.maxContextLength));
    if (m.vision) chips.push('vision');
    if (m.reasoningLevels && m.reasoningLevels.length) chips.push('reasoning: ' + m.reasoningLevels.join('/'));
    for (const c of chips) head.appendChild(el('span', chipClass || 'kitxl-chip', c));
    const sub = el('div', 'mt-1.5 flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px] leading-4 text-bio-foreground-3');
    sub.appendChild(el('span', 'max-w-full select-text truncate font-mono', m.model + ' @ ' + m.baseUrl));
    body.appendChild(head);
    body.appendChild(sub);
    left.appendChild(body);
    const actions = el('div', ACTIONS);
    actions.appendChild(copyBtn('Copy ID', m.name));
    if (CFG_PATH) actions.appendChild(copyBtn('Copy config path', CFG_PATH));
    top.appendChild(left);
    top.appendChild(actions);
    art.appendChild(top);
    return art;
  };

  let sig = '';

  function tick() {
    if (document.visibilityState !== 'visible') return;
    const host0 = document.getElementById(HOST_ID);
    let h1 = null;
    for (const h of document.querySelectorAll('h1')) {
      if (h.textContent.trim() === 'My Models') { h1 = h; break; }
    }
    const header = h1 && h1.closest('header');
    const root = header && header.parentElement;
    if (!root) { if (host0) host0.remove(); sig = ''; return; }
    let section = null;
    for (const c of root.children) { if (c.tagName === 'SECTION') { section = c; break; } }
    const input = root.querySelector('input');
    const q = input ? input.value.trim().toLowerCase() : '';
    const list = MODELS.filter(m => !q || (m.name + ' ' + m.model).toLowerCase().includes(q));
    const proto = section && section.querySelector('article h3 + *');
    const chipClass = proto && proto.className ? String(proto.className) : '';
    const want = q + '|' + list.length + '|' + chipClass;
    if (host0 && host0.parentElement === root && (!section || host0.previousElementSibling === section) && sig === want) return;
    if (host0) host0.remove();
    sig = want;
    if (!list.length) return;
    const host = el('div', '');
    host.id = HOST_ID;
    const label = el('div', 'text-[11px] leading-4 text-bio-foreground-3', 'External API models (served elsewhere, nothing on disk)');
    label.style.padding = '20px 12px 4px';
    host.appendChild(label);
    const sec = el('section', 'flex flex-col');
    for (const m of list) sec.appendChild(row(m, chipClass));
    host.appendChild(sec);
    if (section && section.nextSibling) root.insertBefore(host, section.nextSibling);
    else root.appendChild(host);
  }

  window.__kitxlLib = { refresh: tick, models: MODELS };
  setInterval(tick, 1000);
  tick();
})();
