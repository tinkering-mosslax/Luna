// Mail owns the list, open view and draft. The host owns grants, confirmations and provider calls.
(() => {
const root = document.getElementById("mail");
const status = document.getElementById("status");
const el = (name, text) => {
  const node = document.createElement(name);
  if (text != null) node.textContent = text;
  return node;
};
function button(text, act) {
  const b = el("button", text);
  b.type = "button";
  b.addEventListener("click", act);
  return b;
}
const setStatus = (text = "") => { status.textContent = text; };
const label = (text, input) => { const item = el("label", text); item.append(input); return item; };
const account = (id) => data.accounts.find((a) => a.id === id);
const can = (a, id) => a?.can.includes(id);
const titleOf = (m) => m.subject || "(No subject)";
function top(name, ...items) {
  const header = el("header");
  header.append(el("h1", name), ...items);
  return header;
}
let data = { accounts: [], mail: [], problems: [] }, revision = 0;
async function load(note = "") {
  const turn = ++revision;
  root.replaceChildren(top("Inbox"));
  setStatus("Loading mail…");
  try {
    const fresh = await luna.mail();
    if (turn !== revision) return;
    data = fresh;
    inbox();
    setStatus(note);
  } catch (e) {
    if (turn !== revision) return;
    root.replaceChildren(top("Inbox", button("Try Again", () => load())));
    setStatus(e.message);
  }
}
function inbox() {
  revision++;
  setStatus();
  const writers = data.accounts.filter((a) => can(a, "mail.send"));
  const actions = [button("Refresh", () => load())];
  if (writers.length) actions.push(button("New Email", () => compose(writers)));
  root.replaceChildren(top("Inbox", ...actions));
  for (const problem of data.problems) root.append(el("p", `${account(problem.account)?.email || "Account"}: ${problem.why}`));
  if (!data.mail.length && !data.problems.length) root.append(el("p", data.accounts.some((a) => can(a, "mail.see")) ? "No emails in your inbox." : "Inbox access is off. You can change it in Widget Settings."));
  const list = el("ul");
  for (const message of data.mail) {
    const a = account(message.account), row = el("li");
    const item = can(a, "mail.open") ? button("", () => read(message, item)) : el("div");
    item.append(el("strong", titleOf(message)), el("span", message.from), el("small", a?.email || ""));
    if (Number.isFinite(message.at)) item.append(el("time", new Date(message.at).toLocaleString()));
    row.append(item);
    if (can(a, "mail.delete")) row.append(trashButton(message));
    list.append(row);
  }
  root.append(list);
}
async function read(message, source) {
  const turn = ++revision;
  source.disabled = true;
  setStatus("Opening email…");
  try {
    const got = await luna.mailOpen(message.account, message.id);
    if (turn !== revision) return;
    const actions = el("footer");
    const a = account(message.account);
    if (got.to && can(a, "mail.send")) actions.append(button("Reply", () => compose([a], { message, got })));
    if (can(a, "mail.delete")) actions.append(trashButton(message));
    const words = el("p", got.text || "There’s no plain text to display.");
    words.className = "message";
    root.replaceChildren(top(titleOf(message), button("Back to Inbox", inbox)), el("p", message.from), words, actions);
    if (got.files) root.append(el("p", "This email has attachments. View them in Gmail or Outlook."));
    setStatus();
  } catch (e) { if (turn === revision) setStatus(e.message); }
  finally { source.disabled = false; }
}
function trashButton(m) {
  const b = button("Move to Trash", async () => {
    const turn = revision;
    b.disabled = true;
    try {
      const result = await luna.mailTrash(m.account, m.id);
      if (turn !== revision) return;
      if (result.state === "applied") await load("Moved to Trash.");
      else if (result.state !== "cancelled") setStatus(result.why);
    } catch (e) { if (turn === revision) setStatus(e.message); }
    finally { b.disabled = false; }
  });
  b.setAttribute("aria-label", `Move to Trash: ${titleOf(m)}`);
  return b;
}
function compose(writers, reply = null) {
  const turn = ++revision;
  setStatus();
  const form = el("form"), from = el("select"), to = el("input"), subject = el("input"), text = el("textarea");
  for (const a of writers) {
    const choice = el("option", a.email);
    choice.value = a.id;
    from.append(choice);
  }
  to.required = text.required = true;
  to.placeholder = "name@example.com";
  if (reply) {
    to.value = reply.got.to;
    subject.value = reply.got.subject;
    to.readOnly = subject.readOnly = true;
  }
  const send = el("button", "Review & Send");
  send.type = "button"; // The private frame may not submit HTML forms.
  const footer = el("footer");
  footer.append(button("Discard Draft", inbox), send);
  form.append(label("From", from), label("To", to), label("Subject", subject), label("Message", text), footer);
  form.addEventListener("submit", (event) => event.preventDefault());
  send.addEventListener("click", async () => {
    if (!form.reportValidity()) return;
    send.disabled = true;
    setStatus();
    try {
      const result = await luna.mailSend({ account: from.value, to: to.value, subject: subject.value, text: text.value, answers: reply?.message.id });
      if (turn !== revision) return;
      if (result.state === "applied") { inbox(); setStatus("Sent."); }
      else if (result.state === "unknown") {
        setStatus("Luna couldn’t confirm the send. Check Sent before trying again.");
        send.textContent = "Review Unconfirmed Send";
      } else if (result.state !== "cancelled") setStatus(result.why);
    } catch (e) { if (turn === revision) setStatus(e.message); }
    finally { send.disabled = false; }
  });
  root.replaceChildren(top(reply ? "Reply" : "New Email"), form);
  (reply ? text : to).focus();
}
if (typeof luna.mailOpen === "function") void load();
else root.append(el("p", "This Mail widget needs a Luna build with Accounts support."));
luna.ready();
})();
