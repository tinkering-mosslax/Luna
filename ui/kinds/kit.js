// Luna's kit, put into every kind's page before its own scripts: `luna`, the one way the
// page talks to her. It runs sealed off; Luna answers from the chat's page (see `kindBridge`
// in chat.js) and keeps it to the file its bubble keeps.
//
//   await luna.read()          its file's text ("" when there isn't one yet)
//   await luna.write(text)     save it
//   luna.changed(fn)           fn(text) when the file changes elsewhere (an agent, an editor)
//   luna.say(text)             a few words from Luna, under the page
//   luna.hop()                 Luna hops (something worth a little celebration)
//   luna.menu(at, items)       a small menu (right-click, a "⋯" button): see `menu` below
//   await luna.poof(el)        deleting: el goes up in a puff of her dust (see `poof`)
(() => {
  const post = (m) => parent.postMessage({ luna: 1, ...m }, "*");
  let asked = 0;
  const waiting = new Map();
  const onChange = [];
  const ask = (op, data) =>
    new Promise((resolve, reject) => {
      const id = ++asked;
      waiting.set(id, { resolve, reject });
      post({ op, id, data });
    });

  addEventListener("message", (e) => {
    const m = e.data;
    if (e.source !== parent || !m || m.luna !== 1) return;
    if (m.re) {
      const w = waiting.get(m.re);
      waiting.delete(m.re);
      if (w) m.error ? w.reject(new Error(m.error)) : w.resolve(m.value);
    } else if (m.op === "look") {
      // her colours and sizes, as they are now (light or dark): the page looks like her
      const root = document.documentElement;
      for (const [k, v] of Object.entries(m.vars || {})) root.style.setProperty(k, v);
      root.style.colorScheme = m.dark ? "dark" : "light";
      root.dataset.luna = m.dark ? "dark" : "light";
    } else if (m.op === "changed") {
      for (const fn of onChange) fn(m.text);
    }
  });

  // A small menu of things to do, opened at the pointer (`at`: a mouse event, say from
  // right-clicking) or under a button (`at`: that element). Items: { label, act, danger }:
  // a danger one (deleting) is red. A click elsewhere, Esc or scrolling (the wheel) puts it away.
  let shownMenu = null, menuTrigger = null;
  function menu(at, items) {
    const byPointer = at instanceof Event;
    const source = byPointer ? at.currentTarget : at;
    const trigger = source?.closest?.("button") || source?.querySelector?.('button[aria-haspopup="menu"]') ||
      (shownMenu?.contains(document.activeElement) ? menuTrigger : document.activeElement);
    closeMenu();
    const m = document.createElement("div");
    m.className = "menu";
    m.setAttribute("role", "menu");
    for (const it of items) {
      const b = document.createElement("button");
      b.setAttribute("role", "menuitem");
      b.tabIndex = -1;
      b.textContent = it.label;
      if (it.danger) b.classList.add("danger");
      b.addEventListener("click", (e) => {
        e.stopPropagation();
        closeMenu(true);
        it.act();
      });
      m.append(b);
    }
    document.body.append(m);
    if (byPointer) at.preventDefault();
    const r = !byPointer || (at.clientX === 0 && at.clientY === 0 && trigger?.getBoundingClientRect) ?
      (byPointer ? trigger : at).getBoundingClientRect() : null;
    const [w, h] = [m.offsetWidth, m.offsetHeight];
    let [x, y] = r ? [r.right - w, r.bottom + 4] : [at.clientX, at.clientY];
    const flipY = y + h > innerHeight - 4;
    if (!r && x + w > innerWidth - 4) x -= w;
    if (flipY) y = r ? r.top - 4 - h : y - h;
    m.style.left = `${Math.max(4, Math.min(x, innerWidth - 4 - w))}px`;
    m.style.top = `${Math.max(4, Math.min(y, innerHeight - 4 - h))}px`;
    m.style.setProperty("--menu-offset", flipY ? "4px" : "-4px");
    shownMenu = m;
    menuTrigger = trigger;
    if (trigger?.matches('[aria-haspopup="menu"]')) trigger.setAttribute("aria-expanded", "true");
    m.firstElementChild?.focus({ preventScroll: true });
  }
  function closeMenu(restore = false) {
    const m = shownMenu, trigger = menuTrigger;
    if (!m) return;
    shownMenu = menuTrigger = null;
    if (trigger?.matches('[aria-haspopup="menu"]')) trigger.setAttribute("aria-expanded", "false");
    m.inert = true;
    if (restore && trigger?.isConnected) trigger.focus({ preventScroll: true });
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return m.remove();
    m.classList.add("closing");
    m.addEventListener("animationend", () => m.remove());
    setTimeout(() => m.remove(), 200);
  }
  addEventListener("pointerdown", (e) => shownMenu && !shownMenu.contains(e.target) && closeMenu(), true);
  // (scrolling you do puts it away; the page's own glides, a tab brought into view, don't)
  addEventListener("wheel", () => closeMenu(), { capture: true, passive: true });
  addEventListener("touchmove", () => closeMenu(), { capture: true, passive: true });
  addEventListener("keydown", (e) => {
    if (!shownMenu) return;
    if (e.key === "Escape" || e.key === "Tab") {
      if (e.key === "Escape") e.preventDefault();
      closeMenu(true); // Tab continues from the opener; Esc stays on it.
      return;
    }
    const items = [...shownMenu.children], current = items.indexOf(document.activeElement), n = items.length;
    const next = { ArrowDown: (current + 1) % n, ArrowUp: (current + n - 1) % n, Home: 0, End: n - 1 }[e.key];
    if (next === undefined) return;
    e.preventDefault();
    items[next]?.focus({ preventScroll: true });
  }, true);

  // Deleting: what's deleted goes up in a little puff of Luna's pixel dust (the puff she
  // makes landing), and the space it took closes up. Resolves once it's gone. (The same in
  // chat.js, for her own bubble.)
  function poof(el) {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return Promise.resolve();
    const r = el.getBoundingClientRect();
    const puff = document.createElement("i");
    puff.className = "puff";
    Object.assign(puff.style, { left: `${r.left}px`, top: `${r.top}px`, width: `${r.width}px`, height: `${r.height}px` });
    const n = Math.max(6, Math.min(18, Math.round(r.width / 16)));
    for (let i = 0; i < n; i++) {
      const d = document.createElement("b"), x = (i + 0.2 + Math.random() * 0.6) / n;
      d.style.setProperty("--x", x.toFixed(3));
      d.style.setProperty("--dx", `${((x - 0.5) * 16 + (Math.random() - 0.5) * 6).toFixed(1)}px`);
      d.style.setProperty("--dy", `${(-5 - Math.random() * 10).toFixed(1)}px`);
      d.style.animationDelay = `${Math.round(Math.random() * 70)}ms`;
      puff.append(d);
    }
    document.body.append(puff);
    setTimeout(() => puff.remove(), 700);
    el.classList.add("poofing");
    // the space closes along the way it's laid out: a row in a list, or a chip in a line
    const across = /row/.test(getComputedStyle(el.parentElement).flexDirection) && /flex/.test(getComputedStyle(el.parentElement).display);
    return new Promise((gone) =>
      setTimeout(() => {
        el.style[across ? "width" : "height"] = `${across ? el.offsetWidth : el.offsetHeight}px`;
        void el.offsetWidth;
        el.classList.add("closing-up");
        Object.assign(el.style, across ? { width: "0px", minWidth: "0px", paddingLeft: "0px", paddingRight: "0px", marginLeft: "0px", marginRight: "0px" } : { height: "0px", minHeight: "0px", paddingTop: "0px", paddingBottom: "0px", marginTop: "0px", marginBottom: "0px" });
        setTimeout(gone, 220);
      }, 170)
    );
  }

  window.luna = Object.freeze({
    read: () => ask("read"),
    write: (text) => ask("write", String(text)),
    changed: (fn) => void onChange.push(fn),
    say: (text) => post({ op: "say", data: String(text) }),
    hop: () => post({ op: "hop" }),
    menu,
    poof,
  });

  // Tabs: one raised pill that moves from the tab you were on to the one you're on (it draws
  // in, glides over and grows back), on any `.tabs` row: buttons with aria-selected (or
  // aria-checked) "true" on the one you're on. Drawn by kit.css.
  const markTabs = () => {
    for (const row of document.querySelectorAll(".tabs")) {
      const on = row.querySelector(':scope > [aria-selected="true"], :scope > [aria-checked="true"]');
      row.classList.toggle("marked", !!on);
      if (!on) continue;
      const [l, r] = [on.offsetLeft, on.offsetLeft + on.offsetWidth];
      const was = parseFloat(row.style.getPropertyValue("--mark-l"));
      if (row.dataset.moves !== undefined && Math.abs(l - was) > 0.5) row.dataset.hop = row.dataset.hop === "a" ? "b" : "a";
      row.style.setProperty("--mark-l", `${l}px`);
      row.style.setProperty("--mark-r", `${r}px`);
      if (!row.dataset.moves) requestAnimationFrame(() => requestAnimationFrame(() => (row.dataset.moves = "")));
      if (row.scrollWidth > row.clientWidth) on.scrollIntoView({ block: "nearest", inline: "nearest", behavior: "smooth" });
    }
  };
  new MutationObserver(markTabs).observe(document.documentElement, { subtree: true, childList: true, attributes: true, attributeFilter: ["aria-selected", "aria-checked"] });
  new ResizeObserver(markTabs).observe(document.documentElement);
  document.fonts.ready.then(markTabs);

  // Esc goes back to Luna, as it does everywhere in her bubble (unless the page used it:
  // to cancel something, say)
  addEventListener("keydown", (e) => e.key === "Escape" && !e.defaultPrevented && post({ op: "key", data: "Escape" }));
  post({ op: "hello" });
})();
