// What's coming up, by day. Luna owns the sign-in, the calendar you chose and every request.
(() => {
  const agenda = document.getElementById("agenda"), status = document.getElementById("status"), refresh = document.getElementById("refresh");
  const el = (name, text, cls) => {
    const node = document.createElement(name);
    if (text != null) node.textContent = text;
    if (cls) node.className = cls;
    return node;
  };
  const midnight = (d) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
  const daysFrom = (d, n) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
  // An all-day event has dates, not times: they're the same day wherever you are.
  const dateOf = (s) => { const [y, m, d] = s.split("-").map(Number); return new Date(y, m - 1, d); };
  const clock = (d) => d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const short = (d) => d.toLocaleDateString([], { month: "short", day: "numeric" });

  function dayName(day, today) {
    if (+day === +today) return "Today";
    if (+day === +daysFrom(today, 1)) return "Tomorrow";
    return day.toLocaleDateString([], { weekday: "long", month: "long", day: "numeric" });
  }
  function read(e) {
    const start = e.allDay ? dateOf(e.start) : new Date(e.start), end = e.allDay ? dateOf(e.end) : new Date(e.end);
    return { ...e, start, end, last: e.allDay ? daysFrom(end, -1) : end };
  }
  function when(e) {
    const oneDay = +midnight(e.start) === +midnight(e.last);
    if (e.allDay) return oneDay ? "All day" : `All day, to ${short(e.last)}`;
    if (+e.start === +e.end) return clock(e.start);
    return oneDay ? `${clock(e.start)} – ${clock(e.end)}` : `${clock(e.start)}, to ${short(e.end)}`;
  }

  function draw(data) {
    const now = new Date(), today = midnight(now), days = new Map();
    const names = new Map(data.accounts.map((a) => [a.id, a.calendar]));
    const events = data.events.map(read).filter((e) => e.end > now || +e.start === +e.end)
      .sort((a, b) => midnight(a.start) - midnight(b.start) || b.allDay - a.allDay || a.start - b.start);
    for (const e of events) {
      // (one that began earlier is still on: it's under today)
      const day = e.start < today ? today : midnight(e.start);
      if (!days.has(+day)) days.set(+day, { day, list: [] });
      days.get(+day).list.push(e);
    }
    const parts = [];
    for (const p of data.problems) parts.push(el("p", `${data.accounts.find((a) => a.id === p.account)?.email || "Account"}: ${p.why}`));
    for (const { day, list } of [...days.values()].sort((a, b) => a.day - b.day)) {
      const rows = el("ul", null, "rows");
      for (const e of list) {
        const row = el("li"), what = el("span", null, "what");
        what.append(el("span", e.title));
        if (names.size > 1) what.append(el("small", names.get(e.account) || ""));
        row.append(el("time", when(e)), what);
        rows.append(row);
      }
      parts.push(el("h2", dayName(day, today)), rows);
    }
    if (!events.length && !data.problems.length) parts.push(el("p", "Nothing in the next 30 days.", "empty"));
    if (data.more) parts.push(el("p", "There’s more in Google Calendar.", "empty"));
    agenda.replaceChildren(...parts);
    status.textContent = data.accounts.map((a) => a.calendar).join(", ");
  }

  async function load() {
    refresh.disabled = true;
    status.textContent = "Loading events…";
    try { draw(await luna.calendar()); }
    catch (e) { status.textContent = e.message; }
    finally { refresh.disabled = false; }
  }
  refresh.addEventListener("click", load);
  if (typeof luna.calendar === "function") void load();
  else { refresh.hidden = true; status.textContent = "This widget needs a newer Luna."; }
  luna.ready();
})();
