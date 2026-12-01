// Luna's kit, put into every kind's page before its own scripts: `luna`, the one way the
// page talks to her. It runs sealed off; Luna answers from the chat's page (see `kindBridge`
// in chat.js) and keeps it to the file its bubble keeps.
//
//   await luna.read()          its file's text ("" when there isn't one yet)
//   await luna.write(text)     save it
//   luna.changed(fn)           fn(text) when the file changes elsewhere (an agent, an editor)
//   luna.say(text)             a few words from Luna, under the page
//   luna.hop()                 Luna hops (something worth a little celebration)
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

  window.luna = Object.freeze({
    read: () => ask("read"),
    write: (text) => ask("write", String(text)),
    changed: (fn) => void onChange.push(fn),
    say: (text) => post({ op: "say", data: String(text) }),
    hop: () => post({ op: "hop" }),
  });

  // how tall it is, so her bubble fits it (it scrolls inside when it's taller than that)
  let lastH = 0;
  const size = () => {
    const h = Math.ceil(document.documentElement.getBoundingClientRect().height);
    if (h !== lastH) post({ op: "size", data: (lastH = h) });
  };
  new ResizeObserver(size).observe(document.documentElement);
  // Tabs: one raised pill that flows from the tab you were on to the one you're on (its
  // leading edge first, the other following), on any `.tabs` row: buttons with
  // aria-selected (or aria-checked) "true" on the one you're on. Drawn by kit.css.
  const markTabs = () => {
    for (const row of document.querySelectorAll(".tabs")) {
      const on = row.querySelector(':scope > [aria-selected="true"], :scope > [aria-checked="true"]');
      row.classList.toggle("marked", !!on);
      if (!on) continue;
      const [l, r] = [on.offsetLeft, on.offsetLeft + on.offsetWidth];
      const was = parseFloat(row.style.getPropertyValue("--mark-l"));
      // moving right, its right edge leads; moving left, its left edge
      row.dataset.lead = l > was ? "r" : "l";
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
