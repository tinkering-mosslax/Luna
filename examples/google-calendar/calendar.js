// What's on, by day. Luna owns the sign-in, the calendars you chose and every request; she asks you
// herself before an event is deleted.
(() => {
  const agenda = document.getElementById("agenda"), status = document.getElementById("status"), refresh = document.getElementById("refresh"), bar = document.getElementById("bar");
  const el = (name, text, cls) => {
    const node = document.createElement(name);
    if (text != null) node.textContent = text;
    if (cls) node.className = cls;
    return node;
  };
  const button = (text, act, named) => {
    const b = el("button", text, "btn small");
    b.type = "button";
    if (named) b.setAttribute("aria-label", named);
    b.addEventListener("click", act);
    return b;
  };
  const two = (n) => String(n).padStart(2, "0");
  const midnight = (d) => new Date(d.getFullYear(), d.getMonth(), d.getDate());
  const daysFrom = (d, n) => new Date(d.getFullYear(), d.getMonth(), d.getDate() + n);
  // An all-day event has dates, not times: they're the same day wherever you are.
  const dateOf = (s) => { const [y, m, d] = s.split("-").map(Number); return new Date(y, m - 1, d); };
  const dateText = (d) => `${String(d.getFullYear()).padStart(4, "0")}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
  const timeText = (d) => `${two(d.getHours())}:${two(d.getMinutes())}`;
  const clock = (d) => d.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const short = (d) => d.toLocaleDateString([], { month: "short", day: "numeric" });
  const can = (account, id) => account?.can.includes(id);
  const DAYS = 30;
  let data = null, last = "", from = null, loading = false, busy = false, editing = false;

  function dayName(day, today) {
    if (+day === +today) return "Today";
    if (+day === +daysFrom(today, 1)) return "Tomorrow";
    return day.toLocaleDateString([], { weekday: "long", month: "long", day: "numeric", ...(day.getFullYear() !== today.getFullYear() && { year: "numeric" }) });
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
  const accountOf = (e) => data.accounts.find((a) => a.id === e.account);
  const places = (may) => data.accounts.filter((a) => can(a, may)).flatMap((a) => a.calendars.map((c) => ({ account: a.id, calendar: c.id, name: data.accounts.length > 1 ? `${c.title} (${a.email})` : c.title })));

  // Luna said yes or no to it; the list is read again either way.
  async function change(act, done) {
    if (busy) return;
    busy = true;
    agenda.inert = true;
    status.textContent = "Saving…";
    let said = "";
    try {
      const result = await act();
      if (result.state === "applied") done?.();
      else if (result.state !== "cancelled") said = result.why;
    } catch (error) { said = error.message; }
    busy = false;
    agenda.inert = false;
    if (editing) status.textContent = said;
    else { await load(); if (said) status.textContent = said; }
  }

  function field(name, tag, type, value = "") {
    const box = el("label", name), input = el(tag);
    if (type) input.type = type;
    input.value = value;
    input.setAttribute("aria-label", name);
    box.append(input);
    return { box, input };
  }
  function picker(name, options) {
    const { box, input } = field(name, "select");
    for (const [value, text] of options) input.append(new Option(text, value));
    return { box, input };
  }
  function edit(event) {
    editing = true;
    status.textContent = "";
    const now = new Date(), base = from && from > now ? from : now;
    const start = event?.start || new Date(base.getFullYear(), base.getMonth(), base.getDate(), now.getHours() + 1);
    const end = event?.end || new Date(+start + 3600000);
    const title = field("Title", "input", "text", event?.title), where = field("Place", "input", "text", event?.location), notes = field("Notes", "textarea", "", event?.notes);
    const allDay = field("All day", "input", "checkbox");
    allDay.input.checked = !!event?.allDay;
    const lastDay = event?.allDay ? event.last : end;
    const day1 = field("From", "input", "date", dateText(start)), time1 = field("At", "input", "time", timeText(start));
    const day2 = field("To", "input", "date", dateText(lastDay)), time2 = field("Until", "input", "time", timeText(end));
    const options = places("calendar.change"), calendar = picker("Calendar", options.map((p, i) => [i, p.name]));
    const repeat = picker("Repeat", [["", "Doesn’t repeat"], ["day", "Every day"], ["weekday", "Every weekday"], ["week", "Every week"], ["month", "Every month"], ["year", "Every year"]]);
    const times = field("How many times (empty: no end)", "input", "number");
    times.input.min = 2;
    times.input.max = 730;
    const scope = picker("Change", [["", "This event"], ["all", "Every event of the series"]]);
    const times12 = [day1, time1, day2, time2], initial = () => times12.map((f) => f.input.value).join() + allDay.input.checked;
    const before = initial();
    const sync = () => {
      const all = scope.input.value === "all";
      time1.box.hidden = time2.box.hidden = allDay.input.checked || all;
      for (const f of [day1, day2, allDay]) f.box.hidden = all; // (a series keeps its days)
      times.box.hidden = !repeat.input.value;
    };
    for (const f of [allDay, scope, repeat]) f.input.addEventListener("change", sync);
    // (an end before the new start follows along)
    day1.input.addEventListener("change", () => { if (day2.input.value < day1.input.value) day2.input.value = day1.input.value; });
    const save = button("Save", () => {
      const fields = {}, all = scope.input.value === "all";
      if (!event || title.input.value !== event.title) fields.title = title.input.value;
      if (where.input.value !== (event?.location || "")) fields.location = where.input.value;
      if (notes.input.value !== (event?.notes || "")) fields.notes = notes.input.value;
      if (!all && (!event || initial() !== before)) {
        if (!day1.input.value || !day2.input.value || (!allDay.input.checked && (!time1.input.value || !time2.input.value))) return void (status.textContent = "Fill in the dates and times.");
        if (allDay.input.checked) Object.assign(fields, { start: day1.input.value, end: dateText(daysFrom(dateOf(day2.input.value), 1)) });
        else Object.assign(fields, { start: `${day1.input.value}T${time1.input.value}`, end: `${day2.input.value}T${time2.input.value}`, zone: Intl.DateTimeFormat().resolvedOptions().timeZone });
        if (fields.end <= fields.start && (allDay.input.checked || fields.end < fields.start)) return void (status.textContent = "It ends before it starts.");
      }
      if (!event && repeat.input.value) fields.repeat = { every: repeat.input.value, ...(times.input.value && { times: Number(times.input.value) }) };
      if (!Object.keys(fields).length) return close();
      const { account, calendar: id } = event || options[calendar.input.value];
      void change(() => event ? luna.eventEdit({ account, calendar: id, id: event.id, all, ...fields }) : luna.eventAdd({ account, calendar: id, ...fields }), () => { editing = false; });
    });
    save.classList.add("primary");
    const close = () => { editing = false; draw(); };
    const form = el("div", null, "edit"), acts = el("div", null, "acts");
    acts.append(save, button("Cancel", close));
    form.append(el("h2", event ? "Edit event" : "New event"));
    if (event?.repeats) form.append(scope.box);
    form.append(title.box);
    if (!event && options.length > 1) form.append(calendar.box);
    form.append(allDay.box, day1.box, time1.box, day2.box, time2.box);
    if (!event) form.append(repeat.box, times.box);
    form.append(where.box, notes.box, acts);
    sync();
    agenda.replaceChildren(form);
    title.input.focus();
  }

  function rowOf(e, names) {
    const row = el("li"), line = el("div", null, "line"), what = el("span", null, "what"), account = accountOf(e), at = { account: e.account, calendar: e.calendar, id: e.id };
    what.append(el("span", e.title));
    if (names.size > 1) what.append(el("small", names.get(`${e.account} ${e.calendar}`) || ""));
    if (e.location) what.append(el("small", e.location));
    if (e.repeats) what.append(el("small", "Repeats"));
    if (e.guests) what.append(el("small", e.guests === 1 ? "1 guest" : `${e.guests} guests`));
    if (e.notes) {
      const more = el("details");
      more.append(el("summary", "Notes"), el("p", e.notes, "notes"));
      what.append(more);
    }
    line.append(el("time", when(e)), what);
    row.append(line);
    const acts = el("div", null, "acts");
    if (e.yours && can(account, "calendar.change")) {
      acts.append(button("Edit", () => edit(e), `Edit: ${e.title}`));
      const others = account.calendars.filter((c) => c.id !== e.calendar);
      if (others.length && !e.repeats) {
        const to = el("select");
        to.setAttribute("aria-label", `Move to another calendar: ${e.title}`);
        to.append(new Option("Move to…", ""), ...others.map((c) => new Option(c.title, c.id)));
        to.addEventListener("change", () => { if (to.value) void change(() => luna.eventMove({ ...at, to: to.value })); });
        acts.append(to);
      }
    }
    if (can(account, "calendar.delete")) {
      acts.append(button("Delete", () => void change(() => luna.eventDelete(at)), `Delete: ${e.title}`));
      if (e.repeats) acts.append(button("Delete All", () => void change(() => luna.eventDelete({ ...at, all: true })), `Delete all: ${e.title}`));
    }
    if (acts.children.length) row.append(acts);
    return row;
  }

  function draw() {
    const now = new Date(), today = midnight(now), first = from || today, days = new Map();
    const names = new Map(data.accounts.flatMap((a) => a.calendars.map((c) => [`${a.id} ${c.id}`, c.title])));
    const events = data.events.map(read).filter((e) => from || e.end > now || +e.start === +e.end)
      .sort((a, b) => midnight(a.start) - midnight(b.start) || b.allDay - a.allDay || a.start - b.start);
    for (const e of events) {
      // (one that began earlier is still on: it's under the first day)
      const day = e.start < first ? first : midnight(e.start);
      if (!days.has(+day)) days.set(+day, { day, list: [] });
      days.get(+day).list.push(e);
    }
    const parts = [];
    for (const p of data.problems) parts.push(el("p", `${accountOf(p)?.email || "Account"}: ${p.why}`));
    for (const { day, list } of [...days.values()].sort((a, b) => a.day - b.day)) {
      const rows = el("ul", null, "rows");
      for (const e of list) rows.append(rowOf(e, names));
      parts.push(el("h2", dayName(day, today)), rows);
    }
    if (!events.length && !data.problems.length) parts.push(el("p", from ? "Nothing in these 30 days." : "Nothing in the next 30 days.", "empty"));
    if (data.more) parts.push(el("p", "There’s more in Google Calendar.", "empty"));
    agenda.replaceChildren(...parts);
    status.textContent = `${[...names.values()].join(", ")}${from ? `, ${short(from)} – ${short(daysFrom(from, DAYS - 1))}` : ""}`;
    add.hidden = !places("calendar.change").length;
    goTo.value = dateText(first);
  }
  function update(got, force = false) {
    const stamp = JSON.stringify(got);
    if (!force && stamp === last) return;
    data = got;
    last = stamp;
    draw();
  }
  // (what's coming up is asked for without days: Luna may have it already)
  const ask = (options) => luna.calendar({ ...(from && { from: from.toISOString(), to: daysFrom(from, DAYS).toISOString() }), ...options });
  let turn = 0;
  async function load(now = false) {
    const mine = ++turn;
    loading = true;
    refresh.disabled = true;
    status.textContent = "Loading events…";
    try {
      const got = await ask({ refresh: now });
      if (mine === turn) update(got, true);
    } catch (e) { if (mine === turn) status.textContent = e.message; }
    finally { if (mine === turn) { loading = false; refresh.disabled = false; } }
  }
  function show(day) {
    editing = false;
    from = day && +midnight(day) !== +midnight(new Date()) ? midnight(day) : null;
    void load();
  }
  const add = button("New Event", () => edit(null)), goTo = el("input");
  add.hidden = true;
  goTo.type = "date";
  goTo.setAttribute("aria-label", "Go to date");
  goTo.addEventListener("change", () => { if (goTo.value) show(dateOf(goTo.value)); });
  const step = (n) => show(daysFrom(from || midnight(new Date()), n * DAYS));
  bar.append(button("‹", () => step(-1), "Earlier"), button("Today", () => show(null)), button("›", () => step(1), "Later"), goTo, add);
  refresh.addEventListener("click", () => { editing = false; void load(true); });
  if (typeof luna.eventAdd === "function") {
    void load();
    luna.watchAccount(ask, (got) => update(got), () => !loading && !busy && !editing && !agenda.contains(document.activeElement));
  } else { refresh.hidden = bar.hidden = true; status.textContent = "This widget needs a newer Luna."; }
  luna.ready();
})();
