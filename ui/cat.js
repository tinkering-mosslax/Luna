// Purrca — the cat window: drawing, poses and a small "brain" that decides where to wander.
(() => {
  const T = window.__TAURI__;
  const invoke = T.core.invoke;
  const listen = T.event.listen;
  const win = T.window.getCurrentWindow();

  const stage = document.getElementById("stage");
  const bubble = document.getElementById("bubble");
  const bubbleText = document.getElementById("bubble-text");
  const hearts = document.getElementById("hearts");
  const SVGNS = "http://www.w3.org/2000/svg";

  // ---------- draw the fluff ----------
  function ring(group, cx, cy, rx, ry, n, r, inset) {
    const edge = [];
    const fur = [];
    for (let i = 0; i < n; i++) {
      const a = (i / n) * Math.PI * 2;
      const x = cx + Math.cos(a) * (rx - inset);
      const y = cy + Math.sin(a) * (ry - inset);
      // slight randomness so the fur looks natural
      const jitter = 0.85 + ((i * 37) % 10) / 40;
      edge.push([x, y, r * jitter + 1.6]);
      fur.push([x, y, r * jitter]);
    }
    for (const [x, y, rr] of edge) circle(group, x, y, rr, "fluff-edge");
    for (const [x, y, rr] of fur) circle(group, x, y, rr, "fluff");
  }
  function circle(group, x, y, r, cls) {
    const c = document.createElementNS(SVGNS, "circle");
    c.setAttribute("cx", x.toFixed(1));
    c.setAttribute("cy", y.toFixed(1));
    c.setAttribute("r", r.toFixed(1));
    c.setAttribute("class", cls);
    group.appendChild(c);
  }
  ring(document.getElementById("body-fluff"), 72, 89, 38, 19, 24, 8.5, 3);
  ring(document.getElementById("head-fluff"), 113, 70, 24, 21, 18, 8, 2);
  // tail: a fluffy curve going up and back from the body
  (() => {
    const g = document.getElementById("tail-fluff");
    const pts = [];
    for (let t = 0; t <= 1.0001; t += 0.1) {
      // quadratic bezier from base (40,92) via (6,86) to tip (22,44)
      const x = (1 - t) * (1 - t) * 40 + 2 * (1 - t) * t * 6 + t * t * 22;
      const y = (1 - t) * (1 - t) * 88 + 2 * (1 - t) * t * 82 + t * t * 42;
      pts.push([x, y, 9.5 - t * 2.5]);
    }
    for (const [x, y, r] of pts) circle(g, x, y, r + 1.6, "fluff-edge");
    for (const [x, y, r] of pts) circle(g, x, y, r, "fluff");
  })();

  // ---------- state ----------
  const st = { chatOpen: false, busy: false, unread: false, waiting: false, wander: true, floor: true };
  let pose = "sitting";
  let facingLeft = true;
  let held = false;
  let walking = false;
  let actionTimer = null;
  let walkSafety = null;
  let sitStreak = 0;

  function render() {
    const classes = [pose];
    if (facingLeft) classes.push("left");
    if (held) classes.push("held");
    stage.className = classes.join(" ");
    updateBubble();
  }
  function setPose(p) {
    pose = p;
    render();
  }

  function updateBubble() {
    bubble.className = "";
    if (held) {
      bubble.hidden = true;
      return;
    }
    if (st.waiting) {
      bubble.classList.add("alert");
      bubbleText.textContent = "?";
      bubble.title = "Your agent needs your OK";
    } else if (st.unread) {
      bubble.classList.add("alert");
      bubbleText.textContent = "!";
    } else if (st.busy) {
      bubble.classList.add("thinking");
      bubbleText.innerHTML = '<span class="dot"></span><span class="dot"></span><span class="dot"></span>';
    } else {
      bubble.hidden = true;
      return;
    }
    bubble.hidden = false;
  }

  // ---------- brain ----------
  const rand = (a, b) => a + Math.random() * (b - a);
  const clamp = (v, a, b) => Math.max(a, Math.min(b, v));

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

  function needsToStay() {
    return st.chatOpen || st.busy || st.unread || st.waiting;
  }

  async function next() {
    clearTimeout(actionTimer);
    if (held) return;
    if (needsToStay()) {
      await stopWalking();
      setPose(st.busy && !st.waiting && !st.unread ? "thinking" : "sitting");
      schedule(5000);
      return;
    }
    if (!st.wander) {
      await stopWalking();
      sitStreak++;
      setPose(sitStreak > 6 && Math.random() < 0.5 ? "sleeping" : "sitting");
      schedule(rand(8000, 20000));
      return;
    }
    const r = Math.random();
    if (r < 0.55 || sitStreak > 3) {
      sitStreak = 0;
      await walkSomewhere();
    } else if (r < 0.87) {
      sitStreak++;
      setPose("sitting");
      schedule(rand(4000, 11000));
    } else {
      sitStreak++;
      setPose("sleeping");
      schedule(rand(15000, 40000));
    }
  }

  async function walkSomewhere() {
    let s;
    try {
      s = await invoke("screen_info");
    } catch (_) {
      schedule(5000);
      return;
    }
    const minX = s.workX;
    const maxX = s.workX + s.workW - s.w;
    const floorY = s.workY + s.workH - s.h;
    const onFloor = Math.abs(s.y - floorY) < 8 * s.scale;
    let tx;
    let ty;
    if (st.floor) {
      ty = floorY;
    } else {
      // Roam anywhere, but come back down to the floor fairly often.
      ty = Math.random() < (onFloor ? 0.35 : 0.5) ? floorY : rand(s.workY, floorY);
    }
    const dist = rand(140, 620) * s.scale * (Math.random() < 0.5 ? -1 : 1);
    tx = clamp(s.x + dist, minX, maxX);
    if (Math.abs(tx - s.x) < 40 * s.scale) tx = clamp(s.x - dist, minX, maxX);
    if (Math.abs(tx - s.x) < 10 && Math.abs(ty - s.y) < 10) {
      setPose("sitting");
      schedule(4000);
      return;
    }
    facingLeft = tx < s.x;
    const speed = rand(48, 72); // logical px per second
    walking = true;
    setPose("walking");
    try {
      await invoke("walk_to", { x: tx, y: ty, speed });
    } catch (_) {
      walking = false;
      schedule(5000);
      return;
    }
    // Safety net in case the "arrived" event is missed.
    const ms = (Math.hypot(tx - s.x, ty - s.y) / (speed * s.scale * 0.3)) * 1000 + 4000;
    clearTimeout(walkSafety);
    walkSafety = setTimeout(() => {
      if (walking) {
        walking = false;
        next();
      }
    }, ms);
  }

  listen("walk-done", () => {
    if (!walking) return;
    walking = false;
    clearTimeout(walkSafety);
    setPose("sitting");
    schedule(rand(1500, 5000));
  });

  // ---------- status from the agent ----------
  function applyStatus(p) {
    const before = needsToStay();
    if ("busy" in p) st.busy = !!p.busy;
    if ("unread" in p) st.unread = !!p.unread;
    if ("waitingForYou" in p) st.waiting = !!p.waitingForYou;
    const after = needsToStay();
    render();
    if (after !== before) {
      if (after) next();
      else schedule(1500);
    } else if (after) {
      setPose(st.busy && !st.waiting && !st.unread ? "thinking" : "sitting");
    }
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
  listen("chat-opened", () => {
    st.chatOpen = true;
    next();
  });
  listen("chat-closed", () => {
    st.chatOpen = false;
    schedule(2000);
  });
  listen("settings-changed", (e) => {
    const s = e.payload || {};
    st.wander = s.wander !== false;
    st.floor = s.stayOnFloor !== false;
    next();
  });

  // ---------- mouse: click to chat, drag to carry ----------
  let down = null;
  let dragEndTimer = null;
  let dragging = false;
  let unlistenMove = null;

  stage.addEventListener("mousedown", (e) => {
    if (e.button !== 0) return;
    down = { x: e.screenX, y: e.screenY };
  });
  stage.addEventListener("mousemove", async (e) => {
    if (!down || dragging) return;
    if (Math.abs(e.screenX - down.x) + Math.abs(e.screenY - down.y) < 5) return;
    dragging = true;
    down = null;
    clearTimeout(actionTimer);
    await stopWalking();
    held = true;
    render();
    const finish = () => {
      if (!dragging) return;
      dragging = false;
      held = false;
      if (unlistenMove) {
        unlistenMove();
        unlistenMove = null;
      }
      setPose("sitting");
      invoke("cat_dropped").catch(() => {});
      schedule(rand(3000, 6000));
    };
    try {
      unlistenMove = await win.onMoved(() => {
        clearTimeout(dragEndTimer);
        dragEndTimer = setTimeout(finish, 450);
      });
    } catch (_) {}
    dragEndTimer = setTimeout(finish, 1500);
    try {
      await win.startDragging();
    } catch (_) {}
    // On some systems startDragging resolves when the drag ends.
    clearTimeout(dragEndTimer);
    dragEndTimer = setTimeout(finish, 450);
  });
  window.addEventListener("mouseup", (e) => {
    if (e.button !== 0 || !down) return;
    down = null;
    if (dragging) return;
    stage.classList.add("hop");
    setTimeout(() => stage.classList.remove("hop"), 460);
    invoke("toggle_chat").catch(() => {});
  });
  stage.addEventListener("contextmenu", (e) => e.preventDefault());

  // petting: hearts while the mouse rests on the cat
  let petTimer = null;
  stage.addEventListener("mouseenter", () => {
    clearInterval(petTimer);
    petTimer = setInterval(() => {
      if (held || hearts.childElementCount > 2) return;
      const h = document.createElement("span");
      h.className = "heart";
      h.textContent = "♥";
      h.style.left = `${rand(40, 75)}%`;
      h.style.top = `${rand(20, 40)}%`;
      hearts.appendChild(h);
      setTimeout(() => h.remove(), 1500);
    }, 700);
  });
  stage.addEventListener("mouseleave", () => clearInterval(petTimer));

  // occasional tail swish while sitting
  (function flick() {
    if (pose === "sitting" || pose === "thinking") {
      stage.classList.add("flick");
      setTimeout(() => stage.classList.remove("flick"), 1900);
    }
    setTimeout(flick, rand(5000, 11000));
  })();

  // blinking
  (function blink() {
    if (pose !== "sleeping") {
      stage.classList.add("blink");
      setTimeout(() => stage.classList.remove("blink"), 140);
    }
    setTimeout(blink, rand(2500, 6000));
  })();

  // ---------- start ----------
  (async () => {
    try {
      const s = await invoke("get_settings");
      st.wander = s.wander !== false;
      st.floor = s.stayOnFloor !== false;
    } catch (_) {}
    try {
      const snap = await invoke("get_snapshot");
      st.busy = snap.busy;
      st.unread = snap.unread;
    } catch (_) {}
    render();
    schedule(1500);
  })();
})();
