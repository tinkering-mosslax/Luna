// Luna's kit, put into every kind's page before its own scripts: `luna`, the one way the
// page talks to her. It runs sealed off; Luna answers from the chat's page (see `kindBridge`
// in chat.js) and keeps it to its bubble's file and private preferences.
//
//   await luna.read()          its file's text ("" when there isn't one yet)
//   await luna.write(text)     save it
//   await luna.preferences()   read private preferences; pass text to save them separately
//   luna.changed(fn)           fn(text) when the file changes elsewhere (an agent, an editor)
//   luna.keepWarm(fn)          keep this page out of sight between openings: fn(false/true)
//   luna.ready()               the first view is drawn (a `preload` page then pauses)
//   luna.say(text)             a few words from Luna, under the page
//   luna.hop()                 Luna hops (something worth a little celebration)
//   await luna.animate(name, text)  Luna plays this widget's animations/<name> on her desktop
//                              self, then says text (optional); true if the animation was found
//   luna.desktopNotices        Luna shows notices left for this bubble while it's closed
//   await luna.fetch(url)      GET from an https site kind.json names (`network`) and you
//                              allowed: { status, ok, contentType, url, text, json() }
//   await luna.mail(options)   the emails in the accounts you chose for it (kind.json `connect.uses`):
//                              { accounts: [{ id, email, service, can }], mail: [{ account, id, from, to,
//                              subject, at, unread, starred }], problems, more }. The newest in the inbox,
//                              or by { folder, search, pages, account }
//   await luna.mailFolders()   your own folders and labels: [{ account, email, folders: [{ id, name }] }]
//   await luna.mailOpen(account, id)  open a listed message, from a click: { text, files, to, others, subject }
//   await luna.mailMark({ account, id, as })  from a click: read, unread, star, unstar, archive, inbox,
//                              spam, or move (with `to`: the id of one of your own folders)
//   await luna.mailAttach()    let you pick files to send: [{ id, name, size }]
//   await luna.mailSend(letter)       ask Luna to confirm a send: { account, to, cc, bcc, subject, text,
//                              files: [id], and answers, answersAll or forwards: an email's id }
//   await luna.mailSave({ account, id, file })  ask Luna to save an email's file (its place in `files`)
//   await luna.mailTrash(account, id) ask Luna to confirm moving an email to Trash
//   await luna.tasks()         tasks in the Google lists you chose: { accounts: [{ id, email, service, can,
//                              lists: [{ id, title }] }], tasks: [{ account, list, id, title, notes, due,
//                              completed, parent, position }], problems, more }
//   await luna.calendar(options)  the next 30 days in the Google calendars you chose, or { from, to } (times
//                              with their offset): { accounts: [{ id, email, service, can, calendars:
//                              [{ id, title }] }], events: [{ account, calendar, id, title, start, end, allDay,
//                              location, notes, repeats, yours, guests }], more, problems }
//                              (change them with eventAdd, eventEdit, eventMove, eventDelete; tasks with
//                              taskAdd, taskEdit, taskMove, taskDelete: see README.md)
//   luna.openLink(url)         open an http(s) page in your browser, from a click
//   luna.open()                open the website or app this widget was made for, from a click
//   luna.reportError(message)  note something that went wrong (Settings shows the last one)
//   luna.version               the Luna this page runs in ("0.1.8")
//   luna.background(fn)        a background page (kind.json `background`): fn() at each moment
//                              Luna gives it to work, every few seconds while she runs
//   luna.cache                 a background page's own files beside the widget: write(name, text),
//                              read(name), list(folder), fetch(url, name) for a picture
//   await luna.notify(notices)  a background page's desktop notices for its bubble
//   await luna.bubble.set(m)   a short message of this widget's own over Luna's head (kind.json
//                              `bubble`): { id, text, detail, stayOnHover, clear }; the same id
//                              changes it. await luna.bubble.clear(id) takes it away (no id: all)
//   luna.menu(at, items)       a small menu (right-click, a "⋯" button): see `menu` below
//   await luna.poof(el)        deleting: el goes up in a puff of her dust (see `poof`)
//   luna.options               its own on/off choices (kind.json `options`), as chosen in
//                              Widget Settings: { id: true/false }; luna.optionsChanged(fn)
//   await luna.site.send(msg)  a message (a small object) to its script on the website it
//                              works with (kind.json `site`, once you allowed it)
//   luna.site.state(fn)        fn(state) with what that script last reported (null: none)
//   await luna.site.signOut()  sign out of that website, in Luna
// A page that fits its content (kind.json `fitContent`) reports its height by itself.
(() => {
  const post = (m) => parent.postMessage({ luna: 1, ...m }, "*");
  let asked = 0;
  // One read at a time. The frame owns this timer, so putting the widget away stops it.
  function watchAccount(read, apply, ready = () => true) {
    let stopped = false, timer, wait = 5000, opening = 6;
    const schedule = (delay = wait) => { if (!stopped) timer = setTimeout(tick, delay); };
    const tick = async () => {
      // Luna's host checks whether this panel is actually open. The frame's browser visibility
      // can differ from the host panel's, especially when you return to it from another app.
      if (ready()) {
        opening = 0;
        try {
          const got = await read({ visible: true });
          if (!stopped && ready()) apply(got);
          wait = got.problems?.length ? Math.min(wait * 2, 60000) : 5000;
        } catch { wait = Math.min(wait * 2, 60000); }
      }
      if (opening > 0) { opening--; schedule(250); }
      else schedule();
    };
    schedule(250);
    return () => { stopped = true; clearTimeout(timer); };
  }
  const waiting = new Map();
  const onChange = [];
  let warmVisibility, onTick, desktopNotices = false, version = "";
  let options = Object.freeze({}), siteState = null, accountClick;
  const onOptions = [], onSite = [];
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
      if (typeof m.desktopNotices === "boolean") desktopNotices = m.desktopNotices;
      if (typeof m.version === "string") version = m.version;
      if (m.options && typeof m.options === "object") options = Object.freeze({ ...m.options });
    } else if (m.op === "options") {
      options = Object.freeze({ ...(m.data || {}) });
      for (const fn of onOptions) fn(options);
    } else if (m.op === "site-account-click") {
      accountClick?.();
    } else if (m.op === "site-state") {
      siteState = m.data ?? null;
      for (const fn of onSite) fn(siteState);
    } else if (m.op === "kind-visible") {
      warmVisibility?.(m.visible === true);
    } else if (m.op === "changed") {
      for (const fn of onChange) fn(m.text);
    } else if (m.op === "background-tick") {
      onTick?.();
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

  // What goes wrong in the page reaches Settings (its card shows the last one), a few a minute.
  let reported = 0, reportedAt = 0;
  function reportError(message) {
    const now = Date.now();
    if (now - reportedAt > 60000) { reported = 0; reportedAt = now; }
    if (++reported > 5) return;
    post({ op: "error", data: message.slice(0, 300) });
  }
  addEventListener("error", (e) => reportError(`${e.message || "Error"}${e.filename ? ` (${e.filename.split("/").pop()}:${e.lineno})` : ""}`));
  addEventListener("unhandledrejection", (e) => reportError(String(e.reason?.message || e.reason || "A promise failed")));

  window.luna = Object.freeze({
    read: () => ask("read"),
    ready: () => post({ op: "ready" }),
    write: (text) => ask("write", String(text)),
    preferences: (text) => ask("preferences", text === undefined ? undefined : String(text)),
    changed: (fn) => void onChange.push(fn),
    keepWarm(fn) {
      if (typeof fn !== "function") return;
      warmVisibility = fn;
      post({ op: "keep-warm" });
    },
    say: (text) => post({ op: "say", data: String(text) }),
    hop: () => post({ op: "hop" }),
    animate: (name, text = "") => ask("animate", { name: String(name), text: String(text) }),
    async fetch(url) {
      const r = await ask("fetch", String(url));
      return Object.freeze({ status: r.status, ok: r.status >= 200 && r.status < 300, contentType: r.contentType,
        url: r.url, text: r.body, json: () => JSON.parse(r.body) });
    },
    mail: (options) => ask("mail", { ...options, refresh: options?.refresh === true, visible: options?.visible === true }),
    calendar: (options) => ask("calendar", { ...options, refresh: options?.refresh === true, visible: options?.visible === true }),
    tasks: (options) => ask("tasks", { refresh: options?.refresh === true, visible: options?.visible === true }),
    // You clicked something that changes a task. Luna asks you herself before anything is deleted.
    taskAdd: ({ account, list, parent, previous, ...fields }) => ask("task-change", { account, list, change: { do: "create", fields, parent, previous } }),
    taskEdit: ({ account, list, id, ...fields }) => ask("task-change", { account, list, change: { do: "edit", task: id, fields } }),
    taskMove: ({ account, list, id, parent, previous, to }) => ask("task-change", { account, list, change: { do: "move", task: id, parent, previous, to } }),
    taskDelete: ({ account, list, id }) => ask("mail-action", { do: "tasks", account, list, change: { do: "delete", task: id } }),
    taskListAdd: ({ account, title }) => ask("task-change", { account, list: "", change: { do: "create-list", title } }),
    taskListRename: ({ account, list, title }) => ask("task-change", { account, list, change: { do: "rename-list", title } }),
    taskListDelete: ({ account, list }) => ask("mail-action", { do: "tasks", account, list, change: { do: "delete-list" } }),
    eventAdd: ({ account, calendar, ...fields }) => ask("event-change", { account, calendar, change: { do: "create", fields } }),
    eventEdit: ({ account, calendar, id, all = false, ...fields }) => ask("event-change", { account, calendar, change: { do: "edit", event: id, all, fields } }),
    eventMove: ({ account, calendar, id, to }) => ask("event-change", { account, calendar, change: { do: "move", event: id, to } }),
    eventDelete: ({ account, calendar, id, all = false }) => ask("mail-action", { do: "events", account, calendar, change: { do: "delete", event: id, all } }),
    watchAccount,
    mailOpen: (account, id) => ask("mail-open", { account, id }),
    mailFolders: () => ask("mail-folders"),
    mailMark: ({ account, id, as, to }) => ask("mail-mark", { account, id, mark: to === undefined ? { as } : { as, to: to.replace(/^id:/, "") } }),
    mailAttach: () => ask("mail-attach"),
    mailSave: ({ account, id, file }) => ask("mail-action", { do: "save", account, id, file }),
    // `answers`, `answersAll` or `forwards`: the id of the email it's about
    mailSend: ({ account, to, cc, bcc, subject, text, files, answers, answersAll, forwards }) => ask("mail-action", { do: "send", account, to, cc, bcc, subject, text, files,
      about: answers ?? answersAll ?? forwards, how: forwards ? "forward" : answersAll ? "all" : "reply" }),
    mailTrash: (account, id) => ask("mail-action", { do: "delete", account, id }),
    openLink: (url) => post({ op: "open-link", data: String(url) }),
    open: () => post({ op: "open" }),
    reportError: (message) => reportError(String(message)),
    get version() { return version; },
    background(fn) {
      if (typeof fn === "function") onTick = fn;
    },
    cache: Object.freeze({
      write: (name, text) => ask("cache", { op: "write", name: String(name), text: String(text) }),
      read: (name) => ask("cache", { op: "read", name: String(name) }),
      list: (folder = "") => ask("cache", { op: "list", name: String(folder) }),
      fetch: (url, name) => ask("cache", { op: "fetch", name: String(name), url: String(url) }),
    }),
    notify: (notices) => ask("notify", notices),
    bubble: Object.freeze({
      set: (message) => ask("bubble", { op: "set", message }),
      clear: (id) => ask("bubble", { op: "clear", id: id === undefined ? undefined : String(id) }),
    }),
    get desktopNotices() { return desktopNotices; },
    get options() { return options; },
    optionsChanged: (fn) => void (typeof fn === "function" && onOptions.push(fn)),
    site: Object.freeze({
      send: (message) => ask("site", message && typeof message === "object" ? JSON.parse(JSON.stringify(message)) : {}),
      state(fn) {
        if (typeof fn !== "function") return;
        onSite.push(fn);
        fn(siteState);
      },
      // An optional Account button in Luna's widget header. Clicking it only opens
      // the widget's own account UI; sign-out still needs its own confirmation.
      account(fn) {
        accountClick = typeof fn === "function" ? fn : null;
        post({ op: "site-account", data: !!accountClick });
      },
      signOut: () => ask("site", { action: "signout" }),
    }),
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
  // Its height, for a widget that fits its content (Luna uses it only then).
  let lastHeight = 0;
  // (its content's height: the body's and the document's are the frame's, kit.css sets
  // `height: 100%`, so they could never shrink)
  const reportHeight = () => {
    const body = document.body;
    if (!body) return;
    let bottom = 0;
    for (const c of body.children) {
      if (getComputedStyle(c).position === "fixed") continue;
      bottom = Math.max(bottom, c.getBoundingClientRect().bottom + parseFloat(getComputedStyle(c).marginBottom || 0));
    }
    const h = Math.ceil(bottom + window.scrollY + parseFloat(getComputedStyle(body).paddingBottom || 0));
    if (h > 0 && h !== lastHeight) { lastHeight = h; post({ op: "fit", data: h }); }
  };
  addEventListener("load", () => {
    reportHeight();
    if (typeof ResizeObserver !== "function" || !document.body) return;
    const sizes = new ResizeObserver(reportHeight);
    const watch = () => { sizes.disconnect(); for (const c of document.body.children) sizes.observe(c); reportHeight(); };
    new MutationObserver(watch).observe(document.body, { childList: true });
    watch();
  });
})();
