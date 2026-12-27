// Luna's hidden window for widgets' background pages (see src-tauri/src/background.rs).
// Each page runs sealed off in a frame with her kit, as a bubble's page does; this page
// answers what it asks, for its own bubble only, and passes on Luna's regular moment
// ("background-tick") when the page may do its work. Luna says which pages should run.
(() => {
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const pages = new Map();
  const keyOf = (j) => JSON.stringify([j.kind, j.target, j.url]);

  // Start the pages that should run; stop the ones that shouldn't (or were updated).
  function reconcile(jobs) {
    const want = new Map((Array.isArray(jobs) ? jobs : []).map((j) => [keyOf(j), j]));
    for (const [key, page] of pages) {
      if (!want.has(key)) {
        page.frame.remove();
        pages.delete(key);
      }
    }
    for (const [key, job] of want) {
      if (pages.has(key)) continue;
      const frame = document.createElement("iframe");
      frame.sandbox = "allow-scripts";
      frame.src = job.url;
      document.body.append(frame);
      pages.set(key, { job, frame });
    }
  }

  const tell = (page, m) => page.frame.contentWindow && page.frame.contentWindow.postMessage({ luna: 1, ...m }, "*");
  addEventListener("message", (e) => {
    const m = e.data;
    const page = [...pages.values()].find((p) => e.source === p.frame.contentWindow);
    if (!page || !m || m.luna !== 1) return;
    const key = { kind: page.job.kind, target: page.job.target };
    const answer = (promise) => promise.then((value) => tell(page, { re: m.id, value }), (err) => tell(page, { re: m.id, error: String(err) }));
    const d = m.data || {};
    switch (m.op) {
      case "hello":
        tell(page, { op: "look", vars: {}, dark: false, desktopNotices: page.job.notices === true, version: "" });
        break;
      case "read":
        answer(invoke("widget_read", key).then((k) => k.text));
        break;
      case "write":
        answer(invoke("widget_write", { ...key, text: String(m.data) }).then(() => undefined));
        break;
      case "preferences":
        answer(invoke("widget_preferences", { ...key, text: typeof m.data === "string" ? m.data : null }));
        break;
      case "fetch":
        answer(invoke("background_fetch", { ...key, url: String(m.data) }));
        break;
      case "cache":
        answer(invoke("background_cache", { ...key, op: String(d.op), name: String(d.name ?? ""),
          text: d.text == null ? null : String(d.text), url: d.url == null ? null : String(d.url) }));
        break;
      case "notify":
        answer(invoke("background_notify", { ...key, notices: m.data }));
        break;
      case "bubble":
        answer(invoke("widget_bubble", { ...key, op: String(d.op), message: d.message ?? null, id: d.id == null ? null : String(d.id) }));
        break;
      case "error":
        invoke("widget_error", { ...key, message: String(m.data).slice(0, 300) }).catch(() => {});
        break;
      default:
        // (what only a page on screen can do: saying, hopping, links, menus)
        if (m.id) tell(page, { re: m.id, error: "A background page can't do that." });
    }
  });

  listen("background-tick", (e) => {
    reconcile(e.payload);
    for (const page of pages.values()) tell(page, { op: "background-tick" });
  });
  invoke("background_jobs").then(reconcile).catch(() => {});
})();
