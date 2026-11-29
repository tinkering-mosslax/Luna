// Luna — the webview cat (used where the native Windows cat isn't available).
// Same pixel sprite and speech as the native one; walking is done by the Rust walker.
(() => {
  const T = window.__TAURI__;
  const invoke = T.core.invoke;
  const listen = T.event.listen;
  const win = T.window.getCurrentWindow();

  const canvas = document.getElementById("cat");
  const ctx = canvas.getContext("2d");
  const bubble = document.getElementById("bubble");
  const zzz = document.getElementById("zzz");

  // ---------- sprite sheet ----------
  let sheet = null;
  let meta = { w: 19, h: 15, frames: [] };
  const img = new Image();
  img.src = "luna-sheet.png";
  img.onload = () => {
    sheet = img;
    paint();
  };
  fetch("luna-sheet.json")
    .then((r) => r.json())
    .then((m) => {
      meta = m;
      paint();
    })
    .catch(() => {});

  // ---------- state ----------
  const st = { chatOpen: false, busy: false, unread: false, waiting: false, wander: true };
  let pose = "sit"; // sit | walk | sleep | held
  let left = true;
  let blinkUntil = 0;
  let earUntil = 0;
  let walking = false;
  let held = false;
  let actionTimer = null;
  let walkSafety = null;
  let walkStart = 0;
  let speechUntil = 0;
  let hoverTimer = null;

  const rand = (a, b) => a + Math.random() * (b - a);
  const clamp = (v, a, b) => Math.max(a, Math.min(b, v));

  function frameName(now) {
    if (pose === "held") return "HELD_0";
    if (pose === "sleep") return "SLEEP_0";
    if (pose === "walk") return "WALK_" + (Math.floor((now - walkStart) / 150) % 2);
    if (now < earUntil) return "EAR_0";
    if (now < blinkUntil) return "BLINK_0";
    return "SIT_0";
  }

  function paint() {
    const now = performance.now();
    ctx.clearRect(0, 0, canvas.width, canvas.height);
    const k = meta.frames.indexOf(frameName(now));
    if (!sheet || k < 0) return;
    ctx.save();
    if (left) {
      ctx.translate(canvas.width, 0);
      ctx.scale(-1, 1);
    }
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(sheet, k * meta.w, 0, meta.w, meta.h, 0, 0, meta.w, meta.h);
    ctx.restore();
    zzz.classList.toggle("on", pose === "sleep");
    canvas.classList.toggle("held", held);
  }

  (function loop() {
    paint();
    // only animate quickly while walking; otherwise a few times a second is plenty
    setTimeout(() => requestAnimationFrame(loop), pose === "walk" ? 0 : 120);
  })();

  // ---------- bubbles ----------
  let statusText = "";
  function showBubble(text) {
    bubble.textContent = text;
    bubble.hidden = false;
    bubble.classList.remove("hiding");
  }
  function hideBubble() {
    bubble.classList.add("hiding");
    setTimeout(() => {
      if (bubble.classList.contains("hiding")) bubble.hidden = true;
    }, 200);
  }
  function refreshStatus() {
    if (performance.now() < speechUntil) return;
    if (held) return hideBubble();
    statusText = st.waiting ? "?" : st.unread ? "!" : st.busy ? "•••" : "";
    if (statusText) showBubble(statusText);
    else hideBubble();
  }
  listen("say", (e) => {
    const { text, ms } = e.payload || {};
    if (!text) return;
    speechUntil = performance.now() + (ms || 4000);
    showBubble(text);
    setTimeout(refreshStatus, (ms || 4000) + 20);
  });

  // ---------- brain ----------
  function schedule(ms) {
    clearTimeout(actionTimer);
    actionTimer = setTimeout(next, ms);
  }
  async function stopWalking() {
    clearTimeout(walkSafety);
    if (walking) {
      walking = false;
      try { await invoke("walk_stop"); } catch (_) {}
    }
  }
  const needsToStay = () => st.chatOpen || st.busy || st.unread || st.waiting;

  async function next() {
    clearTimeout(actionTimer);
    if (held) return;
    if (needsToStay() || !st.wander) {
      await stopWalking();
      pose = !st.wander && Math.random() < 0.3 ? "sleep" : "sit";
      schedule(needsToStay() ? 5000 : rand(8000, 20000));
      return;
    }
    const r = Math.random();
    if (r < 0.78) await walkSomewhere();
    else if (r < 0.93) {
      pose = "sit";
      schedule(rand(1500, 5000));
    } else {
      pose = "sleep";
      schedule(rand(12000, 30000));
    }
  }

  async function walkSomewhere() {
    let s;
    try { s = await invoke("screen_info"); } catch (_) { schedule(5000); return; }
    const minX = s.workX;
    const maxX = s.workX + s.workW - s.w;
    const maxY = s.workY + s.workH - s.h;
    // anywhere on the screen: sometimes far, sometimes nearby
    let tx, ty;
    if (Math.random() < 0.5) {
      tx = rand(minX, maxX);
      ty = rand(s.workY, maxY);
    } else {
      const a = Math.random() * Math.PI * 2;
      const d = rand(150, 480) * s.scale;
      tx = clamp(s.x + Math.cos(a) * d, minX, maxX);
      ty = clamp(s.y + Math.sin(a) * d * 0.7, s.workY, maxY);
    }
    if (Math.hypot(tx - s.x, ty - s.y) < 12) { pose = "sit"; schedule(2000); return; }
    left = tx < s.x;
    const speed = rand(42, 60);
    walking = true;
    walkStart = performance.now();
    pose = "walk";
    try { await invoke("walk_to", { x: tx, y: ty, speed }); } catch (_) { walking = false; schedule(5000); return; }
    clearTimeout(walkSafety);
    walkSafety = setTimeout(() => { if (walking) { walking = false; next(); } }, (Math.hypot(tx - s.x, ty - s.y) / (speed * s.scale * 0.3)) * 1000 + 4000);
  }

  listen("walk-done", () => {
    if (!walking) return;
    walking = false;
    clearTimeout(walkSafety);
    pose = "sit";
    schedule(rand(800, 3000));
  });

  // little life signs
  (function blink() {
    if (pose === "sit") blinkUntil = performance.now() + 140;
    setTimeout(blink, rand(2500, 6000));
  })();
  (function ear() {
    if (pose === "sit") earUntil = performance.now() + 260;
    setTimeout(ear, rand(7000, 16000));
  })();

  // ---------- status from the app ----------
  function applyStatus(p) {
    const before = needsToStay();
    if ("busy" in p) st.busy = !!p.busy;
    if ("unread" in p) st.unread = !!p.unread;
    if ("waitingForYou" in p) st.waiting = !!p.waitingForYou;
    refreshStatus();
    if (needsToStay() !== before) needsToStay() ? next() : schedule(1500);
  }
  listen("chat", (e) => {
    const p = e.payload || {};
    if (p.kind === "status") applyStatus(p);
    if (p.kind === "reset" && p.snapshot) {
      applyStatus({
        busy: p.snapshot.busy,
        unread: p.snapshot.unread,
        waitingForYou: (p.snapshot.items || []).some((i) => i.role === "permission" && i.meta && i.meta.status === "pending"),
      });
    }
  });
  listen("chat-opened", () => { st.chatOpen = true; next(); });
  listen("chat-closed", () => { st.chatOpen = false; schedule(2000); });
  listen("settings-changed", (e) => {
    st.wander = (e.payload || {}).wander !== false;
    next();
  });

  // ---------- mouse: click to chat, drag to carry, rest to pet ----------
  let down = null;
  let dragging = false;
  let dragEnd = null;
  let unlistenMove = null;
  canvas.addEventListener("mousedown", (e) => {
    if (e.button === 0) down = { x: e.screenX, y: e.screenY };
  });
  canvas.addEventListener("mousemove", async (e) => {
    if (!down || dragging) return;
    if (Math.abs(e.screenX - down.x) + Math.abs(e.screenY - down.y) < 5) return;
    dragging = true;
    down = null;
    clearTimeout(actionTimer);
    await stopWalking();
    held = true;
    pose = "held";
    refreshStatus();
    invoke("cat_moment", { name: "picked" }).catch(() => {});
    const finish = () => {
      if (!dragging) return;
      dragging = false;
      held = false;
      pose = "sit";
      if (unlistenMove) { unlistenMove(); unlistenMove = null; }
      invoke("cat_dropped").catch(() => {});
      refreshStatus();
      schedule(rand(3000, 6000));
    };
    try {
      unlistenMove = await win.onMoved(() => {
        clearTimeout(dragEnd);
        dragEnd = setTimeout(finish, 450);
      });
    } catch (_) {}
    dragEnd = setTimeout(finish, 1500);
    try { await win.startDragging(); } catch (_) {}
    clearTimeout(dragEnd);
    dragEnd = setTimeout(finish, 450);
  });
  window.addEventListener("mouseup", (e) => {
    if (e.button !== 0 || !down) return;
    down = null;
    if (dragging) return;
    if (pose === "sleep") pose = "sit";
    canvas.animate([{ transform: "translate(-50%, 0)" }, { transform: "translate(-50%, -18px)" }, { transform: "translate(-50%, 0)" }], { duration: 420, easing: "cubic-bezier(.3,.7,.4,1)" });
    invoke("toggle_chat").catch(() => {});
  });
  canvas.addEventListener("mouseenter", () => {
    clearTimeout(hoverTimer);
    hoverTimer = setTimeout(() => invoke("cat_moment", { name: "purr" }).catch(() => {}), 1500);
  });
  canvas.addEventListener("mouseleave", () => clearTimeout(hoverTimer));
  canvas.addEventListener("contextmenu", (e) => e.preventDefault());

  // ---------- start ----------
  (async () => {
    try { st.wander = (await invoke("get_settings")).wander !== false; } catch (_) {}
    try {
      const snap = await invoke("get_snapshot");
      st.busy = snap.busy;
      st.unread = snap.unread;
    } catch (_) {}
    refreshStatus();
    schedule(1500);
  })();
})();
