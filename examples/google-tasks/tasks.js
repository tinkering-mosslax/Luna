// Your tasks, list by list. Luna owns the sign-in, the lists you chose and every request; she
// asks you herself before anything is deleted.
(() => {
  const main = document.getElementById("tasks"), status = document.getElementById("status"), refresh = document.getElementById("refresh");
  const el = (tag, text, cls) => {
    const node = document.createElement(tag);
    if (text != null) node.textContent = text;
    if (cls) node.className = cls;
    return node;
  };
  const button = (text, act, cls = "btn small") => {
    const b = el("button", text, cls);
    b.type = "button";
    b.addEventListener("click", act);
    return b;
  };
  const field = (tag, name, value = "", type) => {
    const input = el(tag);
    if (type) input.type = type;
    input.value = value;
    input.setAttribute("aria-label", name);
    if (type !== "date") input.placeholder = name;
    return input;
  };
  const due = (s) => {
    const [year, month, day] = s.split("-").map(Number);
    const civil = new Date(0);
    civil.setUTCFullYear(year, month - 1, day);
    return civil.toLocaleDateString([], { year: "numeric", month: "short", day: "numeric", timeZone: "UTC" });
  };
  const can = (account, id) => account.can?.includes(id);
  // What you're writing stays through a refresh; nothing is redrawn under it.
  let data = null, last = "", busy = false, editing = null, note = "";
  const drafts = new Map();

  async function change(act, done) {
    if (busy) return;
    busy = true;
    main.inert = true;
    status.textContent = "Saving…";
    let said = "";
    try {
      const result = await act();
      if (result.state === "applied") done?.();
      else if (result.state !== "cancelled") said = result.why;
    } catch (error) { said = error.message; }
    busy = false;
    main.inert = false;
    await load(false);
    if (said || note) status.textContent = said || note;
    note = "";
  }

  function editor(at, task) {
    const form = el("div", null, "edit"), title = field("input", "Title", task.title, "text"), notes = field("textarea", "Notes", task.notes), day = field("input", "Due date", task.due || "", "date");
    const save = () => {
      // (only what you changed: the rest stays exactly as Google has it)
      const next = {};
      if (title.value !== task.title) next.title = title.value;
      if (notes.value !== task.notes) next.notes = notes.value;
      if (day.value !== (task.due || "")) next.due = day.value;
      if (!Object.keys(next).length) { editing = null; return draw(); }
      void change(() => luna.taskEdit({ ...at, id: task.id, ...next }), () => { editing = null; });
    };
    title.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.isComposing) save(); });
    const row = el("div", null, "acts");
    row.append(button("Save", save, "btn small primary"), button("Cancel", () => { editing = null; draw(); }));
    form.append(title, notes, day, row);
    return form;
  }

  function rowOf(account, list, task, beside, nested) {
    const at = { account: account.id, list: list.id }, row = el("li", null, nested ? "nested" : ""), writes = can(account, "tasks.change");
    if (editing === task.id) { row.append(editor(at, task)); return row; }
    const line = el("div", null, "line");
    if (writes) {
      const box = el("input");
      box.type = "checkbox";
      box.checked = task.completed;
      box.setAttribute("aria-label", `Completed: ${task.title}`);
      box.addEventListener("change", () => void change(() => luna.taskEdit({ ...at, id: task.id, completed: box.checked })));
      line.append(box);
    }
    const what = el("div", null, task.completed ? "what done" : "what");
    what.append(el("span", task.title));
    if (task.notes) what.append(el("small", task.notes, "notes"));
    const detail = [task.completed && "Completed", task.due && "Due " + due(task.due)].filter(Boolean);
    if (detail.length) what.append(el("small", detail.join(" · ")));
    line.append(what);
    row.append(line);
    const acts = el("div", null, "acts"), named = (b, text) => { b.setAttribute("aria-label", `${text}: ${task.title}`); return b; };
    if (writes) {
      const i = beside.indexOf(task), parent = task.parent || undefined;
      acts.append(named(button("Edit", () => { editing = task.id; draw(); main.querySelector(".edit input")?.focus(); }), "Edit"));
      if (!task.completed && i > 0) acts.append(named(button("Up", () => void change(() => luna.taskMove({ ...at, id: task.id, parent, previous: beside[i - 2]?.id }))), "Move up"));
      if (!task.completed && i < beside.length - 1) acts.append(named(button("Down", () => void change(() => luna.taskMove({ ...at, id: task.id, parent, previous: beside[i + 1].id }))), "Move down"));
      if (!nested && account.lists.length > 1) {
        const to = el("select");
        to.setAttribute("aria-label", `Move to another list: ${task.title}`);
        to.append(new Option("Move to…", ""));
        for (const other of account.lists) if (other.id !== list.id) to.append(new Option(other.title, other.id));
        to.addEventListener("change", () => { if (to.value) void change(() => luna.taskMove({ ...at, id: task.id, to: to.value })); });
        acts.append(to);
      }
    }
    if (can(account, "tasks.delete")) acts.append(named(button("Delete", () => void change(() => luna.taskDelete({ ...at, id: task.id }))), "Delete"));
    if (acts.children.length) row.append(acts);
    return row;
  }

  // A list's own name, and the list itself.
  function listActs(account, list) {
    const at = { account: account.id, list: list.id }, acts = el("div", null, "acts"), key = `list ${list.id}`;
    const named = (b, text) => { b.setAttribute("aria-label", `${text}: ${list.title}`); return b; };
    if (editing === key) {
      const title = field("input", "List name", list.title, "text");
      const save = () => void change(() => luna.taskListRename({ ...at, title: title.value }), () => { editing = null; });
      title.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.isComposing) save(); });
      acts.append(title, button("Save", save, "btn small primary"), button("Cancel", () => { editing = null; draw(); }));
      return acts;
    }
    if (can(account, "tasks.change")) acts.append(named(button("Rename", () => { editing = key; draw(); main.querySelector('[aria-label="List name"]')?.focus(); }), "Rename list"));
    if (can(account, "tasks.delete")) acts.append(named(button("Delete List", () => void change(() => luna.taskListDelete(at))), "Delete list"));
    return acts;
  }
  function newList(account) {
    const input = field("input", data.accounts.length > 1 ? `New list in ${account.email}` : "New list", "", "text"), row = el("div", null, "add");
    input.maxLength = 1024;
    const add = () => { if (input.value.trim()) void change(() => luna.taskListAdd({ account: account.id, title: input.value }), () => { note = "List added. Turn it on with the Accounts button to see it here."; }); };
    input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.isComposing) add(); });
    row.append(input, button("Add List", add));
    return row;
  }

  function adder(account, list) {
    const at = { account: account.id, list: list.id }, key = JSON.stringify(at), input = field("input", `Add a task to ${list.title}`, drafts.get(key), "text"), row = el("div", null, "add");
    input.maxLength = 1024;
    const add = () => { if (input.value.trim()) void change(() => luna.taskAdd({ ...at, title: input.value }), () => { drafts.delete(key); }); };
    input.addEventListener("input", () => drafts.set(key, input.value));
    input.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.isComposing) add(); });
    row.append(input, button("Add", add, "btn small primary"));
    return row;
  }

  function draw() {
    const parts = [];
    for (const account of data.accounts) for (const list of account.lists) {
      const head = el("h2", list.title);
      if (data.accounts.length > 1) head.append(el("small", account.email));
      parts.push(head, listActs(account, list));
      const error = data.problems.find((p) => p.account === account.id && p.list === list.id);
      if (error) { parts.push(el("p", error.why)); continue; }
      if (can(account, "tasks.change")) parts.push(adder(account, list));
      const mine = data.tasks.filter((t) => t.account === account.id && t.list === list.id).sort((a, b) => (a.position < b.position ? -1 : a.position > b.position ? 1 : 0));
      const ids = new Set(mine.map((t) => t.id)), under = (id) => mine.filter((t) => (ids.has(t.parent) ? t.parent : null) === id);
      const rows = el("ul", null, "rows");
      for (const done of [false, true]) {
        const top = under(null).filter((t) => t.completed === done);
        for (const task of top) {
          rows.append(rowOf(account, list, task, top, false));
          const below = under(task.id);
          for (const one of below) rows.append(rowOf(account, list, one, below.filter((t) => t.completed === one.completed), true));
        }
      }
      parts.push(rows.children.length ? rows : el("p", "No tasks in this list.", "empty"));
    }
    for (const account of data.accounts) if (can(account, "tasks.change")) parts.push(newList(account));
    if (data.more) parts.push(el("p", "There are more tasks in Google Tasks.", "empty"));
    main.replaceChildren(...parts);
  }
  function update(got, force = false) {
    const stamp = JSON.stringify(got);
    if (!force && stamp === last) return;
    data = got;
    last = stamp;
    draw();
  }
  let loading = false;
  async function load(refreshNow) {
    loading = true;
    refresh.disabled = true;
    status.textContent = "Loading tasks…";
    try { update(await luna.tasks({ refresh: refreshNow }), true); status.textContent = ""; }
    catch (error) { status.textContent = error.message; }
    finally { loading = false; refresh.disabled = false; }
  }
  const quiet = () => !loading && !busy && !editing && !main.contains(document.activeElement);
  refresh.addEventListener("click", () => { editing = null; void load(true); });
  if (typeof luna.taskAdd === "function") {
    void load(false);
    luna.watchAccount(luna.tasks, update, quiet);
  } else { refresh.hidden = true; status.textContent = "This widget needs a newer Luna."; }
  luna.ready();
})();
