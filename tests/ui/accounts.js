// Drive the real Mail example through Luna's real widget bridge with a stand-in native service.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright");
const root = path.join(__dirname, "../.."), ui = path.join(root, "ui");
const example = path.join(root, "examples/mail-widget");
const fixture = path.join(ui, "__accounts.html");
const manifest = require(path.join(example, "kind.json"));
const policy = fs.readFileSync(path.join(root, "src-tauri/src/kinds.rs"), "utf8").match(/pub const PAGE_POLICY: &str = "([^"]+)"/)[1];

function standIn(manifest) {
  const gmail = "home@example.invalid", outlook = "work@example.invalid";
  window.box = { refreshes: [], views: [], marks: [], unread: true, starred: false, folder: "inbox", code: "first", seq: 0, grants: {}, calls: [], sending: {}, dispatches: [], trashed: false, unsure: false, open: false };
  const b = window.box;
  const mine = [
    { id: "home", email: gmail, provider: "google", signedIn: true, may: [], holds: [] },
    { id: "work", email: outlook, provider: "microsoft", signedIn: true, may: ["mail.see"], holds: ["mail.see"] },
  ];
  const service = { way: "account", ...manifest.connect };
  const caps = { connect: service };
  const target = "D:/Mail.txt", kind = "mail";
  const settings = {
    shortcuts: [{ name: "Mail", kind, target, features: {} }], customAgents: [], extraProjects: [], maxShortcuts: 6, widgetSites: {},
  };
  const permissions = [
    ["mail.see", "See your inbox"], ["mail.open", "Open emails", "mail.see"],
    ["mail.send", "Send emails"], ["mail.change", "Sort emails", "mail.see"], ["mail.delete", "Delete emails", "mail.see"],
  ].map(([id, name, needs]) => ({ id, name, needs, service: "Email", words: name, providers: ["google", "microsoft"] }))
    .concat({ id: "calendar.see", name: "See events", service: "Calendar", words: "Future fixture only", providers: ["google"] });
  const get = (id) => mine.find((a) => a.id === id);
  const grant = (a) => (b.grants[a.id]?.code === b.code ? b.grants[a.id].may : []).filter((id) => a.may.includes(id));
  const item = (account) => ({
    account, id: account + "-1", subject: account === "home" ? "<img src=x> Lunch?" : "Private work notes",
    from: "Mia <mia@example.invalid>", to: "home@example.invalid", at: 100000, unread: b.unread, starred: b.starred,
  });
  const only = (a, need) => { if (!a || !grant(a).includes(need)) throw "Not allowed."; };
  const chosen = (id, who) => { if (who.code !== b.code) throw "The widget changed."; b.grants[id] = { code: who.code, may: who.may }; };
  const wait = () => new Promise((ok, no) => { b.accept = ok; b.cancel = no; });
  window.__MOCK = { async handle(c, a) {
    if (c === "get_settings") return settings;
    if (c === "list_kinds") return { kinds: [{ id: kind, name: "Mail", version: 1, caps }], keepIn: "", folder: "" };
    if (c === "widget_info") return { name: "Mail", target, kindVersion: 1, features: {}, options: [], private: true, connect: service, widget: { kind: "kind", id: kind, url: "http://luna-kind.localhost/mail/" } };
    if (!/^(accounts_|widget_mail|show_accounts|show_widget)/.test(c)) return;
    b.calls.push(c);
    if (c === "accounts_status") return { offered: true, protected: true, permissions, providers: [{ id: "google", ready: true }, { id: "microsoft", ready: true }],
      accounts: mine.map((x) => ({ ...x, widgets: grant(x).length ? [{ kind, target }] : [] })) };
    if (c === "accounts_widget") return { code: b.code, changed: Object.values(b.grants).some((x) => x.code !== b.code),
      accounts: mine.map((x) => ({ id: x.id, email: x.email, provider: x.provider, may: grant(x),
        previousMay: b.grants[x.id]?.code !== b.code ? b.grants[x.id]?.may || [] : [] })) };
    if (c === "accounts_connect") {
      await wait();
      if (a.widget) throw "Identity-only sign-in cannot grant access.";
      const x = { id: "other", email: "other@example.invalid", provider: a.provider, signedIn: true, may: [], holds: [] };
      mine.push(x);
      return x.id;
    }
    if (c === "accounts_cancel") { b.cancel?.("Sign-in was cancelled."); return null; }
    if (c === "accounts_permit") {
      const x = get(a.id), may = a.widget ? [...new Set([...x.may, ...a.widget.may])] : a.may;
      if (may.some((id) => !x.holds.includes(id))) await wait();
      x.may = may;
      x.holds = [...new Set([...x.holds, ...may])];
      if (a.widget) chosen(a.id, a.widget);
      return null;
    }
    if (c === "accounts_widget_use") { chosen(a.id, a.widget); return null; }
    if (c === "widget_mail") {
      b.refreshes.push(a.refresh);
      if (!a.visible) b.views.push({ folder: a.folder, search: a.search, pages: a.pages, account: a.account });
      const folder = a.folder || "inbox", found = a.search === "nothing" ? [] : Array.from({ length: a.pages || 1 }, (_, n) => n);
      const accounts = mine.filter((a) => grant(a).length);
      b.open = true;
      return { accounts: accounts.map((a) => ({ id: a.id, email: a.email, can: grant(a) })),
        mail: accounts.filter((a) => grant(a).includes("mail.see") && !(a.id === "home" && b.trashed)).flatMap((x) => folder === b.folder && (!a.account || a.account === x.id) ? found.map((n) => ({ ...item(x.id), id: x.id + "-" + (n + 1), ...(n && { subject: "Older " + n }) })) : []), problems: [], more: true };
    }
    if (c === "accounts_put_away") {
      b.calls.push("private-clear:" + document.querySelectorAll(".kind-frame, .account-review[open]").length);
      b.pending = null;
      b.open = false;
      return null;
    }
    if (c === "widget_mail_open") {
      only(get(a.account), "mail.open");
      return { text: "Hi.\n<img src=x onerror=window.leaked=true>", to: "mia@example.invalid", others: "bo@example.invalid", subject: "Re: Lunch?", files: [{ name: "menu.pdf", size: 120000 }] };
    }
    if (c === "widget_mail_folders") return [{ account: "home", email: gmail, folders: [{ id: "id:Label_1", name: "Trips" }] }];
    if (c === "widget_mail_mark") {
      only(get(a.account), "mail.change");
      const m = JSON.parse(JSON.stringify(a.mark));
      b.marks.push(m);
      if (["read", "unread"].includes(m.as)) b.unread = m.as === "unread";
      if (["star", "unstar"].includes(m.as)) b.starred = m.as === "star";
      if (m.as === "archive") b.folder = "archive";
      if (m.as === "inbox") b.folder = "inbox";
      if (m.as === "move") b.folder = "id:" + m.to;
      return { state: "applied", why: "" };
    }
    if (c === "widget_mail_attach") {
      // (Windows' own window takes the focus, and a click in it is outside the bubble)
      window.__emit("bubble-close", { outside: true });
      window.dispatchEvent(new Event("blur"));
      await new Promise((ok) => setTimeout(ok, 200));
      return [{ id: "f1", name: "notes.txt", size: 2000 }];
    }
    if (c === "widget_mail_ask") {
      if (!b.open) throw "The widget is put away.";
      const x = get(a.ask.account);
      const q = a.ask, send = q.do === "send", token = String(++b.seq);
      only(x, send ? "mail.send" : q.do === "save" ? "mail.open" : "mail.delete");
      if (q.do === "save") {
        b.pending = { token, q };
        return { token, do: "save-file", account: x.email, service: x.provider, file: "menu.pdf", size: 120000, sender: item(x.id).from };
      }
      const key = JSON.stringify(q);
      if (b.sending[key] === "applied") throw "This email was already sent.";
      const before = b.sending[key];
      b.pending = { token, q, key, before };
      return { token, do: q.do, account: x.email, service: x.provider, before,
        to: q.to, cc: q.cc, bcc: q.bcc, files: q.files?.map(() => "notes.txt"), forward: q.how === "forward", subject: send ? q.subject : item(x.id).subject, text: q.text, sender: item(x.id).from };
    }
    if (c === "widget_mail_answer") {
      const p = b.pending;
      b.pending = null;
      if (a.token !== p?.token) throw "Stale confirmation.";
      if (!a.yes) return { state: "cancelled" };
      if (p.q.do === "save") { b.saved = p.q.file; return { state: "applied", why: "", name: "menu (2).pdf" }; }
      if (p.before === "unknown" && !a.checkedSent) throw "Check Sent.";
      b.dispatches.push(p.q);
      if (p.q.do === "delete") b.trashed = true;
      if (p.q.do === "send" && b.unsure && !a.checkedSent) {
        b.sending[p.key] = "unknown";
        return { state: "unknown" };
      }
      b.sending[p.key] = "applied";
      return { state: "applied" };
    }
    if (c === "show_accounts" || c === "show_widget") {
      setTimeout(() => window.__emit("bubble-show", { mode: c === "show_accounts" ? "settings" : "widget:0", showing: ++window.shows }), 0);
    }
  } };
  window.shows = 100;
}

