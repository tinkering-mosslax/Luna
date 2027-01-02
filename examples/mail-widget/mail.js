// Mail owns the list, open view and draft. The host owns grants, confirmations and provider calls.
(() => {
const root = document.getElementById("mail");
const status = document.getElementById("status");
const el = (name, text, cls) => {
  const node = document.createElement(name);
  if (text != null) node.textContent = text;
  if (cls) node.className = cls;
  return node;
};
function button(text, act, named) {
  const b = el("button", text, "btn small");
  b.type = "button";
  if (named) b.setAttribute("aria-label", named);
  b.addEventListener("click", act);
  return b;
}
const setStatus = (text = "") => { status.textContent = text; };
const label = (text, input) => { const item = el("label", text); item.append(input); return item; };
const account = (id) => data.accounts.find((a) => a.id === id);
const can = (a, id) => a?.can.includes(id);
const titleOf = (m) => m.subject || "(No subject)";
const sizeOf = (n) => n >= 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1000))} KB`;
function top(name, ...items) {
  const header = el("header");
  header.append(el("h1", name), ...items);
  return header;
}
const FOLDERS = [["inbox", "Inbox"], ["unread", "Unread"], ["starred", "Starred"], ["sent", "Sent"], ["archive", "Archive"], ["spam", "Spam"], ["trash", "Trash"]];
let data = { accounts: [], mail: [], problems: [], more: false }, revision = 0;
let listOpen = false, pending = 0, own = [];
const view = { folder: "inbox", account: undefined, search: "", pages: 1 };
// (the plain inbox is asked for without saying so: Luna has started on it already)
const asked = () => ({
  ...(view.folder !== "inbox" && { folder: view.folder }), ...(view.account && { account: view.account }),
  ...(view.search && { search: view.search }), ...(view.pages > 1 && { pages: view.pages }),
});
const read = (options) => luna.mail({ ...asked(), ...options });
const folderName = () => FOLDERS.find(([id]) => id === view.folder)?.[1]
  ?? own.find((o) => o.account === view.account)?.folders.find((f) => f.id === view.folder)?.name ?? "Mail";

async function load(note = "", refresh = false) {
  listOpen = false;
  const turn = ++revision;
  root.replaceChildren(top(folderName()));
  setStatus("Loading mail…");
  try {
    const fresh = await read({ refresh });
    if (turn !== revision) return;
    data = fresh;
    list();
    setStatus(note);
  } catch (e) {
    if (turn !== revision) return;
    root.replaceChildren(top(folderName(), button("Try Again", () => load())));
    setStatus(e.message);
  }
}
function look(next) {
  Object.assign(view, { pages: 1 }, next);
  void load();
}
function folders() {
  const pick = el("select");
  pick.setAttribute("aria-label", "Folder");
  for (const [id, name] of FOLDERS) pick.append(new Option(name, id));
  for (const { account: id, email, folders: some } of own) {
    if (!some.length) continue;
    const group = el("optgroup");
    group.label = own.length > 1 ? email : "Your folders";
    for (const f of some) group.append(new Option(f.name, JSON.stringify([id, f.id])));
    pick.append(group);
  }
  pick.value = view.account ? JSON.stringify([view.account, view.folder]) : view.folder;
  pick.addEventListener("change", () => {
    const [id, folder] = pick.value.startsWith("[") ? JSON.parse(pick.value) : [undefined, pick.value];
    look({ folder, account: id });
  });
  return pick;
}
function search() {
  const row = el("div", null, "search"), words = el("input");
  words.type = "search";
  words.placeholder = `Search ${folderName()}`;
  words.setAttribute("aria-label", "Search emails");
  words.value = view.search;
  const go = () => look({ search: words.value.trim() });
  words.addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.isComposing) go(); });
  row.append(words, button("Search", go));
  if (view.search) row.append(button("Clear", () => look({ search: "" })));
  return row;
}
function list() {
  listOpen = true;
  revision++;
  setStatus();
  const writers = data.accounts.filter((a) => can(a, "mail.send")), readers = data.accounts.filter((a) => can(a, "mail.see"));
  const actions = [button("Refresh", () => load("", true))];
  if (writers.length) actions.push(button("New Email", () => compose(writers)));
  root.replaceChildren(top(folderName(), ...actions));
  if (readers.length) root.append(folders());
  if (readers.some((a) => can(a, "mail.open"))) root.append(search());
  for (const problem of data.problems) root.append(el("p", `${account(problem.account)?.email || "Account"}: ${problem.why}`));
  if (!data.mail.length && !data.problems.length) {
    root.append(el("p", !readers.length ? "Inbox access is off. You can change it in Widget Settings."
      : view.search ? "Nothing found." : view.folder === "inbox" ? "No emails in your inbox." : "No emails here."));
  }
  const rows = el("ul");
  for (const message of data.mail) {
    const a = account(message.account), row = el("li", null, message.unread ? "unread" : "");
    const item = can(a, "mail.open") ? button("", () => open(message, item)) : el("div");
    item.className = "email";
    const who = view.folder === "sent" ? `To: ${message.to}` : message.from;
    item.append(el("strong", titleOf(message)), el("span", who), el("small", data.accounts.length > 1 ? a?.email || "" : ""));
    const marks = [message.unread && "Unread", message.starred && "★ Starred"].filter(Boolean);
    if (marks.length) item.append(el("small", marks.join(" · ")));
    if (Number.isFinite(message.at)) item.append(el("time", new Date(message.at).toLocaleString()));
    row.append(item, sorting(message, a));
    rows.append(row);
  }
  root.append(rows);
  if (data.more && view.pages < 8) root.append(button("Show Older", () => { view.pages++; void load(); }));
}
// What you can do with one email, in the list and when it's open.
function sorting(message, a) {
  const acts = el("footer"), about = titleOf(message);
  if (can(a, "mail.change")) {
    const mark = (text, as, done, to) => button(text, () => void change(() => luna.mailMark({ account: message.account, id: message.id, as, to }), done), `${text}: ${about}`);
    acts.append(message.starred ? mark("Unstar", "unstar") : mark("Star", "star"), message.unread ? mark("Mark Read", "read") : mark("Mark Unread", "unread"));
    if (["inbox", "unread", "starred"].includes(view.folder)) acts.append(mark("Archive", "archive", "Archived."));
    else if (view.folder !== "sent") acts.append(mark("To Inbox", "inbox", "Moved to your inbox."));
    const mine = own.find((o) => o.account === message.account)?.folders.filter((f) => f.id !== view.folder) || [];
    const to = el("select");
    to.setAttribute("aria-label", `Move: ${about}`);
    to.append(new Option("Move to…", ""));
    if (view.folder !== "spam") to.append(new Option("Spam", "spam"));
    for (const f of mine) to.append(new Option(f.name, f.id));
    to.addEventListener("change", () => {
      if (!to.value) return;
      const how = to.value === "spam" ? { as: "spam" } : { as: "move", to: to.value };
      void change(() => luna.mailMark({ account: message.account, id: message.id, ...how }), "Moved.");
    });
    acts.append(to);
  }
  if (can(a, "mail.delete") && view.folder !== "trash") acts.append(button("Move to Trash", () => void change(() => luna.mailTrash(message.account, message.id), "Moved to Trash."), `Move to Trash: ${about}`));
  return acts;
}
async function change(act, done = "") {
  if (pending) return;
  const turn = revision;
  pending++;
  root.inert = true;
  try {
    const result = await act();
    if (turn !== revision) return;
    if (result.state === "applied") await load(done);
    else if (result.state !== "cancelled") setStatus(result.why);
  } catch (e) { if (turn === revision) setStatus(e.message); }
  finally { pending--; root.inert = false; }
}
async function open(message, source) {
  listOpen = false;
  const turn = ++revision;
  source.disabled = true;
  setStatus("Opening email…");
  try {
    const got = await luna.mailOpen(message.account, message.id);
    if (turn !== revision) return;
    const a = account(message.account), actions = el("footer");
    // Opened is read, as on the website.
    if (message.unread && can(a, "mail.change")) {
      message.unread = false;
      luna.mailMark({ account: message.account, id: message.id, as: "read" }).catch(() => {});
    }
    if (can(a, "mail.send")) {
      const about = { message, got };
      if (got.to) actions.append(button("Reply", () => compose([a], { ...about, how: "answers" })));
      if (got.to && got.others) actions.append(button("Reply All", () => compose([a], { ...about, how: "answersAll" })));
      actions.append(button("Forward", () => compose([a], { ...about, how: "forwards" })));
    }
    const words = el("p", got.text || "There’s no plain text to display.", "message");
    root.replaceChildren(top(titleOf(message), button("Back to List", () => { list(); void load(); })), el("p", message.from), el("p", `To: ${message.to}`, "muted"), words, files(message, got), actions, sorting(message, a));
    setStatus();
  } catch (e) { if (turn === revision) { listOpen = true; setStatus(e.message); } }
  finally { source.disabled = false; }
}
function files(message, got) {
  const rows = el("ul", null, "files");
  got.files.forEach((file, n) => {
    const row = el("li");
    const save = button("Save", async () => {
      save.disabled = true;
      try {
        const result = await luna.mailSave({ account: message.account, id: message.id, file: n });
        if (result.state === "applied") setStatus(`Saved in Downloads as ${result.name}.`);
      } catch (e) { setStatus(e.message); }
      finally { save.disabled = false; }
    }, `Save ${file.name}`);
    row.append(el("span", `${file.name} (${sizeOf(file.size)})`), save);
    rows.append(row);
  });
  return rows;
}
function compose(writers, about = null) {
  listOpen = false;
  const turn = ++revision, how = about?.how, with_ = [];
  setStatus();
  const form = el("form"), from = el("select"), to = el("input"), cc = el("input"), bcc = el("input"), subject = el("input"), text = el("textarea");
  for (const a of writers) {
    const choice = el("option", a.email);
    choice.value = a.id;
    from.append(choice);
  }
  to.required = true;
  to.placeholder = cc.placeholder = bcc.placeholder = "name@example.com";
  if (about) {
    subject.value = how === "forwards" ? `Fwd: ${titleOf(about.message)}` : about.got.subject;
    subject.readOnly = true;
    if (how !== "forwards") {
      to.value = [about.got.to, how === "answersAll" && about.got.others].filter(Boolean).join(", ");
      to.readOnly = true;
    }
  }
  const attached = el("ul", null, "files");
  const showFiles = () => attached.replaceChildren(...with_.map((file) => {
    const row = el("li");
    row.append(el("span", `${file.name} (${sizeOf(file.size)})`), button("Remove", () => { with_.splice(with_.indexOf(file), 1); showFiles(); }, `Remove ${file.name}`));
    return row;
  }));
  const attach = button("Attach Files…", async () => {
    attach.disabled = true;
    try { with_.push(...await luna.mailAttach()); showFiles(); setStatus(); }
    catch (e) { setStatus(e.message); }
    finally { attach.disabled = false; }
  });
  const send = button("Review & Send", async () => {
    if (!form.reportValidity()) return;
    send.disabled = true;
    setStatus();
    try {
      const result = await luna.mailSend({ account: from.value, to: to.value, cc: cc.value, bcc: bcc.value, subject: subject.value, text: text.value,
        files: with_.map((f) => f.id), ...(about && { [how]: about.message.id }) });
      if (turn !== revision) return;
      if (result.state === "applied") { list(); setStatus("Sent."); }
      else if (result.state === "unknown") {
        setStatus("Luna couldn’t confirm the send. Check Sent before trying again.");
        send.textContent = "Review Unconfirmed Send";
      } else if (result.state !== "cancelled") setStatus(result.why);
    } catch (e) { if (turn === revision) setStatus(e.message); }
    finally { send.disabled = false; }
  }); // (not a submit: the private frame may not submit HTML forms)
  const footer = el("footer");
  footer.append(button("Discard Draft", list), attach, send);
  form.append(label("From", from), label("To", to), label("Cc", cc), label("Bcc", bcc), label("Subject", subject), label("Message", text));
  if (how === "forwards") form.append(el("p", `The original email${about.got.files.length ? " and its files go" : " goes"} along.`, "muted"));
  form.append(attached, footer);
  form.addEventListener("submit", (event) => event.preventDefault());
  root.replaceChildren(top({ answers: "Reply", answersAll: "Reply All", forwards: "Forward" }[how] || "New Email"), form);
  (about && how !== "forwards" ? text : to).focus();
}
if (typeof luna.mailFolders === "function") {
  void load().then(async () => {
    if (!data.accounts.some((a) => can(a, "mail.see"))) return;
    own = await luna.mailFolders().catch(() => []);
    if (listOpen && !root.contains(document.activeElement) && own.some((o) => o.folders.length)) list();
  });
  luna.watchAccount((options) => read(options), (answer) => {
    if (JSON.stringify(answer) === JSON.stringify(data)) return;
    data = answer;
    list();
  }, () => listOpen && !pending && !root.contains(document.activeElement));
} else root.append(el("p", "This Mail widget needs a newer Luna."));
luna.ready();
})();
