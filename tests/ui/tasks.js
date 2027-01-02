const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright");
const root = path.join(__dirname, "../.."), ui = path.join(root, "ui");
const example = path.join(root, "examples/google-tasks");
const fixture = path.join(ui, "__tasks.html");
const manifest = require(path.join(example, "kind.json"));
const policy = fs.readFileSync(path.join(root, "src-tauri/src/kinds.rs"), "utf8").match(/pub const PAGE_POLICY: &str = "([^"]+)"/)[1];

function standIn(manifest) {
  const b = window.box = { calls: [], changes: [], refreshes: [], visible: [], background: {}, grants: {}, chosen: {}, private: false, busy: false, fail: "", more: false, hold: null };
  const mine = [
    { id: "home", email: "home@example.invalid", provider: "google", signedIn: true, may: [], holds: [] },
    { id: "work", email: "work@example.invalid", provider: "google", signedIn: true, may: ["mail.see"], holds: ["mail.see"] },
  ];
  const connect = { way: "account", ...manifest.connect }, kind = "google-tasks", target = "D:/Google Tasks.txt";
  const permissions = [
    { id: "mail.see", name: "See your inbox", service: "Email", words: "Mail", needs: null, providers: ["google"] },
    { id: "tasks.see", name: "See your tasks", service: "Tasks", words: "Titles, due dates and completion", needs: null, providers: ["google"] },
    { id: "tasks.change", name: "Add and edit tasks", service: "Tasks", words: "Also complete and move them", needs: "tasks.see", providers: ["google"] },
    { id: "tasks.delete", name: "Delete tasks", service: "Tasks", words: "Luna asks you each time", needs: "tasks.see", providers: ["google"] },
  ];
  const lists = { home: [["c1", "Home <img src=x>"], ["c2", "Football"]], work: [["w1", "Work"]] };
  const grant = (id) => (b.grants[id] || []).filter((p) => mine.find((a) => a.id === id).may.includes(p));
  const chosen = (id) => (b.chosen[id] || []).map((c) => ({ id: c, title: lists[id].find(([l]) => l === c)[1] }));
  const open = () => { if (b.busy) throw "Pi is still working. Try again when it's done."; b.private = true; };
  const settings = { shortcuts: [{ name: "Google Tasks", kind, target, features: {} }], customAgents: [], extraProjects: [], maxShortcuts: 6, widgetSites: {} };
  window.shows = 100;
  window.__MOCK = { async handle(c, a) {
    if (c === "get_settings") return settings;
    if (c === "list_kinds") return { kinds: [{ id: kind, name: "Google Tasks", version: 1, caps: { connect } }], keepIn: "", folder: "" };
    if (c === "widget_info") return { name: "Google Tasks", target, kindVersion: 1, features: {}, options: [], private: true, connect, widget: { kind: "kind", id: kind, url: "http://luna-kind.localhost/google-tasks/" } };
    if (!/^(accounts_|widget_(mail|task))/.test(c)) return;
    b.calls.push(c);
    if (c === "accounts_status") return { offered: true, protected: true, permissions, providers: [{ id: "google", ready: true }], accounts: mine.map((x) => ({ ...x, widgets: [{ kind, target }, ...(x.id === "home" ? [{ kind: "google-calendar", target: "c" }] : [])] })) };
    if (c === "accounts_disconnect") { mine.splice(mine.findIndex((x) => x.id === a.id), 1); delete b.grants[a.id]; return { told: true }; }
    if (c === "accounts_widget") return { code: "1", changed: false, accounts: mine.map((x) => ({ id: x.id, email: x.email, provider: x.provider, may: grant(x.id), taskLists: chosen(x.id).map((l) => l.title), background: !!b.background[x.id] })) };
    if (c === "accounts_permit") {
      const x = mine.find((x) => x.id === a.id);
      x.may = [...new Set([...x.may, ...a.widget.may])];
      x.holds = [...new Set([...x.holds, ...x.may])];
      b.grants[a.id] = a.widget.may;
      return null;
    }
    if (c === "accounts_widget_use") { b.grants[a.id] = a.widget.may; if (!a.widget.may.includes("tasks.see")) delete b.chosen[a.id]; return null; }
    if (c === "accounts_widget_background") { b.background[a.id] = a.enabled; return null; }
    if (c === "accounts_put_away") { b.calls.push("private-clear:" + document.querySelectorAll(".kind-frame").length); b.private = false; return null; }
    if (c === "widget_task_lists") {
      if (!grant(a.id).includes("tasks.see")) throw "Not allowed.";
      open();
      if (b.hold) await b.hold;
      return lists[a.id].map(([id, title]) => ({ id, title, chosen: (b.chosen[a.id] || []).includes(id) }));
    }
    if (c === "widget_task_list_use") {
      if (!a.lists.length || a.lists.some((l) => !lists[a.id].some(([id]) => id === l))) throw "Choose from the lists again.";
      b.chosen[a.id] = a.lists;
      return null;
    }
    const todo = b.todo ||= { c1: [{ id: "t1", title: "<b>Buy milk</b>", notes: "two\nlitres", due: "2030-04-15", completed: true, parent: null, position: "01" }],
      c2: [{ id: "t2", title: "Book tickets", notes: "", due: null, completed: false, parent: null, position: "01" }], w1: [] };
    if (c === "widget_task_change") {
      if (!grant(a.account).includes("tasks.change") || !(b.chosen[a.account].includes(a.list) || a.change.do === "create-list")) throw "Not allowed.";
      b.changes.push(JSON.parse(JSON.stringify(a.change)));
      if (b.refuse) return { state: "unknown", why: b.refuse };
      const list = todo[a.list], ch = a.change;
      if (ch.do === "rename-list") lists[a.account].find(([l]) => l === a.list)[1] = ch.title;
      if (ch.do === "create") list.push({ id: "n" + b.changes.length, notes: "", due: null, completed: false, parent: null, position: "9" + b.changes.length, ...ch.fields });
      if (ch.do === "edit") Object.assign(list.find((x) => x.id === ch.task), ch.fields);
      if (ch.do === "move" && ch.to) todo[ch.to].push(list.splice(list.findIndex((x) => x.id === ch.task), 1)[0]);
      return { state: "applied", why: "" };
    }
    if (c === "widget_mail_ask") {
      b.asked = a.ask;
      if (a.ask.change.do === "delete-list") return { do: "delete-list", token: "k", account: "home@example.invalid", service: "google", list: "Matches" };
      return { do: "delete-task", token: "k", account: "home@example.invalid", service: "google", task: todo[a.ask.list].find((x) => x.id === a.ask.change.task).title, list: "Football" };
    }
    if (c === "widget_mail_answer") {
      if (!a.yes) return { state: "cancelled", why: "" };
      if (b.asked.change.do === "delete-list") { b.chosen.home = b.chosen.home.filter((l) => l !== b.asked.list); return { state: "applied", why: "" }; }
      todo[b.asked.list] = todo[b.asked.list].filter((x) => x.id !== b.asked.change.task);
      return { state: "applied", why: "" };
    }
    if (c === "widget_tasks") {
      b.refreshes.push(a.refresh);
      if (a.refresh) b.changedTitle = "Updated from Google";
      if (a.visible) { b.visible.push(true); if (b.nextTitle) b.changedTitle = b.nextTitle; }
      if (b.fail) throw b.fail;
      open();
      const some = mine.filter((x) => grant(x.id).includes("tasks.see") && b.chosen[x.id]?.length);
      const view = (l) => todo[l].map((x) => ({ ...x, title: l === "c1" && b.changedTitle || x.title }));
      return { accounts: some.map((x) => ({ id: x.id, email: x.email, service: "google", can: grant(x.id), lists: chosen(x.id) })),
        tasks: some.flatMap((x) => b.chosen[x.id].flatMap((l) => view(l).map((e) => ({ account: x.id, list: l, ...e })))), problems: [], more: b.more };
    }
  } };
}

