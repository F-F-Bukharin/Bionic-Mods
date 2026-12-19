// Bionic's Mods: basalt-instances.js
// Shows the Basalt model behind kit's gate (Qwen 4 Optimal-B) on Developer > Loaded Instances, which only lists
// Bionic's own llama.cpp models, with an Eject button while it runs (stops Basalt, frees its ~15 GB VRAM and ~33 GB
// RAM; the next Optimal-B prompt starts it again). The button goes through kit's local server (127.0.0.1:7860,
// /kit/basalt-stop, behind its token), because the gate only accepts JSON POSTs, which a page
// can't send. Status comes from kit's agents\gpu.js (its "gate" part), re-read every 2 s while the page is open.
// Turn it off: rename this file to basalt-instances.off.js (Ctrl+R) or delete it.
(() => {
  if (window.__kitBasaltInst) return;
  window.__kitBasaltInst = true;

  const HOME = 'C:/Users/Huntress';
  const GPU_URL = 'file:///' + HOME + '/AppData/Local/qwen-kit/agents/gpu.js';
  const TOKEN_URL = 'file:///' + HOME + '/.lmstudio/image-gen/token.js';
  const KIT = 'http://127.0.0.1:7860';
  const HOST_ID = 'kitbi-basalt-row';

  const style = document.createElement('style');
  style.textContent =
    '#' + HOST_ID + '{margin:8px 0 12px;border:1px solid rgba(128,128,128,.3);border-radius:10px;padding:10px 12px;' +
    'display:flex;align-items:center;gap:10px}' +
    '#' + HOST_ID + ' .kitbi-name{font-weight:600}' +
    '#' + HOST_ID + ' .kitbi-meta{opacity:.7;font-size:12px}' +
    '#' + HOST_ID + ' .kitbi-dot{width:8px;height:8px;border-radius:99px;flex:none}' +
    '#' + HOST_ID + ' button{margin-left:auto;font:inherit;font-size:12px;padding:3px 10px;border-radius:6px;' +
    'border:1px solid rgba(128,128,128,.4);background:transparent;color:inherit;cursor:pointer}' +
    '#' + HOST_ID + ' button:disabled{opacity:.5;cursor:default}';
  document.head.appendChild(style);

  let gate = null, busy = '', loading = false;

  // one script tag at a time, removed after it runs (no growth over hours)
  const loadScript = (url, done) => {
    const s = document.createElement('script');
    s.src = url + '?t=' + Date.now();
    s.onload = s.onerror = () => { s.remove(); done(); };
    document.head.appendChild(s);
  };

  const readGate = () => {
    if (loading) return;
    loading = true;
    loadScript(GPU_URL, () => {
      loading = false;
      const g = window.__kitGpu;
      gate = g && g.gate ? g.gate : null;
      render();
    });
  };

  const ask = (path, label) => {
    const go = () => {
      const tok = window.__kitImagesToken;
      if (!tok) { busy = ''; render(); return; }
      const f = document.createElement('iframe');
      f.style.cssText = 'position:fixed;width:0;height:0;border:0;opacity:0;pointer-events:none';
      f.src = KIT + path + '?token=' + encodeURIComponent(tok);
      document.body.appendChild(f);
      // the gate answers stop in a few seconds and start in ~35 s; the status re-read shows the result
      setTimeout(() => f.remove(), path.endsWith('start') ? 150000 : 30000);
    };
    busy = label;
    render();
    if (window.__kitImagesToken) go(); else loadScript(TOKEN_URL, go);
    setTimeout(() => { busy = ''; readGate(); }, path.endsWith('start') ? 40000 : 6000);
  };

  // the Loaded Instances heading, if that page is open
  const heading = () => {
    for (const h of document.querySelectorAll('h1, h2, h3')) {
      if (h.textContent.trim() === 'Loaded Instances') return h;
    }
    return null;
  };

  const render = () => {
    const h = heading();
    let host = document.getElementById(HOST_ID);
    if (!h || !gate || !gate.phase) { if (host) host.remove(); return; }
    if (!host) {
      host = document.createElement('div');
      host.id = HOST_ID;
      const anchor = h.closest('div') || h;
      anchor.insertAdjacentElement('afterend', host);
    }
    const phase = gate.phase;
    const up = phase === 'running' || phase === 'starting';
    const color = phase === 'running' ? '#22c55e' : phase === 'starting' ? '#fbbf24' : '#71717a';
    const name = gate.name || 'Basalt';
    const meta = [gate.label, 'Basalt', phase, gate.slots ? gate.slots + ' slots' : '', gate.ctx ? Math.round(gate.ctx / 1024) + 'k ctx' : '', gate.kv]
      .filter(Boolean).join(' · ');
    const btn = busy ? busy + '…' : up ? 'Eject' : '';
    const sig = [name, meta, color, btn].join('|');
    if (host.dataset.sig === sig) return; // nothing changed: don't touch the DOM
    host.dataset.sig = sig;
    host.innerHTML = '';
    const dot = document.createElement('span'); dot.className = 'kitbi-dot'; dot.style.background = color;
    const txt = document.createElement('div');
    const n = document.createElement('div'); n.className = 'kitbi-name'; n.textContent = name;
    const m = document.createElement('div'); m.className = 'kitbi-meta'; m.textContent = meta;
    txt.append(n, m);
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = btn;
    b.disabled = !!busy;
    b.title = 'Stop Basalt and free its VRAM and RAM (the next Optimal-B prompt starts it again)';
    b.addEventListener('click', () => ask('/kit/basalt-stop', 'Ejecting'));
    host.append(dot, txt);
    if (btn) host.append(b); // stopped: no button (the next Optimal-B prompt loads it)
  };

  // poll only while the Loaded Instances page is open
  setInterval(() => { if (heading()) readGate(); else render(); }, 2000);
})();
