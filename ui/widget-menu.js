// The menu of a widget's bubble. Its window stays loaded between openings, hidden and
// see-through; Luna places it, then calls `enter`. Only transform and opacity move, so it
// runs on the compositor. Each opening has a number (`token`) that goes with every answer.
(() => {
  const menu = document.querySelector('#widget-actions');
  const confirm = document.querySelector('#widget-confirm');
  const detail = document.querySelector('#confirm-detail');
  const reduced = matchMedia('(prefers-reduced-motion: reduce)');
  let token = 0, up = false, busy = true, motion = null, asked = 0;

  const surface = () => confirm.hidden ? menu : confirm;
  const tell = (action, about) => window.__TAURI__.core.invoke('choose_widget_menu', { action, token: about });
  // Two frames, so what's on screen is what's in the document. (A hidden window draws none.)
  const drawn = () => new Promise(done => {
    const late = setTimeout(done, 70);
    requestAnimationFrame(() => requestAnimationFrame(() => { clearTimeout(late); done(); }));
  });
  function park() {
    motion?.cancel();
    motion = null;
    busy = true;
    document.body.classList.add('parked');
  }
  async function fade(ms) {
    if (document.body.classList.contains('parked')) return;
    const s = surface(), from = getComputedStyle(s);
    // from wherever it is: it may still be coming in
    const start = { opacity: from.opacity, transform: from.transform };
    motion?.cancel();
    if (!reduced.matches) {
      motion = s.animate([start, { opacity: 0, transform: `translateY(${up ? 4 : -4}px)` }],
        { duration: ms, easing: 'cubic-bezier(0.4, 0, 1, 1)', fill: 'both' });
      await motion.finished.catch(() => {});
    }
  }

  async function enter(o) {
    if (o.token === token && !busy) return;
    const mine = ++asked;
    token = o.token;
    up = o.up;
    const dark = o.dark ?? matchMedia('(prefers-color-scheme: dark)').matches;
    document.documentElement.dataset.theme = dark ? 'dark' : 'light';
    detail.textContent = o.package
      ? 'Removes the widget package and its bubbles. Saved files stay.'
      : 'Removes the bubble and Luna settings. The app, website and sign-in stay.';
    park();
    document.body.classList.toggle('up', up);
    menu.hidden = false;
    confirm.hidden = true;
    await drawn(); // clear, in its new place
    if (mine !== asked) return;
    document.body.classList.remove('parked');
    busy = false;
    // The menu, not its first item: that would look picked before you've chosen anything.
    menu.focus({ preventScroll: true });
    if (!reduced.matches) motion = menu.animate([
      { opacity: 0, transform: `translateY(${up ? 6 : -6}px) scale(0.97)` },
      { opacity: 1, transform: 'none' },
    ], { duration: 170, easing: 'cubic-bezier(0.2, 0.8, 0.2, 1)' });
  }
  // Another bubble was right-clicked: let go here, then say it can be moved there.
  async function move(next) {
    const mine = ++asked;
    busy = true;
    await fade(70);
    if (mine !== asked) return;
    park();
    await drawn();
    if (mine === asked) void tell('moved', next);
  }
  // Put away. What it showed is cleared before the window hides, so the next opening never
  // starts with a flash of this one.
  async function finish(action, about, ms) {
    if (about !== token) return;
    const mine = ++asked;
    busy = true;
    if (ms) await fade(ms);
    if (mine !== asked) return;
    park();
    await drawn();
    if (mine === asked) void tell(action, about).catch(() => {});
  }
  const leave = (about) => finish('dismiss', about, 120);
  window.__lunaMenu = { enter, move, leave, park: () => { asked++; park(); } };

  function showConfirm(open) {
    menu.hidden = open;
    confirm.hidden = !open;
    (open ? confirm.querySelector('[data-confirm="keep"]') : menu).focus({ preventScroll: true });
  }
  // For an action, what it opens is the transition: the menu just goes.
  const choose = (action) => {
    if (busy) return;
    if (action === 'settings') void openSettings();
    else void finish(action, token, 0);
  };
  // Settings starts to open at the click, as any panel does, and the menu fades as it grows.
  // Luna hides this window once it's clear.
  async function openSettings() {
    const mine = ++asked, about = token;
    busy = true;
    void tell('settings', about).catch(() => {});
    await fade(110);
    if (mine !== asked) return;
    park();
    await drawn();
    if (mine === asked) void tell('gone', about).catch(() => {});
  }
  for (const item of menu.querySelectorAll('button')) item.addEventListener('click', () => {
    if (busy) return;
    if (item.dataset.action === 'delete') showConfirm(true);
    else choose(item.dataset.action);
  });
  confirm.querySelector('[data-confirm="keep"]').addEventListener('click', () => { if (!busy) showConfirm(false); });
  confirm.querySelector('[data-confirm="delete"]').addEventListener('click', () => choose('delete'));
  window.addEventListener('keydown', e => {
    if (busy) return e.preventDefault();
    if (e.key === 'Escape') {
      e.preventDefault();
      if (!confirm.hidden) showConfirm(false);
      else void leave(token);
      return;
    }
    const items = [...surface().querySelectorAll('button')];
    const i = items.indexOf(document.activeElement);
    const shift = e.key === 'ArrowDown' || (e.key === 'Tab' && !e.shiftKey) ? 1
      : e.key === 'ArrowUp' || (e.key === 'Tab' && e.shiftKey) ? -1 : 0;
    const next = e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1
      : !shift ? -1 : i < 0 ? (shift > 0 ? 0 : items.length - 1) : (i + shift + items.length) % items.length;
    if (next >= 0) { e.preventDefault(); items[next].focus(); }
  });
  document.addEventListener('pointerdown', e => {
    if (!busy && !surface().contains(e.target)) void leave(token);
  });
  document.addEventListener('contextmenu', e => e.preventDefault());
  void tell('ready', 0).catch(() => {});
})();
