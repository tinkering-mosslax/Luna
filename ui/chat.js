// Luna — chat window.
(() => {
  const T = window.__TAURI__;
  const invoke = T.core.invoke;
  const listen = T.event.listen;
  const win = T.window.getCurrentWindow();
  const $ = (id) => document.getElementById(id);
  // Luna's sliders show how far along they are (Speed, a song's position, the volume)
  const fill = (r) => r.style.setProperty("--fill", `${((r.value - r.min) / (r.max - r.min || 1)) * 100}%`);

  const els = {
    status: $("status"),
    context: $("context"),
    summary: $("context-summary"),
    summaryText: $("summary-text"),
    project: $("sel-project"),
    worktree: $("sel-worktree"),
    agent: $("sel-agent"),
    conversation: $("sel-conversation"),
    messages: $("messages"),
    input: $("input"),
    send: $("btn-send"),
    note: $("composer-note"),
    settings: $("settings"),
    widget: $("widget"),
    approve: $("approve"),
  };
  const bubbleEl = $("bubble");
  const contentEl = $("content");
  const stageEl = $("stage");

  let sel = { project: "", worktree: "", agent: "pi", conversation: "" };
  let projects = [];
  let worktrees = [];
  let conversations = [];
  let agents = [];
  let settings = {};
  let busy = false;
  let waiting = false;
  let items = new Map(); // id -> item
  // every chat open now (each carries on while you're in another), and the one on screen
  let openChats = [];
  let chatId = null;
  const drafts = new Map(); // unsent text and files belong to the chat they were composed in
  let repliesOnly = false;
  let panelChanging = false;
  let panelRequest = 0; // Only the latest navigation may show a panel.
  let freshChatDiscovering = false;
  // Which showing of the bubble this is (Luna numbers each one): closing says which showing
  // it closes, so a close already on its way when you opened it again is let go.
  let showingNow = window.__LUNA_SHOWING ?? null;
  const tuck = (command = "tuck_away", showing = showingNow) => invoke(command, { showing });
  let noteTimer = null;
  const itemByRow = new WeakMap();

  // ---------- light or dark ----------
  // Your choice in Settings ("light", "dark"), or as Windows is set ("system"); on the page
  // as data-theme (chat.css). Pages in her bubble hear of it (`luna-theme`).
  const systemDark = matchMedia("(prefers-color-scheme: dark)");
  let themeChoice = "system";
  const isDark = () => (themeChoice === "system" ? systemDark.matches : themeChoice === "dark");
  function applyTheme(choice = themeChoice) {
    themeChoice = choice || "system";
    const theme = isDark() ? "dark" : "light";
    if (document.documentElement.dataset.theme === theme) return;
    document.documentElement.dataset.theme = theme;
    document.dispatchEvent(new Event("luna-theme"));
  }
  systemDark.addEventListener("change", () => applyTheme());
  applyTheme();

  // The approval window reuses this markup and these card renderers, but never
  // starts a transcript, loads projects, reports a read, or switches the chat.
  if (window.__LUNA_APPROVAL_START || window.__LUNA_APPROVAL_WARM) {
    void startApproval().catch(() => win.close().catch(() => {}));
    return;
  }

  async function startApproval() {
    const body = $("approve-body");
    const glass = $("glass");
    $("clip-inner").replaceChildren(els.approve);
    const reduce = matchMedia("(prefers-reduced-motion: reduce)");
    let id = null, width, anchor, height, visible = false, closed = true, revision = 0, timer, opening = false;
    const cards = new Map();
    bubbleEl.classList.add("solo");
    els.approve.hidden = false;

    const layout = (a) => {
      anchor = a;
      stageEl.dataset.side = a.side;
      // Both coordinates are local to the compact native window, independent of
      // the old viewport dimensions the WebView can still report while resizing.
      bubbleEl.style.left = `${a.left}px`;
      bubbleEl.style.top = `${a.top}px`;
      bubbleEl.style.bottom = "auto";
      bubbleEl.style.setProperty("--tail-x", `${a.tail}px`);
      bubbleEl.style.height = glass.style.height = `${a.height}px`;
    };
    function hide(showing) {
      invoke("approval_hide", { id: showing }).catch(() => {
        if (id === showing) win.close().catch(() => {});
      });
    }
    const close = () => {
      if (closed) return;
      closed = true;
      clearTimeout(timer);
      const closingId = id;
      const finish = () => hide(closingId);
      if (!visible || reduce.matches) return finish();
      bubbleEl.classList.add("closing");
      const motion = bubbleEl.getAnimations().find((a) => a.animationName === "morph-out");
      if (!motion) return finish();
      let done = false;
      const finishOnce = () => { if (!done) { done = true; finish(); } };
      motion.finished.then(finishOnce, finishOnce);
      setTimeout(finishOnce, 1500);
    };
    document.addEventListener("keydown", (e) => {
      if (e.key === "Escape") { e.preventDefault(); close(); }
    });
    document.addEventListener("pointerdown", (e) => {
      if (!bubbleEl.contains(e.target)) close();
    });
    bubbleEl.addEventListener("animationend", (e) => {
      if (e.target === bubbleEl && e.animationName === "bubble-in") bubbleEl.classList.remove("pop");
    });

    async function refresh(initial = null) {
      const request = ++revision, showing = id;
      const snap = initial ?? await invoke("approval_snapshot", { id: showing });
      if (request !== revision || closed || showing !== id) return;
      applyTheme(snap.theme);
      if (!snap.items.length) {
        if (!visible && !opening) return close();
        for (const control of body.querySelectorAll("button, input, textarea")) control.disabled = true;
        if (!timer) timer = setTimeout(close, 500);
        return;
      }
      clearTimeout(timer);
      timer = null;
      const ids = new Set(snap.items.map((i) => i.id));
      for (const [id, row] of cards) {
        if (!ids.has(id)) { row.remove(); cards.delete(id); }
      }
      for (const item of snap.items) {
        if (cards.has(item.id)) continue; // keep unsent answers and keyboard focus in other cards
        const row = renderItem(item, snap.chat, snap.agent);
        cards.set(item.id, row);
        body.append(row);
      }
      if (opening) return;
      // Measure out of sight, after the original fonts are ready. Later updates keep the chosen side.
      if (!visible) await document.fonts.ready;
      if (closed || request !== revision || opening) return;
      const wanted = Math.min(488, els.approve.querySelector(".sheet-head").offsetHeight + body.scrollHeight);
      if (visible && wanted === height) return;
      height = wanted;
      opening = true; // serialize resizes as well as the first layout
      try {
        const frame = await invoke("approval_layout", { id: showing, width, height });
        if (closed || showing !== id) return;
        layout(frame);
        if (visible) return;
        await invoke("approval_show", { id: showing });
        await new Promise(resolve => requestAnimationFrame(resolve));
        if (closed || showing !== id) return;
        visible = true;
        bubbleEl.classList.add("live");
        if (!reduce.matches) bubbleEl.classList.add("pop");
      } finally {
        if (showing === id) {
          opening = false;
          if (request !== revision && !closed) refreshIfOpen();
        }
      }
    }

    function refreshIfOpen(initial = null) {
      if (closed) return;
      const showing = id;
      void refresh(initial).catch(() => { if (showing === id) close(); });
    }
    function start(next) {
      if (id != null && next.id <= id) return;
      ({ id, width } = next);
      closed = visible = opening = false;
      height = anchor = null;
      clearTimeout(timer);
      timer = null;
      cards.clear();
      body.replaceChildren();
      const note = els.approve.querySelector(".note-line");
      note.classList.remove("show");
      bubbleEl.classList.remove("live", "pop", "closing");
      bubbleEl.style.width = `${width}px`;
      bubbleEl.style.height = "488px";
      stageEl.dataset.side = "above";
      refreshIfOpen(next.snapshot);
    }
    function dismissShowing(e) {
      if (e.payload !== id) return;
      closed = true;
      clearTimeout(timer);
      bubbleEl.classList.remove("live", "pop", "closing");
      hide(id);
    }
    await Promise.all([
      listen("approval-changed", () => refreshIfOpen()),
      listen("approval-anchor", (e) => {
        const [showing, frame] = e.payload;
        if (showing === id && anchor && !closed) layout(frame);
      }),
      listen("approval-close", (e) => { if (e.payload === id) close(); }),
      listen("approval-inline", dismissShowing),
      listen("approval-pointer-left", (e) => { if (e.payload === id) close(); }),
      listen("approval-reopen", (e) => start(e.payload)),
    ]);
    if (window.__LUNA_APPROVAL_START) start(window.__LUNA_APPROVAL_START);
    else {
      // Warm the localized review page and its regular font weights, but never
      // request cards or show anything until the host sends a real opening.
      await Promise.allSettled([500, 600, 700].map(w => document.fonts.load(`${w} 14px Manrope`)));
      await invoke("approval_ready");
    }
  }

  // ---------- helpers ----------
  // Deleting: what's deleted goes up in a little puff of Luna's pixel dust (the puff she
  // makes landing), and the space it took closes up. Resolves once it's gone. (The same in
  // kit.js, for the pages in her bubbles.)
  function poof(el) {
    if (matchMedia("(prefers-reduced-motion: reduce)").matches) return Promise.resolve();
    dust(el);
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
  // just the puff, over where `el` is (for a grid or list that closes its own gap)
  function dust(el) {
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
  }
  // a motion token from chat.css (--enter, --exit, --move), for scripted animations
  const cssVar = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const esc = (s) =>
    String(s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);

  // how long ago, the same way everywhere
  function rel(ms) {
    if (!ms) return "";
    const s = Math.max(0, (Date.now() - ms) / 1000);
    if (s < 60) return "just now";
    if (s < 3600) return `${Math.floor(s / 60)}m ago`;
    if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
    if (s < 86400 * 7) return `${Math.floor(s / 86400)}d ago`;
    return new Date(ms).toLocaleDateString();
  }

  function inline(s) {
    return s
      .replace(/`([^`]+)`/g, "<code>$1</code>")
      .replace(/\*\*([^*]+)\*\*/g, "<b>$1</b>")
      .replace(/(^|[\s(])\*([^*\s][^*]*)\*/g, "$1<i>$2</i>")
      .replace(/(^|[\s(])_([^_\s][^_]*)_/g, "$1<i>$2</i>")
      // a link opens in your browser (web addresses only)
      .replace(/\[([^\]]+)\]\((https?:\/\/[^)\s"]+)\)/g, '<a class="link" href="$2" title="$2">$1</a>')
      .replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, "<u>$1</u>");
  }

  // code in a reply has its own Copy, there when you point at it
  const COPY_BTN = `<button class="copy" title="Copy" aria-label="Copy code"><svg viewBox="0 0 24 24"><rect x="9" y="9" width="11" height="11" rx="2.5"/><path d="M15 9V6.5A2.5 2.5 0 0 0 12.5 4h-6A2.5 2.5 0 0 0 4 6.5v6A2.5 2.5 0 0 0 6.5 15H9"/></svg><svg viewBox="0 0 24 24"><path d="m5 12.5 4.5 4.5L19 7.5"/></svg></button>`;

  // Small, safe markdown: everything is escaped first.
  function md(src) {
    const parts = [];
    const re = /```[^\n]*\n?([\s\S]*?)(```|$)/g;
    let last = 0;
    let m;
    while ((m = re.exec(src))) {
      parts.push({ text: src.slice(last, m.index) });
      parts.push({ code: m[1] });
      last = re.lastIndex;
      if (m[0].length === 0) break;
    }
    parts.push({ text: src.slice(last) });
    let html = "";
    for (const p of parts) {
      if (p.code !== undefined) {
        html += `<pre>${COPY_BTN}<code>${esc(p.code.replace(/\n$/, ""))}</code></pre>`;
        continue;
      }
      const lines = esc(p.text).split("\n");
      let para = [];
      let list = null;
      const flushPara = () => {
        if (para.length) html += `<p>${inline(para.join("<br>"))}</p>`;
        para = [];
      };
      const flushList = () => {
        if (list) html += `<${list.tag}>${list.items.map((i) => `<li>${inline(i)}</li>`).join("")}</${list.tag}>`;
        list = null;
      };
      for (const line of lines) {
        const h = line.match(/^#{1,6}\s+(.*)$/);
        const ul = line.match(/^\s*[-*•]\s+(.*)$/);
        const ol = line.match(/^\s*\d+[.)]\s+(.*)$/);
        if (h) {
          flushPara(); flushList();
          html += `<h4>${inline(h[1])}</h4>`;
        } else if (ul || ol) {
          flushPara();
          const tag = ul ? "ul" : "ol";
          if (!list || list.tag !== tag) { flushList(); list = { tag, items: [] }; }
          list.items.push((ul || ol)[1]);
        } else if (line.trim() === "") {
          flushPara(); flushList();
        } else {
          flushList();
          para.push(line);
        }
      }
      flushPara(); flushList();
    }
    return html;
  }

  // A short note slides out for a moment, then tucks away again: at the bottom of whatever
  // you're looking at (under the chat box, or at the foot of the panel in front).
  function noteLine() {
    const front = [els.widget, els.approve, els.settings].find((s) => !s.hidden) || (els.context.classList.contains("open") ? els.context : null);
    return front ? front.querySelector(".note-line") : els.note;
  }
  function showNote(text, ms = 4000) {
    clearTimeout(noteTimer);
    for (const n of document.querySelectorAll(".note-line.show")) n.classList.remove("show");
    const n = noteLine();
    n.textContent = text;
    n.classList.add("show");
    noteTimer = setTimeout(() => n.classList.remove("show"), ms);
  }

  const shortName = (id) => (id === "claude" ? "Claude" : agentName(id));
  // One way to save, for every setting in Luna: it applies the moment you change it.
  async function saveSettings(patch) {
    try {
      await invoke("save_settings", { settings: patch });
      settings = { ...settings, ...patch };
      return true;
    } catch (e) {
      showNote(`Couldn't save: ${e}`, 5000);
      return false;
    }
  }
  function updateNote() {
    // the project is already named in the header; the input stays one short line
    els.input.placeholder = `Ask ${shortName(sel.agent)}${hasCommands(sel.agent) ? " · / for commands" : ""}`;
    let how;
    if (isCustom(sel.agent)) how = keepsConversations(sel.agent) ? "remembers the conversation" : "one message at a time";
    else if (sel.agent === "pi") how = "runs commands without asking";
    else how = { ask: "asks before commands & edits", acceptEdits: "auto-approves edits", bypass: "allowed to do everything" }[settings.claudePermissionMode] || "";
    els.input.title = `${agentName(sel.agent)} · ${how}`;
  }

  // A plain click anywhere in the chat readies the composer without stealing a
  // text selection or interrupting links, buttons, or an inline answer field.
  const chatControl = 'button, a, input, textarea, select, label, summary, [contenteditable]:not([contenteditable="false"]), [tabindex]';
  contentEl.addEventListener("click", (e) => {
    if (!e.defaultPrevented && !e.target.closest(chatControl) && window.getSelection()?.isCollapsed) {
      els.input.focus({ preventScroll: true });
    }
  });

  const messageCopy = $("message-copy");
  let copyRow = null, copySelection = "", copyTrigger = null;
  function hideMessageCopy(restore = false) {
    if (messageCopy.matches(":popover-open")) messageCopy.hidePopover();
    if (restore) (copyTrigger?.isConnected ? copyTrigger : els.input).focus({ preventScroll: true });
    copyRow = copyTrigger = null;
    copySelection = "";
  }
  els.messages.addEventListener("contextmenu", (e) => {
    const row = e.target.closest("[data-id]");
    if (e.target.closest('input, textarea, select, [contenteditable]') || !itemByRow.get(row)?.text) return;
    e.preventDefault();
    // Capture before focusing the popover or clicking its button can clear the highlight.
    const selection = window.getSelection();
    const range = selection?.rangeCount && !selection.isCollapsed ? selection.getRangeAt(0) : null;
    copySelection = range && els.messages.contains(range.commonAncestorContainer) && range.intersectsNode(row)
      ? selection.toString() : "";
    copyRow = row;
    if (!messageCopy.matches(":popover-open")) {
      const active = document.activeElement;
      copyTrigger = active?.matches(chatControl) ? active : els.input;
    }
    messageCopy.textContent = copySelection ? "Copy selection" : "Copy message";
    if (!messageCopy.matches(":popover-open")) messageCopy.showPopover();
    const bounds = bubbleEl.getBoundingClientRect();
    const { width, height } = messageCopy.getBoundingClientRect();
    const rowRect = row.getBoundingClientRect();
    const x = e.clientX || rowRect.left + 6;
    const y = e.clientY || rowRect.top + 6;
    messageCopy.style.left = `${Math.max(bounds.left + 4, Math.min(x, bounds.right - width - 4, innerWidth - width - 4))}px`;
    messageCopy.style.top = `${Math.max(bounds.top + 4, Math.min(y, bounds.bottom - height - 4, innerHeight - height - 4))}px`;
    messageCopy.focus({ preventScroll: true });
  });
  messageCopy.addEventListener("click", async () => {
    const item = els.messages.contains(copyRow) ? itemByRow.get(copyRow) : null;
    const selected = copySelection;
    hideMessageCopy(true);
    if (!selected && !item) return;
    try {
      await navigator.clipboard.writeText(selected || item.text);
      showNote(selected ? "Copied selection" : "Copied message", 1600);
    } catch {
      showNote("Couldn't copy that", 3000);
    }
  });
  document.addEventListener("pointerdown", (e) => {
    if (!messageCopy.contains(e.target)) hideMessageCopy();
  }, true);
  window.addEventListener("blur", () => hideMessageCopy());
  window.addEventListener("keydown", (e) => {
    if (!messageCopy.matches(":popover-open")) return;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      hideMessageCopy(true);
    } else if (e.key === "Tab") hideMessageCopy(true);
  }, true);

  els.messages.addEventListener("click", (e) => {
    const copy = e.target.closest("pre > .copy");
    if (copy) {
      const code = copy.parentElement.querySelector("code").textContent;
      navigator.clipboard.writeText(code).then(() => {
        copy.classList.add("done");
        copy.title = "Copied";
        clearTimeout(copy._t);
        copy._t = setTimeout(() => ((copy.title = "Copy"), copy.classList.remove("done")), 1400);
      }, () => showNote("Couldn't copy that", 3000));
      return;
    }
    const a = e.target.closest("a.link");
    if (!a) return;
    e.preventDefault();
    invoke("open_link", { url: a.getAttribute("href") }).catch((err) => showNote(String(err), 4000));
  });

  function nearBottom() {
    const m = els.messages;
    return m.scrollHeight - m.scrollTop - m.clientHeight < 80;
  }
  function scrollDown(force) {
    if (force || nearBottom()) els.messages.scrollTop = els.messages.scrollHeight;
  }

  // ---------- rendering messages ----------
  function renderItem(item, chat = chatId, agent = null) {
    // Its buttons answer in the chat the card comes from, not the focused window.
    const el = document.createElement("div");
    el.dataset.id = item.id;
    itemByRow.set(el, item);
    const meta = item.meta || {};
    switch (item.role) {
      case "user":
        el.className = "msg user" + (meta.queued ? " queued" : "");
        el.textContent = item.text;
        // what went with it, and (sent while it worked) that it's waiting its turn
        if (meta.files) {
          const f = document.createElement("div");
          f.className = "msg-files";
          for (const n of meta.files) f.append(fileChip(n));
          el.append(f);
        }
        if (meta.queued) {
          const w = document.createElement("div");
          w.className = "msg-waiting";
          w.textContent = "Sends when this reply is done";
          el.append(w);
        }
        break;
      case "assistant":
        el.className = "msg assistant";
        el.innerHTML = md(item.text);
        break;
      case "tool":
        el.className = "tool" + (meta.failed ? " failed" : "");
        el.innerHTML = `<svg viewBox="0 0 24 24"><path d="M14.7 6.3a4 4 0 0 0-5.4 5.4L3 18l3 3 6.3-6.3a4 4 0 0 0 5.4-5.4l-2.5 2.5-2.4-.6-.6-2.4z"/></svg><span></span>`;
        el.querySelector("span").textContent = item.text;
        el.title = item.text;
        break;
      case "permission": {
        const status = meta.status || "pending";
        el.className = "perm" + (status === "pending" ? "" : " done");
        const [first, ...rest] = item.text.split("\n");
        el.innerHTML = `<div class="perm-title"></div><div class="perm-detail"></div>`;
        const name = agent ?? shortName(sel.agent);
        el.querySelector(".perm-title").textContent = meta.tool ? `${name} wants to use ${meta.tool}${rest.length ? " — " + rest.join(" ") : ""}` : `${name} asks before going ahead`;
        el.querySelector(".perm-detail").textContent = first;
        if (status === "pending") {
          const actions = document.createElement("div");
          actions.className = "perm-actions";
          const mk = (label, decision, cls) => {
            const b = document.createElement("button");
            b.className = "btn " + (cls || "");
            b.textContent = label;
            b.onclick = async () => {
              actions.querySelectorAll("button").forEach((x) => (x.disabled = true));
              try {
                await invoke("answer_permission", { chat, requestId: meta.requestId, decision });
              } catch (e) {
                showNote(String(e));
                actions.querySelectorAll("button").forEach((x) => (x.disabled = false));
              }
            };
            return b;
          };
          actions.append(mk("Allow", "allow", "primary"));
          if (meta.canAlways) actions.append(mk("Always allow this", "always"));
          actions.append(mk("Deny", "deny"));
          el.append(actions);
        } else {
          const r = document.createElement("div");
          r.className = `perm-result ${status}`;
          r.textContent = { allowed: "Allowed", denied: "Denied", expired: "No longer needed" }[status] || status;
          el.append(r);
        }
        break;
      }
      case "question": {
        // the agent asks you something: a choice, yes or no, a few words…
        const status = meta.status || "pending";
        el.className = "perm question" + (status === "pending" ? "" : " done");
        el.innerHTML = `<div class="perm-title"></div>`;
        el.querySelector(".perm-title").textContent = item.text;
        if (meta.message) {
          const m = document.createElement("div");
          m.className = "q-message";
          m.textContent = meta.message;
          el.append(m);
        }
        if (status === "pending") el.append(questionForm(meta, chat));
        else {
          const r = document.createElement("div");
          r.className = `perm-result ${status === "answered" ? "allowed" : "expired"}`;
          r.textContent = { answered: meta.answer || "Answered", skipped: "Skipped", expired: "No longer needed" }[status] || status;
          el.append(r);
        }
        break;
      }
      case "error":
        el.className = "error";
        el.textContent = item.text;
        // an agent you added saying it isn't signed in: the way to sign in, right there
        if (isCustom(sel.agent) && /(log ?in|sign ?in|not (logged|signed)|auth|api[ _-]?key|unauthori[sz]ed|\b401\b|credential)/i.test(item.text)) {
          const b = document.createElement("button");
          b.className = "btn tiny";
          b.textContent = `Sign in to ${agentName(sel.agent)}`;
          b.addEventListener("click", () => setUp(sel.agent, "login"));
          el.append(document.createElement("br"), b);
        }
        break;
      default:
        el.className = "info" + (meta.warn ? " warn" : "");
        el.textContent = item.text;
    }
    if (meta.history) el.classList.add("history");
    return el;
  }

  // A question's fields, and your answer back to the agent. One choice and nothing more to
  // say: a tap is the answer. Otherwise choose and type, then Send (or Skip).
  function questionForm(meta, chat) {
    const fields = meta.fields || [];
    const box = document.createElement("div");
    box.className = "q-form";
    const values = {};
    const controls = () => box.querySelectorAll("button, input, textarea");
    const answer = (a) => {
      controls().forEach((x) => (x.disabled = true));
      invoke("answer_question", { chat, id: meta.questionId, answer: a }).catch((e) => {
        showNote(String(e));
        controls().forEach((x) => (x.disabled = false));
      });
    };
    const quick = fields.length === 1 && ["choice", "yesno"].includes(fields[0].kind);
    let typedIn = false;
    for (const f of fields) {
      const wrap = document.createElement("div");
      wrap.className = "q-field";
      if (f.label && fields.length > 1) {
        const l = document.createElement("div");
        l.className = "q-label";
        l.textContent = f.label;
        wrap.append(l);
      }
      if (["choice", "multi", "yesno"].includes(f.kind)) {
        const opts = f.kind === "yesno" ? [{ value: true, label: "Yes" }, { value: false, label: "No" }] : f.options || [];
        const list = document.createElement("div");
        list.className = "q-opts" + (f.kind === "yesno" ? " row" : "");
        for (const o of opts) {
          const b = document.createElement("button");
          b.className = "q-opt";
          b.setAttribute("aria-pressed", "false");
          b.innerHTML = "<span></span><small></small>";
          b.firstChild.textContent = o.label || String(o.value);
          b.lastChild.textContent = o.detail || "";
          if (o.value === f.value) b.setAttribute("aria-pressed", "true");
          b.addEventListener("click", () => {
            if (quick) return answer({ [f.key]: o.value });
            const on = b.getAttribute("aria-pressed") !== "true";
            if (f.kind !== "multi") list.querySelectorAll(".q-opt").forEach((x) => x.setAttribute("aria-pressed", "false"));
            b.setAttribute("aria-pressed", String(f.kind === "multi" ? on : true));
            const chosen = opts.filter((_, i) => list.children[i].getAttribute("aria-pressed") === "true").map((x) => x.value);
            values[f.key] = f.kind === "multi" ? chosen : chosen[0];
          });
          list.append(b);
        }
        wrap.append(list);
        if (f.value !== undefined && f.value !== null) values[f.key] = f.value;
      }
      if (["text", "long", "number"].includes(f.kind) || f.other) {
        const t = document.createElement(f.kind === "long" ? "textarea" : "input");
        if (f.kind !== "long") t.type = f.kind === "number" ? "number" : "text";
        t.className = "q-text";
        t.placeholder = f.placeholder || (f.other ? "Or in your own words" : "");
        if (typeof f.value === "string" || typeof f.value === "number") {
          t.value = f.value;
          values[f.key] = f.value;
        }
        t.addEventListener("input", () => {
          // your own words stand in for a choice
          if (f.other) wrap.querySelectorAll(".q-opt").forEach((x) => x.setAttribute("aria-pressed", "false"));
          values[f.key] = t.value;
        });
        if (f.kind !== "long") t.addEventListener("keydown", (e) => e.key === "Enter" && (e.preventDefault(), answer(values)));
        wrap.append(t);
        typedIn = true;
      }
      if (f.kind === "link") {
        const b = document.createElement("button");
        b.className = "btn primary";
        b.textContent = "Open";
        b.title = f.url || "";
        b.addEventListener("click", () => answer({}));
        wrap.append(b);
      }
      box.append(wrap);
    }
    const actions = document.createElement("div");
    actions.className = "perm-actions";
    if (!quick || typedIn) {
      const send = document.createElement("button");
      send.className = "btn primary";
      send.textContent = "Send";
      send.addEventListener("click", () => answer(values));
      if (!fields.every((f) => f.kind === "link")) actions.append(send);
    }
    const skip = document.createElement("button");
    skip.className = "btn";
    skip.textContent = "Skip";
    skip.addEventListener("click", () => answer(null));
    actions.append(skip);
    box.append(actions);
    return box;
  }


  function renderAll(list) {
    hideMessageCopy();
    items = new Map(list.map((i) => [i.id, i]));
    els.messages.innerHTML = "";
    for (const item of list) els.messages.append(renderItem(item));
    renderTyping();
    scrollDown(true);
  }

  function upsertItem(item) {
    const stick = nearBottom();
    items.set(item.id, item);
    const existing = els.messages.querySelector(`[data-id="${item.id}"]`);
    if (existing && item.role === "assistant" && existing.classList.contains("assistant")) {
      // a reply streaming in: just the words change, nothing re-animates or flickers
      itemByRow.set(existing, item);
      existing.innerHTML = md(item.text);
    } else if (existing) {
      const el = renderItem(item);
      el.classList.add("no-anim"); // it's already on screen: no second entrance
      existing.replaceWith(el);
    } else {
      const el = renderItem(item);
      const typing = els.messages.querySelector(".typing");
      if (typing) typing.before(el);
      else els.messages.append(el);
    }
    renderTyping();
    // something waiting for your answer always comes into view
    if (stick || (!existing && (item.role === "question" || item.role === "permission"))) scrollDown(true);
  }

  function renderTyping() {
    const existing = els.messages.querySelector(".typing");
    // the typing dots are always last: the message before them is the latest one
    const lastEl = existing ? existing.previousElementSibling : els.messages.lastElementChild;
    const lastIsStreaming = lastEl && lastEl.classList.contains("assistant");
    const show = busy && !waiting && !lastIsStreaming;
    if (show && !existing) {
      const t = document.createElement("div");
      t.className = "typing";
      t.innerHTML = "<i></i><i></i><i></i>";
      els.messages.append(t);
      scrollDown(true);
    } else if (!show && existing) {
      existing.remove();
    }
  }

  function renderStatus() {
    for (const r of document.querySelectorAll('input[name="perm"]')) r.disabled = busy;
    // Only say something when there's something to know.
    let text = "";
    let cls = "";
    if (waiting) { text = "Waiting for you"; cls = "ask"; }
    else if (busy) text = "Working";
    els.status.textContent = text;
    els.status.className = "status " + cls;
    sendButton();
    renderTyping();
  }
  // Send, or (working, with nothing typed) Stop: while it works you can still send
  const somethingToSend = () => !!els.input.value.trim() || attached.length > 0;
  function sendButton() {
    const stop = busy && !somethingToSend();
    if (els.send.dataset.icon !== String(stop)) {
      els.send.dataset.icon = String(stop);
      els.send.innerHTML = stop
        ? '<svg viewBox="0 0 24 24"><rect x="7" y="7" width="10" height="10" rx="2"/></svg>'
        : '<svg viewBox="0 0 24 24"><path d="M12 19V5M6 11l6-6 6 6"/></svg>';
    }
    els.send.classList.toggle("stop", stop);
    els.send.title = stop ? "Stop" : busy ? "Send (it goes when it can)" : "Send (Enter)";
    els.send.setAttribute("aria-label", stop ? "Stop" : "Send");
    els.send.classList.toggle("idle", !busy && !somethingToSend());
  }

  // ---------- pickers ----------
  // `detail`: a second, quieter line in Luna's list (a project's folder, a worktree's branch)
  function option(value, label, detail, isPath) {
    const o = document.createElement("option");
    o.value = value;
    o.textContent = label;
    if (detail) o.dataset.detail = detail;
    if (isPath) o.dataset.path = "1";
    return o;
  }

  function renderSummary() {
    const p = projects.find((x) => x.path === sel.project);
    const w = worktrees.find((x) => x.path === sel.worktree);
    const c = conversations.find((x) => x.id === sel.conversation);
    if (!sel.project) {
      els.summaryText.textContent = "Choose a project";
      return;
    }
    const projectName = p ? p.name : lastPart(sel.project);
    const name = shortName(sel.agent);
    const conv = sel.conversation ? (c ? c.title : "Current Conversation") : "New Conversation";
    // the worktree too, so you always know which copy of the project she's working in
    const wt = w && w.name !== projectName ? ` · ${esc(w.name)}` : "";
    els.summaryText.innerHTML = `<b>${esc(name)}</b> · ${esc(projectName)}${wt}`;
    els.summary.title = `${agentName(sel.agent)} › ${projectName} › ${w ? w.name : ""} › ${conv}`;
  }

  function renderProjects() {
    els.project.innerHTML = "";
    const hasCurrent = projects.some((p) => p.path === sel.project);
    if (!hasCurrent) {
      const placeholder = option("", projects.length ? "Choose a project" : "No projects yet. Add one below");
      placeholder.disabled = true;
      placeholder.hidden = projects.length > 0;
      els.project.append(placeholder);
    }
    for (const p of projects) {
      const o = option(p.path, p.name, p.path, true);
      o.dataset.deletable = "1";
      els.project.append(o);
    }
    els.project.value = hasCurrent ? sel.project : "";
  }

  function renderWorktrees() {
    els.worktree.innerHTML = "";
    for (const w of worktrees) {
      // its branch, or (if that's just its name) its folder
      const branched = w.branch && w.branch !== w.name;
      els.worktree.append(option(w.path, w.isMain ? `${w.name} (main folder)` : w.name, branched ? `Branch ${w.branch}` : w.path, !branched));
    }
    els.worktree.value = sel.worktree;
  }

  const agentName = (id) => (agents.find((a) => a.id === id) || {}).name || (id === "pi" ? "Pi" : id === "claude" ? "Claude Code" : "Agent");
  const isCustom = (id) => String(id || "").startsWith("custom:");
  // Pi, Claude Code and Codex keep conversations you can come back to; most others don't
  const keepsConversations = (id) => !isCustom(id) || !!(agents.find((a) => a.id === id) || {}).conversations;

  function renderAgents() {
    els.agent.innerHTML = "";
    const list = agents.length ? agents : [{ id: "pi", name: "Pi", available: true }, { id: "claude", name: "Claude Code", available: true }];
    for (const a of list) {
      const b = document.createElement("button");
      b.dataset.agent = a.id;
      b.setAttribute("role", "radio");
      b.textContent = a.name;
      b.disabled = !a.available;
      b.title = a.available ? a.path || "" : isCustom(a.id) ? `${a.name} isn't installed yet · Settings › Your agents` : `Luna can't find ${a.name} · set where it is in Settings › Agents`;
      b.setAttribute("aria-checked", String(a.id === sel.agent));
      els.agent.append(b);
    }
    $("conversation-row").hidden = !keepsConversations(sel.agent);
    // how much Claude Code may do: right where you choose it
    $("claude-perm").hidden = sel.agent !== "claude";
    // changing it restarts Claude Code, so not while it's answering
    for (const r of document.querySelectorAll('input[name="perm"]')) {
      r.checked = r.value === (settings.claudePermissionMode || "ask");
      r.disabled = busy;
    }
  }
  for (const r of document.querySelectorAll('input[name="perm"]')) {
    r.addEventListener("change", async () => {
      if (await saveSettings({ claudePermissionMode: r.value })) updateNote();
      else renderAgents(); // not saved: back to the one that is
    });
  }

  function renderConversations() {
    els.conversation.innerHTML = "";
    els.conversation.append(option("", "New Conversation"));
    const canDelete = !!(agents.find((a) => a.id === sel.agent) || {}).canDelete;
    for (const c of conversations) {
      const o = option(c.id, c.title, rel(c.updatedMs) + (c.recent ? " · recently active" : ""));
      if (canDelete) o.dataset.deletable = "1";
      els.conversation.append(o);
    }
    if (sel.conversation && !conversations.some((c) => c.id === sel.conversation)) {
      els.conversation.append(option(sel.conversation, "Current Conversation"));
    }
    els.conversation.value = sel.conversation;
    renderSummary();
    renderOpenChats();
  }

  // ---------- open chats ----------
  // Removal unlists a chat; if it was selected, a blank conversation takes its place.
  const openTitles = new Map();
  const titleKey = ({ agent, worktree, conversation } = {}) => JSON.stringify([agent, worktree, conversation]);
  const chatTitle = (chat) => openTitles.get(titleKey(chat.selection)) || chat.title;

  let titleRequest = 0;
  async function refreshOpenTitles() {
    const request = ++titleRequest;
    if (!openChats.some(({ selection: s }) => s?.conversation && (s.agent === "pi" || s.agent === "claude"))) return;
    const titles = await invoke("open_chat_titles").catch(() => null);
    if (request !== titleRequest || !Array.isArray(titles)) return;
    const visible = new Set(openChats.map((chat) => titleKey(chat.selection)));
    for (const { selection, title } of titles) {
      const key = titleKey(selection);
      if (title && visible.has(key)) openTitles.set(key, title);
    }
    // Don't rebuild the picker just because a title arrived: preserve row focus.
    const byId = new Map(openChats.map((chat) => [String(chat.id), chat]));
    for (const row of $("open-chats").children) {
      const chat = byId.get(row.dataset.chat);
      if (!chat) continue;
      const title = chatTitle(chat);
      const name = row.querySelector(".bubble-name > span");
      if (name.textContent !== title) name.textContent = title;
      row.querySelector(".icon-btn")?.setAttribute("aria-label", `Remove ${title} from Open chats`);
    }
  }
  function renderOpenChats() {
    const ul = $("open-chats");
    const openKeys = new Set(openChats.map((chat) => titleKey(chat.selection)));
    for (const key of openTitles.keys()) if (!openKeys.has(key)) openTitles.delete(key);
    // something for you in a listed chat you're not in: a small dot on the chip
    els.summary.classList.toggle("attn", openChats.some((c) => c.id !== chatId && (c.unread || c.waitingForYou)));
    const rows = repliesOnly ? openChats.filter((c) => c.unread) : openChats;
    const empty = $("open-chats-empty");
    empty.hidden = rows.length > 0 || !$("reply-status").hidden;
    empty.textContent = repliesOnly ? "No unread replies" : "No open chats yet";
    ul.replaceChildren();
    for (const c of rows) {
      const here = c.id === chatId;
      const li = document.createElement("li");
      li.dataset.chat = c.id;
      li.className = "open-chat" + (here ? " current" : "");
      const pick = document.createElement("button");
      pick.className = "open-chat-pick";
      pick.innerHTML = '<span class="bubble-name"><span></span><small></small></span><span class="chat-state"></span>';
      pick.querySelector(".bubble-name > span").textContent = chatTitle(c);
      const s = c.selection || {};
      const where = projects.find((p) => p.path === s.project);
      pick.querySelector("small").textContent = `${c.agentName} · ${where ? where.name : lastPart(s.worktree || "")}`;
      const [state, label] = c.waitingForYou ? ["ask", "Needs you"] : c.busy ? ["working", "Working"] : c.unread ? ["unread", "New reply"] : ["", ""];
      const st = pick.querySelector(".chat-state");
      st.className = "chat-state " + state;
      st.textContent = label;
      if (here) pick.setAttribute("aria-current", "true");
      pick.addEventListener("click", async () => {
        const reply = repliesOnly;
        if (await switchChat(c.id, reply)) {
          if (reply) els.input.focus({ preventScroll: true });
        } else if (reply && repliesOnly) showReplyError();
      });
      li.append(pick);
      if (repliesOnly) {
        ul.append(li);
        continue;
      }
      const x = document.createElement("button");
      x.className = "icon-btn danger";
      x.title = "Remove from Open chats";
      x.setAttribute("aria-label", `Remove ${chatTitle(c)} from Open chats`);
      x.innerHTML = '<svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6 6 18"/></svg>';
      x.addEventListener("click", async () => {
        try {
          const snap = await invoke("close_chat", { chat: c.id });
          if (snap.chat != null && snap.chat !== chatId) await useSnapshot(snap);
          else if (snap.chats) {
            openChats = snap.chats;
            renderOpenChats();
          }
        } catch (e) {
          showNote(String(e), 4000);
        }
      });
      li.append(x);
      ul.append(li);
    }
  }
  async function switchChat(id, notice = false, request = panelRequest, handoff = false) {
    try {
      const snap = await invoke("show_chat", notice ? { chat: id, notice, showing: showingNow } : { chat: id });
      if (request !== panelRequest) return false;
      if (snap.chat !== chatId) await useSnapshot(snap, handoff);
      if (request !== panelRequest) return false;
    } catch (e) {
      if (!notice) showNote(String(e), 4000);
      return false;
    }
    setPicker(false);
    return true;
  }

  function showReplyError() {
    const line = $("reply-status");
    line.textContent = "That chat is no longer available.";
    line.hidden = false;
    renderOpenChats();
  }
  const pendingIn = (list) => (list || []).some((i) => (i.role === "permission" || i.role === "question") && i.meta && i.meta.status === "pending");
  // a chat put on screen (switched to, or started): its words, and where it is in the pickers
  async function useSnapshot(snap, handoff = false) {
    const before = sel;
    if (chatId !== snap.chat) {
      keepDraft(chatId, { text: els.input.value, files: attached });
      chatId = snap.chat;
      const draft = drafts.get(chatId);
      els.input.value = draft?.text || "";
      setAttached(draft?.files || []);
      autosize();
      hideCommands();
    }
    if (snap.chats) openChats = snap.chats;
    sel = snap.selection;
    busy = snap.busy;
    waiting = pendingIn(snap.items);
    renderAll(snap.items || []);
    renderStatus();
    if (before.project !== sel.project || before.worktree !== sel.worktree || before.agent !== sel.agent) {
      const where = showWhere();
      // Picker metadata is not needed to show or answer the inline card.
      if (handoff) void where.catch(() => {});
      else await where;
    } else renderConversations();
    updateNote();
    reportChatView();
  }
  // the pickers show the project, worktree, agent and conversation of the chat on screen
  async function showWhere() {
    renderProjects();
    if (!(await loadWorktrees())) return;
    if (sel.worktree && !worktrees.some((w) => w.path === sel.worktree)) {
      worktrees.push({ path: sel.worktree, name: lastPart(sel.worktree) });
      renderWorktrees();
    }
    els.worktree.value = sel.worktree;
    renderAgents();
    await loadConversations();
    renderAgentSetup();
  }

  // "Keep" and the thing to confirm, the same in every inline question in Luna
  // "Keep" and the thing to do ("Sign out"; a delete is red: `danger`)
  function confirmButtons(yes, danger = false) {
    const keep = document.createElement("button");
    keep.className = "btn tiny";
    keep.textContent = "Keep";
    const ok = document.createElement("button");
    ok.className = danger ? "btn tiny danger sure" : "btn tiny";
    ok.textContent = yes;
    return [keep, ok];
  }
  const TRASH = '<svg viewBox="0 0 24 24"><path d="M5 7h14"/><path d="M10 7V5h4v2"/><path d="M7 7l1 12h8l1-12"/></svg>';
  // Delete a conversation (to the Recycle Bin), from its dropdown. True when it's gone,
  // otherwise why not.
  async function deleteConversation(id) {
    try {
      await invoke("delete_conversation", { agent: sel.agent, cwd: sel.worktree, id });
    } catch (err) {
      return String(err);
    }
    conversations = conversations.filter((c) => c.id !== id);
    const o = [...els.conversation.options].find((x) => x.value === id);
    if (sel.conversation === id) {
      // it was the open one: on to a new conversation
      setTimeout(() => {
        applySelection({ ...sel, conversation: "" }).catch((e) => showNote(String(e), 4000));
      }, 240);
    } else if (o) setTimeout(() => o.remove(), 240);
    return true;
  }

  async function loadProjects() {
    try {
      const res = await invoke("get_projects");
      projects = res.projects;
    } catch (e) {
      projects = [];
    }
    renderProjects();
  }

  let worktreeRequest = 0;
  async function loadWorktrees() {
    const request = ++worktreeRequest;
    const project = sel.project;
    const next = project ? await invoke("get_worktrees", { path: project }) : [];
    if (request !== worktreeRequest || sel.project !== project) return false;
    worktrees = next;
    renderWorktrees();
    return true;
  }

  async function loadConversations() {
    const { agent, worktree: cwd } = sel;
    const list = cwd ? await invoke("list_conversations", { agent, cwd }) : [];
    if (sel.agent !== agent || sel.worktree !== cwd) return;
    conversations = list;
    // ACP titles come from the agent when its list is already requested. Remember
    // them while the chats stay open; don't start other agents to look up names.
    if (agent !== "pi" && agent !== "claude") {
      const listed = new Map(list.map(({ id, title }) => [id, title]));
      for (const { selection } of openChats) {
        if (selection?.agent !== agent || selection.worktree !== cwd) continue;
        const title = listed.get(selection.conversation);
        if (title) openTitles.set(titleKey(selection), title);
      }
    }
    renderConversations();
  }

  async function applySelection(selection = sel, resume = false) {
    renderAgents();
    renderSummary();
    const snap = await invoke("select", resume ? { selection, resume } : { selection });
    // (already on screen, if its "reset" came first)
    if (snap.chat == null || snap.chat !== chatId) await useSnapshot(snap);
    else sel = snap.selection;
    updateNote();
    renderAgentSetup();
  }

  els.project.addEventListener("change", async () => {
    sel.project = els.project.value;
    const request = worktreeRequest + 1;
    if (!(await loadWorktrees())) return;
    sel.worktree = worktrees[0] ? worktrees[0].path : "";
    renderWorktrees();
    sel.conversation = "";
    const selection = { ...sel };
    await loadConversations();
    if (request !== worktreeRequest || sel.project !== selection.project || sel.worktree !== selection.worktree || sel.agent !== selection.agent || sel.conversation !== selection.conversation) return;
    await applySelection(selection);
  });
  els.worktree.addEventListener("change", async () => {
    sel.worktree = els.worktree.value;
    sel.conversation = "";
    await loadConversations();
    await applySelection();
  });
  els.agent.addEventListener("click", async (e) => {
    const b = e.target.closest("button");
    if (!b || b.disabled || b.dataset.agent === sel.agent) return;
    try {
      await applySelection({ ...sel, agent: b.dataset.agent, conversation: "" }, true);
    } catch (e) {
      showNote(String(e), 4000);
    }
  });
  async function enterConversation(selection) {
    try {
      await applySelection(selection);
      setPicker(false);
    } catch (e) {
      renderConversations();
      showNote(String(e), 4000);
    }
  }
  els.conversation.addEventListener("change", () =>
    enterConversation({ ...sel, conversation: els.conversation.value }));
  // ---------- every conversation, from the Conversation list ----------
  // Its search looks everywhere as you type: this folder's by title or by what was said, and
  // every other agent's and project's below (Pi's and Claude Code's by what was said, the
  // agents you added by title). Picking one opens it where it lives.
  // the words you looked for, picked out (safely: everything else is plain text)
  function marked(text, words) {
    const span = document.createElement("span");
    const re = words.length ? new RegExp(`(${words.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")).join("|")})`, "gi") : null;
    for (const part of re ? text.split(re) : [text]) {
      if (!part) continue;
      if (re && words.some((w) => w.toLowerCase() === part.toLowerCase())) {
        const m = document.createElement("mark");
        m.textContent = part;
        span.append(m);
      } else span.append(part);
    }
    return span;
  }
  // a path's last part: a file's name, a folder's name
  const lastPart = (p) => p.split(/[\\/]/).filter(Boolean).pop() || p;
  const pathKey = (p) => p.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
  const samePath = (a, b) => pathKey(a) === pathKey(b);
  // open a result: its agent, the project it's in (or its folder), its worktree, itself
  async function openFound(f) {
    const cwd = pathKey(f.cwd);
    const project = projects.find((p) => cwd === pathKey(p.path) || cwd.startsWith(pathKey(p.path) + "/"));
    return enterConversation({
      ...sel, agent: f.agent, project: project ? project.path : f.cwd,
      worktree: f.cwd, conversation: f.id,
    });
  }

  // the Conversation list's finds from everywhere: matches here (by what was said), and the rest
  async function findEverywhere(q) {
    const list = await invoke("search_conversations", { query: q });
    const words = q.split(/\s+/).filter(Boolean);
    const here = (f) => f.agent === sel.agent && samePath(f.cwd, sel.worktree || "");
    return {
      also: list.filter(here).map((f) => ({ value: f.id, said: f.snippet ? marked(f.snippet, words) : null })),
      rows: list.filter((f) => !here(f)).map((f) => ({
        label: marked(f.title, words),
        detail: [agentName(f.agent), lastPart(f.cwd), rel(f.updatedMs)].filter(Boolean).join(" · "),
        said: f.snippet ? marked(f.snippet, words) : null,
        title: f.cwd,
        pick: () => openFound(f),
      })),
    };
  }

  // The picker opens the same way however it's asked for (its chip, Send with no
  // project yet, the very first time), with everything in it up to date.
  const pickerOpen = () => els.context.classList.contains("open");
  function setPicker(open, { still, replies = false } = {}) {
    repliesOnly = open && replies;
    els.context.classList.toggle("open", open);
    els.context.classList.toggle("replies-only", repliesOnly);
    const title = repliesOnly ? "Unread replies" : "Chat with";
    $("picker-title").textContent = title;
    els.context.setAttribute("aria-label", title);
    $("open-chats-title").hidden = repliesOnly;
    $("reply-status").hidden = true;
    $("open-chats").setAttribute("aria-label", repliesOnly ? title : "Open chats");
    els.summary.setAttribute("aria-expanded", String(open));
    renderOpenChats();
    if (open) void refreshOpenTitles();
    if (open && !repliesOnly) loadConversations();
    if (!still) {
      retarget();
      reportChatView();
    }
  }
  els.summary.addEventListener("click", () => setPicker(!pickerOpen()));

  // ---------- "/": everything the agent can do ----------
  // Type "/" for what the agent you're talking to offers, as it describes it: its skills and
  // commands, and its settings (/model, /thinking, /mode…) with their choices. A setting
  // shows its choices; anything else is filled in for you to finish. The agent carries it
  // out the way it does in its own terminal.
  const cmdList = $("cmd-list");
  let commands = null; // for the current selection
  let commandsKey = "";
  let cmdActive = 0;
  let cmdShown = [];
  const hasCommands = (id) => !isCustom(id) || !!(agents.find((a) => a.id === id) || {}).commands;
  async function loadCommands() {
    const key = `${sel.agent}|${sel.worktree}`;
    if (commands && commandsKey === key) return;
    commandsKey = key;
    commands = null;
    delete cmdList.dataset.error;
    try {
      commands = await invoke("list_commands");
    } catch (e) {
      commands = [];
      cmdList.dataset.error = String(e);
    }
  }
  // what's typed: "/na" (looking for a command) or "/name …" (its choices, or its words)
  function typed() {
    const m = els.input.value.match(/^\/(\S*)(\s+([\s\S]*))?$/);
    return m && { name: m[1].toLowerCase(), more: !!m[2], rest: (m[3] || "").toLowerCase() };
  }
  async function updateCommands() {
    const t = typed();
    if (!t || (t.more && !t.name)) return hideCommands();
    if (!hasCommands(sel.agent)) return t.more ? hideCommands() : showCommandNote(`${agentName(sel.agent)} takes one message at a time, so it has no commands here`);
    if (!commands || commandsKey !== `${sel.agent}|${sel.worktree}`) {
      showCommandNote(`Looking up ${shortName(sel.agent)}'s commands…`);
      await loadCommands();
      return typed() ? updateCommands() : hideCommands(); // you may have typed on meanwhile
    }
    if (t.more) return showChoices(t);
    // the agent's own order, with names that start with what you typed first
    const list = commands.filter((c) => c.name.toLowerCase().includes(t.name)).sort((a, b) => b.name.toLowerCase().startsWith(t.name) - a.name.toLowerCase().startsWith(t.name));
    if (!list.length) return showCommandNote(commands.length ? "No match" : cmdList.dataset.error || `${agentName(sel.agent)} has no commands yet`);
    fillCommands(list.map((c) => ({ title: `/${c.name}`, sub: describe(c), cmd: c })));
  }
  // a command's quieter line: what it does, and (a setting) what it's on now
  function describe(c) {
    const now = c.choices && (c.choices.find((o) => o.value === c.current) || {}).name;
    return [c.description, now ? `now ${now}` : ""].filter(Boolean).join(" · ");
  }
  // "/name …": a setting's choices (the one in use first), or what the command takes
  function showChoices(t) {
    const c = commands.find((x) => x.name.toLowerCase() === t.name);
    if (!c || !c.choices) return c && c.hint && !t.rest ? showCommandNote(c.hint) : hideCommands();
    const words = t.rest.split(/\s+/).filter(Boolean);
    const list = c.choices
      .filter((o) => words.every((w) => `${o.name} ${o.value} ${o.detail || ""}`.toLowerCase().includes(w)))
      .sort((a, b) => (b.value === c.current) - (a.value === c.current));
    if (!list.length) return showCommandNote("No match · Enter sends it as typed");
    fillCommands(list.map((o) => ({ title: o.name || o.value, sub: [o.detail, o.value === c.current ? "in use" : ""].filter(Boolean).join(" · "), send: `/${c.name} ${o.value}` })));
  }
  // one row per choice: what it is, and a quieter line about it
  function fillCommands(rows) {
    cmdShown = rows;
    cmdActive = 0;
    cmdList.innerHTML = "";
    // a long list: how many, and that typing narrows it
    if (rows.length > 7) cmdList.append(Object.assign(document.createElement("div"), { className: "count", textContent: `${rows.length} to choose from · type to narrow` }));
    rows.forEach((r, i) => {
      const d = document.createElement("div");
      d.className = "opt" + (i === 0 ? " active" : "");
      d.setAttribute("role", "option");
      d.innerHTML = "<b></b><span></span>";
      d.querySelector("b").textContent = r.title;
      d.querySelector("span").textContent = r.sub || "";
      d.addEventListener("pointermove", () => setCmdActive(i));
      d.addEventListener("mousedown", (e) => {
        e.preventDefault(); // keep the text box focused
        chooseCommand(i);
      });
      cmdList.append(d);
    });
    cmdList.hidden = false;
  }
  function showCommandNote(text) {
    cmdList.innerHTML = "";
    const n = document.createElement("div");
    n.className = "note";
    n.textContent = text;
    cmdList.append(n);
    cmdShown = [];
    cmdList.hidden = false;
  }
  function hideCommands() {
    if (!cmdList.hidden) cmdList.hidden = true;
    cmdShown = [];
  }
  function setCmdActive(i) {
    const opts = cmdList.querySelectorAll(".opt");
    if (!opts.length) return;
    cmdActive = (i + opts.length) % opts.length;
    opts.forEach((o, j) => o.classList.toggle("active", j === cmdActive));
    opts[cmdActive].scrollIntoView({ block: "nearest" });
  }
  function chooseCommand(i) {
    const row = cmdShown[i];
    if (!row) return;
    if (row.send) {
      // a choice: it goes to the agent straight away
      els.input.value = row.send;
      hideCommands();
      return send();
    }
    els.input.value = `/${row.cmd.name} `;
    autosize();
    els.input.focus({ preventScroll: true });
    updateCommands(); // its choices, or what it takes
  }
  els.input.addEventListener("input", updateCommands);
  els.input.addEventListener(
    "keydown",
    (e) => {
      if (cmdList.hidden || !cmdShown.length) {
        if (e.key === "Escape" && !cmdList.hidden) {
          hideCommands();
          e.preventDefault();
          e.stopImmediatePropagation();
        }
        return;
      }
      if (e.key === "ArrowDown" || e.key === "ArrowUp") setCmdActive(cmdActive + (e.key === "ArrowDown" ? 1 : -1));
      else if (e.key === "Enter" || e.key === "Tab") chooseCommand(cmdActive);
      else if (e.key === "Escape") hideCommands();
      else return;
      e.preventDefault();
      e.stopImmediatePropagation();
    },
    true
  );

  // ---------- sending ----------
  // a copy of the box, out of sight, that's measured instead of it: the box itself is never
  // collapsed to measure it, so nothing around it moves while you type
  const measure = els.input.cloneNode();
  measure.removeAttribute("id");
  measure.tabIndex = -1;
  measure.setAttribute("aria-hidden", "true");
  Object.assign(measure.style, { position: "absolute", visibility: "hidden", pointerEvents: "none", height: "0", minHeight: "0", top: "0", left: "0" });
  els.input.after(measure);
  function autosize() {
    // the box growing takes room from the messages: if you were at the end, stay there
    measure.style.width = `${els.input.clientWidth}px`;
    measure.value = els.input.value || " ";
    const h = `${Math.min(120, measure.scrollHeight)}px`;
    if (h !== els.input.style.height) {
      const stick = nearBottom();
      els.input.style.height = h;
      if (stick) scrollDown(true);
    }
    edgeFade();
    sendButton();
  }
  // a long message scrolled in its box: its top line fades rather than being sliced through
  const edgeFade = () => els.input.classList.toggle("scrolled", els.input.scrollTop > 0);
  els.input.addEventListener("scroll", edgeFade);
  els.input.addEventListener("input", autosize);
  els.input.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      send();
    }
  });
  els.send.addEventListener("click", () => (busy && !somethingToSend() ? invoke("stop_agent", { chat: chatId }) : send()));

  async function send() {
    const text = els.input.value;
    if (!somethingToSend()) return;
    if (freshChatDiscovering) return setPicker(true);
    if (!sel.worktree) {
      setPicker(true);
      showNote("Pick a project first");
      return;
    }
    const files = attached.map(({ name, path, mime, data }) => ({ name, path, mime, data }));
    els.input.value = "";
    setAttached([]);
    autosize();
    if (pickerOpen() && projects.length) setPicker(false);
    // a command may change what the agent offers (or what its settings are on)
    if (text.startsWith("/")) commands = null;
    try {
      await invoke("send_message", { chat: chatId, text, files });
    } catch (e) {
      showNote(String(e), 6000);
    }
  }

  // ---------- what goes with a message ----------
  // Paste a picture, or drop files on the chat (or on Luna): they wait above the box, and go
  // with your next message the way the agent takes them.
  let attached = []; // { name, path?, mime?, data? (base64), thumb? }
  function keepDraft(chat, draft) {
    if (draft.text || draft.files.length) drafts.set(chat, draft);
    else drafts.delete(chat);
  }
  function updateFiles(chat, change) {
    if (chat === chatId) {
      setAttached(change(attached));
    } else {
      const draft = drafts.get(chat) || { text: "", files: [] };
      keepDraft(chat, { ...draft, files: change(draft.files) });
    }
  }
  const FILE_ICON = '<svg viewBox="0 0 24 24"><path d="M6 3.5h8l4 4V20a.5.5 0 0 1-.5.5h-11A.5.5 0 0 1 6 20Z"/><path d="M14 3.5V8h4"/></svg>';
  function fileChip(name, thumb) {
    const c = document.createElement("span");
    c.className = "file-chip";
    c.innerHTML = thumb ? `<img alt="">` : FILE_ICON;
    if (thumb) c.firstChild.src = thumb;
    const n = document.createElement("span");
    n.textContent = name;
    c.append(n);
    c.title = name;
    return c;
  }
  function setAttached(list) {
    attached = list;
    const box = $("attachments");
    box.replaceChildren();
    const owner = chatId;
    attached.forEach((a) => {
      const chip = fileChip(a.name, a.thumb);
      const x = document.createElement("button");
      x.className = "icon-btn danger";
      x.setAttribute("aria-label", `Remove ${a.name}`);
      x.innerHTML = '<svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6 6 18"/></svg>';
      x.addEventListener("click", () => poof(chip).then(() => updateFiles(owner, (files) => files.filter((file) => file !== a))));
      chip.append(x);
      box.append(chip);
    });
    box.hidden = !attached.length;
    sendButton();
    retarget();
  }
  function attachPaths(paths, owner = chatId) {
    if (!paths?.length) return;
    updateFiles(owner, (files) => files.concat(paths.filter((p) => !files.some((a) => a.path === p))
      .map((p) => ({ name: lastPart(p), path: p }))));
    if (owner === chatId && chatInFront() && !pickerOpen()) els.input.focus({ preventScroll: true });
  }
  // a picture you paste (a screenshot, say) goes as itself
  els.input.addEventListener("paste", (e) => {
    const pics = [...(e.clipboardData ? e.clipboardData.items : [])].filter((i) => i.kind === "file" && i.type.startsWith("image/")).map((i) => i.getAsFile()).filter(Boolean);
    if (!pics.length) return;
    e.preventDefault();
    const owner = chatId;
    for (const f of pics) {
      const r = new FileReader();
      r.onload = () => {
        const url = String(r.result);
        updateFiles(owner, (files) => files.concat({ name: f.name && f.name !== "image.png" ? f.name : "Pasted picture", mime: f.type, data: url.slice(url.indexOf(",") + 1), thumb: url }));
      };
      r.readAsDataURL(f);
    }
  });
  // files dropped on the chat (Windows gives their paths); the bubble shows it's ready for them
  const chatInFront = () => els.widget.hidden && els.settings.hidden && els.approve.hidden;
  listen("tauri://drag-enter", () => chatInFront() && bubbleEl.classList.add("drop-ready"));
  listen("tauri://drag-leave", () => bubbleEl.classList.remove("drop-ready"));
  listen("tauri://drag-drop", async (e) => {
    bubbleEl.classList.remove("drop-ready");
    if (!chatInFront()) return showNote("Drop files on the chat");
    if (freshChatDiscovering) await chatStartup;
    attachPaths((e.payload || {}).paths);
  });
  // Files dropped on Luna belong to the selected chat, not the empty startup placeholder.
  const takeDropped = async () => {
    if (chatStartup && await emptyChat) await chatStartup;
    const owner = chatId;
    return invoke("take_dropped").then((paths) => attachPaths(paths, owner), () => {});
  };
  listen("dropped", takeDropped);

  // ---------- events from the backend ----------
  let convRefresh = null;
  // Streamed text arrives as small deltas; redraw each bubble at most once per frame.
  const pendingRender = new Set();
  let frameRequested = false;
  function scheduleRender(id) {
    pendingRender.add(id);
    if (frameRequested) return;
    frameRequested = true;
    requestAnimationFrame(() => {
      frameRequested = false;
      for (const pid of pendingRender) {
        const it = items.get(pid);
        if (it) upsertItem(it);
      }
      pendingRender.clear();
    });
  }
  listen("chat", (e) => {
    const p = e.payload || {};
    if (p.chats) {
      openChats = p.chats;
      renderOpenChats();
    }
    // the rest is about one chat: only the one on screen is drawn ("reset": a chat put on screen)
    if (p.kind !== "reset" && p.chat != null && chatId != null && p.chat !== chatId) return;
    if (p.kind === "item") {
      // "/copy" and the like: what the agent gave to copy goes on the clipboard
      if (p.item.meta && p.item.meta.copy && !items.has(p.item.id)) navigator.clipboard.writeText(p.item.meta.copy).catch(() => {});
      pendingRender.delete(p.item.id);
      upsertItem(p.item);
    }
    // the agent put words in your message box (a Pi extension, say)
    if (p.kind === "draft" && typeof p.text === "string") {
      els.input.value = p.text;
      autosize();
      els.input.focus({ preventScroll: true });
    }
    if (p.kind === "delta") {
      const it = items.get(p.id);
      if (it) {
        it.text += p.text;
        scheduleRender(p.id);
      }
    }
    if (p.kind === "reset") useSnapshot({ chat: p.chat, ...p.snapshot }, opening?.handoff && opening.mode === `working:${p.chat}`);
    if (p.kind === "status") {
      // a reply landed while you were looking elsewhere: a small nudge, not a pop-up
      if (p.completedReply && !document.hasFocus()) nudge();
      busy = p.busy;
      waiting = p.waitingForYou;
      if (p.selection && p.selection.conversation !== sel.conversation) {
        sel.conversation = p.selection.conversation;
        clearTimeout(convRefresh);
        convRefresh = setTimeout(loadConversations, 1200);
        renderConversations();
      }
      renderStatus();
      if (p.unread && chatView() != null) reportChatView(true);
    }
  });
  listen("settings-changed", (e) => {
    const order = JSON.stringify(settings.menuOrder || []);
    settings = e.payload || settings;
    // her bubbles rearranged around her: Settings' row shows the same order
    if (JSON.stringify(settings.menuOrder || []) !== order) renderShortcuts();
    applyTheme(settings.theme);
    updateNote();
    takeSize();
  });
  // Desktop working dots depend on what is shown; read receipts also need focus.
  const transcriptView = () => shown && !closing && !panelChanging && chatInFront()
    && !pickerOpen() ? (chatId ?? null) : null;
  const chatView = () => document.hasFocus() ? transcriptView() : null;
  let reportedChat = null, reportedTranscript = null, reportedTucking = false;
  function reportChatView(force = false) {
    const chat = chatView(), transcript = transcriptView(), tucking = shown && closing;
    if (!force && chat === reportedChat && transcript === reportedTranscript && tucking === reportedTucking) return;
    reportedChat = chat;
    reportedTranscript = transcript;
    reportedTucking = tucking;
    invoke("mark_read", { chat, transcript, tucking, showing: showingNow }).catch(() => {});
  }
  window.addEventListener("focus", () => reportChatView(chatView() != null));

  // ---------- the bubble: size, shape, where Luna is ----------
  let closing = false;
  // false while the bubble is warmed up but not on screen yet (or tucked away by Back)
  let shown = !window.__LUNA_PREWARM;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const sheetOpen = () => pickerOpen() || !els.settings.hidden;
  const widgetBody = $("widget-body");
  const TAIL = 11, GAP = 12, TOP = 20, EDGE = 20;
  // The bubble's size is yours: drag its far edge or its sides (double-click one for its own
  // size again). The chat, Settings and every bubble's page are that size (as much of it as the screen has room for on her side:
  // `room`); a site's player keeps a size of its own (see `useSize`), and a question to
  // approve is as big as what it shows. The
  // window around it is a see-through stage for any size.
  const SIZE = { w: 340, h: 488 }, MIN = { w: 300, h: 260 };
  let size = { ...SIZE }, anchor = { side: "above", tail: 0, room: Infinity }, sizing = false, stretch = { w: 0, h: 0 };
  const limitW = () => window.innerWidth - 2 * EDGE;
  const limitH = () => Math.min(window.innerHeight - GAP - TOP, (anchor.room || Infinity) - GAP - 8);
  const maxH = () => Math.max(120, Math.min(size.h, limitH()) + stretch.h);
  const wantW = () => Math.min(size.w, limitW()) + stretch.w;
  // A site's player keeps a size of its own: as big as the player until you size it (then
  // the size you made it, kept apart from the others'); every other bubble shares one.
  const SAVED = { bubble: ["chatWidth", "chatHeight"], player: ["playerWidth", "playerHeight"] };
  let sizeOf = "bubble";
  const playerSized = () => sizeOf === "player" && (settings.playerHeight || 0) > 0;
  function takeSize() {
    const [kw, kh] = SAVED[sizeOf];
    const w = settings[kw] || SIZE.w, h = settings[kh] || SIZE.h;
    if (sizing || (w === size.w && h === size.h)) return;
    size = { w, h };
    retarget();
  }
  // which size the bubble is showing: the player's, or the one the others share
  function useSize(which) {
    sizeOf = which;
    els.widget.classList.toggle("fills", which !== "player" || playerSized());
    takeSize();
  }

  // The bubble's height follows its content with a spring (interruptible: a new target
  // mid-flight just bends the motion). The content keeps its natural height and is
  // revealed from Luna's side, so it reads as the bubble growing out of her.
  let H = 0, V = 0, target = 0, raf = 0, lastT = 0;
  let W = 0, VW = 0;
  function want() {
    // a question to approve, and a site's player until you size it, are as tall as what
    // they show; the chat, Settings, the picker and every bubble's page take your size
    const fit = [els.widget, els.approve].find((x) => !x.hidden && !x.classList.contains("fills"));
    if (fit) return Math.min(maxH(), fit.offsetHeight);
    return Math.min(maxH(), sheetOpen() || !els.widget.hidden ? maxH() : contentEl.offsetHeight);
  }
  // jump straight to the right height (while out of sight)
  function snapHeight() {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
    target = want();
    H = target;
    V = 0;
    W = wantW();
    VW = 0;
    applyH();
  }
  function retarget() {
    target = want();
    if (!H || !W || sizing || reduced.matches) {
      H = target;
      V = 0;
      W = wantW();
      VW = 0;
      applyH();
      return;
    }
    if (!raf) {
      lastT = performance.now();
      raf = requestAnimationFrame(step);
    }
  }
  function step(t) {
    const dt = Math.min(0.032, Math.max(0.001, (t - lastT) / 1000));
    lastT = t;
    // critically damped: it settles quickly and never overshoots (nothing was flung)
    const w = (2 * Math.PI) / 0.32, zeta = 1, tw = wantW();
    V += (w * w * (target - H) - 2 * zeta * w * V) * dt;
    H += V * dt;
    VW += (w * w * (tw - W) - 2 * zeta * w * VW) * dt;
    W += VW * dt;
    if (Math.abs(target - H) < 0.25 && Math.abs(V) < 4 && Math.abs(tw - W) < 0.25 && Math.abs(VW) < 4) {
      H = target;
      V = 0;
      W = tw;
      VW = 0;
      raf = 0;
      applyH();
      return;
    }
    applyH();
    raf = requestAnimationFrame(step);
  }
  // The glass takes the height; the clip's edge moves with it (a translate) and its contents
  // move back by the same amount, so they never move and are never laid out again.
  const glassEl = $("glass"), clipEl = $("clip"), innerEl = $("clip-inner");
  let fullH = 0, laidW = "";
  function applyH() {
    // its width (in the middle of its window, which Luna keeps on her) and where the tail is
    // (an even width in an even window: centred exactly on her, so it never steps a
    // pixel sideways as its width changes)
    const bw = 2 * Math.round((W || wantW()) / 2);
    const left = Math.round((window.innerWidth - bw) / 2);
    const tx = Math.max(28, Math.min(bw - 28, (anchor.tail || window.innerWidth / 2) - left));
    const laid = `${bw},${left},${tx}`;
    if (laid !== laidW) {
      laidW = laid;
      bubbleEl.style.width = `${bw}px`;
      bubbleEl.style.left = `${left}px`;
      bubbleEl.style.setProperty("--tail-x", `${tx}px`);
    }
    const full = Math.max(maxH(), H);
    if (full !== fullH) {
      fullH = full;
      bubbleEl.style.height = `${full}px`;
      contentEl.style.setProperty("--content-max", `${full}px`);
    }
    glassEl.style.height = `${H.toFixed(2)}px`;
    const off = (full - H) * (stageEl.dataset.side === "below" ? -1 : 1);
    clipEl.style.transform = off ? `translateY(${off.toFixed(2)}px)` : "";
    innerEl.style.transform = off ? `translateY(${(-off).toFixed(2)}px)` : "";
    scheduleRegion();
  }
  window.addEventListener("resize", () => {
    fullH = 0;
    retarget();
    applyH();
  });
  const sized = new ResizeObserver(retarget);
  sized.observe(contentEl);
  sized.observe(els.widget);
  sized.observe(els.approve);
  // a widget's content changes without its box resizing (it's held to the bubble's height)
  new MutationObserver(retarget).observe(widgetBody, { childList: true, subtree: true, characterData: true });

  // Only the bubble itself takes the mouse; elsewhere the window lets clicks through to
  // whatever is underneath (Luna's app does the hit-testing with this rectangle).
  let regionQueued = false, lastRegion = "";
  // (an edge held to size it: all of the window keeps the mouse until it's let go)
  let holding = false;
  function scheduleRegion() {
    if (regionQueued) return;
    regionQueued = true;
    requestAnimationFrame(() => {
      regionQueued = false;
      const below = stageEl.dataset.side === "below";
      const h = Math.max(H, target); // lead the growth so the new part is clickable at once
      // (and its edges, a little outside it, where you take hold to size it)
      const r = holding
        ? { x: 0, y: 0, w: window.innerWidth, h: window.innerHeight }
        : { x: bubbleEl.offsetLeft - 8, y: below ? GAP - TAIL : window.innerHeight - GAP - h - 8, w: bubbleEl.offsetWidth + 16, h: h + TAIL + 8 };
      const key = [r.x, r.y, r.w, r.h].map(Math.round).join(",") + below;
      if (key === lastRegion) return;
      lastRegion = key;
      invoke("bubble_region", { ...r, width: bubbleEl.offsetWidth, side: below ? "below" : "above" }).catch(() => {});
    });
  }

  // Which side of Luna the bubble sits on, and where her head is (the tail points there).
  // Luna carries its window with her in the same frame she moves; the bubble sits in the
  // middle of it, so all that changes here is the tail (near a screen edge) and the room.
  let crossing = null, crossingTimers = [];
  function setAnchor(a, immediate = !shown) {
    if (!a) return;
    // out of sight (opening, or tucked away): straight there, and any crossing on its way
    // is called off, so it never pops out on her old side and then jumps
    if (immediate) {
      crossingTimers.forEach(clearTimeout);
      crossingTimers = [];
      crossing = null;
      bubbleEl.classList.remove("away", "back");
    }
    if (crossing) return void (crossing = a); // mid-way to her other side: the latest counts
    const place = (a) => {
      stageEl.dataset.side = a.side;
      anchor = { side: a.side, tail: a.tail, room: a.room ?? Infinity };
      laidW = "";
      retarget();
      applyH();
      lastRegion = "";
      scheduleRegion(); // (it says which side it's laid out for: the window follows that)
    };
    if (!immediate && stageEl.dataset.side && stageEl.dataset.side !== a.side && !reduced.matches) {
      // carried where there's no room on this side: it fades, goes to her other side out of
      // sight (its window moves only once it's laid out there), and fades back in
      crossing = a;
      bubbleEl.classList.add("away");
      crossingTimers = [setTimeout(() => {
        place(crossing);
        crossing = null;
        crossingTimers = [setTimeout(() => bubbleEl.classList.replace("away", "back"), 70)];
      }, 110)];
    } else place(a);
  }
  setAnchor(window.__LUNA_ANCHOR || { side: "above", tail: window.innerWidth / 2 });
  listen("bubble-anchor", (e) => setAnchor(e.payload));

  // Sizing it: the edge you hold follows the pointer (the sides move together, so it stays
  // around her), past its limits it gives a little and springs back, and the size is kept.
  let lastTap = 0, tapAt = [0, 0];
  const rubber = (over) => Math.sign(over) * 14 * (1 - Math.exp(-Math.abs(over) / 60));
  for (const g of glassEl.querySelectorAll(".grip")) {
    g.addEventListener("pointerdown", (e) => {
      if (e.button !== 0 || holding) return;
      e.preventDefault();
      g.setPointerCapture(e.pointerId);
      // while it's held, the whole window keeps the mouse (elsewhere it lets clicks through
      // to what's underneath, and letting go out there would never reach it)
      holding = true;
      lastRegion = "";
      scheduleRegion();
      const edges = g.dataset.edge, x0 = e.clientX, y0 = e.clientY;
      // (from where it is: a player as big as what it shows, too)
      const from = { w: Math.min(size.w, limitW()), h: Math.min(target, limitH()) };
      const stick = nearBottom();
      // only a drag sizes it: a click (or the first of a double-click) leaves it as it is
      let moved = false, at = null, queued = 0;
      // (once a frame, wherever the pointer is by then: a mouse can report far more often
      // than the screen draws, and each size is a new layout)
      const apply = () => {
        queued = 0;
        if (!at) return;
        let w = from.w, h = from.h;
        if (edges.includes("e")) w += 2 * (at[0] - x0);
        if (edges.includes("w")) w -= 2 * (at[0] - x0);
        if (edges.includes("n")) h += (stageEl.dataset.side === "below" ? 1 : -1) * (at[1] - y0);
        const fw = Math.max(MIN.w, Math.min(limitW(), w)), fh = Math.max(MIN.h, Math.min(limitH(), h));
        // what you're reading stays where it is as the words re-wrap (or, at the end, the end)
        const list = els.messages, top = list.scrollTop;
        const anchor = !stick && [...list.children].find((m) => m.offsetTop + m.offsetHeight > top);
        const offset = anchor ? anchor.offsetTop - top : 0;
        size = { w: Math.round(fw), h: Math.round(fh) };
        stretch = { w: rubber(w - fw), h: rubber(h - fh) };
        retarget();
        if (stick) scrollDown(true);
        else if (anchor) list.scrollTop = anchor.offsetTop - offset;
      };
      const move = (ev) => {
        if (!ev.buttons) return done(ev); // let go where it couldn't tell
        if (!moved) {
          if (Math.hypot(ev.clientX - x0, ev.clientY - y0) < 3) return;
          moved = true;
          sizing = true;
          bubbleEl.classList.add("sizing");
          els.widget.classList.add("fills"); // (a player you size takes the size you give it)
        }
        at = [ev.clientX, ev.clientY];
        if (!queued) queued = requestAnimationFrame(apply);
      };
      const ends = ["pointerup", "pointercancel", "lostpointercapture"];
      function done(ev) {
        if (!holding) return;
        holding = false;
        g.removeEventListener("pointermove", move);
        for (const t of ends) g.removeEventListener(t, done);
        window.removeEventListener("blur", done);
        if (g.hasPointerCapture(e.pointerId)) g.releasePointerCapture(e.pointerId);
        lastRegion = "";
        if (moved) {
          if (queued) cancelAnimationFrame(queued);
          apply(); // (where it was let go)
          sizing = false;
          stretch = { w: 0, h: 0 };
          bubbleEl.classList.remove("sizing");
          retarget();
          keepSize();
          lastTap = 0;
        } else if (ev.type === "pointerup") {
          // two clicks on its edges in a row: its own size again
          const now = performance.now();
          if (now - lastTap < 500 && Math.hypot(ev.clientX - tapAt[0], ev.clientY - tapAt[1]) < 10) ownSize();
          else {
            lastTap = now;
            tapAt = [ev.clientX, ev.clientY];
          }
        }
        scheduleRegion();
      }
      g.addEventListener("pointermove", move);
      for (const t of ends) g.addEventListener(t, done);
      window.addEventListener("blur", done);
    });
    // (Windows' own double-click too, should it come that way)
    g.addEventListener("dblclick", ownSize);
  }
  function ownSize() {
    lastTap = 0;
    size = { ...SIZE };
    if (sizeOf === "player") els.widget.classList.remove("fills"); // as big as the player again
    retarget();
    keepSize();
  }
  // (kept as 0 when it's its own size: the player's own height is the player's)
  function keepSize() {
    const [kw, kh] = SAVED[sizeOf];
    const fitted = sizeOf === "player" && !els.widget.classList.contains("fills");
    const w = size.w === SIZE.w ? 0 : size.w, h = fitted || (sizeOf !== "player" && size.h === SIZE.h) ? 0 : size.h;
    if (w === (settings[kw] || 0) && h === (settings[kh] || 0)) return;
    saveSettings({ [kw]: w, [kh]: h });
  }

  function nudge() {
    if (reduced.matches) return;
    bubbleEl.classList.remove("nudge");
    void bubbleEl.offsetWidth;
    bubbleEl.classList.add("nudge");
  }
  bubbleEl.addEventListener("animationend", (e) => {
    if (e.target === bubbleEl && (e.animationName === "nudge" || e.animationName === "fade-in")) bubbleEl.classList.remove("nudge", "back");
  });

  // Closing (clicking outside, clicking Luna, Esc at the top): it tucks back into Luna and
  // is kept warm, so it reopens at once, with whatever you'd typed still there.
  // Back into Luna (closing, or Back at the top): its words go first, then the glass glides
  // into her and dissolves as it reaches her (`.closing`, `.settle` in chat.css). `arriving`
  // as it gets to her (her bubbles can start coming out); `gone` once it's all the way in
  // (its window can go: the moment the motion ends, not on a guess).
  const SINK_MS = 420;
  // (shown again before it's all the way in: that showing wins, and this one is dropped)
  let sinking = 0;
  function sinkIntoLuna(cls, arriving, gone) {
    if (reduced.matches) return gone();
    const mine = ++sinking;
    bubbleEl.classList.add(cls);
    if (arriving) setTimeout(() => mine === sinking && arriving(), SINK_MS * 0.7);
    let done = false;
    // (after the frame that shows it all the way in; at once if there's no motion to wait for)
    const finish = (now) => {
      if (done) return;
      done = true;
      if (mine !== sinking) return;
      if (now) gone();
      else requestAnimationFrame(() => mine === sinking && gone());
    };
    // Wait for the motion itself to end: on a busy machine it starts a little late, and a
    // fixed guess would cut it off halfway (the bubble would just vanish). The timer only
    // stands in should it never end (a window out of sight runs no motion).
    const motion = bubbleEl.getAnimations().find((a) => a.animationName === "morph-out");
    if (!motion) return finish(true);
    motion.finished.then(() => finish(false), () => {}); // (cancelled: shown again)
    setTimeout(() => finish(true), SINK_MS + 1500);
  }
  function closeBubble() {
    if (closing || !shown) return;
    panelRequest++;
    closing = true;
    pauseWarmKind();
    reportChatView();
    closeList();
    hideCommands();
    const showing = showingNow;
    sinkIntoLuna("closing", null, () => {
      shown = false;
      tuck("tuck_away", showing).catch(() => win.close());
    });
  }
  // The browser's own right-click menu (Paste in the message box, say) is a window of its
  // own, outside the bubble: while it's open, losing the focus to it isn't leaving, and the
  // one click that chooses from it (or dismisses it) isn't a click outside.
  let nativeMenuOpen = false;
  document.addEventListener("contextmenu", (e) => {
    if (!e.defaultPrevented) nativeMenuOpen = true;
  });
  const menuDone = () => (nativeMenuOpen = false);
  for (const ev of ["focus", "input", "keydown", "pointerdown"]) window.addEventListener(ev, menuDone, true);
  listen("bubble-close", (e) => {
    if (e.payload?.showing != null && e.payload.showing !== showingNow) return;
    if (e.payload?.outside && nativeMenuOpen) return menuDone();
    closeBubble();
  });

  // The separate approval can take focus without tucking the transcript. The
  // native outside-click watcher handles clicks outside both Luna windows.
  let approvalActive = false;
  listen("approval-active", (e) => { approvalActive = !!e.payload; });
  window.addEventListener("blur", () => {
    reportChatView();
    setTimeout(() => {
      if (!document.hasFocus() && !nativeMenuOpen && !approvalActive) closeBubble();
    }, 120);
  });
  // a click on the clear space around the bubble (it can land there before the window
  // starts letting clicks through) is a click outside it too
  document.addEventListener("pointerdown", (e) => {
    if (bubbleEl.contains(e.target) || (openList && openList.list.contains(e.target))) return;
    // Use the final glass bounds, not the small, transformed glass during the entrance.
    if (bubbleEl.classList.contains("pop")) {
      const left = bubbleEl.offsetLeft + glassEl.offsetLeft, top = bubbleEl.offsetTop + glassEl.offsetTop;
      const right = left + glassEl.offsetWidth, bottom = top + glassEl.offsetHeight;
      if (e.clientX >= left && e.clientX < right && e.clientY >= top && e.clientY < bottom) return;
    }
    closeBubble();
  });

  $("btn-new").addEventListener("click", async () => {
    if (!sel.conversation && !items.size) return els.input.focus();
    sel.conversation = "";
    renderConversations();
    await applySelection();
    els.input.focus({ preventScroll: true });
  });

  $("btn-picker-close").addEventListener("click", () => setPicker(false));

  // ---------- settings ----------
  // your own bubbles in Luna's menu (as many as she holds: `maxShortcuts`, from Luna)
  const maxShortcuts = () => settings.maxShortcuts;
  let shortcuts = [], archivedShortcuts = [];
  // what the shared new-chat setup is for: a website or app to customize, a widget to
  // edit, or (all empty) a new kind; `back`: where its Back goes
  let setupFor = {}, changingShortcuts = false;
  let actionFlyout = null; // the open action menu of a tile or gallery item
  // Icon and gallery refreshes arrive asynchronously. They wait while a menu is open,
  // so a refresh never closes the menu under the pointer, and they redraw the card only
  // when it shows what changed (`card`), so nothing open is rebuilt under the user.
  let refreshPending = null;
  function refreshShortcuts(card = false) {
    // a setup form keeps what's typed in it
    card = card && !String(showing || "").startsWith("add:");
    if (actionFlyout || openList) refreshPending = { card: card || !!refreshPending?.card };
    else renderShortcuts(!card);
  }
  function flushRefresh() {
    if (!refreshPending || actionFlyout || openList) return;
    const { card } = refreshPending;
    const focused = document.activeElement;
    const label = focused && $("settings").contains(focused) ? focused.getAttribute("aria-label") : null;
    renderShortcuts(!card);
    if (!label) return;
    const match = [...$("settings").querySelectorAll("button[aria-label]")]
      .find((x) => x.getAttribute("aria-label") === label);
    match?.focus({ preventScroll: true });
  }
  // ---------- her bubbles ----------
  // Settings shows her menu as one grid: Chat, Settings and your active bubbles in her
  // order (drag to reorder), then removed ones in one dim shade (Restore or Delete
  // shortcut from their menu), then Add. Selecting a tile shows its card underneath.
  // Active bubbles alone reach her desktop menu; removing one deletes no files.
  let looks = { yours: [] };
  let kindsHere = { kinds: [], keepIn: "", folder: "" };
  let keepIn = ""; // where a new kind of bubble keeps its file ("": Luna's usual folder)
  let showing = null; // in the card: a bubble's key, "add" (the gallery), or "add:<what>"
  const kindOf = (id) => kindsHere.kinds.find((k) => k.id === id);
  // a widget's one bubble, on Luna or taken off her (faded), if it has one
  const bubbleOf = (id) => [...shortcuts, ...archivedShortcuts].find((s) => s.kind === id);
  // What a widget can do, in words: shown before you add it, and on its card.
  function capsWords(caps) {
    if (!caps) return [];
    const words = ["Keeps its own file and settings"];
    if (caps.network?.length) words.push(`Contacts ${caps.network.join(", ")}`);
    if (caps.background) words.push("Keeps working while Luna runs");
    if (caps.notices) words.push("Notices while closed");
    if (caps.reminders) words.push("Reminders from its list");
    if (caps.preload) words.push("Loads ahead to open fast");
    if (caps.animations) words.push("Animations on Luna");
    return words;
  }
  const needsWords = (caps) => caps?.needsNewer ? `Needs Luna ${caps.needsNewer} or newer` : "";
  // sites an installed widget asks for that you haven't allowed (yet)
  // (a widget asking to work in the background, newly, asks for its sites again with it)
  const notAllowed = (k) => {
    const sites = k?.caps?.network || [];
    if (k?.caps?.background && sites.length && !(settings.widgetBackground || []).includes(k.id)) return sites;
    return sites.filter((h) => !((settings.widgetGrants || {})[k.id] || []).includes(h));
  };
  async function allowSites(id, sites, background = false) {
    settings = await invoke("grant_widget", { id, sites, background });
  }
  const sepOf = (p) => (p.includes("\\") ? "\\" : "/");
  // "C:\Users\me\Documents\Luna" -> "Documents › Luna"
  const shortPath = (p) => String(p || "").split(/[\\/]/).filter(Boolean).slice(-2).join(" › ");
  const BUBBLE_ICON = {
    chat: '<svg viewBox="0 0 24 24"><path d="M5 7a2.5 2.5 0 0 1 2.5-2.5h9A2.5 2.5 0 0 1 19 7v6a2.5 2.5 0 0 1-2.5 2.5H11l-4 3.5v-3.5h.5A2.5 2.5 0 0 1 5 13Z"/><path d="M9 10h.01M12 10h.01M15 10h.01"/></svg>',
    settings: '<svg viewBox="0 0 24 24"><path d="M5 8h14M5 16h14"/><circle cx="9" cy="8" r="2.2"/><circle cx="15" cy="16" r="2.2"/></svg>',
    globe: '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="8"/><path d="M4 12h16M12 4c2.5 2.3 2.5 13.7 0 16M12 4c-2.5 2.3-2.5 13.7 0 16"/></svg>',
    open: '<svg viewBox="0 0 24 24"><rect x="4.5" y="4.5" width="15" height="15" rx="3.5"/><path d="M10 14l4-4M10.5 10H14v3.5"/></svg>',
    kind: '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="4.5" y="5" width="15" height="14" rx="3"/><path d="M5 10h14m-11-2.5h.01"/></svg>',
    add: '<svg viewBox="0 0 24 24"><path d="M12 6v12M6 12h12"/></svg>',
  };
  // a bubble's face: her line-style picture of it, or one of hers
  const face = (glyph, icon) => (glyph ? `<i class="glyph" style="--g:url('${glyph}')"></i>` : BUBBLE_ICON[icon] || BUBBLE_ICON.open);

  // what a bubble of yours is, in words: "Website · music.youtube.com", "To-do list · Luna › Groceries.md"
  function whatItIs(sc, look) {
    if (sc.kind) return [kindOf(sc.kind) ? kindOf(sc.kind).name : "", shortPath(sc.target)].filter(Boolean).join(" · ");
    const t = sc.target.replace(/^https?:\/\//, "").replace(/\/$/, "");
    return `${look && look.icon === "globe" ? "Website" : "App"} · ${t}`;
  }
  const nameOf = (sc) => sc.name || (sc.kind ? kindOf(sc.kind) && kindOf(sc.kind).name : "") || sc.target.replace(/^https?:\/\/(www\.)?/, "").split(/[\\/]/).filter(Boolean).pop() || sc.target;

  // every bubble, in her order: Chat and Settings, and yours
  function bubbles() {
    const all = [
      { key: "chat", name: "Chat", icon: "chat", about: "Talk to your agents" },
      { key: "settings", name: "Settings", icon: "settings", about: "Always in her menu, so you can find your way back" },
    ].concat(shortcuts.map((sc, i) => ({ key: sc.target, name: nameOf(sc), sc, icon: sc.kind ? "kind" : (looks.yours[i] || {}).icon || "open", glyph: (looks.yours[i] || {}).glyph, about: whatItIs(sc, looks.yours[i]) })));
    const order = [...new Set(settings.menuOrder || [])].filter((k) => all.some((b) => b.key === k));
    return order.map((k) => all.find((b) => b.key === k)).concat(all.filter((b) => !order.includes(b.key)));
  }
  const full = () => shortcuts.length >= maxShortcuts();

  // `keepCard`: a background refresh redraws the grid and leaves the card (and any
  // input in it) alone.
  function renderShortcuts(keepCard = false) {
    refreshPending = null;
    closeBubbleMenu();
    if (!keepCard) closeList();
    const row = $("menu-row");
    const tile = (b) => {
      const li = document.createElement("li");
      li.className = b.removed ? "mb removed" : "mb";
      li.dataset.key = b.key;
      li.innerHTML = `<button class="mb-face" aria-pressed="${showing === b.key}">${face(b.glyph, b.icon)}</button><span class="mb-name"></span>`;
      li.querySelector(".mb-name").textContent = b.name;
      li.querySelector("button").setAttribute("aria-label", b.name);
      li.querySelector("button").title = b.name;
      if (b.removed) {
        const trigger = li.querySelector("button");
        trigger.removeAttribute("aria-pressed");
        trigger.setAttribute("aria-description", "Removed from Luna’s menu");
        bindBubbleMenu(li, trigger, [
          { label: "Restore", disabled: full(), hint: "Remove an active bubble to make room", run: () => changeShortcut(b, "restore") },
          { label: "Delete shortcut…", final: "Delete shortcut", run: () => changeShortcut(b, "delete"),
            warn: b.sc?.kind ? "Its saved settings go too. Its file stays." : "" },
        ], { centered: true });
      } else {
        const tap = () => show(showing === b.key ? null : b.key);
        holdToMove(li, tap);
        // right-click: an optional bubble's actions; Chat and Settings just show their card
        if (b.sc) bindBubbleMenu(li, li.querySelector("button"), activeActions(b), { centered: true, onClick: false });
        else li.addEventListener("contextmenu", (event) => { event.preventDefault(); show(b.key); });
      }
      return li;
    };
    const items = bubbles().map(tile);
    items.push(...archivedShortcuts.map((sc, index) => {
      const look = looks.removed?.[index] || {};
      return tile({ key: sc.target, name: nameOf(sc), sc, removed: true,
        icon: sc.kind ? "kind" : look.icon || "open", glyph: look.glyph });
    }));
    if (!full()) {
      const add = document.createElement("li");
      add.className = "mb add";
      add.innerHTML = `<button class="mb-face" aria-label="Add a bubble" title="Add a bubble" aria-pressed="${String(showing || "").startsWith("add")}">${BUBBLE_ICON.add}</button><span class="mb-name">Add</span>`;
      add.querySelector("button").addEventListener("click", () => show(String(showing || "").startsWith("add") ? null : "add"));
      items.push(add);
    }
    row.replaceChildren(...items);
    $("shortcut-cap").textContent = full() ? "That's the most she can hold. Remove one to add another." :
      archivedShortcuts.length ? "Drag active bubbles to reorder. Select a faded bubble to restore or delete it." : "Drag one to move it. Tap one to see it.";
    if (!keepCard) renderCard();
  }
  function show(what) {
    closeList();
    closeBubbleMenu();
    const previous = showing;
    showing = what;
    const row = $("menu-row");
    for (const tile of row.querySelectorAll(".mb:not(.removed)")) {
      tile.firstElementChild.setAttribute("aria-pressed", String(tile.classList.contains("add") ?
        !!what?.startsWith("add") : tile.dataset.key === what));
    }
    renderCard(true);
    if (!what && previous) {
      const origin = previous.startsWith("add") ? row.querySelector(".add") :
        [...row.children].find((tile) => tile.dataset.key === previous);
      origin?.firstElementChild.focus({ preventScroll: true });
    }
    const card = $("bubble-card"), first = card.querySelector(".card-content:not([inert]) input");
    if (what && first) first.focus({ preventScroll: true });
    // Settle the card before its controls can open an anchored flyout.
    if (what && !previous) card.scrollIntoView({ block: "nearest", behavior: "instant" });
  }

  // ---------- the card: one bubble, or adding one ----------
  let cardMotion = [];
  function renderCard(animate = false) {
    const card = $("bubble-card");
    const b = showing && !showing.startsWith("add") && bubbles().find((x) => x.key === showing);
    if (showing && !showing.startsWith("add") && !b) showing = null;
    const oldHeight = card.offsetHeight;
    const style = getComputedStyle(card);
    const oldOpacity = style.opacity, oldMargin = style.marginTop;
    const easing = cssVar("--move");
    const outgoing = card.querySelector(".card-content:not([inert])");
    const outgoingOpacity = outgoing ? getComputedStyle(outgoing).opacity : 0;
    const kind = b?.sc?.kind;
    const caps = kindOf(kind)?.caps;
    const permissions = JSON.stringify([caps, settings.widgetGrants?.[kind], (settings.widgetBackground || []).includes(kind)]);
    const sameCard = b && card.dataset.view === showing;
    const focusAfterUpdate = sameCard && outgoing?.querySelector('.card-update') === document.activeElement;
    // A redraw while the card is already closing lets that close finish.
    if (!showing && !animate && card.inert && cardMotion.length) return;
    // A redraw of the view already showing (new icons, a download arrived) updates it in
    // place and never cuts short a transition under way: the gallery glides its tiles,
    // a bubble's card swaps its words.
    if (!animate && showing && outgoing && !card.inert && card.dataset.view === showing) {
      if (showing === "add") return regallery(outgoing);
      if (sameCard && outgoing.dataset.permissions === permissions) {
        outgoing.querySelector(".card-head strong").textContent = b.name;
        outgoing.querySelector(".card-head small").textContent = b.about;
        return syncBubbleUpdate(outgoing, b.sc?.kind, true);
      }
    }
    for (const animation of cardMotion) animation.cancel();
    cardMotion = [];
    heightGlide?.cancel();
    if (!showing) {
      if (!animate || reduced.matches || !oldHeight) return hideCard(card);
      card.inert = true;
      const closing = card.animate([
        { height: oldHeight + "px", opacity: oldOpacity, marginTop: oldMargin },
        { height: "0px", opacity: 0, marginTop: "0px" },
      ], { duration: 180, easing, fill: "forwards" });
      cardMotion = [closing];
      closing.finished.then(() => {
        if (cardMotion.includes(closing)) hideCard(card);
      }, () => {});
      return;
    }
    const opening = card.hidden;
    card.hidden = false;
    card.inert = false;
    card.classList.add("in");
    const contents = b ? bubbleCard(b) : showing === "add" ? gallery() :
      showing === "add:custom" ? kindSetup() : addStep(showing.slice(4));
    const incoming = el("div", "card-content");
    incoming.append(...contents, closeButton());
    if (b) {
      incoming.dataset.permissions = permissions;
      syncBubbleUpdate(incoming, kind);
    }
    card.replaceChildren(incoming);
    if (focusAfterUpdate) incoming.querySelector('.card-update, .card-remove')?.focus({ preventScroll: true });
    card.dataset.view = showing;
    watchDownloads(showing === "add" || !!kindOf(b?.sc?.kind));
    if (!animate || opening || reduced.matches) return;
    const height = card.offsetHeight;
    const options = { duration: 200, easing };
    cardMotion.push(card.animate([
      { height: oldHeight + "px", opacity: oldOpacity, marginTop: oldMargin },
      { height: height + "px", opacity: 1, marginTop: "12px" },
    ], options));
    if (outgoing) {
      outgoing.inert = true;
      outgoing.setAttribute("aria-hidden", "true");
      outgoing.classList.add("card-outgoing");
      card.prepend(outgoing);
      const fade = outgoing.animate([{ opacity: outgoingOpacity }, { opacity: 0 }], {
        duration: 90, easing: "ease-out", fill: "forwards",
      });
      cardMotion.push(fade);
      fade.finished.then(() => outgoing.remove(), () => {});
    }
    cardMotion.push(incoming.animate([{ opacity: 0 }, { opacity: 1 }], {
      duration: 130, delay: outgoing ? 55 : 0, easing: "ease-out", fill: "backwards",
    }));
  }

  function closeButton() {
    const close = button("", "card-close", () => show(null));
    close.setAttribute("aria-label", "Close bubble details");
    close.innerHTML = '<svg viewBox="0 0 24 24"><path d="m6 6 12 12M18 6 6 18"/></svg>';
    return close;
  }

  function hideCard(card) {
    for (const animation of cardMotion) animation.cancel();
    cardMotion = [];
    heightGlide?.cancel();
    watchDownloads(false);
    delete card.dataset.view;
    card.hidden = true;
    card.inert = false;
    card.classList.remove("in");
    card.replaceChildren();
  }
  const el = (tag, cls, text) => {
    const e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text != null) e.textContent = text;
    return e;
  };
  function button(text, cls, act) {
    const e = el("button", cls, text);
    e.addEventListener("click", act);
    return e;
  }
  // a bubble: its name, what it is, and what can be done with it
  function bubbleCard(b) {
    const head = el("div", "card-head");
    head.append(el("strong", "", b.name), el("small", "", b.about));
    const acts = el("div", "card-acts");
    if (b.sc) {
      acts.append(button("Remove", "btn tiny card-remove", () => changeShortcut(b, "remove")));
    }
    const k = kindOf(b.sc?.kind);
    if (!k?.caps) return [head, acts];
    // a widget: what it can do, sites it wants that you haven't allowed, its last error
    const parts = [head, el("p", "kind-caps", capsWords(k.caps).join(" · "))];
    const pending = notAllowed(k);
    if (pending.length) {
      // (Allow and Clear are real buttons at the end of their line, in the same place)
      const ask = el("p", "kind-allow");
      ask.append(el("span", "", `Wants to contact ${pending.join(", ")}${k.caps.background ? " and keep working while Luna runs" : ""}`));
      ask.append(button("Allow", "btn tiny primary", async () => {
        try { await allowSites(k.id, k.caps.network, k.caps.background === true); renderCard(true); } catch (e) { showNote(`Couldn't allow it: ${e}`); }
      }));
      parts.push(ask);
    }
    if (k.caps.network?.some((h) => (settings.widgetGrants?.[k.id] || []).includes(h))) {
      acts.append(button("Revoke internet access", "btn tiny", async () => {
        try { await allowSites(k.id, []); renderCard(true); } catch (e) { showNote(`Couldn't revoke it: ${e}`); }
      }));
    }
    const problem = el("p", "kind-error");
    problem.hidden = true;
    Object.assign(problem.dataset, { kind: k.id, target: b.sc.target });
    parts.push(problem);
    showLastError(problem);
    parts.push(acts);
    return parts;
  }
  // A widget card's last error: filled when the card is drawn, and again whenever one is
  // noted (the page may report one while you look at its card).
  function showLastError(problem) {
    const { kind, target } = problem.dataset;
    invoke("widget_errors").then((all) => {
      const last = (all || []).find((x) => x.kind === kind && x.target === target);
      if (!problem.isConnected) return;
      problem.hidden = !last;
      if (!last) return;
      problem.replaceChildren(el("span", "", `Last error (${last.at}): ${last.message}`));
      problem.append(button("Clear", "btn tiny", () => {
        invoke("clear_widget_error", { kind, target }).catch(() => {});
        problem.hidden = true;
      }));
    }).catch(() => {});
  }
  listen("widget-errors-changed", () => {
    for (const p of document.querySelectorAll("#bubble-card .card-content:not([inert]) .kind-error")) showLastError(p);
  });
  // Insert only the Update control: keep Remove and the rest of the card in place.
  function syncBubbleUpdate(content, id, animate = false) {
    const card = content.closest(".bubble-card");
    const acts = content.querySelector(".card-acts");
    const current = acts.querySelector(".card-update");
    const download = updateFor(id);
    if (!!current === !!download) return;
    const from = card?.getBoundingClientRect().height;
    if (download) {
      const update = button("Update", "btn tiny card-update", (e) => {
        const latest = updateFor(id);
        if (latest) runUpdate(latest, e.currentTarget);
      });
      acts.prepend(update);
      if (animate && !reduced.matches) update.animate([{ opacity: 0 }, { opacity: 1 }],
        { duration: 200, easing: cssVar("--enter") });
    } else {
      if (document.activeElement === current) current.nextElementSibling?.focus({ preventScroll: true });
      current.remove();
    }
    if (animate && card && !reduced.matches) glideCardHeight(card, from);
  }

  // Remove, Restore and Delete move the grid at once and save in the background. If
  // the save fails, the grid glides back and says why.
  async function changeShortcut(b, action) {
    if (changingShortcuts || (action === "restore" && full())) return;
    // A card can stay open while Settings reloads the shortcuts as new objects.
    const same = (s) => s.target === b.key && (s.kind || "") === (b.sc.kind || "");
    const from = action === "remove" ? shortcuts : archivedShortcuts;
    const current = from.find(same);
    if (!current) return;
    // (settings from before one bubble per widget may hold two: only one comes back)
    if (action === "restore" && current.kind && shortcuts.some((s) => s.kind === current.kind)) {
      return showNote(`${kindOf(current.kind)?.name || "That widget"} already has its bubble on Luna.`, 4000);
    }
    changingShortcuts = true;
    try {
      const row = $("menu-row");
      const tile = [...row.children].find((x) => x.dataset.key === b.key &&
        x.classList.contains("removed") === (action !== "remove"));
      // Deleting: Luna's pixel dust, as everywhere; the tile fades where it is before the
      // others close the gap. (Removing is not deleting: no dust.)
      if (action === "delete" && tile && !reduced.matches) {
        dust(tile.firstElementChild);
        await tile.animate([{ opacity: getComputedStyle(tile).opacity, transform: "none" },
          { opacity: 0, transform: "translateY(3px)" }],
        { duration: 150, easing: cssVar("--exit"), fill: "forwards" }).finished.catch(() => {});
      }
      const before = { shortcuts, archivedShortcuts, looks };
      const active = action === "remove" ? shortcuts.filter((s) => !same(s))
        : action === "restore" && !shortcuts.some(same) ? [...shortcuts, current] : shortcuts;
      const remaining = archivedShortcuts.filter((s) => !same(s));
      const archived = action === "remove" ? [...remaining, current] : remaining;
      const patch = { shortcuts: active, archivedShortcuts: archived };
      if (action === "delete" && !active.some((s) => s.target === b.key)) {
        patch.menuOrder = (settings.menuOrder || []).filter((k) => k !== b.key);
      }
      // Each tile keeps the icon it has while it moves; fresh icons follow.
      if (showing === b.key && action !== "restore") show(null);
      arrangeGrid(active, archived, retainedLooks(active, archived), b.key);
      if (!await saveSettings(patch)) {
        arrangeGrid(before.shortcuts, before.archivedShortcuts, before.looks, b.key);
        return;
      }
      // fresh icons, once the tiles have settled (it redraws only if one changed)
      setTimeout(loadLooks, 400);
    } finally {
      changingShortcuts = false;
    }
  }

  function retainedLooks(active, archived) {
    const lookOf = new Map([
      ...shortcuts.map((s, i) => [s.target, looks.yours?.[i]]),
      ...archivedShortcuts.map((s, i) => [s.target, looks.removed?.[i]]),
    ]);
    return {
      yours: active.map((s) => lookOf.get(s.target) || {}),
      removed: archived.map((s) => lookOf.get(s.target) || {}),
    };
  }

  function arrangeGrid(active, archived, nextLooks, focusKey) {
    const row = $("menu-row");
    const first = gridSnapshot(row);
    const hadFocus = row.contains(document.activeElement);
    shortcuts = active;
    archivedShortcuts = archived;
    looks = nextLooks;
    renderShortcuts();
    glideGrid(row, first);
    if (!hadFocus) return;
    const target = [...row.children].find((x) => x.dataset.key === focusKey) || row.querySelector(".add") || row.lastElementChild;
    target?.firstElementChild.focus({ preventScroll: true });
  }

  // How tiles glide to a new place, in the bubble grid and in the gallery alike: gentler
  // at the start than --move, so a tile's width or height never reads as a jump.
  const GLIDE = { duration: 300, easing: "cubic-bezier(0.4, 0, 0.2, 1)" };

  // Each tile keeps its identity while the grid rearranges. Within a row it glides
  // sideways; across a row it slips out a few pixels, fading, and slips into its new
  // place, so nothing sweeps diagonally over the others. Opacity follows the way.
  function gridSnapshot(row) {
    return {
      height: row.offsetHeight,
      tiles: new Map([...row.children].map((x) => [x.dataset.key || "add", {
        rect: x.getBoundingClientRect(), opacity: getComputedStyle(x).opacity,
      }])),
    };
  }
  function glideGrid(row, first) {
    if (reduced.matches) return;
    const { duration } = GLIDE;
    for (const x of row.children) {
      const was = first.tiles.get(x.dataset.key || "add");
      const opacity = getComputedStyle(x).opacity;
      if (!was) {
        x.animate([{ opacity: 0 }, { opacity }], { duration, easing: "ease-out" });
        continue;
      }
      const now = x.getBoundingClientRect();
      const dx = was.rect.left - now.left, dy = was.rect.top - now.top;
      if (Math.abs(dx) < 0.5 && Math.abs(dy) < 0.5) {
        if (opacity !== was.opacity) x.animate([{ opacity: was.opacity }, { opacity }], GLIDE);
        continue;
      }
      if (Math.abs(dy) < 0.5) {
        x.animate([{ transform: `translateX(${dx}px)`, opacity: was.opacity }, { transform: "none", opacity }],
          GLIDE);
        continue;
      }
      // a new row: out the way it's going, in from the other side
      const way = dy > 0 ? 1 : -1, slip = 14 * way;
      x.animate([
        { transform: `translate(${dx}px, ${dy}px)`, opacity: was.opacity, easing: "cubic-bezier(0.4, 0, 1, 1)" },
        { transform: `translate(${dx + slip}px, ${dy}px)`, opacity: 0, offset: 0.42 },
        { transform: `translateX(${-slip}px)`, opacity: 0, offset: 0.5, easing: "cubic-bezier(0, 0, 0.2, 1)" },
        { transform: "none", opacity },
      ], { duration: duration + 40 });
    }
    const height = row.offsetHeight;
    if (height !== first.height) {
      row.animate([{ height: first.height + "px" }, { height: height + "px" }], GLIDE);
    }
  }

  // ---------- the gallery: what a bubble can be ----------
  // Website, App, every widget installed and not deleted from the gallery, and every
  // widget download waiting in Downloads (marked New until hovered, or Update when newer
  // than the installed copy), by name, then Make your own.
  function galleryWidgets() {
    const seen = new Set(settings.seenDownloads || []);
    const entries = new Map(kindsHere.kinds.map((k) => [k.id, { kind: k }]));
    for (const d of downloadsHere) {
      const installed = entries.get(d.id);
      if (installed && installed.kind.version >= d.version) continue; // it's here already
      const update = !!installed;
      entries.set(d.id, { kind: update ? installed.kind : d, download: d,
        badge: update ? "Update" : seen.has(`${d.id}@${d.version}`) ? null : "New" });
    }
    return [...entries.values()].sort((x, y) => x.kind.name.localeCompare(y.kind.name));
  }

  function gallery() {
    const tile = (key, name, about, glyph, icon, open) => {
      const b = el("button", "tile");
      b.innerHTML = `<span class="tile-face">${face(glyph, icon)}</span><span class="tile-text"><strong></strong><small></small></span>`;
      b.querySelector("strong").textContent = name;
      b.querySelector("small").textContent = about;
      b.dataset.key = key;
      b.addEventListener("click", open);
      return b;
    };
    const grid = el("div", "tiles");
    grid.append(tile("web", "Website", "Open a site in your browser", null, "globe", () => show("add:web")),
      tile("app", "App", "Open a program on your computer", null, "open", () => show("add:app")));
    for (const { kind, download, badge } of galleryWidgets()) {
      const key = `kind:${kind.id}`;
      const needs = needsWords((download || kind).caps);
      // one bubble per widget: once it has one (on Luna, or faded in her row), its tile goes
      // dim and does nothing; its ⋯ still updates, edits or deletes it
      const used = kindOf(kind.id) && bubbleOf(kind.id);
      const about = needs || (!used ? kind.about : shortcuts.includes(used) ? "Already on Luna" : "Taken off Luna. Restore it above");
      const b = tile(key, kind.name, about, (download || kind).glyph, "kind", () => !used && show(`add:${key}`));
      if (used) {
        b.classList.add("used");
        b.setAttribute("aria-disabled", "true");
      }
      if (needs) b.classList.add("needs-newer");
      if (badge) {
        const tag = el("span", "tile-badge", badge);
        b.querySelector("strong").append(tag);
        if (badge === "New") b.addEventListener("pointerenter", () => markSeen(download, tag), { once: true });
      }
      const row = el("div", "kind-gallery-row");
      if (!kindOf(kind.id)) {
        // a download not added yet: nothing to edit, but you can let it go
        row.dataset.key = key;
        b.removeAttribute("data-key");
        const actions = el("button", "gallery-more", "⋯");
        actions.setAttribute("aria-label", `Options for ${kind.name}`);
        bindBubbleMenu(row, actions, [{ label: "Delete", run: () => discardDownload(download) }]);
        row.append(b, actions);
        grid.append(row);
        continue;
      }
      row.dataset.key = key;
      b.removeAttribute("data-key");
      const actions = el("button", "gallery-more", "⋯");
      actions.setAttribute("aria-label", `Options for ${kind.name}`);
      bindBubbleMenu(row, actions, [
        ...(download ? [{ label: "Update", run: () => runUpdate(download) }] : []),
        { label: "Edit widget", run: () => openKindSetup({ edit: kind }) },
        { label: "Delete…", final: [...shortcuts, ...archivedShortcuts].some((s) => s.kind === kind.id)
          ? "Delete widget and bubbles" : "Delete widget", run: () => deleteGalleryKind(kind.id, row),
          warn: `Removes ${kind.name} and its bubble, with its saved settings. Your saved lists and notes stay.` },
      ]);
      row.append(b, actions);
      grid.append(row);
    }
    const make = tile("make", "Make your own", "Describe one, and an agent builds it", null, "add", () => openKindSetup());
    make.classList.add("make");
    grid.append(make);
    return [el("div", "card-head", "Add a bubble"), grid];
  }

  // The gallery rebuilt where it stands: tiles that stay glide to their new place, a new
  // one fades and slides in, a gone one fades out where it was, a mark that went away
  // fades, and the card eases to its new height. Focus stays on the same tile.
  function regallery(content) {
    const grid = content.querySelector(".tiles");
    if (!grid) return;
    const card = content.parentElement, height = card.offsetHeight;
    const was = new Map([...grid.children].map((x) => [x.dataset.key, {
      el: x, rect: x.getBoundingClientRect(), top: x.offsetTop, left: x.offsetLeft, width: x.offsetWidth,
      badge: x.querySelector(".tile-badge:not(.gone)"),
    }]));
    const focused = grid.contains(document.activeElement) && document.activeElement.closest("[data-key]")?.dataset.key;
    const next = gallery()[1];
    grid.replaceWith(next);
    if (focused) {
      const match = next.querySelector(`[data-key="${CSS.escape(focused)}"]`) || next.lastElementChild;
      (match?.querySelector("button") || match)?.focus({ preventScroll: true });
    }
    if (reduced.matches) return;
    for (const x of next.children) {
      const old = was.get(x.dataset.key);
      if (!old) {
        x.animate([{ opacity: 0, transform: "translateY(-4px)" }, { opacity: 1, transform: "none" }], { duration: 220, easing: cssVar("--enter") });
        continue;
      }
      const dy = old.rect.top - x.getBoundingClientRect().top;
      if (Math.abs(dy) >= 0.5) x.animate([{ transform: `translateY(${dy}px)` }, { transform: "none" }], GLIDE);
      const badge = x.querySelector(".tile-badge");
      if (old.badge && !badge) {
        // the mark went away (it was seen, or the update installed): it fades out
        const fading = old.badge.cloneNode(true);
        x.querySelector("strong").append(fading);
        fading.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 160, easing: cssVar("--exit"), fill: "forwards" })
          .finished.then(() => fading.remove(), () => fading.remove());
      } else if (badge && !old.badge) {
        badge.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 200, easing: cssVar("--enter") });
      }
    }
    for (const [key, old] of was) {
      if (next.querySelector(`:scope > [data-key="${CSS.escape(key)}"]`)) continue;
      // gone (deleted from Downloads meanwhile): it fades where it was, out of the flow
      Object.assign(old.el.style, { position: "absolute", top: `${old.top}px`, left: `${old.left}px`, width: `${old.width}px`, pointerEvents: "none" });
      old.el.inert = true;
      content.append(old.el);
      old.el.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 160, easing: cssVar("--exit"), fill: "forwards" })
        .finished.then(() => old.el.remove(), () => old.el.remove());
    }
    glideCardHeight(card, height);
  }

  let heightGlide;
  function glideCardHeight(card, from) {
    heightGlide?.cancel();
    const to = card.offsetHeight;
    if (Math.abs(to - from) < 1) return;
    const glide = card.animate([{ height: `${from}px` }, { height: `${to}px` }], GLIDE);
    heightGlide = glide;
    glide.finished.then(() => { if (heightGlide === glide) heightGlide = null; }, () => {});
  }

  // ---------- widget downloads (.lunawidget files in Downloads; see kind_package.rs) ----------
  // Poll only while the gallery or an installed widget's card is visible.
  let downloadsHere = [], downloadWatch = 0;
  function watchDownloads(on) {
    if (!on) {
      clearInterval(downloadWatch);
      downloadWatch = 0;
    } else if (!downloadWatch) {
      downloadWatch = setInterval(loadDownloads, 2000);
      loadDownloads();
    }
  }
  // `early`: when Settings opens, so the gallery has them from its first frame
  async function loadDownloads(early = false) {
    if (!early && (els.settings.hidden || (showing !== "add" && !selectedWidget()))) return watchDownloads(false);
    const next = await invoke("list_downloads").catch(() => null);
    if (!next || JSON.stringify(next) === JSON.stringify(downloadsHere)) return;
    downloadsHere = next;
    if (showing === "add") refreshShortcuts(true);
    else if (!els.settings.hidden && selectedWidget()) renderCard();
  }
  function selectedWidget() {
    return kindOf(shortcuts.find((s) => s.target === showing)?.kind);
  }
  function updateFor(id) {
    const installed = kindOf(id);
    return installed && downloadsHere.find((d) => d.id === id && d.version > installed.version);
  }
  let updating = false;
  async function runUpdate(download, control) {
    if (updating) return;
    updating = true;
    if (control) control.setAttribute("aria-disabled", "true");
    try {
      await installDownload(download);
    } catch (e) {
      showNote(`Couldn't update widget: ${e}`);
    } finally {
      updating = false;
      control?.removeAttribute("aria-disabled");
    }
  }
  // A download you don't want: to the Recycle Bin, and off the gallery.
  async function discardDownload(download) {
    try {
      await invoke("discard_download", { file: download.file, fingerprint: download.fingerprint });
    } catch (e) {
      if (e !== "download-changed") return showNote(`Couldn't remove the download: ${e}`, 5000);
    }
    await loadDownloads(true);
  }
  // Hovering a New tile: the mark fades, and stays seen next time.
  function markSeen(download, tag) {
    const key = `${download.id}@${download.version}`;
    const seen = settings.seenDownloads || [];
    if (seen.includes(key)) return;
    tag.classList.add("gone");
    // only downloads still waiting are remembered, so the list never grows without bound
    const waiting = new Set(downloadsHere.map((d) => `${d.id}@${d.version}`));
    saveSettings({ seenDownloads: [...seen.filter((s) => waiting.has(s)), key] });
  }
  // Install or update a widget, then refresh the installed metadata and gallery.
  async function installDownload(download) {
    try {
      await invoke("install_download", { file: download.file, fingerprint: download.fingerprint });
    } catch (e) {
      if (e !== "download-changed") throw e;
      await loadDownloads(true);
      if (showing === `add:kind:${download.id}`) show("add");
      showNote("The download changed. Choose it again.");
      return null;
    }
    downloadsHere = downloadsHere.filter((d) => d.id !== download.id);
    await loadKinds();
    return kindOf(download.id);
  }

  function closeBubbleMenu(focus = false) {
    if (!actionFlyout) return;
    const { menu, trigger } = actionFlyout;
    actionFlyout = null;
    menu.remove();
    trigger.setAttribute("aria-expanded", "false");
    if (focus && trigger.isConnected) trigger.focus({ preventScroll: true });
    flushRefresh();
  }

  // An active optional bubble's right-click actions: change it (through the shared
  // new-chat setup, returning here on Back) or take it off Luna's menu.
  function activeActions(b) {
    const back = b.key;
    const change = b.sc.kind
      ? { label: "Edit widget", disabled: !kindOf(b.sc.kind), hint: "This widget isn't installed", run: () => openKindSetup({ edit: kindOf(b.sc.kind), back }) }
      : /^https?:\/\//i.test(b.sc.target)
        ? { label: "Customize website…", run: () => openKindSetup({ url: b.sc.target, back }) }
        : { label: "Customize app…", run: () => openKindSetup({ app: b.sc.name || b.sc.target, back }) };
    return [change, { label: "Remove", run: () => changeShortcut(b, "remove") }];
  }

  // `onClick`: the trigger's click opens the menu too (a ⋯ or a removed tile); an active
  // tile's click shows its card instead, so only right-click and the keyboard open it.
  function bindBubbleMenu(item, trigger, actions, { centered = false, onClick = true } = {}) {
    trigger.setAttribute("aria-haspopup", "menu");
    trigger.setAttribute("aria-expanded", "false");
    const open = () => {
      closeList();
      closeBubbleMenu();
      const clip = bubbleEl.querySelector(".clip");
      const menu = el("div", "bubble-action-flyout");
      menu.setAttribute("role", "menu");
      menu.setAttribute("aria-label", "Bubble actions");
      actionFlyout = { menu, trigger, item, top: item.getBoundingClientRect().top };
      trigger.setAttribute("aria-expanded", "true");
      clip.append(menu);
      let preferBelow;
      const draw = (confirm) => {
        const run = (action) => {
          closeBubbleMenu(true);
          action.run();
        };
        // An action with `final` asks once more: Cancel, or its final label (and `warn`: what
        // else goes with it, said plainly before you choose).
        const contents = [];
        if (confirm) {
          contents.push(button("Cancel", "", () => draw()), button(confirm.final, "danger", () => run(confirm)));
        } else {
          contents.push(...actions.map((action) => {
            const control = button(action.label, action.final ? "danger" : "",
              () => action.final ? draw(action) : run(action));
            control.disabled = !!action.disabled;
            if (action.disabled && action.hint) control.title = action.hint;
            return control;
          }));
        }
        for (const control of contents) control.setAttribute("role", "menuitem");
        const warning = confirm?.warn ? el("p", "menu-warn", confirm.warn) : null;
        menu.replaceChildren(...(warning ? [warning] : []), ...contents);
        const bounds = clip.getBoundingClientRect(), anchor = item.getBoundingClientRect(), gap = 8;
        menu.style.maxWidth = Math.max(0, bounds.width - gap * 2) + "px";
        menu.style.maxHeight = Math.max(0, bounds.height - gap * 2) + "px";
        const below = anchor.bottom - bounds.top + gap;
        const above = anchor.top - bounds.top - menu.offsetHeight - gap;
        const fitsBelow = below + menu.offsetHeight <= bounds.height - gap;
        const fitsAbove = above >= gap;
        if (preferBelow == null || (preferBelow && !fitsBelow) || (!preferBelow && !fitsAbove)) {
          preferBelow = fitsBelow || !fitsAbove;
        }
        const top = preferBelow ? below : above;
        menu.classList.toggle("up", !preferBelow); // it slides in from the side it opens on
        const fit = (start, room) => Math.max(gap, Math.min(start, room - gap));
        // Center removed-bubble actions in the panel; gallery actions stay by their row.
        const x = centered ? (bounds.width - menu.offsetWidth) / 2 : anchor.right - bounds.left - menu.offsetWidth;
        menu.style.left = fit(x, bounds.width - menu.offsetWidth) + "px";
        menu.style.top = fit(top, bounds.height - menu.offsetHeight) + "px";
        menu.querySelector("button:not(:disabled)")?.focus({ preventScroll: true });
      };
      draw();
    };
    if (onClick) trigger.addEventListener("click", () => actionFlyout?.trigger === trigger ? closeBubbleMenu(true) : open());
    item.addEventListener("contextmenu", (event) => { event.preventDefault(); open(); });
    item.addEventListener("keydown", (event) => {
      if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) return;
      event.preventDefault();
      open();
    });
  }

  document.addEventListener("pointerdown", (event) => {
    if (actionFlyout && !actionFlyout.menu.contains(event.target) && !actionFlyout.trigger.contains(event.target)) closeBubbleMenu();
  }, true);
  document.addEventListener("keydown", (event) => {
    if (!actionFlyout) return;
    // arrow keys move between its actions, as in Luna's dropdowns
    const moves = { ArrowDown: 1, ArrowUp: -1, Home: "first", End: "last" };
    if (event.key in moves) {
      event.preventDefault();
      const items = [...actionFlyout.menu.querySelectorAll("button:not(:disabled)")];
      const at = items.indexOf(document.activeElement), move = moves[event.key];
      const next = move === "first" ? 0 : move === "last" ? items.length - 1 : (at + move + items.length) % items.length;
      return items[next]?.focus({ preventScroll: true });
    }
    if (event.key !== "Escape" && event.key !== "Tab") return;
    closeBubbleMenu(true);
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
  }, true);
  els.settings.addEventListener("scroll", (event) => {
    if (event.target !== els.settings.querySelector(".sheet-body")) return;
    // A scroll queued before a menu opened can arrive after it; close only when its
    // anchor really moved, so a menu never vanishes the moment it appears.
    const moved = (anchor, top) => Math.abs(anchor.getBoundingClientRect().top - top) > 1;
    if (actionFlyout && moved(actionFlyout.item, actionFlyout.top)) closeBubbleMenu();
    if (openList && els.settings.contains(openList.btn) && moved(openList.btn, openList.top)) closeList();
  }, true);
  window.addEventListener("resize", () => closeBubbleMenu());

  async function deleteGalleryKind(id, row) {
    if (changingShortcuts) return;
    changingShortcuts = true;
    try {
      const next = await invoke("delete_kind", { id });
      const active = next.shortcuts, archived = next.archivedShortcuts;
      settings = { ...settings, shortcuts: active, archivedShortcuts: archived,
        menuOrder: next.menuOrder, seenDownloads: next.seenDownloads };
      if (row.isConnected && !reduced.matches) dust(row);
      kindsHere = { ...kindsHere, kinds: kindsHere.kinds.filter((k) => k.id !== id) };
      arrangeGrid(active, archived, retainedLooks(active, archived));
      setTimeout(loadLooks, 400);
    } catch (e) {
      showNote(`Couldn't delete widget: ${e}`, 5000);
    } finally {
      changingShortcuts = false;
    }
  }
  // the one thing each needs: a website's address, an app's name, a kind's name
  function addStep(what) {
    // a widget: installed, or a download that Add installs first
    const entry = what.startsWith("kind:") ? galleryWidgets().find((e) => e.kind.id === what.slice(5)) : null;
    let k = what.startsWith("kind:") ? entry?.kind || kindOf(what.slice(5)) : null;
    const back = button("", "back-link", () => show("add"));
    back.innerHTML = '<svg viewBox="0 0 24 24"><path d="m15 5-7 7 7 7"/></svg>';
    back.setAttribute("aria-label", "Back");
    const title = el("strong", "", k ? k.name : what === "web" ? "Website" : "App");
    const head = el("div", "card-head row");
    head.append(back, title);
    const field = el("input", "field");
    field.type = "text";
    field.placeholder = k ? "Name" : what === "web" ? "example.com" : "App name or path";
    if (k) field.value = k.name;
    if (what === "web") field.value = setupFor.url || "";
    if (what === "app") field.value = setupFor.app || "";
    field.setAttribute("aria-label", k ? "Bubble name" : what === "web" ? "Website address" : "App name or path");
    const error = el("p", "bubble-error");
    error.hidden = true;
    error.setAttribute("role", "alert");
    // a widget: what it can do, before you add it, and whether this Luna can run it
    const caps = k ? (entry?.download?.caps || k.caps) : null;
    const needs = needsWords(caps);
    const sites = caps?.network || [];
    const add = button(what === "web" ? "Add website" : what === "app" ? "Add app" : sites.length ? "Allow and add" : "Add", "btn primary", async () => {
      const value = field.value.trim();
      if (what !== "app") {
        if (needs) return;
        try {
          if (entry?.download) {
            add.disabled = field.disabled = true;
            const installed = await installDownload(entry.download);
            if (installed === null) {
              add.disabled = field.disabled = false;
              return;
            }
            k = installed;
            // (installed now: a retry after a failed Allow must not reinstall the recycled download)
            entry.download = null;
          }
          // (the sites it asks for are allowed as you add it: the button said so)
          if (k && sites.length) await allowSites(k.id, sites, caps?.background === true);
          addBubble(what, k, value);
        } catch (err) {
          error.textContent = err.message || String(err);
          error.hidden = false;
          add.disabled = field.disabled = false;
        }
        return;
      }
      if (!value || full()) return;
      add.disabled = field.disabled = custom.disabled = true;
      error.hidden = true;
      try {
        const target = await invoke("find_app", { input: value });
        if (!field.isConnected || showing !== "add:app" || $("settings").hidden) return;
        addBubble(what, k, target, value);
      } catch (err) {
        if (!field.isConnected) return;
        error.textContent = String(err);
        error.hidden = false;
      } finally {
        add.disabled = field.disabled = false;
        custom.disabled = !field.value.trim();
        if (!error.hidden && field.isConnected) field.focus();
      }
    });
    field.addEventListener("keydown", (e) => e.key === "Enter" && add.click());
    const row = el("div", "card-form");
    row.append(field, add);
    const parts = [head];
    if (caps) {
      const line = el("p", "kind-caps", capsWords(caps).join(" · "));
      line.setAttribute("aria-label", `${k.name} can: ${capsWords(caps).join(", ")}`);
      parts.push(line);
    }
    parts.push(row, error);
    if (needs) {
      // made for a newer Luna: say so, and don't offer to add it
      error.textContent = `${needs}. Update Luna in Settings, Version.`;
      error.hidden = false;
      add.disabled = field.disabled = true;
    }
    let custom;
    if (what === "web" || what === "app") {
      custom = button(what === "web" ? "Create a custom website bubble…" : "Create a custom app bubble…", "link-btn shortcut-customize", async () => {
        const input = field.value.trim();
        if (!input) return;
        if (what === "app") add.disabled = field.disabled = custom.disabled = true;
        error.hidden = true;
        try {
          if (what === "web") return openKindSetup({ url: websiteAddress(input) });
          await invoke("find_app", { input });
          if (field.isConnected && showing === "add:app" && !$("settings").hidden) openKindSetup({ app: input });
        } catch (err) {
          error.textContent = String(err);
          error.hidden = false;
        } finally {
          add.disabled = field.disabled = false;
          custom.disabled = !field.value.trim();
        }
      });
      custom.disabled = !field.value.trim();
      field.addEventListener("input", () => { custom.disabled = !field.value.trim(); });
      parts.push(custom);
    }
    if (k) {
      // where its file is kept, quietly; Change: Windows' folder picker
      const dir = keepIn || kindsHere.keepIn;
      const line = el("p", "keep-line");
      line.title = dir;
      line.append(`Kept in ${shortPath(dir)} · `, button("Change", "link-btn", changeKeep));
      parts.push(line);
    }
    return parts;
  }
  async function changeKeep() {
    let dir = null;
    try {
      dir = await invoke("pick_folder", { title: "Where it keeps its file" });
    } catch (_) {}
    if (dir) keepIn = dir;
    renderCard();
  }
  // a kind's file: named after it (made safe for a file name), not one another bubble keeps
  function fileFor(k, name) {
    const dir = keepIn || kindsHere.keepIn, sep = sepOf(dir);
    const base = name.replace(/[\\/:*?"<>|]+/g, " ").replace(/\s+/g, " ").trim() || k.name;
    for (let n = 1; ; n++) {
      const path = `${dir}${sep}${n > 1 ? `${base} ${n}` : base}${k.ext}`;
      if (![...shortcuts, ...archivedShortcuts].some((s) => s.target.toLowerCase() === path.toLowerCase())) return path;
    }
  }
  function websiteAddress(value) {
    const target = value.replace(/^"|"$/g, "");
    try {
      if (!target || /\s/.test(target)) throw new Error();
      const url = new URL(/^[a-z][a-z\d+.-]*:\/\//i.test(target) ? target : `https://${target}`);
      if (!["http:", "https:"].includes(url.protocol) || url.username || url.password) throw new Error();
      return /^https?:\/\//i.test(target) ? target : `https://${target}`;
    } catch (_) {
      throw new Error("Enter a website address.");
    }
  }

  function addBubble(what, k, value, appName = "") {
    if (changingShortcuts || full() || (!k && !value)) return;
    if (k && bubbleOf(k.id)) throw new Error(`${k.name} already has its bubble.`);
    const address = what === "web" ? websiteAddress(value) : value;
    const sc = k ? { name: value || k.name, target: fileFor(k, value), kind: k.id } : { name: appName, target: address };
    if (archivedShortcuts.some((s) => s.target.toLowerCase() === sc.target.toLowerCase())) {
      throw new Error("It's already here as a faded bubble. Select it to restore it.");
    }
    if (shortcuts.some((s) => s.target.toLowerCase() === sc.target.toLowerCase())) {
      throw new Error("That bubble is already on Luna.");
    }
    // its tile glides into her row, and the card crossfades to it: added
    const row = $("menu-row"), first = gridSnapshot(row);
    shortcuts.push(sc);
    setupFor = {};
    renderShortcuts(true);
    glideGrid(row, first);
    show(sc.target);
    saveShortcuts();
  }
  async function loadKinds() {
    try {
      const next = (await invoke("list_kinds")) || kindsHere;
      if (JSON.stringify(next) === JSON.stringify(kindsHere)) return;
      kindsHere = next;
    } catch (_) { return; }
    refreshShortcuts(true);
  }
  // `force`: the lists changed, so redraw even when the icons did not.
  async function loadLooks(force = false) {
    try {
      const next = (await invoke("bubble_looks")) || looks;
      if (!force && JSON.stringify(next) === JSON.stringify(looks)) return;
      looks = next;
    } catch (_) {
      if (!force) return;
    }
    refreshShortcuts(force);
  }

  // Drag one along to move it (the others make room); a tap is a tap.
  function holdToMove(li, tap) {
    const btn = li.querySelector("button");
    btn.addEventListener("pointerdown", (e) => {
      if (e.button !== 0) return;
      const row = $("menu-row"), x0 = e.clientX, y0 = e.clientY;
      let moving = false, grab = [0, 0];
      btn.setPointerCapture(e.pointerId);
      // where it sits (its own place in the row, without the drag's offset)
      const middle = () => {
        li.style.transform = "";
        const r = li.getBoundingClientRect();
        return [r.left + r.width / 2, r.top + r.height / 2];
      };
      const move = (ev) => {
        if (!moving && Math.hypot(ev.clientX - x0, ev.clientY - y0) < 5) return;
        if (!moving) {
          const [mx, my] = middle();
          grab = [x0 - mx, y0 - my];
          li.classList.add("moving");
        }
        moving = true;
        // the place it's over: before the bubble whose middle it's passed (where each one
        // sits, not where it's drawn while it slides out of the way)
        const box = row.getBoundingClientRect();
        const others = [...row.querySelectorAll(".mb:not(.add, .removed)")].filter((x) => x !== li);
        const before = others.find((o) => {
          const left = box.left + o.offsetLeft - row.offsetLeft, top = box.top + o.offsetTop - row.offsetTop;
          return ev.clientY < top + o.offsetHeight && (ev.clientY < top || ev.clientX < left + o.offsetWidth / 2);
        });
        const anchor = before || row.querySelector(".mb.add, .mb.removed");
        if (li.nextElementSibling !== anchor) slide(row, () => placeBefore(row, li, anchor));
        // it follows the pointer, held where you took hold of it
        const [mx, my] = middle();
        li.style.transform = `translate(${ev.clientX - grab[0] - mx}px, ${ev.clientY - grab[1] - my}px)`;
      };
      let over = false;
      const done = (ev) => {
        if (over) return;
        over = true;
        btn.removeEventListener("pointermove", move);
        btn.removeEventListener("pointerup", done);
        btn.removeEventListener("pointercancel", done);
        btn.removeEventListener("lostpointercapture", done);
        if (!moving) return ev.type === "pointerup" && tap();
        li.classList.remove("moving");
        li.style.transform = "";
        const order = [...row.querySelectorAll(".mb:not(.add, .removed)")].map((x) => x.dataset.key);
        settings.menuOrder = order;
        saveSettings({ menuOrder: order });
      };
      btn.addEventListener("pointermove", move);
      btn.addEventListener("pointerup", done);
      btn.addEventListener("pointercancel", done);
      btn.addEventListener("lostpointercapture", done);
    });
  }
  // `li` just before `anchor`: by moving the others round it, never it (moving the one held
  // would let go of the pointer)
  function placeBefore(row, li, anchor) {
    const items = [...row.children], from = items.indexOf(li), to = anchor ? items.indexOf(anchor) : items.length;
    if (to > from + 1) li.before(...items.slice(from + 1, to));
    else if (to < from) li.after(...items.slice(to, from));
  }
  // the others slide to their new places (the one being moved follows the pointer)
  function slide(row, change) {
    const items = [...row.children].filter((x) => !x.classList.contains("moving"));
    const was = new Map(items.map((x) => [x, x.getBoundingClientRect()]));
    change();
    for (const x of items) {
      const a = was.get(x), b = x.getBoundingClientRect();
      if (!a || (a.left === b.left && a.top === b.top)) continue;
      x.animate([{ transform: `translate(${a.left - b.left}px, ${a.top - b.top}px)` }, { transform: "none" }], { duration: reduced.matches ? 0 : 180, easing: "cubic-bezier(0.2, 0, 0, 1)" });
    }
  }

  // a new kind: the chat, with a start on asking for one (how they're made is beside them)
  function openKindSetup(next = {}) {
    setupFor = next;
    show("add:custom");
  }

  let setupCount = 0;
  function kindSetup() {
    const head = el("div", "card-head row");
    const { url, app, edit } = setupFor;
    const back = button("", "back-link", () => show(setupFor.back || (url ? "add:web" : app ? "add:app" : "add")));
    back.setAttribute("aria-label", "Back");
    back.innerHTML = '<svg viewBox="0 0 24 24"><path d="m15 5-7 7 7 7"/></svg>';
    head.append(back, el("strong", "", url ? "Custom website bubble" : app ? "Custom app bubble" : edit ? "Edit widget" : "Make your own"));
    const options = el("div", "kind-setup");
    const current = sel.worktree;
    const folders = el("select", "field");
    const label = el("span", "kind-project-label", "Project");
    label.id = `kind-project-${++setupCount}`; // unique: a fading copy may still be on screen
    const placeholder = el("option", "", "Choose a project");
    placeholder.value = "";
    placeholder.disabled = true;
    placeholder.hidden = true;
    folders.append(placeholder);
    const available = new Map(projects.map((p) => [p.path, p.name]));
    if (current && !available.has(current)) available.set(current, lastPart(current));
    for (const [path, name] of available) {
      const option = el("option", "", name || lastPart(path));
      option.value = path;
      option.dataset.detail = path;
      option.dataset.path = "true";
      folders.append(option);
    }
    folders.value = current || "";
    options.append(label, folders);
    const picker = enhanceSelect(folders, { labelledBy: label.id });
    let starting = false;
    const start = button("Continue in new chat", "btn primary", async () => {
      if (!folders.value || starting) return;
      starting = start.disabled = true;
      picker.disabled = true;
      const request = panelRequest, guide = kindsHere.folder;
      try {
        const project = folders.value;
        await applySelection({ ...sel, project: project === current ? sel.project || project : project, worktree: project, conversation: "" });
        if (request !== panelRequest) return;
        await present("chat");
        // one shape for every draft: the guide's rules, the scope, then what you want
        const sep = sepOf(guide);
        els.input.value = `Read ${guide}${sep}README.md and follow its rules for agents. ` + (edit
          ? `Change only the existing widget folder ${guide}${sep}${edit.id}: keep its ID and data, and raise its kind.json version.\nWhat I want to change: `
          : `Work only in one new folder there, and change nothing else.\n` + (url
            ? `Make me a custom Luna bubble for this website: ${url}\nWhat I want it to do: `
            : app ? `Make me a custom Luna bubble for this app: ${JSON.stringify(app)}\nWhat I want it to do: `
            : "Make me a new kind of bubble for Luna: "));
        autosize();
        els.input.focus();
        els.input.setSelectionRange(els.input.value.length, els.input.value.length);
      } catch (err) {
        showNote(String(err));
      } finally {
        starting = picker.disabled = false;
        start.disabled = !folders.value;
      }
    });
    start.disabled = !folders.value;
    folders.addEventListener("change", () => { start.disabled = !folders.value || starting; });
    options.append(start);
    return [head, options];
  }

  // bubbles apply straight away: add one and it's on Luna the next time you click her
  async function saveShortcuts() {
    // (then their pictures, as her menu has them now)
    changingShortcuts = true;
    try {
      if (await saveSettings({ shortcuts: shortcuts.map((x) => ({ ...x })) })) return await loadLooks(true);
      shortcuts = (settings.shortcuts || []).map((x) => ({ ...x }));
      renderShortcuts();
    } finally {
      changingShortcuts = false;
    }
  }
  let customAgents = [];
  // each agent you added: its name, where it stands, and the next step (Install, Sign in)
  function renderCustomAgents() {
    const ul = $("custom-agent-list");
    ul.innerHTML = "";
    for (const a of customAgents) {
      const li = document.createElement("li");
      li.className = "bubble-row";
      li.title = `${a.command} ${a.args}`;
      li.innerHTML = `<span class="bubble-name"><span></span><small>Checking…</small></span><button class="btn tiny" hidden></button><button class="icon-btn danger" aria-label="Remove"><svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6 6 18"/></svg></button>`;
      li.querySelector(".bubble-name > span").textContent = a.name;
      li.querySelector(".icon-btn.danger").addEventListener("click", async () => {
        await poof(li);
        customAgents = customAgents.filter((x) => x !== a);
        renderCustomAgents();
        saveCustomAgents();
        agentNote("");
      });
      ul.append(li);
      showReadiness("custom:" + a.id, li.querySelector("small"), li.querySelector(".btn"));
    }
  }
  // Where an agent stands, in a few words, and the button for the one thing to do next.
  // The same everywhere: Settings and the line above the chat box.
  const setupWaiting = new Set();
  async function readiness(id) {
    try {
      return await invoke("agent_status", { id });
    } catch (_) {
      return null;
    }
  }
  function nextStep(r, name) {
    if (!r) return { text: "", step: "" };
    if (!r.installed && r.needs) return { text: `Needs ${r.needs} first`, step: "prereq", label: `Get ${r.needs}` };
    if (!r.installed) return r.canInstall ? { text: "Not installed", step: "install", label: "Install" } : { text: "Not found · check its command", step: "" };
    if (r.signedIn === false) return { text: "Sign in once to use it", step: "login", label: "Sign in" };
    if (r.signedIn === null && r.canSignIn) return { text: "Installed · sign in if it asks", step: "login", label: "Sign in", optional: true };
    return { text: r.how ? `Ready · ${r.how}` : "Ready", step: "" };
  }
  async function showReadiness(id, textEl, btn) {
    const name = (agents.find((x) => x.id === id) || {}).name || "It";
    if (setupWaiting.has(id)) {
      textEl.textContent = "Finish in the window that opened";
      btn.hidden = true;
      return;
    }
    const n = nextStep(await readiness(id), name);
    textEl.textContent = n.text;
    btn.hidden = !n.step;
    if (n.step) {
      btn.textContent = n.label;
      btn.onclick = () => setUp(id, n.step);
    }
  }
  async function setUp(id, step) {
    try {
      await invoke("agent_setup", { id, step });
    } catch (e) {
      return showNote(String(e), 5000);
    }
    if (step !== "prereq") setupWaiting.add(id);
    refreshReadiness();
  }
  // you closed a setup window: check again everywhere
  listen("agents-changed", () => {
    setupWaiting.clear();
    refreshReadiness();
  });
  function refreshReadiness() {
    if (!els.settings.hidden) renderCustomAgents();
    renderAgentSetup();
  }
  // above the chat box: only when the agent you're chatting with isn't ready yet
  async function renderAgentSetup() {
    const bar = $("agent-setup");
    if (!isCustom(sel.agent)) return (bar.hidden = true);
    const id = sel.agent;
    const name = agentName(id);
    if (setupWaiting.has(id)) {
      $("agent-setup-text").textContent = `Finish setting up ${name} in the window that opened`;
      $("agent-setup-btn").hidden = true;
      bar.hidden = false;
      return;
    }
    const r = await readiness(id);
    if (sel.agent !== id) return;
    const n = nextStep(r, name);
    bar.hidden = !n.step || n.optional;
    if (bar.hidden) return;
    $("agent-setup-text").textContent = { prereq: `${name} needs ${r && r.needs} to install`, install: `${name} isn't installed yet`, login: `Sign in to ${name} once to use it` }[n.step];
    const btn = $("agent-setup-btn");
    btn.hidden = false;
    btn.textContent = n.label;
    btn.onclick = () => setUp(id, n.step);
  }
  // A preset adds that tool at once; the form adds any other. Either way it's saved straight
  // away and its row says where it stands, with the next step (Install, Sign in) right there.
  const agentNote = (text) => ($("agent-note").textContent = text);
  async function addAgent(name, command, args) {
    if (customAgents.some((a) => a.command === command && a.args === args)) return agentNote(`${name} is already here`);
    let id = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "agent";
    while (customAgents.some((a) => a.id === id)) id += "-2";
    customAgents.push({ id, name, command, args });
    agentNote("");
    await saveCustomAgents();
    renderCustomAgents();
  }
  $("agent-presets").addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (b) addAgent(b.textContent.trim(), b.dataset.cmd, b.dataset.args);
  });
  $("btn-add-agent").addEventListener("click", async () => {
    const name = $("new-agent-name").value.trim();
    const command = $("new-agent-cmd").value.trim();
    const args = $("new-agent-args").value.trim();
    if (!name || !command) return agentNote("Add a name and a command");
    for (const f of ["new-agent-name", "new-agent-cmd", "new-agent-args"]) $(f).value = "";
    await addAgent(name, command, args);
  });
  // your agents apply straight away (like bubbles and projects): they're in the chat at once
  async function saveCustomAgents() {
    if (!(await saveSettings({ customAgents: customAgents.map((a) => ({ ...a })) }))) {
      customAgents = (settings.customAgents || []).map((a) => ({ ...a }));
      return renderCustomAgents();
    }
    try {
      agents = await invoke("get_agents");
      // the one you were chatting with was removed: back to Pi
      if (isCustom(sel.agent) && !agents.some((x) => x.id === sel.agent)) {
        sel.agent = "pi";
        sel.conversation = "";
        await loadConversations();
        await applySelection();
      }
      renderAgents();
    } catch (e) {
      showNote(String(e), 5000);
    }
  }
  // Settings' switches, and the setting each one is
  const SWITCHES = [
    ["set-wander", "wander"],
    ["set-perch", "perch"],
    ["set-talk-greetings", "talkGreetings"],
    ["set-talk-agent", "talkAgent"],
    ["set-talk-wellbeing", "talkWellbeing"],
  ];
  // The version she is, and a newer one when her releases have it (a tap opens its page)
  let newer = null;
  function showVersion(info) {
    $("version").textContent = info.current;
    newer = info.newer;
    $("btn-update").hidden = !newer;
    if (newer) $("update-text").textContent = `Get version ${newer.version}`;
  }
  $("btn-update").addEventListener("click", () => newer && invoke("open_link", { url: newer.url }));
  listen("update-available", (e) => showVersion({ current: $("version").textContent, newer: e.payload }));
  // Settings' controls show what's saved (also after a save that didn't go through)
  function showSettings() {
    $("set-idle").value = settings.idleMinutes;
    for (const [id, key] of SWITCHES) $(id).checked = settings[key];
    $("set-speed").value = settings.speed;
    fill($("set-speed"));
    setSize(settings.catScale);
    showTheme();
    $("set-claude-path").value = settings.claudePath || "";
    $("set-pi-path").value = settings.piPath || "";
    showAgentPaths();
  }
  function showAgentPaths() {
    const a = agents.find((x) => x.id === "claude");
    const p = agents.find((x) => x.id === "pi");
    // a location only shows when Luna couldn't find the program (or you set one yourself)
    $("claude-path-row").hidden = !!(a && a.path) && !settings.claudePath;
    $("pi-path-row").hidden = !!(p && p.path) && !settings.piPath;
  }
  function showVersionSection() {
    const body = els.settings.querySelector(".sheet-body");
    body.scrollTop = body.scrollHeight;
  }
  // `prefs`: the settings Luna sent with the opening (then nothing is waited for)
  async function openSettings(toVersion, request, prefs = null) {
    const version = invoke("update_info").catch(() => null);
    prefs = prefs || await invoke("get_settings");
    const info = toVersion ? await version : null;
    if (request !== panelRequest) return;
    settings = prefs;
    showSettings();
    if (info) showVersion(info);
    else if (!toVersion) version.then((value) => {
      if (value && request === panelRequest) showVersion(value);
    });
    customAgents = (settings.customAgents || []).map((a) => ({ ...a }));
    shortcuts = (settings.shortcuts || []).slice(0, maxShortcuts()).map((x) => ({ ...x }));
    archivedShortcuts = (settings.archivedShortcuts || []).map((x) => ({ ...x }));
    renderShortcuts();
    loadKinds();
    loadLooks();
    loadDownloads(true);
    renderCustomAgents();
    agentNote("Tap one to add it, or add any agent that speaks ACP. For another tool, put {prompt} where your message goes.");
    els.settings.hidden = false;
    retarget();
  }
  function closeSettings() {
    // opened from Luna's bubbles: Settings has nothing to do with the chat, so the whole
    // Settings bubble tucks straight back into her (the chat never shows)
    if (settingsFromMenu) return goBackToLuna();
    els.settings.hidden = true;
    retarget();
    reportChatView();
  }
  $("btn-settings-close").addEventListener("click", closeSettings);
  // Esc is Back, everywhere: one step at a time toward Luna.
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    if (!els.widget.hidden) return goBackToLuna();
    if (!els.settings.hidden) return closeSettings();
    if (pickerOpen()) return setPicker(false);
    goBackToLuna();
  });
  async function removeProject(path) {
    const extraProjects = (settings.extraProjects || []).filter((p) => !samePath(p, path));
    const hiddenProjects = [...(settings.hiddenProjects || []).filter((p) => !samePath(p, path)), path];
    if (!(await saveSettings({ extraProjects, hiddenProjects }))) return "Couldn't remove the project";
    // Removing a project doesn't interrupt the chat you're in or any background chat.
    await loadProjects();
    return true;
  }

  async function addFolder() {
    let path;
    try {
      path = await invoke("pick_folder");
    } catch (e) {
      return showNote(String(e), 4000);
    }
    if (!path) return;
    const extraProjects = [...(settings.extraProjects || []).filter((p) => !samePath(p, path)), path];
    const hiddenProjects = (settings.hiddenProjects || []).filter((p) => !samePath(p, path));
    if (!(await saveSettings({ extraProjects, hiddenProjects }))) return;
    await loadProjects();
    const project = projects.find((p) => samePath(p.path, path));
    if (project && project.path !== sel.project) {
      els.project.value = project.path;
      els.project.dispatchEvent(new Event("change"));
    }
  }
  $("btn-add-folder").addEventListener("click", addFolder);
  $("btn-home").addEventListener("click", () => invoke("bring_cat_back"));
  let chosenSize = 1;
  function setSize(v) {
    chosenSize = [0.75, 1, 1.25].reduce((a, b) => (Math.abs(b - v) < Math.abs(a - v) ? b : a));
    for (const b of $("set-size").querySelectorAll("button")) b.setAttribute("aria-checked", String(parseFloat(b.dataset.size) === chosenSize));
  }
  $("set-size").addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b) return;
    setSize(parseFloat(b.dataset.size));
    if (chosenSize !== settings.catScale) saveSetting({ catScale: chosenSize });
  });
  // Appearance: System, Light or Dark, at once (and Luna and her pages with it)
  const markTheme = () => {
    for (const b of $("set-theme").querySelectorAll("button")) b.setAttribute("aria-checked", String(b.dataset.theme === themeChoice));
  };
  // (what's saved: also after a save that didn't go through)
  const showTheme = () => (applyTheme(settings.theme), markTheme());
  $("set-theme").addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b || b.dataset.theme === themeChoice) return;
    applyTheme(b.dataset.theme);
    markTheme();
    saveSetting({ theme: b.dataset.theme });
  });
  $("btn-quit").addEventListener("click", () => invoke("quit_app"));
  // Everything in Settings applies as you change it, like the rest of Luna. Switches and
  // choices save on the tap; typed values when you leave the box or press Enter. If a save
  // doesn't go through, the control goes back to what's saved (and the note says why).
  const saveSetting = async (patch) => (await saveSettings(patch)) || (showSettings(), false);
  for (const [id, key] of SWITCHES) $(id).addEventListener("change", (e) => saveSetting({ [key]: e.target.checked }));
  $("set-speed").addEventListener("input", (e) => fill(e.target));
  $("set-speed").addEventListener("change", (e) => saveSetting({ speed: parseFloat(e.target.value) }));
  $("set-idle").addEventListener("change", (e) => {
    const v = Math.min(240, Math.max(0, parseInt(e.target.value || "0", 10) || 0));
    e.target.value = v;
    if (v !== settings.idleMinutes) saveSetting({ idleMinutes: v });
  });
  for (const [id, key] of [["set-claude-path", "claudePath"], ["set-pi-path", "piPath"]]) {
    $(id).addEventListener("change", async (e) => {
      const v = e.target.value.trim();
      e.target.value = v;
      if (v === (settings[key] || "") || !(await saveSetting({ [key]: v }))) return;
      // the chat's Agent row knows straight away whether the program is there now
      agents = await invoke("get_agents");
      renderAgents();
    });
  }
  // Enter in a typed setting is done: it saves (via change) and steps out of the box
  for (const id of ["set-idle", "set-claude-path", "set-pi-path"]) {
    $(id).addEventListener("keydown", (e) => {
      if (e.key === "Enter") e.target.blur();
    });
  }

  // ---------- Luna's own dropdowns ----------
  // The real <select> stays (hidden) as the source of truth, so the rest of the code is
  // unchanged; this draws the button and the list.
  const CHEV = '<svg viewBox="0 0 24 24"><path d="m6 9 6 6 6-6"/></svg>';
  const TICK = '<svg class="tick" viewBox="0 0 24 24"><path d="m5 12.5 4.5 4.5L19 7.5"/></svg>';
  let openList = null;
  function closeList(focusBtn) {
    if (!openList) return;
    const { list, btn } = openList;
    openList = null;
    btn.setAttribute("aria-expanded", "false");
    list.remove();
    if (focusBtn) btn.focus({ preventScroll: true });
    flushRefresh();
  }
  // `extra.search`: with more than this many choices, a search box at the top of the list.
  // `extra.onDelete(value)`: choices marked data-deletable get a delete button, after a
  // "Delete?" in the row itself (it resolves true when deleted, or with why not).
  function enhanceSelect(sel, extra = {}) {
    const wrap = document.createElement("div");
    wrap.className = "select-wrap";
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "select-btn";
    btn.setAttribute("aria-haspopup", "listbox");
    if (extra.labelledBy) btn.setAttribute("aria-labelledby", extra.labelledBy);
    btn.setAttribute("aria-expanded", "false");
    btn.innerHTML = `<span></span>${CHEV}`;
    sel.before(wrap);
    wrap.append(btn, sel);
    sel.tabIndex = -1;
    const label = () => {
      const o = sel.options[sel.selectedIndex];
      btn.querySelector("span").textContent = o ? o.textContent : "";
    };
    // keep the button's text right however the value changes
    const desc = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, "value");
    Object.defineProperty(sel, "value", { get() { return desc.get.call(this); }, set(v) { desc.set.call(this, v); label(); } });
    new MutationObserver(label).observe(sel, { childList: true, subtree: true });
    sel.addEventListener("change", label);
    label();

    function open() {
      closeList();
      const clip = bubbleEl.querySelector(".clip");
      const list = document.createElement("div");
      list.className = "select-list";
      list.setAttribute("role", "listbox");
      let opts = [];
      for (const o of sel.options) {
        if (o.hidden) continue;
        const d = document.createElement("div");
        d.className = "opt";
        d.setAttribute("role", "option");
        d.innerHTML = `${TICK}<span class="opt-text"><span></span><small></small></span>`;
        d.querySelector(".opt-text > span").textContent = o.textContent;
        d.dataset.label = o.textContent;
        const small = d.querySelector("small");
        if (o.dataset.path) small.classList.add("path");
        if (o.dataset.detail) {
          const b = document.createElement("bdi");
          b.dir = "ltr";
          b.textContent = o.dataset.detail;
          small.append(b);
        } else small.remove();
        d.title = o.dataset.detail ? `${o.textContent}\n${o.dataset.detail}` : o.textContent;
        d.setAttribute("aria-selected", String(o.value === sel.value));
        if (o.disabled) d.setAttribute("aria-disabled", "true");
        d.dataset.value = o.value;
        d.addEventListener("pointermove", () => setActive(opts.indexOf(d)));
        d.addEventListener("click", () => choose(d));
        if (extra.onDelete && o.dataset.deletable) {
          const del = document.createElement("button");
          del.className = "icon-btn opt-del danger";
          del.setAttribute("aria-label", extra.deleteLabel || "Delete");
          del.title = extra.deleteLabel || "Delete";
          del.innerHTML = TRASH;
          del.addEventListener("click", (e) => (e.stopPropagation(), askDelete(d, o)));
          d.append(del);
        }
        opts.push(d);
        list.append(d);
      }
      // a search at the top (every word you type has to appear); `extra.more(q)` looks further
      // afield as you type, and what it finds joins the list: matches among these, and rows
      // of its own under "Elsewhere" ({label, detail, said?, title?, pick})
      let query = null;
      if (extra.search !== undefined && opts.length > extra.search) {
        const box = document.createElement("label");
        box.className = "list-search";
        box.innerHTML = `<svg viewBox="0 0 24 24"><circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/></svg><input type="text" autocomplete="off" spellcheck="false" />`;
        query = box.querySelector("input");
        query.placeholder = extra.placeholder || "Search";
        const none = document.createElement("div");
        none.className = "list-none";
        none.textContent = "Nothing matches";
        none.hidden = true;
        const more = document.createElement("div");
        let moreTimer = 0, moreSeq = 0;
        // the line that matched, under a find
        const said = (words) => {
          const sm = document.createElement("small");
          sm.className = "said";
          sm.append(words);
          return sm;
        };
        const shown = () => opts.some((d) => !d.hidden);
        query.addEventListener("input", () => {
          const q = query.value.trim();
          const words = q.toLowerCase().split(/\s+/).filter(Boolean);
          // what was found for earlier words goes
          opts = opts.filter((d) => !d._pick);
          more.replaceChildren();
          for (const said of list.querySelectorAll(".opt .said")) said.remove();
          for (const d of opts) {
            const label = d.querySelector(".opt-text > span");
            d.hidden = !!words.length && !words.every((w) => d.textContent.toLowerCase().includes(w));
            // the words you looked for stand out, here as everywhere
            if (label) label.replaceChildren(marked(d.dataset.label, words));
          }
          const looking = !!extra.more && !!words.length;
          // while it looks further, a quiet line says so (under whatever is here already)
          if (looking) more.append(Object.assign(document.createElement("div"), { className: "list-none", textContent: "Looking everywhere…" }));
          none.hidden = looking || shown();
          setActive(opts.findIndex((d) => !d.hidden));
          clearTimeout(moreTimer);
          if (!looking) return;
          const seq = ++moreSeq;
          moreTimer = setTimeout(async () => {
            const found = await extra.more(q).catch(() => null);
            if (seq !== moreSeq || !openList || openList.list !== list) return; // typed on, or closed
            more.replaceChildren();
            if (found) {
              // matches here by what was said: shown, with the line that matched
              for (const m of found.also) {
                const d = opts.find((x) => x.dataset.value === m.value);
                if (!d) continue;
                d.hidden = false;
                if (m.said) d.querySelector(".opt-text").append(said(m.said));
              }
              if (found.rows.length) {
                const g = document.createElement("div");
                g.className = "grp";
                g.textContent = "Elsewhere";
                more.append(g);
              }
              for (const r of found.rows) {
                const d = document.createElement("div");
                d.className = "opt found-opt";
                d.setAttribute("role", "option");
                d.innerHTML = `${TICK}<span class="opt-text"><span></span><small></small></span>`;
                d.querySelector(".opt-text > span").append(r.label);
                d.querySelector("small").textContent = r.detail;
                if (r.said) d.querySelector(".opt-text").append(said(r.said));
                if (r.title) d.title = r.title;
                d._pick = r.pick;
                d.addEventListener("pointermove", () => setActive(opts.indexOf(d)));
                d.addEventListener("click", () => choose(d));
                opts.push(d);
                more.append(d);
              }
            }
            none.hidden = shown();
            if (!opts[active] || opts[active].hidden) setActive(opts.findIndex((d) => !d.hidden));
          }, 220);
        });
        list.prepend(box);
        list.append(none, more);
      }
      // "Delete?" right in the row: Keep puts it back, Delete removes it
      function askDelete(d, o) {
        const was = [...d.childNodes];
        d.classList.add("asking");
        d.replaceChildren();
        const [keep, del] = confirmButtons(extra.deleteLabel || "Delete", true);
        const question = document.createElement("span");
        question.className = "opt-ask";
        question.textContent = extra.deleteQuestion || "Delete this one?";
        d.append(question);
        d.append(keep, del);
        const back = () => {
          d.classList.remove("asking");
          d.replaceChildren(...was);
        };
        keep.addEventListener("click", (e) => (e.stopPropagation(), back()));
        del.addEventListener("click", async (e) => {
          e.stopPropagation();
          const ok = await extra.onDelete(o.value);
          if (ok !== true) {
            // why not, right there, then the row comes back
            d.querySelector(".opt-ask").textContent = ok || "Couldn't delete it";
            keep.remove();
            del.remove();
            return setTimeout(back, 2600);
          }
          await poof(d);
          opts.splice(opts.indexOf(d), 1);
          d.remove();
        });
        del.focus({ preventScroll: true });
      }
      // place it under the button, or above when there's more room there
      const cb = clip.getBoundingClientRect();
      // as wide as its whole row, so names and folders show in full
      const row = (btn.closest(".item") || btn).getBoundingClientRect();
      const bb = { left: row.left, width: row.width, top: btn.getBoundingClientRect().top, bottom: btn.getBoundingClientRect().bottom };
      const below = cb.bottom - bb.bottom - 10;
      const above = bb.top - cb.top - 10;
      const up = below < 160 && above > below;
      list.style.left = `${bb.left - cb.left}px`;
      list.style.width = `${bb.width}px`;
      list.style.maxHeight = `${Math.max(90, Math.min(260, up ? above : below))}px`;
      if (up) {
        list.classList.add("up");
        list.style.bottom = `${cb.bottom - bb.top + 4}px`;
      } else list.style.top = `${bb.bottom - cb.top + 4}px`;
      clip.append(list);
      btn.setAttribute("aria-expanded", "true");
      if (query) query.focus({ preventScroll: true });
      let active = Math.max(0, opts.findIndex((d) => d.getAttribute("aria-selected") === "true"));
      function setActive(i) {
        if (i < 0 || i >= opts.length || opts[i].hidden) return;
        opts[active] && opts[active].classList.remove("active");
        active = i;
        opts[active].classList.add("active");
      }
      setActive(active);
      opts[active] && opts[active].scrollIntoView({ block: "nearest" });
      function choose(d) {
        if (d.getAttribute("aria-disabled") === "true" || d.classList.contains("asking")) return;
        if (d._pick) {
          closeList(true);
          return d._pick();
        }
        const changed = sel.value !== d.dataset.value;
        sel.value = d.dataset.value;
        closeList(true);
        if (changed) sel.dispatchEvent(new Event("change"));
        else if (extra.onReselect) extra.onReselect(d.dataset.value);
      }
      const step = (dir) => {
        for (let i = active + dir; i >= 0 && i < opts.length; i += dir) if (!opts[i].hidden) return setActive(i);
      };
      openList = { list, btn, top: btn.getBoundingClientRect().top, keys(e) {
        // Let search type spaces and dropdown action buttons handle their own activation.
        if (e.target === query && e.key === " ") return;
        if (e.target.closest?.("button") && list.contains(e.target) && (e.key === "Enter" || e.key === " ")) return;
        if (e.key === "ArrowDown") step(1);
        else if (e.key === "ArrowUp") step(-1);
        else if (e.key === "Enter" || e.key === " ") opts[active] && choose(opts[active]);
        else if (e.key === "Escape" || e.key === "Tab") closeList(e.key === "Escape");
        else return;
        e.preventDefault();
        e.stopPropagation();
        opts[active] && opts[active].scrollIntoView({ block: "nearest" });
      } };
    }
    btn.addEventListener("click", () => (openList && openList.btn === btn ? closeList() : open()));
    btn.addEventListener("keydown", (e) => {
      if (!openList && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
        e.preventDefault();
        open();
      }
    });
    return btn;
  }
  document.addEventListener("keydown", (e) => openList && openList.keys(e), true);
  document.addEventListener("pointerdown", (e) => {
    if (openList && !openList.list.contains(e.target) && !openList.btn.contains(e.target)) closeList();
  }, true);
  enhanceSelect(els.project, {
    onDelete: removeProject, deleteLabel: "Remove", deleteQuestion: "Remove from Luna?",
  });
  enhanceSelect(els.worktree);
  enhanceSelect(els.conversation, {
    search: 0, placeholder: "Search all conversations", onDelete: deleteConversation,
    deleteQuestion: "Delete this conversation?", more: findEverywhere,
    onReselect: (id) => enterConversation({ ...sel, conversation: id }),
  });

  // ---------- widgets: the bubbles you added ----------
  // Each one is built from what it points at, never from which app it is: a site shows what
  // it's playing (any site, from the standard media information),
  // a program or file a way to open it.
  const svg = (paths, cls = "") => `<svg viewBox="0 0 24 24"${cls ? ` class="${cls}"` : ""}>${paths}</svg>`;
  const ICON = {
    prev: svg('<path d="M18 6 9 12l9 6Z" fill="currentColor" stroke="none"/><path d="M6 6v12"/>'),
    next: svg('<path d="m6 6 9 6-9 6Z" fill="currentColor" stroke="none"/><path d="M18 6v12"/>'),
    play: svg('<path d="M8 5.5v13a1 1 0 0 0 1.5.86l10.4-6.5a1 1 0 0 0 0-1.72L9.5 4.64A1 1 0 0 0 8 5.5Z"/>'),
    pause: svg('<rect x="6.5" y="5" width="4" height="14" rx="1.2"/><rect x="13.5" y="5" width="4" height="14" rx="1.2"/>'),
    volume: svg('<path d="M4 9.5h3.5L12 6v12l-4.5-3.5H4Z"/><path d="M15.5 9a4 4 0 0 1 0 6"/>'),
    note: svg('<path d="M9 18V6l10-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="16.5" cy="16" r="2.5"/>'),
  };
  const clock = (s) => {
    s = Math.max(0, Math.floor(s || 0));
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = String(s % 60).padStart(2, "0");
    return h ? `${h}:${String(m).padStart(2, "0")}:${r}` : `${m}:${r}`;
  };
  let widget = null; // { index, info, player? }
  let widgetPoll = 0, widgetTick = 0, seeking = false, lastVolumeSent = 0;
  // Position samples come from the media page. Animate between polls, but don't
  // keep guessing if the page stops reporting (the visible panel polls once a second).
  const MAX_MEDIA_SAMPLE_AGE = 1500;
  let playing = null, playingAt = 0, playingStamped = false, shownSecond = -1;

  // A kind page that asked to be kept (`luna.keepWarm`) is parked out of sight, paused,
  // instead of being thrown away, so its bubble opens with its content already drawn. Only
  // one is parked; `widget` stays the one on show (or last shown), never the parked one.
  let parked = null;
  const dropParked = () => { parked?.frame?.remove(); parked = null; };
  function closeWidget() {
    clearInterval(widgetPoll);
    cancelAnimationFrame(widgetTick);
    widgetPoll = widgetTick = 0;
    seeking = false;
    shownSecond = -1;
    if (widget?.keepWarm && widget.frame?.isConnected) {
      pauseKind(widget);
      if (parked !== widget) dropParked();
      parked = widget;
    } else widget?.frame?.remove();
    widget = null;
    els.widget.hidden = true;
    useSize("bubble");
  }
  // `ready`: what Luna sent with the opening (its details, or why it can't open), so the
  // bubble pops straight away; asked for only when it wasn't sent
  async function openWidget(index, justSignedIn, request, ready = null) {
    closeWidget();
    let info = ready?.widget;
    if (ready?.widgetError) info = { name: "", widget: { kind: "missing" }, error: String(ready.widgetError) };
    if (!info) {
      try {
        info = await invoke("widget_info", { index });
      } catch (e) {
        info = { name: "", widget: { kind: "missing" }, error: String(e) };
      }
    }
    if (request !== panelRequest) return;
    const warm = parked?.frame?.isConnected ? parked : null;
    const reuse = warm && info.widget.kind === "kind" && info.kindVersion > 0 &&
      warm.info.kindVersion === info.kindVersion && warm.info.target === info.target &&
      warm.info.widget.id === info.widget.id && warm.info.widget.url === info.widget.url;
    if (reuse) parked = null;
    else dropParked();
    widget = reuse ? Object.assign(warm, { index, info, background: false }) : { index, info, signedInAt: justSignedIn ? performance.now() : 0 };
    $("widget-title").textContent = info.name || "";
    const open = $("btn-widget-open");
    const openLabel = ({ kind: "Open file", web: "Open full page", app: "Open app", file: "Open file", folder: "Open folder" }[info.widget.kind] || "Open");
    open.hidden = info.widget.kind === "missing";
    open.title = openLabel;
    open.setAttribute("aria-label", openLabel);
    $("btn-widget-volume").hidden = info.widget.kind !== "web";
    $("btn-widget-account").hidden = true;
    useSize(info.widget.kind === "web" ? "player" : "bubble");
    els.widget.hidden = false;
    if (!reuse) widgetBody.textContent = "";
    if (info.widget.kind === "web") {
      setPlaying(info.state);
      renderWeb();
      // the page reports when something changes; while you're looking, ask once a second too
      // (a hidden page's own timers slow right down)
      const ask = () => invoke("widget_act", { index, action: "report" }).catch(() => {});
      ask();
      widgetPoll = setInterval(() => shown && widget && ask(), 1000);
      runDeck();
    } else if (info.widget.kind === "kind") {
      if (reuse) {
        // (moving or re-adding a frame would reload it: clear around it instead)
        for (const n of [...widgetBody.childNodes]) if (n !== widget.frame) n.remove();
        resumeWarmKind(widget);
      } else renderKind();
    } else if (info.widget.kind === "missing") {
      widgetBody.innerHTML = `<p class="widget-empty"></p>`;
      widgetBody.firstChild.textContent = info.error || "That bubble was removed.";
    } else {
      renderOpener();
    }
    snapHeight();
  }

  // what a page says only counts while it's on its own site (not on a sign-in page, say)
  const siteTail = (h) => String(h || "").toLowerCase().split(".").slice(-2).join(".");
  const onItsSite = (state) => !state || !state.site || !widget.info.widget.url || siteTail(state.site) === siteTail(new URL(widget.info.widget.url).hostname);
  function setPlaying(state) {
    if (!widget) return;
    if (!onItsSite(state)) state = null;
    widget.info.state = state || null;
    playing = state?.media ? { ...state.media } : null;
    playingStamped = Number.isFinite(state?.sampledAt);
    const age = playingStamped ? Math.max(0, Date.now() - state.sampledAt) : 0;
    // A stale cached state can supply the title and last position while we ask for a
    // fresh one, but we don't know what happened since it was taken.
    const fresh = age <= MAX_MEDIA_SAMPLE_AGE;
    if (playing && !fresh) playing.advancing = false;
    playingAt = performance.now() - (fresh ? age : 0);
  }
  listen("widget-state", (e) => {
    const p = e.payload || {};
    if (!widget || widget.info.label !== p.label) return;
    setPlaying(p.state);
    renderWeb();
  });

  // a site: a turntable. What's playing turns on the record (its artwork is the label) and
  // the arm swings over while it plays; beside it the title, the time and the controls.
  // Below, a search: it asks the site itself, and you pick from its results.
  function renderWeb() {
    if (widget.player) return updatePlayer();
    widgetBody.innerHTML = `
      <div class="w-stage">
      <div class="deck">
        <div class="turntable" aria-hidden="true">
          <div class="record"><div class="label"></div></div>
          <div class="arm"><i class="pivot"></i><i class="rod"></i><i class="head"></i></div>
        </div>
        <div class="deck-side">
          <div class="np-head"><div class="np-title"></div><div class="np-sub"></div></div>
          <input type="range" class="track" id="w-seek" min="0" max="1" step="1" value="0" aria-label="Position" />
          <div class="times"><span id="w-at"></span><span id="w-dur"></span></div>
          <div class="controls">
            <div class="transport">
              <button class="icon-btn" id="w-prev" aria-label="Previous">${ICON.prev}</button>
              <button class="icon-btn play" id="w-play" aria-label="Play"></button>
              <button class="icon-btn" id="w-next" aria-label="Next">${ICON.next}</button>
            </div>
            <label class="volume" id="w-vol-row" aria-label="Volume">${ICON.volume}<input type="range" class="track" id="w-vol" min="0" max="1" step="0.01" /></label>
          </div>
        </div>
      </div>
      <ul class="w-found" id="w-found"></ul>
      </div>
      <div class="w-signin" id="w-signin" hidden><span>Sign in to use your own account</span><button class="btn tiny" id="w-signin-btn">Sign in</button></div>
      <form class="w-search" id="w-search" data-luna>
        ${svg('<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/>')}
        <input type="text" id="w-q" autocomplete="off" spellcheck="false" />
      </form>`;
    $("w-q").placeholder = `Search ${widget.info.name}`;
    const act = (action, value, text) => invoke("widget_act", { index: widget.index, action, value, text }).catch((e) => showNote(String(e), 4000));
    $("w-prev").addEventListener("click", () => act("prev"));
    $("w-next").addEventListener("click", () => act("next"));
    $("w-play").addEventListener("click", () => {
      if (!playing) return;
      // answer at once; the page confirms a moment later
      playing.t = currentTime();
      playing.playing = !playing.playing;
      // The button answers at once. Wait for the media page to confirm it can advance.
      playing.advancing = false;
      playingAt = performance.now();
      updatePlayer();
      act(playing.playing ? "play" : "pause");
    });
    const seek = $("w-seek");
    seek.addEventListener("input", () => {
      seeking = true;
      $("w-at").textContent = clock(seek.value);
      fill(seek);
    });
    seek.addEventListener("change", () => {
      seeking = false;
      if (!playing || playing.timingPending) return;
      playing.t = Number(seek.value);
      playingAt = performance.now();
      tickTime();
      act("seek", playing.t);
    });
    const vol = $("w-vol");
    vol.addEventListener("input", () => {
      volumeLater();
      fill(vol);
      if (playing) playing.volume = Number(vol.value);
      const now = performance.now();
      if (now - lastVolumeSent > 60) {
        lastVolumeSent = now;
        act("volume", Number(vol.value));
      }
    });
    vol.addEventListener("change", () => act("volume", Number(vol.value)));
    // choosing what to play: as you type, the site's own suggestions; Enter (or a
    // suggestion) brings its results; picking one plays it. All without leaving Luna.
    const q = $("w-q");
    let typing = 0;
    q.addEventListener("input", () => {
      clearTimeout(typing);
      const text = q.value.trim();
      typing = setTimeout(() => act("suggest", null, text.length >= 2 ? text : ""), text ? 260 : 0);
    });
    $("w-search").addEventListener("submit", (e) => {
      e.preventDefault();
      const text = q.value.trim();
      if (!text) return;
      clearTimeout(typing);
      widget.searched = text;
      act("search", null, text);
    });
    q.addEventListener("keydown", (e) => {
      // Esc first clears the search, then (next time) goes back
      if (e.key === "Escape" && q.value) {
        e.stopPropagation();
        q.value = "";
        widget.searched = "";
        act("suggest", null, "");
      }
    });
    widget.act = act;
    // sign in: the site's own sign-in, shown inside Luna; she remembers it like a browser
    $("w-signin-btn").addEventListener("click", () => {
      act("signin");
      setTimeout(openPage, 200);
    });
    widget.player = true;
    updatePlayer();
  }
  function currentTime() {
    if (!playing) return 0;
    const elapsed = Math.max(0, performance.now() - playingAt);
    const rate = Number.isFinite(playing.rate) ? playing.rate : 1;
    const advance = (playing.advancing ?? playing.playing)
      ? Math.min(elapsed, playingStamped ? MAX_MEDIA_SAMPLE_AGE : Infinity) * rate / 1000 : 0;
    return Math.max(0, Math.min(playing.dur || Infinity, playing.t + advance));
  }
  // under the search: the site's suggestions, or its results (with their pictures)
  function renderFound(found) {
    const ul = $("w-found");
    const q = $("w-q");
    if (!ul || !q) return;
    const typed = q.value.trim();
    const kind = found && found.kind;
    // an answer for older text (you've typed on since) changes nothing
    const stale = !!(found && kind && typed && found.q !== typed && !(kind !== "suggestions" && found.q === widget.searched));
    if (stale) return;
    const current = !!(found && kind && typed);
    // the page reports every second: only rebuild when something actually changed
    const key = current ? JSON.stringify(found) : "";
    if (ul.dataset.key === key) return;
    ul.dataset.key = key;
    // it fades out with what it last showed (rebuilt only when it shows something new)
    if (!current) return ul.classList.remove("open");
    ul.replaceChildren();
    ul.classList.add("open");
    const row = (cls) => {
      const li = document.createElement("li");
      li.className = cls;
      ul.append(li);
      return li;
    };
    if (kind === "searching") return (row("w-quiet").textContent = "Searching…");
    if (kind === "suggestions") {
      if (!found.items.length) return ul.classList.remove("open");
      for (const text of found.items) {
        const b = document.createElement("button");
        b.innerHTML = `${svg('<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/>')}<span></span>`;
        b.querySelector("span").textContent = text;
        b.addEventListener("click", () => {
          q.value = text;
          widget.searched = text;
          widget.act("search", null, text);
        });
        row("w-sugg").append(b);
      }
      return;
    }
    if (!found.items.length) return (row("w-quiet").textContent = `Nothing to play for “${found.q}”`);
    found.items.forEach((it, i) => {
      const b = document.createElement("button");
      b.innerHTML = `<span class="w-thumb"></span><span class="w-res-text"><span class="w-res-title"></span><span class="w-res-sub"></span></span>`;
      if (it.art) {
        const img = document.createElement("img");
        img.alt = "";
        img.src = it.art;
        img.onerror = () => img.remove();
        b.querySelector(".w-thumb").append(img);
      } else b.querySelector(".w-thumb").innerHTML = ICON.note;
      b.querySelector(".w-res-title").textContent = it.title;
      b.querySelector(".w-res-sub").textContent = it.sub;
      b.title = it.sub ? `${it.title}\n${it.sub}` : it.title;
      b.addEventListener("click", () => {
        widget.act("pick", i);
        q.value = "";
        widget.searched = "";
        ul.classList.remove("open");
      });
      row("w-res").append(b);
    });
  }
  function updatePlayer() {
    if (!widget || !widget.player) return;
    const m = playing;
    const st = widget.info.state;
    renderFound(st && st.found);
    // signed in: an account button in the top bar (for signing out)
    $("btn-widget-account").hidden = !(st && st.signIn === false && st.site);
    // just signed in: say so for a moment; otherwise offer sign-in while it's needed
    const welcome = widget.signedInAt && performance.now() - widget.signedInAt < 4000;
    const row = $("w-signin");
    if (widget.askingSignOut) return;
    const showRow = !!(welcome || (st && st.signIn));
    // a line that's leaving keeps its words while it folds away
    if (showRow) {
      row.classList.toggle("done", !!welcome);
      row.querySelector("span").textContent = welcome ? "Signed in. Play whatever you like." : "Sign in to use your own account";
      $("w-signin-btn").hidden = !!welcome;
    }
    setFolded(row, showRow);
    if (welcome && !widget.welcomeTimer) {
      widget.welcomeTimer = setTimeout(() => {
        if (!widget) return;
        // it fades and folds away; the glass follows it down, frame by frame
        foldAway(row, () => {
          if (!widget) return;
          widget.signedInAt = 0;
          widget.welcomeTimer = 0;
          updatePlayer();
        });
      }, 4000 - (performance.now() - widget.signedInAt));
    }
    const deck = widgetBody.querySelector(".deck");
    deck.classList.toggle("playing", !!(m && m.playing));
    if (m && m.playing && !widgetTick) runDeck();
    deck.classList.toggle("idle", !m);
    // the record's label: the artwork, or a plain label with a note
    const label = widgetBody.querySelector(".label");
    const art = (m && m.art) || "";
    if (label.dataset.art !== art) {
      label.dataset.art = art;
      if (!art) {
        for (const old of label.querySelectorAll("img")) old.classList.add("going");
        setTimeout(() => label.querySelectorAll("img.going").forEach((x) => x.remove()), 400);
      } else {
        const el = new Image();
        el.alt = "";
        el.onload = () => {
          if (label.dataset.art !== art) return;
          for (const old of label.querySelectorAll("img")) old.classList.add("going");
          label.append(el);
          requestAnimationFrame(() => el.classList.add("in"));
          setTimeout(() => label.querySelectorAll("img.going").forEach((x) => x.remove()), 400);
        };
        el.src = art;
      }
    }
    widgetBody.querySelector(".np-title").textContent = m ? m.title || (st && st.title) || widget.info.name : st ? "Nothing playing" : "Starting";
    widgetBody.querySelector(".np-sub").textContent = m ? [m.artist, m.album].filter(Boolean).join(" · ") || (st && st.site) || "" : st ? "Search, or open it to browse" : "Getting ready";
    const play = $("w-play");
    const showing = m && m.playing ? "pause" : "play";
    if (play.dataset.icon !== showing) {
      play.dataset.icon = showing;
      play.innerHTML = ICON[showing];
      play.setAttribute("aria-label", showing === "pause" ? "Pause" : "Play");
    }
    play.disabled = !m;
    $("w-prev").disabled = !(m && m.canPrev);
    $("w-next").disabled = !(m && m.canNext);
    const seek = $("w-seek");
    seek.disabled = !(m && m.dur) || m.timingPending;
    seek.max = Math.max(1, (m && m.dur) || 1);
    $("w-dur").textContent = m ? (m.dur ? clock(m.dur) : m.timingPending ? "—" : "Live") : "";
    if (m?.timingPending) {
      // Never leave the previous song's progress visible under a new title.
      seeking = false;
      seek.value = 0;
      fill(seek);
      $("w-at").textContent = "—";
      shownSecond = -1;
    }
    const vol = $("w-vol");
    if (m && document.activeElement !== vol) {
      vol.value = m.volume;
      fill(vol);
    }
    if (!m) {
      seek.value = 0;
      fill(seek);
      $("w-at").textContent = "";
      shownSecond = -1;
    }
    tickTime();
  }
  // Sign out: a "Sign out of …?" in the sign-in row, then the site's sign-in cookies go
  $("btn-widget-account").addEventListener("click", () => {
    if (!widget || widget.askingSignOut) return;
    const row = $("w-signin");
    if (!row) return;
    widget.askingSignOut = true;
    if (row.hidden || row.dataset.fold === "out") foldIn(row);
    row.classList.remove("done");
    const text = row.querySelector("span");
    const btn = $("w-signin-btn");
    text.textContent = `Sign out of ${widget.info.name}?`;
    btn.hidden = true;
    const [keep, out] = confirmButtons("Sign out");
    const actions = document.createElement("span");
    actions.className = "w-ask";
    actions.append(keep, out);
    row.append(actions);
    const finish = () => {
      actions.remove();
      if (widget) widget.askingSignOut = false;
      updatePlayer();
    };
    keep.addEventListener("click", finish);
    out.addEventListener("click", async () => {
      text.textContent = "Signing out…";
      actions.remove();
      try {
        await invoke("widget_sign_out", { index: widget.index });
      } catch (e) {
        showNote(String(e), 5000);
      }
      if (widget) widget.askingSignOut = false;
      updatePlayer();
    });
  });
  // A line coming into or leaving a panel folds open or shut (its words fading in after it
  // opens, or out before it shuts), and the bubble's edge follows it exactly, frame by frame:
  // nothing jumps and nothing is left to catch up.
  const FOLD_MS = 420;
  function follow(ms, then, el) {
    const t0 = performance.now();
    // the newest fold wins: an earlier one finishing late changes nothing
    const token = el ? (el._fold = (el._fold || 0) + 1) : 0;
    (function step() {
      if (el && el._fold !== token) return;
      if (raf) cancelAnimationFrame(raf);
      raf = 0;
      H = target = want();
      V = 0;
      applyH();
      if (performance.now() - t0 < ms + 40) return requestAnimationFrame(step);
      then();
      snapHeight();
    })();
  }
  function setFolded(el, show) {
    const now = el.hidden ? "out" : "in";
    const going = el.dataset.fold; // "in" / "out" while it moves
    if ((going || now) === (show ? "in" : "out")) return;
    show ? foldIn(el) : foldAway(el, () => {});
  }
  function foldIn(el) {
    if (reduced.matches) return (el.hidden = false);
    const gap = parseFloat(getComputedStyle(el.parentElement).rowGap) || 0;
    // from wherever it is (it may be half folded away)
    const from = el.hidden ? 0 : el.getBoundingClientRect().height;
    el.dataset.fold = "in";
    el.hidden = false;
    el.classList.remove("folding");
    el.style.height = el.style.marginTop = "";
    const h = el.offsetHeight;
    el.classList.add("folding", "still");
    el.style.height = `${from}px`;
    el.style.marginTop = from ? "0px" : `${-gap}px`;
    void el.offsetHeight;
    el.classList.remove("still", "folding");
    el.style.height = `${h}px`;
    el.style.marginTop = "0px";
    follow(FOLD_MS, () => {
      el.style.height = el.style.marginTop = "";
      delete el.dataset.fold;
    }, el);
  }
  function foldAway(el, done) {
    if (reduced.matches || el.hidden) {
      el.hidden = true;
      return done();
    }
    const gap = parseFloat(getComputedStyle(el.parentElement).rowGap) || 0;
    el.dataset.fold = "out";
    el.style.height = `${el.offsetHeight}px`;
    void el.offsetHeight;
    el.classList.add("folding");
    el.style.height = "0px";
    el.style.marginTop = `${-gap}px`;
    follow(FOLD_MS, () => {
      el.hidden = true;
      el.classList.remove("folding");
      el.style.height = el.style.marginTop = "";
      delete el.dataset.fold;
      done();
    }, el);
  }
  // the volume lives behind the speaker in the top bar: it shows in place of the controls,
  // and gives them back 3 s after you last touch it
  let volumeBack = 0;
  const volumeLater = () => {
    clearTimeout(volumeBack);
    volumeBack = setTimeout(() => {
      const c = widgetBody.querySelector(".controls");
      if (c && c.matches(":hover")) return volumeLater();
      if (c) c.classList.remove("show-volume");
    }, 3000);
  };
  $("btn-widget-volume").addEventListener("click", () => {
    const controls = widgetBody.querySelector(".controls");
    if (!controls) return;
    controls.classList.toggle("show-volume");
    if (controls.classList.contains("show-volume")) volumeLater();
  });
  // Every frame while the widget is open: the record turns (it speeds up and slows down
  // like a real one, rather than starting and stopping dead) and the time runs on.
  const TURN_S = 6; // one turn every 6 s at full speed
  let spin = 0, spinSpeed = 0, deckAt = 0;
  function runDeck() {
    cancelAnimationFrame(widgetTick);
    deckAt = performance.now();
    const frame = (t) => {
      if (!widget) return;
      const dt = Math.min(0.05, (t - deckAt) / 1000);
      deckAt = t;
      const want = playing && playing.playing && !reduced.matches ? 360 / TURN_S : 0;
      // eased toward its speed: about half a second to spin up, a little longer to stop
      spinSpeed += (want - spinSpeed) * (1 - Math.exp(-dt / (want ? 0.35 : 0.5)));
      if (Math.abs(spinSpeed - want) < 0.05) spinSpeed = want;
      if (spinSpeed) {
        spin = (spin + spinSpeed * dt) % 360;
        const rec = widgetBody.querySelector(".record");
        if (rec) rec.style.transform = `rotate(${spin.toFixed(2)}deg)`;
      }
      tickTime();
      // nothing turning or running: rest until something plays again (see updatePlayer)
      if (!want && !spinSpeed) return (widgetTick = 0);
      widgetTick = requestAnimationFrame(frame);
    };
    widgetTick = requestAnimationFrame(frame);
  }
  function tickTime() {
    if (!widget || !widget.player || !playing || playing.timingPending || seeking) return;
    const seek = $("w-seek");
    if (!seek) return;
    const t = currentTime();
    // the bar moves smoothly (fractions of a second); the clock changes once a second
    seek.max = Math.max(1, playing.dur || 1);
    seek.step = "any";
    seek.value = t;
    fill(seek);
    const sec = Math.floor(t);
    if (sec !== shownSecond) {
      shownSecond = sec;
      $("w-at").textContent = clock(t);
    }
  }

  // ---------- a kind of bubble: its own page (a to-do list…: see ui/kinds/) ----------
  // The page runs sealed off in a frame, with Luna's kit; she answers what it asks here,
  // for its own bubble's file only. While you look, she checks once a second whether the
  // file changed elsewhere (an agent, an editor), and tells the page.
  // Her menu came out with the bubble tucked away: load a widget that asks for it
  // (`preload` in kind.json) out of sight, so choosing its bubble opens it ready. It
  // pauses once it has drawn itself, as a closed page does, and is dropped if another
  // panel opens instead.
  // A bubble was removed or its widget deleted: a page kept for it goes now.
  listen("widget-bubbles", (e) => {
    const live = new Set((e.payload || []).map((s) => JSON.stringify([s.kind, s.target])));
    const gone = (w) => w?.fileKey && !live.has(JSON.stringify([w.fileKey.kind, w.fileKey.target]));
    if (gone(parked)) dropParked();
    if (gone(widget) && !shown) { widget.frame?.remove(); widget = null; }
  });

  listen("bubble-preload", async (e) => {
    const index = Number(e.payload?.index);
    // (her menu comes out as a closing bubble reaches her: wait for it to finish)
    for (const start = performance.now(); shown && closing && performance.now() - start < 1500;) await new Promise((r) => setTimeout(r, 50));
    if (shown || !Number.isInteger(index)) return;
    const kept = [widget, parked].find((w) => w?.index === index && w.frame?.isConnected && (w.keepWarm || w.background));
    if (kept) return;
    const request = panelRequest;
    const info = await invoke("widget_info", { index }).catch(() => null);
    if (shown || request !== panelRequest || !info?.preload || info.widget.kind !== "kind" || !(info.kindVersion > 0)) return;
    closeWidget();
    dropParked();
    parked = { index, info, background: true };
    renderKind(parked, true);
  });

  function renderKind(w = widget, background = false) {
    const frame = document.createElement("iframe");
    frame.className = "kind-frame";
    frame.sandbox = "allow-scripts";
    frame.title = w.info.name || "";
    frame.src = w.info.widget.url;
    Object.assign(w, { frame, stamp: 0, fileKey: { kind: w.info.widget.id, target: w.info.target } });
    // its file is read while the page loads, not after
    if (w.info.preload) w.initialRead = invoke("widget_read", w.fileKey).catch(() => null);
    // (a preloaded page waits beside whatever was there, out of sight)
    if (background) widgetBody.append(frame);
    else widgetBody.replaceChildren(frame);
    if (!background) pollKind(w);
  }
  function pollKind(w) {
    widgetPoll = setInterval(() => shown && widget === w && !w.paused && keptChanged(w), 1000);
  }
  function pauseKind(w) {
    if (!w?.keepWarm || w.paused) return;
    w.paused = true;
    if (widget === w) { clearInterval(widgetPoll); widgetPoll = 0; }
    tellKind(w, { op: "kind-visible", visible: false });
  }
  const pauseWarmKind = () => pauseKind(widget);
  function resumeWarmKind(w) {
    w.paused = false;
    tellKind(w, kindLook());
    tellKind(w, { op: "kind-visible", visible: true });
    pollKind(w);
  }
  const tellKind = (w, m) => w.frame.contentWindow && w.frame.contentWindow.postMessage({ luna: 1, ...m }, "*");
  // her colours and sizes as they are now, for the page to take on
  function kindLook() {
    const cs = getComputedStyle(document.documentElement), vars = {};
    for (const name of cs) if (name.startsWith("--")) vars[name] = cs.getPropertyValue(name).trim();
    return { op: "look", vars, dark: isDark() };
  }
  document.addEventListener("luna-theme", () => widget && widget.frame && tellKind(widget, kindLook()));
  window.addEventListener("message", (e) => {
    const m = e.data, w = [widget, parked].find((x) => x?.frame && e.source === x.frame.contentWindow);
    if (!w || !m || m.luna !== 1) return;
    // a paused page may still finish loading what it shows; it can't act or save
    const reading = ["hello", "keep-warm", "ready", "read", "error"].includes(m.op) || (m.op === "preferences" && typeof m.data !== "string");
    if (w.paused && !reading) {
      // (a request it's waiting on is turned down, so it doesn't hang)
      if (m.id) tellKind(w, { re: m.id, error: "The widget is put away." });
      return;
    }
    const answer = (p) => p.then((value) => tellKind(w, { re: m.id, value }), (err) => tellKind(w, { re: m.id, error: String(err) }));
    if (m.op === "hello") tellKind(w, { ...kindLook(), desktopNotices: w.info.desktopNotices === true, version: w.info.lunaVersion || "" });
    // (errors are noted even from a page that's out of sight)
    else if (m.op === "error") invoke("widget_error", { ...w.fileKey, message: String(m.data).slice(0, 300) }).catch(() => {});
    else if (m.op === "keep-warm" && w.info.kindVersion > 0) {
      w.keepWarm = true;
      if (closing && w === widget) pauseKind(w);
    }
    else if (m.op === "ready") {
      if (w.background) pauseKind(w);
    }
    else if (m.op === "read") {
      const initial = w.initialRead;
      w.initialRead = null;
      const get = initial ? initial.then(k => k ?? invoke("widget_read", w.fileKey)) : invoke("widget_read", w.fileKey);
      answer(get.then(k => ((w.stamp = k.stamp), k.text)));
    }
    else if (m.op === "write") answer(invoke("widget_write", { ...w.fileKey, text: String(m.data) }).then((s) => void (w.stamp = s)));
    else if (m.op === "preferences") answer(invoke("widget_preferences", { ...w.fileKey, text: typeof m.data === "string" ? m.data : null }));
    // A parked or preloaded widget cannot make outbound requests.
    else if (m.op === "fetch") {
      answer(w === widget && shown ? invoke("widget_fetch", { ...w.fileKey, url: String(m.data) })
        : Promise.reject("Open the widget before contacting a website."));
    }
    else if (w !== widget && ["say", "hop", "animate", "open-link", "key"].includes(m.op)) return;
    else if (m.op === "open-link") {
      // Do not open on load or on a timer without recent input.
      if (!navigator.userActivation?.isActive) return;
      const now = Date.now();
      if (now - (w.linkAt || 0) < 1000) return;
      w.linkAt = now;
      invoke("open_link", { url: String(m.data) }).catch((e) => invoke("widget_error", { ...w.fileKey, message: `Couldn't open a link: ${e}` }).catch(() => {}));
    }
    else if (m.op === "say") showNote(String(m.data).slice(0, 160), 3500);
    else if (m.op === "hop") invoke("widget_hop").catch(() => {});
    // one of its own animations on Luna herself (the name picks a file in its folder)
    else if (m.op === "animate") {
      const d = m.data || {};
      answer(invoke("widget_animate", { ...w.fileKey, name: String(d.name ?? ""), text: String(d.text ?? "").slice(0, 120) }));
    }
    else if (m.op === "key" && m.data === "Escape") goBackToLuna();
    // (a bubble's page asking for what only its background page may do)
    else if (m.id && (m.op === "cache" || m.op === "notify")) tellKind(w, { re: m.id, error: "Only a widget's background page can do that." });
  });
  async function keptChanged(w) {
    const stamp = await invoke("widget_stamp", w.fileKey).catch(() => w.stamp);
    if (widget !== w || w.paused || stamp === w.stamp) return;
    const k = await invoke("widget_read", w.fileKey).catch(() => null);
    // (it may be the page's own save, landing meanwhile)
    if (!k || widget !== w || w.paused || k.stamp === w.stamp) return;
    w.stamp = k.stamp;
    tellKind(w, { op: "changed", text: k.text });
  }

  // a program or file: what it is, and Open
  function renderOpener() {
    widgetBody.innerHTML = `<p class="widget-path"></p><div class="widget-actions"><button class="btn primary" id="w-open">Open</button></div>`;
    widgetBody.querySelector(".widget-path").textContent = widget.info.widget.path;
    $("w-open").addEventListener("click", openPage);
  }

  // Open: a site's whole page, shown by Luna in place of the widget (it tucks away first);
  // anything else opens the usual way
  function openPage() {
    if (!widget || closing) return;
    const index = widget.index;
    if (widget.info.widget.kind !== "web") {
      invoke("widget_launch", { index }).catch(() => {});
      return closeBubble();
    }
    const request = ++panelRequest, showing = showingNow;
    closing = true;
    reportChatView();
    sinkIntoLuna("settle", null, async () => {
      if (request !== panelRequest) return;
      shown = false;
      await tuck("tuck_away", showing).catch(() => {});
      if (request === panelRequest) invoke("widget_page", { index }).catch((e) => showNote(String(e), 5000));
    });
  }
  $("btn-widget-open").addEventListener("click", openPage);
  $("btn-widget-back").addEventListener("click", () => goBackToLuna());



  // ---------- back: one step at a time, ending at Luna's menu ----------
  let settingsFromMenu = window.__LUNA_MODE === "settings";
  // Back: the bubble tucks into Luna, then her menu bubbles come out again. The page stays
  // loaded (hidden), so coming back to the chat is instant and nothing is lost.
  const goBackToLuna = () => {
    if (closing || !shown) return;
    panelRequest++;
    closing = true;
    pauseWarmKind();
    reportChatView();
    closeList();
    closeBubbleMenu();
    // one continuous motion: the bubble sinks into Luna, and as it reaches her, her
    // bubbles start popping out, so there's never a gap with nothing on screen
    const showing = showingNow;
    sinkIntoLuna(
      "settle",
      () => invoke("show_luna_menu").catch(() => {}),
      () => {
        shown = false;
        tuck("back_to_menu", showing).catch(() => win.close());
      }
    );
  };
  function waitForVisibleFrames(request) {
    return new Promise((resolve) => {
      let previous, missed = 0;
      const sample = (now) => {
        if (request !== panelRequest) return resolve();
        if (document.visibilityState === "hidden") {
          previous = undefined;
          missed = 0;
          document.addEventListener("visibilitychange", () => requestAnimationFrame(sample), { once: true });
          return;
        }
        // Give a resumed renderer a transparent frame before starting the clock.
        // Bound retries so a low refresh rate cannot prevent the entrance.
        if (previous !== undefined && (now - previous <= 34 || ++missed >= 2)) return resolve();
        previous = now;
        requestAnimationFrame(sample);
      };
      if (document.visibilityState === "hidden") sample(0);
      else requestAnimationFrame(sample);
    });
  }
  // Show the bubble as the chat or as Settings. Everything is switched while it's still
  // invisible (no fades, height set directly), and only then does it pop out of Luna, so
  // the chat and Settings never show through each other.
  async function present(mode, toVersion = false, request = ++panelRequest, ready = null, handoff = false) {
    panelChanging = true;
    closeBubbleMenu();
    reportChatView();
    sinking++; // (a close still on its way in is called off)
    bubbleEl.classList.remove("live", "pop", "closing", "settle", "approval-handoff");
    bubbleEl.classList.add("instant");
    hideCommands();
    setPicker(false, { still: true });
    const openingChat = mode === "chat";
    const w = /^widget:(\d+)(:signed-in)?$/.exec(mode || "");
    if (!w) closeWidget();
    if (mode === "settings") {
      settingsFromMenu = true;
      bubbleEl.classList.add("solo");
      await openSettings(toVersion, request, ready?.settings);
    } else if (w) {
      settingsFromMenu = false;
      bubbleEl.classList.add("solo");
      els.settings.hidden = true;
      await openWidget(Number(w[1]), !!w[2], request, ready);
    } else {
      settingsFromMenu = false;
      bubbleEl.classList.remove("solo");
      els.settings.hidden = true;
    }
    if (request !== panelRequest) return;
    if (mode === "replies" || mode === "reply-gone") {
      setPicker(true, { still: true, replies: true });
      if (mode === "reply-gone") showReplyError();
    } else if (openingChat && (freshChatDiscovering || !sel.project)) {
      setPicker(true, { still: true });
    }
    snapHeight();
    if (toVersion) showVersionSection();
    if (!reduced.matches && !handoff) {
      await waitForVisibleFrames(request);
      if (request !== panelRequest) return;
    }
    void bubbleEl.offsetWidth;
    bubbleEl.classList.remove("instant");
    bubbleEl.classList.add("live");
    if (!reduced.matches) {
      performance.clearMarks("luna-entrance-start");
      performance.mark("luna-entrance-start");
      if (handoff) bubbleEl.classList.add("approval-handoff");
      bubbleEl.classList.add("pop");
    }
    lastRegion = "";
    scheduleRegion();
    panelChanging = false;
    if (mode === "chat") (freshChatDiscovering ? $("btn-picker-close") : els.input).focus({ preventScroll: true });
    if (repliesOnly) $("open-chats").querySelector("button")?.focus({ preventScroll: true });
    reportChatView();
  }
  bubbleEl.addEventListener("animationend", (e) => {
    if (e.target === bubbleEl && e.animationName === "bubble-in") {
      performance.clearMarks("luna-entrance-end");
      performance.mark("luna-entrance-end");
      bubbleEl.classList.remove("pop", "approval-handoff");
    }
  });
  let readyToShow = false;
  let earlyShow = null;
  let chatStartup;
  // the showing on its way out of Luna, until it has popped (the same one asked for again
  // meanwhile is the same click: it isn't started over)
  let opening = null;
  const SLOW_MS = 120;
  async function showBubble(p) {
    if (p.showing != null && showingNow != null && p.showing < showingNow) return;
    const showing = p.showing ?? showingNow;
    const mode = p.mode || "chat";
    if (!closing && opening?.mode === mode && opening.showing === showing) return;
    showingNow = showing;
    const request = ++panelRequest;
    const began = performance.now(), sent = p.at;
    const handoff = approvalActive && (mode === "chat" || /^working:\d+$/.test(mode));
    const attempt = { mode, showing, handoff };
    opening = attempt;
    try {
      // Only an empty chat can show its picker while discovery runs. Restored or
      // targeted chats still wait for their validated selection and transcript.
      if (chatStartup && !/^(?:settings(?::update)?|widget:\d+(?::signed-in)?)$/.test(mode)) {
        if (mode !== "chat" || !(await emptyChat)) await chatStartup;
      }
      if (request === panelRequest) await showMode(p, request, mode, began, sent, handoff);
    } finally {
      if (opening === attempt) opening = null;
    }
  }
  async function showMode(p, request, mode, began, sent, handoff) {
    const toVersion = mode === "settings:update";
    if (toVersion) mode = "settings";
    const reply = /^reply(?::(\d+))?$/.exec(mode);
    const working = /^working:(\d+)$/.exec(mode);
    if (working) {
      // Use the exact chat the notice pointed to, even if its request finished meanwhile.
      // If it was removed, leave the current panel alone rather than opening another chat.
      const available = await switchChat(Number(working[1]), true, request, handoff);
      if (request !== panelRequest) return;
      if (!available) {
        if (shown && bubbleEl.classList.contains("live")) showNote("That chat is no longer available.");
        else {
          shown = false;
          tuck().catch(() => {});
        }
        return;
      }
      mode = "chat";
    } else if (reply) {
      const unread = openChats.filter((c) => c.unread);
      const target = reply[1] ? Number(reply[1]) : unread.length === 1 ? unread[0].id : null;
      // A timed notice is exact. A lingering notice only switches for a single unread chat.
      // Validate even the current ID, in case the chat was unlisted during the click.
      mode = target === null ? "replies" : await switchChat(target, true, request) ? "chat" : "reply-gone";
    }
    if (request !== panelRequest) return;
    // chosen from her menu while it's out already showing just that: nothing to change
    const now = !els.settings.hidden ? "settings" : widget ? `widget:${widget.index}` : repliesOnly ? "replies" : "chat";
    if (shown && !closing && bubbleEl.classList.contains("live") && mode.replace(/:signed-in$/, "") === now) {
      if (now === "chat") {
        els.input.focus({ preventScroll: true });
        if (reply || working) reportChatView();
      } else if (toVersion) showVersionSection();
      return;
    }
    // where Luna is now, before it counts as shown: it lays out there at once (never on her
    // old side first)
    if (p.anchor) setAnchor(p.anchor, !shown || closing);
    closing = false;
    shown = true;
    const before = performance.now();
    await present(mode, toVersion, request, p.ready, handoff);
    if (request !== panelRequest) return;
    // how long from her click to its first frame on screen: only slow ones are noted
    requestAnimationFrame(() => {
      const now = performance.now(), total = sent ? Date.now() - sent : now - began;
      if (total > SLOW_MS) {
        const steps = `to the page ${Math.max(0, Math.round(total - (now - began)))} ms, getting ready ${Math.round(before - began)} ms, laying out ${Math.round(now - before)} ms${p.ready ? "" : ", not prepared"}`;
        invoke("note_slow_open", { mode: handoff ? "approval handoff" : mode, ms: Math.round(total), steps }).catch(() => {});
      }
    });
    takeDropped();
  }
  const showListener = listen("bubble-show", (e) => {
    const request = e.payload || {};
    if (readyToShow) return showBubble(request);
    if (request.showing == null || (earlyShow?.showing ?? -1) <= request.showing) earlyShow = request;
  });
  $("btn-back").addEventListener("click", goBackToLuna);

  // ---------- start ----------
  const initialSettings = invoke("get_settings").catch(() => ({}));
  const initialSnapshot = invoke("get_snapshot");
  function showDiscovery(pending) {
    freshChatDiscovering = pending;
    $("chat-discovery").hidden = !pending;
    $("picker").hidden = pending;
    els.input.disabled = pending;
  }
  const emptyChat = initialSnapshot.then((snap) => {
    if (!snap?.selection) return false;
    const { project, worktree, conversation } = snap.selection;
    if (project || worktree || conversation || snap.items?.length || snap.chats?.length || snap.busy) return false;
    showDiscovery(true);
    return true;
  }, () => false);
  chatStartup = (async () => {
    const agentList = invoke("get_agents").catch(() => []);
    const projectList = loadProjects();
    const snap = await initialSnapshot;
    // Start the saved project's Git query while the project list is being discovered.
    // Only use that result if the saved project survives the usual validation below.
    const savedProject = snap.selection.project;
    const savedTrees = savedProject ? invoke("get_worktrees", { path: savedProject }).catch(() => null) : null;
    const [availableAgents] = await Promise.all([agentList, projectList, initialSettings]);
    agents = availableAgents;
    if (!els.settings.hidden) showAgentPaths();
    chatId = snap.chat;
    openChats = snap.chats || [];
    void refreshOpenTitles();
    sel = snap.selection;
    busy = snap.busy;
    waiting = (snap.items || []).some((i) => (i.role === "permission" || i.role === "question") && i.meta && i.meta.status === "pending");

    let changed = false;
    if (!projects.some((p) => p.path === sel.project)) {
      sel.project = projects[0] ? projects[0].path : "";
      changed = true;
    }
    els.project.value = sel.project;
    const trees = sel.project === savedProject ? await savedTrees : null;
    if (trees) worktrees = trees;
    else await loadWorktrees();
    if (!worktrees.some((w) => w.path === sel.worktree)) {
      sel.worktree = worktrees[0] ? worktrees[0].path : "";
      sel.conversation = "";
      changed = true;
    }
    const agentInfo = agents.find((a) => a.id === sel.agent);
    if (!sel.agent || (agentInfo && !agentInfo.available)) {
      const firstOk = agents.find((a) => a.available);
      if (firstOk && firstOk.id !== sel.agent) {
        sel.agent = firstOk.id;
        sel.conversation = "";
        changed = true;
      }
    }
    renderWorktrees();
    renderAgents();
    if (changed) {
      await applySelection();
    } else {
      renderAll(snap.items);
      renderStatus();
      updateNote();
    }
    renderAgentSetup();
    // The sidebar's history scan isn't needed to read or type in the current chat.
    loadConversations().catch((e) => showNote(String(e)));
  })().catch((e) => showNote(String(e))).finally(() => {
    if (freshChatDiscovering) showDiscovery(false);
    chatStartup = null;
  });
  (async () => {
    settings = await initialSettings;
    applyTheme(settings.theme);
    takeSize();
    snapHeight();
    await showListener;
    readyToShow = true;
    const first = earlyShow || (shown ? { mode: window.__LUNA_MODE || "chat", at: window.__LUNA_ASKED_AT } : null);
    if (first) void showBubble(first);
    if (window.__LUNA_PREWARM) await T.event.emit("bubble-ready");
  })();
})();
