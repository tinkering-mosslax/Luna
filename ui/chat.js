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
    draft: $("widget-draft"),
    widget: $("widget"),
    approve: $("approve"),
  };
  const bubbleEl = $("bubble");
  const contentEl = $("content");
  const stageEl = $("stage");

  let sel = { project: "", worktree: "", agent: "pi", conversation: "" };
  let chatMetrics = {};
  // The model and context a chat last reported, kept between showings and restarts, so
  // the footer has them the moment a chat is shown (dimmed until the agent says again).
  const METRICS = "luna.chatMetrics";
  const metricsCache = (() => {
    try { return JSON.parse(localStorage.getItem(METRICS)) || {}; } catch { return {}; }
  })();
  metricsCache.models ||= {};
  metricsCache.contexts ||= {};
  const contextKey = (s) => s.conversation ? JSON.stringify([s.agent, String(s.worktree || "").replace(/\\/g, "/").toLowerCase(), s.conversation]) : "";
  const hasContext = (c) => Number.isFinite(c?.used) && c.limit > 0;
  function setMetrics(selection, model, context) {
    chatMetrics = { agent: selection.agent, model, context };
    let changed = false;
    if (typeof model === "string" && model && metricsCache.models[selection.agent] !== model) {
      metricsCache.models[selection.agent] = model;
      changed = true;
    }
    const key = contextKey(selection);
    if (key && hasContext(context)) {
      delete metricsCache.contexts[key];
      metricsCache.contexts[key] = { used: context.used, limit: context.limit };
      const keys = Object.keys(metricsCache.contexts);
      for (const old of keys.slice(0, Math.max(0, keys.length - 300))) delete metricsCache.contexts[old];
      changed = true;
    }
    if (changed) try { localStorage.setItem(METRICS, JSON.stringify(metricsCache)); } catch (_) {}
  }
  // A chosen agent or chat shows at once, before Luna has switched to it (`select`).
  let pendingSel = null;
  const view = () => pendingSel || sel;
  function metricsNow() {
    const s = view();
    const live = !pendingSel && chatMetrics.agent === s.agent ? chatMetrics : {};
    const model = live.model || metricsCache.models[s.agent] || "";
    const context = hasContext(live.context) ? live.context : metricsCache.contexts[contextKey(s)] || null;
    return { model, context, staleModel: !live.model && !!model, staleContext: !hasContext(live.context) && !!context };
  }
  // Switching chats goes to Luna one request at a time, in the order asked.
  let selectChain = Promise.resolve();
  const serial = (work) => {
    const run = selectChain.then(work, work);
    selectChain = run.catch(() => {});
    return run;
  };
  let projects = [];
  let worktrees = [];
  let conversations = [];
  let agents = [];
  let settings = {};
  let busy = false, building = false, buildWait = null;
  let compacting = false;
  let waiting = false;
  let currentUnread = false;
  let followingLatest = true;
  let latestBelow = false;
  let items = new Map(); // id -> item
  // every chat open now (each carries on while you're in another), and the one on screen
  let openChats = [];
  let chatId = null;
  const drafts = new Map(); // unsent text and files belong to the chat they were composed in
  let widgetChat = null;   // its workspace and the widget/settings page we came from
  let ordinaryChat = null; // the ordinary Chat selection to come back to
  let newDraft = null;     // the unfinished widget being created
  const lastWidgetChat = new Map(); // the last open conversation per widget in this window
  let repliesOnly = false;
  let panelChanging = false;
  let panelRequest = 0; // Only the latest navigation may show a panel.
  let pageMotion = null; // the page crossfade under way (see pageTransition)
  // the transcript's shared offset while it glides (see glideRows)
  let glideY = 0, glideV = 0, glideFrame = 0, glideLast = 0, glideHoldUntil = 0;
  let freshChatDiscovering = false;
  // Which showing of the bubble this is (Luna numbers each one): closing says which showing
  // it closes, so a close already on its way when you opened it again is let go.
  let showingNow = window.__LUNA_SHOWING ?? null;
  const tuck = (command = "tuck_away", showing = showingNow) => { leaveMail(); return invoke(command, { showing }); };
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
      const finish = () => parkBubble(() => id === closingId && closed, () => hide(closingId));
      if (!visible || reduce.matches) return finish();
      beginBubbleSink("closing");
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
      // The card is in the transcript now: the review goes at once, not after an exit
      // (it must never cover the card). Parked in the same step, with no frame to wait for.
      parkBubble(() => false, () => {});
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
  // The working dots and "Working" share one beat (30 a second), whenever each began, so they
  // are redrawn together (see `.typing i` in chat.css).
  const BEAT = 100 / 3;
  document.addEventListener("animationstart", (e) => {
    if (e.animationName !== "dots" && e.animationName !== "pulse") return;
    for (const a of e.target.getAnimations({ subtree: true })) {
      if ((a.animationName === "dots" || a.animationName === "pulse") && a.startTime != null) a.startTime = Math.round(a.startTime / BEAT) * BEAT;
    }
  });
  // Leave the page transparent and at rest before its window is hidden, then `then()` if
  // `still()`. A hidden WebView keeps its styles and its last drawn frame. A bubble left
  // mid-close (`live closing`) could restart that close the moment the window showed
  // again (the whole chat shrinking, then the new opening: "it opened twice"), and one
  // hidden while still drawn (Reduced Motion's instant close) could flash on the next
  // show, before the page has heard of the new opening. So: no state classes, nothing
  // animating, and two frames so the transparent one is drawn before the hide.
  // (A function declaration with nothing else at this level: the approval window, which
  // returns early above, uses it too.)
  function parkBubble(still, then) {
    bubbleEl.classList.remove("live", "pop", "closing", "settle", "approval-handoff", "away", "back", "summoned", "nudge");
    clearSinkStart();
    for (const a of bubbleEl.getAnimations()) a.cancel();
    let done = false;
    const go = () => {
      if (done) return;
      done = true;
      if (still()) then();
    };
    requestAnimationFrame(() => requestAnimationFrame(go));
    // (a window out of sight may draw no frames. One in view on a busy computer draws them
    // late: hidden before that, it would show its old picture at the next opening)
    setTimeout(go, 1500);
  }
  function clearSinkStart() {
    for (const prop of ["--sink-glass-from", "--sink-glass-alpha", "--sink-content-from"]) {
      bubbleEl.style.removeProperty(prop);
    }
  }
  function beginBubbleSink(cls) {
    clearSinkStart();
    if (bubbleEl.classList.contains("pop")) {
      // Sample the animated values before removing .pop. Otherwise the glass jumps
      // to full size, or the opening keeps fading the words in over the shrinking glass.
      const glass = getComputedStyle(bubbleEl.querySelector(".glass"));
      const inner = bubbleEl.querySelector(".clip-inner");
      const content = inner.getAnimations({ subtree: true }).find(a =>
        (a.animationName === "contents-in" || a.animationName === "fade-in")
        && a.effect?.target?.parentElement === inner)?.effect.target;
      const transform = glass.transform, glassAlpha = glass.opacity;
      const textAlpha = content ? getComputedStyle(content).opacity : "1";
      bubbleEl.style.setProperty("--sink-glass-from", transform);
      bubbleEl.style.setProperty("--sink-glass-alpha", glassAlpha);
      bubbleEl.style.setProperty("--sink-content-from", textAlpha);
      bubbleEl.classList.remove("pop", "approval-handoff");
    }
    bubbleEl.classList.add(cls);
  }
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

  // Split a pipe row without treating an escaped pipe as a column boundary.
  function pipeCells(line) {
    const cells = [""];
    const row = line.trim();
    let lastPipe = -1;
    for (let i = 0; i < row.length; i++) {
      if (row[i] === "|") {
        cells.push("");
        lastPipe = i;
      } else {
        if (row[i] === "\\" && /[|\\]/.test(row[i + 1] || "")) i++;
        cells[cells.length - 1] += row[i];
      }
    }
    if (lastPipe < 0) return null;
    if (lastPipe === row.length - 1) cells.pop();
    if (row.startsWith("|")) cells.shift();
    return cells.map((c) => c.trim());
  }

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
      for (let i = 0; i < lines.length; i++) {
        const line = lines[i];
        const rule = lines[i + 1];
        // A separator is required, so ordinary pipes and incomplete headers stay text.
        if (!para.length && !list && line.includes("|") && rule && /^[\t |:-]+$/.test(rule)) {
          const head = pipeCells(line), marks = pipeCells(rule);
          if (head?.length && head.length === marks?.length && marks.every((m) => /^:?-{3,}:?$/.test(m))) {
            const align = marks.map((m) => m.endsWith(":") ? (m.startsWith(":") ? "center" : "right") : "left");
            const row = (cells, tag) => `<tr>${head.map((_, j) =>
              `<${tag} class="col-${align[j]}"${tag === "th" ? ' scope="col"' : ''}>${inline(cells[j] || "")}</${tag}>`).join("")}</tr>`;
            const body = [];
            i++;
            while (i + 1 < lines.length && !/^\s*(?:#{1,6}\s|[-*•]\s|\d+[.)]\s)/.test(lines[i + 1])) {
              const cells = pipeCells(lines[i + 1]);
              if (!cells) break;
              body.push(row(cells, "td"));
              i++;
            }
            html += `<div class="reply-table" role="group" aria-label="Reply table" tabindex="0"><table style="--columns:${head.length}"><thead>${row(head, "th")}</thead><tbody>${body.join("")}</tbody></table></div>`;
            continue;
          }
        }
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

  // How much of this Markdown can't change any more, whatever follows it: up to the last
  // empty line outside code. Everything in `md` ends at one, so the two parts can be drawn apart.
  function settledLength(src) {
    const re = /```[^\n]*\n?[\s\S]*?(```|$)/g;
    let end = 0, from = 0, m;
    const look = (to) => {
      const at = src.lastIndexOf("\n\n", to - 2);
      if (at >= from) end = at + 2;
    };
    while ((m = re.exec(src))) {
      if (!m[0]) break;
      look(m.index);
      if (!m[1]) return end; // (code still being written)
      from = re.lastIndex;
    }
    look(src.length);
    return end;
  }

  // A reply streaming in only changes at its end: the paragraphs, lists and code already
  // drawn stay as they are, so nothing there is laid out again (or loses its selection).
  // What can't change any more isn't even read again, so a long reply costs no more per
  // word than a short one. (`settled`: that text, and the last thing drawn for it)
  const settled = new WeakMap();
  function updateReply(row, text) {
    let { src, last } = settled.get(row) || { src: "", last: null };
    if (!text.startsWith(src) || (last && last.parentNode !== row)) {
      settled.delete(row);
      [src, last] = ["", null];
    }
    const rest = text.slice(src.length), cut = settledLength(rest);
    const next = document.createElement("template");
    let old = last ? last.nextSibling : row.firstChild;
    const draw = (part) => {
      next.innerHTML = md(part);
      for (let fresh; old && (fresh = next.content.firstChild) && old.isEqualNode(fresh); old = old.nextSibling) {
        last = old;
        fresh.remove();
      }
      if (!next.content.firstChild) return;
      while (old) {
        const after = old.nextSibling;
        old.remove();
        old = after;
      }
      last = next.content.lastChild;
      row.append(next.content);
    };
    if (cut) {
      draw(rest.slice(0, cut));
      settled.set(row, { src: src + rest.slice(0, cut), last });
    }
    draw(rest.slice(cut));
    while (old) {
      const after = old.nextSibling;
      old.remove();
      old = after;
    }
  }

  // A short note slides out for a moment, then tucks away again: at the bottom of whatever
  // you're looking at (under the chat box, or at the foot of the panel in front).
  function noteLine() {
    const front = [els.widget, els.approve, els.settings, els.draft].find((s) => !s.hidden) || (els.context.classList.contains("open") ? els.context : null);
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
  async function saveSettings(patch, apply = true) {
    try {
      await invoke("save_settings", { settings: patch });
      if (apply) settings = { ...settings, ...patch };
      return true;
    } catch (e) {
      showNote(`Couldn't save: ${e}`, 5000);
      return false;
    }
  }
  function updateNote() {
    // the project is already named in the header; the input stays one short line
    els.input.placeholder = !sel.agent ? "Connect an agent to chat"
      : widgetChat ? widgetChat.adds ? "Describe your widget" : "Describe a change"
      : `Ask ${shortName(sel.agent)}${hasCommands(sel.agent) ? " · / for commands" : ""}`;
    let how;
    if (widgetChat) how = "writes a draft; Luna applies it";
    else if (isCustom(sel.agent)) how = keepsConversations(sel.agent) ? "remembers the conversation" : "one message at a time";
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

  const jumpButton = $("jump-latest"), jumpLabel = jumpButton.querySelector("span"), unreadButton = $("chat-unread");
  let jumpFrame = 0;
  // The end of the conversation, in scroll terms. A row gliding into place is drawn below
  // where it sits, and the browser counts that toward scrollHeight; go by where it sits, so
  // following the end never scrolls past it mid-glide (see glideRows).
  // (`glideY`, the transcript's shared offset, is declared with glideRows below)
  function scrollEnd() {
    const m = els.messages;
    const last = glideY > 0 && m.lastElementChild;
    if (!last) return m.scrollHeight - m.clientHeight;
    // (a row that has only just joined isn't shifted yet)
    const bottom = last.getBoundingClientRect().bottom - (last.style.translate ? glideY : 0) - m.getBoundingClientRect().top + m.scrollTop + parseFloat(getComputedStyle(m).paddingBottom);
    return Math.max(0, Math.min(m.scrollHeight, bottom) - m.clientHeight);
  }
  function nearBottom() {
    return scrollEnd() - els.messages.scrollTop <= 4;
  }
  function renderLatest() {
    const unread = latestBelow || currentUnread;
    const showJump = !!jumpFrame || detached() || (!followingLatest && !nearBottom());
    // If a keyboard user used the control, don't drop their focus when it disappears.
    if (((!showJump && document.activeElement === jumpButton) || (!unread && document.activeElement === unreadButton))
        && chatInFront() && !pickerOpen()) els.input.focus({ preventScroll: true });
    jumpButton.hidden = !showJump;
    const label = unread ? "New" : "";
    if (jumpLabel.textContent !== label) jumpLabel.textContent = label;
    unreadButton.hidden = !unread;
  }
  function pinLatest() {
    if (finding()) return; // a live reply must not pull a Find result away
    els.messages.scrollTo({ top: glideY > 0 ? scrollEnd() : els.messages.scrollHeight, behavior: "instant" });
  }
  function cancelJump() {
    if (!jumpFrame) return;
    cancelAnimationFrame(jumpFrame);
    jumpFrame = 0;
    renderLatest();
  }
  function arriveAtLatest() {
    jumpFrame = 0;
    followingLatest = true;
    latestBelow = false;
    currentUnread = false;
    trimEarlier();
    renderLatest();
    reportChatView(true);
  }
  function jumpToLatest() {
    closeFind(false);
    if (jumpFrame) return;
    if (detached()) {
      // The latest rows aren't mounted: put them in place at once, with a short fade,
      // rather than mounting (or scrolling through) everything in between.
      mountTail();
      if (!reduced.matches) els.messages.animate([{ opacity: 0.58 }, { opacity: 1 }], { duration: 165, easing: "ease-out" });
      arriveAtLatest();
      return;
    }
    if (reduced.matches || nearBottom()) {
      pinLatest();
      arriveAtLatest();
      return;
    }
    const m = els.messages, began = performance.now(), start = m.scrollTop;
    followingLatest = false;
    const step = (now) => {
      const t = reduced.matches ? 1 : Math.min(1, Math.max(0, (now - began) / 220));
      const end = m.scrollHeight - m.clientHeight;
      m.scrollTo({ top: start + (end - start) * (1 - (1 - t) ** 3), behavior: "instant" });
      if (t < 1) jumpFrame = requestAnimationFrame(step);
      else arriveAtLatest();
    };
    jumpFrame = requestAnimationFrame(step);
    renderLatest();
  }
  jumpButton.addEventListener("click", jumpToLatest);
  unreadButton.addEventListener("click", jumpToLatest);
  // Only your own scrolling brings in earlier rows. Layout changes while panels switch
  // can move the scroll position too, and must not pull the whole history into the page.
  let userScrollUntil = 0;
  for (const type of ["wheel", "touchstart", "pointerdown", "keydown"]) {
    els.messages.addEventListener(type, () => {
      cancelJump();
      userScrollUntil = performance.now() + 1500;
    }, { passive: true });
  }
  els.messages.addEventListener("scroll", () => {
    if (jumpFrame || !findPane.hidden || !els.messages.clientHeight || !chatInFront() || pickerOpen() || closing) return;
    const reading = performance.now() < userScrollUntil || els.messages.contains(document.activeElement);
    if (renderedFrom > 0 && reading && els.messages.scrollTop < 600) renderEarlier();
    if (detached() && reading && scrollEnd() - els.messages.scrollTop < 600) renderLater();
    if (nearBottom()) {
      if (!followingLatest && !detached()) arriveAtLatest();
    } else if (followingLatest && reading) {
      followingLatest = false;
      renderLatest();
      reportChatView(true);
    }
  }, { passive: true });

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
        if (meta.buildNotice === "build" || meta.buildWorking) {
          el.innerHTML = '<div class="build-note-heading"><span>Build and test</span><span class="build-note-dots" aria-hidden="true"><i></i><i></i><i></i></span><span class="build-note-time" aria-hidden="true"></span></div><div class="build-note-track" aria-hidden="true"><i></i><i></i><i></i><i></i></div><div class="build-note-detail"></div><div class="build-note-hint"></div><button class="btn tiny build-note-open" hidden>Show in folder</button>';
          updateBuildNote(el, item, false);
        } else {
          el.textContent = item.text;
        }
    }
    if (meta.history) el.classList.add("history");
    return el;
  }

  // A build's card stays the same element from its first word to its result, so nothing in it
  // starts over: the dots keep their beat, a new stage fades in where the last one was, and
  // the clock counts by itself. Only the result changes its height (it glides: see glideRows).
  function updateBuildNote(row, item, moving = true) {
    const meta = item.meta || {}, build = meta.buildWorking && meta.build, part = (name) => row.querySelector(`.build-note-${name}`);
    const animate = (el, frames, duration) => moving && !reduced.matches && el.animate(frames, { duration, easing: cssVar("--enter") });
    row.classList.add("build-note");
    row.classList.toggle("warn", !!meta.warn);
    row.classList.toggle("build-working", !!meta.buildWorking);
    const detail = part("detail"), said = build ? build.step : item.text;
    if (detail.textContent !== said) {
      detail.textContent = said;
      animate(detail, [{ opacity: 0, transform: "translateY(4px)" }, { opacity: 1, transform: "none" }], 320);
    }
    const hint = part("hint");
    const built = !meta.buildWorking && meta.built;
    hint.textContent = build ? build.note : built ? `Finished ${finishedAt(built.at)}.${built.current ? " You’re using this version." : built.preview ? " You’re not using this version yet." : ""}` : "";
    hint.hidden = !hint.textContent;
    const open = part("open");
    open.hidden = !built?.preview;
    open.onclick = () => invoke("show_last_build", { at: built.at }).catch((e) => showNote(String(e), 4000));
    if (!meta.buildWorking) {
      const dots = part("dots");
      const fade = dots && animate(dots, [{ opacity: 1 }, { opacity: 0 }], 200);
      if (fade) fade.finished.then(() => dots.remove(), () => dots.remove());
      else dots?.remove();
    }
    const track = part("track");
    track.hidden = !build;
    [...track.children].forEach((stage, i) => {
      stage.className = !build ? "" : i < build.done ? "done" : i === build.done && build.started ? "now" : "";
    });
    if (!build?.started) part("time").textContent = "";
    itemByRow.set(row, item);
  }
  // "at 20:57", or "27 Dec at 20:57" on another day
  function finishedAt(ms) {
    const at = new Date(ms), time = at.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
    return at.toDateString() === new Date().toDateString() ? `at ${time}` : `${at.toLocaleDateString([], { day: "numeric", month: "short" })} at ${time}`;
  }
  // Show elapsed build time only while the transcript is visible.
  const clock = (ms) => `${Math.floor(ms / 60000)}:${String(Math.floor(ms / 1000) % 60).padStart(2, "0")}`;
  let clocks = 0;
  function tickClocks() {
    clearTimeout(clocks);
    if (transcriptView() == null) return;
    let next = 0;
    for (const row of els.messages.querySelectorAll(".build-working")) {
      const started = itemByRow.get(row)?.meta?.build?.started;
      if (!started) continue;
      const ms = Math.max(0, Date.now() - started);
      next = 1000 - (ms % 1000);
      row.querySelector(".build-note-time").textContent = clock(ms);
    }
    if (next) clocks = setTimeout(tickClocks, next);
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


  function renderWidgetStarter() {
    els.messages.querySelector(".widget-starter")?.remove();
    if (!widgetChat?.adds || items.size) return;
    const kind = widgetChat.intake?.kind || "new";
    const copy = kind === "website"
      ? ["What should this website widget do?", "Tell Luna what should be quicker or more useful than opening the site normally. She can ask follow-up questions before making a draft."]
      : kind === "app"
        ? ["What should this app widget do?", "Describe the one useful action or view you want beside Luna. She can ask follow-up questions before making a draft."]
        : ["What should this widget help you do?", "Describe its purpose, the information it needs, and what a useful first version would let you see or change. Luna will ask when something important is unclear."];
    const starter = el("div", "widget-starter");
    starter.append(el("b", "", copy[0]), el("p", "", copy[1]));
    els.messages.append(starter);
  }

  // Find uses the normal message bubbles. For an unmounted match, the transcript
  // temporarily shows a bounded slice of older rows; the live tail stays untouched.
  const findPane = $("chat-find"), findInput = $("chat-find-query"), findHistory = $("chat-find-history");
  const findPrev = $("chat-find-prev"), findNext = $("chat-find-next"), findStatus = $("chat-find-status");
  const findWrap = findPane.parentElement;
  let findFrom = null, findVersion = 0, findTimer = 0, findRefresh = 0;
  // `findAnchor`: the last match shown. Like a browser's Find, clearing the query or
  // closing the bar leaves the view there instead of jumping back.
  let findState = null, findRow = null, findAnchor = null, findMoved = false, findMotion = null;
  const finding = () => !findPane.hidden && !findPane.inert;
  const findPattern = (query) => new RegExp([...query].map((c) => "\\^$.*+?()[]{}|".includes(c) ? "\\" + c : c).join(""), "giu");
  const searchableMessage = (item) => !!item && (item.role === "user" || item.role === "assistant");
  const findBlocks = new Set(["P", "LI", "BR", "H4", "PRE"]);
  function findText(root, parts) {
    let text = "";
    function visit(node) {
      if (node.nodeType === Node.TEXT_NODE) {
        if (node.length) parts?.push({ node, start: text.length, end: text.length + node.length });
        text += node.data;
      } else if (node.nodeType === Node.ELEMENT_NODE && !node.matches("button, .msg-files, .msg-waiting")) {
        for (const child of node.childNodes) visit(child);
        if (findBlocks.has(node.tagName)) text += "\n";
      }
    }
    visit(root);
    return text;
  }
  function clearFindHighlight() {
    CSS.highlights?.delete("luna-find");
    findRow?.classList.remove("find-current");
    findRow = null;
  }
  function liveFindView() {
    findHistory.hidden = true;
    findHistory.replaceChildren();
    findWrap.classList.remove("finding-earlier");
    els.messages.inert = false;
  }
  // Leave Find where its last match was. An older match shown in the temporary slice is
  // carried into the transcript at the same height on screen. Only the rows around it
  // are mounted (a detached window, see `mountAround`), never the history in between, so
  // Esc costs the same in a 6,000-message chat as in a short one. Nothing found: the
  // transcript is where it was, caught up if following.
  function settleFind(carry) {
    const anchor = findAnchor, moved = findMoved;
    findAnchor = null;
    findMoved = false;
    if (carry && anchor && !findHistory.hidden && findHistory.contains(anchor)) {
      const id = anchor.dataset.id;
      const offset = anchor.getBoundingClientRect().top - findHistory.getBoundingClientRect().top;
      liveFindView();
      let row = els.messages.querySelector(`[data-id="${id}"]`);
      if (!row) {
        mountAround(historyIds.findIndex((x) => String(x) === id));
        row = els.messages.querySelector(`[data-id="${id}"]`);
      }
      if (row) els.messages.scrollTo({ behavior: "instant",
        top: els.messages.scrollTop + row.getBoundingClientRect().top - els.messages.getBoundingClientRect().top - offset });
    } else liveFindView();
    if (!moved) {
      if (followingLatest && !jumpFrame) pinLatest();
    } else if (nearBottom() && !detached()) arriveAtLatest();
    else {
      followingLatest = false;
      renderLatest();
    }
  }
  function closeFind(restore = true) {
    if (findPane.hidden || (findPane.inert && restore)) return;
    findVersion++;
    clearTimeout(findTimer);
    clearTimeout(findRefresh);
    findState = null;
    clearFindHighlight();
    findPane.inert = true;
    findInput.value = "";
    settleFind(restore);
    if (restore) {
      const target = findFrom?.isConnected && !findFrom.closest("[hidden], [inert]") ? findFrom : els.input;
      target.focus({ preventScroll: true });
    }
    findFrom = null;
    const start = { opacity: getComputedStyle(findPane).opacity, transform: getComputedStyle(findPane).transform };
    findMotion?.cancel();
    findMotion = null;
    const finish = () => {
      findPane.hidden = true;
      findWrap.classList.remove("finding");
      if (restore) reportChatView(true);
    };
    if (!restore || reduced.matches) return finish();
    findMotion = findPane.animate([start, { opacity: 0, transform: "translateY(-4px)" }],
      { duration: 145, easing: "ease-out", fill: "both" });
    findMotion.finished.then(finish, () => {});
  }
  // The floating bar covers the top of the transcript; a match is placed clear of it.
  const FIND_CLEAR = 38;
  function findMessageRow(group, dir, slice = false) {
    const id = group.item.id;
    const selector = '[data-id="' + id + '"]';
    const live = !slice && els.messages.querySelector(selector);
    if (live) {
      const swapped = !findHistory.hidden;
      if (swapped) liveFindView();
      return { row: live, view: els.messages, swapped };
    }
    const existing = findHistory.querySelector(selector);
    if (existing && itemByRow.get(existing) === items.get(id)) {
      return { row: existing, view: findHistory, swapped: false };
    }
    const from = Math.max(0, group.row - 20);
    const rows = document.createDocumentFragment();
    let row;
    for (const neighbor of historyIds.slice(from, from + 41)) {
      const item = items.get(neighbor);
      if (!searchableMessage(item)) continue;
      const bubble = renderItem(item);
      bubble.classList.add("no-anim");
      rows.append(bubble);
      if (neighbor === id) row = bubble;
    }
    findHistory.replaceChildren(rows);
    findHistory.hidden = false;
    findWrap.classList.add("finding-earlier");
    els.messages.inert = true;
    if (!reduced.matches) {
      for (const animation of findHistory.getAnimations()) animation.cancel();
      findHistory.animate([{ opacity: 0.58, transform: "translateY(" + (dir < 0 ? -4 : 4) + "px)" },
        { opacity: 1, transform: "none" }], { duration: 165, easing: "ease-out" });
    }
    return { row, view: findHistory, swapped: true };
  }
  // Highlight the index-th match of its group inside `row`; returns where it is drawn.
  function highlightMatch(row, group, index, re) {
    clearFindHighlight();
    const parts = [], text = findText(row, parts);
    let match;
    re.lastIndex = 0;
    for (let i = group.first; i <= index; i++) {
      match = re.exec(text);
      if (!match) break;
    }
    row.classList.add("find-current");
    findRow = findAnchor = row;
    if (match) {
      const start = parts.find((p) => p.end > match.index);
      const end = parts.find((p) => p.end >= match.index + match[0].length);
      if (start && end) {
        const range = document.createRange();
        range.setStart(start.node, match.index - start.start);
        range.setEnd(end.node, match.index + match[0].length - end.start);
        if (CSS.highlights) CSS.highlights.set("luna-find", new Highlight(range));
        return range.getBoundingClientRect();
      }
    }
    return row.getBoundingClientRect();
  }
  function showFindMatch(index) {
    const { groups, total, re } = findState;
    index = (index + total) % total;
    const group = groups.findLast((g) => g.first <= index);
    const dir = index - findState.index;
    let { row, view, swapped } = findMessageRow(group, dir);
    if (!row) return;
    let target = highlightMatch(row, group, index, re);
    let box = view.getBoundingClientRect();
    // At the very top of what's mounted the transcript can't scroll the match out from
    // under the bar; the slice (which has room above) shows it instead.
    if (view === els.messages && target.top - box.top + view.scrollTop < FIND_CLEAR) {
      ({ row, view, swapped } = findMessageRow(group, dir, true));
      if (!row) return;
      target = highlightMatch(row, group, index, re);
      box = view.getBoundingClientRect();
    }
    findMoved = true;
    if (swapped || target.top < box.top + FIND_CLEAR || target.bottom > box.bottom - 8) {
      const top = view.scrollTop + (target.top + target.height / 2) - (box.top + box.height / 2);
      // Further than a screen: jump with a short fade (as a new slice does), not a long scroll.
      const far = !swapped && Math.abs(top - view.scrollTop) > box.height;
      view.scrollTo({ top, behavior: swapped || far || reduced.matches ? "instant" : "smooth" });
      if (far && !reduced.matches) view.animate([{ opacity: 0.58 }, { opacity: 1 }], { duration: 165, easing: "ease-out" });
    }
    findState.index = index;
    findState.item = group.item.id;
    findState.localIndex = index - group.first;
    findStatus.textContent = (index + 1) + " of " + total;
  }
  function scanFind(keepMatch = false) {
    clearTimeout(findTimer);
    clearTimeout(findRefresh);
    const version = ++findVersion;
    const previous = keepMatch ? findState : null;
    const query = findInput.value.trim();
    if (!keepMatch) {
      findState = null;
      findPrev.disabled = findNext.disabled = true;
      findStatus.textContent = query ? "…" : "";
      clearFindHighlight();
    }
    if (!query) return; // cleared: stay at the last match
    const re = findPattern(query), groups = [], scratch = document.createElement("div");
    // Avoid rendering Markdown for messages that cannot contain the query's first word.
    const hint = findPattern(query.match(/[\p{L}\p{N}]+/u)?.[0] || query);
    let total = 0, row = 0;
    const step = () => {
      if (version !== findVersion) return;
      const deadline = performance.now() + 8;
      for (; row < historyIds.length; row++) {
        const item = items.get(historyIds[row]);
        if (searchableMessage(item)) {
          hint.lastIndex = 0;
          if (hint.test(item.text)) {
            let text = item.text;
            if (item.role === "assistant") {
              scratch.innerHTML = md(text);
              text = findText(scratch);
            }
            re.lastIndex = 0;
            const first = total;
            while (re.exec(text)) total++;
            if (total > first) groups.push({ item, row, first, count: total - first });
          }
        }
        if (performance.now() > deadline) {
          row++;
          findTimer = setTimeout(step, 0);
          return;
        }
      }
      findState = { re, groups, total, index: 0 };
      findPrev.disabled = findNext.disabled = total < 2;
      if (!total) {
        findStatus.textContent = "No matches";
        clearFindHighlight();
        return;
      }
      const same = groups.find((g) => g.item.id === previous?.item);
      showFindMatch(same ? same.first + Math.min(previous.localIndex, same.count - 1) : 0);
    };
    findTimer = setTimeout(step, 0);
  }
  function refreshFind(item) {
    if (!finding() || !searchableMessage(item) || !findInput.value.trim()) return;
    clearTimeout(findRefresh);
    findRefresh = setTimeout(() => scanFind(!!findState), 160);
  }
  function stepFind(dir) {
    if (findState?.total > 1) showFindMatch(findState.index + dir);
  }
  findInput.addEventListener("input", () => scanFind());
  findPrev.addEventListener("click", () => stepFind(-1));
  findNext.addEventListener("click", () => stepFind(1));
  $("chat-find-close").addEventListener("click", () => closeFind());
  document.addEventListener("keydown", (e) => {
    if (e.isComposing || e.keyCode === 229) return;
    const shortcut = e.ctrlKey && !e.altKey && !e.metaKey && e.key.toLowerCase() === "f";
    if (shortcut && shown && !closing && !panelChanging && chatInFront() && !pickerOpen()) {
      if (!finding()) {
        findFrom = document.activeElement === document.body ? els.input : document.activeElement;
        cancelJump();
        hideMessageCopy();
        hideCommands(true);
        findMotion?.cancel();
        findPane.hidden = false;
        findPane.inert = false;
        findWrap.classList.add("finding");
        if (!reduced.matches) findMotion = findPane.animate(
          [{ opacity: 0, transform: "translateY(-5px)" }, { opacity: 1, transform: "none" }],
          { duration: 160, easing: "ease-out" });
        scanFind();
        reportChatView();
      }
      findInput.focus({ preventScroll: true });
      findInput.select();
    } else if (finding() && e.key === "Escape") closeFind();
    else if (finding() && (e.key === "F3" || (e.key === "Enter" && e.target === findInput))) stepFind(e.shiftKey ? -1 : 1);
    else return;
    e.preventDefault();
    e.stopImmediatePropagation();
  }, true);

  // The whole conversation stays in `items`; only its latest part is in the page at first.
  // Every panel shares this document, so thousands of laid-out rows would slow every
  // opening (Settings and widgets too). Earlier rows are added as you scroll up to them.
  const RENDER_WINDOW = 80, RENDER_BATCH = 80;
  // Mounted rows are historyIds[renderedFrom, renderedTo). Normally that reaches the end
  // (renderedTo === historyIds.length). Leaving Find at an old match mounts just the rows
  // around it instead: "detached". Scrolling down then adds later rows, and Jump to latest
  // puts the tail back.
  let historyIds = [], renderedFrom = 0, renderedTo = 0;
  const detached = () => renderedTo < historyIds.length;
  const renderRows = (from, to) => {
    const rows = document.createDocumentFragment();
    for (let i = from; i < to; i++) {
      const row = renderItem(items.get(historyIds[i]));
      row.classList.add("no-anim");
      rows.append(row);
    }
    return rows;
  };
  function mountTail() {
    hideMessageCopy();
    renderedTo = historyIds.length;
    renderedFrom = Math.max(0, renderedTo - RENDER_WINDOW);
    stopGlide();
    els.messages.replaceChildren(renderRows(renderedFrom, renderedTo));
    renderTyping(false);
    els.messages.scrollTo({ top: els.messages.scrollHeight, behavior: "instant" });
  }
  // Mount the rows around history index `at` (scrolling is up to the caller).
  function mountAround(at) {
    if (at < 0 || at >= renderedFrom) return;
    const from = Math.max(0, at - RENDER_BATCH / 2);
    // Close to what is mounted: just extend it upward, still reaching the latest.
    if (renderedFrom - from <= RENDER_BATCH * 2) {
      els.messages.prepend(renderRows(from, renderedFrom));
      renderedFrom = from;
      return;
    }
    hideMessageCopy();
    stopGlide();
    els.messages.querySelector(".typing")?.remove();
    renderedFrom = from;
    renderedTo = Math.min(historyIds.length, at + RENDER_BATCH / 2 + 1);
    els.messages.replaceChildren(renderRows(renderedFrom, renderedTo));
  }
  // Detached: add the next later rows below, and let the top go once there are plenty,
  // so a long read down never accumulates the whole history in the page.
  function renderLater() {
    if (!detached()) return;
    const to = Math.min(historyIds.length, renderedTo + RENDER_BATCH);
    els.messages.append(renderRows(renderedTo, to));
    renderedTo = to;
    if (!detached()) renderTyping(false);
    const m = els.messages, selection = window.getSelection();
    if (renderedTo - renderedFrom <= RENDER_WINDOW + 2 * RENDER_BATCH || m.contains(document.activeElement)
      || (selection && !selection.isCollapsed && m.contains(selection.anchorNode)) || copyRow) return;
    const keep = m.querySelector(`[data-id="${historyIds[renderedFrom + RENDER_BATCH]}"]`);
    if (!keep) return;
    const top = keep.getBoundingClientRect().top;
    const range = document.createRange();
    range.setStart(m, 0);
    range.setEndBefore(keep);
    range.deleteContents();
    renderedFrom += RENDER_BATCH;
    m.scrollBy({ top: keep.getBoundingClientRect().top - top, behavior: "instant" });
  }
  function renderAll(list) {
    closeFind(false);
    hideMessageCopy();
    cancelJump();
    userScrollUntil = 0;
    items = new Map(list.map((i) => [i.id, i]));
    historyIds = [...items.keys()];
    renderedFrom = Math.max(0, list.length - RENDER_WINDOW);
    renderedTo = list.length;
    // A whole transcript put on screen is history: its rows never replay their entrance
    // (that read as the panel opening a second time). Only new arrivals animate.
    const rows = renderRows(renderedFrom, renderedTo);
    stopGlide(); // (a different transcript: nothing carries over)
    els.messages.replaceChildren(rows);
    followingLatest = true;
    latestBelow = false;
    renderWidgetStarter();
    renderTyping(false);
    pinLatest();
    renderLatest();
  }
  // Add the next earlier part above what's shown, keeping what you're reading in place.
  function renderEarlier() {
    if (renderedFrom === 0) return;
    const from = Math.max(0, renderedFrom - RENDER_BATCH);
    const rows = renderRows(from, renderedFrom);
    renderedFrom = from;
    // Hold the row that was first where it was (whether or not the browser anchors itself).
    const m = els.messages, ref = m.firstElementChild, top = ref?.getBoundingClientRect().top;
    m.prepend(rows);
    if (ref) m.scrollBy({ top: ref.getBoundingClientRect().top - top, behavior: "instant" });
  }

  // Drop offscreen DOM after a visit to history, not the messages themselves. Keep
  // anything being selected or acted on, and leave the visible bottom undisturbed.
  function trimEarlier() {
    const m = els.messages, selection = window.getSelection();
    if (detached() || m.contains(document.activeElement) || (selection && !selection.isCollapsed && m.contains(selection.anchorNode)) || copyRow) return;
    const end = historyIds.length - RENDER_WINDOW;
    if (renderedFrom >= end) return;
    const newest = m.lastElementChild;
    // Normally 80 rows are ample. Do not trim if the tail is too short to fill the view.
    const keep = m.querySelector(`[data-id="${historyIds[end]}"]`);
    if (!keep || newest.offsetTop + newest.offsetHeight - keep.offsetTop < m.clientHeight) return;
    const range = document.createRange();
    range.setStart(m, 0);
    range.setEndBefore(keep);
    range.deleteContents();
    renderedFrom = end;
    pinLatest();
  }

  // ---------- the transcript moving as one ----------
  // When something joins the end of a conversation you are following (your message, the
  // typing dots, a reply, a new line of a reply that is streaming in), or the composer
  // shrinks after a send, every row on screen moves by the same distance. So the change is
  // applied at once and the transcript is drawn back where it was by one shared offset
  // (`translate` on the rows near the view: FLIP), which a critically damped spring brings
  // to zero. (Not a CSS variable on .messages: that restyled every word in it, every frame.)
  // A change mid-glide adds to the offset and keeps the spring's speed, so the motion bends
  // instead of stalling, snapping or restarting. New rows only fade in: they rise with the
  // rest from behind the composer. It settles in about 0.3 s and never overshoots.
  // Reduced Motion: no glide.
  const GLIDE_OMEGA = 15, HOLD_MS = 250, FADE_MS = 260;
  const following = () => followingLatest && !jumpFrame && !finding() && !reduced.matches && shown && !closing && chatInFront();
  let glideCount = 0; // how many rows, from the last, are in or near the view
  function drawGlide() {
    if (Math.abs(glideY) < 0.01) {
      for (const r of els.messages.children) if (r.style.translate) r.style.translate = r.style.willChange = "";
      return;
    }
    const by = `0 ${glideY.toFixed(2)}px`;
    let r = els.messages.lastElementChild;
    for (let i = 0; r && i < glideCount; i++, r = r.previousElementSibling) {
      r.style.translate = by;
      r.style.willChange = "translate"; // (a picture of its own while it moves: not repainted each frame)
    }
  }
  function countGlideRows() {
    const m = els.messages, top = m.getBoundingClientRect().top - m.clientHeight;
    glideCount = 0;
    for (let r = m.lastElementChild; r; r = r.previousElementSibling) {
      glideCount++;
      if (r.getClientRects().length && r.getBoundingClientRect().bottom < top) break;
    }
  }
  function stopGlide() {
    if (glideFrame) cancelAnimationFrame(glideFrame);
    glideFrame = 0;
    glideY = glideV = glideHoldUntil = 0;
    drawGlide();
  }
  function glideStep(now) {
    const dt = Math.min(0.032, Math.max(0.001, (now - glideLast) / 1000));
    glideLast = now;
    if (now >= glideHoldUntil) {
      // x'' = -w²x - 2wx', stepped exactly: (x0 + (v0 + w·x0)t)·e^(-wt)
      const e = Math.exp(-GLIDE_OMEGA * dt), c = glideV + GLIDE_OMEGA * glideY;
      glideY = (glideY + c * dt) * e;
      glideV = (glideV - GLIDE_OMEGA * c * dt) * e;
    }
    if (Math.abs(glideY) < 0.25 && Math.abs(glideV) < 6) {
      glideFrame = 0;
      glideY = glideV = 0;
      drawGlide();
      // in place: the end of the conversation is the browser's own again
      if (followingLatest && !jumpFrame) pinLatest();
      return;
    }
    drawGlide();
    glideFrame = requestAnimationFrame(glideStep);
  }
  // `hold`: the rows wait where they are drawn for a moment before gliding. A send shrinks
  // the composer now and its message arrives a moment later; the rows go straight to where
  // both put them, never down and then up.
  function glideRows(change, { hold = false } = {}) {
    if (!following()) return change();
    // They all move alike, so the last few are enough to measure (one can be the typing dots,
    // about to go).
    const known = new Set(els.messages.children), kids = [], before = new Map();
    for (let r = els.messages.lastElementChild; r && kids.length < 3; r = r.previousElementSibling) {
      if (!r.getClientRects().length) continue;
      kids.unshift(r);
      before.set(r, r.getBoundingClientRect().top);
    }
    const result = change();
    const fresh = [...els.messages.children].filter((r) => !known.has(r) && r.getClientRects().length);
    // (their own CSS entrance would play on top)
    for (const r of fresh) r.classList.add("no-anim");
    if (followingLatest && !jumpFrame) pinLatest();
    // Every row above the change moved by the same distance: any one still there says how far.
    const ref = kids.findLast((r) => r.isConnected && r.getClientRects().length);
    let dy = ref ? before.get(ref) - ref.getBoundingClientRect().top : 0;
    // The first message of a chat has nothing above it to rise with: a short rise of its own.
    if (!ref && fresh.length) dy = Math.min(18, fresh.at(-1).getBoundingClientRect().height);
    for (const r of fresh) {
      r.animate([{ opacity: 0 }, { opacity: 1 }], { duration: FADE_MS, easing: "cubic-bezier(0.25, 0.1, 0.25, 1)" }).id = "row-fade";
    }
    if (Math.abs(dy) >= 0.5) {
      glideY += dy;
      glideHoldUntil = hold ? performance.now() + HOLD_MS : 0;
      countGlideRows();
      drawGlide();
      // the end is where the rows will sit, not where they are drawn now
      if (followingLatest && !jumpFrame) pinLatest();
      if (!glideFrame) {
        glideLast = performance.now();
        glideFrame = requestAnimationFrame(glideStep);
      }
    } else if (!hold) glideHoldUntil = 0;
    return result;
  }

  function upsertItem(item) {
    refreshFind(item);
    const stick = followingLatest && !jumpFrame;
    const existing = els.messages.querySelector(`[data-id="${item.id}"]`);
    if (items.has(item.id) && !existing) {
      // an earlier row not yet in the page: it shows its new state when scrolled to
      items.set(item.id, item);
      return;
    }
    if (!items.has(item.id) && detached()) {
      // Reading an old part of the chat: the new row joins when the tail is mounted again.
      historyIds.push(item.id);
      items.set(item.id, item);
      if (["assistant", "question", "permission", "error", "info"].includes(item.role)) latestBelow = true;
      renderLatest();
      return;
    }
    if (!items.has(item.id)) {
      historyIds.push(item.id);
      renderedTo = historyIds.length;
    }
    items.set(item.id, item);
    els.messages.querySelector(".widget-starter")?.remove();
    if (existing && item.role === "assistant" && existing.classList.contains("assistant")) {
      // a reply streaming in: just the words change, nothing re-animates or flickers; a new
      // line moves the conversation up with the same glide, not a jump
      itemByRow.set(existing, item);
      if (stick) glideRows(() => updateReply(existing, item.text));
      else updateReply(existing, item.text);
    } else if (existing?.classList.contains("build-note") && item.meta?.buildNotice === "build") {
      if (stick) glideRows(() => updateBuildNote(existing, item));
      else updateBuildNote(existing, item);
    } else if (existing) {
      const el = renderItem(item);
      el.classList.add("no-anim"); // it's already on screen: no second entrance
      existing.replaceWith(el);
    } else {
      const el = renderItem(item);
      glideRows(() => {
        const typing = els.messages.querySelector(".typing");
        if (typing) typing.before(el);
        else els.messages.append(el);
        renderTyping(false);
      });
    }
    renderTyping();
    tickClocks();
    if (stick) {
      if (historyIds.length - renderedFrom >= RENDER_WINDOW + RENDER_BATCH) trimEarlier();
      pinLatest();
    } else if (!existing && ["assistant", "question", "permission", "error", "info"].includes(item.role)) {
      latestBelow = true;
      renderLatest();
    }
  }

  function renderTyping(glide = true) {
    const existing = els.messages.querySelector(".typing");
    // the typing dots are always last: the message before them is the latest one
    const lastEl = existing ? existing.previousElementSibling : els.messages.lastElementChild;
    const lastIsStreaming = lastEl && lastEl.classList.contains("assistant");
    const show = !!(busy && !compacting && !waiting && !lastIsStreaming && !detached());
    if (show === !!existing) return;
    const change = () => {
      if (show) {
        const t = document.createElement("div");
        t.className = "typing";
        t.innerHTML = "<i></i><i></i><i></i>";
        els.messages.append(t);
      } else existing.remove();
      if (followingLatest && !jumpFrame) pinLatest();
    };
    if (glide) glideRows(change);
    else change();
  }

  // New Luna code that waits to be built: why, above the message box, and a button if it can
  // be built in this chat. That sends the same words you could type (see `luna_build_request`).
  const buildBar = $("build-wait"), buildHere = buildBar.querySelector("button");
  function renderBuildWait() {
    const text = buildWait?.text || "", change = () => {
      buildBar.hidden = !text;
      if (text) buildBar.firstElementChild.textContent = text;
      buildHere.hidden = !buildWait?.build;
    };
    if (buildBar.hidden === !text && (!text || buildBar.firstElementChild.textContent === text && buildHere.hidden === !buildWait.build)) return;
    glideRows(change);
    retarget();
  }
  buildHere.addEventListener("click", async () => {
    if (!buildWait?.build || buildHere.disabled) return;
    buildHere.disabled = true;
    try {
      await privateTurn;
      // (answered once the build is over; its card says the rest)
      await invoke("send_message", { chat: chatId, text: `Build and test this update: ${buildWait.build}`, files: [] });
    } catch (e) { showNote(String(e), 6000); } finally { buildHere.disabled = false; }
  });

  function renderStatus() {
    renderChatFooter();
    renderBuildWait();
    for (const r of document.querySelectorAll('input[name="perm"]')) r.disabled = busy;
    // Only say something when there's something to know.
    let text = "";
    let cls = "";
    if (waiting) { text = "Waiting for you"; cls = "ask"; }
    else if (busy && compacting) { text = "Compacting"; cls = "compacting"; }
    else if (busy || building) text = "Working";
    if (els.status.textContent !== text) els.status.textContent = text;
    els.status.title = cls === "compacting" ? "Summarizing earlier messages to make room for the conversation to continue."
      : building ? "Building and testing this project." : "";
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

  function renderChatFooter() {
    const label = (id, text) => { $(id).textContent = text; $(id).title = text; };
    const s = view();
    const project = projects.find((p) => p.path === s.project)?.name || (s.project && lastPart(s.project));
    const worktree = worktrees.find((w) => w.path === s.worktree)?.name || (s.worktree && lastPart(s.worktree));
    const named = (s) => s.replace(/(^|[\s-])\p{L}/gu, (c) => c.toLocaleUpperCase());
    const count = (n) => n >= 1000 ? `${+(n / 1000).toFixed(1)}k` : String(n);
    label("chat-project", widgetChat ? `Widget: ${widgetChatName()}` : project ? `Project: ${named(project)}${s.worktree && s.worktree !== s.project && worktree ? ` · ${named(worktree)}` : ""}` : "No Project");
    const { model, context, staleModel, staleContext } = metricsNow();
    label("chat-model", model ? `Model: ${model}` : "Model: —");
    if (!model) $("chat-model").title = "Model appears when the agent exposes its active model.";
    else if (staleModel) $("chat-model").title = `Model: ${model} (last reported)`;
    $("chat-model").classList.toggle("stale", staleModel);
    $("chat-footer").querySelector(".chat-context").classList.toggle("stale", staleContext);
    const hasContext = !!context;
    const percent = hasContext ? Math.round(context.used / context.limit * 100) : null;
    const unused = !hasContext && !!s.agent && !items.size && !s.conversation;
    label("chat-context", hasContext ? `Context: ${percent}%` : unused ? "Context: 0%" : "Context: —");
    if (hasContext) $("chat-context-tokens").textContent = `${count(context.used)} / ${count(context.limit)}`;
    $("chat-context-tokens").hidden = !hasContext;
    if (unused) $("chat-context").title = "Nothing sent yet.";
    else if (!hasContext) $("chat-context").title = "Context appears when the agent exposes current usage and capacity.";
    const bar = $("chat-context-bar");
    bar.hidden = !hasContext;
    if (hasContext) {
      bar.max = context.limit;
      bar.value = context.used;
      bar.setAttribute("aria-valuetext", `${percent}% used, ${context.used.toLocaleString()} of ${context.limit.toLocaleString()} tokens`);
    }
  }

  // The chip: where you are, bright (the project, or the widget), then who you're with.
  function renderSummary() {
    renderChatFooter();
    const sel = view();
    const p = projects.find((x) => x.path === sel.project);
    const w = worktrees.find((x) => x.path === sel.worktree);
    const c = conversations.find((x) => x.id === sel.conversation);
    if (widgetChat) {
      const title = widgetChatName();
      els.summaryText.innerHTML = sel.agent ? `<b>${esc(title)}</b> · ${esc(shortName(sel.agent))}` : `<b>${esc(title)}</b>`;
      els.summary.title = `${title} › ${c?.title || (sel.conversation ? "Current Conversation" : "New Conversation")}`;
      return;
    }
    if (!sel.project) {
      els.summaryText.textContent = "Choose a project";
      return;
    }
    const projectName = p ? p.name : lastPart(sel.project);
    const name = shortName(sel.agent);
    const conv = sel.conversation ? (c ? c.title : "Current Conversation") : "New Conversation";
    // the worktree too, so you always know which copy of the project she's working in
    const wt = w && w.name !== projectName ? ` · ${esc(w.name)}` : "";
    els.summaryText.innerHTML = `<b>${esc(projectName)}</b>${wt} · ${esc(name)}`;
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

  function renderAgentPills(container, selected, offered = agents) {
    container.replaceChildren();
    const list = offered;
    if (!list.length) container.append(el("span", "group-note", "No agents added in Chat"));
    for (const a of list) {
      const b = document.createElement("button");
      b.dataset.agent = a.id;
      b.setAttribute("role", "radio");
      b.textContent = a.name;
      if (container === els.agent) {
        b.setAttribute("aria-disabled", String(!a.available));
        if (!widgetChat) {
          b.setAttribute("aria-haspopup", "menu");
          b.setAttribute("aria-expanded", "false");
        }
      } else b.disabled = !a.available;
      b.title = a.available ? a.path || "" : a.why ? a.why : isCustom(a.id) ? `${a.name} isn't installed yet · Chat › Manage agents` : `Luna can't find ${a.name} · set where it is in Chat › Manage agents`;
      b.setAttribute("aria-checked", String(a.id === selected));
      container.append(b);
    }
  }
  function renderAgents() {
    if (actionFlyout && els.agent.contains(actionFlyout.trigger)) closeBubbleMenu(false, false);
    renderAgentPills(els.agent, view().agent);
    $("agent-menu-hint").hidden = !agents.length || !!widgetChat;
    $("conversation-row").hidden = !sel.agent || !keepsConversations(sel.agent);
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
    if (!openChats.some(({ selection: s }) => s?.conversation && listedHere(s.worktree) && (s.agent === "pi" || s.agent === "claude"))) return;
    const titles = await invoke("open_chat_titles").catch(() => null);
    if (request !== titleRequest || !Array.isArray(titles)) return;
    const visible = new Set(openChats.map((chat) => titleKey(chat.selection)));
    for (const { selection, title } of titles) {
      const key = titleKey(selection);
      if (title && visible.has(key)) openTitles.set(key, title);
    }
    paintOpenTitles();
  }

  // Don't rebuild a picker just because a title arrived: preserve row focus,
  // controls and unread or working state.
  function paintOpenTitles() {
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
  function acceptChatTitle(selection, title) {
    if (!selection?.conversation || !title) return;
    const key = titleKey(selection);
    if (openChats.some(chat => titleKey(chat.selection) === key)) {
      ++titleRequest; // a lookup made before this event may have the old name
      openTitles.set(key, title);
      paintOpenTitles();
    }
    if (widgetChat && samePath(selection.worktree, widgetChat.path)) {
      const key = JSON.stringify([widgetChat.id, selection.agent, selection.conversation]);
      const row = [...$("widget-chats").children].find(li => li.dataset.key === key);
      if (row) {
        row.dataset.updatedTitle = title;
        const name = row.querySelector(".bubble-name > span");
        if (name) name.textContent = title;
        const remove = row.querySelector("button.danger");
        if (remove) {
          remove.title = "Delete chat";
          remove.setAttribute("aria-label", `Delete chat: ${title}`);
        }
      }
    }
  }
  // Ordinary Chat and widget histories use the same row, with their own scope and actions.
  function chatRowButton(title, detail, chat, current) {
    const pick = el("button", "open-chat-pick");
    pick.innerHTML = '<span class="bubble-name"><span></span><small></small></span><span class="chat-state"></span>';
    pick.querySelector(".bubble-name > span").textContent = title;
    pick.querySelector("small").textContent = detail;
    const [state, label] = chat?.waitingForYou ? ["ask", "Needs you"] : (chat?.busy || chat?.building) ? ["working", chat.compacting ? "Compacting" : "Working"] : chat?.unread ? ["unread", "New reply"] : ["", ""];
    const status = pick.querySelector(".chat-state");
    status.className = "chat-state " + state;
    status.textContent = label;
    if (current) pick.setAttribute("aria-current", "true");
    return pick;
  }
  let closingOpenChat = null, drawnOpenChats = "";
  function renderOpenChats() {
    const ul = $("open-chats");
    renderWidgetReplyAttention();
    const openKeys = new Set(openChats.map((chat) => titleKey(chat.selection)));
    for (const key of openTitles.keys()) if (!openKeys.has(key)) openTitles.delete(key);
    // Only the desktop Replies picker crosses scopes. A chat's own picker and
    // header dot reflect its place, never another widget, draft or Main Chat.
    const local = openChats.filter((c) => listedHere(c.selection?.worktree));
    els.summary.classList.toggle("attn", local.some((c) => c.id !== chatId && (c.unread || c.waitingForYou)));
    const rows = repliesOnly ? openChats.filter((c) => c.unread && reachable(c)) : local;
    // The host can send a new list before the close command returns. Keep the visible
    // rows in place until the confirmed removal has finished folding.
    if (closingOpenChat?.panel === panelRequest && pickerOpen() && !repliesOnly && closingOpenChat.row.parentElement === ul) return;
    const empty = $("open-chats-empty");
    empty.hidden = rows.length > 0 || !$("reply-status").hidden;
    empty.textContent = repliesOnly ? "No unread replies" : "No open chats yet";
    // Every step an agent takes reports here: rows that would come out the same stay.
    const look = JSON.stringify([repliesOnly, chatId, widgetChat && widgetChatName(), rows, rows.map(chatTitle), projects.map((p) => [p.path, p.name])]);
    if (look === drawnOpenChats && ul.childElementCount === rows.length) return;
    drawnOpenChats = look;
    // Another chat's news must not move the keyboard off the current row.
    const active = document.activeElement, focused = active?.closest("#open-chats li")?.dataset.chat;
    const control = active?.matches(".icon-btn") ? ".icon-btn" : ".open-chat-pick";
    ul.replaceChildren();
    for (const c of rows) {
      const here = c.id === chatId;
      const li = document.createElement("li");
      li.dataset.chat = c.id;
      li.className = "open-chat" + (here ? " current" : "");
      const s = c.selection || {};
      const where = projects.find((p) => p.path === s.project);
      if (repliesOnly) {
        const place = placeOf(c);
        const pick = chatRowButton(chatTitle(c), `${c.agentName} · ${place ? placeLabel(place) : "Main Chat"}`, c, false);
        pick.addEventListener("click", () => void showBubble({ mode: `reply:${c.id}` }));
        li.append(pick);
        ul.append(li);
        continue;
      }
      const pick = chatRowButton(chatTitle(c), `${c.agentName} · ${widgetChat ? widgetChatName() : where ? where.name : lastPart(s.worktree || "")}`, c, here);
      pick.addEventListener("click", () => void switchChat(c.id, { fromPicker: true }));
      li.append(pick);
      const x = document.createElement("button");
      x.className = "icon-btn danger";
      x.title = "Remove from Open chats";
      x.setAttribute("aria-label", `Remove ${chatTitle(c)} from Open chats`);
      x.innerHTML = '<svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6 6 18"/></svg>';
      x.addEventListener("click", () => void removeOpenChat(c.id, li, x));
      li.append(x);
      ul.append(li);
    }
    if (focused) [...ul.children].find((li) => li.dataset.chat === focused)?.querySelector(control)?.focus({ preventScroll: true });
  }
  async function removeOpenChat(id, row, button) {
    if (closingOpenChat) return;
    const removal = closingOpenChat = { row, panel: panelRequest };
    const adjacent = (row.nextElementSibling || row.previousElementSibling)?.dataset.chat;
    const hadFocus = row.contains(document.activeElement);
    const sameList = () => removal.panel === panelRequest && pickerOpen() && !repliesOnly;
    button.disabled = true;
    let removed = false;
    try {
      const snap = await serial(() => invoke("close_chat", { chat: id }));
      if (snap.chat != null && snap.chat !== chatId) await settle(snap);
      else if (snap.chats) openChats = snap.chats;
      removed = true;
      if (sameList()) await retireRow(row, true);
    } catch (e) {
      button.disabled = false;
      showNote(String(e), 4000);
    } finally {
      closingOpenChat = null;
      if (removed) {
        const active = document.activeElement;
        const focusedChat = active?.closest("#open-chats li")?.dataset.chat;
        renderOpenChats();
        if (sameList() && document.activeElement === document.body && (focusedChat || hadFocus)) {
          const next = [...$("open-chats").children].find(li => li.dataset.chat === (focusedChat || adjacent));
          const control = focusedChat && active.matches(".icon-btn") ? ".icon-btn" : ".open-chat-pick";
          (next?.querySelector(control) || $("btn-picker-close")).focus({ preventScroll: true });
        }
        retarget();
      } else if (hadFocus && sameList() && document.activeElement === document.body) {
        button.focus({ preventScroll: true });
      }
    }
  }
  const switchChat = (id, how = {}) => how.fromPicker ? fromPickerTo(() => showChat(id, how)) : showChat(id, how);
  async function fromPickerTo(go) {
    leavingPicker++;
    try {
      return await go();
    } finally {
      if (!--leavingPicker) {
        void refreshChatBuild();
        void catchUpWhere().catch((e) => showNote(String(e), 4000));
      }
    }
  }
  async function showChat(id, { notice = false, request = panelRequest, handoff = false, fromPicker = false } = {}) {
    try {
      // (not queued: a newer showing never waits behind a delayed one; Luna drops a stale
      // one by its showing)
      const snap = await invoke("show_chat", { chat: id, ...(notice && { notice, showing: showingNow }), have: have() });
      if (request !== panelRequest) return false;
      if (snap.chat !== chatId) await settle(snap, handoff);
      if (request !== panelRequest) return false;
    } catch (e) {
      if (!notice) showNote(String(e), 4000);
      return false;
    }
    if (fromPicker) await revealTranscript(() => request === panelRequest && !closing);
    else setPicker(false);
    return request === panelRequest;
  }

  function showReplyError() {
    const line = $("reply-status");
    line.textContent = "That chat is no longer available.";
    line.hidden = false;
    renderOpenChats();
  }
  const pendingIn = (list) => (list || []).some((i) => (i.role === "permission" || i.role === "question") && i.meta && i.meta.status === "pending");
  // Transcripts of the chats shown lately. Luna is told which this page has (`have`), and
  // sends only what changed in one since: a long conversation is megabytes.
  const KEPT_CHATS = 4;
  const keptChats = new Map(); // chat -> { transcript, rev, items }
  let shownTranscript = null; // the same for the chat on screen
  const noteTranscript = (snap) => (shownTranscript = snap.rev == null ? null : { transcript: snap.transcript, rev: snap.rev });
  const have = () => [...keptChats].map(([chat, k]) => ({ chat, transcript: k.transcript, rev: k.rev }));
  function keepTranscript() {
    if (!shownTranscript || chatId == null) return;
    keptChats.delete(chatId);
    keptChats.set(chatId, { ...shownTranscript, items });
    if (keptChats.size > KEPT_CHATS) keptChats.delete(keptChats.keys().next().value);
  }
  // a snapshot's whole transcript (null: it's only what changed in one this page hasn't got)
  function transcriptOf(snap) {
    if (snap.since == null) return snap.items || [];
    const kept = keptChats.get(snap.chat);
    if (!kept || kept.transcript !== snap.transcript || kept.rev > snap.since) return null;
    const whole = new Map(kept.items);
    for (const item of snap.items) whole.set(item.id, item);
    return [...whole.values()];
  }
  // Luna's answer to choosing a chat. Its transcript comes as a "reset" event, in order with
  // everything said in it since; the answer itself can arrive first.
  const awaited = new Map();
  async function settle(snap, handoff = false) {
    if (snap.chat != null && snap.chat === chatId) return;
    if (snap.sent == null) return useSnapshot(snap, handoff);
    if (snap.sent) {
      await new Promise((resolve) => {
        awaited.set(snap.chat, resolve);
        setTimeout(resolve, 2000);
      });
      awaited.delete(snap.chat);
      if (snap.chat === chatId) return;
    }
    const now = await invoke("get_snapshot");
    if (now.chat === snap.chat && now.chat !== chatId) await useSnapshot(now, handoff);
  }
  // a chat put on screen (switched to, or started): its words, and where it is in the pickers
  async function useSnapshot(snap, handoff = false) {
    let list = transcriptOf(snap);
    if (!list) {
      const whole = await invoke("get_snapshot");
      if (whole.chat !== snap.chat) return; // (another has been chosen since)
      snap = whole;
      list = snap.items || [];
    }
    const before = sel, moved = chatId !== snap.chat;
    if (moved) {
      keepDraft(chatId, { text: els.input.value, files: attached });
      saveWidgetComposer();
      keepTranscript();
      chatId = snap.chat;
      const draft = drafts.get(chatId);
      const key = widgetComposerKey(snap.selection);
      replaceComposer(draft?.text ?? (key && widgetUnsent[key]) ?? "", draft?.files || (key && unsentFiles.get(key)) || []);
      hideCommands();
    }
    if (snap.chats) openChats = snap.chats;
    sel = snap.selection;
    if (!leavingPicker) void refreshChatBuild();
    setMetrics(sel, snap.model, snap.context);
    if (widgetChat && moved) {
      closePreview();
      widgetChat.status = null;
      renderReview();
      if (samePath(sel.worktree || "", widgetChat.path)) void refreshDraft();
    }
    busy = snap.busy;
    building = !!snap.building;
    buildWait = snap.buildWait;
    compacting = !!snap.compacting;
    currentUnread = !!snap.unread;
    keptChats.delete(chatId); // (it's on screen now)
    noteTranscript(snap);
    waiting = pendingIn(list);
    renderAll(list);
    awaited.get(chatId)?.();
    renderStatus();
    whereStale ||= before.project !== sel.project || before.worktree !== sel.worktree || before.agent !== sel.agent;
    if (!leavingPicker) {
      const where = catchUpWhere();
      // Picker metadata is not needed to show or answer the inline card.
      if (handoff) void where.catch(() => {});
      else await where;
    }
    updateNote();
    renderLatest();
    reportChatView();
    if (chatInFront() && !pickerOpen()) els.input.focus({ preventScroll: true });
  }
  // You chose a chat in the picker: what's under Project there stays as it is until the chat has
  // taken its place, rather than changing line by line on its way out.
  let leavingPicker = 0, whereStale = false;
  async function catchUpWhere() {
    const stale = whereStale;
    whereStale = false;
    if (stale) await showWhere();
    else renderConversations();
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

  // A linked checkout may not be first in Git's list. Prefer the folder chosen in Projects.
  const defaultWorktree = () => worktrees.find(w => samePath(w.path, sel.project))?.path || worktrees[0]?.path || "";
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
    const list = cwd && agent ? await invoke("list_conversations", { agent, cwd }) : [];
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
    const mine = pendingSel = { ...selection };
    renderAgents();
    renderSummary();
    let snap;
    try {
      snap = await serial(() => invoke("select", { selection, ...(resume && { resume }), have: have() }));
    } catch (e) {
      clearChatBuild();
      throw e;
    } finally {
      if (pendingSel === mine) pendingSel = null;
    }
    // (already on screen, if its "reset" came first)
    if (snap.chat == null || snap.chat !== chatId) await settle(snap);
    else {
      sel = snap.selection;
      setMetrics(sel, snap.model, snap.context);
      renderChatFooter();
    }
    renderAgents();
    renderSummary();
    updateNote();
    renderAgentSetup();
    void refreshChatBuild();
  }

  els.project.addEventListener("change", async () => {
    sel.project = els.project.value;
    holdChatBuild();
    const request = worktreeRequest + 1;
    if (!(await loadWorktrees())) return;
    sel.worktree = defaultWorktree();
    renderWorktrees();
    sel.conversation = "";
    const selection = { ...sel };
    await loadConversations();
    if (request !== worktreeRequest || sel.project !== selection.project || sel.worktree !== selection.worktree || sel.agent !== selection.agent || sel.conversation !== selection.conversation) return;
    await applySelection(selection);
  });
  els.worktree.addEventListener("change", async () => {
    sel.worktree = els.worktree.value;
    holdChatBuild();
    sel.conversation = "";
    await loadConversations();
    await applySelection();
  });
  els.agent.addEventListener("click", async (e) => {
    const b = e.target.closest("button");
    if (!b || b.dataset.agent == null) return;
    if (actionFlyout && els.agent.contains(actionFlyout.trigger)) closeBubbleMenu();
    if (b.getAttribute("aria-disabled") === "true" || b.dataset.agent === sel.agent) return;
    try {
      // (a widget's new chat stays new with another agent; its earlier ones are in Chats)
      const stayNew = !!widgetChat && !sel.conversation;
      await applySelection({ ...sel, agent: b.dataset.agent, conversation: "" }, !stayNew);
    } catch (e) {
      showNote(String(e), 4000);
    }
  });
  const enterConversation = (selection) => fromPickerTo(() => goToConversation(selection));
  async function goToConversation(selection) {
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
  // Search saved titles here and elsewhere. Picking a result opens it where it lives.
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

  async function findEverywhere(q, listed) {
    const words = q.toLowerCase().split(/\s+/).filter(Boolean);
    const owner = widgetChat, selection = sel;
    const found = await invoke("search_conversations", { query: q });
    if (owner !== widgetChat || selection !== sel) return [];
    return found.filter((f) => listedHere(f.cwd) && words.every((w) => f.title.toLowerCase().includes(w)))
      .filter((f) => !(f.agent === sel.agent && samePath(f.cwd, sel.worktree || "") && listed.has(f.id)))
      .map((f) => ({ label: marked(f.title, words),
        detail: [agentName(f.agent), lastPart(f.cwd), rel(f.updatedMs)].filter(Boolean).join(" · "),
        title: f.cwd, pick: () => openFound(f),
      }));
  }

  // The picker opens the same way however it's asked for (its chip, Send with no
  // project yet, the very first time), with everything in it up to date.
  const pickerOpen = () => els.context.classList.contains("open");
  const buildRow = $("chat-build-row"), buildToggle = $("chat-build-toggle");
  let buildSettings = null, buildRequest = 0;
  const buildTarget = () => pickerOpen() && !repliesOnly && !widgetChat && chatId != null && sel.worktree
    ? { chat: chatId, worktree: sel.worktree } : null;
  const sameBuildTarget = (target) => {
    const shown = buildTarget();
    return shown?.chat === target.chat && shown?.worktree === target.worktree;
  };
  // Nothing to press for now, in the same place.
  function holdChatBuild() {
    buildRequest++;
    buildSettings = null;
    buildToggle.disabled = true;
  }
  function clearChatBuild() {
    holdChatBuild();
    buildRow.hidden = true;
  }
  async function refreshChatBuild() {
    const target = buildTarget();
    if (target && buildSettings && sameBuildTarget(buildSettings.target)) return;
    if (!target) return clearChatBuild();
    // (the row keeps its place until the answer is here, so nothing below it jumps up and back)
    holdChatBuild();
    const request = buildRequest;
    const enabled = await invoke("chat_build_automation", target).catch(() => null);
    if (request !== buildRequest || !sameBuildTarget(target)) return;
    if (typeof enabled !== "boolean") {
      clearChatBuild();
      retarget();
      return;
    }
    buildSettings = { target, enabled };
    buildToggle.checked = enabled;
    buildToggle.disabled = false;
    buildRow.hidden = false;
    retarget();
  }
  buildToggle.addEventListener("change", async (event) => {
    const settings = buildSettings;
    if (!event.isTrusted) {
      buildToggle.checked = settings?.enabled ?? false;
      return;
    }
    if (!settings || !sameBuildTarget(settings.target) || buildToggle.disabled) return;
    const enabled = buildToggle.checked;
    buildToggle.checked = settings.enabled;
    buildToggle.disabled = true;
    try {
      const saved = await invoke("chat_build_automation", { ...settings.target, enabled });
      if (buildSettings !== settings || !sameBuildTarget(settings.target)) return;
      if (typeof saved !== "boolean") throw new Error("Automatic builds aren't available for this worktree.");
      settings.enabled = saved;
      showNote(saved ? "Automatic builds on for this project." : "Automatic builds off for this project.", 3500);
    } catch (error) {
      if (buildSettings === settings && sameBuildTarget(settings.target)) showNote(error.message || String(error), 5500);
    } finally {
      if (buildSettings === settings && sameBuildTarget(settings.target)) {
        buildToggle.checked = settings.enabled;
        buildToggle.disabled = false;
        retarget();
      }
    }
  });
  function setPicker(open, { still, replies = false, history } = {}) {
    if (open) closeFind(false);
    repliesOnly = open && replies;
    if (!open && widgetChat) widgetChat.pickerFromSettings = false;
    if (history) {
      drawWidgetChats(history);
      $("picker").scrollTop = 0;
    }
    els.context.inert = !open;
    els.context.classList.toggle("open", open);
    els.context.classList.toggle("replies-only", repliesOnly);
    const title = repliesOnly ? "Unread replies" : "Chat with";
    $("picker-title").textContent = title;
    $("agent-title").textContent = widgetChat ? "Choose an Agent" : "Agent";
    els.context.setAttribute("aria-label", title);
    $("open-chats-title").hidden = repliesOnly;
    $("reply-status").hidden = true;
    $("open-chats").setAttribute("aria-label", repliesOnly ? title : "Open chats");
    els.summary.setAttribute("aria-expanded", String(open));
    void refreshChatBuild();
    renderOpenChats();
    if (!widgetChat || !open || repliesOnly) clearWidgetChats();
    if (open) void refreshOpenTitles();
    if (open && !repliesOnly) {
      if (!history) void loadConversations().catch(() => {});
      if (widgetChat) {
        renderAgents();
        if (!history) void renderWidgetChats();
      }
      showAgentSettings();
    }
    if (!still) {
      retarget();
      reportChatView();
    }
  }
  // The chip and Back change pages with the same crossfade as every other page on the
  // glass (pageTransition): what both pages share, Back and the edge, stays put.
  els.summary.addEventListener("click", () => {
    if (pickerOpen()) return void backFromPicker();
    if (widgetChat?.from) return void openWidgetHistory();
    void pageTransition(() => { if (!pickerOpen()) setPicker(true); });
  });

  // ---------- "/": everything the agent can do ----------
  // Type "/" for what the agent you're talking to offers, as it describes it: its skills and
  // commands, and its settings (/model, /thinking, /mode…) with their choices. A setting
  // shows its choices; anything else is filled in for you to finish. The agent carries it
  // out the way it does in its own terminal.
  const cmdList = $("cmd-list");
  let commandExit = null;
  let commands = null; // for the current selection
  let commandsKey = "", modelChoicesKey = "", commandsRequest = null;
  const commandScope = () => JSON.stringify([chatId, sel.agent, sel.worktree]);
  let cmdActive = 0;
  let cmdShown = [];
  const hasCommands = (id) => !isCustom(id) || !!(agents.find((a) => a.id === id) || {}).commands;
  function loadCommands(key) {
    if (commandsRequest?.key === key) return commandsRequest.result;
    const request = { key };
    commandsRequest = request;
    commandsKey = key;
    commands = null;
    delete cmdList.dataset.error;
    const current = () => commandsRequest === request && commandScope() === key;
    request.result = (async () => {
      try {
        const list = await invoke("list_commands");
        if (current()) commands = list;
      } catch (e) {
        if (current()) {
          commands = [];
          cmdList.dataset.error = String(e);
        }
      } finally {
        if (commandsRequest === request) commandsRequest = null;
      }
    })();
    return request.result;
  }
  // what's typed: "/na" (looking for a command) or "/name …" (its choices, or its words)
  function typed() {
    const m = els.input.value.match(/^\/(\S*)(\s+([\s\S]*))?$/);
    return m && { name: m[1].toLowerCase(), more: !!m[2], rest: (m[3] || "").toLowerCase() };
  }
  async function updateCommands() {
    const t = typed();
    const key = commandScope();
    // Entering Pi's model picker asks Pi again; typing a filter doesn't poll it.
    const modelChoices = sel.agent === "pi" && t?.more && t.name === "model";
    const refreshModels = modelChoices && modelChoicesKey !== key;
    modelChoicesKey = modelChoices ? key : "";
    // (Customize's agent only writes: it has no commands)
    if (!t || widgetChat || (t.more && !t.name)) return hideCommands();
    if (!hasCommands(sel.agent)) return t.more ? hideCommands() : showCommandNote(`${agentName(sel.agent)} takes one message at a time, so it has no commands here`);
    if (!commands || commandsKey !== key || refreshModels) {
      showCommandNote(`Looking up ${shortName(sel.agent)}'s commands…`);
      await loadCommands(key);
      if (commandScope() === key && !cmdList.hidden && !cmdList.inert) return updateCommands();
      return;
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
    showCommandList();
  }
  function showCommandNote(text) {
    cmdList.innerHTML = "";
    const n = document.createElement("div");
    n.className = "note";
    n.textContent = text;
    cmdList.append(n);
    cmdShown = [];
    showCommandList();
  }
  function showCommandList() {
    commandExit?.cancel();
    commandExit = null;
    cmdList.inert = false;
    cmdList.hidden = false;
  }
  function hideCommands(immediate = false) {
    modelChoicesKey = "";
    cmdShown = [];
    if (cmdList.hidden) return;
    const finish = () => {
      cmdList.hidden = true;
      commandExit?.cancel();
      commandExit = null;
    };
    cmdList.inert = true;
    if (immediate || reduced.matches || !cmdList.offsetHeight) return finish();
    if (commandExit) return;
    const style = getComputedStyle(cmdList);
    const start = { height: `${cmdList.offsetHeight}px`, opacity: style.opacity,
      paddingBlock: style.paddingBlock, marginBottom: style.marginBottom };
    for (const animation of cmdList.getAnimations()) animation.cancel();
    commandExit = cmdList.animate([start, { height: "0px", opacity: 0, paddingBlock: "0px", marginBottom: "0px" }],
      { duration: MENU_EXIT_MS, easing: MENU_EXIT_EASE, fill: "both" });
    commandExit.finished.then(finish, () => {});
  }
  function setCmdActive(i) {
    const opts = cmdList.querySelectorAll(".opt");
    if (!opts.length) return;
    cmdActive = (i + opts.length) % opts.length;
    opts.forEach((o, j) => o.classList.toggle("active", j === cmdActive));
    revealOption(cmdList, opts[cmdActive], cmdList.querySelector(".count"));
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
      if (e.isComposing || e.keyCode === 229) return;
      if (cmdList.hidden || cmdList.inert) return;
      if (!cmdShown.length) {
        if (e.key === "Escape") {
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
  let measuredWidth = 0, measuredText;
  function fitComposer() {
    const width = els.input.clientWidth, text = els.input.value;
    // A hidden textarea's width is zero. Keep its last size until it has real geometry.
    if (!width || (width === measuredWidth && text === measuredText)) return;
    measuredWidth = width;
    measuredText = text;
    measure.style.width = `${width}px`;
    measure.value = text || " ";
    const h = `${Math.min(120, measure.scrollHeight)}px`;
    if (h !== els.input.style.height) {
      els.input.style.height = h;
      if (followingLatest && !jumpFrame && chatInFront() && !pickerOpen()) pinLatest();
    }
  }
  function autosize() {
    fitComposer();
    edgeFade();
    sendButton();
  }
  // Width can change without any typing: a resize, a different surface, or a reveal.
  // Rechecking on height changes is cheap; the measurement key hasn't changed.
  new ResizeObserver(fitComposer).observe(els.input);
  new ResizeObserver(() => {
    if (followingLatest && !jumpFrame && chatInFront() && !pickerOpen() && !closing) pinLatest();
  }).observe(els.messages);
  document.fonts.ready.then(() => { measuredWidth = 0; fitComposer(); });
  function replaceComposer(text, files = attached) {
    els.input.value = text;
    if (files !== attached) setAttached(files);
    // Don't carry the previous draft's internal scroll offset to the new value.
    els.input.setSelectionRange(text.length, text.length);
    els.input.scrollTop = 0;
    autosize();
  }
  // a long message scrolled in its box: its top line fades rather than being sliced through
  const edgeFade = () => els.input.classList.toggle("scrolled", els.input.scrollTop > 0);
  els.input.addEventListener("scroll", edgeFade);
  els.input.addEventListener("input", autosize);
  // Pi starts when you begin to write, not when you open Chat (that made the computer work
  // hard just to look). Luna ignores it if it's running already.
  let warmed = null;
  els.input.addEventListener("input", () => {
    if (!els.input.value.trim()) return void (warmed = null); // the next message asks again
    if (warmed === chatId || widgetChat || busy || sel.agent !== "pi" || chatId == null) return;
    warmed = chatId;
    invoke("warm_agent", { chat: chatId }).catch(() => {});
  });
  els.input.addEventListener("input", () => saveWidgetComposer());
  els.input.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing && e.keyCode !== 229) {
      e.preventDefault();
      send();
    }
  });
  els.send.addEventListener("click", () => (busy && !somethingToSend() ? invoke("stop_agent", { chat: chatId }) : send()));

  async function send() {
    const text = els.input.value;
    if (!somethingToSend()) return;
    if ((widgetChat && !samePath(sel.worktree || "", widgetChat.path)) || (!widgetChat && isWorkspace(sel.worktree))) {
      showNote("Wait for Chat to switch.");
      return;
    }
    if (freshChatDiscovering || !sel.agent || !agents.some(a => a.id === sel.agent)) return setPicker(true);
    if (!sel.worktree) {
      setPicker(true);
      showNote("Pick a project first");
      return;
    }
    const draftFiles = attached.slice();
    const files = draftFiles.map(({ name, path, mime, data }) => ({ name, path, mime, data }));
    const sendChat = chatId;
    saveWidgetComposer("", []);
    // A long message's box shrinks back to one line: the conversation glides down into the
    // room instead of jumping.
    glideRows(() => replaceComposer("", []), { hold: true });
    if (pickerOpen() && (widgetChat || projects.length)) setPicker(false);
    // a command may change what the agent offers (or what its settings are on)
    if (text.startsWith("/")) commands = null;
    try {
      await privateTurn; // A recently closed private widget may still be clearing its view.
      await invoke("send_message", { chat: sendChat, text, files });
    } catch (e) {
      // A build or a private view can pause Chat before sending. Restore this draft if the
      // user hasn't switched conversations or started a new draft meanwhile.
      const paused = String(e) === "Luna is reviewing or building an update. Chat replies resume when it finishes." ||
        /^(A widget is showing private things|Your Inbox is open)/.test(String(e));
      if (paused && !widgetChat && chatId === sendChat && !somethingToSend()) {
        replaceComposer(text, draftFiles);
      } else if (widgetChat && !els.input.value) {
        replaceComposer(text, []);
        saveWidgetComposer();
      }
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
      const next = change(attached);
      if (widgetChat && next.length > attached.length) return showNote("Customize takes words only. Describe what you want instead.", 4000);
      setAttached(next);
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
  const chatInFront = () => els.widget.hidden && els.settings.hidden && els.approve.hidden && els.draft.hidden
    && !bubbleEl.classList.contains("previewing");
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
  // Streamed text arrives as small deltas; redraw each bubble at most once per drawing.
  const pendingRender = new Set();
  // (30 times a second is as smooth to read as 60, for half the work)
  const STREAM_MS = 30;
  let frameRequested = false, streamedAt = 0;
  function scheduleRender(id) {
    pendingRender.add(id);
    if (frameRequested) return;
    frameRequested = true;
    requestAnimationFrame(function draw(now) {
      if (now - streamedAt < STREAM_MS) return void requestAnimationFrame(draw);
      streamedAt = now;
      frameRequested = false;
      for (const pid of pendingRender) {
        const it = items.get(pid);
        if (it) upsertItem(it);
      }
      pendingRender.clear();
    });
  }
  listen("chat-title", ({ payload }) => acceptChatTitle(payload?.selection, payload?.title));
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
      const result = p.item.meta?.buildResult;
      const announce = result && !items.get(p.item.id)?.meta?.buildResult && transcriptView() != null;
      pendingRender.delete(p.item.id);
      upsertItem(p.item);
      if (announce) showNote(result, 6000);
    }
    // the agent put words in your message box (a Pi extension, say)
    if (p.kind === "draft" && typeof p.text === "string") {
      replaceComposer(p.text);
      saveWidgetComposer();
      if (transcriptView() != null) els.input.focus({ preventScroll: true });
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
      const stopped = busy && !p.busy;
      busy = p.busy;
      building = !!p.building;
      buildWait = p.buildWait;
      compacting = !!p.compacting;
      currentUnread = !!p.unread;
      renderLatest();
      if (p.selection?.agent === sel.agent && typeof p.model === "string") setMetrics(sel, p.model, p.context);
      waiting = p.waitingForYou;
      if (p.selection && p.selection.conversation !== sel.conversation) {
        const previousKey = widgetComposerKey(sel);
        const wasBlank = !sel.conversation;
        sel.conversation = p.selection.conversation;
        if (wasBlank && previousKey && sel.conversation) {
          keepUnsent(previousKey, "");
          unsentFiles.delete(previousKey);
          saveWidgetComposer();
        }
        clearTimeout(convRefresh);
        convRefresh = setTimeout(loadConversations, 1200);
        renderConversations();
      }
      // (after its conversation is known: the draft belongs to that)
      if (widgetChat && samePath(sel.worktree || "", widgetChat.path) && (stopped || p.completedReply)) void refreshDraft();
      renderStatus();
      if (p.unread && chatView() != null) reportChatView(true);
    }
  });
  listen("widget-delete-error", (e) => showNote(`Couldn’t delete widget: ${e.payload}`, 6000));
  listen("settings-changed", (e) => {
    const order = JSON.stringify(settings.menuOrder || []);
    const roster = (v) => JSON.stringify([v.connectedBuiltins, v.customAgents]);
    const before = roster(settings);
    settings = e.payload || settings;
    if (widgetChat && before !== roster(settings)) void refreshConnectedAgents();
    // Native menu edits can arrive without a different menu order (such as Archive).
    if (!changingShortcuts && Array.isArray(settings.shortcuts) && Array.isArray(settings.archivedShortcuts)) {
      const next = settings.shortcuts.slice(0, maxShortcuts());
      const archived = settings.archivedShortcuts;
      if (JSON.stringify([next, archived]) !== JSON.stringify([shortcuts, archivedShortcuts])) {
        shortcuts = next.map((s) => ({ ...s }));
        archivedShortcuts = archived.map((s) => ({ ...s }));
        if (toolsActive()) {
          renderShortcuts();
          loadLooks(true);
        }
      } else if (JSON.stringify(settings.menuOrder || []) !== order) renderShortcuts();
    } else if (JSON.stringify(settings.menuOrder || []) !== order) renderShortcuts();
    refreshSettingsLibraryLink();
    renderWidgetReplyAttention();
    applyTheme(settings.theme);
    updateNote();
    takeSize();
  });
  // Desktop working dots depend on what is shown; read receipts also need focus.
  const transcriptView = () => shown && !closing && !panelChanging && chatInFront()
    && !pickerOpen() ? (chatId ?? null) : null;
  const chatView = () => {
    const transcript = transcriptView();
    return transcript != null && findPane.hidden && !pageMotion && document.hasFocus() && followingLatest && !jumpFrame && nearBottom() ? transcript : null;
  };
  // Which widget's own page is on screen (not its Settings or a chat about it): its message
  // over Luna's head waits meanwhile.
  let reportedWidget = "null";
  function reportWidgetOpen() {
    const on = shown && !closing && !els.widget.hidden && widgetPrefs.hidden && els.draft.hidden && widget?.fileKey;
    const key = on ? widget.fileKey : null, now = JSON.stringify(key);
    if (now === reportedWidget) return;
    reportedWidget = now;
    invoke("widget_opened", { kind: key?.kind ?? null, target: key?.target ?? null }).catch(() => {});
  }
  let reportedChat = null, reportedTranscript = null, reportedTucking = false;
  function reportChatView(force = false) {
    reportWidgetOpen();
    const chat = chatView(), transcript = transcriptView(), tucking = shown && closing;
    if (!force && chat === reportedChat && transcript === reportedTranscript && tucking === reportedTucking) return;
    reportedChat = chat;
    reportedTranscript = transcript;
    reportedTucking = tucking;
    tickClocks();
    invoke("mark_read", { chat, transcript, tucking, showing: showingNow }).catch(() => {});
  }
  window.addEventListener("focus", () => reportChatView(chatView() != null));

  // ---------- the bubble: size, shape, where Luna is ----------
  let closing = false;
  // false while the bubble is warmed up but not on screen yet (or tucked away by Back)
  let shown = !window.__LUNA_PREWARM;
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  const sheetOpen = () => pickerOpen() || !els.settings.hidden;
  const widgetBody = $("widget-body"), widgetPrefs = $("widget-prefs"), widgetTools = $("widget-tools");
  const toolsActive = () => !els.draft.hidden && !widgetTools.hidden && !closing;
  const TAIL = 11, GAP = 12, TOP = 20, EDGE = 20;
  for (const part of [els.widget, widgetPrefs, els.draft]) new MutationObserver(reportWidgetOpen).observe(part, { attributes: true, attributeFilter: ["hidden"] });
  // The bubble's size is yours: drag its far edge or its sides (double-click one for its own
  // size again). The chat, Settings and every bubble's page are that size (as much of it as the screen has room for on her side:
  // `room`); a site's player keeps a size of its own (see `useSize`), and a question to
  // approve is as big as what it shows. The
  // window around it is a see-through stage for any size.
  const SIZE = { w: 340, h: 488 }, MIN = { w: 300, h: 260 };
  let size = { ...SIZE }, anchor = { side: "above", tail: 0, room: Infinity }, sizing = false, stretch = { w: 0, h: 0 };
  const limitW = () => window.innerWidth - 2 * EDGE;
  const limitH = () => Math.min(window.innerHeight - GAP - TOP, (anchor.room || Infinity) - GAP - 8);
  const maxH = () => {
    const height = widgetChat?.from && widgetFitsContent() ? widgetChat.from.settingsBaseHeight : size.h;
    return Math.max(120, Math.min(height, limitH()) + stretch.h);
  };
  const wantW = () => Math.min(size.w, limitW()) + stretch.w;
  const DRAFT_MIN_H = 164;
  // "bubble": Chat; "draft": a new widget's chat; "settings", "widget": a page key; "compact": New Widget
  let sizeOf = "bubble", viewport = null, autoFit = false;
  const compact = () => sizeOf === "compact";
  function savedSize() {
    if (sizeOf === "bubble") return [settings.chatWidth, settings.chatHeight];
    if (sizeOf === "draft") return [settings.widgetDraftWidth, settings.widgetDraftHeight];
    return viewport ? settings.pageSizes?.[viewport] || [] : [];
  }
  function takeSize() {
    if (sizing) return;
    const [width, height] = savedSize();
    const w = width || SIZE.w, h = height || SIZE.h;
    if (w === size.w && h === size.h) return;
    size = { w, h };
    retarget();
  }
  function useSize(which, key = null, fit = false) {
    if (which === sizeOf && key === viewport && fit === autoFit) return;
    sizeOf = which;
    viewport = key;
    autoFit = fit;
    bubbleEl.classList.toggle("compact-size", compact());
    els.widget.classList.toggle("fills", !fit || !!savedSize()[1]);
    takeSize();
  }
  const widgetPageKey = w => JSON.stringify(["widget", w.info.widget.id || w.info.widget.kind, w.info.target || w.info.widget.url]);
  // (a widget that says its page fits its content: kind.json `fitContent`)
  const useWidgetSize = w => useSize("widget", widgetPageKey(w), w.info.fitContent === true);
  const widgetFitsContent = () => autoFit && !els.widget.classList.contains("fills");
  const widgetSettingsHeight = w => widgetFitsContent() ? Math.min(maxH(), w.settingsBaseHeight) : maxH();

  // The bubble's height follows its content with a spring (interruptible: a new target
  // mid-flight just bends the motion). The content keeps its natural height and is
  // revealed from Luna's side, so it reads as the bubble growing out of her.
  let H = 0, V = 0, target = 0, raf = 0, lastT = 0;
  let W = 0, VW = 0;
  function want() {
    // a question to approve, and a site's player until you size it, are as tall as what
    // they show; the chat, Settings, the picker and every bubble's page take your size
    if (!els.draft.hidden) {
      // Naming always fits its compact content.
      const css = els.draft.dataset.stage === "name" ? `${Math.min(maxH(), DRAFT_MIN_H)}px` : "0px";
      if (els.draft.style.minHeight !== css) els.draft.style.minHeight = css;
    }
    if (!els.widget.hidden && !widgetPrefs.hidden && widgetFitsContent()) {
      const h = widgetSettingsHeight(widget);
      const css = `${h}px`;
      if (els.widget.style.getPropertyValue("--widget-view-height") !== css) els.widget.style.setProperty("--widget-view-height", css);
      return h;
    }
    const fit = [els.draft, els.widget, els.approve].find((x) => !x.hidden && !x.classList.contains("fills"));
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
    if (closing) return; // keep the glass at the size it had when dismissal started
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
  const GLASS_RATE = (2 * Math.PI) / 0.32;
  function step(t) {
    const dt = Math.min(0.05, Math.max(0, (t - lastT) / 1000));
    lastT = t;
    // Evaluate the critically damped spring directly. Integrating acceleration once
    // per frame made the glass take a different path from its header as frames varied.
    const w = GLASS_RATE, tw = wantW(), decay = Math.exp(-w * dt);
    const dh = H - target, dw = W - tw;
    const vh = V + w * dh, vw = VW + w * dw;
    H = target + (dh + vh * dt) * decay;
    W = tw + (dw + vw * dt) * decay;
    V = (V - w * vh * dt) * decay;
    VW = (VW - w * vw * dt) * decay;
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
    if (pageMotion) cutPage(off);
    scheduleRegion();
  }
  // A page crossfade pictures the unmoving page layer (`.clip-inner`), so neither page
  // slides while the glass springs to a new size. The pictures are cut to the glass's
  // live edge here, as `.clip` cuts the pages themselves.
  function cutPage(off) {
    const root = document.documentElement.style, below = stageEl.dataset.side === "below";
    root.setProperty("--page-cut-top", `${below ? 0 : Math.max(0, off).toFixed(2)}px`);
    root.setProperty("--page-cut-bottom", `${below ? Math.max(0, -off).toFixed(2) : 0}px`);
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
  sized.observe(els.draft);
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
  let crossing = null, crossingID = 0, crossingTimer;
  // A summon: the bubble fades where it is as she leaps, is laid out on her new side out
  // of sight, and fades back in once she's landed (see bubble.rs, start_follower).
  let summoning = false, summonTimer;
  function setAnchor(a, immediate = !shown) {
    if (!a) return;
    if (summoning) immediate = true;
    // out of sight (opening, or tucked away): straight there, and any crossing on its way
    // is called off, so it never pops out on her old side and then jumps
    if (immediate) {
      crossingID++;
      clearTimeout(crossingTimer);
      crossing = null;
      if (!summoning) bubbleEl.classList.remove("away", "back", "summoned");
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
      const id = ++crossingID;
      clearTimeout(crossingTimer);
      bubbleEl.classList.remove("back");
      // Commit the starting opacity before changing it. A wall timer can fire before a
      // busy renderer has even started the transition.
      void getComputedStyle(bubbleEl).opacity;
      bubbleEl.classList.add("away");
      const fade = bubbleEl.getAnimations().find((m) => m.transitionProperty === "opacity");
      const swap = () => {
        if (id !== crossingID || !crossing) return;
        place(crossing);
        crossing = null;
        crossingTimer = setTimeout(() => {
          if (id === crossingID) bubbleEl.classList.replace("away", "back");
        }, 70);
      };
      if (fade) {
        // Cancellation (e.g. a new showing) is checked against the current crossing.
        fade.finished.then(swap, swap);
      } else swap();
    } else place(a);
  }
  setAnchor(window.__LUNA_ANCHOR || { side: "above", tail: window.innerWidth / 2 });
  listen("bubble-anchor", (e) => setAnchor(e.payload));
  listen("bubble-summon", (e) => {
    const p = e.payload || {};
    clearTimeout(summonTimer);
    if (p.phase === "leave") {
      if (!shown || closing || reduced.matches) return;
      summoning = true;
      crossingID++;
      clearTimeout(crossingTimer);
      crossing = null;
      bubbleEl.classList.remove("back", "summoned");
      void getComputedStyle(bubbleEl).opacity;
      bubbleEl.classList.add("away");
      return;
    }
    if (!summoning) return setAnchor(p.anchor);
    if (p.anchor) setAnchor(p.anchor, true);
    // two frames for the new side to be drawn and the window to be there, then in
    requestAnimationFrame(() => requestAnimationFrame(() => {
      summonTimer = setTimeout(() => {
        summoning = false;
        if (bubbleEl.classList.contains("away")) {
          bubbleEl.classList.remove("away");
          bubbleEl.classList.add("back", "summoned");
        }
      }, 40);
    }));
  });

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
      const stick = followingLatest && !jumpFrame;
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
        const fw = Math.max(MIN.w, Math.min(limitW(), w));
        const fh = Math.max(MIN.h, Math.min(limitH(), h));
        // what you're reading stays where it is as the words re-wrap (or, at the end, the end)
        const list = els.messages, top = list.scrollTop;
        const anchor = !stick && [...list.children].find((m) => m.offsetTop + m.offsetHeight > top);
        const offset = anchor ? anchor.offsetTop - top : 0;
        size = { w: Math.round(fw), h: Math.round(fh) };
        stretch = { w: rubber(w - fw), h: rubber(h - fh) };
        retarget();
        if (stick) pinLatest();
        else if (anchor && !jumpFrame) list.scrollTo({ top: anchor.offsetTop - offset, behavior: "instant" });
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
    if (autoFit) els.widget.classList.remove("fills");
    retarget();
    keepSize();
  }
  // (kept as 0 when it's its own size: the player's own height is the player's)
  function keepSize() {
    if (compact()) return;
    const fitted = widgetFitsContent();
    const w = size.w === SIZE.w ? 0 : size.w;
    const h = fitted || (!autoFit && size.h === SIZE.h) ? 0 : size.h;
    const [oldW, oldH] = savedSize();
    if (w === (oldW || 0) && h === (oldH || 0)) return;
    if (viewport) {
      const pageSizes = { ...settings.pageSizes };
      if (w || h) pageSizes[viewport] = [w, h];
      else delete pageSizes[viewport];
      // Keep consecutive page changes from reading an older map while a save is in flight.
      settings = { ...settings, pageSizes };
      void saveSettings({ pageSizes }, false);
    } else if (sizeOf === "draft") {
      settings = { ...settings, widgetDraftWidth: w, widgetDraftHeight: h };
      void saveSettings({ widgetDraftWidth: w, widgetDraftHeight: h }, false);
    } else void saveSettings({ chatWidth: w, chatHeight: h });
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
  // into her and dissolves (`.closing`, `.settle` in chat.css). Only show the menu
  // after the panel is hidden, so the menu can start on its final side.
  const SINK_MS = 420;
  // (shown again before it's all the way in: that showing wins, and this one is dropped)
  let sinking = 0;
  function sinkIntoLuna(cls, gone) {
    if (raf) cancelAnimationFrame(raf);
    raf = 0;
    V = VW = 0;
    const mine = ++sinking;
    if (reduced.matches || !bubbleEl.classList.contains("live")) return parkBubble(() => mine === sinking, gone);
    beginBubbleSink(cls);
    let done = false;
    // (once it's all the way in, the page is parked: see parkBubble)
    const finish = () => {
      if (done) return;
      done = true;
      if (mine !== sinking) return;
      parkBubble(() => mine === sinking, gone);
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
    cancelJump();
    closeFind(false);
    closeList();
    hideCommands(true); // the whole bubble already has its own exit
    const showing = showingNow;
    sinkIntoLuna("closing", () => {
      shown = false;
      tuck("tuck_away", showing).catch(() => win.close());
    });
  }
  // The browser's own right-click menu (Paste in the message box, say) is a window of its
  // own, outside the bubble: while it's open, losing the focus to it isn't leaving, and the
  // one click that chooses from it (or dismisses it) isn't a click outside.
  let nativeMenuOpen = false, pickingFiles = false;
  document.addEventListener("contextmenu", (e) => {
    if (!e.defaultPrevented) nativeMenuOpen = true;
  });
  const menuDone = () => (nativeMenuOpen = false);
  for (const ev of ["focus", "input", "keydown", "pointerdown"]) window.addEventListener(ev, menuDone, true);
  listen("bubble-close", (e) => {
    if (e.payload?.showing != null && e.payload.showing !== showingNow) return;
    if (e.payload?.outside && pickingFiles) return;
    if (e.payload?.outside && nativeMenuOpen) return menuDone();
    closeBubble();
  });

  // The separate approval can take focus without tucking the transcript. The
  // native outside-click watcher handles clicks outside both Luna windows.
  let approvalActive = false, widgetPopupActive = false, popupRevision = 0;
  listen("approval-active", (e) => { approvalActive = !!e.payload; });
  listen("widget-popup-active", (e) => { widgetPopupActive = !!e.payload; popupRevision++; });
  window.addEventListener("blur", () => {
    reportChatView();
    // A focus change while the window is tucked away, or during an earlier
    // showing, must not close a panel opened after that change.
    if (!shown || closing || widgetPopupActive || pickingFiles) return;
    const revision = popupRevision, request = panelRequest;
    setTimeout(() => {
      if (request === panelRequest && revision === popupRevision && !document.hasFocus() && !nativeMenuOpen && !approvalActive && !widgetPopupActive) closeBubble();
    }, 120);
  });
  // a click on the clear space around the bubble (it can land there before the window
  // starts letting clicks through) is a click outside it too
  document.addEventListener("pointerdown", (e) => {
    if (widgetPopupActive || bubbleEl.contains(e.target) || (openList && openList.list.contains(e.target))) return;
    if (pressesThroughMotion.has(e)) return; // (a press on a page mid-crossfade: see below)
    // Use the final glass bounds, not the small, transformed glass during the entrance.
    // During a page crossfade the pointer lands on its overlay (the document itself), not
    // on what's under it: go by where it is, including the grips just outside the glass.
    if (bubbleEl.classList.contains("pop")) {
      const grip = 0;
      const left = bubbleEl.offsetLeft + glassEl.offsetLeft - grip, top = bubbleEl.offsetTop + glassEl.offsetTop - grip;
      const right = left + glassEl.offsetWidth + 2 * grip, bottom = top + glassEl.offsetHeight + 2 * grip;
      if (e.clientX >= left && e.clientX < right && e.clientY >= top && e.clientY < bottom) return;
    }
    closeBubble();
  });

  function clearComposerForNewChat() {
    drafts.delete(chatId);
    replaceComposer("", []);
    hideCommands();
    saveWidgetComposer();
  }
  $("btn-new").addEventListener("click", async () => {
    if (!sel.conversation && !items.size) {
      clearComposerForNewChat();
      return els.input.focus();
    }
    clearComposerForNewChat();
    sel.conversation = "";
    renderConversations();
    await applySelection();
    els.input.focus({ preventScroll: true });
  });

  // ---------- moving between pages inside the bubble ----------
  // Every page change on the same glass (Settings, Chats, a conversation, a widget's
  // page, New Widget's pages) is one crossfade from the old pixels to the finished new
  // page: a View Transition of `.clip`. The change is applied in one step, after
  // anything it needs has loaded, so no frame shows a half-built list, a page that
  // swaps its words mid-fade, a "Loading" placeholder, or empty glass. An async change
  // holds the old page on screen until the new one is complete. Reduced Motion swaps
  // at once. Nested calls (a change that opens another page) join the outer one.
  let pageDepth = 0;
  async function applyPage(change) {
    closeFind(false);
    pageDepth++;
    // Sheets' own CSS transitions would otherwise play underneath the crossfade.
    bubbleEl.classList.add("panel-swap");
    try {
      return await change();
    } finally {
      if (--pageDepth === 0) {
        void bubbleEl.offsetWidth;
        bubbleEl.classList.remove("panel-swap");
      }
    }
  }
  // The page on top, and its header (Back, the title). The header is its own layer in
  // the crossfade: when the glass changes height, it rides the glass's edge to its new
  // place instead of fading out in one spot and in at another, so Back never blinks.
  // Its path is the glass's own: the spring in `step` (critically damped, 2π/0.32 s),
  // sampled as a CSS linear() curve.
  const GLASS_EASE = (() => {
    const w = GLASS_RATE, D = 0.42, n = 28, points = [];
    for (let i = 0; i <= n; i++) {
      const t = (D * i) / n, p = i === n ? 1 : 1 - (1 + w * t) * Math.exp(-w * t);
      points.push(`${p.toFixed(4)} ${((100 * i) / n).toFixed(2)}%`);
    }
    return `linear(${points.join(", ")})`;
  })();
  function pageOnTop() {
    const shown = (el) => !el.hidden && el.getClientRects().length && getComputedStyle(el).visibility !== "hidden"
      && Number(getComputedStyle(el).opacity) > 0.5;
    const sheets = [...innerEl.children].filter((el) => el.classList.contains("sheet") && shown(el));
    return sheets.at(-1) || (shown(contentEl) ? contentEl : null);
  }
  let namedHead = null;
  function headPlace() {
    const r = namedHead?.getBoundingClientRect();
    return r ? `${Math.round(r.left)},${Math.round(r.top)},${Math.round(r.width)}` : "";
  }
  function nameHead() {
    const head = pageOnTop()?.querySelector(":scope > .sheet-head") || null;
    if (head === namedHead) return;
    if (namedHead) namedHead.style.viewTransitionName = "";
    namedHead = head;
    if (head) head.style.viewTransitionName = "luna-head";
  }
  async function pageTransition(change) {
    // While the window is being prepared, the page is just set. Once the panel
    // is live, navigating inside it ends any remaining entrance: the destination
    // must not start a new contents-in fade beneath the page crossfade.
    if (pageDepth || panelChanging || !shown || closing || document.visibilityState !== "visible") return applyPage(change);
    bubbleEl.classList.remove("pop", "approval-handoff");
    if (reduced.matches || typeof document.startViewTransition !== "function") return applyPage(change);
    pageMotion?.skipTransition();
    bubbleEl.classList.add("page-motion");
    document.documentElement.dataset.pageSide = stageEl.dataset.side === "below" ? "below" : "above";
    const root = document.documentElement;
    root.style.setProperty("--glass-ease", GLASS_EASE);
    nameHead();
    const headWas = headPlace();
    let result;
    const motion = document.startViewTransition(async () => {
      result = await applyPage(change);
      nameHead(); // (the new page's header is the same layer)
      // It travels with the glass only when the glass changes height; otherwise the change
      // is as short as the crossfade, and the page is ready for the next click sooner.
      root.style.setProperty("--head-time", headPlace() === headWas ? "0.16s" : "0.42s");
    });
    pageMotion = motion;
    applyH(); // (the cut, for the first frame)
    motion.ready.catch(() => {}); // (skipped by a newer change: that one is shown instead)
    motion.finished.catch(() => {}).finally(() => {
      if (pageMotion !== motion) return;
      pageMotion = null;
      bubbleEl.classList.remove("page-motion");
      const root = document.documentElement;
      if (namedHead) namedHead.style.viewTransitionName = "";
      namedHead = null;
      delete root.dataset.pageSide;
      root.style.removeProperty("--head-time");
      root.style.removeProperty("--page-cut-top");
      root.style.removeProperty("--page-cut-bottom");
      reportChatView(); // a transcript counts as read once it is fully there
    });
    await motion.updateCallbackDone;
    return result;
  }

  // During a crossfade the browser sends the pointer to its overlay (the document
  // itself), whatever pointer-events says. A press then finishes the crossfade at once,
  // and its click goes to what is actually under the pointer, so no click is lost.
  let pressedThroughMotion = null;
  const pressesThroughMotion = new WeakSet();
  document.addEventListener("pointerdown", (e) => {
    pressedThroughMotion = null;
    if (!pageMotion || e.target !== document.documentElement) return;
    // (a press outside the glass is a click outside: it closes the bubble as usual)
    const g = glassEl.getBoundingClientRect(), grip = 8;
    if (e.clientX < g.left - grip || e.clientX > g.right + grip || e.clientY < g.top - grip || e.clientY > g.bottom + grip) {
      pageMotion.skipTransition();
      return;
    }
    pressedThroughMotion = e;
    pressesThroughMotion.add(e);
    pageMotion.skipTransition();
  }, true);
  document.addEventListener("click", (e) => {
    const press = pressedThroughMotion;
    pressedThroughMotion = null;
    if (!press || e.target !== document.documentElement) return;
    e.stopPropagation();
    requestAnimationFrame(() => {
      const under = document.elementFromPoint(e.clientX, e.clientY);
      if (!under || under === document.documentElement || !bubbleEl.contains(under)) return;
      under.closest("button, a, input, textarea, select, [tabindex]")?.focus({ preventScroll: true });
      under.click();
    });
  }, true);

  // A selection prepares the transcript while the picker is still in front. Both a
  // selection and Back reveal it through the same header-preserving page transition.
  async function revealTranscript(current) {
    if (!current()) return;
    // The destination is ready. Focus now so the first key need not wait for an
    // asynchronous View Transition capture.
    if (chatInFront()) els.input.focus({ preventScroll: true });
    if (!pickerOpen()) return;
    widgetChatsRequest++; // pending history must not rebuild a departing list
    await pageTransition(() => {
      if (!current() || !pickerOpen()) return;
      setPicker(false, { still: true });
    });
    if (!current()) return;
    retarget();
    reportChatView();
  }

  function backFromPicker() {
    if (widgetChat?.pickerFromSettings) return void leaveWidgetChat();
    const chat = widgetChat, request = ++panelRequest;
    return revealTranscript(() => request === panelRequest && widgetChat === chat && !closing);
  }
  $("btn-picker-close").addEventListener("click", backFromPicker);

  // ---------- settings ----------
  // your own bubbles in Luna's menu (as many as she holds: `maxShortcuts`, from Luna)
  const maxShortcuts = () => settings.maxShortcuts;
  let shortcuts = [], archivedShortcuts = [];
  // what the shared new-chat setup is for: a website or app to customize, a widget to
  // edit, or (all empty) a new kind; `back`: where its Back goes
  let pickedWidget = null, pickingWidget = false, changingShortcuts = false;
  let actionFlyout = null; // the open action menu of a bubble
  // Icon and package refreshes arrive asynchronously. They wait while a menu is open,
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
    const label = focused && widgetTools.contains(focused) ? focused.getAttribute("aria-label") : null;
    renderShortcuts(!card);
    if (!label) return;
    const match = [...widgetTools.querySelectorAll("button[aria-label]")]
      .find((x) => x.getAttribute("aria-label") === label);
    match?.focus({ preventScroll: true });
  }
  // ---------- her bubbles ----------
  // The Library shows only optional bubbles. Archive keeps their data and does
  // not change the relative order of anything else in the native launcher.
  let looks = { yours: [] };
  let kindsHere = { kinds: [], keepIn: "", folder: "" };
  let keepIn = ""; // where a new kind of bubble keeps its file ("": Luna's usual folder)
  let showing = null; // in the card: a bubble's key or a specific utility, "add:<what>"
  let resumeTools = null;
  let libraryFromSettings = false;
  const intakeInputs = new Map();
  function rememberCreationPage(chatKey = null) {
    if (!libraryFromSettings && !els.draft.hidden && !widgetTools.hidden) resumeTools = { showing, library: !!widgetTools.dataset.library, chatKey };
  }
  function finishWidgetCreation() {
    newWidget.finishNew();
    intakeInputs.clear();
    resumeTools = null;
    pickedWidget = null;
    setDraftChats(false, null, false);
    if (!widgetTools.hidden) setLibrary(false);
  }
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
    if (caps.bubble) words.push("Messages over Luna’s head");
    if (caps.reminders) words.push("Reminders from its list");
    if (caps.preload) words.push("Loads ahead to open fast");
    if (caps.animations) words.push("Animations on Luna");
    if (caps.site) words.push(`Works with ${caps.site}, signed in as you`);
    else if (caps.connect?.way === "account" && caps.connect.reads === "mail") words.push("Shows who emailed you, about what and when, from accounts you choose");
    else if (caps.connect) words.push("Needs a connection this version of Luna can’t make yet");
    return words;
  }
  // The website a widget works with, allowed (its origin) or not yet.
  const siteAllowed = (k) => !!k?.caps?.site && (settings.widgetSites || {})[k.id] === `https://${k.caps.site}`;
  async function allowSite(id, site) {
    settings = await invoke("grant_widget_site", { id, site });
  }
  const needsWords = (caps) => caps?.needsNewer ? `Needs Luna ${caps.needsNewer} or newer` : "";
  // sites an installed widget asks for that you haven't allowed (yet)
  // (a widget asking to work in the background, newly, asks for its sites again with it)
  const notAllowed = (k) => {
    const sites = k?.caps?.network || [];
    if (k?.caps?.background && sites.length && !(settings.widgetBackground || []).includes(k.id)) return sites;
    return sites.filter((h) => !((settings.widgetGrants || {})[k.id] || []).includes(h));
  };
  // one that only asks to keep working (it contacts no sites)
  const notRunning = (k) => !!k?.caps?.background && !k.caps.network?.length && !(settings.widgetBackground || []).includes(k.id);
  // Open a widget from another page of Luna's. `signIn`: and go on to its website's sign-in.
  let signInNext = null;
  function showWidget(sc, signIn = false) {
    signInNext = signIn ? { kind: sc.kind, target: sc.target } : null;
    invoke("show_widget", { kind: sc.kind, target: sc.target }).catch((e) => { signInNext = null; showNote(String(e), 5000); });
  }
  // Whether you're signed in, from what the website's page last said, in the same words everywhere.
  const signInWords = (signedIn) => signedIn === true ? "Signed in" : signedIn === false ? "Signed out" : "Connected";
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
    ].concat(shortcuts.map((sc, i) => ({ key: sc.target, name: nameOf(sc), sc, icon: sc.kind ? "kind" : (looks.yours[i] || {}).icon || "open", glyph: (looks.yours[i] || {}).glyph, about: whatItIs(sc, looks.yours[i]), music: looks.yours[i]?.music })));
    const order = [...new Set(settings.menuOrder || [])].filter((k) => all.some((b) => b.key === k));
    return order.map((k) => all.find((b) => b.key === k)).concat(all.filter((b) => !order.includes(b.key)));
  }
  const full = () => shortcuts.length >= maxShortcuts();
  const archivedBubbles = () => archivedShortcuts.map((sc, index) => {
    const look = looks.removed?.[index] || {};
    return { key: sc.target, name: nameOf(sc), sc, removed: true, about: whatItIs(sc, look),
      icon: sc.kind ? "kind" : look.icon || "open", glyph: look.glyph, music: look.music };
  });

  // `keepCard`: a background refresh redraws the grid and leaves the card (and any
  // input in it) alone.
  function renderShortcuts(keepCard = false) {
    refreshPending = null;
    closeBubbleMenu(false, false);
    if (!keepCard) closeList();
    const row = $("menu-row");
    const tile = (b) => {
      const li = el("li", b.removed ? "library-entry removed" : "library-entry");
      li.dataset.key = b.key;
      const label = el("span", "library-label");
      label.append(el("strong", "", b.name), el("small", "", b.removed ? "Archived" : b.sc.kind || b.sc.launchLabel != null || b.music ? "Widget" : "Shortcut"));
      const glyph = el("span", "library-icon");
      glyph.setAttribute("aria-hidden", "true");
      glyph.innerHTML = face(b.glyph, b.icon);
      li.append(glyph, label);
      if (b.removed) {
        const restore = button("Restore", "btn tiny", () => changeShortcut(b, "restore"));
        restore.setAttribute("aria-label", `Restore ${b.name}`);
        restore.disabled = full();
        li.append(restore);
      }
      const actions = button("⋯", "btn tiny", () => {});
      actions.setAttribute("aria-label", `Actions for ${b.name}`);
      li.append(actions);
      const details = { label: "Details", run: () => show(b.key) };
      bindBubbleMenu(li, actions, [details,
        ...(b.removed ? [] : [{ label: "Archive", run: () => changeShortcut(b, "remove") }]),
        deleteBubbleAction(b, li),
      ]);
      return li;
    };
    const installed = bubbles().filter(b => b.sc).map(tile);
    const archived = archivedBubbles().map(tile);
    row.replaceChildren(...installed, ...archived);
    renderLibraryDownloads();
    for (const id of ["create-widget", "add-website", "add-app", "install-widget-file"]) $(id).disabled = full();
    $("shortcut-cap").textContent = full() ? "Luna’s menu is full. Archive a bubble to make room." :
      installed.length || archived.length ? "" : "No Installed Widgets";
    if (!keepCard) renderCard();
  }
  function show(what) {
    closeList();
    closeBubbleMenu();
    const previous = showing;
    showing = what;
    const page = what === "add:web" ? "Add Website" : what === "add:app" ? "Add App" :
      what?.startsWith("add:kind:") ? "Install Widget" : what ? "Bubble Details" : "";
    if (page) {
      widgetTools.dataset.page = page;
      $("draft-title").textContent = page;
    } else if (widgetTools.dataset.page) {
      delete widgetTools.dataset.page;
      $("draft-title").textContent = widgetTools.dataset.library ? "Widget Library" : "New Widget";
    }
    const row = $("menu-row");
    renderCard(true);
    if (!what && previous) {
      const origin = previous === "add:web" ? $("add-website") : previous === "add:app" ? $("add-app") :
        previous.startsWith("add:kind:") ? $("install-widget-file") :
        [...row.children].find((tile) => tile.dataset.key === previous)?.querySelector("button");
      origin?.focus({ preventScroll: true });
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
    const b = showing && !showing.startsWith("add") && [...bubbles(), ...archivedBubbles()].find((x) => x.key === showing);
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
    // place and never cuts short a transition under way.
    if (!animate && showing && outgoing && !card.inert && card.dataset.view === showing) {
      if (sameCard && outgoing.dataset.permissions === permissions) {
        outgoing.querySelector(".card-head strong").textContent = b.name;
        outgoing.querySelector(".card-head small").textContent = b.about;
        if (!b.removed) syncBubbleUpdate(outgoing, b.sc?.kind, true);
        return;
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
    const contents = b ? bubbleCard(b) : addStep(showing.slice(4));
    const incoming = el("div", "card-content");
    incoming.append(...contents);
    if (b) {
      incoming.dataset.permissions = permissions;
      if (!b.removed) syncBubbleUpdate(incoming, kind);
    }
    card.replaceChildren(incoming);
    if (focusAfterUpdate) incoming.querySelector('.card-update, .card-remove')?.focus({ preventScroll: true });
    card.dataset.view = showing;
    watchDownloads();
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

  function hideCard(card) {
    for (const animation of cardMotion) animation.cancel();
    cardMotion = [];
    heightGlide?.cancel();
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
    if (b.removed) {
      const restore = button("Restore", "btn tiny", () => { void changeShortcut(b, "restore"); });
      restore.disabled = full();
      acts.append(restore);
      return [head, el("p", "group-note", "Archived · Settings and Data Kept"), acts];
    }
    if (b.sc) {
      acts.append(button("Archive", "btn tiny card-remove", () => changeShortcut(b, "remove")));
    }
    return [head, ...widgetPermissionRows(b.sc, acts, () => renderCard(true)), acts];
  }
  // Shared permissions and diagnostics, not the name, layout or bulk actions of a card.
  function widgetPermissionRows(sc, acts, refresh, structured = false) {
    const k = kindOf(sc?.kind);
    if (!k?.caps) return [];
    const words = capsWords(k.caps);
    const parts = [];
    if (words.length && structured) {
      const list = el("ul", "widget-capabilities");
      list.append(...words.map(text => el("li", "", text)));
      parts.push(list);
    } else if (words.length) parts.push(el("p", "kind-caps", words.join(" · ")));
    const pending = notAllowed(k);
    if (pending.length || notRunning(k)) {
      // (Allow and Clear are real buttons at the end of their line, in the same place)
      const ask = el("p", "kind-allow");
      ask.append(el("span", "", !pending.length ? "Wants to keep working while Luna runs"
        : `Wants to contact ${pending.join(", ")}${k.caps.background ? " and keep working while Luna runs" : ""}`));
      ask.append(button("Allow", "btn tiny primary", async () => {
        try { await allowSites(k.id, k.caps.network || [], k.caps.background === true); refresh(); } catch (e) { showNote(`Couldn't allow it: ${e}`); }
      }));
      parts.push(ask);
    }
    if (k.caps.network?.some((h) => (settings.widgetGrants?.[k.id] || []).includes(h))) {
      acts.append(button("Revoke internet access", "btn tiny", async () => {
        try { await allowSites(k.id, []); refresh(); } catch (e) { showNote(`Couldn't revoke it: ${e}`); }
      }));
    }
    if (k.caps.background && !k.caps.network?.length && !notRunning(k)) {
      acts.append(button("Stop background work", "btn tiny", async () => {
        try { await allowSites(k.id, []); refresh(); } catch (e) { showNote(`Couldn't stop it: ${e}`); }
      }));
    }
    // The website it works with (in Widget Settings it has a section of its own).
    if (k.caps.site && !structured) {
      const on = siteAllowed(k), line = el("p", "kind-allow");
      line.append(el("span", "", `${on ? "Connected to" : "Not connected to"} ${k.caps.site}`));
      if (on) line.append(button("Disconnect", "btn tiny", async () => {
        try { await allowSite(k.id, null); refresh(); } catch (e) { showNote(`Couldn't disconnect it: ${e}`); }
      }));
      // (its own page asks, saying what that means; an archived one has to be restored first)
      else if (shortcuts.includes(sc)) line.append(button("Connect…", "btn tiny primary", () => showWidget(sc)));
      parts.push(line);
    }
    const problem = el("p", "kind-error");
    problem.hidden = true;
    Object.assign(problem.dataset, { kind: k.id, target: sc.target });
    parts.push(problem);
    showLastError(problem);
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
    for (const p of document.querySelectorAll("#bubble-card .card-content:not([inert]) .kind-error, #widget-prefs:not([hidden]) .kind-error")) showLastError(p);
  });
  // Insert only the Update control: keep Remove and the rest of the card in place.
  function syncBubbleUpdate(content, id, animate = false) {
    const card = content.closest(".bubble-card");
    const acts = content.querySelector(".card-acts");
    const current = acts.querySelector(".card-update");
    const download = updateFor(id);
    if (!!current === !!download && current?.dataset.fingerprint === download?.fingerprint) return;
    const from = card?.getBoundingClientRect().height;
    content.querySelector(".card-update-news")?.remove();
    if (download) {
      const focused = document.activeElement === current;
      current?.remove();
      if (focused) queueMicrotask(() => acts.querySelector(".card-update")?.focus({ preventScroll: true }));
      const asks = updateAsks(kindOf(id), download);
      const update = button(asks.net || asks.site ? "Allow and update" : "Update", "btn tiny card-update", (e) => {
        const latest = updateFor(id);
        // (never allow for one download what was shown for another)
        if (latest?.fingerprint === download.fingerprint) runUpdate(latest, asks, e.currentTarget);
        else syncBubbleUpdate(content, id);
      });
      update.dataset.fingerprint = download.fingerprint;
      if (asks.words.length) {
        const news = el("p", "kind-caps card-update-news", `New in this update: ${asks.words.join(" · ")}`);
        acts.before(news);
      } else if (usesAccounts(kindOf(id))) acts.before(el("p", "kind-caps card-update-news", "This update keeps the account access you chose"));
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
    const fromActive = action === "remove" || (action === "delete" && !b.removed);
    const from = fromActive ? shortcuts : archivedShortcuts;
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
        x.classList.contains("removed") === !fromActive);
      // Deleting: Luna's pixel dust, as everywhere; the tile fades where it is before the
      // others close the gap. (Removing is not deleting: no dust.)
      if (action === "delete") await retireRow(tile);
      const before = { shortcuts, archivedShortcuts, looks };
      const active = fromActive ? shortcuts.filter((s) => s !== current)
        : action === "restore" && !shortcuts.some(same) ? [...shortcuts, current] : shortcuts;
      const remaining = action === "delete"
        ? archivedShortcuts.filter(s => s !== current)
        : archivedShortcuts.filter(s => !same(s));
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
      return true;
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
    const target = [...row.children].find((x) => x.dataset.key === focusKey) || row.lastElementChild;
    target?.querySelector("button:not(:disabled)")?.focus({ preventScroll: true });
  }

  // How tiles glide to a new place in the bubble grid: gentler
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

  function setLibrary(open, focus = true) {
    show(null);
    if (open) widgetTools.dataset.library = "true";
    else delete widgetTools.dataset.library;
    $("widget-library-page").hidden = !open;
    // (what + already read of Downloads: reading it again finds nothing new, so draws nothing)
    if (open) renderLibraryDownloads();
    watchDownloads();
    $("draft-title").textContent = open ? "Widget Library" : "New Widget";
    if (focus) (open ? $("menu-row").querySelector("button:not(:disabled)") || $("draft-back") : $("widget-library")).focus({ preventScroll: true });
    retarget();
  }
  $("widget-library").addEventListener("click", () => void pageTransition(() => setLibrary(true)));
  $("create-widget").addEventListener("click", () => newWidget.startNaming());
  $("add-website").addEventListener("click", () => show("add:web"));
  $("add-app").addEventListener("click", () => show("add:app"));
  $("install-widget-file").addEventListener("click", async () => {
    if (pickingWidget || changingShortcuts) return;
    const request = panelRequest;
    pickingWidget = true;
    try {
      const file = await invoke("pick_widget_download");
      if (!file || request !== panelRequest || !toolsActive()) return;
      await reviewDownload(file, request);
    } catch (e) {
      if (request === panelRequest) showNote(String(e));
    } finally {
      pickingWidget = false;
    }
  });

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
  // Validate downloaded packages on open, then refresh while the Library or an
  // installed-widget card is on screen. Detection is never consent to install.
  let downloadsHere = [], downloadWatch = 0, scanningDownloads = false;
  const downloadsVisible = () => toolsActive() && (widgetTools.dataset.library || selectedWidget());
  function watchDownloads() {
    if (!downloadsVisible()) {
      clearInterval(downloadWatch);
      downloadWatch = 0;
    } else if (!downloadWatch) {
      downloadWatch = setInterval(loadDownloads, 900);
      void loadDownloads();
    }
  }
  async function loadDownloads(early = false) {
    if (!early && !downloadsVisible()) return watchDownloads();
    if (scanningDownloads) return;
    scanningDownloads = true;
    try {
      const next = await invoke("list_downloads").catch(() => null);
      if (!Array.isArray(next) || JSON.stringify(next) === JSON.stringify(downloadsHere)) return;
      downloadsHere = next;
      if (toolsActive() && selectedWidget()) renderCard();
      if (toolsActive() && widgetTools.dataset.library) renderLibraryDownloads();
    } finally {
      scanningDownloads = false;
    }
  }
  // Updates for widgets you have: each on its own row above them, with everything its one
  // press does (see `updateAsks`).
  function renderLibraryUpdates(updates) {
    const list = $("library-updates");
    const rows = updates.map((file) => ({ file, asks: updateAsks(kindOf(file.id), file), archived: !shortcuts.includes(bubbleOf(file.id)) }));
    const key = JSON.stringify(rows.map(r => [r.file.file, r.file.fingerprint, r.asks, r.archived]));
    if (list.dataset.key === key) return;
    list.dataset.key = key;
    const focused = list.contains(document.activeElement);
    list.hidden = !rows.length;
    list.replaceChildren(...rows.map(({ file, asks, archived }) => {
      const row = el("li", "library-entry"), label = el("span", "library-label");
      label.append(el("strong", "", `${file.name} update`));
      const words = archived ? ["Restore its bubble to update"]
        : asks.words.length ? asks.words.map((x) => `New: ${x}`)
        : asks.site ? [`Works with ${file.caps.site}, signed in as you`]
        : usesAccounts(kindOf(file.id)) ? ["Keeps the account access you chose"] : ["Ready to install"];
      label.append(...words.map((x) => el("small", "", x)));
      const update = button(asks.net || asks.site ? "Allow and update" : "Update", "btn tiny primary card-update", (e) => runUpdate(file, asks, e.currentTarget));
      update.setAttribute("aria-label", `${update.textContent} ${file.name}`);
      update.disabled = archived;
      row.append(label, update);
      return row;
    }));
    if (focused) (list.querySelector("button:not(:disabled)") || $("menu-row").querySelector("button:not(:disabled)") || $("draft-back")).focus({ preventScroll: true });
    retarget();
  }
  function renderLibraryDownloads() {
    const isUpdate = (d) => !!kindOf(d.id) && !!bubbleOf(d.id);
    const found = downloadsHere.filter(d => !kindOf(d.id) || d.version > kindOf(d.id).version);
    renderLibraryUpdates(found.filter(isUpdate));
    const files = found.filter(d => !isUpdate(d));
    const list = $("library-download-list");
    const key = JSON.stringify(files.map(d => [d.file, d.fingerprint, !!bubbleOf(d.id), !!kindOf(d.id), full()]));
    if (list.dataset.key === key) return;
    list.dataset.key = key;
    $("library-downloads").hidden = !files.length;
    list.replaceChildren(...files.map(file => {
      const row = el("li", "library-entry"), label = el("span", "library-label");
      label.append(el("strong", "", file.name), el("small", "", kindOf(file.id) ? "Update Available" : "Ready to Install"));
      const action = button("Install…", "btn tiny", () =>
        reviewDownload(file, panelRequest).catch(e => showNote(String(e))));
      action.disabled = !bubbleOf(file.id) && full();
      row.append(label, action);
      return row;
    }));
    retarget();
  }
  async function reviewDownload(file, request) {
    const existing = bubbleOf(file.id);
    if (existing && kindOf(file.id)) {
      if (!shortcuts.includes(existing)) return showNote("Restore its archived bubble before updating it.");
      await loadKinds();
      if (request !== panelRequest || !toolsActive()) return;
      downloadsHere = [...downloadsHere.filter(d => d.id !== file.id), file];
      show(existing.target);
      return;
    }
    pickedWidget = file;
    show(`add:kind:${file.id}`);
  }
  function selectedWidget() {
    return kindOf(shortcuts.find((s) => s.target === showing)?.kind);
  }
  function updateFor(id) {
    const installed = kindOf(id);
    return installed && downloadsHere.find((d) => d.id === id && d.version > installed.version);
  }
  // What pressing Update also allows, so an updated widget works straight away: the site it
  // already works with (a new script needs a new yes), and anything new it asks for.
  // Access you turned off stays off: the card still offers Allow for that.
  function updateAsks(installed, download) {
    const was = installed?.caps || {}, next = download.caps || {};
    const hosts = (next.network || []).filter((h) => !was.network?.includes(h));
    const background = !!next.background && !was.background;
    const refused = (!!was.network?.length && notAllowed(installed).length > 0) || notRunning(installed);
    const newSite = !!next.site && next.site !== was.site;
    const net = !refused && (hosts.length > 0 || background);
    const words = [];
    if (net && hosts.length) words.push(`Contacts ${hosts.join(", ")}`);
    if (net && background) words.push("Keeps working while Luna runs");
    if (newSite) words.push(`Works with ${next.site}, signed in as you`);
    return { net, site: newSite || (!!next.site && siteAllowed(installed)), words };
  }
  let updating = false;
  async function runUpdate(download, asks, control) {
    if (updating) return;
    updating = true;
    if (control) control.setAttribute("aria-disabled", "true");
    try {
      let refused = "";
      const installed = await installDownload(download, async () => {
        try {
          if (asks.net) await allowSites(download.id, download.caps.network || [], download.caps.background === true);
          if (asks.site) await allowSite(download.id, download.caps.site);
        } catch (e) { refused = String(e); }
      });
      if (installed) showNote(refused ? `Updated, but couldn't allow it: ${refused}` : `${installed.name} is up to date`);
    } catch (e) {
      showNote(`Couldn't update widget: ${e}`);
    } finally {
      updating = false;
      control?.removeAttribute("aria-disabled");
    }
  }
  // Install or update one validated widget file, then reload its metadata.
  // `allow`: grants what the button said, before anything is drawn again.
  async function installDownload(download, allow) {
    try {
      await invoke("install_download", { file: download.file, fingerprint: download.fingerprint });
    } catch (e) {
      if (e !== "download-changed") throw e;
      await loadDownloads(true);
      if (showing === `add:kind:${download.id}`) show(null);
      showNote("The download changed. Choose it again.");
      return null;
    }
    downloadsHere = downloadsHere.filter((d) => d.id !== download.id);
    await allow?.();
    await loadKinds();
    return kindOf(download.id);
  }

  function libraryReveal(node, frames, duration, done = () => {}) {
    if (reduced.matches || !node.isConnected || !node.offsetHeight) return done();
    const motion = node.animate(frames, { duration, easing: cssVar("--move"), fill: "both" });
    // Agent controls sit inside a fixed-size Chat panel: don't force a geometry
    // update on every animation frame as we do for the content-sized library.
    if (!node.classList.contains("agent-context-actions")) follow(duration, () => {}, node);
    motion.finished.then(() => {
      done();
      motion.cancel();
    }, () => {});
    return motion;
  }
  function closeBubbleMenu(focus = false, animate = true) {
    if (!actionFlyout) return;
    const { menu, trigger } = actionFlyout;
    actionFlyout = null;
    trigger.setAttribute("aria-expanded", "false");
    if (focus && trigger.isConnected) trigger.focus({ preventScroll: true });
    menu.inert = true;
    menu.setAttribute("aria-hidden", "true");
    for (const action of menu.querySelectorAll("button")) action.disabled = true;
    if (animate === "hold") return;
    if (!animate) {
      menu.remove();
      retarget();
      flushRefresh();
      return;
    }
    foldMenu(menu);
  }
  function foldMenu(menu) {
    const remove = () => { menu.remove(); retarget(); flushRefresh(); };
    const height = menu.getBoundingClientRect().height, opacity = getComputedStyle(menu).opacity;
    for (const motion of menu.getAnimations()) motion.cancel();
    libraryReveal(menu, [
      { height: `${height}px`, opacity },
      { height: "0px", opacity: 0 },
    ], 155, remove);
  }

  function deleteBubbleAction(b, row) {
    if (!b.sc.kind || (b.removed && !kindOf(b.sc.kind))) {
      return { label: "Delete…", final: "Delete Widget",
        warn: "Removes this bubble and its Luna settings. The app, website and sign-in are kept.",
        run: () => changeShortcut(b, "delete") };
    }
    const id = b.sc.kind, kind = kindOf(id);
    return { label: "Delete…", disabled: !kind, hint: "This widget isn't installed",
      final: "Delete Widget",
      warn: "Removes the installed widget and its bubbles. Your saved lists and notes stay.",
      run: () => deleteInstalledWidget(id, row) };
  }

  function showActionFlyout(item, trigger, actions, label, extra = null) {
    closeList();
    const reuse = extra && actionFlyout?.menu.classList.contains("agent-context-actions") &&
      actionFlyout.menu.parentElement === item;
    const menu = reuse ? actionFlyout.menu : el("div", "library-actions");
    if (reuse) actionFlyout.trigger.setAttribute("aria-expanded", "false");
    else closeBubbleMenu(false, actionFlyout?.trigger !== trigger);
    menu.setAttribute("role", "menu");
    menu.setAttribute("aria-label", label);
    if (extra) menu.classList.add("agent-context-actions");
    actionFlyout = { menu, trigger };
    trigger.setAttribute("aria-expanded", "true");
    if (!reuse) item.append(menu);
    const draw = (confirm) => {
      const run = async (action) => {
        // A confirmed action keeps its menu in place, disabled, so a deleted row leaves
        // as it looks (no snap shut first). If the row stays, the menu folds away after.
        closeBubbleMenu(true, action.final ? "hold" : true);
        try {
          await action.run();
        } finally {
          if (action.final && menu.isConnected) foldMenu(menu);
        }
      };
      const before = menu.getBoundingClientRect().height;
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
      for (const motion of menu.getAnimations()) motion.cancel();
      const lines = [...(confirm ? (warning ? [warning] : []) : extra ? [extra] : []), ...contents];
      if (extra) {
        const body = el("div", "agent-context-body");
        body.append(...lines);
        menu.replaceChildren(body);
        const after = menu.offsetHeight;
        if (Math.abs(after - before) >= 1) {
          libraryReveal(menu, [
            { height: `${before}px`, opacity: before ? 1 : 0 },
            { height: `${after}px`, opacity: 1 },
          ], 150);
        }
      } else {
        menu.replaceChildren(...lines);
        libraryReveal(menu, [
          { height: `${before}px`, opacity: before ? 0.65 : 0 },
          { height: `${menu.offsetHeight}px`, opacity: 1 },
        ], 190);
      }
      retarget();
      menu.querySelector("button:not(:disabled)")?.focus({ preventScroll: true });
    };
    draw();
  }

  // Keep the action list within its library row, including at the edge of the screen.
  function bindBubbleMenu(item, trigger, actions) {
    trigger.classList.add("library-menu-trigger");
    trigger.setAttribute("aria-haspopup", "menu");
    trigger.setAttribute("aria-expanded", "false");
    const open = () => showActionFlyout(item, trigger, actions, "Bubble actions");
    trigger.addEventListener("click", () => actionFlyout?.trigger === trigger ? closeBubbleMenu(true) : open());
    item.addEventListener("contextmenu", (event) => { event.preventDefault(); open(); });
    item.addEventListener("keydown", (event) => {
      if (event.key !== "ContextMenu" && !(event.shiftKey && event.key === "F10")) return;
      event.preventDefault();
      open();
    });
  }

  document.addEventListener("pointerdown", (event) => {
    // Keep the old row in place until the second trigger receives its click.
    // Collapsing on pointerdown can move that trigger out from under the pointer.
    if (event.target.closest?.(".library-menu-trigger, #sel-agent button")) return;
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
  window.addEventListener("resize", () => closeBubbleMenu());

  // Chats fold and fade together; larger Library cards fade first. Both absorb their
  // own list gap before leaving so the rows below don't jump at the end.
  async function retireRow(row, chat = false) {
    if (!row || !row.isConnected) return;
    if (reduced.matches || !row.offsetHeight) return void row.remove();
    row.inert = true;
    const gap = parseFloat(getComputedStyle(row.parentElement).rowGap) || 0;
    const last = row === row.parentElement.lastElementChild;
    const height = `${row.getBoundingClientRect().height}px`;
    // Chat rows normally insist on a minimum height; during retirement that
    // would leave a gap until removal and make the next row snap upward.
    row.style.minHeight = "0";
    row.style.overflow = "hidden";
    const duration = chat ? 200 : 330;
    const frames = [{ height, opacity: 1, offset: 0, easing: chat ? cssVar("--move") : "ease-out" }];
    if (!chat) frames.push({ height, opacity: 0, offset: 0.36, easing: cssVar("--move") });
    frames.push({ height: "0px", opacity: 0, paddingTop: 0, paddingBottom: 0,
      // (the last row's gap is above it)
      [last ? "marginTop" : "marginBottom"]: `${-gap}px`, offset: 1 });
    const motion = row.animate(frames, { duration, fill: "forwards" });
    if (chat) motion.id = "chat-row-exit";
    follow(duration, () => {}, row);
    await motion.finished.catch(() => {});
    row.remove();
    retarget();
  }

  // Widget Settings waits for the Library deletion to release the shortcut lock.
  let kindDeleteDone = null;
  async function deleteInstalledWidget(id, row) {
    if (changingShortcuts) return;
    changingShortcuts = true;
    let release;
    kindDeleteDone = new Promise(resolve => { release = resolve; });
    try {
      const next = await invoke("delete_kind", { id });
      const active = next.shortcuts, archived = next.archivedShortcuts;
      settings = { ...settings, shortcuts: active, archivedShortcuts: archived,
        menuOrder: next.menuOrder };
      const returnFocus = !!row?.contains(document.activeElement);
      await retireRow(row);
      kindsHere = { ...kindsHere, kinds: kindsHere.kinds.filter((k) => k.id !== id) };
      arrangeGrid(active, archived, retainedLooks(active, archived));
      if (returnFocus && widgetTools.dataset.library) ($("menu-row").querySelector("button:not(:disabled)") || $("draft-back")).focus({ preventScroll: true });
      setTimeout(loadLooks, 400);
      return true;
    } catch (e) {
      showNote(`Couldn't delete widget: ${e}`, 5000);
    } finally {
      changingShortcuts = false;
      kindDeleteDone = null;
      release();
    }
  }
  // the one thing each needs: a website's address, an app's name, a kind's name
  function addStep(what) {
    // a widget: installed, or a download that Add installs first
    const pick = what === `kind:${pickedWidget?.id}` ? pickedWidget : null;
    let k = pick || (what.startsWith("kind:") ? kindOf(what.slice(5)) : null);
    let download = pick;
    const reconnect = pick && bubbleOf(pick.id);
    const title = k ? el("strong", "install-name", k.name) : null;
    const field = el("input", "field");
    field.type = "text";
    field.placeholder = k ? "Name" : what === "web" ? "example.com" : "App name or path";
    if (k) field.value = k.name;
    field.setAttribute("aria-label", k ? "Bubble name" : what === "web" ? "Website address" : "App name or path");
    const entered = intakeInputs.get(what);
    if (entered) field.value = entered.value;
    const nickname = !k ? el("input", "field") : null;
    if (nickname) {
      nickname.type = "text";
      nickname.placeholder = "Bubble name (optional)";
      nickname.setAttribute("aria-label", "Shortcut display name");
      nickname.maxLength = 48;
      nickname.value = entered?.name || "";
    }
    const rememberInputs = () => intakeInputs.set(what, { value: field.value, name: nickname?.value || "" });
    field.addEventListener("input", rememberInputs);
    nickname?.addEventListener("input", rememberInputs);
    const error = el("p", "bubble-error");
    error.hidden = true;
    error.setAttribute("role", "alert");
    // a widget: what it can do, before you add it, and whether this Luna can run it
    const caps = k?.caps;
    const needs = needsWords(caps);
    const sites = caps?.network || [];
    const save = async () => {
      if ((!reconnect && full()) || changingShortcuts || add.disabled) return;
      const value = field.value.trim();
      if (what !== "app") {
        if (needs) return;
        try {
          if (download) {
            add.disabled = field.disabled = true;
            const installed = await installDownload(download);
            if (installed === null) {
              add.disabled = field.disabled = false;
              return;
            }
            k = installed;
            // (installed now: a retry after a failed Allow must not reinstall the recycled download)
            download = null;
            pickedWidget = null;
          }
          // (the sites it asks for are allowed as you add it: the button said so)
          if (k && (sites.length || caps?.background)) await allowSites(k.id, sites, caps?.background === true);
          // (a new widget asks for its website itself, with Connect, the first time it opens; one
          // that had a bubble already goes on as it was)
          if (reconnect) {
            if (k?.caps?.site && !siteAllowed(k)) await allowSite(k.id, k.caps.site);
            finishWidgetCreation();
            return;
          }
          addBubble(what, k, value, nickname?.value.trim());
        } catch (err) {
          error.textContent = err.message || String(err);
          error.hidden = false;
          add.disabled = field.disabled = false;
        }
        return;
      }
      if (!value || full()) return;
      add.disabled = field.disabled = true;
      error.hidden = true;
      try {
        const target = await invoke("find_app", { input: value });
        if (!field.isConnected || showing !== "add:app" || !toolsActive()) return;
        addBubble(what, k, target, nickname?.value.trim() || value);
      } catch (err) {
        if (!field.isConnected) return;
        error.textContent = String(err);
        error.hidden = false;
      } finally {
        add.disabled = field.disabled = false;
        if (!error.hidden && field.isConnected) field.focus();
      }
    };
    const asks = sites.length || caps?.background || (reconnect && caps?.site);
    const add = button(what === "web" ? "Add website" : what === "app" ? "Add app"
      : reconnect ? asks ? "Allow and install" : "Install" : asks ? "Allow and add" : "Add", "btn primary", save);
    const customize = nickname && button("Customize", "btn", async () => {
      if (field.disabled) return;
      const value = field.value.trim(), name = nickname.value.trim();
      const request = panelRequest;
      add.disabled = customize.disabled = field.disabled = nickname.disabled = true;
      error.hidden = true;
      try {
        if (!value) throw Error(what === "app" ? "Enter an app name." : "Enter a website address.");
        const target = what === "app" ? await invoke("find_app", { input: value }) : websiteAddress(value);
        if (request !== panelRequest || !field.isConnected || !toolsActive()) return;
        rememberInputs();
        rememberCreationPage();
        const named = (name || (what === "app" ? value : new URL(target).hostname)).slice(0, 48);
        await enterWidgetChat({ intake: { kind: what === "app" ? "app" : "website", name: named, opens: target }, fromNew: true });
      } catch (err) {
        if (!field.isConnected) return;
        error.textContent = err.message || String(err);
        error.hidden = false;
      } finally { add.disabled = customize.disabled = field.disabled = nickname.disabled = false; }
    });
    // Enter is consumed here: once the add moves focus, it must not activate that control.
    const submit = (e) => {
      if (e.key !== "Enter") return;
      e.preventDefault();
      add.click();
    };
    field.addEventListener("keydown", submit);
    const row = el("div", nickname ? "card-form shortcut-form" : "card-form");
    if (!reconnect) row.append(field);
    if (nickname) {
      nickname.addEventListener("keydown", submit);
      row.append(nickname);
    }
    const actions = el("div", "shortcut-actions");
    if (customize) actions.append(customize);
    actions.append(add);
    row.append(actions);
    const parts = title ? [title] : [];
    if (reconnect) parts.push(el("p", "kind-caps", `Use the existing ${reconnect.name} bubble. Its chats and settings stay.`));
    if (caps) {
      const line = el("p", "kind-caps", capsWords(caps).join(" · "));
      line.setAttribute("aria-label", `${k.name} can: ${capsWords(caps).join(", ")}`);
      parts.push(line);
    }
    if (!reconnect && caps?.site) parts.push(el("p", "kind-caps", `Next, you connect it to ${caps.site}.`));
    parts.push(row, error);
    if (needs) {
      // made for a newer Luna: say so, and don't offer to add it
      error.textContent = `${needs}. Update Luna in Settings, Version.`;
      error.hidden = false;
      add.disabled = field.disabled = true;
    }

    if (k && !k.caps?.site) {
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
    // (a widget that works with a website keeps no file: its bubble is that site)
    const sc = k ? { name: value || k.name, target: k.caps?.site ? `https://${k.caps.site}/` : fileFor(k, value), kind: k.id } : { name: appName, target: address };
    if (archivedShortcuts.some((s) => s.target.toLowerCase() === sc.target.toLowerCase())) {
      throw new Error("It's already here as a faded bubble. Select it to restore it.");
    }
    if (shortcuts.some((s) => s.target.toLowerCase() === sc.target.toLowerCase())) {
      throw new Error("That bubble is already on Luna.");
    }
    const request = panelRequest, form = showing;
    shortcuts = [...shortcuts, sc];
    pickedWidget = null;
    renderShortcuts(true);
    void saveShortcuts().then(saved => {
      if (!saved) return;
      const samePage = request === panelRequest && showing === form && toolsActive();
      finishWidgetCreation();
      if (samePage && !k) goBackToLuna();
      else if (samePage && k.caps?.site && !siteAllowed(k)) showWidget(sc); // (to its Connect)
    });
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

  const newWidget = window.lunaNewWidget.attach(els.draft, {
    el, closeList, retarget, reduced, transition: pageTransition,
    onStage: () => useSize("compact"),
    onTools: () => {
      const saved = resumeTools;
      setLibrary(!!saved?.library, !!saved?.library);
      setDraftChats(!!saved?.chatKey, saved?.chatKey, !!saved?.chatKey);
      if (saved?.showing) show(saved.showing);
      if (saved) saved.chatKey = null;
      renderShortcuts();
      void loadDownloads(true);
    },
    onToolsBack: () => {
      if (widgetTools.dataset.page || showing) {
        if (resumeTools) resumeTools.showing = null;
        show(null);
        return true;
      }
      if (widgetTools.dataset.library) {
        resumeTools = null;
        if (libraryFromSettings) return backToSettingsFromLibrary();
        void pageTransition(() => setLibrary(false));
        return true;
      }
      if (widgetTools.dataset.chats) {
        resumeTools = null;
        void pageTransition(() => setDraftChats(false));
        return true;
      }
      return false;
    },
    onLeave: () => {
      els.settings.inert = false;
      goBackToLuna();
    },
    onNamed: (name) => void enterWidgetChat({ intake: { kind: "new", name }, fromNew: true }),
  });
  const newDraftSent = () => !!newDraft && (openChats.some(c => c.selection?.conversation && workspaceIdOf(c.selection.worktree) === newDraft.id)
    || (!!sel.conversation && workspaceIdOf(sel.worktree) === newDraft.id));
  function forgetNewDraft() {
    newDraft = null;
    newWidget.finishNew();
    resumeTools = null;
  }
  async function openWidgetDraft() {
    closeList();
    closeBubbleMenu();
    els.settings.inert = true;
    els.settings.hidden = true;
    // A new widget you've only named or begun to write about comes back as you left it. Once
    // a message is sent it lives in Chats, and + starts a new one.
    if (newDraftSent()) forgetNewDraft();
    if (newDraft?.inChat) {
      if (widgetChat?.id === newDraft.id) {
        bubbleEl.classList.remove("solo");
        els.settings.inert = false;
        return;
      }
      if (await enterWidgetChat({ draft: newDraft.id, fromNew: true })) return;
      newDraft = null;
    }
    await newWidget.open();
    reportChatView();
  }

  // ---------- a widget's Customize chat ----------
  // Customize is Chat itself, run in the widget's own folder (see widget_workspace.rs):
  // the same agents, models, skills, commands, context, attachments and chat history.
  // The agent edits a draft of the widget there. The bar above the message box says
  // what the draft would change, with Preview, Keep Original and Keep Changes (Add to
  // Luna for a widget that isn't on Luna yet). Nothing changes until one is chosen.
  const workspaceRoot = () => settings.widgetWorkspaces ? pathKey(settings.widgetWorkspaces) : "";
  const isWorkspace = (p) => !!p && !!workspaceRoot() && pathKey(p).startsWith(workspaceRoot() + "/");
  const widgetChatName = () => {
    const sc = widgetChat && shortcuts.find((s) => s.workspace === widgetChat.id);
    return sc ? nameOf(sc) : widgetChat?.name || "";
  };
  // the chats this view lists: a widget's own in its Customize chat, Chat's own elsewhere
  const listedHere = (cwd) => widgetChat ? samePath(cwd || "", widgetChat.path) : !isWorkspace(cwd);
  async function loadPendingDrafts() {
    const list = await invoke("widget_drafts");
    if (Array.isArray(list)) noteDraftNames(list);
    return Array.isArray(list) ? list : [];
  }

  // ---------- where each open chat lives ----------
  // Chat, a widget's Customize (its folder is on the widget) or an unfinished New Widget
  // draft (its folder is listed by `widget_drafts`). Notices and lists name the place and
  // open the chat there, never in the wrong panel.
  const workspaceIdOf = (p) => isWorkspace(p) ? pathKey(p).slice(workspaceRoot().length + 1).split("/")[0] : null;
  let draftNames = new Map();
  function noteDraftNames(list) {
    const next = new Map(list.map((d) => [d.id, d.name || ""]));
    const changed = JSON.stringify([...next]) !== JSON.stringify([...draftNames]);
    draftNames = next;
    if (changed && openChats.some((c) => isWorkspace(c.selection?.worktree))) renderOpenChats();
  }
  function placeOf(chat) {
    const id = workspaceIdOf(chat?.selection?.worktree);
    if (!id) return null;
    const index = shortcuts.findIndex((s) => s.workspace === id);
    if (index >= 0) return { kind: "customize", id, index, name: nameOf(shortcuts[index]) };
    const archived = archivedShortcuts.find((s) => s.workspace === id);
    if (archived) return { kind: "archived", id, name: nameOf(archived) };
    if (draftNames.has(id)) return { kind: "new", id, name: draftNames.get(id) };
    return { kind: "unknown", id, name: "" };
  }
  const placeLabel = (p) => p.kind === "new" ? `New Widget · ${p.name || "Untitled"}` : `Customize · ${p.name}`;
  // Can this chat be opened from here (Chat, an active widget's Customize, or a draft)?
  const reachable = (chat) => {
    if (chat.replyAvailable === false) return false;
    const p = placeOf(chat);
    return !p || p.kind === "customize" || p.kind === "new";
  };

  // A widget's chat opens on its own page: set before the page is shown, opened while it
  // is still out of sight (see `present`), so no other page flashes on the way.
  let pendingWidgetChat = null;
  async function routeToChat(id, request, { notice = false, handoff = false, ready = null } = {}) {
    const chat = openChats.find((c) => c.id === id);
    let place = chat && placeOf(chat);
    if (place?.kind === "unknown" && chat.replyAvailable !== false) {
      await loadPendingDrafts().catch(() => {});
      if (request !== panelRequest) return null;
      place = placeOf(openChats.find((c) => c.id === id));
      if (!place) return null;
    }
    if (!place) {
      if (chat && isWorkspace(chat.selection?.worktree)) return null;
      // (from a widget's chat straight to this one, not by way of the chat before it)
      const left = await dropWidgetChat({ restore: false });
      if (request !== panelRequest) return null;
      if (await switchChat(id, { notice, request, handoff })) return "chat";
      if (left && request === panelRequest) await restoreChat(left.back);
      return null;
    }
    if (place.kind !== "customize" && place.kind !== "new") return null;
    const { agent, conversation } = chat.selection;
    const pending = pendingWidgetChat = { request, place, resume: { agent, id: conversation } };
    if (place.kind === "customize" && !stillIn(pending)) {
      // The chat exists, so its folder is known: Luna brings that up to date meanwhile. What
      // its widget's page needs came with the opening, or is asked for together.
      const sc = shortcuts[place.index];
      pending.workspace = { id: place.id, path: chat.selection.worktree, name: nameOf(sc), adds: false };
      invoke("widget_workspace", { scope: [sc.kind || "", sc.target], draft: null, intake: null }).then(() => refreshDraft(), () => {});
      if (ready?.widget?.target === sc.target && ready.settings) pending.ready = ready;
      else {
        const [info, prefs] = await Promise.all([invoke("widget_info", { index: place.index }), invoke("get_settings")]).catch(() => []);
        if (request !== panelRequest) return null;
        if (info) pending.ready = { widget: info, settings: prefs };
      }
    }
    return place.kind === "customize" ? `widget:${place.index}:settings` : "widget-draft";
  }
  // This widget's or draft's chat is what the bubble was left on: it's still there to show.
  const stillIn = ({ place }) => !!widgetChat && widgetChat.id === place.id && !widgetChat.kept && samePath(sel.worktree || "", widgetChat.path)
    && (widgetChat.fromNew ? newDraft?.id === place.id : !!widgetChat.from && widget === widgetChat.from && !!widgetShortcut(widget, shortcuts));
  async function openPendingWidgetChat(request) {
    const p = pendingWidgetChat;
    pendingWidgetChat = null;
    if (!p || p.request !== request || request !== panelRequest) return false;
    const { place, resume } = p;
    if (widgetChat?.id === place.id) {
      if (sel.agent === resume.agent && sel.conversation === resume.id) return true;
      try {
        await applySelection({ project: widgetChat.path, worktree: widgetChat.path, agent: resume.agent, conversation: resume.id });
        return true;
      } catch (e) {
        showNote(String(e), 4000);
        return false;
      }
    }
    if (place.kind === "customize") {
      const sc = shortcuts[place.index];
      if (!sc || sc.workspace !== place.id || !widget) return false;
      return enterWidgetChat({ scope: [sc.kind || "", sc.target], from: widget, resume, workspace: p.workspace });
    }
    return enterWidgetChat({ draft: place.id, fromNew: true, resume });
  }

  // `resume`: one of its saved conversations ({ agent, id }) to open instead
  async function enterWidgetChat({ scope = null, draft = null, intake = null, from = null, fromNew = false, resume = null, choose = false, workspace = null }) {
    const request = panelRequest;
    await restoring; // (the ordinary chat, on its way back)
    if (request !== panelRequest) return false;
    let ws;
    try {
      if (!draft && intake && JSON.stringify(intake) === JSON.stringify(newDraft?.intake) && !newDraftSent()) draft = newDraft.id;
      ws = await (workspace || invoke("widget_workspace", { scope, draft, intake }));
    } catch (e) {
      showNote(String(e), 5000);
      return false;
    }
    if (request !== panelRequest) return false;
    if (!widgetChat && !isWorkspace(sel.worktree)) ordinaryChat = { chat: chatId, selection: { ...sel } };
    closePreview();
    clearWidgetChats();
    widgetChat = { ...ws, path: String(ws.path), from, fromNew, intake: intake || newDraft?.intake || null, kept: false, status: null };
    if (fromNew) newDraft = { id: ws.id, inChat: true, intake: intake || (newDraft?.id === ws.id ? newDraft.intake : null) };
    bubbleEl.classList.add("widget-chat");
    $("btn-back").title = "Back (Esc)";
    closeList();
    closeBubbleMenu();
    // Whatever is on screen (Settings, New Widget) stays drawn while the workspace's
    // selection loads; the page changes once, below, when the chat is ready.
    if (from) {
      pauseKind(from, true);
      useWidgetSize(from);
    }
    renderReview();
    // Customize starts a fresh chat (earlier ones are under the chip); an unfinished new
    // widget carries on in its chat, where it was left.
    const inThisWidget = fromNew ? openChats.filter((c) => samePath(c.selection?.worktree || "", widgetChat.path)
      && agents.some((a) => a.id === c.selection.agent)) : [];
    const open = inThisWidget.find(c => c.id === lastWidgetChat.get(ws.id)) || inThisWidget.at(-1);
    const usable = (id) => agents.some((a) => a.id === id && a.available);
    const agent = [ordinaryChat?.selection.agent, sel.agent, ...agents.map((a) => a.id)].find(usable) || "";
    let selectionError;
    try {
      if (resume) {
        await applySelection({ project: widgetChat.path, worktree: widgetChat.path, agent: resume.agent, conversation: resume.id });
      } else if (open) {
        if (open.id !== chatId && !await switchChat(open.id, { request })) throw new Error("Couldn’t open this draft’s chat.");
      } else {
        await applySelection({ project: widgetChat.path, worktree: widgetChat.path, agent, conversation: "" });
      }
    } catch (e) {
      selectionError = e;
    }
    if (request !== panelRequest || !widgetChat || widgetChat.id !== ws.id) return false;
    if (selectionError || !samePath(sel.worktree || "", widgetChat.path)) {
      await leaveWidgetChat();
      showNote(String(selectionError || "Couldn’t open this widget’s chat."), 5000);
      return false;
    }
    // Older previews stored one unlabelled draft per widget. Only an automatic
    // intake resume can recover it; never insert it into an explicitly picked chat.
    if (fromNew && !resume && !els.input.value && !attached.length && widgetUnsent[ws.id]) {
      replaceComposer(widgetUnsent[ws.id], unsentFiles.get(ws.id) || []);
      if (widgetComposerKey() !== ws.id) {
        keepUnsent(ws.id, "");
        unsentFiles.delete(ws.id);
        saveWidgetComposer();
      }
    }
    const chat = widgetChat;
    const current = () => request === panelRequest && widgetChat === chat;
    // Chats opens with its rows already there, never an empty list that fills in.
    const history = from && choose ? await widgetHistory(chat) : null;
    if (!current() || (history && (widget !== from || widgetPrefs.hidden))) return false;
    await pageTransition(() => {
      if (!current()) return;
      newWidget.reset();
      els.draft.hidden = true;
      els.settings.hidden = true;
      els.settings.inert = false;
      if (from) els.widget.hidden = true;
      else useSize("draft");
      bubbleEl.classList.remove("solo");
      if (history) {
        setPicker(true, { still: true, history });
        chat.pickerFromSettings = true;
        $("btn-picker-close").focus({ preventScroll: true });
      } else setPicker(choose || !sel.agent, { still: true });
      if (!choose && !pickerOpen()) els.input.focus({ preventScroll: true });
    });
    if (!current()) return false;
    updateNote();
    renderAgents();
    renderSummary();
    void refreshDraft();
    retarget();
    reportChatView();
    if (!choose) els.input.focus({ preventScroll: true });
    return true;
  }

  // Leave the widget's chat for Chat's own (quietly: whatever shows next covers it).
  // `restore: false`: another chat is about to be shown instead (else see `restoreChat`).
  let restoring = Promise.resolve();
  async function dropWidgetChat({ preserveComposer = true, restore = true } = {}) {
    const left = widgetChat;
    if (!left) return null;
    if (samePath(sel.worktree || "", left.path)) {
      lastWidgetChat.set(left.id, chatId);
      // Don’t copy or clear ordinary Chat’s composer if the widget selection failed.
      if (preserveComposer) saveWidgetComposer();
      else {
        saveWidgetComposer("", []);
        drafts.delete(chatId);
      }
      replaceComposer("", []);
    }
    widgetChat = null;
    clearWidgetChats();
    closePreview();
    renderReview();
    bubbleEl.classList.remove("widget-chat");
    $("btn-back").title = "Back to Luna (Esc)";
    left.back = ordinaryChat;
    ordinaryChat = null;
    if (restore) await restoreChat(left.back);
    return left;
  }
  function restoreChat(back) {
    return (restoring = putChatBack(back).catch(() => {}));
  }
  async function putChatBack(back) {
    try {
      if (back && openChats.some((c) => c.id === back.chat)) await switchChat(back.chat);
      else {
        const home = projects[0]?.path || "";
        await applySelection(back?.selection || { project: home, worktree: home, agent: sel.agent, conversation: "" });
      }
    } catch (_) {
      // (Chat shows its picker if it has nowhere to be)
    }
    updateNote();
    renderSummary();
    renderOpenChats();
  }

  // ---------- a widget's saved chats ----------
  // Unfinished conversations live in + → Chats. Adding the widget transfers ownership of
  // the same workspace, so its chats move to the installed widget's Customize picker.
  const UNSENT = "luna.widgetUnsent";
  const widgetUnsent = (() => {
    try { return JSON.parse(localStorage.getItem(UNSENT)) || {}; } catch { return {}; }
  })();
  const unsentFiles = new Map(); // (pictures and files stay only while Luna runs)
  function widgetComposerKey(selection = sel) {
    if (!widgetChat || !samePath(selection?.worktree || "", widgetChat.path)) return null;
    return selection.conversation ? JSON.stringify([widgetChat.id, selection.agent, selection.conversation]) : widgetChat.id;
  }
  function saveWidgetComposer(text = els.input.value, files = attached) {
    const key = widgetComposerKey();
    if (!key) return;
    keepUnsent(key, text);
    if (files.length) unsentFiles.set(key, files); else unsentFiles.delete(key);
  }
  function keepUnsent(id, text) {
    if (widgetUnsent[id] === text) return;
    if (text) widgetUnsent[id] = text;
    else if (id in widgetUnsent) delete widgetUnsent[id];
    else return;
    try { localStorage.setItem(UNSENT, JSON.stringify(widgetUnsent)); } catch (_) {}
  }
  // Unsent text belongs to a widget's or draft's Customize folder. Once that folder is
  // gone (widget deleted, draft removed), its unsent text goes too.
  async function pruneUnsent() {
    const keys = Object.keys(widgetUnsent);
    if (!keys.length) return;
    const [prefs, pending] = await Promise.all([invoke("get_settings"), loadPendingDrafts()]);
    const live = new Set([...(prefs.shortcuts || []), ...(prefs.archivedShortcuts || [])].map((s) => s.workspace)
      .concat(pending.map((d) => d.id)).filter(Boolean));
    const owner = (key) => { try { return key.startsWith("[") ? JSON.parse(key)[0] : key; } catch { return key; } };
    let changed = false;
    for (const key of keys) if (!live.has(owner(key))) { delete widgetUnsent[key]; unsentFiles.delete(key); changed = true; }
    if (changed) try { localStorage.setItem(UNSENT, JSON.stringify(widgetUnsent)); } catch (_) {}
  }
  async function draftChats(scopes) {
    const keeping = agents.filter((a) => keepsConversations(a.id));
    const found = (await Promise.all(scopes.flatMap((scope) => keeping.map((a) =>
      invoke("list_conversations", { agent: a.id, cwd: scope.path })
        .then((list) => (list || []).map((c) => ({ ...c, agent: a.id, scope })), () => []))))).flat();
    return found.sort((x, y) => (y.updatedMs || 0) - (x.updatedMs || 0));
  }
  const pendingScopes = async () => (await loadPendingDrafts()).map((d) => ({ ...d, path: String(d.path) }));
  let widgetChatsRequest = 0;
  function clearWidgetChats() {
    widgetChatsRequest++;
    els.summary.removeAttribute("aria-busy");
    $("widget-chats-box").hidden = true;
    $("widget-chats-empty").hidden = true;
    $("widget-chats").replaceChildren();
  }
  const widgetHistory = chat => draftChats([{ id: chat.id, path: chat.path, name: widgetChatName() }]);

  function drawWidgetChats(found) {
    $("widget-chats").replaceChildren(...found.map(f => widgetChatRow(f)));
    $("widget-chats-empty").hidden = found.length > 0;
    $("widget-chats-box").hidden = false;
  }

  async function openWidgetHistory() {
    const chat = widgetChat, panel = panelRequest;
    if (!chat || els.summary.hasAttribute("aria-busy")) return;
    const request = ++widgetChatsRequest;
    els.summary.setAttribute("aria-busy", "true");
    try {
      const history = await widgetHistory(chat);
      if (request !== widgetChatsRequest || panel !== panelRequest || widgetChat !== chat ||
          !chatInFront() || pickerOpen() || closing) return;
      await pageTransition(() => {
        if (panel !== panelRequest || widgetChat !== chat || pickerOpen() || closing) return;
        setPicker(true, { still: true, history });
        $("btn-picker-close").focus({ preventScroll: true });
      });
      retarget();
      reportChatView();
    } finally {
      if (request === widgetChatsRequest) els.summary.removeAttribute("aria-busy");
    }
  }

  async function renderWidgetChats() {
    const chat = widgetChat, box = $("widget-chats-box");
    const request = ++widgetChatsRequest;
    // Unfinished drafts have one history entry point: + → Chats. The picker
    // still chooses the agent for this chat; installed widgets keep their own history.
    box.hidden = !chat || chat.adds;
    if (box.hidden) return;
    const found = await widgetHistory(chat);
    if (request !== widgetChatsRequest || widgetChat !== chat || !pickerOpen()) return;
    drawWidgetChats(found);
    retarget();
  }
  function widgetChatRow(f, draftList = false) {
    const current = !!f.id && f.agent === sel.agent && f.id === sel.conversation && samePath(f.scope.path, sel.worktree || "");
    const li = el("li", "open-chat" + (current ? " current" : ""));
    li.dataset.key = f.id ? JSON.stringify([f.scope.id, f.agent, f.id]) : f.scope.id;
    const object = f.id ? "chat" : "draft";
    const draw = () => {
      const knownTitle = openTitles.get(titleKey({ agent: f.agent, worktree: f.scope.path, conversation: f.id }));
      const title = li.dataset.updatedTitle || knownTitle || f.title || f.scope.name;
      li.classList.remove("confirming");
      const open = f.id && openChats.find((c) => c.selection?.agent === f.agent && c.selection.conversation === f.id && samePath(c.selection.worktree || "", f.scope.path));
      const detail = f.id ? widgetChatDetails(f, draftList) : "Draft · No messages yet";
      const pick = chatRowButton(title, detail, open, current);
      pick.addEventListener("click", () => {
        if (draftList) rememberCreationPage(li.dataset.key);
        void openWidgetConversation(f);
      });
      const x = el("button", "icon-btn danger");
      x.title = `Delete ${object}`;
      x.setAttribute("aria-label", `Delete ${object}: ${title}`);
      x.innerHTML = TRASH;
      x.addEventListener("click", () => {
        li.classList.add("confirming");
        const [keep, sure] = confirmButtons(f.id ? "Delete Chat" : "Delete Draft", true);
        keep.addEventListener("click", () => { draw(); li.querySelector("button")?.focus({ preventScroll: true }); });
        sure.addEventListener("click", async () => {
          const list = li.parentElement;
          const next = li.nextElementSibling || li.previousElementSibling;
          if (!await deleteWidgetConversation(f, li, draftList)) return;
          if (draftList) {
            if (!widgetTools.dataset.chats || els.draft.hidden) return;
            $("draft-back").focus({ preventScroll: true });
            await renderDraftChatList(li.dataset.key, true);
          } else if (list.isConnected && !$("widget-chats-box").hidden) {
            $("widget-chats-empty").hidden = list.childElementCount > 0;
            if (document.activeElement === document.body) {
              (next?.querySelector(".open-chat-pick") || $("btn-picker-close")).focus({ preventScroll: true });
            }
            retarget();
          }
        });
        li.replaceChildren(el("span", "open-chat-confirm", `Delete “${li.dataset.updatedTitle || title}”?`), keep, sure);
        keep.focus({ preventScroll: true });
        retarget();
      });
      li.replaceChildren(pick, x);
    };
    draw();
    return li;
  }
  async function openWidgetConversation(f) {
    const request = panelRequest;
    if (!widgetChat || f.scope.id !== widgetChat.id) {
      // another unfinished widget: its draft and its chat
      if (!await enterWidgetChat({ draft: f.scope.id, fromNew: true, resume: f.id ? { agent: f.agent, id: f.id } : null })) return;
    } else {
      try {
        await applySelection({ project: f.scope.path, worktree: f.scope.path, agent: f.agent, conversation: f.id });
      } catch (e) {
        return showNote(String(e), 4000);
      }
    }
    await revealTranscript(() => request === panelRequest && !closing);
  }
  async function deleteWidgetConversation(f, li, unfinished = false) {
    for (const b of li.querySelectorAll("button")) b.disabled = true;
    try {
      if (f.id) await invoke("delete_conversation", { agent: f.agent, cwd: f.scope.path, id: f.id });
      else await invoke("widget_draft_forget", { id: f.scope.id });
    } catch (e) {
      showNote(String(e), 5000);
      for (const b of li.querySelectorAll("button")) b.disabled = false;
      return false;
    }
    if (f.id && f.agent === sel.agent && f.id === sel.conversation && samePath(f.scope.path, sel.worktree || "")) {
      await applySelection({ ...sel, conversation: "" }).catch((e) => showNote(String(e), 4000));
    }
    if (unfinished && f.id) {
      const remaining = await draftChats([f.scope]);
      if (!remaining.length) await invoke("widget_draft_forget", { id: f.scope.id }).catch(() => {});
    }
    await retireRow(li, true);
    return true;
  }

  function widgetChatDetails(f, showDraft) {
    return [showDraft && f.scope.name ? `Draft: ${f.scope.name}` : "", agentName(f.agent), rel(f.updatedMs)].filter(Boolean).join(" · ");
  }

  // The Chats tab shows all unfinished conversations, regardless of how they started.
  let draftListRequest = 0;
  async function draftChatEntries() {
    const drafts = await pendingScopes();
    // Naming or continuing creates a disposable workspace, but it is not a Chat until
    // the person actually sends something. Empty setup folders never appear as history.
    return draftChats(drafts);
  }
  async function renderDraftChatList(returnKey, focus = false) {
    const request = ++draftListRequest;
    try {
      const entries = await draftChatEntries();
      if (request !== draftListRequest || !widgetTools.dataset.chats) return;
      presentDraftChatList(entries, returnKey, focus);
    } catch (e) {
      if (request === draftListRequest && widgetTools.dataset.chats) showNote(String(e), 5000);
    }
  }
  function presentDraftChatList(entries, returnKey, focus) {
    const rows = entries.map(f => widgetChatRow(f, true));
    $("draft-chat-list").replaceChildren(...rows);
    $("draft-chats-empty").hidden = !!rows.length;
    const origin = returnKey && rows.find(row => row.dataset.key === returnKey)?.querySelector(".open-chat-pick");
    if (focus && document.activeElement === $("draft-back") && !els.draft.hidden && !widgetTools.hidden) {
      const target = origin || rows[0]?.querySelector(".open-chat-pick");
      target?.focus({ preventScroll: true });
      target?.scrollIntoView({ block: "nearest" });
    }
    retarget();
  }
  function setDraftChats(open, returnKey = null, focus = true, entries = null) {
    const wasOpen = !!widgetTools.dataset.chats;
    if (open) widgetTools.dataset.chats = "true";
    else delete widgetTools.dataset.chats;
    $("draft-chats").hidden = !open;
    if (open || wasOpen) $("draft-title").textContent = open ? "Chats" : widgetTools.dataset.library ? "Widget Library" : "New Widget";
    if (open) {
      $("draft-chat-list").replaceChildren();
      $("draft-chats-empty").hidden = true;
      $("draft-back").focus({ preventScroll: true });
      if (entries) {
        presentDraftChatList(entries, returnKey, focus);
        return;
      }
      void renderDraftChatList(returnKey, focus);
    } else if (focus && wasOpen) {
      $("open-draft-chats").focus({ preventScroll: true });
    }
    if (open || wasOpen) retarget();
  }
  $("open-draft-chats").addEventListener("click", async (event) => {
    const tab = event.currentTarget;
    if (tab.hasAttribute("aria-busy")) return;
    const panel = panelRequest;
    tab.setAttribute("aria-busy", "true");
    try {
      const entries = await draftChatEntries();
      if (panel === panelRequest && tab.getClientRects().length && !els.draft.hidden) {
        await pageTransition(() => {
          if (panel === panelRequest && !els.draft.hidden) setDraftChats(true, null, true, entries);
        });
      }
    } catch (e) {
      if (panel === panelRequest && !els.draft.hidden) showNote(String(e), 5000);
    } finally {
      tab.removeAttribute("aria-busy");
    }
  });


  // Back, from a widget's chat: to its Settings, or a clean New Widget start. Closing
  // outside or choosing another bubble is intentionally different: those preserve and
  // resume the current draft.
  let leavingChat = null;
  async function leaveWidgetChat({ freshNew = false } = {}) {
    if (!widgetChat || leavingChat === widgetChat) return;
    const chat = widgetChat;
    const request = ++panelRequest;
    leavingChat = chat;
    try {
      const fromPicker = chat.pickerFromSettings;
      const returnTo = chat.from;
      const mounted = returnTo && !chat.kept && widget === returnTo &&
        !widgetPrefs.hidden && shortcuts.some(s => s.workspace === chat.id);
      const settingsFocus = () => widgetPrefs.querySelector(fromPicker ? ".widget-history-action" : ".widget-edit-action");
      const startingOver = freshNew && !!chat.fromNew;
      const interacted = startingOver && (sel.conversation
        || [...items.values()].some(item => item.role === "user" && item.meta?.history !== true)
        || openChats.some(c => samePath(c.selection?.worktree || "", chat.path) && c.selection?.conversation));
      const abandoned = startingOver && !interacted ? chat.id : null;
      const current = () => request === panelRequest && widgetChat === chat;
      if (mounted) {
        // The same Settings page is still mounted: show it straight away. Restoring
        // ordinary Chat (which can wait on disk) continues behind it.
        widgetChatsRequest++;
        await pageTransition(() => {
          if (!current()) return;
          bubbleEl.classList.add("solo");
          els.widget.hidden = false;
          useWidgetSize(returnTo);
          setPicker(false, { still: true });
          renderWidgetReplyAttention();
          settingsFocus()?.focus({ preventScroll: true });
          widgetPrefs.inert = true;
        });
        if (!current()) return;
        retarget();
        let left;
        try {
          left = await dropWidgetChat({ preserveComposer: !startingOver });
        } finally {
          if (widget === returnTo) widgetPrefs.inert = false;
        }
        if (!left || request !== panelRequest || widget !== returnTo) return;
        renderWidgetReplyAttention();
        if (!widgetPrefs.contains(document.activeElement)) settingsFocus()?.focus({ preventScroll: true });
        reportChatView();
        return;
      }
      // Anywhere else, the destination is built first: the chat stays on screen until
      // it is ready, then the two pages crossfade once.
      let after = null;
      await pageTransition(async () => {
        bubbleEl.classList.add("solo");
        setPicker(false, { still: true });
        const left = await dropWidgetChat({ preserveComposer: !startingOver });
        if (!left || request !== panelRequest) return;
        if (left.from) {
          const index = shortcuts.findIndex((s) => s.workspace === left.id);
          if (index < 0) return void (after = goBackToLuna);
          if (!left.kept && widget === left.from) {
            // as it was: its Settings again, at its size
            els.widget.hidden = false;
            useWidgetSize(widget);
            widget.renderPrefs?.();
          } else {
            // a kept change may have changed the widget itself: open it afresh
            await openWidget(index, false, request);
            if (request === panelRequest) await openWidgetPrefs();
          }
          if (request === panelRequest) settingsFocus()?.focus({ preventScroll: true });
          return;
        }
        if (left.fromNew || left.adds) {
          if (startingOver) {
            if (abandoned) await invoke("widget_draft_forget", { id: abandoned }).catch(() => {});
            newDraft = null;
            newWidget.finishNew();
            resumeTools = null;
          } else if (newDraft?.id === left.id) newDraft.inChat = false;
          await openWidgetDraft();
          return;
        }
        after = goBackToLuna;
      });
      if (request !== panelRequest) return;
      if (after) return after();
      retarget();
    } finally {
      if (leavingChat === chat) leavingChat = null;
    }
  }

  // The draft, as Luna sees it now.
  let draftCheck = 0;
  async function refreshDraft() {
    const chat = widgetChat;
    if (!chat) return;
    const check = ++draftCheck, conversation = sel.conversation;
    let status;
    try {
      status = await invoke("widget_draft", { id: chat.id, chat: conversation });
    } catch (e) {
      status = { changes: [], problems: [String(e)], fingerprint: "", adds: chat.adds };
    }
    if (check !== draftCheck || widgetChat !== chat || sel.conversation !== conversation) return;
    chat.status = status;
    renderReview();
  }

  const decisionWords = (s) => ({ discard: s.adds ? "Discard" : "Keep Original",
    keep: s.adds ? (s.asks ? "Allow and Add" : "Add to Luna") : (s.asks ? "Allow and Keep" : "Keep Changes") });
  function renderReview(confirming = false) {
    const bar = $("widget-review");
    const s = widgetChat?.status;
    const shown = !!s && (s.changes.length > 0 || s.problems.length > 0);
    if (!shown) {
      bar.hidden = true;
      bar.replaceChildren();
      retarget();
      return;
    }
    const problems = s.problems.length > 0;
    const shortcutAdd = s.adds && !problems && !s.preview && !s.asks &&
      s.changes.every(line => /^(Name|Opens): /.test(line));
    bar.classList.toggle("simple-add", !!shortcutAdd && !confirming);
    if (shortcutAdd && !confirming) {
      const actions = el("div", "widget-review-actions");
      actions.append(button("Reset Draft", "btn tiny", () => void discardDraft(true)),
        button("Add Widget", "btn tiny primary", () => void keepWidgetDraft(s)));
      bar.replaceChildren(actions);
      bar.hidden = false;
      retarget();
      return;
    }
    const head = el("p", "widget-review-title", problems ? "Draft Needs Fixing" : s.adds ? "Ready to Add" : "Changes Ready");
    const list = el("ul", "widget-review-list");
    for (const line of problems ? s.problems : s.changes) list.append(el("li", "", line));
    if (!problems && s.asks) {
      for (const site of s.network || []) list.append(el("li", "", `Contact ${site}`));
      if (s.background) list.append(el("li", "", "Work in the background"));
    }
    const actions = el("div", "widget-review-actions");
    if (confirming) {
      const [keep, sure] = confirmButtons(shortcutAdd ? "Reset Draft" : s.adds ? "Discard Draft" : "Keep Original", true);
      keep.addEventListener("click", () => renderReview());
      sure.addEventListener("click", () => discardDraft());
      actions.append(el("span", "widget-review-ask", s.adds ? "Undo draft changes? Your chat stays." : "Undo the agent’s changes to the draft?"), keep, sure);
      bar.replaceChildren(head, list, actions);
      bar.hidden = false;
      keep.focus({ preventScroll: true });
      retarget();
      return;
    }
    if (!problems && (s.preview || s.card)) actions.append(button("Preview", "btn tiny", () => void openPreview()));
    actions.append(el("span", "widget-review-gap"));
    const words = decisionWords(s);
    actions.append(button(words.discard, "btn tiny", () => renderReview(true)));
    if (problems) actions.append(button("Ask to Fix", "btn tiny primary", () => void askToFix(s.problems)));
    else actions.append(button(words.keep, "btn tiny primary", () => void keepWidgetDraft(s)));
    bar.replaceChildren(head, list, actions);
    bar.hidden = false;
    retarget();
  }

  async function keepWidgetDraft(s) {
    const chat = widgetChat;
    if (!chat || changingShortcuts) return;
    if (busy) return showNote("Wait for the agent to finish before keeping the draft.");
    if (s.adds && full()) return showNote("Luna’s menu is full. Archive or delete a widget to make room.");
    for (const b of $("widget-review").querySelectorAll("button")) b.disabled = true;
    changingShortcuts = true;
    try {
      await invoke("widget_draft_keep", { id: chat.id, chat: sel.conversation, fingerprint: s.fingerprint, allow: !!s.asks });
      chat.kept = true;
      if (s.adds) {
        chat.adds = false;
        chat.fromNew = false;
        newDraft = null;
        finishWidgetCreation();
      }
      const fresh = await invoke("get_settings").catch(() => null);
      if (fresh) {
        settings = { ...settings, ...fresh };
        shortcuts = (settings.shortcuts || []).slice(0, maxShortcuts());
        archivedShortcuts = settings.archivedShortcuts || [];
      }
      showNote(s.adds ? `${widgetChatName()} is on Luna.` : "Changes kept.", 3000);
    } catch (e) {
      showNote(String(e), 6000);
    } finally {
      changingShortcuts = false;
    }
    if (widgetChat !== chat) return;
    if (s.adds && chat.kept) return goBackToLuna();
    renderSummary();
    await refreshDraft();
  }

  async function discardDraft(announce = false) {
    const chat = widgetChat;
    if (!chat) return;
    if (busy) return showNote("Wait for the agent to finish before discarding the draft.");
    closePreview();
    try {
      await invoke("widget_draft_discard", { id: chat.id, chat: sel.conversation });
    } catch (e) {
      showNote(String(e), 5000);
    }
    if (widgetChat === chat) {
      await refreshDraft();
      if (announce) showNote("Draft reset. Your chat is still here.", 3500);
    }
  }

  // Luna's checks, sent to the agent in this chat as a message.
  async function askToFix(problems) {
    const text = `Luna can't use the widget draft yet:\n${problems.map((p) => `- ${p}`).join("\n")}\nPlease fix these in widget/.`;
    try {
      await invoke("send_message", { chat: chatId, text, files: [] });
    } catch (e) {
      showNote(String(e), 5000);
    }
  }

  // Preview starts with empty, disposable data and cannot open links or contact sites.
  let preview = null;
  function openPreview() {
    const chat = widgetChat, s = chat?.status;
    if (!(s?.preview || s?.card) || s.problems.length) return;
    if (busy) return showNote("Wait for the agent to finish, then preview.");
    closePreview();
    const show = (content) => {
      const words = decisionWords(s);
      $("widget-preview-title").textContent = s.name || widgetChatName();
      $("btn-preview-discard").textContent = words.discard;
      $("btn-preview-keep").textContent = words.keep;
      $("btn-preview-discard").onclick = () => { closePreview(); renderReview(true); };
      $("btn-preview-keep").onclick = () => { closePreview(); void keepWidgetDraft(s); };
      $("widget-preview-body").replaceChildren(content);
      $("widget-preview").hidden = false;
      bubbleEl.classList.add("previewing");
      $("btn-preview-close").focus({ preventScroll: true });
      retarget();
    };
    if (!s.preview) {
      const card = el("div", "widget-preview-card");
      if (s.card.direct) card.append(el("p", "widget-note", "Opens straight from Luna’s menu, without this card."));
      if (s.card.text) card.append(el("p", "widget-note", s.card.text));
      if (s.card.address) card.append(el("p", "widget-path", s.card.address));
      const actions = el("div", "widget-actions");
      actions.append(button(s.card.button, "btn primary", () => showNote("It opens from here once it’s kept.", 3000)));
      card.append(actions);
      preview = { frame: card };
      return show(card);
    }
    const frame = document.createElement("iframe");
    frame.className = "kind-frame";
    frame.sandbox = "allow-scripts";
    frame.title = `${widgetChatName()} Preview`;
    frame.src = s.preview;
    preview = { frame, text: "", prefs: "", stamp: 1 };
    show(frame);
  }
  function closePreview() {
    if (!preview) return;
    preview.frame.remove();
    preview = null;
    $("widget-preview").hidden = true;
    bubbleEl.classList.remove("previewing");
    retarget();
  }
  $("btn-preview-close").addEventListener("click", () => {
    closePreview();
    els.input.focus({ preventScroll: true });
  });
  function previewMessage(m) {
    if (!m || m.luna !== 1) return;
    const p = preview;
    const answer = (work) => Promise.resolve(work).then((value) => tellKind(p, { re: m.id, value }), (err) => tellKind(p, { re: m.id, error: String(err) }));
    if (m.op === "hello") tellKind(p, { ...kindLook(), desktopNotices: false, version: "", options: {} });
    else if (m.op === "read") answer(p.text);
    else if (m.op === "write") { p.text = String(m.data).slice(0, 256 * 1024); answer(++p.stamp); }
    else if (m.op === "preferences") {
      if (typeof m.data === "string") p.prefs = m.data.slice(0, 32768);
      answer(p.prefs);
    }
    else if (m.op === "fetch") answer(Promise.reject("Network access is off in Preview."));
    // Synthetic authoring data only. No calls into Accounts, even when Preview is for a live widget.
    else if (m.op === "mail") {
      const account = "preview", at = Date.now() - 12 * 60000;
      answer({ accounts: [{ id: account, email: "you@example.invalid", service: "google", can: ["mail.see", "mail.open"] }],
        problems: [], mail: [{ account, id: "sample", from: "Mia <mia@example.invalid>", subject: "Lunch on Friday?", at }] });
    }
    else if (m.op === "mail-open" && m.data?.account === "preview" && m.data?.id === "sample") {
      answer({ text: "This is a sample message for Preview. No account was connected.", files: false, to: "", subject: "Re: Lunch on Friday?" });
    }
    else if (m.op === "say") showNote(String(m.data).slice(0, 160), 3500);
    else if (m.op === "bubble") {
      if (m.data?.op === "set") showNote(`Over Luna’s head: ${String(m.data.message?.text ?? "").slice(0, 24)}`, 3500);
      answer();
    }
    else if (m.op === "open") showNote("Its website or app opens here once it’s kept.", 3000);
    else if (m.op === "error") showNote(`Preview: ${String(m.data).slice(0, 200)}`, 5000);
    else if (m.op === "key" && m.data === "Escape") closePreview();
    else if (m.id) answer(Promise.reject("A preview can’t do that."));
  }

  // bubbles apply straight away: add one and it's on Luna the next time you click her
  async function saveShortcuts() {
    // (then their pictures, as her menu has them now)
    changingShortcuts = true;
    try {
      const order = bubbles().map(b => b.key);
      if (await saveSettings({ shortcuts: shortcuts.map((x) => ({ ...x })), menuOrder: order })) {
        void loadLooks(true);
        return true;
      }
      shortcuts = (settings.shortcuts || []).map((x) => ({ ...x }));
      renderShortcuts(true);
      return false;
    } finally {
      changingShortcuts = false;
    }
  }
  let customAgents = [];
  const presetOrder = [...$("agent-presets").querySelectorAll("button")];
  function renderAgentPresets() {
    const builtins = settings.connectedBuiltins || [];
    const group = $("agent-presets");
    for (const b of presetOrder) {
      b.disabled = b.dataset.builtin ? builtins.includes(b.dataset.builtin) :
        customAgents.some(a => a.command === b.dataset.cmd && a.args === b.dataset.args);
      b.title = b.disabled ? "Already Connected" : "";
    }
    group.append(...presetOrder.filter(b => !b.disabled), ...presetOrder.filter(b => b.disabled));
  }

  function agentMenu(event) {
    if (widgetChat) return;
    const trigger = event.target.closest("button[data-agent]");
    const a = agents.find(agent => agent.id === trigger?.dataset.agent);
    if (!a) return;
    event.preventDefault();
    if (actionFlyout?.trigger === trigger) return;
    const custom = isCustom(a.id);
    const extra = el("div", "agent-context-status");
    // The presence of a pill already identifies an added agent. Only surface
    // extra status text for a setup action or a known blocker.
    const note = el("span", "agent-context-note");
    note.hidden = true;
    extra.append(el("strong", "", a.name), note);
    function showSetupNote(text) {
      note.textContent = text;
      note.hidden = !text;
    }
    if (!custom && !a.available) showSetupNote("Agent Not Found · Set Its Path Below");
    showActionFlyout($("agent-pill-row"), trigger, [{
      label: "Disconnect…", final: "Disconnect Agent",
      warn: "Removes this connection from Luna. Your agent and conversations are kept.",
      run: async () => {
        if (!agents.some(agent => agent.id === a.id)) return;
        if (isCustom(a.id)) {
          customAgents = customAgents.filter(agent => `custom:${agent.id}` !== a.id);
          await saveCustomAgents();
          renderAgentPresets();
        } else await changeBuiltins((settings.connectedBuiltins || []).filter(id => id !== a.id));
      }
    }], `Manage ${a.name}`, extra);
    if (!custom) return;
    if (setupWaiting.has(a.id)) {
      showSetupNote("Finish Setup in the Window That Opened");
      return;
    }
    void readiness(a.id).then(result => {
      if (!extra.isConnected || actionFlyout?.trigger !== trigger) return;
      const n = nextStep(result);
      if (n.text && !n.optional) showSetupNote(n.text);
      if (n.step) {
        const setup = button(n.label, "btn tiny", () => {
          closeBubbleMenu(true);
          void setUp(a.id, n.step);
        });
        setup.setAttribute("role", "menuitem");
        extra.append(setup);
      }
    });
  }
  els.agent.addEventListener("contextmenu", agentMenu);
  els.agent.addEventListener("keydown", event => {
    if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) agentMenu(event);
  });

  // Shared setup decisions for the agent menu and the message above the composer.
  const setupWaiting = new Set();
  async function readiness(id) {
    try {
      return await invoke("agent_status", { id });
    } catch (_) {
      return null;
    }
  }
  function nextStep(r) {
    if (!r) return { text: "", step: "" };
    if (!r.installed && r.needs) return { text: `Requires ${r.needs}`, step: "prereq", label: `Get ${r.needs}` };
    if (!r.installed) return r.canInstall ? { text: "Not Installed", step: "install", label: "Install" } : { text: "Agent Not Found · Check Its Command", step: "" };
    if (r.signedIn === false) return { text: "Sign-In Required", step: "login", label: "Sign In" };
    if (r.signedIn === null && r.canSignIn) return { text: "", step: "login", label: "Sign In", optional: true };
    return { text: "", step: "" };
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
    void refreshConnectedAgents().then(refreshReadiness);
  });
  function refreshReadiness() {
    if (pickerOpen() && !repliesOnly) renderAgentPresets();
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
    const n = nextStep(r);
    bar.hidden = !n.step || n.optional;
    if (bar.hidden) return;
    $("agent-setup-text").textContent = { prereq: `${name} needs ${r && r.needs} to install`, install: `${name} isn't installed yet`, login: `Sign in to ${name} once to use it` }[n.step];
    const btn = $("agent-setup-btn");
    btn.hidden = false;
    btn.textContent = n.label;
    btn.onclick = () => setUp(id, n.step);
  }
  // Presets and custom commands join the same agent list and use the same management menu.
  const agentNote = (text) => ($("agent-note").textContent = text);
  async function addAgent(name, command, args) {
    if (customAgents.some((a) => a.command === command && a.args === args)) {
      agentNote(`${name} is already connected.`);
      return false;
    }
    let id = name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "agent";
    while (customAgents.some((a) => a.id === id)) id += "-2";
    customAgents.push({ id, name, command, args });
    agentNote("");
    const saved = await saveCustomAgents();
    renderAgentPresets();
    if (saved) agentNote(`${name} added. Right-click its pill for setup or to disconnect.`);
    return saved;
  }
  $("agent-presets").addEventListener("click", (e) => {
    const b = e.target.closest("button");
    if (!b || b.disabled) return;
    if (b.dataset.builtin) void changeBuiltins([...(settings.connectedBuiltins || []), b.dataset.builtin]);
    else void addAgent(b.textContent.trim(), b.dataset.cmd, b.dataset.args);
  });
  $("custom-agent-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const name = $("new-agent-name").value.trim();
    const command = $("new-agent-cmd").value.trim();
    const args = $("new-agent-args").value.trim();
    if (!name || !command) return agentNote("Add a name and a command");
    const submit = $("btn-add-agent");
    submit.disabled = true;
    if (await addAgent(name, command, args)) {
      for (const f of ["new-agent-name", "new-agent-cmd", "new-agent-args"]) $(f).value = "";
    }
    submit.disabled = false;
  });
  // your agents apply straight away (like bubbles and projects): they're in the chat at once
  async function saveCustomAgents() {
    if (!(await saveSettings({ customAgents: customAgents.map((a) => ({ ...a })) }))) {
      customAgents = (settings.customAgents || []).map((a) => ({ ...a }));
      renderAgentPresets();
      return false;
    }
    await refreshConnectedAgents();
    return true;
  }
  let changingBuiltins = false;
  async function changeBuiltins(connectedBuiltins) {
    if (changingBuiltins) return;
    changingBuiltins = true;
    try {
      if (!await saveSettings({ connectedBuiltins })) return;
      await refreshConnectedAgents();
      renderAgentPresets();
    } finally {
      changingBuiltins = false;
    }
  }
  async function refreshConnectedAgents() {
    try {
      agents = await invoke("get_agents");
      if (!agents.some(a => a.id === sel.agent)) {
        const next = agents.find(a => a.available)?.id || "";
        if (next !== sel.agent) {
          sel = { ...sel, agent: next, conversation: "" };
          await applySelection();
          void loadConversations();
        }
      }
      renderAgents();
      showAgentPaths();
      updateNote();
    } catch (e) {
      showNote(String(e), 5000);
    }
  }
  // Settings' switches, and the setting each one is
  const SWITCHES = [
    ["set-wander", "wander"],
    ["set-mouse-summon", "mouseSummon"],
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
    for (const [id, key] of SWITCHES) $(id).checked = settings[key];
    renderSummonShortcut();
    $("set-speed").value = settings.speed;
    fill($("set-speed"));
    setSize(settings.catScale);
    refreshSettingsLibraryLink();
    showTheme();
  }
  const summonButton = $("summon-shortcut"), summonReset = $("summon-shortcut-reset"), summonHint = $("summon-hint");
  const defaultSummon = "Ctrl+Alt+L";
  let recordingSummon = false, savingSummon = false;
  function renderSummonShortcut() {
    summonButton.textContent = recordingSummon ? "Press Shortcut…" : settings.summonHotkey || defaultSummon;
    summonButton.setAttribute("aria-pressed", String(recordingSummon));
    summonReset.disabled = savingSummon || (settings.summonHotkey || defaultSummon) === defaultSummon;
    summonButton.disabled = savingSummon;
  }
  async function setSummonShortcut(chord) {
    recordingSummon = false;
    savingSummon = true;
    renderSummonShortcut();
    const saved = await saveSettings({ summonHotkey: chord });
    savingSummon = false;
    renderSummonShortcut();
    summonHint.hidden = saved;
    summonHint.textContent = saved ? "" : "Shortcut unchanged. Try a different combination.";
  }
  function cancelSummonRecording() {
    if (!recordingSummon) return;
    recordingSummon = false;
    summonHint.hidden = true;
    summonHint.textContent = "";
    renderSummonShortcut();
  }
  summonButton.addEventListener("click", () => {
    recordingSummon = true;
    summonHint.hidden = false;
    summonHint.textContent = "Press a shortcut with Ctrl or Alt. Esc cancels.";
    renderSummonShortcut();
  });
  summonButton.addEventListener("blur", cancelSummonRecording);
  summonButton.addEventListener("keydown", (e) => {
    if (!recordingSummon || e.key === "Tab") return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") return cancelSummonRecording();
    const key = e.code.match(/^Key([A-Z])$/)?.[1] || e.code.match(/^Digit([0-9])$/)?.[1] || e.code.match(/^F([1-9]|1[0-2])$/)?.[0];
    if (!e.repeat && !e.metaKey && (e.ctrlKey || e.altKey) && key) {
      void setSummonShortcut([e.ctrlKey && "Ctrl", e.altKey && "Alt", e.shiftKey && "Shift", key].filter(Boolean).join("+"));
    }
  });
  summonReset.addEventListener("click", () => void setSummonShortcut(defaultSummon));
  function showAgentSettings() {
    customAgents = (settings.customAgents || []).map((a) => ({ ...a }));
    $("set-idle").value = settings.idleMinutes ?? "";
    $("set-claude-path").value = settings.claudePath || "";
    $("set-pi-path").value = settings.piPath || "";
    showAgentPaths();
    renderAgentPresets();
  }
  function showAgentPaths() {
    const a = agents.find((x) => x.id === "claude");
    const p = agents.find((x) => x.id === "pi");
    // a location only shows when Luna couldn't find the program (or you set one yourself)
    $("claude-path-row").hidden = !a || (!!a.path && !settings.claudePath);
    $("pi-path-row").hidden = !p || (!!p.path && !settings.piPath);
  }
  function showVersionSection() {
    showAccounts(null); // (the version is on the main Settings page)
    const body = $("settings-body");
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
    // (you signed in, in your browser: back to where you did)
    const next = toVersion ? null : accountsNext;
    accountsNext = null;
    if (next) await readyAccounts();
    if (request !== panelRequest) return;
    showAccounts(next);
    if (info) showVersion(info);
    else if (!toVersion) version.then((value) => {
      if (value && request === panelRequest) showVersion(value);
    });
    els.settings.hidden = false;
    retarget();
    sayAccountsNote();
  }
  function refreshSettingsLibraryLink() {
    // At capacity the dotted + is gone, but archive, restore and delete still need a home.
    $("settings-widget-library").hidden = (settings.shortcuts || shortcuts).length < maxShortcuts();
  }
  $("settings-widget-library").addEventListener("click", () => void pageTransition(() => {
    if (els.settings.hidden) return;
    libraryFromSettings = true;
    resumeTools = null;
    els.settings.hidden = els.settings.inert = true;
    bubbleEl.classList.add("solo");
    newWidget.openTools();
    setLibrary(true);
    renderShortcuts(true);
    watchDownloads();
  }));
  // ---------- Settings → Accounts ----------
  // Everything you connected, in one place: your accounts at Google and Microsoft, and the
  // websites widgets use. You connect in the widget that needs it, or here.
  let accountsPage = null; // "list" or "account" (what widgets may do with one)
  let managed = null;      // that account's id
  let accounts = null;     // what Luna says about them ({ offered: false }: this Luna has none)
  let connecting = null;   // { provider, key }: the sign-in waiting in your browser, and who asked
  let accountsNext = null, accountsNote = ""; // the page Settings opens on next, and what it says
  let widgetSignInNext = null; // choose access after identity-only sign-in, also when the browser took focus
  const PROVIDERS = { google: "Google", microsoft: "Microsoft" };
  const HERE = "settings"; // (who asked, when it isn't a widget)
  // The services this Luna can sign in to (one built without a registration there can't).
  const canAdd = (id) => !!accounts?.providers?.find((p) => p.id === id)?.ready;
  // What you let Luna do with an account: nothing, until you turn it on. Luna says which things
  // there are (accounts/permissions.rs), so a new one gets its switch here by itself.
  const permissions = (provider) => (accounts?.permissions || []).filter((p) => p.providers.includes(provider));
  const lets = (a, id) => !!a?.may?.includes(id);
  const accountOf = (id) => accounts?.accounts?.find((a) => a.id === id);
  const loadAccounts = async () => (accounts = await invoke("accounts_status").catch(() => accounts) || { offered: false });
  // Each website you let widgets use, and those widgets (by id).
  function connectedSites() {
    const sites = new Map();
    for (const [id, origin] of Object.entries(settings.widgetSites || {})) sites.set(origin, [...(sites.get(origin) || []), id]);
    return sites;
  }
  function showAccounts(which) {
    accountsPage = which || null;
    $("accounts-page").hidden = !which;
    $("settings-body").hidden = !!which;
    $("settings-title").textContent = which === "list" ? "Accounts" : which === "account" ? "Permissions" : "Settings";
    $("accounts-page").replaceChildren();
    if (which === "list") renderAccounts();
    if (which === "account") renderAccount();
    $("accounts-page").scrollTop = 0;
  }
  // One line: a name, a few words under it, and its buttons.
  function accountRow(name, words, ...actions) {
    const row = el("div", "item account-row"), label = el("span", "bubble-name");
    label.append(el("span", "", name), el("small", "", words));
    row.append(label, ...actions);
    return row;
  }
  const named = (b, label) => { b.setAttribute("aria-label", label); return b; };
  const widgetName = (id) => { const b = bubbleOf(id); return b ? nameOf(b) : kindOf(id)?.name || id; };
  const say = (title, words) => { const p = el("p", "widget-empty"); p.append(el("strong", "", title), words); return p; };
  const actionRow = (...all) => { const row = el("div", "widget-actions account-actions"); row.append(...all); return row; };
  const usesAccounts = (k) => k?.caps?.connect?.way === "account";

  function renderAccounts(focus = "") {
    const parts = [], connected = el("div", "group"), sites = connectedSites(), mine = accounts?.accounts || [];
    if (connecting?.key === HERE) parts.push(...waitingFor(connecting.provider));
    for (const a of mine) {
      const users = (a.widgets || []).map((w) => shortcuts.concat(archivedShortcuts).find((sc) => sc.kind === w.kind && sc.target === w.target)).filter(Boolean).map(nameOf);
      const email = a.email || "Unknown account";
      const can = permissions(a.provider).filter((p) => lets(a, p.id)).map((p) => p.name);
      const manage = named(button("Manage", a.signedIn && !can.length ? "btn tiny primary" : "btn tiny", () => { managed = a.id; openAccounts("account"); }), `Manage ${email}`);
      manage.dataset.account = a.id;
      connected.append(accountRow(email, `${PROVIDERS[a.provider]}${a.signedIn ? "" : " · Signed out"} · ${can.length ? can.join(", ") : "Nothing allowed yet"}${users.length ? ` · Used by ${users.join(", ")}` : ""}`,
        ...(a.signedIn ? [] : [named(button("Sign In", "btn tiny primary", () => connectAccount(a.provider, HERE, { id: a.id })), `Sign in to ${email}`)]), manage));
    }
    for (const [origin, ids] of sites) {
      const host = origin.replace(/^https:\/\//, "");
      const said = ids.map((id) => kindOf(id)?.signedIn).filter((v) => typeof v === "boolean");
      const signedIn = said.includes(false) ? false : said.length ? true : null;
      const off = named(button("Disconnect", "btn tiny", async () => {
        off.disabled = true;
        try {
          for (const id of ids) await allowSite(id, null);
          showNote(`Disconnected from ${host}. You may still be signed in on the website itself.`, 6000);
        } catch (e) { showNote(`Couldn't disconnect it: ${e}`); }
        if (accountsPage === "list") renderAccounts("back");
      }), `Disconnect ${host}`);
      const opener = signedIn === false && shortcuts.find((sc) => ids.includes(sc.kind) && kindOf(sc.kind)?.signedIn === false);
      connected.append(accountRow(host, `${signInWords(signedIn)} · Used by ${ids.map(widgetName).join(", ")}`,
        ...(opener ? [named(button("Sign In", "btn tiny primary", () => showWidget(opener, true)), `Sign in to ${host}`)] : []), off));
    }
    if (connected.childElementCount) parts.push(el("p", "group-title", "Connected"), connected);
    // Widgets that wait for you: each asks in its own page.
    const used = new Set(mine.flatMap((a) => (a.widgets || []).map((w) => JSON.stringify([w.kind, w.target]))));
    const waiting = shortcuts.filter((sc) => {
      const k = kindOf(sc.kind);
      return (k?.caps?.site && !siteAllowed(k)) || (accounts?.offered && usesAccounts(k) && k.caps.connect.services.some(canAdd) && !used.has(JSON.stringify([sc.kind, sc.target])));
    });
    if (waiting.length) {
      const group = el("div", "group");
      for (const sc of waiting) {
        const caps = kindOf(sc.kind).caps;
        group.append(accountRow(nameOf(sc), `Needs ${caps.site || `your ${caps.connect.services.filter(canAdd).map((s) => PROVIDERS[s]).join(" or ")} account`}`,
          named(button("Connect…", "btn tiny primary", () => showWidget(sc)), `Connect ${nameOf(sc)}`)));
      }
      parts.push(el("p", "group-title", "Not Connected Yet"), group);
    }
    if (!connected.childElementCount && !connecting) parts.unshift(say("Nothing is connected", accounts?.offered && Object.keys(PROVIDERS).some(canAdd)
      ? "Luna doesn’t need an account. Connect one here or from the widget that needs it."
      : "Luna doesn’t need an account. Some widgets work with a website you sign in to. Open the widget and it asks you to connect. After that, you can see it here."));
    const adds = accounts?.offered ? Object.entries(PROVIDERS).filter(([id]) => canAdd(id)) : [];
    if (adds.length) {
      const add = el("div", "group");
      parts.push(el("p", "group-title", "Add an Account"));
      if (!accounts.protected) parts.push(el("p", "group-note", "Luna can’t keep her agents away from your accounts on this computer, so she won’t connect any."));
      else {
        for (const [id, name] of adds) {
          const b = button(`Add ${name} Account`, "item item-action", () => connectAccount(id, HERE));
          b.dataset.account = `add:${id}`;
          b.disabled = !!connecting;
          add.append(b);
        }
        parts.push(add, el("p", "group-note", "For any other website, open the widget made for it and choose Connect."));
      }
    }
    $("accounts-page").replaceChildren(...parts);
    if (focus === "back") $("btn-settings-close").focus({ preventScroll: true });
    else if (focus) $("accounts-page").querySelector(`[data-account="${focus}"]`)?.focus({ preventScroll: true });
    retarget();
  }

  // One account: a switch for each thing Luna may do with it, under its service. Nothing changes
  // until Save, so several are one visit to the browser.
  function renderAccount() {
    const a = accountOf(managed);
    if (!a) return showAccounts("list");
    if (connecting?.key === HERE) return void ($("accounts-page").replaceChildren(...waitingFor(connecting.provider, connecting.more)), retarget());
    const email = a.email || "Unknown account", all = permissions(a.provider), on = new Set(a.may), boxes = new Map(), parts = [];
    const problem = el("p", "group-note"), save = button("Save", "btn primary", () => permit(a, [...on], HERE));
    const parent = (id) => all.find((p) => p.id === id)?.needs;
    const draw = () => {
      for (const [id, box] of boxes) box.checked = on.has(id);
      const changed = all.some((p) => on.has(p.id) !== lets(a, p.id));
      save.disabled = !changed || !!connecting;
      problem.textContent = [...on].some((id) => !a.holds.includes(id)) ? `${PROVIDERS[a.provider]} asks you to confirm in your browser.` : "";
    };
    parts.push(say(email, a.signedIn ? "Widgets can only ask for what you turn on here. Choose what each widget may do in its own settings." : "Signed out. Sign in to change this."));
    for (const service of new Set(all.map((p) => p.service))) {
      const group = el("div", "group");
      for (const p of all.filter((p) => p.service === service)) {
        const row = el("label", "item account-row"), box = el("input", "toggle"), label = el("span", "bubble-name");
        box.type = "checkbox";
        box.disabled = !a.signedIn;
        box.setAttribute("aria-label", p.name);
        box.addEventListener("change", () => {
          // (one that needs another brings it along; without that other one it goes too)
          if (box.checked) for (let id = p.id; id; id = parent(id)) on.add(id);
          else {
            on.delete(p.id);
            for (let left = -1; left !== on.size;) { left = on.size; for (const id of [...on]) if (parent(id) && !on.has(parent(id))) on.delete(id); }
          }
          draw();
        });
        boxes.set(p.id, box);
        label.append(el("span", "", p.name), el("small", "", p.words));
        row.append(label, box);
        group.append(row);
      }
      parts.push(el("p", "group-title", service), group);
    }
    const off = named(button("Remove From Luna", "btn", async () => {
      off.disabled = true;
      await removeAccount(a);
      if (accountsPage === "account") backFromSettings();
    }), `Remove ${email} from Luna`);
    parts.push(problem, actionRow(off, a.signedIn ? save : button("Sign In", "btn primary", () => connectAccount(a.provider, HERE, { id: a.id }))));
    draw();
    $("accounts-page").replaceChildren(...parts);
    retarget();
  }
  // Out of Luna completely: its sign-in, and what every widget may do with it.
  async function removeAccount({ id, email, provider }) {
    const who = email || "Unknown account";
    let words, ms = 9000;
    try {
      const { told } = await invoke("accounts_disconnect", { id });
      words = `Removed ${who} from Luna.`;
      if (told) ms = 4000;
      else words += provider === "microsoft" ? " Microsoft still lists Luna under your account’s app permissions; you can remove it there."
        : " Google couldn’t be told; you can remove Luna in your Google Account too.";
    } catch (e) { words = `Couldn't remove it: ${e}`; }
    await loadAccounts();
    showNote(words, ms);
  }
  // Allow exactly `may` (ids) for an account. Only something the provider hasn't given yet needs
  // the browser.
  async function permit(a, may, key, more = {}) {
    if (may.some((id) => !a.holds.includes(id))) return connectAccount(a.provider, key, { ...more, id: a.id, may });
    let problem = "";
    try { await invoke("accounts_permit", { id: a.id, may, widget: more.widget || null }); } catch (e) { problem = String(e); }
    await loadAccounts();
    if (key === HERE) { if (accountsPage === "account") renderAccount(); } else if (accountWidgetKey() === key) await reopenAccountWidget();
    showNote(problem || "Saved.", problem ? 9000 : 2500);
  }

  // While you sign in, in your own browser.
  function waitingFor(provider, more = false) {
    return [say(more ? `Confirm it with ${PROVIDERS[provider]} in your browser` : `Sign in to ${PROVIDERS[provider]} in your browser`, more ? "Nothing changes until you say yes there. Luna comes back by herself." : "Luna comes back by herself when you’re done. She never sees your password."),
      actionRow(button("Cancel", "btn", () => void invoke("accounts_cancel").catch((e) => showNote(String(e)))))];
  }
  // Sign in to one more account, or (`id`) again to one. `key`: who asked, HERE or a widget's;
  // `widget`: allow the account for it. `may`: not signing in, but allowing this.
  async function connectAccount(provider, key, { id = null, may = null, widget: who = null, back = null } = {}) {
    if (connecting) return showNote("Finish or cancel the other sign-in first.");
    if (!accounts?.offered) await loadAccounts();
    connecting = { provider, key, more: !!may };
    const redraw = () => {
      if (key !== HERE) return renderAccountWidget();
      if (els.settings.hidden) return;
      if (accountsPage === "list") renderAccounts();
      if (accountsPage === "account") renderAccount();
    };
    redraw();
    let problem = "";
    let made = null;
    try { made = may ? await invoke("accounts_permit", { id, may, widget: who }) : await invoke("accounts_connect", { provider, id }); } catch (e) { problem = String(e); }
    connecting = null;
    await loadAccounts();
    // A new account can't do anything yet, so its switches are next.
    const next = key === HERE && !problem && !id ? "account" : may && key === HERE ? "account" : "list";
    if (next === "account") managed = id || made;
    if (key !== HERE && !problem && !id && made) widgetSignInNext = { key, id: made };
    const onScreen = shown && !closing && (key === HERE ? !els.settings.hidden : accountWidgetKey() === key && widgetPrefs.hidden);
    if (problem === "Sign-in was cancelled.") return void (onScreen && redraw());
    const note = problem || (may ? "Saved." : key === HERE && !id ? "Connected. No widgets have access yet." : "Connected.");
    if (onScreen) {
      // (you may have gone back to Settings meanwhile: Luna won't open it again over itself)
      if (key !== HERE) await reopenAccountWidget(); else if (accountsPage && accountsPage === next) redraw(); else openAccounts(next);
      return showNote(note, problem ? 9000 : 3500);
    }
    // You were in your browser: Luna comes back to where you started.
    accountsNote = note;
    if (back) back();
    else {
      accountsNext = next;
      invoke("show_accounts").catch(() => { accountsNext = null; accountsNote = ""; });
    }
  }
  function sayAccountsNote() {
    if (accountsNote) showNote(accountsNote, /^(Connected|Saved)\./.test(accountsNote) ? 3500 : 9000);
    accountsNote = "";
  }

  // ---------- Private widgets: Luna owns access and confirms writes ----------
  let privateOpen = false, privateTurn = Promise.resolve(), mailReview = null;
  const privateCall = (command, args) => {
    const done = privateTurn.then(() => invoke(command, args));
    privateTurn = done.catch(() => {});
    return done;
  };
  function leaveMail() {
    mailReview?.finish(false);
    if (!privateOpen) return;
    privateOpen = false;
    if (widget?.info.private) {
      widget.frame?.remove();
      widget.frame = null;
    }
    const fading = pageMotion?.finished.catch(() => {});
    privateTurn = privateTurn.then(() => fading).then(() => new Promise((r) => setTimeout(r, 100)));
    privateCall("accounts_put_away").catch(() => showNote("Luna’s agents are still paused. Reopen Luna to clear the private view.", 6000));
  }
  const accountWidgetKey = (w = widget) => w?.info.private ? JSON.stringify([w.info.widget.id, w.info.target]) : null;
  const askingWidget = (w, may = []) => ({ kind: w.info.widget.id, target: w.info.target, code: w.access.code, may });
  async function reopenAccountWidget() {
    const w = widget;
    if (w?.info.private) await openWidget(w.index, false, panelRequest, { widget: w.info });
  }
  const forWidget = (w, may) => ({ widget: askingWidget(w, may), back: () => showWidget({ kind: w.info.widget.id, target: w.info.target }) });
  function widgetGrantForm(w, account, back, review = false) {
    const c = w.info.connect, all = permissions(account.provider).filter((p) => c.uses.includes(p.id));
    const on = new Set(review ? account.previousMay.filter((id) => all.some((p) => p.id === id)) : account.may), boxes = new Map();
    const form = el("div", "group");
    const save = button("Save Access", "btn primary", async () => {
      if (widget !== w || !shown || closing) return;
      save.disabled = true;
      const may = [...on], key = accountWidgetKey(w);
      const a = accountOf(account.id);
      try {
        if (may.some((id) => !a?.may.includes(id))) {
          const cap = [...new Set([...(a?.may || []), ...may])];
          return await permit(a || { ...account, holds: [] }, cap, key, forWidget(w, may));
        }
        await invoke("accounts_widget_use", { widget: askingWidget(w, may), id: account.id });
        await loadAccounts();
        if (widget === w && shown && !closing) await reopenAccountWidget();
      } catch (error) {
        showNote(String(error), 6000);
        save.disabled = false;
      }
    });
    const parent = (id) => all.find((p) => p.id === id)?.needs;
    const sync = () => {
      for (const [id, box] of boxes) box.checked = on.has(id);
      save.disabled = !on.size && !account.may.length;
    };
    for (const p of all) {
      const box = el("input", "toggle"), row = el("label", "item account-row"), label = el("span", "bubble-name");
      box.type = "checkbox";
      box.setAttribute("aria-label", p.name);
      label.append(el("span", "", p.name), el("small", "", p.words));
      row.append(label, box);
      boxes.set(p.id, box);
      box.addEventListener("change", () => {
        if (box.checked) for (let id = p.id; id; id = parent(id)) on.add(id);
        else {
          on.delete(p.id);
          for (let count = -1; count !== on.size;) {
            count = on.size;
            for (const id of [...on]) if (parent(id) && !on.has(parent(id))) on.delete(id);
          }
        }
        sync();
      });
      form.append(row);
    }
    sync();
    const name = w.info.name || "this widget";
    const words = review ? `This widget changed. Keep using this account by reviewing what ${name} may do.` : `Choose what ${name} may do with this account.`;
    widgetBody.replaceChildren(say(account.email, words), form,
      actionRow(button(review ? "Use another account" : "Back", "btn", back), save));
    boxes.values().next().value?.focus({ preventScroll: true });
    retarget();
  }
  const editWidgetAccess = (w, a) => widgetGrantForm(w, a, () => accountBack(w), !a.may.length && !!a.previousMay?.length);
  // Widget Settings is where a widget's accounts are; before it has one, its own page asks.
  const accountBack = (w) => {
    w.fromSettings = w.access?.accounts.some((a) => a.may.length);
    return w.fromSettings ? openWidgetPrefs() : renderAccountWidget(w);
  };
  // One step further in, from Widget Settings: `draw` fills the widget's place, its page put away.
  async function accountPage(w, draw) {
    if (widget !== w || !w.info.private) return;
    const request = ++panelRequest;
    await pageTransition(async () => {
      await openWidget(w.index, false, request, { widget: w.info }, true);
      if (request !== panelRequest || !widget?.info.private) return;
      widget.fromSettings = true; // (so Back at the top goes there, too)
      await draw(widget);
    });
  }
  // What the widget may do, in the words of its switches.
  const mayWords = (a, may = a.may) => permissions(a.provider).filter((p) => may.includes(p.id)).map((p) => p.name).join(" · ");
  // Its code isn't what you allowed (changed in a chat, say). Updating it from the Library is a yes of its own.
  function renderChangedWidget(w, a) {
    const name = w.info.name || "This widget";
    const keep = button("Keep Access", "btn primary", async () => {
      keep.disabled = true;
      try {
        await invoke("accounts_widget_use", { widget: askingWidget(w, a.previousMay), id: a.id });
        await loadAccounts();
        if (widget === w && shown && !closing) await reopenAccountWidget();
      } catch (error) { showNote(String(error), 6000); keep.disabled = false; }
    });
    widgetBody.replaceChildren(say(`${name} changed`, `Let it go on using ${a.email}? ${mayWords(a, a.previousMay)}.`),
      actionRow(button("Review…", "btn", () => editWidgetAccess(w, a)), keep));
    keep.focus({ preventScroll: true });
    retarget();
  }
  function renderAccountWidget(w = widget) {
    if (!w?.info.private || !w.access || w.frame) return;
    const key = accountWidgetKey(w), name = w.info.name || "This widget", c = w.info.connect;
    if (connecting?.key === key) return void (widgetBody.replaceChildren(...waitingFor(connecting.provider, connecting.more)), retarget());
    if (w.access.error) return void (widgetBody.replaceChildren(say(`${name} can’t connect`, w.access.error)), retarget());
    if (!w.access.accounts.length && !c.services.some(canAdd)) return void (widgetBody.replaceChildren(say(`${name} can’t connect`, `This Luna was built without ${c.services.map((s) => PROVIDERS[s]).join(" or ")} sign-in.`)), retarget());
    const actions = actionRow(...w.access.accounts.map((a) => button(`${a.may.length ? "Manage" : "Use"} ${a.email}`, "btn", () => editWidgetAccess(w, a))),
      ...c.services.filter(canAdd).map((provider) => button(`Add ${PROVIDERS[provider]} Account`, w.access.accounts.length ? "btn" : "btn primary",
        () => connectAccount(provider, key, { back: forWidget(w, []).back }))));
    actions.classList.add("stack");
    widgetBody.replaceChildren(say(`Connect ${name}`, `${w.access.changed ? "This widget changed. Choose access again. " : ""}${c.why || "Choose an account to get started."}`), actions);
    retarget();
  }

  // Opening the widget is asking for what it shows, so that starts at once, while its page loads.
  // (Only when it can show one thing: with more, its page says what it wants first.)
  function readAhead(w) {
    const may = new Set(w.access.accounts.flatMap((a) => a.may));
    const mail = [...may].some((id) => id.startsWith("mail.")), calendar = w.access.accounts.some((a) => seesCalendar(a) && a.calendars?.length);
    const tasks = w.access.accounts.some((a) => seesTasks(a) && a.taskLists?.length);
    const ops = [mail && "mail", calendar && "calendar", tasks && "tasks"].filter(Boolean);
    if (ops.length !== 1 || !privateShowing(w)) return;
    const [op] = ops, answer = readFor(w, op);
    answer.catch(() => {}); // (its page hears of it, if it gets to ask)
    w.ahead = { op, answer };
  }
  const PRIVATE_READS = { mail: "widget_mail", calendar: "widget_calendar", tasks: "widget_tasks" };
  // What a page may ask to see of each, besides what's there at first.
  const PRIVATE_VIEWS = { mail: ["folder", "search", "pages", "account"], calendar: ["from", "to"], tasks: [] };
  const readFor = (w, op, refresh = false, visible = false, view = {}) => privateRead(PRIVATE_READS[op], { ...view, widget: askingWidget(w), refresh, visible }, () => privateShowing(w));
  // What a page may do right after you click in it. Each is checked again where it's done.
  const PRIVATE_ACTS = {
    "mail-action": (w, data) => widgetMailAction(w, data),
    "mail-open": (w, { account, id }) => privateCall("widget_mail_open", { widget: askingWidget(w), account, id })
      .then((value) => { if (!privateShowing(w) || !privateOpen) throw "The widget is put away."; return value; }),
    "mail-mark": (w, { account, id, mark }) => privateCall("widget_mail_mark", { widget: askingWidget(w), account, id, mark }),
    "mail-attach": (w) => pickMailFiles(w),
    "task-change": (w, { account, list, change }) => privateCall("widget_task_change", { widget: askingWidget(w), account, list, change }),
    "event-change": (w, { account, calendar, change }) => privateCall("widget_event_change", { widget: askingWidget(w), account, calendar, change }),
  };
  // Windows' own file window is outside the bubble, like the right-click menu: using it isn't leaving.
  async function pickMailFiles(w) {
    if (pickingFiles) throw "Choose your files first.";
    pickingFiles = true;
    try { return await invoke("widget_mail_attach", { widget: askingWidget(w) }); }
    finally { setTimeout(() => { pickingFiles = false; }, 300); }
  }

  // A widget sees only the calendars and task lists you choose here: the list is Luna's, and the
  // widget's page isn't there yet (or not any more).
  const seesCalendar = (a) => a.may.includes("calendar.see");
  const seesTasks = (a) => a.may.includes("tasks.see");
  const CALENDAR_PICKER = { name: "Calendars", short: "Calendars", choices: "calendars", read: "widget_calendars", save: "widget_calendar_use", key: "calendars", empty: "has no calendar of its own" };
  const TASK_PICKER = { name: "Task Lists", short: "Lists", choices: "task lists", read: "widget_task_lists", save: "widget_task_list_use", key: "lists", empty: "has no task lists" };
  const chooseCalendar = (w, a) => chooseResource(w, a, CALENDAR_PICKER);
  async function chooseResource(w, a, picker) {
    leaveMail();
    const back = button("Back", "btn", () => { leaveMail(); void accountBack(w); });
    const head = (words) => say(`Choose ${picker.name}`, words), page = el("div");
    widgetBody.replaceChildren(page);
    const draw = (...parts) => { page.replaceChildren(...parts); retarget(); };
    const here = () => w === widget && page.isConnected && shown && !closing && widgetPrefs.hidden && !els.widget.hidden;
    draw(head(`Loading your ${picker.choices}…`), actionRow(back));
    back.focus({ preventScroll: true });
    let list;
    try { list = await privateRead(picker.read, { widget: askingWidget(w), id: a.id }, here); }
    catch (e) {
      if (here()) draw(head(String(e)), actionRow(back, button("Try Again", "btn primary", () => void chooseResource(w, a, picker))));
      return;
    }
    const group = el("div", "group");
    if (list.length) {
      const on = new Set(list.filter((c) => c.chosen).map((c) => c.id));
      const save = button(`Use These ${picker.short}`, "btn primary", async () => {
        save.disabled = true;
        try {
          await invoke(picker.save, { widget: askingWidget(w), id: a.id, [picker.key]: list.map((c) => c.id).filter((id) => on.has(id)) });
          if (here()) await reopenAccountWidget();
        } catch (e) {
          showNote(String(e), 6000);
          save.disabled = !on.size;
        }
      });
      save.disabled = !on.size;
      for (const c of list) {
        const row = el("label", "item account-row"), box = el("input", "toggle");
        box.type = "checkbox";
        box.checked = on.has(c.id);
        box.setAttribute("aria-label", c.title);
        box.addEventListener("change", () => {
          if (box.checked) on.add(c.id); else on.delete(c.id);
          save.disabled = !on.size;
        });
        row.append(el("span", "bubble-name", c.title), box);
        group.append(row);
      }
      draw(head(`${w.info.name || "This widget"} uses only the ${picker.short.toLowerCase()} you turn on.`), group, actionRow(back, save));
      group.querySelector("input").focus({ preventScroll: true });
      return;
    }
    draw(head(`${a.email} ${picker.empty}.`), actionRow(back));
  }

  const privateShowing = (w) => w === widget && w.info.private && w.frame?.isConnected && shown && !closing && widgetPrefs.hidden && !els.widget.hidden;
  // Something private is about to be on screen, for as long as `showing`: agents pause meanwhile.
  async function privateRead(command, args, showing) {
    if (!showing()) throw "Open the widget first.";
    const before = privateOpen;
    privateOpen = true;
    try {
      const got = await privateCall(command, args);
      if (!showing() || !privateOpen) throw "The widget is put away.";
      return got;
    } catch (e) {
      if (!before && showing()) privateOpen = false;
      throw e;
    }
  }
  function reviewMail(w, details) {
    return new Promise((resolve) => {
      const dialog = el("dialog", "account-review"), unsure = details.before === "unknown";
      const send = details.do === "send", none = "(No subject)";
      const day = (s) => new Date(s).toLocaleString([], { weekday: "short", year: "numeric", month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
      const size = (n) => n >= 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1000))} KB`;
      // What Luna asks, what about, and the button that does it.
      const [asks, about, does] = {
        send: () => [details.forward ? "Forward this email?" : "Send this email?",
          [["To", details.to], ["Cc", details.cc], ["Bcc", details.bcc], ["Subject", details.subject || none], ["Files", details.files?.join(", ")]], "Send Email"],
        delete: () => ["Move this email to Trash?", [["From", details.sender], ["Subject", details.subject || none]], "Move to Trash"],
        "save-file": () => ["Save this file to Downloads?", [["File", details.file], ["Size", size(details.size)], ["From", details.sender]], "Save File"],
        "delete-task": () => ["Delete this task?", [["Task", details.task], ["List", details.list]], "Delete Task"],
        "delete-list": () => ["Delete this list and all its tasks?", [["List", details.list]], "Delete List"],
        "delete-event": () => [details.series ? "Delete every event of this series?" : "Delete this event?",
          [["Event", details.event], ["When", details.allDay ? details.start : day(details.start)], ["Calendar", details.calendar]], details.series ? "Delete All" : "Delete Event"],
      }[details.do]();
      const notes = {
        "save-file": "Other programs on this computer, and Luna’s agents, can read what’s in Downloads. Only open files you expected.",
        "delete-event": details.guests ? `${details.guests === 1 ? "One guest was" : `${details.guests} guests were`} invited. Google won’t email them about this.` : "",
        send: details.forward ? "The email you’re forwarding is included below your message." : "",
      }[details.do];
      const heading = el("h2", "", unsure ? "Check Sent first" : asks);
      heading.id = "mail-review-title";
      dialog.setAttribute("aria-labelledby", heading.id);
      const info = el("dl");
      for (const [name, value] of [["Account", details.account], ...about]) if (value) info.append(el("dt", "", name), el("dd", "", value));
      const cancel = button("Cancel", "btn", () => finish(false));
      const yes = button(unsure ? "Try Sending Again" : does, "btn primary", () => finish(true));
      const check = el("input");
      check.type = "checkbox";
      const checked = el("label", "account-review-check");
      checked.append(check, " I checked Sent and didn’t find this email.");
      yes.disabled = unsure;
      check.addEventListener("change", () => { yes.disabled = !check.checked; });
      function finish(approved) {
        if (mailReview?.finish !== finish) return;
        mailReview = null;
        dialog.close();
        dialog.remove();
        resolve({ yes: approved && privateShowing(w), checkedSent: unsure && check.checked });
      }
      dialog.addEventListener("cancel", (e) => { e.preventDefault(); finish(false); });
      const bounds = widgetBody.getBoundingClientRect();
      dialog.style.left = `${bounds.left + bounds.width / 2}px`;
      dialog.style.top = `${bounds.top + bounds.height / 2}px`;
      dialog.style.maxWidth = `${Math.max(120, bounds.width - 16)}px`;
      dialog.style.maxHeight = `${Math.max(120, bounds.height - 16)}px`;
      els.widget.append(dialog);
      dialog.append(heading, info);
      if (send && details.text) dialog.append(el("pre", "account-review-body", details.text));
      if (notes) dialog.append(el("p", "", notes));
      if (unsure) dialog.append(el("p", "", `${({ google: "Gmail", microsoft: "Outlook" })[details.service] || "The provider"} didn’t confirm the last send. It may have gone out.`), checked);
      dialog.append(actionRow(cancel, yes));
      mailReview = { finish };
      dialog.showModal();
      if (!reduced.matches) dialog.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 160, easing: cssVar("--enter") });
      cancel.focus();
    });
  }
  let preparingMail = false;
  async function widgetMailAction(w, ask) {
    if (mailReview || preparingMail) throw "Finish the open confirmation first.";
    preparingMail = true;
    try {
      const details = await privateCall("widget_mail_ask", { widget: askingWidget(w), ask });
      const answer = privateShowing(w) && privateOpen ? await reviewMail(w, details) : { yes: false, checkedSent: false };
      return await privateCall("widget_mail_answer", { token: details.token, ...answer });
    } finally { preparingMail = false; }
  }

  function openAccounts(which) {
    void pageTransition(() => {
      if (els.settings.hidden) return;
      showAccounts(which);
      $("btn-settings-close").focus({ preventScroll: true });
      retarget();
    });
  }
  async function readyAccounts() {
    [kindsHere] = await Promise.all([invoke("list_kinds").then((k) => k || kindsHere, () => kindsHere), loadAccounts()]); // (names, and who's signed in)
    shortcuts = (settings.shortcuts || []).slice(0, maxShortcuts());
    archivedShortcuts = settings.archivedShortcuts || [];
  }
  $("settings-accounts").addEventListener("click", async () => { await readyAccounts(); openAccounts("list"); });
  function backFromSettings() {
    if (!accountsPage) return goBackToLuna();
    void pageTransition(() => {
      const from = accountsPage;
      showAccounts(from === "list" ? null : "list");
      const back = `[data-account="${managed}"]`;
      (from === "list" ? $("settings-accounts") : $("accounts-page").querySelector(back) || $("btn-settings-close")).focus({ preventScroll: true });
      retarget();
    });
  }
  function backToSettingsFromLibrary() {
    void pageTransition(() => {
      if (!libraryFromSettings) return;
      libraryFromSettings = false;
      setLibrary(false);
      newWidget.reset();
      els.settings.inert = false;
      els.settings.hidden = false;
      useSize("settings", "luna-settings");
      refreshSettingsLibraryLink();
      ($("settings-widget-library").hidden ? $("btn-settings-close") : $("settings-widget-library")).focus({ preventScroll: true });
      retarget();
    });
    return true;
  }
  // Finding your way with the keyboard (Tab, or arrows outside a text box) shows where the focus
  // is; the mouse, or opening the bubble again, hides it.
  const byKeys = (on) => document.documentElement.classList.toggle("by-keys", on);
  document.addEventListener("keydown", (e) => {
    const typing = e.target.matches?.('textarea, input:not([type="checkbox"], [type="radio"], [type="range"])');
    if (e.key === "Tab" || (!typing && /^(Arrow|Home|End|Page)/.test(e.key))) byKeys(true);
  }, true);
  document.addEventListener("pointerdown", () => byKeys(false), true);
  listen("bubble-show", () => byKeys(false));
  $("btn-settings-close").addEventListener("click", backFromSettings);
  // Esc is Back, everywhere: one step at a time toward Luna.
  document.addEventListener("keydown", (e) => {
    if (e.key !== "Escape") return;
    if (mailReview) { e.preventDefault(); return mailReview.finish(false); }
    if (!els.draft.hidden) return newWidget.back();
    if (preview) return closePreview();
    if (widgetChat && !pickerOpen()) return void leaveWidgetChat({ freshNew: true });
    if (!els.widget.hidden) return widgetBack();
    if (!els.settings.hidden) return backFromSettings();
    if (pickerOpen()) return backFromPicker();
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
    } else if (project) {
      await loadConversations();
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
  $("set-idle").addEventListener("change", async (e) => {
    const v = Math.min(240, Math.max(0, parseInt(e.target.value || "0", 10) || 0));
    e.target.value = v;
    if (v !== settings.idleMinutes && !await saveSettings({ idleMinutes: v })) showAgentSettings();
  });
  for (const [id, key] of [["set-claude-path", "claudePath"], ["set-pi-path", "piPath"]]) {
    $(id).addEventListener("change", async (e) => {
      const v = e.target.value.trim();
      e.target.value = v;
      if (v === (settings[key] || "")) return;
      if (!await saveSettings({ [key]: v })) return showAgentSettings();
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
  const MENU_EXIT_MS = 165, MENU_EXIT_EASE = "cubic-bezier(0.23, 0.65, 0.4, 1)";
  const DROPDOWN_EXIT_MS = 190;
  let openList = null, leavingList = null;
  // Reveal a row in its own scrollport, not in every ancestor. Sticky search/count
  // headers take up part of that scrollport even when the row's box is technically inside it.
  function revealOption(list, option, header) {
    if (!option || option.hidden) return;
    const bounds = list.getBoundingClientRect();
    const top = bounds.top + list.clientTop + (header?.offsetHeight || 0);
    const bottom = bounds.top + list.clientTop + list.clientHeight;
    const row = option.getBoundingClientRect();
    if (row.top < top) list.scrollTop += row.top - top;
    else if (row.bottom > bottom) list.scrollTop += row.bottom - bottom;
  }
  function closeList(focusBtn) {
    if (!openList) return;
    const { list, btn } = openList;
    openList = null;
    btn.setAttribute("aria-expanded", "false");
    if (focusBtn) btn.focus({ preventScroll: true });
    list.inert = true;
    if (reduced.matches || !list.offsetHeight) list.remove();
    else {
      // Start from what is painted, even if dismissed during the opening animation.
      const style = getComputedStyle(list);
      const up = list.classList.contains("up");
      const start = { opacity: style.opacity, transform: style.transform,
        clipPath: "inset(-32px -32px -32px -32px round 12px)" };
      for (const animation of list.getAnimations()) animation.cancel();
      const remove = () => {
        if (leavingList === list) leavingList = null;
        list.remove();
      };
      leavingList = list;
      // Draw the far edge in toward the opener while fading. The text isn't scaled
      // and the outgoing menu is already inert, so it never delays another click.
      list.animate([start, {
        opacity: +start.opacity * 0.58, offset: 0.47, transform: `translateY(${up ? 2 : -2}px)`,
        clipPath: up ? "inset(10% -24px -16px -24px round 12px)" : "inset(-16px -24px 10% -24px round 12px)",
      }, {
        opacity: 0, transform: `translateY(${up ? 6 : -6}px)`,
        clipPath: up ? "inset(95% -8px -6px -8px round 12px)" : "inset(-6px -8px 95% -8px round 12px)",
      }], { duration: DROPDOWN_EXIT_MS, easing: MENU_EXIT_EASE, fill: "both" }).finished.then(remove, remove);
    }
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
      leavingList?.remove(); // never stack an old visual over a newly opened menu
      leavingList = null;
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
      // of its own under "More matches" ({label, detail, title?, pick})
      let query = null, box = null;
      if (extra.search !== undefined && opts.length > extra.search) {
        box = document.createElement("label");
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
        const shown = () => opts.some((d) => !d.hidden);
        query.addEventListener("input", () => {
          const q = query.value.trim();
          const words = q.toLowerCase().split(/\s+/).filter(Boolean);
          // what was found for earlier words goes
          opts = opts.filter((d) => !d._pick);
          more.replaceChildren();
          for (const d of opts) {
            const label = d.querySelector(".opt-text > span");
            d.hidden = !!words.length && !words.every((w) => d.dataset.label.toLowerCase().includes(w));
            // the words you looked for stand out, here as everywhere
            if (label) label.replaceChildren(marked(d.dataset.label, words));
          }
          const looking = !!extra.more && !!words.length;
          // while it looks further, a quiet line says so (under whatever is here already)
          if (looking) more.append(Object.assign(document.createElement("div"), { className: "list-none", textContent: "Looking everywhere…" }));
          none.hidden = looking || shown();
          setActive(opts.findIndex((d) => !d.hidden));
          clearTimeout(moreTimer);
          const seq = ++moreSeq;
          if (!looking) return;
          moreTimer = setTimeout(async () => {
            const found = await extra.more(q, new Set(opts.map((d) => d.dataset.value))).catch(() => []);
            if (seq !== moreSeq || !openList || openList.list !== list) return; // typed on, or closed
            more.replaceChildren();
            if (found.length) {
              const g = document.createElement("div");
              g.className = "grp";
              g.textContent = "More matches";
              more.append(g);
              for (const r of found) {
                const d = document.createElement("div");
                d.className = "opt found-opt";
                d.setAttribute("role", "option");
                d.innerHTML = `${TICK}<span class="opt-text"><span></span><small></small></span>`;
                d.querySelector(".opt-text > span").append(r.label);
                d.querySelector("small").textContent = r.detail;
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
      revealOption(list, opts[active], box);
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
        if (e.key === "ArrowDown" || e.key === "ArrowUp") {
          step(e.key === "ArrowDown" ? 1 : -1);
          revealOption(list, opts[active], box);
        }
        else if (e.key === "Enter" || e.key === " ") opts[active] && choose(opts[active]);
        else if (e.key === "Escape" || e.key === "Tab") closeList(e.key === "Escape");
        else return;
        e.preventDefault();
        e.stopPropagation();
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
  document.addEventListener("scroll", (e) => {
    if (!openList || !e.target.contains(openList.btn)) return;
    // A scroll queued before opening can arrive late. Ignore it unless the anchor moved.
    const { btn, top, list } = openList;
    if (Math.abs(btn.getBoundingClientRect().top - top) > 1) closeList(list.contains(document.activeElement));
  }, true);
  document.addEventListener("pointerdown", (e) => {
    if (openList && !openList.list.contains(e.target) && !openList.btn.contains(e.target)) closeList();
  }, true);
  enhanceSelect(els.project, {
    onDelete: removeProject, deleteLabel: "Remove", deleteQuestion: "Remove from Luna?",
  });
  enhanceSelect(els.worktree);
  enhanceSelect(els.conversation, {
    search: 0, placeholder: "Search conversation titles", onDelete: deleteConversation,
    deleteQuestion: "Delete this conversation?", more: findEverywhere,
    onReselect: (id) => enterConversation({ ...sel, conversation: id }),
  });

  // ---------- widgets: the bubbles you added ----------
  // Each one is built from what it points at, never from which app it is: a site shows what
  // The host chooses a built-in player, a package view, or a local launch card.
  let widget = null;
  let widgetPoll = 0; // kept-file refresh for a mounted package widget
  const widgetAccount = $("btn-widget-account");
  function renderWidgetAccount() {
    widgetAccount.hidden = !(widget?.account && widget.info.site?.allowed && widget.info.label &&
      !widget.paused && widgetPrefs.hidden && !widgetBody.hidden);
  }
  widgetAccount.addEventListener("click", () => {
    if (shown && !closing && !widgetAccount.hidden && widget?.frame && !widget.paused) {
      tellKind(widget, { op: "site-account-click" });
    }
  });
  function renderWidgetReplyAttention() {
    const button = $("btn-widget-settings");
    const workspace = widget && (widgetShortcut(widget, shortcuts)?.workspace || widget.info.workspace);
    const unread = workspace ? openChats.filter(c => c.unread && workspaceIdOf(c.selection?.worktree) === workspace).length : 0;
    const detail = unread === 1 ? "1 unread reply" : `${unread} unread replies`;
    button.classList.toggle("attn", unread > 0);
    const label = unread ? `Widget Settings · ${detail}` : "Widget Settings";
    button.title = label;
    button.setAttribute("aria-label", label);
    const status = $("widget-chat-status");
    if (status) {
      const text = !unread ? "" : unread === 1 ? "New reply" : `${unread} new replies`;
      if (status.textContent !== text) status.textContent = text;
    }
  }
  // A website widget's page reports what it shows (luna.site in kit.js): handed to its page.
  listen("widget-state", (e) => {
    const p = e.payload || {};
    for (const w of [widget, parked]) {
      if (w?.frame && w.info.label && w.info.label === p.label) {
        w.info.state = p.state || null;
        continueConnecting(w);
        tellKind(w, { op: "site-state", data: w.info.state });
      }
    }
  });
  // You pressed Connect: if the website says you're signed out there, its own sign-in opens
  // by itself. Already signed in, or no answer in time, the widget just stays open.
  const CONNECT_WAIT = 15000;
  function beginConnecting(w) {
    const started = w.connecting = performance.now();
    showNote(`Connecting to ${w.info.site.host}…`, CONNECT_WAIT);
    setTimeout(() => {
      if (w.connecting !== started || w !== widget) return;
      w.connecting = 0;
      if (shown && !closing) showNote("Connected. If it asks you to sign in, choose Open Full Page above.", 8000);
    }, CONNECT_WAIT);
    continueConnecting(w);
  }
  // The website's own sign-in: its script goes there, Luna shows the page, and brings the
  // widget back once that's done.
  function startSignIn(w) {
    const index = w.index, label = w.info.label;
    if (!label) return;
    invoke("widget_act", { index, label, message: { action: "signin" } }).then(() => {
      if (w === widget && shown && !closing) openPage();
    }).catch((e) => showNote(String(e), 5000));
  }
  function continueConnecting(w) {
    const signedOut = w.info.state?.signIn;
    if (!w.connecting || w !== widget || typeof signedOut !== "boolean") return;
    w.connecting = 0;
    if (!shown || closing || !widgetPrefs.hidden) return;
    if (!signedOut) return showNote("Connected. You’re signed in.");
    startSignIn(w);
  }
  const READS = { mail: "email", tasks: "tasks", calendar: "calendar", files: "files" };
  // What a widget that isn't connected shows in place of its page: why, with what, and
  // Connect. The words about access are always Luna's own.
  function connectScreen(info, connect) {
    const c = info.connect || { way: "site", host: info.site.host }, name = info.name || "This widget";
    const words = el("p", "widget-empty");
    words.append(el("strong", "", c.why || `Connect ${name}`));
    words.append(c.way === "site" ? `${name} uses ${c.host}, signed in as you. It can see and do what you can there, so only connect widgets you trust. You can disconnect it in Widget Settings.`
      : c.way === "account" ? `${name} needs your ${c.services.map((s) => PROVIDERS[s]).join(" or ")} account to read your ${READS[c.reads]}. This version of Luna can only connect email.`
        : c.way === "key" ? `${name} needs a key from ${c.host}. This version of Luna can’t keep keys yet.`
          : `${name} asks to connect in a way this version of Luna doesn’t know.`);
    const parts = [words];
    if (connect) {
      const actions = el("div", "widget-actions");
      actions.append(connect);
      parts.push(actions);
    }
    widgetBody.replaceChildren(...parts);
  }
  // The page's height, for a widget that fits its content (kind.json `fitContent`).
  function fitKind(w, height) {
    if (!w?.frame || !w.info.fitContent || !Number.isFinite(height)) return;
    const h = Math.max(40, Math.min(1200, Math.ceil(height)));
    if (w.frame.style.height === `${h}px`) return;
    w.frame.style.height = `${h}px`;
    keepFitHeight(w, h);
    if (w === widget && shown) retarget();
  }

  // A kind page that asked to be kept (`luna.keepWarm`) is parked out of sight, paused,
  // instead of being thrown away, so its bubble opens with its content already drawn. Only
  // one is parked; `widget` stays the one on show (or last shown), never the parked one.
  let parked = null;
  const dropParked = () => { parked?.frame?.remove(); parked = null; };
  function closeWidget() {
    if (widget?.info.private) leaveMail();
    widgetPrefs.hidden = true;
    widgetPrefs.inert = false;
    widgetPrefs.replaceChildren();
    widgetBody.hidden = false;
    $("btn-widget-settings").setAttribute("aria-expanded", "false");
    clearInterval(widgetPoll);
    widgetPoll = 0;
    if (widget?.keepWarm && widget.frame?.isConnected) {
      pauseKind(widget);
      if (parked !== widget) dropParked();
      parked = widget;
    } else widget?.frame?.remove();
    widget = null;
    renderWidgetAccount();
    renderWidgetReplyAttention();
    els.widget.hidden = true;
    useSize("bubble");
  }
  // `ready`: what Luna sent with the opening (its details, or why it can't open), so the
  // bubble pops straight away; asked for only when it wasn't sent
  // `behind`: its Settings or a chat about it is what shows, so its page loads afterwards.
  async function openWidget(index, justSignedIn, request, ready = null, behind = false) {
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
    const openLabel = widgetOpenLabel(info);
    open.hidden = info.widget.kind === "missing" || !!info.features?.hideOpen;
    open.title = openLabel;
    open.setAttribute("aria-label", openLabel);
    $("btn-widget-settings").hidden = info.widget.kind === "missing";
    renderWidgetReplyAttention();
    useWidgetSize(widget);
    els.widget.hidden = false;
    if (!reuse) widgetBody.textContent = "";
    if (info.widget.kind === "kind" && info.site && !info.site.allowed) {
      // A widget that works with a website does nothing there until you allow it.
      const w = widget;
      const allow = button("Connect", "btn primary", async () => {
        if (allow.disabled) return;
        allow.disabled = true;
        // (from now: a visit to Widget Settings and back is a newer request than its opening)
        const request = panelRequest, current = () => widget === w && request === panelRequest && !closing;
        try {
          await allowSite(info.widget.id, info.site.host);
          const next = await invoke("widget_info", { index });
          if (!current()) return;
          await openWidget(index, false, request, { widget: next });
          if (widget?.info.site?.allowed && request === panelRequest) beginConnecting(widget);
        } catch (e) {
          allow.disabled = false;
          if (current()) showNote(`Couldn't connect it: ${e}`);
        }
      });
      connectScreen(info, allow);
    } else if (info.private) {
      // (asked again at every opening: what you chose may have changed since)
      const w = widget;
      [w.access] = await Promise.all([invoke("accounts_widget", { kind: info.widget.id, target: info.target }).catch((e) => ({ error: String(e), accounts: [] })), loadAccounts()]);
      if (widget !== w || request !== panelRequest) return;
      if (behind) { /* (its Settings show: its page comes when you go back to it) */ }
      else if (widgetSignInNext?.key === accountWidgetKey(w)) {
        const a = w.access.accounts.find((a) => a.id === widgetSignInNext.id);
        widgetSignInNext = null;
        if (a) editWidgetAccess(w, a); else renderAccountWidget();
      } else if (w.access.accounts.some((a) => seesCalendar(a) && !a.calendars?.length)) {
        void chooseCalendar(w, w.access.accounts.find((a) => seesCalendar(a) && !a.calendars?.length));
      } else if (w.access.accounts.some((a) => seesTasks(a) && !a.taskLists?.length)) {
        void chooseResource(w, w.access.accounts.find((a) => seesTasks(a) && !a.taskLists?.length), TASK_PICKER);
      } else if (w.access.accounts.some((a) => a.may.length)) {
        renderKind(w, false, panelChanging);
        readAhead(w);
      } else {
        const previous = w.access.accounts.filter((a) => a.previousMay?.length);
        if (previous.length === 1) renderChangedWidget(w, previous[0]);
        else renderAccountWidget();
      }
      sayAccountsNote();
    } else if (info.widget.kind === "kind" && info.connect && info.connect.way !== "site") {
      connectScreen(info);
    } else if (info.widget.kind === "kind") {
      if (reuse) {
        // (moving or re-adding a frame would reload it: clear around it instead)
        for (const n of [...widgetBody.childNodes]) if (n !== widget.frame) n.remove();
        // (behind its Settings it stays asleep: waking it would draw it all, unseen)
        if (!behind || !widget.paused) resumeWarmKind(widget);
      } else if (behind) {
        const w = widget;
        renderKind(w, false, true);
        setTimeout(() => { if (widget === w && !widgetPrefs.hidden && shown && !closing) loadBehind(w); }, 1200);
      // (opening from Luna: the page loads once the bubble is on its way out, as with every panel)
      } else renderKind(widget, false, panelChanging);
    } else if (info.widget.kind === "missing") {
      widgetBody.innerHTML = `<p class="widget-empty"></p>`;
      widgetBody.firstChild.textContent = info.error || "That bubble was removed.";
    } else {
      renderOpener();
    }
    renderWidgetAccount();
    snapHeight();
    // (you chose Sign In in Accounts)
    const next = signInNext;
    signInNext = null;
    if (next && next.kind === info.widget.id && next.target === info.target && info.site?.allowed) beginConnecting(widget);
  }

  function follow(ms, then, el) {
    const t0 = performance.now();
    // the newest fold wins: an earlier one finishing late changes nothing
    const token = el ? (el._fold = (el._fold || 0) + 1) : 0;
    (function step() {
      if (el && (!el.isConnected || el._fold !== token)) return;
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
    const bubbles = e.payload || [];
    pruneFitHeights(bubbles);
    const live = new Set(bubbles.filter((s) => !s.archived).map(fitIdentity));
    const gone = (w) => w?.fileKey && !live.has(JSON.stringify([w.fileKey.kind, w.fileKey.target]));
    if (gone(parked)) dropParked();
    if (gone(widget) && !shown) { widget.frame?.remove(); widget = null; }
  });

  // Her menu is out, so + may be next: have the widgets, their pictures and any updates in
  // Downloads read before it's clicked. (Opening it looks again, for anything newer.)
  let libraryRead = false;
  listen("library-preload", async () => {
    if (shown) return;
    void loadDownloads(true);
    if (libraryRead) return;
    libraryRead = true;
    const [kinds, icons] = await Promise.all([invoke("list_kinds"), invoke("bubble_looks")]).catch(() => { libraryRead = false; return []; });
    if (shown || !kinds) return;
    kindsHere = kinds;
    if (icons) looks = icons;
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
    if (shown || request !== panelRequest || !info?.preload || info.private || info.widget.kind !== "kind" || !(info.kindVersion > 0)) return;
    closeWidget();
    dropParked();
    parked = { index, info, background: true };
    renderKind(parked, true);
  });

  // How tall a widget that fits its page was last time, so it opens at that height rather than
  // stretching to it once its page has loaded.
  const FIT_HEIGHTS = "luna.fitHeights";
  const fitHeights = (() => {
    try {
      const saved = JSON.parse(localStorage.getItem(FIT_HEIGHTS));
      return saved && typeof saved === "object" && !Array.isArray(saved) ? saved : {};
    } catch { return {}; }
  })();
  const fitIdentity = ({ kind, target }) => JSON.stringify([kind, target]);
  let fitOwners = null;
  function saveFitHeights() {
    try { localStorage.setItem(FIT_HEIGHTS, JSON.stringify(fitHeights)); } catch (_) {}
  }
  function pruneFitHeights(bubbles) {
    fitOwners = new Set(bubbles.map(fitIdentity));
    const retired = Object.keys(fitHeights).filter((key) => !fitOwners.has(key));
    for (const key of retired) delete fitHeights[key];
    if (retired.length) saveFitHeights();
  }
  function keepFitHeight(w, h) {
    const key = fitIdentity(w.fileKey);
    if ((fitOwners && !fitOwners.has(key)) || fitHeights[key] === h) return;
    fitHeights[key] = h;
    saveFitHeights();
  }
  // The page of a widget whose Settings opened first: loaded, and paused until it's shown.
  function loadBehind(w) {
    if (!w?.unloaded) return;
    w.unloaded = false;
    loadKind(w);
  }
  function loadKind(w) {
    w.frame.src = w.info.widget.url;
    // its file is read while the page loads, not after
    if (w.info.preload && watchesWidgetFile(w)) w.initialRead = invoke("widget_read", w.fileKey).catch(() => null);
  }
  // `later`: its frame takes its place now (so it can be measured), its page loads with loadBehind.
  function renderKind(w = widget, background = false, later = false) {
    const frame = document.createElement("iframe");
    frame.className = w.info.fitContent ? "kind-frame fits" : "kind-frame";
    frame.sandbox = "allow-scripts";
    frame.title = w.info.name || "";
    const fileKey = { kind: w.info.widget.id, target: w.info.target };
    const height = fitHeights[fitIdentity(fileKey)];
    if (w.info.fitContent && Number.isInteger(height) && height >= 40 && height <= 1200) frame.style.height = `${height}px`;
    Object.assign(w, { frame, stamp: 0, unloaded: later, fileKey });
    if (!later) loadKind(w);
    // (a preloaded page waits beside whatever was there, out of sight)
    if (background) widgetBody.append(frame);
    else widgetBody.replaceChildren(frame);
    if (!background) pollKind(w);
    reportWidgetOpen();
  }
  const watchesWidgetFile = (w) => !w.info.private && w.info.keepsFile !== false;
  const showingWidgetFile = (w) => shown && !closing && widget === w && !w.paused && !els.widget.hidden && widgetPrefs.hidden && els.draft.hidden;
  function pollKind(w) {
    clearInterval(widgetPoll);
    widgetPoll = watchesWidgetFile(w) ? setInterval(() => {
      if (showingWidgetFile(w) && !w.filePollPending) void keptChanged(w);
    }, 1000) : 0;
  }
  function pauseKind(w, whileEditing = false) {
    if (!w?.frame || w.paused || (!w.keepWarm && !whileEditing)) return;
    w.paused = true;
    if (widget === w) { clearInterval(widgetPoll); widgetPoll = 0; renderWidgetAccount(); }
    tellKind(w, { op: "kind-visible", visible: false });
  }
  const pauseWarmKind = () => pauseKind(widget);
  function resumeWarmKind(w) {
    w.paused = false;
    if (widget === w) renderWidgetAccount();
    tellKind(w, kindLook());
    tellKind(w, { op: "kind-visible", visible: true });
    pollKind(w);
  }
  const tellKind = (w, m) => w.frame?.contentWindow && w.frame.contentWindow.postMessage({ luna: 1, ...m }, "*");
  // her colours and sizes as they are now, for the page to take on
  function kindLook() {
    const cs = getComputedStyle(document.documentElement), vars = {};
    for (const name of cs) if (name.startsWith("--")) vars[name] = cs.getPropertyValue(name).trim();
    return { op: "look", vars, dark: isDark() };
  }
  document.addEventListener("luna-theme", () => widget && widget.frame && tellKind(widget, kindLook()));
  window.addEventListener("message", (e) => {
    const m = e.data;
    if (preview && e.source === preview.frame.contentWindow) return previewMessage(m);
    const w = [widget, parked].find((x) => x?.frame && e.source === x.frame.contentWindow);
    if (!w || !m || m.luna !== 1) return;
    if (w.info.private) {
      const reply = (p) => p.then((value) => tellKind(w, { re: m.id, value }), (err) => tellKind(w, { re: m.id, error: String(err) }));
      if (Object.hasOwn(PRIVATE_READS, m.op)) {
        const ahead = w.ahead;
        w.ahead = null;
        const refresh = m.data?.refresh === true, visible = m.data?.visible === true;
        if (visible && mailReview) return void reply(Promise.reject("Finish the review first."));
        const view = {};
        for (const name of PRIVATE_VIEWS[m.op]) if (["string", "number"].includes(typeof m.data?.[name])) view[name] = m.data[name];
        const plain = !refresh && !visible && !Object.keys(view).length;
        return void reply(plain && ahead?.op === m.op ? ahead.answer : readFor(w, m.op, refresh, visible, view));
      }
      if (m.op === "mail-folders") {
        if (!privateShowing(w) || !privateOpen) return tellKind(w, { re: m.id, error: "Open the widget first." });
        return void reply(privateCall("widget_mail_folders", { widget: askingWidget(w) }));
      }
      if (Object.hasOwn(PRIVATE_ACTS, m.op)) {
        if (!privateShowing(w) || !privateOpen || !navigator.userActivation?.isActive) {
          return tellKind(w, { re: m.id, error: "Choose the email or action in the open widget first." });
        }
        return void reply(PRIVATE_ACTS[m.op](w, m.data || {}));
      }
      // Explicit allowlist: unsanitized messages, file/network writes, and background work stay out.
      if (!["hello", "ready", "fit"].includes(m.op)) {
        if (m.id) tellKind(w, { re: m.id, error: "A widget with account access can’t save files or contact websites." });
        return;
      }
    }
    // a paused page may still finish loading what it shows; it can't act or save
    const reading = ["hello", "keep-warm", "ready", "read", "error", "site-account"].includes(m.op) || (m.op === "preferences" && typeof m.data !== "string");
    if (w.paused && !reading) {
      // (a request it's waiting on is turned down, so it doesn't hang)
      if (m.id) tellKind(w, { re: m.id, error: "The widget is put away." });
      return;
    }
    const answer = (p) => p.then((value) => tellKind(w, { re: m.id, value }), (err) => tellKind(w, { re: m.id, error: String(err) }));
    if (m.op === "hello") {
      tellKind(w, { ...kindLook(), desktopNotices: w.info.desktopNotices === true, version: w.info.lunaVersion || "", options: kindOptions(w) });
      if (w.info.label) tellKind(w, { op: "site-state", data: w.info.state || null });
    }
    else if (m.op === "site-account") {
      w.account = m.data === true && !!w.info.site?.allowed && !!w.info.label;
      if (w === widget) renderWidgetAccount();
    }
    else if (m.op === "fit") fitKind(w, Number(m.data));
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
    // its own script on its website, through Luna (only once you allowed that site)
    else if (m.op === "site") {
      const label = w.info.label;
      if (!label || w !== widget || !shown) answer(Promise.reject("Open the allowed website widget first."));
      else if (m.data?.action === "signout") {
        answer(navigator.userActivation?.isActive
          ? invoke("widget_sign_out", { index: w.index, label })
          : Promise.reject("Choose Sign out in the widget first."));
      } else answer(invoke("widget_act", { index: w.index, label, message: m.data && typeof m.data === "object" ? m.data : {} }));
    }
    // its own message over Luna's head (she checks that it's its own, and what it says)
    else if (m.op === "bubble") {
      const d = m.data || {};
      answer(w === widget && shown ? invoke("widget_bubble", { ...w.fileKey, op: String(d.op), message: d.message ?? null, id: d.id == null ? null : String(d.id) })
        : Promise.reject("The widget isn't open."));
    }
    else if (w !== widget && ["say", "hop", "animate", "open-link", "key"].includes(m.op)) return;
    else if (m.op === "open") {
      if (w === widget && (w.info.opens || w.info.label) && shown && navigator.userActivation?.isActive) openPage();
    }
    else if (m.op === "open-link") {
      // Do not open on load or on a timer without recent input.
      if (!navigator.userActivation?.isActive) return;
      const now = Date.now();
      if (now - (w.linkAt || 0) < 1000) return;
      w.linkAt = now;
      invoke("open_link", { url: String(m.data) }).catch((e) => invoke("widget_error", { ...w.fileKey, message: `Couldn't open a link: ${e}` }).catch(() => {}));
    }
    // (put away, there is nobody to say it to: it would only greet you at the next opening)
    else if (m.op === "say") { if (shown && !closing) showNote(String(m.data).slice(0, 160), 3500); }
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
    w.filePollPending = true;
    try {
      const stamp = await invoke("widget_stamp", w.fileKey).catch(() => w.stamp);
      if (!showingWidgetFile(w) || stamp === w.stamp) return;
      const k = await invoke("widget_read", w.fileKey).catch(() => null);
      // (it may be the page's own save, landing meanwhile)
      if (!k || !showingWidgetFile(w) || k.stamp === w.stamp) return;
      w.stamp = k.stamp;
      tellKind(w, { op: "changed", text: k.text });
    } finally {
      w.filePollPending = false;
    }
  }

  // a program or file: what it is, and Open
  function widgetOpenLabel(info) {
    return info.features?.openButtonLabel || (info.opens ? "Open" : null) || ({
      kind: info.site ? "Open Full Page" : "Open File", launchCard: info.widget.actionLabel,
      app: "Open App", link: "Open Website", file: "Open File", folder: "Open Folder",
    }[info.widget.kind] || "Open");
  }
  function renderOpener() {
    widgetBody.innerHTML = `<p class="widget-note" hidden></p><p class="widget-path"></p><div class="widget-actions"><button class="btn primary" id="w-open">Open</button></div>`;
    const note = widgetBody.querySelector(".widget-note");
    note.textContent = widget.info.features?.note || "";
    note.hidden = !note.textContent;
    widgetBody.querySelector(".widget-path").textContent = widget.info.widget.destination ?? widget.info.widget.path ?? widget.info.widget.url;
    widgetBody.querySelector(".widget-path").hidden = !!widget.info.features?.hideDestination;
    $("w-open").textContent = widget.info.features?.openButtonLabel || widget.info.widget.actionLabel || "Open";
    $("w-open").addEventListener("click", openPage);
  }

  // Open: a site's whole page, shown by Luna in place of the widget (it tucks away first);
  // anything else opens the usual way
  function openPage() {
    if (!widget || closing) return;
    const index = widget.index, label = widget.info.label;
    if (!label) {
      const scope = [widget.info.widget.id || "", widget.info.target];
      invoke("widget_launch", { index, scope }).catch(() => {});
      return closeBubble();
    }
    const request = ++panelRequest, showing = showingNow;
    closing = true;
    reportChatView();
    sinkIntoLuna("settle", async () => {
      if (request !== panelRequest) return;
      shown = false;
      await tuck("tuck_away", showing).catch(() => {});
      if (request === panelRequest) invoke("widget_page", { index, label }).catch((e) => showNote(String(e), 5000));
    });
  }
  async function widgetBack() {
    if (widgetPrefs.hidden && widget?.fromSettings && !widget.frame) {
      leaveMail();
      return void openWidgetPrefs();
    }
    if (widgetPrefs.hidden) return goBackToLuna();
    if (widgetPrefs.inert) return;
    const w = widget, request = ++panelRequest;
    loadBehind(w);
    if (w.info.private) {
      // (its page was put away with its mail)
      await pageTransition(() => openWidget(w.index, false, request));
      if (request === panelRequest) $("btn-widget-settings").focus({ preventScroll: true });
      return;
    }
    await pageTransition(() => {
      if (widget !== w || request !== panelRequest || widgetPrefs.hidden) return;
      widgetPrefs.hidden = true;
      widgetPrefs.replaceChildren();
      widgetBody.hidden = false;
      useWidgetSize(widget);
      $("widget-title").textContent = widget.info.name || "";
      $("btn-widget-settings").setAttribute("aria-expanded", "false");
      if (widget.frame && widget.paused) resumeWarmKind(widget);
      $("btn-widget-settings").focus({ preventScroll: true });
    });
    retarget();
  }
  function widgetShortcut(w, list) {
    const view = w.info.widget;
    return list.find(s => (s.kind || "") === (view.id || "") &&
      s.target === (w.info.target || view.path || view.url));
  }
  // One of a widget's Options, saved the moment it's flipped (Widget Settings).
  async function setWidgetFeature(w, key, value) {
    if (changingShortcuts) throw Error("Wait for the current change to finish.");
    const found = widgetShortcut(w, shortcuts);
    if (!found) throw Error("This widget is no longer on Luna’s menu.");
    const updated = { ...found, features: { ...found.features, [key]: value } };
    const next = shortcuts.map(s => s === found ? updated : s);
    changingShortcuts = true;
    try {
      if (!await saveSettings({ shortcuts: next })) throw Error("The widget was not changed.");
    } finally {
      changingShortcuts = false;
    }
    shortcuts = next;
    if (widget !== w) return;
    w.info.features = updated.features;
    if (w.info.canPreload) w.info.preload = !updated.features.disablePreload;
    if (key === "options") {
      w.info.options = (w.info.options || []).map(o => ({ ...o, on: value[o.id] ?? o.on }));
      if (w.frame) tellKind(w, { op: "options", data: kindOptions(w) });
    }
    const open = $("btn-widget-open"), label = widgetOpenLabel(w.info);
    open.hidden = !!updated.features.hideOpen;
    open.setAttribute("aria-label", label);
    open.title = label;
  }

  // Archive and Delete…, as rows; Delete asks in place, like deleting a chat.
  function widgetManagement(w, sc, opened) {
    const current = () => {
      const record = widgetShortcut(w, shortcuts);
      return record && { key: record.target, sc: record, name: nameOf(record) };
    };
    const row = (label, icon, run, danger = false) => {
      const b = el("button", danger ? "item item-action danger" : "item item-action");
      b.type = "button";
      b.innerHTML = icon;
      b.append(label);
      b.addEventListener("click", run);
      return b;
    };
    const archive = row("Archive", '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="4" y="5" width="16" height="4" rx="1"/><path d="M6 9v9h12V9M10 13h4"/></svg>', async () => {
      const b = current();
      if (b && opened() && await changeShortcut(b, "remove") && opened()) goBackToLuna();
    });
    const remove = row("Delete…", TRASH.replace("<svg", '<svg aria-hidden="true"'), () => {
      const b = current();
      if (!b || !opened()) return;
      const action = deleteBubbleAction(b);
      if (action.disabled) return showNote(action.hint);
      const [keep, confirm] = confirmButtons(action.final, true);
      const ask = el("div", "item widget-confirm");
      const buttons = el("span", "widget-confirm-actions");
      buttons.append(keep, confirm);
      ask.append(el("span", "item-label", action.warn), buttons);
      remove.replaceWith(ask);
      keep.addEventListener("click", () => { ask.replaceWith(remove); remove.focus(); retarget(); });
      confirm.addEventListener("click", async () => {
        confirm.disabled = keep.disabled = true;
        // Keep the confirmation while the Library deletion settles; never act
        // on a replaced or closed widget when that pending deletion finishes.
        if (kindDeleteDone) await kindDeleteDone;
        if (!opened() || !ask.isConnected) return;
        const live = current();
        if (!live || live.key !== b.key || live.sc.kind !== b.sc.kind || live.sc.workspace !== b.sc.workspace) {
          ask.replaceWith(remove);
          remove.focus();
          retarget();
          return;
        }
        if (changingShortcuts) showNote("Wait for the current change to finish, then try again.");
        else if (await action.run() && opened()) return goBackToLuna();
        if (opened()) confirm.disabled = keep.disabled = false;
      });
      keep.focus();
      retarget();
    }, true);
    return [archive, remove];
  }

  // Each widget's own on/off options: Luna Settings' toggles, saved as you flip them.
  // A widget's own on/off choices (kind.json `options`), as its page receives them.
  const kindOptions = (w) => Object.fromEntries((w.info.options || []).map(o => [o.id, o.on === true]));
  function widgetQuickControls(w, sc) {
    const launch = ["launchCard", "app", "link", "file"].includes(w.info.widget.kind);
    // A widget's own choices come first, then Luna's controls for every widget.
    const own = (w.info.options || []).map(o => {
      const row = el("label", "item");
      const check = el("input", "toggle");
      check.type = "checkbox";
      check.checked = o.on === true;
      check.addEventListener("change", async () => {
        check.disabled = true;
        try {
          await setWidgetFeature(w, "options", { ...(sc.features?.options || {}), [o.id]: check.checked });
          sc = widgetShortcut(w, shortcuts) || sc;
        } catch (error) { showNote(String(error), 4000); check.checked = !check.checked; }
        finally { check.disabled = false; }
      });
      row.append(el("span", "item-label", o.label), check);
      return row;
    });
    const controls = launch ? [["Open Directly", "openDirectly", false], ["Show Address", "hideDestination", true]]
      : [[w.info.site ? "Full Page Button" : w.info.opens ? "Open Button" : "Open File Button", "hideOpen", true]];
    if (w.info.canPreload) controls.push(["Load Ahead of Time", "disablePreload", true]);
    return [...own, ...controls.map(([label, key, inverse]) => {
      const row = el("label", "item");
      const check = el("input", "toggle");
      check.type = "checkbox";
      check.checked = inverse !== Boolean(sc.features?.[key]);
      check.addEventListener("change", async () => {
        const value = inverse !== check.checked;
        check.disabled = true;
        try {
          await setWidgetFeature(w, key, value);
          if (launch) renderOpener();
        } catch (error) { showNote(String(error), 4000); check.checked = !check.checked; }
        finally { check.disabled = false; }
      });
      row.append(el("span", "item-label", label), check);
      return row;
    })];
  }

  // Each account it uses: what it may do with it, what it sees of it, and whether Luna keeps
  // that ready. Everything about a widget's accounts is here.
  function accountChoices(w) {
    if (!w.access || w.access.error) return [el("p", "group-note", w.access?.error || "Go back to the widget to connect it.")];
    const rows = [], of = (a, label) => `${label} ${a.email}`;
    const act = (label, name, draw) => named(button(label, "btn tiny", () => void accountPage(w, draw)), name);
    const same = (now, a) => now.access?.accounts?.find((x) => x.id === a.id);
    for (const a of w.access.accounts) {
      const page = (draw) => (now) => { const fresh = same(now, a); if (fresh) draw(now, fresh); };
      const inUse = a.may.length > 0;
      const one = accountRow(a.email, inUse ? mayWords(a) : "Not used here", act(inUse ? "Manage" : "Use", of(a, inUse ? "Manage" : "Use"), page(editWidgetAccess)),
        named(button("Remove…", "btn tiny", () => void askRemove(w, a, one)), of(a, "Remove")));
      one.classList.add("own-line"); // (its buttons go under it: an address is often long)
      rows.push(one);
      if (!inUse) continue;
      for (const [sees, picker, chosen] of [[seesCalendar, CALENDAR_PICKER, a.calendars], [seesTasks, TASK_PICKER, a.taskLists]]) {
        const verb = chosen?.length ? "Change" : "Choose";
        if (sees(a)) rows.push(accountRow(picker.name, chosen?.join(", ") || "None chosen yet", act(verb, of(a, `${verb} ${picker.name} for`), page((now, fresh) => void chooseResource(now, fresh, picker)))));
      }
      if (!a.may.some((id) => ["mail.see", "calendar.see", "tasks.see"].includes(id))) continue;
      const row = el("label", "item account-row"), label = el("span", "bubble-name"), toggle = el("input", "toggle");
      toggle.type = "checkbox";
      toggle.checked = a.background === true;
      toggle.setAttribute("aria-label", of(a, "Check while closed for"));
      label.append(el("span", "", "Check While Closed"), el("small", "", "Keeps it up to date while this widget is closed"));
      row.append(label, toggle);
      toggle.addEventListener("change", async () => {
        toggle.disabled = true;
        try {
          await invoke("accounts_widget_background", { widget: askingWidget(w), id: a.id, enabled: toggle.checked });
          a.background = toggle.checked;
        } catch (error) {
          toggle.checked = a.background === true;
          showNote(String(error), 6000);
        } finally { toggle.disabled = false; }
      });
      rows.push(row);
    }
    for (const provider of w.info.connect.services.filter(canAdd)) rows.push(button(`Add ${PROVIDERS[provider]} Account…`, "item item-action", () => void accountPage(w, (now) => {
      void connectAccount(provider, accountWidgetKey(now), { back: forWidget(now, []).back });
    })));
    return rows;
  }
  // Right in its row: off this widget only, or out of Luna completely. Keep puts the row back.
  async function askRemove(w, a, row) {
    const was = [...row.childNodes];
    for (const b of row.querySelectorAll("button")) b.disabled = true;
    await loadAccounts(); // (which other widgets use it, as of now)
    for (const b of was) if (b.localName === "button") b.disabled = false;
    if (!row.isConnected || widget !== w) return;
    const here = (x) => x.kind === w.info.widget.id && x.target === w.info.target;
    const others = [...new Set((accountOf(a.id)?.widgets || []).filter((x) => !here(x)).map((x) => widgetName(x.kind)))];
    const [keep, luna] = confirmButtons("Remove From Luna", true), only = button("This Widget Only", "btn tiny", () => go(false)), all = [keep, only, luna];
    const go = async (everywhere) => {
      for (const b of all) b.disabled = true;
      try {
        if (everywhere) await removeAccount(a);
        else await invoke("accounts_widget_use", { widget: askingWidget(w), id: a.id });
        if (widget === w && shown && !closing) await accountPage(w, (now) => accountBack(now));
      } catch (error) { showNote(String(error), 6000); row.replaceChildren(...was); }
    };
    keep.addEventListener("click", () => { row.replaceChildren(...was); was.at(-1).focus({ preventScroll: true }); });
    luna.addEventListener("click", () => void go(true));
    const label = el("span", "bubble-name");
    label.append(el("span", "", `Remove ${a.email}?`), el("small", "", others.length
      ? `Removing it from Luna signs it out. ${others.join(", ")} can’t use it then either.` : "Removing it from Luna signs it out."));
    row.replaceChildren(label, keep, ...(a.may.length ? [only] : []), luna);
    keep.focus({ preventScroll: true });
    retarget();
  }
  // The website or account a widget needs: first in its Settings, where you'd look for it.
  function connectionSection(w, sc, section) {
    const host = w.info.site?.host, k = kindOf(sc.kind);
    if (w.info.private) return section("Accounts", ...accountChoices(w));
    if (!host || !k) return [];
    const on = siteAllowed(k), signedOut = w.info.state?.signIn;
    const acts = [];
    if (!on) acts.push(button("Connect…", "btn tiny primary", widgetBack)); // (its own page asks)
    else {
      if (signedOut === true) acts.push(button("Sign In", "btn tiny primary", () => startSignIn(w)));
      const off = button("Disconnect", "btn tiny", async () => {
        off.disabled = true;
        try {
          await allowSite(k.id, null);
          if (widget !== w || closing) return;
          // Back to the widget, which offers to connect again
          const request = panelRequest;
          await pageTransition(() => openWidget(w.index, false, request));
          showNote(`Disconnected from ${host}`);
        } catch (e) {
          off.disabled = false;
          showNote(`Couldn't disconnect it: ${e}`);
        }
      });
      acts.push(off);
    }
    return section("Connection", accountRow(host, on ? signInWords(typeof signedOut === "boolean" ? !signedOut : null) : "Not connected", ...acts));
  }
  async function openWidgetPrefs(ready = null) {
    const w = widget;
    const kind = w?.info.widget.kind;
    if (!kind || kind === "missing" || !widgetPrefs.hidden || w.openingPrefs) return;
    // Settings appears once, complete: its data is read first, so there is no
    // "Loading" frame that its rows then replace.
    w.openingPrefs = true;
    const opened = () => widget === w && !widgetPrefs.hidden && !closing;
    const stale = () => widget !== w || !widgetPrefs.hidden || closing;
    let render = null, failure = null;
    try {
      // (what it can do is known already if this version of it has been listed before)
      const listed = kind === "kind" && w.info.kindVersion > 0 && kindOf(w.info.widget.id)?.version === w.info.kindVersion;
      const [prefs, kinds] = await Promise.all([ready || invoke("get_settings"), kind === "kind" && !listed ? invoke("list_kinds") : null]);
      if (stale()) return;
      settings = { ...settings, ...prefs };
      kindsHere = kinds || kindsHere;
      shortcuts = (settings.shortcuts || []).slice(0, maxShortcuts());
      archivedShortcuts = settings.archivedShortcuts || [];
      if (!widgetShortcut(w, shortcuts)) throw Error("This widget is no longer on Luna’s menu.");
      render = () => {
        if (!opened()) return;
        $("widget-title").textContent = "Widget Settings";
        const sc = widgetShortcut(w, shortcuts);
        if (!sc) return;
        const customize = async (choose, row, hint, detailText) => {
          if (!opened() || w.openingChat) return;
          w.openingChat = true;
          row.setAttribute("aria-busy", "true");
          // The history row stays exactly as drawn until navigation completes.
          if (!choose) hint.textContent = "Opening Chat…";
          try {
            await enterWidgetChat({ scope: [sc.kind || "", sc.target], from: w, choose });
          } finally {
            w.openingChat = false;
            row.removeAttribute("aria-busy");
            if (!choose) hint.textContent = detailText;
            renderWidgetReplyAttention();
          }
        };
        // Luna Settings' own layout: a quiet heading per section, rows beneath it.
        const section = (title, ...rows) => {
          const group = el("div", "group");
          group.append(...rows);
          return [el("p", "group-title", title), group];
        };
        const detail = (label, value) => {
          const row = el("div", "item widget-detail");
          row.append(el("span", "item-label", label), el("span", "item-value widget-path", value));
          return row;
        };
        const customizeRow = (label, detailText, choose, icon) => {
          const row = el("button", "item item-action widget-edit-action");
          row.type = "button";
          row.setAttribute("aria-label", label);
          row.innerHTML = icon;
          const words = el("span", "bubble-name");
          const hint = el("small", "", detailText);
          words.append(el("span", "", label), hint);
          row.append(words);
          row.addEventListener("click", () => void customize(choose, row, hint, detailText));
          return row;
        };
        const edit = customizeRow("New Chat", "Start a fresh conversation about this widget", false,
          '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 20h8"/><path d="M15.5 4.5a2.1 2.1 0 0 1 3 3L8 18l-4 1 1-4Z"/></svg>');
        const chats = customizeRow("Chats", "Browse saved chats", true,
          '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 6h14M5 12h14M5 18h10"/></svg>');
        chats.classList.add("widget-history-action");
        chats.querySelector("small").id = "widget-chat-description";
        const status = el("span", "chat-state unread");
        status.id = "widget-chat-status";
        chats.append(status);
        chats.setAttribute("aria-describedby", "widget-chat-description widget-chat-status");
        const parts = [...connectionSection(w, sc, section), ...section("Customize", edit, chats)];
        parts.push(...section("Options", ...widgetQuickControls(w, sc)));
        const details = [detail("Name", nameOf(sc))];
        if (sc.opens) details.push(detail("Opens", sc.opens));
        details.push(detail(kind === "kind" ? "Saved File" : "Opens", sc.target));
        parts.push(...section("Details", ...details));
        let actions = null;
        if (kind === "kind") {
          actions = el("div", "card-acts");
          const permissions = widgetPermissionRows(sc, actions, render, true);
          if (permissions.length) {
            const wrap = el("div", "widget-pref-file widget-permissions");
            wrap.append(...permissions);
            parts.push(...section("Permissions & Activity", wrap));
          }
        }
        parts.push(...section("Manage", ...widgetManagement(w, sc, opened)));
        widgetPrefs.replaceChildren(...parts);
        renderWidgetReplyAttention();
        if (actions?.childElementCount) parts.at(-2).before(actions);
        retarget();
      };
      w.renderPrefs = render;
    } catch (e) {
      failure = e;
    } finally {
      w.openingPrefs = false;
    }
    if (stale()) return;
    await pageTransition(() => {
      if (stale()) return;
      // Measure Music's natural view even when a manual height is active, so resetting
      // size from Settings restores the same default as resetting from the player.
      const wasFilled = autoFit && els.widget.classList.contains("fills");
      if (wasFilled) els.widget.classList.remove("fills");
      w.settingsBaseHeight = els.widget.offsetHeight;
      if (wasFilled) els.widget.classList.add("fills");
      pauseKind(w, true);
      widgetBody.hidden = true; if (w.info.private) leaveMail(); // (its page is made anew when you go back to it)
      widgetPrefs.hidden = false;
      widgetPrefs.scrollTop = 0;
      $("widget-title").textContent = "Widget Settings";
      $("btn-widget-settings").setAttribute("aria-expanded", "true");
      if (render) render();
      else widgetPrefs.replaceChildren(el("p", "widget-empty", `Couldn’t open widget settings: ${failure}`));
      $("btn-widget-back").focus({ preventScroll: true });
    });
    retarget();
  }
  $("btn-widget-settings").addEventListener("click", () => void openWidgetPrefs());
  $("btn-widget-open").addEventListener("click", openPage);
  $("btn-widget-back").addEventListener("click", widgetBack);



  // ---------- back: one step at a time, ending at Luna's menu ----------
  // Back: the bubble tucks into Luna, then her menu bubbles come out again. The page stays
  // loaded (hidden), so coming back to the chat is instant and nothing is lost.
  const goBackToLuna = () => {
    if (closing || !shown) return;
    panelRequest++;
    closing = true;
    cancelJump();
    pauseWarmKind();
    reportChatView();
    closeFind(false);
    closeList();
    closeBubbleMenu();
    const showing = showingNow;
    sinkIntoLuna("settle", () => {
      shown = false;
      tuck("back_to_menu", showing).catch(() => win.close());
    });
  };
  function waitForVisibleFrame(request) {
    return new Promise((resolve) => {
      const next = () => requestAnimationFrame(() => resolve());
      if (request !== panelRequest) return resolve();
      if (document.visibilityState === "hidden") {
        document.addEventListener("visibilitychange", () => {
          if (request !== panelRequest || document.visibilityState !== "visible") resolve();
          else next();
        }, { once: true });
      } else next();
    });
  }
  // Show the bubble as the chat or as Settings. Everything is switched while it's still
  // invisible (no fades, height set directly), and only then does it pop out of Luna, so
  // the chat and Settings never show through each other.
  // `swap`: the panel is out already, and a page transition shows the change: it stays where it is.
  async function present(mode, toVersion = false, request = ++panelRequest, ready = null, handoff = false, swap = false) {
    if (!swap) pageMotion?.skipTransition();
    panelChanging = true;
    cancelJump();
    userScrollUntil = 0;
    closeBubbleMenu();
    reportChatView();
    sinking++; // (a close still on its way in is called off)
    if (!swap) bubbleEl.classList.remove("live", "pop", "closing", "settle", "approval-handoff");
    bubbleEl.classList.add("instant");
    hideCommands(true);
    setPicker(false, { still: true });
    summoning = false;
    clearTimeout(summonTimer);
    bubbleEl.classList.remove("away", "back", "summoned");
    const openingChat = mode === "chat";
    rememberCreationPage();
    libraryFromSettings = false;
    const staying = pendingWidgetChat?.request === request && stillIn(pendingWidgetChat);
    const w = staying ? null : /^widget:(\d+)(?::(signed-in|settings))?$/.exec(mode || "");
    if (widgetChat && !staying && !(mode === "widget-draft" && newDraft?.inChat && !newDraftSent())) {
      // Behind a page of its own the ordinary chat can come back while that opens.
      const covered = pendingWidgetChat?.request !== request && (w || mode === "settings" || mode === "widget-draft");
      const left = dropWidgetChat();
      if (!covered) await left;
      if (request !== panelRequest) return;
    }
    newWidget.reset();
    els.settings.inert = false;
    if (!w && !staying) closeWidget();
    if (staying) {
      // The widget's chat you left: as it was, on the conversation asked for.
      bubbleEl.classList.remove("solo");
      closePreview();
      els.settings.hidden = true;
      els.widget.hidden = true;
      if (widgetChat.from) useWidgetSize(widgetChat.from);
      else useSize("draft");
      await openPendingWidgetChat(request);
    } else if (mode === "settings") {
      bubbleEl.classList.add("solo");
      useSize("settings", "luna-settings");
      await openSettings(toVersion, request, ready?.settings);
    } else if (w) {
      bubbleEl.classList.add("solo");
      els.settings.hidden = true;
      await openWidget(Number(w[1]), w[2] === "signed-in", request, ready, w[2] === "settings");
      if (w[2] === "settings" && request === panelRequest) await openWidgetPrefs(ready?.settings);
      if (pendingWidgetChat?.request === request) await openPendingWidgetChat(request);
    } else if (mode === "widget-draft") {
      bubbleEl.classList.add("solo");
      // A notice for one draft goes straight to it, not through the last one left open.
      if (pendingWidgetChat?.request !== request || !await openPendingWidgetChat(request)) await openWidgetDraft();
      if (request !== panelRequest) return;
      const discover = Promise.all([invoke("get_settings"), invoke("list_kinds"), invoke("bubble_looks").catch(() => null)]).catch(() => null);
      discover.then((snapshot) => {
        if (!snapshot || request !== panelRequest || els.draft.hidden || changingShortcuts) return;
        const [prefs, kinds, icons] = snapshot;
        if (icons) looks = icons;
        settings = { ...settings, ...prefs };
        shortcuts = (settings.shortcuts || []).slice(0, maxShortcuts());
        archivedShortcuts = settings.archivedShortcuts || [];
        kindsHere = kinds || kindsHere;
        if (toolsActive()) renderShortcuts(true);
      });
    } else {
      bubbleEl.classList.remove("solo");
      els.settings.hidden = true;
      useSize("bubble");
    }
    if (request !== panelRequest) return;
    if (mode === "replies" || mode === "reply-gone") {
      setPicker(true, { still: true, replies: true });
      if (mode === "reply-gone") showReplyError();
    } else if (openingChat && (freshChatDiscovering || !sel.project)) {
      setPicker(true, { still: true });
    }
    if (swap) retarget(); else snapHeight();
    if (chatInFront() && !pickerOpen()) {
      fitComposer();
      if (followingLatest) pinLatest();
    }
    if (toVersion) showVersionSection();
    if (openingChat && !pickerOpen()) els.input.focus({ preventScroll: true });
    if (!reduced.matches && !handoff && !swap) {
      await waitForVisibleFrame(request);
      if (request !== panelRequest) return;
    }
    void bubbleEl.offsetWidth;
    bubbleEl.classList.remove("instant");
    bubbleEl.classList.add("live");
    if (!reduced.matches && !swap) {
      performance.clearMarks("luna-entrance-start");
      performance.mark("luna-entrance-start");
      if (handoff) bubbleEl.classList.add("approval-handoff");
      bubbleEl.classList.add("pop");
    }
    lastRegion = "";
    scheduleRegion();
    panelChanging = false;
    if (widget?.unloaded && widgetPrefs.hidden && !widgetChat) {
      const opened = widget;
      requestAnimationFrame(() => { if (widget === opened) loadBehind(opened); });
    }
    if (mode === "chat") (freshChatDiscovering ? $("btn-picker-close") : els.input).focus({ preventScroll: true });
    if (w?.[2] === "settings" && !widgetPrefs.hidden && !widgetChat) $("btn-widget-back").focus({ preventScroll: true });
    if (widgetChat && chatInFront() && !pickerOpen()) els.input.focus({ preventScroll: true });
    if (repliesOnly) $("open-chats").querySelector("button")?.focus({ preventScroll: true });
    reportChatView();
  }
  bubbleEl.addEventListener("animationend", (e) => {
    if (e.target === bubbleEl && e.animationName === "bubble-in") {
      performance.clearMarks("luna-entrance-end");
      performance.mark("luna-entrance-end");
      bubbleEl.classList.remove("pop", "approval-handoff");
      // Restore the list's soft edges after the glass entrance.
      if (chatInFront()) els.messages.animate({ "--list-edge": ["0px", "14px"] }, { duration: 160, easing: "steps(3)" });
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
      if (chatStartup && !/^(?:settings(?::update)?|widget-draft|widget:\d+(?::(?:signed-in|settings))?)$/.test(mode)) {
        if (mode !== "chat" || !(await emptyChat)) await chatStartup;
      }
      if (request !== panelRequest) return;
      const show = (swap) => showMode(p, request, mode, began, sent, handoff, swap);
      // From what's on the glass now to a chat with news (the dots or "Reply" over her head): one
      // page turns into the other, however much has to change for it on the way.
      const turns = /^(?:reply|working)(?::|$)/.test(mode) && !handoff && !approvalActive && shown && !closing && bubbleEl.classList.contains("live");
      await (turns ? pageTransition(() => show(true)) : show(false));
    } finally {
      if (opening === attempt) opening = null;
    }
  }
  async function showMode(p, request, mode, began, sent, handoff, swap = false) {
    const toVersion = mode === "settings:update";
    if (toVersion) mode = "settings";
    let ready = p.ready;
    const reply = /^reply(?::(\d+))?$/.exec(mode);
    const working = /^working:(\d+)$/.exec(mode);
    pendingWidgetChat = null;
    if (working) {
      // Use the exact chat the notice pointed to, even if its request finished meanwhile.
      // If it was removed, leave the current panel alone rather than opening another chat.
      const routed = await routeToChat(Number(working[1]), request, { notice: true, handoff, ready });
      if (request !== panelRequest) return;
      if (!routed) {
        if (shown && bubbleEl.classList.contains("live")) showNote("That chat is no longer available.");
        else {
          shown = false;
          tuck().catch(() => {});
        }
        return;
      }
      mode = routed;
    } else if (reply) {
      // A restarted or prewarmed panel may not yet know an unread draft's name.
      // Resolve it before choosing between a single destination and the global list.
      if (!reply[1] && openChats.some((c) => c.unread && c.replyAvailable !== false && placeOf(c)?.kind === "unknown")) {
        await loadPendingDrafts().catch(() => {});
        if (request !== panelRequest) return;
      }
      const unread = openChats.filter((c) => c.unread && reachable(c));
      const target = reply[1] ? Number(reply[1]) : unread.length === 1 ? unread[0].id : null;
      // A timed notice is exact. A lingering notice only switches for a single unread chat.
      // Validate even the current ID, in case the chat was unlisted during the click.
      if (target === null && widgetChat) {
        await dropWidgetChat();
        if (request !== panelRequest) return;
      }
      mode = target === null ? "replies" : await routeToChat(target, request, { notice: true, ready }) || "reply-gone";
    }
    if (request !== panelRequest) return;
    ready = pendingWidgetChat?.ready || ready;
    // Already in that widget's or draft's chat: just show the requested conversation.
    if (pendingWidgetChat && shown && !closing && bubbleEl.classList.contains("live") && widgetChat?.id === pendingWidgetChat.place.id) {
      await openPendingWidgetChat(request);
      if (request === panelRequest) {
        setPicker(false);
        els.input.focus({ preventScroll: true });
        reportChatView();
      }
      return;
    }
    // chosen from her menu while it's out already showing just that: nothing to change
    const now = widgetChat ? (widgetChat.fromNew ? "widget-draft" : "widget-edit") :
      !els.draft.hidden ? "widget-draft" :
      !els.settings.hidden ? "settings" : widget ? `widget:${widget.index}${widgetPrefs.hidden ? "" : ":settings"}` :
      repliesOnly ? "replies" : "chat";
    if (!pendingWidgetChat && shown && !closing && bubbleEl.classList.contains("live") && mode.replace(/:signed-in$/, "") === now) {
      if (now === "chat") {
        if (reply || working) {
          closeBubbleMenu(false, false);
          closeList();
          hideCommands(true);
          reportChatView();
        }
        els.input.focus({ preventScroll: true });
      } else if (toVersion) showVersionSection();
      return;
    }
    // where Luna is now, before it counts as shown: it lays out there at once (never on her
    // old side first)
    if (p.anchor) setAnchor(p.anchor, !shown || closing);
    closing = false;
    shown = true;
    const before = performance.now();
    await present(mode, toVersion, request, ready, handoff, swap);
    if (request !== panelRequest) return;
    // how long from her click to its first frame on screen: only slow ones are noted
    requestAnimationFrame(() => {
      const now = performance.now(), total = sent ? Date.now() - sent : now - began;
      if (total > SLOW_MS) {
        const steps = `to the page ${Math.max(0, Math.round(total - (now - began)))} ms, getting ready ${Math.round(before - began)} ms, laying out ${Math.round(now - before)} ms`;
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
  $("btn-back").addEventListener("click", () => widgetChat ? void leaveWidgetChat({ freshNew: true }) : goBackToLuna());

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
    if (pickerOpen() && !repliesOnly) showAgentSettings();
    chatId = snap.chat;
    openChats = snap.chats || [];
    void refreshOpenTitles();
    sel = snap.selection;
    setMetrics(sel, snap.model, snap.context);
    busy = snap.busy;
    building = !!snap.building;
    buildWait = snap.buildWait;
    compacting = !!snap.compacting;
    currentUnread = !!snap.unread;
    noteTranscript(snap);
    waiting = (snap.items || []).some((i) => (i.role === "permission" || i.role === "question") && i.meta && i.meta.status === "pending");

    let changed = false;
    // An existing chat (including one opened by title search) can remain selected
    // without registering its folder in Projects.
    const restoring = !!sel.conversation || openChats.some(c => c.id === snap.chat);
    if (!restoring && !projects.some(p => samePath(p.path, sel.project))) {
      const next = projects[0]?.path || "";
      if (sel.project !== next) { sel.project = next; changed = true; }
    }
    renderProjects();
    const trees = sel.project === savedProject ? await savedTrees : null;
    if (trees) worktrees = trees;
    else await loadWorktrees();
    if (!worktrees.some(w => w.path === sel.worktree)) {
      if (restoring && sel.worktree) {
        worktrees.push({ path: sel.worktree, name: lastPart(sel.worktree) });
      } else {
        const next = defaultWorktree();
        if (sel.worktree !== next) {
          sel.worktree = next;
          sel.conversation = "";
          changed = true;
        }
      }
    }
    const agentInfo = agents.find((a) => a.id === sel.agent);
    if (!agentInfo || !agentInfo.available) {
      const firstOk = agents.find((a) => a.available);
      const next = firstOk?.id || (agentInfo ? sel.agent : "");
      if (next !== sel.agent) {
        sel.agent = next;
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
      renderLatest();
      updateNote();
    }
    renderAgentSetup();
    // The sidebar's history scan isn't needed to read or type in the current chat.
    loadConversations().catch((e) => showNote(String(e)));
    void pruneUnsent().catch(() => {});
  })().catch((e) => showNote(String(e))).finally(() => {
    if (freshChatDiscovering) showDiscovery(false);
    chatStartup = null;
  });
  (async () => {
    settings = await initialSettings;
    shortcuts = (settings.shortcuts || []).slice(0, maxShortcuts());
    archivedShortcuts = settings.archivedShortcuts || [];
    if (!fitOwners && Array.isArray(settings.shortcuts) && Array.isArray(settings.archivedShortcuts)) {
      pruneFitHeights([...settings.shortcuts, ...settings.archivedShortcuts]);
    }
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