(async () => {
  const browser = await chromium.launch(), errors = [];
  try {
    const html = fs.readFileSync(path.join(ui, "chat.html"), "utf8");
    const boot = `window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';(${standIn})(${JSON.stringify(manifest)});`;
    const mock = fs.readFileSync(path.join(__dirname, "mock.js"), "utf8");
    fs.writeFileSync(fixture, html.replace('<script src="chat.js"></script>', () => `<script>${boot}${mock}</script><script src="chat.js"></script>`));
    fs.mkdirSync(path.join(__dirname, "out"), { recursive: true });
    for (const colorScheme of ["light", "dark"]) {
      const page = await browser.newPage({ viewport: { width: 480, height: 860 }, colorScheme });
      page.setDefaultTimeout(12000);
      page.on("pageerror", (e) => errors.push(e.message));
      const files = {
        "/_luna/kit.js": [path.join(ui, "kinds/kit.js"), "text/javascript"],
        "/_luna/kit.css": [path.join(ui, "kinds/kit.css"), "text/css"],
        "/mail/": [path.join(example, "view.html"), "text/html"],
        "/mail/mail.js": [path.join(example, "mail.js"), "text/javascript"],
        "/mail/mail.css": [path.join(example, "mail.css"), "text/css"],
      };
      await page.route("http://luna-kind.localhost/**", (route) => {
        const f = files[new URL(route.request().url()).pathname];
        if (!f) return route.abort();
        return route.fulfill({ headers: { "Content-Security-Policy": policy, "Access-Control-Allow-Origin": "*" }, path: f[0], contentType: f[1] });
      });
      await page.goto(pathToFileURL(fixture).href);
      const show = (mode) => page.evaluate((m) => window.__emit("bubble-show", { mode: m, showing: ++window.shows }), mode);
      const choose = (loc, name) => loc.getByRole("button", { name, exact: true });
      const box = (loc, name) => loc.getByRole("checkbox", { name, exact: true });
      const body = page.locator("#widget-body"), area = page.locator("#accounts-page");
      const frame = page.frameLocator(".kind-frame"), dialog = page.getByRole("dialog");
      const log = (c) => page.waitForFunction((c) => window.box.calls.includes(c), c);
      const dispatches = () => page.evaluate(() => window.box.dispatches.length);
      const signed = async () => {
        await page.waitForFunction(() => window.box.accept);
        await page.evaluate(() => { const cb = window.box.accept; window.box.accept = null; cb(); });
      };
      const screenshot = (name) => page.screenshot({ path: path.join(__dirname, "out", name + "-" + colorScheme + ".png") });

      await show("settings");
      await page.locator("#settings-accounts").click();
      await choose(area, "Manage home@example.invalid").click();
      assert.equal(await box(area, "See your inbox").isChecked(), false);
      assert.equal(await box(area, "See events").isChecked(), false);
      assert.equal(await choose(area, "Inbox").count(), 0);

      await show("widget:0");
      await choose(body, "Use home@example.invalid").waitFor();
      assert.equal(await page.locator(".kind-frame").count(), 0);
      await choose(body, "Add Google Account").click();
      await body.getByText("Sign in to Google in your browser").waitFor();
      await choose(body, "Cancel").click();
      await choose(body, "Add Google Account").click();
      await body.getByText("Sign in to Google in your browser").waitFor();
      await signed();
      await body.getByText("other@example.invalid", { exact: true }).waitFor();
      assert.equal(await box(body, "See your inbox").isChecked(), false);
      assert.equal(await choose(body, "Save Access").isEnabled(), false);
      assert.deepEqual(await page.evaluate(() => window.box.grants), {});
      await choose(body, "Back").click();
      await choose(body, "Use home@example.invalid").click();
      assert.equal(await box(body, "Open emails").isChecked(), false);
      await box(body, "Open emails").check();
      assert.equal(await box(body, "See your inbox").isChecked(), true);
      await box(body, "Send emails").check();
      await box(body, "Sort emails").check();
      await box(body, "Delete emails").check();
      await screenshot("accounts-widget-grant");
      await choose(body, "Save Access").click();
      await body.getByText("Confirm it with Google in your browser").waitFor();
      await signed();

      const displayed = frame.getByText("<img src=x> Lunch?", { exact: true });
      await displayed.waitFor();
      assert.equal(await frame.locator('body').evaluate(() => luna.write('not a real email').then(() => false, () => true)), true);
      assert.equal(await frame.getByText("Private work notes").count(), 0);
      await frame.getByRole("button", { name: "Refresh", exact: true }).click();
      await page.waitForFunction(() => window.box.refreshes.includes(true));
      assert.equal(await page.evaluate(() => window.box.refreshes[0]), false);
      assert.equal(await frame.locator("img").count(), 0);
      await displayed.click();
      await choose(frame, "Save menu.pdf").waitFor();
      assert.equal(await frame.locator("img").count(), 0);
      await page.waitForFunction(() => window.box.marks.some((m) => m.as === "read"));
      await screenshot("accounts-open");
      // A file goes to Downloads only once you said so to Luna.
      await choose(frame, "Save menu.pdf").click();
      await dialog.getByText("Save this file to Downloads?").waitFor();
      await choose(dialog, "Cancel").click();
      assert.equal(await page.evaluate(() => window.box.saved), undefined);
      await choose(frame, "Save menu.pdf").click();
      await choose(dialog, "Save File").click();
      await frame.getByText("Saved in Downloads as menu (2).pdf.").waitFor();
      assert.equal(await page.evaluate(() => window.box.saved), 0);
      // Answering everyone, and passing it on with a file of your own.
      await choose(frame, "Reply All").click();
      assert.equal(await frame.getByLabel("To", { exact: true }).inputValue(), "mia@example.invalid, bo@example.invalid");
      await frame.getByLabel("Message").fill("See you there.");
      await choose(frame, "Review & Send").click();
      await choose(dialog, "Send Email").click();
      await frame.getByRole("status").getByText("Sent.", { exact: true }).waitFor();
      await displayed.click();
      await choose(frame, "Forward").click();
      await frame.getByLabel("To", { exact: true }).fill("friend@example.invalid");
      await frame.getByLabel("Cc", { exact: true }).fill("cy@example.invalid");
      await choose(frame, "Attach Files…").click();
      await frame.getByText("notes.txt (2 KB)").waitFor();
      await screenshot("accounts-forward");
      await choose(frame, "Review & Send").click();
      await dialog.getByText("Forward this email?").waitFor();
      await dialog.getByText("cy@example.invalid").waitFor();
      await dialog.getByText("notes.txt").waitFor();
      await choose(dialog, "Send Email").click();
      await frame.getByRole("status").getByText("Sent.", { exact: true }).waitFor();
      const sent = await page.evaluate(() => window.box.dispatches.splice(0).map(({ about, how, files, cc }) => ({ about, how, files, cc })));
      assert.deepEqual(sent, [{ about: "home-1", how: "all", files: [], cc: "" }, { about: "home-1", how: "forward", files: ["f1"], cc: "cy@example.invalid" }]);

      // Folders, search, older mail, and sorting.
      const folder = () => frame.getByRole("combobox", { name: "Folder" }), lastView = () => page.evaluate(() => JSON.parse(JSON.stringify(window.box.views.at(-1))));
      assert.deepEqual(await page.evaluate(() => JSON.parse(JSON.stringify(window.box.views[0]))), {});
      await choose(frame, "Show Older").click();
      await frame.getByText("Older 1", { exact: true }).waitFor();
      assert.deepEqual(await lastView(), { pages: 2 });
      await frame.getByRole("searchbox", { name: "Search emails" }).fill("nothing");
      await choose(frame, "Search").click();
      await frame.getByText("Nothing found.").waitFor();
      assert.deepEqual(await lastView(), { search: "nothing" });
      await choose(frame, "Clear").click();
      await choose(frame, "Star: <img src=x> Lunch?").click();
      await choose(frame, "Unstar: <img src=x> Lunch?").waitFor();
      await screenshot("accounts-list");
      await choose(frame, "Archive: <img src=x> Lunch?").click();
      await frame.getByText("No emails in your inbox.").waitFor();
      await folder().selectOption({ label: "Archive" });
      await choose(frame, "To Inbox: <img src=x> Lunch?").click();
      await frame.getByText("No emails here.").waitFor();
      await folder().selectOption({ label: "Inbox" });
      await frame.getByRole("combobox", { name: "Move: <img src=x> Lunch?" }).selectOption({ label: "Trips" });
      await frame.getByText("No emails in your inbox.").waitFor();
      await folder().selectOption({ label: "Trips" });
      await displayed.waitFor();
      assert.deepEqual(await lastView(), { folder: "id:Label_1", account: "home" });
      await choose(frame, "To Inbox: <img src=x> Lunch?").click();
      await frame.getByText("No emails here.").waitFor();
      await folder().selectOption({ label: "Inbox" });
      await displayed.waitFor();
      assert.deepEqual(await page.evaluate(() => window.box.marks), [{ as: "read" }, { as: "star" }, { as: "archive" }, { as: "inbox" }, { as: "move", to: "Label_1" }, { as: "inbox" }]);

      async function draft(subject) {
        await choose(frame, "New Email").click();
        await frame.getByLabel("To", { exact: true }).fill("friend@example.invalid");
        await frame.getByLabel("Subject").fill(subject);
        await frame.getByLabel("Message").fill("Plain text.");
        await choose(frame, "Review & Send").click();
      }
      await draft("Hello");
      await dialog.getByText("friend@example.invalid").waitFor();
      assert.equal(await dispatches(), 0);
      await choose(dialog, "Cancel").click();
      assert.equal(await dispatches(), 0);
      await choose(frame, "Review & Send").click();
      await choose(dialog, "Send Email").click();
      await frame.getByRole("status").getByText("Sent.", { exact: true }).waitFor();
      assert.equal(await dispatches(), 1);
      await draft("Hello");
      await frame.getByRole("status").getByText("This email was already sent.").waitFor();
      assert.equal(await dispatches(), 1);
      await choose(frame, "Discard Draft").click();

      await page.evaluate(() => { window.box.unsure = true; });
      await draft("Maybe");
      await choose(dialog, "Send Email").click();
      await frame.getByRole("status").getByText("Check Sent", { exact: false }).waitFor();
      assert.equal(await dispatches(), 2);
      await choose(frame, "Review Unconfirmed Send").click();
      await dialog.getByRole("heading", { name: "Check Sent first" }).waitFor();
      assert.equal(await choose(dialog, "Try Sending Again").isEnabled(), false);
      await screenshot("accounts-send-unknown");
      await dialog.getByRole("checkbox").check();
      await choose(dialog, "Try Sending Again").click();
      await frame.getByRole("status").getByText("Sent.", { exact: true }).waitFor();
      assert.equal(await dispatches(), 3);

      await frame.getByRole("button", { name: "Move to Trash: <img src=x> Lunch?" }).click();
      await dialog.getByText("Move this email to Trash?").waitFor();
      assert.equal(await dispatches(), 3);
      await choose(dialog, "Move to Trash").click();
      await frame.getByRole("status").getByText("Moved to Trash.").waitFor();

      // Removing a widget permission does not change the account's own permission ceiling.
      await page.locator('#btn-widget-settings').click();
      await choose(page.locator('#widget-prefs'), 'Manage home@example.invalid').click();
      await box(body, 'Send emails').uncheck();
      await choose(body, 'Save Access').click();
      await frame.getByText('No emails in your inbox.').waitFor();
      assert.equal(await choose(frame, 'New Email').count(), 0);
      assert.deepEqual(await page.evaluate(() => [...window.box.grants.home.may].sort()), ['mail.change', 'mail.delete', 'mail.open', 'mail.see']);

      // Changing the installed widget invalidates the previously approved version.
      await page.evaluate(() => { window.box.code = "updated"; window.__emit('bubble-close'); });
      await log("private-clear:0");
      await page.waitForFunction(() => !document.querySelector('#bubble').classList.contains('live'));
      await show("widget:0");
      await body.getByText("changed", { exact: false }).first().waitFor();
      await choose(body, "Keep Access").waitFor();
      await page.waitForTimeout(700); await screenshot("accounts-changed");
      assert.equal(await page.locator(".kind-frame").count(), 0);
      assert.equal(await dispatches(), 4);
      await choose(body, "Review…").click();
      await body.getByText("This widget changed.", { exact: false }).waitFor();
      await body.getByRole("button", { name: "Use another account", exact: true }).waitFor();
      assert.equal(await box(body, "See your inbox").isChecked(), true);
      assert.equal(await box(body, "Send emails").isChecked(), false);
      await body.getByRole("button", { name: "Save Access", exact: true }).click();
      await frame.getByText("No emails in your inbox.").waitFor();
      assert.equal(await page.evaluate(() => window.box.grants.home.code), "updated");
      assert.equal(await dispatches(), 4);
      await page.close();
      console.log(`PASS ${colorScheme}: default deny, permission picker, widget isolation, private teardown, folders, search, sorting, files, answers to all, forwarding, confirmed and unconfirmed sends, Trash`);
    }
    assert.deepEqual(errors, []);
    console.log("ALL PASS");
  } finally {
    fs.rmSync(fixture, { force: true });
    await browser.close();
  }
})().catch((error) => { console.error(error); process.exitCode = 1; });
