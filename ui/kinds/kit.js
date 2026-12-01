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
  // a danger one (deleting) is red. A click elsewhere, Esc or scrolling puts it away.
  let shownMenu = null;
  function menu(at, items) {
    closeMenu();
    const m = document.createElement("div");
    m.className = "menu";
    m.setAttribute("role", "menu");
    for (const it of items) {
      const b = document.createElement("button");
      b.setAttribute("role", "menuitem");
      b.textContent = it.label;
      if (it.danger) b.classList.add("danger");
      b.addEventListener("click", (e) => {
        e.stopPropagation();
        closeMenu();
        it.act();
      });
      m.append(b);
    }
    document.body.append(m);
    const byPointer = at instanceof Event;
    if (byPointer) at.preventDefault();
    const r = byPointer ? null : at.getBoundingClientRect();
    const [w, h] = [m.offsetWidth, m.offsetHeight];
    let [x, y] = byPointer ? [at.clientX, at.clientY] : [r.right - w, r.bottom + 4];
    const flipX = x + w > innerWidth - 4, flipY = y + h > innerHeight - 4;
    if (flipX) x = byPointer ? x - w : innerWidth - 4 - w;
    if (flipY) y = byPointer ? y - h : r.top - 4 - h;
    m.style.left = `${Math.max(4, x)}px`;
    m.style.top = `${Math.max(4, y)}px`;
    m.style.setProperty("--from", `${flipY ? "bottom" : "top"} ${flipX || !byPointer ? "right" : "left"}`);
    shownMenu = m;
  }
  function closeMenu() {
    const m = shownMenu;
    if (!m) return;
    shownMenu = null;
    m.classList.add("closing");
    m.addEventListener("animationend", () => m.remove());
    setTimeout(() => m.remove(), 200);
  }
  addEventListener("pointerdown", (e) => shownMenu && !shownMenu.contains(e.target) && closeMenu(), true);
  addEventListener("scroll", closeMenu, true);
  addEventListener("blur", closeMenu);
  // (Esc puts the menu away first; only then does it go back to Luna)
  addEventListener("keydown", (e) => e.key === "Escape" && shownMenu && (e.preventDefault(), closeMenu()), true);

  window.luna = Object.freeze({
    read: () => ask("read"),
    write: (text) => ask("write", String(text)),
    changed: (fn) => void onChange.push(fn),
    say: (text) => post({ op: "say", data: String(text) }),
    hop: () => post({ op: "hop" }),
    menu,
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