(async () => {
  const browser = await chromium.launch(), errors = [];
  try {
    const mock = fs.readFileSync(path.join(__dirname, "mock.js"), "utf8");
    const boot = `window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';(${standIn})(${JSON.stringify(manifest)});`;
    fs.writeFileSync(fixture, fs.readFileSync(path.join(ui, "chat.html"), "utf8").replace('<script src="chat.js"></script>', () => `<script>${boot}${mock}</script><script src="chat.js"></script>`));
    fs.mkdirSync(path.join(__dirname, "out"), { recursive: true });
    for (const [colorScheme, timezoneId] of [["light", "Pacific/Auckland"], ["dark", "America/Los_Angeles"]]) {
      const page = await browser.newPage({ viewport: { width: 480, height: 860 }, colorScheme, timezoneId, locale: "en-GB" });
      page.setDefaultTimeout(12000);
      await page.addInitScript(() => {
        if (window !== window.top) Object.defineProperty(document, "hidden", { get: () => true });
      });
      page.on("pageerror", (e) => errors.push(e.message));
      await page.route("http://luna-kind.localhost/**", async (route) => {
        const at = new URL(route.request().url()).pathname;
        const file = at.startsWith("/_luna/") ? path.join(ui, "kinds", at.slice(7)) : path.join(example, at.slice("/google-tasks/".length) || "view.html");
        if (!fs.existsSync(file)) return route.abort();
        return route.fulfill({ headers: { "Content-Security-Policy": policy, "Access-Control-Allow-Origin": "*" }, path: file, contentType: { ".js": "text/javascript", ".css": "text/css" }[path.extname(file)] || "text/html" });
      });
      await page.goto(pathToFileURL(fixture).href);
      const show = (mode) => page.evaluate((m) => window.__emit("bubble-show", { mode: m, showing: ++window.shows }), mode);
      const choose = (loc, name) => loc.getByRole("button", { name, exact: true });
      const body = page.locator("#widget-body"), frame = page.frameLocator(".kind-frame");
      const box = () => page.evaluate(() => ({ ...window.box, hold: null }));
      const count = async (c) => (await box()).calls.filter((x) => x === c).length;
      const prefs = page.locator("#widget-prefs"), settings = () => page.locator("#btn-widget-settings").click();
      const shot = (name) => page.waitForTimeout(450).then(() => page.screenshot({ path: path.join(__dirname, "out", `${name}-${colorScheme}.png`) }));

      await show("widget:0");
      await choose(body, "Use work@example.invalid").waitFor(); // mail consent does not grant Tasks
      await choose(body, "Use home@example.invalid").click();
      const see = body.getByRole("checkbox", { name: "See your tasks" });
      assert.equal(await see.isChecked(), false);
      assert.equal(await count("widget_task_lists"), 0);
      await see.check();
      await choose(body, "Save Access").click();
      const pick = (name) => body.getByRole("checkbox", { name, exact: true });
      await pick("Home <img src=x>").waitFor();
      assert.equal(await choose(body, "Use These Lists").isDisabled(), true);
      assert.equal(await page.locator(".kind-frame").count(), 0);
      assert.equal((await box()).private, true);
      assert.equal(await body.locator("img").count(), 0);
      await shot("tasks-choose");
      await pick("Home <img src=x>").check();
      await choose(body, "Use These Lists").click();
      await frame.getByText("<b>Buy milk</b>", { exact: true }).waitFor();
      await frame.getByText("Completed · Due 15 Apr 2030", { exact: true }).waitFor();
      assert.equal(await frame.locator("b, img").count(), 0);
      // Seeing them is all it may do so far, and it's told nothing about a list you didn't choose.
      const result = await frame.locator("body").evaluate(async () => luna.tasks());
      assert.equal(result.tasks.length, 1);
      assert.ok(!JSON.stringify(result).includes("c2"));
      assert.equal(await frame.getByRole("checkbox").count() + await frame.getByRole("textbox").count(), 0);
      assert.equal(await frame.getByRole("button").count(), 1);
      await shot("tasks-view");
      const before = await count("widget_tasks");
      await choose(frame, "Refresh").click();
      await page.waitForFunction((n) => window.box.calls.filter((c) => c === "widget_tasks").length > n, before);
      await frame.getByText("Updated from Google", { exact: true }).waitFor();
      assert.equal((await box()).refreshes[0], false);
      assert.ok((await box()).refreshes.includes(true)); // (an automatic check may have come after it)
      assert.equal(await count("widget_mail"), 0);
      await page.evaluate(() => { window.box.nextTitle = "Updated automatically"; });
      await frame.getByText("Updated automatically", { exact: true }).waitFor();
      assert.ok((await box()).visible.length > 0);
      assert.deepEqual((await box()).background, {});
      await page.evaluate(() => window.__emit("bubble-close", { outside: true }));
      await page.waitForFunction(() => !document.querySelector("#bubble").classList.contains("live"));
      await page.evaluate(() => { window.box.nextTitle = "Changed while away"; });
      await show("widget:0");
      await frame.getByText("Changed while away", { exact: true }).waitFor();
      await settings();
      const closedCheck = prefs.getByRole("checkbox", { name: "Check while closed for home@example.invalid" });
      assert.equal(await closedCheck.isChecked(), false);
      await shot("tasks-settings");
      await closedCheck.check();
      await page.waitForFunction(() => window.box.background.home === true);
      await closedCheck.uncheck();
      await page.waitForFunction(() => window.box.background.home === false);
      // Two lists of one account side by side, and changing them.
      await choose(prefs, "Change Task Lists for home@example.invalid").click();
      assert.equal(await pick("Home <img src=x>").isChecked(), true);
      await pick("Football").check();
      await choose(body, "Use These Lists").click();
      await frame.getByText("Book tickets", { exact: true }).waitFor();
      await frame.getByText("Changed while away", { exact: true }).waitFor();
      await settings();
      await choose(prefs, "Manage home@example.invalid").click();
      await body.getByRole("checkbox", { name: "Add and edit tasks" }).check();
      await body.getByRole("checkbox", { name: "Delete tasks" }).check();
      await choose(body, "Save Access").click();
      const changes = async () => (await box()).changes;
      // not without a click of yours
      await frame.getByRole("textbox", { name: "Add a task to Football" }).waitFor();
      // (Playwright's evaluate counts as a click, for five seconds)
      const sneaky = await frame.locator("body").evaluate(() => new Promise((ok) => setTimeout(() => {
        luna.taskAdd({ account: "home", list: "c2", title: "Sneaky" }).then(() => ok("done"), (e) => ok(e.message));
      }, 5700)));
      assert.match(sneaky, /Choose the email or action/);
      assert.equal((await changes()).length, 0);
      await frame.getByRole("textbox", { name: "Add a task to Football" }).fill("Boots");
      // (what you're writing isn't redrawn by an automatic check)
      const checks = (await box()).visible.length;
      await page.waitForTimeout(600);
      assert.equal((await box()).visible.length, checks);
      await frame.getByRole("textbox", { name: "Add a task to Football" }).press("Enter");
      await frame.getByText("Boots", { exact: true }).waitFor();
      assert.deepEqual(await changes(), [{ do: "create", fields: { title: "Boots" } }]);
      await frame.getByRole("checkbox", { name: "Completed: Book tickets" }).check();
      await frame.getByRole("checkbox", { name: "Completed: Book tickets", checked: true }).waitFor();
      await choose(frame, "Edit: Boots").click();
      await frame.getByRole("textbox", { name: "Notes" }).fill("Size 9\nblack");
      await choose(frame, "Save").click();
      await frame.getByText("Size 9", { exact: false }).waitFor();
      assert.deepEqual((await changes()).slice(1), [{ do: "edit", task: "t2", fields: { completed: true } }, { do: "edit", task: "n1", fields: { notes: "Size 9\nblack" } }]);
      await shot("tasks-edit");
      // not confirmed by Google: said, and not tried again
      await page.evaluate(() => { window.box.refuse = "Google Tasks didn't confirm it."; });
      await frame.getByRole("textbox", { name: "Add a task to Football" }).fill("Socks");
      await choose(frame.locator(".add").nth(1), "Add").click();
      await frame.getByText("Google Tasks didn't confirm it.").waitFor();
      assert.equal(await frame.getByRole("textbox", { name: "Add a task to Football" }).inputValue(), "Socks");
      assert.equal((await changes()).length, 4);
      await page.evaluate(() => { window.box.refuse = ""; });
      await frame.getByRole("combobox", { name: "Move to another list: Boots" }).selectOption({ label: "Home <img src=x>" });
      await page.waitForFunction(() => window.box.todo.c1.length === 2);
      // Luna asks before one is deleted, in her own window part.
      const dialog = page.getByRole("dialog");
      await choose(frame, "Delete: Book tickets").click();
      await dialog.getByText("Delete this task?").waitFor();
      // Only the panel dims: the window around it is the desktop's.
      assert.deepEqual(await page.evaluate(() => {
        const sheet = document.querySelector("#widget"), dim = getComputedStyle(sheet, "::after");
        return [getComputedStyle(document.querySelector("dialog[open]"), "::backdrop").backgroundColor, dim.position, dim.backgroundColor, dim.width === getComputedStyle(sheet).width];
      }), ["rgba(0, 0, 0, 0)", "absolute", "rgba(0, 0, 0, 0.5)", true]);
      await shot("tasks-delete");
      await choose(dialog, "Cancel").click();
      await frame.getByText("Book tickets", { exact: true }).waitFor();
      await choose(frame, "Delete: Book tickets").click();
      await choose(dialog, "Delete Task").click();
      await page.waitForFunction(() => window.box.todo.c2.length === 0);
      // The lists themselves.
      await choose(frame, "Rename list: Football").click();
      await frame.getByRole("textbox", { name: "List name" }).fill("Matches");
      await choose(frame, "Save").click();
      await choose(frame, "Rename list: Matches").waitFor();
      await frame.getByRole("textbox", { name: "New list" }).fill("Trips");
      await choose(frame, "Add List").click();
      await frame.getByText("List added.", { exact: false }).waitFor();
      assert.deepEqual((await changes()).slice(-2), [{ do: "rename-list", title: "Matches" }, { do: "create-list", title: "Trips" }]);
      await choose(frame, "Delete list: Matches").click();
      await dialog.getByText("Delete this list and all its tasks?").waitFor();
      await choose(dialog, "Delete List").click();
      await page.waitForFunction(() => window.box.chosen.home.length === 1);
      await settings();
      await choose(prefs, "Manage home@example.invalid").click();
      await shot("tasks-manage");
      await page.locator("#btn-widget-back").click(); // one step: Widget Settings again
      // Removing it asks in its own row, and Keep leaves everything as it was.
      const grants = () => page.evaluate(() => window.box.grants.home.length);
      const had = await grants();
      await choose(prefs, "Remove home@example.invalid").click();
      await prefs.getByText("Remove home@example.invalid?").waitFor();
      await prefs.getByText("google-calendar can’t use it then either").waitFor();
      await prefs.evaluate((e) => { e.scrollTop = 0; });
      await shot("tasks-remove-account");
      await choose(prefs, "Keep").click();
      await prefs.evaluate((e) => { e.scrollTop = 0; });
      await shot("tasks-accounts");
      assert.equal(await grants(), had);
      await choose(prefs, "Remove home@example.invalid").click();
      await choose(prefs, "This Widget Only").click();
      await choose(body, "Use home@example.invalid").waitFor();
      assert.equal(await count("accounts_disconnect"), 0);
      // Out of Luna completely, in the same place: the account is gone, and only that one.
      await choose(body, "Use home@example.invalid").click();
      await body.getByRole("checkbox", { name: "See your tasks" }).check();
      await choose(body, "Save Access").click();
      await choose(body, "Back").click();
      await choose(prefs, "Remove home@example.invalid").click();
      await choose(prefs, "Remove From Luna").click();
      await choose(body, "Use work@example.invalid").waitFor();
      assert.equal(await count("accounts_disconnect"), 1);
      assert.equal(await body.getByText("home@example.invalid").count(), 0);
      await show("chat");
      await page.waitForFunction(() => !window.box.private && window.box.calls.includes("private-clear:0"));
      assert.equal(await page.locator(".kind-frame").count(), 0);
      await page.close();
      console.log(`PASS ${colorScheme}: Tasks consent, trusted picker with several lists, adding, editing, moving and confirmed deleting, due date in ${timezoneId}, private teardown`);
    }
    assert.deepEqual(errors, []);
    console.log("ALL PASS");
  } finally {
    fs.rmSync(fixture, { force: true });
    await browser.close();
  }
})().catch((error) => { console.error(error); process.exitCode = 1; });
