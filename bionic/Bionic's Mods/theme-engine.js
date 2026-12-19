// theme-engine.js: paints a Claude Code backdrop theme behind Bionic's window and turns Bionic's panels into glass.
// Themes come from theme-scenes.js (window.__claudeThemes) and theme-pixel.js (window.__bionicExtraThemes).
// API: window.__bionicTheme = { list, current, apply, onChange, still, shaders }. Events out: bionic-theme-ready,
// bionic-theme-change; in: bionic-theme-scenes, bionic-theme-shaders. localStorage: bionicTheme (id),
// bionicThemeMotion ('on' | 'still'), bionicThemeFps (default 15, 'native' = display rate),
// bionicThemeFollowWindow ('off' keeps the user's palette), bionicThemeStyle ('aurora' default: opaque slabs tinted
// from the scene, no backdrop blur; 'glass': the glass tiers below, verbatim), bionicThemeSidebarBlur ('12' blurs the
// sidebar alone in Aurora, motion mode only; unset or '0' = no blur). After setting a key in this window, call
// __bionicTheme.apply(__bionicTheme.current()) to repaint.
(() => {
  'use strict';
  const prior = window.__bionicTheme;
  if (prior && prior.__engine) return;

  const KEY = 'bionicTheme';
  const MOTION_KEY = 'bionicThemeMotion';
  const HOST_ID = 'bionic-theme-backdrop';
  const GLASS_ID = 'bionic-theme-glass';
  const ON = 'bionic-theme-on';

  // Bionic's surfaces, found in its renderer (main_window.js) and checked live over CDP. Each tier is one rule in one
  // stylesheet; a theme swaps only the custom properties at its top. Tiers, from see-through to solid:
  // GLASS: the sidebar (<aside>, .bg-bio-background-2) and the tab strip / title bar at the top: tint + backdrop blur.
  // VEIL: the main pane (<main>, .bg-bio-background): tint only, never blurred, so the scene stays crisp and animated
  //   in the margins; its opacity is raised until text keeps AA over the unblurred scene. (A blur here would also make
  //   the pane a backdrop root and blind the chat band's own blur.)
  // INNER: fills inside a pane that repaint the pane's own color (the tab panel, the transcript region, the bar and
  //   fade behind the composer): cleared, so glass never stacks. :where() keeps them below FLOAT in specificity.
  // CARD: -2/-3 boxes inside a pane (cards, selected rows): a light extra tint, so they stay visible.
  // BAND: a ::before down the chat transcript region, as wide as the message column (730px live): tint + blur under
  //   the messages. CHAT: the composer: a second layer that brings the input to the readable opacity.
  // FLOAT: menus, popovers, dialogs and the Images overlay: nearly opaque glass over whatever lies under them.
  // DARKFLOAT: mod UI with hard-coded light-on-dark text (kit's panels, the skill and theme pickers): a dark tint
  //   always; KIT_INNER: the Agents panel's cards, stat boxes and badges, opaque #1c1c1c..#2a2a2a there: see-through.
  const PANE = '.panel-resize-pointer-events-target';
  const GLASS = [`aside${PANE}:not(${PANE} ${PANE})`, '.bionic-session-tabs .bionic-session-tab-strip'];
  const VEIL = [`main${PANE}:not(${PANE} ${PANE})`];
  const INNER = [
    `:where(${PANE}) :where(${PANE}, .bg-bio-background, [data-bionic-session-transcript-region])`,
  ];
  const INNER_FADES = [`:where(${PANE}) :where(.from-bio-background, .via-bio-background)`];
  const CARD = [`:where(${PANE}) :where(.bg-bio-background-2, .bg-bio-background-3)`];
  const BAND = '[data-bionic-session-transcript-region="true"]';
  const CHAT = ['.bg-bio-composer-background'];
  const KIT_INNER = ['#kit-agents-panel :is(.kit-card, .kit-stat, .kit-n, .kit-bar)'];
  const KIT_WELLS = ['#kit-agents-panel :is(.kit-thinkfull, .kit-report)'];
  const FLOAT = [
    '[data-radix-popper-content-wrapper] > *',
    '[role="menu"]',
    '[role="listbox"]',
    '[role="dialog"]',
    '[role="alertdialog"]',
    '#im-menu',
    '#im-ov',
    '[data-bionic-theme-glass]',
  ];
  const DARKFLOAT = ['#kit-agents-panel', '#kit-ask', '#sp-pop', '#tp-card', '#tp-toast'];

  const storage = {
    get(k) { try { return localStorage.getItem(k); } catch { return null; } },
    set(k, v) { try { v == null ? localStorage.removeItem(k) : localStorage.setItem(k, v); } catch { /* storage full or blocked */ } },
  };

  // Perf switch, read once: bionicPerfLegacy = '1' restores the old timing exactly (the label timer always runs; every
  // scene steps at 15 fps unless bionicThemeFps says otherwise). Default: the timer works only while the window is in
  // front, and each scene steps at its own seed rate (see SEED_FPS).
  const LEGACY = storage.get('bionicPerfLegacy') === '1';

  const shaders = (prior && prior.shaders && typeof prior.shaders === 'object') ? prior.shaders : {};
  const listeners = [];
  const reduceQuery = matchMedia('(prefers-reduced-motion: reduce)');

  let themes = [];           // merged rows, scene functions included
  let byId = new Map();
  let current = storage.get(KEY) || null;
  let painted = null;        // { id, still } of what the layer shows now
  let host = null, shadow = null, pauseStyle = null, canvas = null;
  let shader = null;         // { name, handle } while a shader runs
  let paused = false;

  // ---------- theme list ----------
  function rebuild() {
    const next = [];
    const seen = new Map();
    for (const src of [window.__claudeThemes, window.__bionicExtraThemes]) {
      if (!Array.isArray(src)) continue;
      for (const row of src) {
        if (!row || typeof row.id !== 'string' || typeof row.scene !== 'function' || seen.has(row.id)) continue;
        seen.set(row.id, row);
        next.push(row);
      }
    }
    themes = next;
    byId = seen;
  }

  function list() {
    return themes.map((t) => ({
      id: t.id, title: t.title, blurb: t.blurb, window: t.window, twin: t.twin,
      glass: t.glass, shader: t.shader, ground: t.ground,
    }));
  }

  // ---------- SVG helpers ----------
  // Gives the root <svg> the theme's color scheme, so light-dark() colors in the scene pick the theme's side.
  function withScheme(svg, scheme) {
    return svg.replace(/<svg\b/, `<svg style="color-scheme:${scheme}"`);
  }
  // The composed resting picture: the scene's own reduced-motion rules switched on, and any other animation paused.
  function restOf(svg) {
    const rest = svg.replace(/@media\s*\(\s*prefers-reduced-motion\s*:\s*reduce\s*\)/g, '@media all');
    const pause = '<style>*{animation-play-state:paused!important}</style>';
    const end = rest.lastIndexOf('</svg>');
    return end < 0 ? rest : rest.slice(0, end) + pause + rest.slice(end);
  }
  function sceneOf(t) {
    try { return String(t.scene()); } catch (e) { console.warn('[theme-engine] scene failed', t.id, e); return null; }
  }
  function still(id) {
    const t = byId.get(id);
    if (!t) return '';
    const svg = sceneOf(t);
    return svg ? withScheme(restOf(svg), t.window === 'light' ? 'light' : 'dark') : '';
  }

  // ---------- glass ----------
  function hexTriplet(hex) {
    const m = /^#?([0-9a-f]{3}|[0-9a-f]{6})$/i.exec(String(hex || '').trim());
    if (!m) return null;
    let h = m[1];
    if (h.length === 3) h = h.replace(/./g, '$&$&');
    const n = parseInt(h, 16);
    return `${(n >> 16) & 255} ${(n >> 8) & 255} ${n & 255}`;
  }
  const clamp01 = (x) => Math.min(1, Math.max(0, x));

  // Opacity floors and layers, tuned for WCAG AA text contrast over the busiest scenes (checked on screenshots).
  const SHELL_MIN = 0.3;   // the sidebar and tab strip are at least this opaque (the solver raises it for AA)
  const CHAT_LAYER = 0.6;  // the chat band and composer: 1 - (1 - veil) * (1 - 0.6) => at least 0.6, blurred
  const CARD_LAYER = 0.18;
  const FLOAT_OP = 0.9;

  const H = `html.${ON} body`;
  const sel = (list) => list.map((s) => `${H} ${s}`).join(',\n');
  // The rules never change; a theme only sets the custom properties above them.
  const RULES = `
html.${ON}, ${H}, ${H} #root { background: transparent !important; }
${sel(INNER)} { background: transparent !important; }
${sel(INNER_FADES)} { background-image: none !important; }
${sel(CARD)} { background-color: rgb(var(--bt-tint) / ${CARD_LAYER}) !important; }
${sel(VEIL)} { background: rgb(var(--bt-tint) / var(--bt-veil)) !important; }
${sel(GLASS)} {
  background: rgb(var(--bt-tint) / var(--bt-op)) !important;
  backdrop-filter: var(--bt-filter) !important;
}
${H} ${BAND} { isolation: isolate; }
${H} ${BAND}::before {
  content: ''; position: absolute; z-index: -1; top: 0; bottom: 0; left: 50%; width: min(100%, 760px);
  transform: translateX(-50%); pointer-events: none;
  background: rgb(var(--bt-tint) / ${CHAT_LAYER});
  backdrop-filter: var(--bt-filter);
}
${sel(CHAT)} {
  background-color: rgb(var(--bt-tint) / ${CHAT_LAYER}) !important;
}
${sel(KIT_INNER)} { background: rgb(255 255 255 / 0.06) !important; border-color: rgb(255 255 255 / 0.08) !important; }
${sel(KIT_WELLS)} { background: rgb(0 0 0 / 0.28) !important; }
${sel(FLOAT)} {
  background-color: rgb(var(--bt-tint) / ${FLOAT_OP}) !important;
  backdrop-filter: var(--bt-float-filter) !important;
}
${sel(DARKFLOAT)} {
  background-color: rgb(var(--bt-dark-tint) / ${FLOAT_OP}) !important;
  backdrop-filter: var(--bt-float-filter) !important;
}
`;

  // ---------- contrast ----------
  // Opacities are raised until the palette's text keeps WCAG AA (4.5:1) over the brightest (dark palette) or darkest
  // (light palette) part of the scene seen through a surface. The scene's resting picture is rasterized once per
  // theme at 480px wide ("sharp", for the unblurred veil) and scaled down to 160px ("blurred", ~16px blocks, about
  // what the glass blur does, for the sidebar and tab strip). Palette text is near-white (Bionic: 255 / 0.94) on
  // dark palettes and near-black on light ones.
  const LIN = new Float32Array(256);
  for (let i = 0; i < 256; i++) { const c = i / 255; LIN[i] = c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4; }
  const lumOf = (r, g, b) => 0.2126 * LIN[r] + 0.7152 * LIN[g] + 0.0722 * LIN[b];
  const DARK_BG_MAX = 0.145;   // text of luminance 0.87 keeps 4.5:1 (with a little margin) up to this
  const LIGHT_BG_MIN = 0.21;   // text of luminance 0.005 keeps 4.5:1 (with a little margin) from this
  const WORST = 160;           // the pixels that bind: the brightest or the darkest 160 of each sample
  const VEIL_MIN = 0.12;       // the main pane's least tint: the scene shows almost as painted
  const samples = new Map();   // theme id -> { sharp: {bright, dim}, blurred: {bright, dim} } | null

  function worstOf(d, n) {
    const order = new Uint32Array(n), lum = new Float32Array(n);
    for (let i = 0; i < n; i++) { order[i] = i; lum[i] = lumOf(d[i * 4], d[i * 4 + 1], d[i * 4 + 2]); }
    order.sort((a, b) => lum[a] - lum[b]);
    const k = Math.min(WORST, n);
    const pick = (from) => { const out = new Uint8Array(k * 3);
      for (let j = 0; j < k; j++) { const p = order[from(j)] * 4; out[j * 3] = d[p]; out[j * 3 + 1] = d[p + 1]; out[j * 3 + 2] = d[p + 2]; }
      return out; };
    return { bright: pick((j) => n - 1 - j), dim: pick((j) => j) };
  }

  function sampleScene(t) {
    if (samples.has(t.id)) return Promise.resolve(samples.get(t.id));
    const svg = still(t.id);
    if (!svg) return Promise.resolve(null);
    const url = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
    const img = new Image();
    img.src = url;
    return img.decode().then(() => {
      const aspect = innerHeight / Math.max(1, innerWidth);
      const draw = (src, w) => {
        const h = Math.max(1, Math.round(w * aspect));
        const c = document.createElement('canvas');
        c.width = w; c.height = h;
        const g = c.getContext('2d', { willReadFrequently: true });
        g.imageSmoothingQuality = 'high';
        g.drawImage(src, 0, 0, w, h);
        return { c, d: g.getImageData(0, 0, w, h).data, n: w * h };
      };
      const sharp = draw(img, 480);
      const blurred = draw(sharp.c, 160);
      const s = { sharp: worstOf(sharp.d, sharp.n), blurred: worstOf(blurred.d, blurred.n) };
      samples.set(t.id, s);
      return s;
    }).catch((e) => { console.warn('[theme-engine] contrast sample failed', t.id, e); samples.set(t.id, null); return null; })
      .finally(() => URL.revokeObjectURL(url));
  }

  // The least opacity (from `base`, in steps of 0.02) at which every binding pixel, under `tint`, passes AA.
  function needOp(px, tint, darkPalette, base) {
    const [tr, tg, tb] = tint.split(' ').map(Number);
    for (let op = base; op < 0.97; op += 0.02) {
      let ok = true;
      for (let i = 0; i < px.length && ok; i += 3) {
        const l = lumOf(Math.round(op * tr + (1 - op) * px[i]), Math.round(op * tg + (1 - op) * px[i + 1]), Math.round(op * tb + (1 - op) * px[i + 2]));
        ok = darkPalette ? l <= DARK_BG_MAX : l >= LIGHT_BG_MIN;
      }
      if (ok) return +op.toFixed(2);
    }
    return 0.96;
  }

  // ---------- palette ----------
  // The window follows the theme's kind only where the user's palette is of the other kind, as in Claude: a light
  // theme gets Bionic's own Light theme, a dark one its Dark theme, so text and tint are made for each other. It writes
  // the body attributes and class that Bionic's own theme switch writes (data-bionic-theme, data-bionic-palette-base,
  // .dark) and puts them back on clear, unless Bionic changed them meanwhile. 'bionicThemeFollowWindow' = 'off' keeps
  // the user's palette (the tint then falls back to the palette's own background where the kinds differ).
  const FOLLOW_KEY = 'bionicThemeFollowWindow';
  let paletteSaved = null;     // { attrs, dark, set } while the engine has switched the palette

  // Bionic's own ids for its fixed Light and Dark themes (renderer: lmlight -> light, lmdark -> dark palette).
  const PALETTE_THEME = { light: 'lmlight', dark: 'lmdark' };
  const ATTRS = ['data-bionic-theme', 'data-bionic-palette-base'];

  function followPalette(t) {
    const b = document.body;
    if (!b) return;
    const want = t && storage.get(FOLLOW_KEY) !== 'off' ? (t.window === 'light' ? 'light' : 'dark') : null;
    if (paletteSaved && paletteSaved.set === want) return;
    if (paletteSaved) {
      const ours = b.getAttribute('data-bionic-theme') === PALETTE_THEME[paletteSaved.set] &&
        b.getAttribute('data-bionic-palette-base') === paletteSaved.set && b.classList.contains('dark') === (paletteSaved.set === 'dark');
      if (ours) {
        ATTRS.forEach((k, i) => paletteSaved.attrs[i] == null ? b.removeAttribute(k) : b.setAttribute(k, paletteSaved.attrs[i]));
        b.classList.toggle('dark', paletteSaved.dark);
      }
      paletteSaved = null;
    }
    if (!want) return;
    const isDark = b.classList.contains('dark');
    if ((want === 'dark') === isDark) return;
    paletteSaved = { attrs: ATTRS.map((k) => b.getAttribute(k)), dark: isDark, set: want };
    b.setAttribute('data-bionic-theme', PALETTE_THEME[want]);
    b.setAttribute('data-bionic-palette-base', want);
    b.classList.toggle('dark', want === 'dark');
  }

  // ---------- glass css ----------
  // The two tints a theme can show: its own where the palette's text reads on it (a dark tint under a dark palette,
  // a light one under a light palette); otherwise the palette's own background.
  function tintsOf(t) {
    const tint = hexTriplet((t.glass || {}).tint);
    const darkTheme = t.window !== 'light';
    const bodyDark = document.body.classList.contains('dark');
    const own = getComputedStyle(document.body).getPropertyValue('--bio-background').trim();
    const paletteDark = bodyDark && /^\d+ \d+ \d+$/.test(own) ? own : '24 24 24';
    const paletteLight = !bodyDark && /^\d+ \d+ \d+$/.test(own) ? own : '255 255 255';
    return {
      dark: darkTheme && tint ? tint : paletteDark,
      light: !darkTheme && tint ? tint : paletteLight,
    };
  }

  function glassCss(t, ops) {
    const g = t.glass || {};
    const blur = Math.max(0, Number.isFinite(+g.blur) ? +g.blur : 0);
    const tints = tintsOf(t);
    const floatBlur = Math.min(20, Math.max(12, blur));
    return `
${H} {
  --bt-filter: ${blur > 0 ? `blur(${blur}px)` : 'none'};
  --bt-float-filter: blur(${floatBlur}px);
  --bt-dark-tint: ${tints.dark};
}
html.${ON} body.dark { --bt-tint: ${tints.dark}; --bt-op: ${ops.dark.op}; --bt-veil: ${ops.dark.veil}; }
html.${ON} body:not(.dark) { --bt-tint: ${tints.light}; --bt-op: ${ops.light.op}; --bt-veil: ${ops.light.veil}; }
${RULES}`;
  }

  function writeGlass(t, ops) {
    let el = document.getElementById(GLASS_ID);
    if (!el) {
      el = document.createElement('style');
      el.id = GLASS_ID;
      (document.head || document.documentElement).appendChild(el);
    }
    const css = glassCss(t, ops);
    if (el.textContent !== css) el.textContent = css;
    document.documentElement.classList.add(ON);
  }

  let lastOps = null;          // what the glass uses now, for inspection: __bionicTheme.__glass()

  function setGlass(t) {
    styleSig = sigOf();
    if (!t) {
      const el = document.getElementById(GLASS_ID);
      if (el) el.remove();
      document.documentElement.classList.remove(ON);
      lastOps = null;
      lastAurora = null;
      return;
    }
    if (auroraOn()) { lastOps = null; setAurora(t); return; }
    lastAurora = null;
    const g = t.glass || {};
    const base = Math.max(SHELL_MIN, clamp01(Number.isFinite(+g.opacity) ? +g.opacity : 0.5));
    // Until the scene is measured (a few ms; at once when cached): safe opacities.
    const known = samples.get(t.id);
    const solve = (s) => {
      const tints = tintsOf(t);
      return {
        dark: { op: needOp(s.blurred.bright, tints.dark, true, base), veil: needOp(s.sharp.bright, tints.dark, true, VEIL_MIN) },
        light: { op: needOp(s.blurred.dim, tints.light, false, base), veil: needOp(s.sharp.dim, tints.light, false, VEIL_MIN) },
      };
    };
    lastOps = known ? solve(known) : { dark: { op: Math.max(base, 0.8), veil: 0.8 }, light: { op: Math.max(base, 0.8), veil: 0.8 } };
    writeGlass(t, lastOps);
    if (known) return;
    sampleScene(t).then((s) => {
      if (!s || !painted || painted.id !== t.id || auroraOn()) return;
      lastOps = solve(s);
      writeGlass(t, lastOps);
    });
  }

  // ---------- aurora (the default style) ----------
  // Every panel is an opaque slab tinted from the scene; no backdrop-filter anywhere by default, so the scene stays
  // sharp in the gutters and the only GPU work is the scene's own paint. Tiers, all unblurred:
  //   sidebar (GLASS[0]) at OPS.side; tab strip (GLASS[1]), the chat sheet (a 760px column under the transcript,
  //   the BAND ::before) and the main pane on pages without a transcript at OPS.slab; the composer, menus, popovers,
  //   dialogs at OPS.menu; kit's Agents panel and kit/mod popups (light text hard-coded) on the dark tint of hue A.
  // bionicThemeSidebarBlur = '12' gives the sidebar alone a 12px blur (motion mode only), its opacity solved so it is
  // never lighter (dark) / darker (light) than the unblurred slab over a pure white / black pixel.
  // Palette: the theme's still, rasterized once per theme at 80x50; its two dominant OKLab hues. Hue A tints slabs and
  // inks; hue B gives the one accent (composer ring, active-tab underline, panel edges, Send) when it is a real second
  // color of the scene (bin weight >= 15% of A's, mean chroma >= 0.05), else hue A lightened. The accent is stepped
  // until its label keeps 4.5:1; inks are stepped until they keep 4.6:1 on every slab with a pure white (dark palette)
  // or black (light palette) scene pixel bleeding through, plain or under a card fill or a selected-row tint.
  const STYLE_KEY = 'bionicThemeStyle';
  const BLUR_KEY = 'bionicThemeSidebarBlur';
  const OPS = { dark: { side: 0.94, slab: 0.97, menu: 0.98 }, light: { side: 0.96, slab: 0.98, menu: 0.99 } };
  const INK_MIN = 4.6, LABEL_MIN = 4.5;
  const TAB_ON = '.bionic-session-tabs .bionic-session-tab-strip [role="tab"][aria-selected="true"]';
  const FLOAT_SLAB = FLOAT.filter((s) => s !== '#im-ov');
  const KIT_POPS = DARKFLOAT.filter((s) => s !== '#kit-agents-panel');
  let lastAurora = null;       // { dark, light, blur } palettes in use, for inspection (__aurora) and the Images page
  let styleSig = '';           // the style keys the written CSS was made for

  function auroraOn() { return storage.get(STYLE_KEY) !== 'glass'; }
  function sidebarBlur() {
    const n = parseInt(storage.get(BLUR_KEY), 10);
    return Number.isFinite(n) && n > 0 && !stillMode() ? Math.min(12, n) : 0;
  }
  function sigOf() { return `${storage.get(STYLE_KEY)}|${storage.get(BLUR_KEY)}|${stillMode()}`; }

  // OKLCH -> sRGB bytes, clipped to the gamut.
  const toByte = (x) => { x = x <= 0 ? 0 : x >= 1 ? 1 : x; return Math.round(255 * (x <= 0.0031308 ? 12.92 * x : 1.055 * x ** (1 / 2.4) - 0.055)); };
  function oklch(L, C, h) {
    const a = C * Math.cos(h * Math.PI / 180), b = C * Math.sin(h * Math.PI / 180);
    const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3;
    const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3;
    const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3;
    return [toByte(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
      toByte(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
      toByte(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s)];
  }
  const lumC = (c) => lumOf(c[0], c[1], c[2]);
  const ratio = (a, b) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
  const over = (top, a, bot) => [Math.round(a * top[0] + (1 - a) * bot[0]), Math.round(a * top[1] + (1 - a) * bot[1]), Math.round(a * top[2] + (1 - a) * bot[2])];
  const trip = (c) => `${c[0]} ${c[1]} ${c[2]}`;

  // Steps a color's OKLCH lightness (dir +1 lighter, -1 darker) until it keeps `min` against every luminance in bgs.
  function stepInk(L, C, h, bgs, min, dir) {
    for (let i = 0; i < 80; i++) {
      const c = oklch(L, C, h), l = lumC(c);
      let ok = true;
      for (let j = 0; j < bgs.length && ok; j++) ok = ratio(l, bgs[j]) >= min;
      if (ok || L <= 0 || L >= 1) return c;
      L = Math.min(1, Math.max(0, L + dir * 0.01));
    }
    return oklch(L, C, h);
  }

  // The two dominant hues of an RGBA buffer: 24 OKLab hue bins weighted by chroma (greys and near-blacks skipped).
  const HB = 24;
  const binW = new Float64Array(HB), binX = new Float64Array(HB), binY = new Float64Array(HB), binN = new Uint32Array(HB);
  function huesOf(d, n) {
    binW.fill(0); binX.fill(0); binY.fill(0); binN.fill(0);
    for (let i = 0; i < n; i++) {
      const r = LIN[d[i * 4]], g = LIN[d[i * 4 + 1]], b = LIN[d[i * 4 + 2]];
      const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
      const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
      const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
      const L = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
      const A = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
      const B = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
      const C = Math.hypot(A, B);
      if (C < 0.03 || L < 0.1) continue;
      const k = Math.floor((Math.atan2(B, A) * 180 / Math.PI + 360) % 360 / (360 / HB)) % HB;
      binW[k] += C; binX[k] += A; binY[k] += B; binN[k]++;
    }
    let a = 0;
    for (let k = 1; k < HB; k++) if (binW[k] > binW[a]) a = k;
    if (!binW[a]) return null;
    let b = -1;                // the heaviest bin at least 45 degrees from A
    for (let k = 0; k < HB; k++) {
      const dk = Math.abs(k - a);
      if (Math.min(dk, HB - dk) >= 3 && binW[k] > 0 && (b < 0 || binW[k] > binW[b])) b = k;
    }
    const hueAt = (k) => {
      let x = 0, y = 0;
      for (let j = k - 1; j <= k + 1; j++) { const q = (j + HB) % HB; x += binX[q]; y += binY[q]; }
      return (Math.atan2(y, x) * 180 / Math.PI + 360) % 360;
    };
    return {
      hA: hueAt(a), cA: binW[a] / binN[a],
      hB: b < 0 ? hueAt(a) : hueAt(b),
      okB: b >= 0 && binW[b] >= 0.15 * binW[a] && binW[b] / binN[b] >= 0.05,
    };
  }

  // Once per theme: the still at 80x50 -> { hA, cA, hB, okB, bright, dim } (bright/dim: the binding pixels, for the
  // optional sidebar blur). One canvas, reused.
  const samples80 = new Map();
  let sampler = null;
  function samplePalette(t) {
    if (samples80.has(t.id)) return Promise.resolve(samples80.get(t.id));
    const svg = still(t.id);
    if (!svg) return Promise.resolve(null);
    const url = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
    const img = new Image();
    img.src = url;
    return img.decode().then(() => {
      if (!sampler) {
        const c = document.createElement('canvas');
        c.width = 80; c.height = 50;
        sampler = c.getContext('2d', { willReadFrequently: true });
      }
      sampler.clearRect(0, 0, 80, 50);
      sampler.drawImage(img, 0, 0, 80, 50);
      const d = sampler.getImageData(0, 0, 80, 50).data;
      const h = huesOf(d, 4000), w = worstOf(d, 4000);
      const s = { hA: h ? h.hA : null, cA: h ? h.cA : 0, hB: h ? h.hB : null, okB: !!(h && h.okB), bright: w.bright, dim: w.dim };
      samples80.set(t.id, s);
      return s;
    }).catch((e) => { console.warn('[theme-engine] palette sample failed', t.id, e); samples80.set(t.id, null); return null; })
      .finally(() => URL.revokeObjectURL(url));
  }

  // One side (dark or light) of the palette for a sample (null: neutral, until the sample lands).
  function auroraPalette(s, dark, blur) {
    const known = !!(s && s.hA != null);
    const hA = known ? s.hA : (dark ? 262 : 140);
    const tc = known ? Math.min(1, s.cA / 0.08) : 0.4;       // a greyer scene gets greyer slabs
    const ops = dark ? OPS.dark : OPS.light;
    const g1 = dark ? oklch(0.185, 0.03 * tc, hA) : oklch(0.958, 0.011 * tc, hA);
    const g2 = dark ? oklch(0.2, 0.028 * tc, hA) : oklch(0.99, 0.005 * tc, hA);
    const g3 = dark ? oklch(0.235, 0.03 * tc, hA) : [255, 255, 255];
    const gd = oklch(0.2, 0.028 * tc, hA);
    const useB = known && s.okB;
    const hAcc = useB ? s.hB : hA;
    const accInk = dark ? oklch(0.2, 0.04, hA) : [255, 255, 255];
    const acc = dark
      ? stepInk(useB ? 0.8 : 0.84, useB ? 0.12 : 0.1, hAcc, [lumC(accInk)], LABEL_MIN, 1)
      : stepInk(useB ? 0.55 : 0.5, 0.13, hAcc, [1], LABEL_MIN, -1);
    // The worst backgrounds text sits on: each slab over a pure bleed pixel, plain, under a card fill, under a selection.
    const bleed = dark ? [255, 255, 255] : [0, 0, 0];
    const fill = dark ? [255, 255, 255] : oklch(0.3, 0.03, hA);
    const bgs = [];
    for (const [tint, op] of [[g1, ops.side], [g2, ops.slab], [g3, ops.menu]]) {
      const b0 = over(tint, op, bleed);
      bgs.push(lumC(b0), lumC(over(fill, dark ? 0.06 : 0.05, b0)), lumC(over(acc, dark ? 0.16 : 0.12, b0)));
    }
    const dir = dark ? 1 : -1;
    const ink = stepInk(dark ? 0.965 : 0.23, dark ? 0.006 : 0.02, hA, bgs, INK_MIN, dir);
    const ink2 = stepInk(dark ? 0.865 : 0.37, dark ? 0.014 : 0.022, hA, bgs, INK_MIN, dir);
    const ink3 = stepInk(dark ? 0.77 : 0.45, dark ? 0.02 : 0.024, hA, bgs, INK_MIN, dir);
    const accText = stepInk(dark ? 0.84 : 0.45, dark ? 0.09 : 0.11, hAcc, bgs, INK_MIN, dir);
    const seamA = oklch(dark ? (useB ? 0.78 : 0.66) : (useB ? 0.58 : 0.7), 0.1, hA);
    // The blurred sidebar: least opacity (from 0.6) at which no binding pixel makes it lighter (dark) / darker (light)
    // than the plain slab over a pure bleed pixel, so the inks above hold.
    let side = ops.side;
    if (blur && s) {
      const limit = lumC(over(g1, ops.side, bleed)), px = dark ? s.bright : s.dim;
      for (let op = 0.6; op < ops.side; op += 0.02) {
        let ok = true;
        for (let i = 0; i < px.length && ok; i += 3) {
          const l = lumOf(Math.round(op * g1[0] + (1 - op) * px[i]), Math.round(op * g1[1] + (1 - op) * px[i + 1]), Math.round(op * g1[2] + (1 - op) * px[i + 2]));
          ok = dark ? l <= limit : l >= limit;
        }
        if (ok) { side = +op.toFixed(2); break; }
      }
    }
    let worstBg = bgs[0];
    for (let j = 1; j < bgs.length; j++) worstBg = dark ? Math.max(worstBg, bgs[j]) : Math.min(worstBg, bgs[j]);
    return {
      dark, hA: +hA.toFixed(1), hB: known ? +s.hB.toFixed(1) : null, accentHue: +hAcc.toFixed(1), accentFromB: useB,
      g1, g2, g3, gd, ink, ink2, ink3, acc, accInk, accText, seamA,
      ops: { side, slab: ops.slab, menu: ops.menu },
      audit: { ink3: +ratio(lumC(ink3), worstBg).toFixed(2), accText: +ratio(lumC(accText), worstBg).toFixed(2), label: +ratio(lumC(acc), lumC(accInk)).toFixed(2) },
    };
  }

  function auroraVars(p) {
    return `
  --bt-g1: ${trip(p.g1)}; --bt-g2: ${trip(p.g2)}; --bt-g3: ${trip(p.g3)}; --bt-gd: ${trip(p.gd)};
  --bt-acc: ${trip(p.acc)}; --bt-seam-a: ${trip(p.seamA)};
  --bt-op-side: ${p.ops.side}; --bt-op-slab: ${p.ops.slab}; --bt-op-menu: ${p.ops.menu};
  --bt-line: ${p.dark ? '255 255 255 / 0.1' : '0 0 0 / 0.1'};
  --bt-fill: ${p.dark ? '255 255 255 / 0.06' : '255 255 255 / 0.6'};
  --bt-shadow: ${p.dark ? '0 12px 40px rgb(0 0 0 / 0.5)' : '0 12px 32px -8px rgb(0 0 0 / 0.2)'};
  --bio-foreground: ${trip(p.ink)} !important; --bio-foreground-2: ${trip(p.ink2)} !important;
  --bio-foreground-3: ${trip(p.ink3)} !important; --bio-foreground-4: ${trip(p.ink3)} !important;
  --bio-primary: ${trip(p.acc)} !important; --bio-primary-foreground: ${trip(p.accInk)} !important;
  --bio-primary-contrast: ${trip(p.accText)} !important; --bio-ring: ${trip(p.acc)} !important;`;
  }

  // The rules never change; a theme only sets the custom properties above them.
  const AURORA_RULES = `
html.${ON}, ${H}, ${H} #root { background: transparent !important; }
${sel(INNER)} { background: transparent !important; }
${sel(INNER_FADES)} { background-image: none !important; }
${sel(CARD)} { background-color: rgb(var(--bt-fill)) !important; }
${sel(VEIL)} { background: rgb(var(--bt-g2) / var(--bt-op-slab)) !important; backdrop-filter: none !important; }
${sel(VEIL.map((s) => `${s}:has(${BAND})`))} { background: transparent !important; }
${H} ${GLASS[0]} { background: rgb(var(--bt-g1) / var(--bt-op-side)) !important; backdrop-filter: var(--bt-side-filter) !important; }
${H} ${GLASS[1]} { background: rgb(var(--bt-g1) / var(--bt-op-slab)) !important; backdrop-filter: none !important; }
${H} ${TAB_ON}::after {
  content: ''; position: absolute; left: 12px; right: 12px; bottom: 3px; height: 2px; border-radius: 2px;
  background: rgb(var(--bt-acc)); pointer-events: none;
}
${H} ${BAND} { isolation: isolate; }
${H} ${BAND}::before {
  content: ''; position: absolute; z-index: -1; top: 0; bottom: 0; left: 50%; width: min(100%, 760px);
  transform: translateX(-50%); pointer-events: none;
  background: rgb(var(--bt-g2) / var(--bt-op-slab));
  box-shadow: inset 1px 0 rgb(var(--bt-line)), inset -1px 0 rgb(var(--bt-line));
}
${sel(CHAT)} {
  background-color: rgb(var(--bt-g3) / var(--bt-op-menu)) !important; backdrop-filter: none !important;
  box-shadow: inset 0 0 0 1px rgb(var(--bt-acc) / 0.55), 0 10px 28px -18px rgb(0 0 0 / 0.6) !important;
}
${sel(KIT_INNER)} { background: rgb(255 255 255 / 0.06) !important; border-color: rgb(255 255 255 / 0.08) !important; }
${sel(KIT_WELLS)} { background: rgb(0 0 0 / 0.28) !important; }
${sel(FLOAT_SLAB)} {
  background-color: rgb(var(--bt-g3) / var(--bt-op-menu)) !important; backdrop-filter: none !important;
  box-shadow: inset 0 1px 0 rgb(var(--bt-acc) / 0.35), var(--bt-shadow) !important;
}
${H} #kit-agents-panel {
  background-color: rgb(var(--bt-gd) / 0.97) !important; backdrop-filter: none !important;
  box-shadow: inset 0 1px 0 rgb(var(--bt-acc) / 0.45), -8px 0 24px rgb(0 0 0 / 0.35) !important;
}
${sel(KIT_POPS)} { background-color: rgb(var(--bt-gd) / 0.98) !important; backdrop-filter: none !important; }
${H} div#im-ov, ${H} div#im-ov.im-glass {
  background: linear-gradient(90deg, transparent calc(50% - 456px), rgb(var(--bt-g2)) calc(50% - 456px),
    rgb(var(--bt-g2)) calc(50% + 456px), transparent calc(50% + 456px)) !important;
  backdrop-filter: none !important;
}
${H} #im-sec .im-sep {
  background: linear-gradient(90deg, transparent, rgb(var(--bt-seam-a)) 30%, rgb(var(--bt-acc)) 70%, transparent) !important;
}
#bt-label { display: inline-flex; flex: 0 1 auto; align-items: center; gap: 2px; min-width: 0; max-width: 150px; height: 28px;
  margin-left: auto; padding: 0 0 0 8px; font-size: 12px; line-height: 16px; color: rgb(var(--bio-foreground-3)); }
#bt-label .bt-t { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
#bt-label button { flex: none; display: grid; place-items: center; width: 24px; height: 24px; padding: 0; border: 0;
  border-radius: 6px; background: none; color: inherit; cursor: pointer; }
#bt-label button:hover { background: rgb(var(--bt-fill)); color: rgb(var(--bio-foreground)); }
#bt-label button:disabled { opacity: 0.5; cursor: default; }
#bt-label svg { width: 14px; height: 14px; }
`;

  function auroraCss(pals, blur) {
    return `
${H} { --bt-side-filter: ${blur ? `blur(${blur}px)` : 'none'}; }
html.${ON} body.dark {${auroraVars(pals.dark)}
}
html.${ON} body:not(.dark) {${auroraVars(pals.light)}
}
${AURORA_RULES}`;
  }

  function writeAurora(t, s) {
    const blur = sidebarBlur();
    lastAurora = { id: t.id, blur, dark: auroraPalette(s, true, blur), light: auroraPalette(s, false, blur) };
    let el = document.getElementById(GLASS_ID);
    if (!el) {
      el = document.createElement('style');
      el.id = GLASS_ID;
      (document.head || document.documentElement).appendChild(el);
    }
    const css = auroraCss(lastAurora, blur);
    if (el.textContent !== css) el.textContent = css;
    document.documentElement.classList.add(ON);
  }

  function setAurora(t) {
    const known = samples80.get(t.id);
    writeAurora(t, known || null);
    if (known !== undefined) return;
    samplePalette(t).then((s) => {
      if (!painted || painted.id !== t.id || !auroraOn()) return;
      writeAurora(t, s);
      announce();              // the Images page takes the solved palette
    });
  }

  // The palette in effect, as triplets, for the Images page (it draws its own slabs inside its iframe).
  function auroraTokens() {
    if (!lastAurora || !document.body) return null;
    const p = document.body.classList.contains('dark') ? lastAurora.dark : lastAurora.light;
    return {
      scheme: p.dark ? 'dark' : 'light', g2: trip(p.g2), g3: trip(p.g3), ink: trip(p.ink), ink2: trip(p.ink2),
      ink3: trip(p.ink3), acc: trip(p.acc), accInk: trip(p.accInk), accText: trip(p.accText),
    };
  }

  // ---------- scene label: the theme's name and a pause button, next to Settings (Aurora only) ----------
  // The button flips bionicThemeMotion (the same switch as /theme motion). Disabled while the OS asks for reduced
  // motion (the scene is still then anyway). Re-attached every 2 s while a theme is on (Bionic redraws its sidebar).
  const PAUSE_ICON = '<path d="M9 6v12M15 6v12"/>';
  const PLAY_ICON = '<path d="M8 5.5v13l10.5-6.5z"/>';
  let label = null, labelTimer = 0;
  function settingsButton() {
    const p = document.querySelector('[data-bionic-shell-panel="left"]');
    if (!p) return null;
    let hit = null;
    for (const b of p.querySelectorAll('button, a')) {
      const name = (b.getAttribute('aria-label') || b.textContent || '').trim();
      if (name === 'Settings' || name === 'Open settings') hit = b;
    }
    return hit;
  }
  function attachLabel() {
    if (!label || label.isConnected) return;
    const b = settingsButton();
    if (b) b.after(label);
  }
  function toggleMotion() {
    storage.set(MOTION_KEY, stillMode() ? 'on' : 'still');
    painted = null;
    paint();
  }
  function syncLabel() {
    const t = painted && auroraOn() ? byId.get(painted.id) : null;
    if (!t) {
      if (label) label.remove();
      if (labelTimer) { clearInterval(labelTimer); labelTimer = 0; }
      return;
    }
    if (!label) {
      label = document.createElement('span');
      label.id = 'bt-label';
      label.innerHTML = '<span class="bt-t"></span><button type="button"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor"' +
        ' stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"></svg></button>';
      label.querySelector('button').addEventListener('click', toggleMotion);
    }
    const name = t.title || t.id, reduced = reduceQuery.matches, isStill = stillMode();
    const b = label.querySelector('button');
    label.querySelector('.bt-t').textContent = name;
    label.title = `Theme: ${name}, ${reduced ? 'still (reduced motion is on)' : isStill ? 'still' : 'moving'}`;
    b.disabled = reduced;
    b.setAttribute('aria-label', isStill ? 'Let the scene move' : 'Hold the scene still');
    b.title = b.getAttribute('aria-label');
    label.querySelector('svg').innerHTML = isStill ? PLAY_ICON : PAUSE_ICON;
    attachLabel();
    // while the window is away (not in front, or hidden) there is no one to see the label: skip, and re-attach on return
    if (!labelTimer) labelTimer = setInterval(LEGACY ? attachLabel : () => { if (shouldRun()) attachLabel(); }, 2000);
  }

  // ---------- backdrop layer ----------
  function ensureHost() {
    if (host && host.isConnected) return;
    host = document.createElement('div');
    host.id = HOST_ID;
    host.setAttribute('aria-hidden', 'true');
    host.style.cssText = 'position:fixed;inset:0;z-index:-1;pointer-events:none;contain:strict;overflow:hidden;';
    // Appended to <html>, outside React's #root, so Bionic's redraws never remove it.
    document.documentElement.appendChild(host);
    shadow = host.attachShadow({ mode: 'open' });
  }

  function stillMode() {
    return storage.get(MOTION_KEY) === 'still' || reduceQuery.matches;
  }

  let blobUrl = null;
  function clearLayer() {
    stopShader();
    stopTicker();
    clock = 0;
    if (blobUrl) { URL.revokeObjectURL(blobUrl); blobUrl = null; }
    if (shadow) shadow.replaceChildren();
    pauseStyle = null;
    canvas = null;
  }

  function paint() {
    const t = current ? byId.get(current) : null;
    if (!t) {
      // Unknown id: either cleared, or the scenes have not loaded yet. Clear the paint; keep the saved choice.
      if (painted) { clearLayer(); if (host) host.remove(); host = null; shadow = null; painted = null; }
      setGlass(null);
      followPalette(null);
      syncLabel();
      return;
    }
    const isStill = stillMode();
    if (painted && painted.id === t.id && painted.still === isStill && host && host.isConnected) {
      if (styleSig !== sigOf()) setGlass(t);   // bionicThemeStyle or the sidebar blur changed
      syncRunning();
      syncLabel();
      return;
    }
    const svg = sceneOf(t);
    if (!svg) { setGlass(null); syncLabel(); return; }
    ensureHost();
    clearLayer();
    const scheme = t.window === 'light' ? 'light' : 'dark';
    host.style.colorScheme = scheme;
    const base = document.createElement('style');
    base.textContent =
      ':host{all:initial}' +
      '.s,.s>svg,img,canvas{position:absolute;inset:0;width:100%;height:100%;display:block;border:0}' +
      'img{object-fit:cover}';
    shadow.appendChild(base);
    if (isStill) {
      // Rasterized once as an image: no style, layout or paint work after the first frame.
      blobUrl = URL.createObjectURL(new Blob([withScheme(restOf(svg), scheme)], { type: 'image/svg+xml' }));
      const img = document.createElement('img');
      img.decoding = 'async';
      img.alt = '';
      img.src = blobUrl;
      shadow.appendChild(img);
    } else {
      // Inline in a shadow root: the scene's own <style> (with rules like *{...}) stays scoped to it.
      const box = document.createElement('div');
      box.className = 's';
      box.innerHTML = withScheme(svg, scheme);
      shadow.appendChild(box);
      pauseStyle = document.createElement('style');
      shadow.appendChild(pauseStyle);
    }
    painted = { id: t.id, still: isStill };
    followPalette(t);
    setGlass(t);
    syncRunning();
    syncLabel();
  }

  // ---------- running / paused ----------
  function shouldRun() {
    return document.visibilityState === 'visible' && document.hasFocus();
  }

  function stopShader() {
    if (!shader) return;
    try { shader.handle && shader.handle.stop && shader.handle.stop(); } catch (e) { console.warn('[theme-engine] shader stop failed', e); }
    shader = null;
  }

  function startShader(t) {
    const name = t.shader;
    const mod = name && shaders[name];
    if (!mod || typeof mod.mount !== 'function' || shader) return;
    if (!canvas) {
      canvas = document.createElement('canvas');
      shadow.appendChild(canvas);
    }
    try {
      const handle = mod.mount(canvas, { dark: t.window !== 'light', reducedMotion: reduceQuery.matches });
      shader = { name, handle };
    } catch (e) {
      console.warn('[theme-engine] shader mount failed', name, e);
      shader = null;
    }
  }

  // ---------- frame governor ----------
  // A scene's CSS animations run on the main thread and repaint the whole window-sized SVG (and every glass blur over
  // it) each display frame: measured 145-160% of a core and a saturated GPU 3D engine at 60 fps. The scenes drift
  // slowly, so the engine holds them paused and steps them itself, `bionicThemeFps` times a second (default 15).
  // 'native' (or 60+) lets Chromium play them at the display rate.
  const FPS_KEY = 'bionicThemeFps';
  const DEFAULT_FPS = 15;
  let ticker = 0, tickerRate = 0, anims = [], clock = 0, lastTick = 0;

  // Per-scene seed rate, used only while bionicThemeFps is unset (any value the user set wins, 'native' included).
  // A DELIBERATE SMALL QUALITY TRADE: a slow scene is stepped less often, so each step moves it a little further.
  // seed = ceil(fastest on-screen speed in px/s at a 1920x1080 window / 1.5), clamped to 3..15: one step moves
  // at most about 1.5 px, and 3 fps instead of 15 means 5x fewer window-sized repaints. Speeds were measured offline
  // (headless browser, every animation of every scene, the corners of each animated element's box: transform
  // translate, rotate, skew and scale, and stroke-dashoffset along the pen paths; an upper bound, as a box is larger
  // than its drawing). steps() animations are left out of the rule: their jump size is fixed by the scene, stepping
  // only delays a jump by up to one tick. Not listed = 15: scenes with fast parts (plotter-tide + night: the pen
  // drawing, up to 170 px/s; blueprint: comet and bearing; snow-pines: falling snow; braille-stars: shooting stars;
  // vector-range; deep-water: bubbles; koi-mosaic; ember), the 4 pixel scenes, and the shader scenes (no CSS animation).
  // A bigger window moves more per step in proportion (2560 px wide: about 1.3x).
  const SEED_FPS = {
    'halftone-dawn': 3, 'halftone-dusk': 3, 'teletext-clouds': 3, 'departure-board': 3,
    'dither-dunes': 4, 'dither-dunes-night': 4,
    'night-reef': 5,
    'honu-lagoon': 7,
    'aurora': 8, 'paper-garden': 8, 'paper-garden-kraft': 8,
  };
  const seedFps = () => (!LEGACY && painted && SEED_FPS[painted.id]) || DEFAULT_FPS;

  function fps() {
    const v = storage.get(FPS_KEY);
    if (v === 'native') return 0;
    const n = parseInt(v, 10);
    return Number.isFinite(n) && n > 0 ? (n >= 60 ? 0 : Math.max(1, n)) : seedFps();
  }
  function tick() {
    const now = performance.now();
    clock += now - lastTick;
    lastTick = now;
    for (let i = 0; i < anims.length; i++) anims[i].currentTime = clock;
  }
  function startTicker(rate) {
    if (ticker && tickerRate === rate) return;
    stopTicker();
    anims = shadow && shadow.getAnimations ? shadow.getAnimations() : [];
    if (!anims.length) return;           // a still scene (shader stills have no CSS animation): nothing to step
    lastTick = performance.now();
    tickerRate = rate;
    ticker = setInterval(tick, Math.round(1000 / rate));
  }
  function stopTicker() {
    if (ticker) { clearInterval(ticker); ticker = 0; tickerRate = 0; }
    anims = [];
  }

  function syncRunning() {
    const t = painted ? byId.get(painted.id) : null;
    const run = !!t && shouldRun();
    paused = !run;
    const rate = fps();
    if (pauseStyle) {
      // Paused while the window is away; while it runs, paused too unless the native rate is asked for (the governor
      // then sets each animation's time).
      const css = run && rate === 0 ? '' : '*{animation-play-state:paused!important}';
      if (pauseStyle.textContent !== css) pauseStyle.textContent = css;
      if (run && rate > 0) startTicker(rate); else stopTicker();
    } else stopTicker();
    // A shader plays only in motion mode, while the window is in front; the still shows alone otherwise.
    if (t && run && !painted.still && t.shader) startShader(t);
    else stopShader();
  }

  // ---------- API ----------
  function apply(id) {
    const next = (typeof id === 'string' && id) ? id : null;
    current = next;
    storage.set(KEY, next);
    paint();
    for (const fn of listeners.slice()) {
      try { fn(next); } catch (e) { console.warn('[theme-engine] onChange listener failed', e); }
    }
    announce();
  }

  // Tells other mods (images.js passes it on to its iframe page) what is painted now.
  function announce() {
    const t = current ? byId.get(current) : null;
    // aurora: the solved palette (triplets) while the Aurora style is on, else absent (the page then draws glass).
    const aurora = t && auroraOn() && lastAurora && lastAurora.id === t.id ? auroraTokens() : null;
    const detail = t ? (aurora ? { id: t.id, window: t.window, glass: t.glass, aurora } : { id: t.id, window: t.window, glass: t.glass }) : null;
    window.dispatchEvent(new CustomEvent('bionic-theme-change', { detail }));
  }

  function onChange(fn) {
    if (typeof fn !== 'function') return () => {};
    listeners.push(fn);
    return () => { const i = listeners.indexOf(fn); if (i >= 0) listeners.splice(i, 1); };
  }

  // Every listener goes through on(), so __dispose() can take the engine out completely (used for hot reloads).
  const offs = [];
  const on = (target, type, fn, opts) => { target.addEventListener(type, fn, opts); offs.push(() => target.removeEventListener(type, fn, opts)); };

  function dispose() {
    for (const off of offs.splice(0)) off();
    clearLayer();
    if (host) host.remove();
    host = null; shadow = null; painted = null;
    setGlass(null);
    followPalette(null);
    syncLabel();
    if (window.__bionicTheme === api) delete window.__bionicTheme;
  }

  const api = {
    __engine: true,
    __dispose: dispose,
    __glass: () => lastOps,
    __aurora: () => lastAurora,
    list,
    current: () => current,
    apply,
    onChange,
    still,
    shaders,
  };
  window.__bionicTheme = api;

  // ---------- events (all edge-triggered: nothing runs while idle) ----------
  on(window, 'bionic-theme-scenes', () => {
    const before = painted && painted.id;
    rebuild();
    if (painted && !byId.has(painted.id)) painted = null;
    paint();
    if ((painted && painted.id) !== before) announce();   // the saved theme just became paintable
  });
  on(window, 'bionic-theme-shaders', () => { if (painted && !shader) syncRunning(); });
  on(window, 'focus', syncRunning);
  on(window, 'blur', syncRunning);
  on(document, 'visibilitychange', syncRunning);
  // the label timer skips while away; re-attach on return only while that timer is live (a cleared timer means the label was taken down on purpose)
  if (!LEGACY) { const back = () => { if (labelTimer) attachLabel(); }; on(window, 'focus', back); on(document, 'visibilitychange', back); }
  on(reduceQuery, 'change', () => { painted = null; paint(); });
  on(window, 'storage', (e) => {
    if (e.key === MOTION_KEY) { painted = null; paint(); }
    else if (e.key === FPS_KEY) syncRunning();
    else if (e.key === STYLE_KEY || e.key === BLUR_KEY) { paint(); announce(); }
    else if (e.key === KEY) { current = e.newValue || null; paint(); announce(); }
  });
  // The motion setting is read on each paint; a picker that changes it in this window calls apply(current()).

  rebuild();
  if (document.body) paint();
  else on(document, 'DOMContentLoaded', paint, { once: true });
  window.dispatchEvent(new Event('bionic-theme-ready'));
})();
