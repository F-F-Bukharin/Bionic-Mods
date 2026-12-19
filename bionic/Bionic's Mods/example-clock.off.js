// Example Bionic mod: a small clock in the bottom-left corner of Bionic's window.
// Rename this file to example-clock.js and press Ctrl+R in Bionic to turn it on.
(() => {
  if (window.__exampleClock) return;
  window.__exampleClock = true;
  const el = document.createElement('div');
  el.id = 'example-clock';
  el.style.cssText = 'position:fixed;left:12px;bottom:10px;z-index:40;font:12px ui-monospace,Consolas,monospace;color:#71717a;pointer-events:none;';
  const tick = () => {
    if (!el.isConnected) document.body.appendChild(el); // Bionic redraws: put it back if removed
    el.textContent = new Date().toLocaleTimeString();
  };
  tick();
  setInterval(tick, 1000);
})();
