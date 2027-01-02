// Drive the Google Calendar example through Luna's widget bridge with a stand-in native service:
// nothing is allowed at first, Luna's own list chooses the calendars, the page gets those only, and
// it changes them only as allowed.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require("playwright");
const root = path.join(__dirname, "../.."), ui = path.join(root, "ui");
const example = path.join(root, "examples/google-calendar");
const fixture = path.join(ui, "__calendar.html");
const manifest = require(path.join(example, "kind.json"));
const policy = fs.readFileSync(path.join(root, "src-tauri/src/kinds.rs"), "utf8").match(/pub const PAGE_POLICY: &str = "([^"]+)"/)[1];

function standIn(manifest) {
  const b = window.box = { calls: [], refreshes: [], modes: [], spans: [], changes: [], grants: {}, chosen: {}, private: false, busy: false, fail: "", more: false, hold: null };
  const mine = [
    { id: "home", email: "home@example.invalid", provider: "google", signedIn: true, may: [], holds: [] },
    { id: "work", email: "work@example.invalid", provider: "google", signedIn: true, may: ["mail.see"], holds: ["mail.see"] },
  ];
  const connect = { way: "account", ...manifest.connect }, kind = "google-calendar", target = "D:/Google Calendar.txt";
  const permissions = [
    { id: "mail.see", name: "See your inbox", service: "Email", words: "Mail", needs: null, providers: ["google"] },
    { id: "calendar.see", name: "See your events", service: "Calendar", words: "Titles and times in the calendars you choose", needs: null, providers: ["google"] },
    { id: "calendar.change", name: "Add and edit events", service: "Calendar", words: "Change", needs: "calendar.see", providers: ["google"] },
    { id: "calendar.delete", name: "Delete events", service: "Calendar", words: "Luna asks", needs: "calendar.see", providers: ["google"] },
  ];
  const lists = { home: [["c1", "Home <img src=x>"], ["c2", "Football"]], work: [["w1", "Work"]] };
  const grant = (id) => (b.grants[id] || []).filter((p) => mine.find((a) => a.id === id).may.includes(p));
  const chosen = (id) => (b.chosen[id] || []).map((c) => ({ id: c, title: lists[id].find(([l]) => l === c)[1] }));
  const day = (n, h, m = 0) => { const d = new Date(); return new Date(d.getFullYear(), d.getMonth(), d.getDate() + n, h, m); };
  const date = (n) => { const d = day(n, 12); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`; };
  const open = () => { if (b.busy) throw "Pi is still working. Try again when it's done."; b.private = true; };
  const settings = { shortcuts: [{ name: "Google Calendar", kind, target, features: {} }], customAgents: [], extraProjects: [], maxShortcuts: 6, widgetSites: {} };
  window.shows = 100;
  window.__MOCK = { async handle(c, a) {
    if (c === "get_settings") return settings;
    if (c === "list_kinds") return { kinds: [{ id: kind, name: "Google Calendar", version: 1, caps: { connect } }], keepIn: "", folder: "" };
    if (c === "widget_info") return { name: "Google Calendar", target, kindVersion: 1, features: {}, options: [], private: true, connect, widget: { kind: "kind", id: kind, url: "http://luna-kind.localhost/google-calendar/" } };
    if (!/^(accounts_|widget_(mail|calendar|event))/.test(c)) return;
    b.calls.push(c);
    if (c === "accounts_status") return { offered: true, protected: true, permissions, providers: [{ id: "google", ready: true }], accounts: mine.map((x) => ({ ...x, widgets: [] })) };
    if (c === "accounts_widget") return { code: "1", changed: false, accounts: mine.map((x) => ({ id: x.id, email: x.email, provider: x.provider, may: grant(x.id), calendars: chosen(x.id).map((l) => l.title) })) };
    if (c === "accounts_permit") {
      const x = mine.find((x) => x.id === a.id);
      x.may = [...new Set([...x.may, ...a.widget.may])];
      x.holds = [...new Set([...x.holds, ...x.may])];
      b.grants[a.id] = a.widget.may;
      return null;
    }
    if (c === "accounts_widget_use") { b.grants[a.id] = a.widget.may; if (!a.widget.may.includes("calendar.see")) delete b.chosen[a.id]; return null; }
    if (c === "accounts_put_away") { b.calls.push("private-clear:" + document.querySelectorAll(".kind-frame").length); b.private = false; return null; }
    if (c === "widget_calendars") {
      if (!grant(a.id).includes("calendar.see")) throw "Not allowed.";
      open();
      if (b.hold) await b.hold;
      return lists[a.id].map(([id, title]) => ({ id, title, chosen: (b.chosen[a.id] || []).includes(id) }));
    }
    if (c === "widget_calendar_use") {
      if (!a.calendars.length || a.calendars.some((l) => !lists[a.id].some(([id]) => id === l))) throw "Choose from the calendars again.";
      b.chosen[a.id] = a.calendars;
      return null;
    }
    const event = (id, title, start, end, more = {}) => ({ id, title, start: start.toISOString(), end: end.toISOString(), allDay: false, location: "", notes: "", repeats: false, yours: true, guests: 0, ...more });
    const all = (id, title, start, end, more) => ({ id, title, start: date(start), end: date(end), allDay: true, location: "", notes: "", repeats: false, yours: true, guests: 0, ...more });
    const on = b.on ||= { c1: [event("e1", "<b>Dinner</b>", day(1, 19), day(1, 20, 30)), all("e2", "Trip", -1, 2), all("e3", "Birthday", 3, 4)],
      c2: [event("e4", "Derby", day(2, 15), day(2, 17), { repeats: true, guests: 2, notes: "Bring <b>boots</b>", location: "Pitch 2" }), event("e5", "Invited", day(2, 18), day(2, 19), { yours: false })], w1: [event("e6", "Stand-up", day(1, 9), day(1, 9, 15))] };
    if (c === "widget_event_change") {
      if (!grant(a.account).includes("calendar.change") || !b.chosen[a.account].includes(a.calendar)) throw "Not allowed.";
      const ch = JSON.parse(JSON.stringify(a.change)), list = on[a.calendar], f = ch.fields || {};
      b.changes.push(ch);
      if (b.refuse) return { state: "failed", why: b.refuse };
      if (ch.do === "create") list.push({ ...event("n" + b.changes.length, f.title, new Date(f.start), new Date(f.end)), notes: f.notes || "" });
      if (ch.do === "edit") Object.assign(list.find((x) => x.id === ch.event), f);
      if (ch.do === "move") on[ch.to].push(list.splice(list.findIndex((x) => x.id === ch.event), 1)[0]);
      return { state: "applied", why: "" };
    }
    if (c === "widget_mail_ask") {
      b.asked = a.ask;
      const one = on[a.ask.calendar].find((x) => x.id === a.ask.change.event);
      return { do: "delete-event", token: "k", account: "home@example.invalid", service: "google", event: one.title, start: one.start, allDay: one.allDay, calendar: "Football", series: a.ask.change.all, guests: one.guests };
    }
    if (c === "widget_mail_answer") {
      if (!a.yes) return { state: "cancelled", why: "" };
      on[b.asked.calendar] = on[b.asked.calendar].filter((x) => x.id !== b.asked.change.event);
      return { state: "applied", why: "" };
    }
    if (c === "widget_calendar") {
      b.spans.push([a.from, a.to]);
      b.refreshes.push(a.refresh);
      b.modes.push(a.refresh ? "refresh" : a.visible ? "visible" : "open");
      if (b.fail) throw b.fail;
      open();
      const some = mine.filter((x) => grant(x.id).includes("calendar.see") && b.chosen[x.id]?.length);
      return { accounts: some.map((x) => ({ id: x.id, email: x.email, service: "google", can: grant(x.id), calendars: chosen(x.id) })),
        events: some.flatMap((x) => b.chosen[x.id].flatMap((l) => on[l].filter((e) => !a.from || (e.start < a.to && e.end > a.from)).map((e) => ({ account: x.id, calendar: l, ...e })))), problems: [], more: b.more };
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
      page.on("pageerror", (e) => errors.push(e.message));
      let slow = 0, ahead = null;
      await page.route("http://luna-kind.localhost/**", async (route) => {
        const at = new URL(route.request().url()).pathname;
        const file = at.startsWith("/_luna/") ? path.join(ui, "kinds", at.slice(7)) : path.join(example, at.slice("/google-calendar/".length) || "view.html");
        if (!fs.existsSync(file)) return route.abort();
        if (slow && file.endsWith("view.html")) {
          await new Promise((ok) => setTimeout(ok, slow));
          ahead = await page.evaluate(() => window.box.modes.filter((mode) => mode === "open").length);
        }
        return route.fulfill({ headers: { "Content-Security-Policy": policy, "Access-Control-Allow-Origin": "*" }, path: file, contentType: { ".js": "text/javascript", ".css": "text/css" }[path.extname(file)] || "text/html" });
      });
      await page.goto(pathToFileURL(fixture).href);
      const show = (mode) => page.evaluate((m) => window.__emit("bubble-show", { mode: m, showing: ++window.shows }), mode);
      const choose = (loc, name) => loc.getByRole("button", { name, exact: true });
      const body = page.locator("#widget-body"), frame = page.frameLocator(".kind-frame");
      const box = () => page.evaluate(() => ({ ...window.box, hold: null }));
      const count = async (c) => (await box()).calls.filter((x) => x === c).length;
      const shot = (name) => page.screenshot({ path: path.join(__dirname, "out", `${name}-${colorScheme}.png`) });

      // Nothing at first, and mail access is no calendar access.
      await show("widget:0");
      await choose(body, "Use work@example.invalid").waitFor();
      await choose(body, "Use home@example.invalid").click();
      assert.equal(await body.getByRole("checkbox").count(), 3, "only what this widget asks for");
      const see = body.getByRole("checkbox", { name: "See your events" });
      assert.equal(await see.isChecked(), false);
      assert.equal(await count("widget_calendars"), 0);
      // An agent is busy: the list stays closed, and can be tried again.
      await page.evaluate(() => { window.box.busy = true; });
      await see.check();
      await choose(body, "Save Access").click();
      await body.getByText("Pi is still working.", { exact: false }).waitFor();
      assert.equal(await page.locator(".kind-frame").count(), 0, "no page before there is a calendar");
      await page.evaluate(() => { window.box.busy = false; });
      await choose(body, "Try Again").click();
      const pick = (name) => body.getByRole("checkbox", { name, exact: true });
      await pick("Home <img src=x>").waitFor();
      assert.equal(await choose(body, "Use These Calendars").isDisabled(), true);
      assert.equal(await body.locator("img").count(), 0);
      assert.equal((await box()).private, true, "agents are paused while your calendars are on screen");
      await shot("calendar-choose");

      const prefs = page.locator("#widget-prefs");
      // Leaving without choosing clears the list first, then lets agents go on.
      await choose(body, "Back").click();
      await page.waitForFunction(() => window.box.private === false);
      await choose(prefs, "Choose Calendars for home@example.invalid").click();
      await pick("Home <img src=x>").check();
      await choose(body, "Use These Calendars").click();
      await frame.getByText("<b>Dinner</b>", { exact: true }).waitFor();
      assert.equal(await frame.locator("b, img").count(), 0);
      assert.deepEqual(await frame.getByRole("heading", { level: 2 }).allTextContents().then((all) => all.slice(0, 2)), ["Today", "Tomorrow"]);
      assert.equal(await frame.getByRole("heading", { level: 2 }).count(), 3);
      // (all-day dates are the same day in every time zone)
      const rows = await frame.getByRole("listitem").allInnerTexts();
      assert.match(rows[0], /^All day, to [\s\S]*Trip$/);
      assert.match(rows[1], /19:00 – 20:30\s+<b>Dinner<\/b>/);
      assert.match(rows[2], /^All day\s+Birthday$/);
      assert.equal(await frame.getByText("Derby").count(), 0);
      await shot("calendar-events");

      // Seeing them is all it may do so far.
      for (const name of ["Edit: Trip", "Delete: Trip", "New Event"]) assert.equal(await choose(frame, name).count(), 0);
      // The page can read its events, and nothing else of the account or of Luna.
      const tried = await frame.locator("body").evaluate(async () => {
        const turned = (p) => p.then(() => "done", (e) => e.message);
        const ask = (op, data) => new Promise((ok) => {
          const id = 9000 + Math.floor(Math.random() * 1e6);
          addEventListener("message", (e) => { if (e.data?.re === id) ok(e.data.error || "done"); });
          parent.postMessage({ luna: 1, op, id, data }, "*");
        });
        return { write: await turned(luna.write("x")), list: await ask("calendars", { id: "home" }), use: await ask("calendar-use", { id: "home", calendar: "c2" }), proto: await ask("constructor") };
      });
      for (const [what, said] of Object.entries(tried)) assert.match(said, /can’t save files/, what);
      assert.equal(await count("widget_calendars"), 3);
      assert.ok(!JSON.stringify(await frame.locator("body").evaluate(() => luna.calendar())).includes("c2"), "it isn't told of the other calendars");
      assert.match(await frame.locator("body").evaluate(() => luna.eventAdd({ account: "home", calendar: "c1", title: "x" }).then(() => "done", (e) => e.message)), /Not allowed/);

      // A problem is said, and Refresh tries again.
      await page.evaluate(() => { window.box.fail = "Couldn't reach Google Calendar. Check your internet connection."; });
      await choose(frame, "Refresh").click();
      await frame.getByText("Couldn't reach Google Calendar.", { exact: false }).waitFor();
      await page.evaluate(() => { window.box.fail = ""; window.box.more = true; });
      await choose(frame, "Refresh").click();
      await frame.getByText("There’s more in Google Calendar.").waitFor();

      // Another calendar, then a second account beside it.
      const manage = () => page.locator("#btn-widget-settings").click();
      await manage();
      await choose(prefs, "Change Calendars for home@example.invalid").click();
      assert.equal(await pick("Home <img src=x>").isChecked(), true);
      await pick("Football").check();
      await choose(body, "Use These Calendars").click();
      await frame.getByText("Derby", { exact: true }).waitFor();
      await frame.getByText("Trip", { exact: true }).waitFor();
      await shot("calendar-several");
      await manage();
      await choose(prefs, "Change Calendars for home@example.invalid").click();
      await pick("Home <img src=x>").uncheck();
      await choose(body, "Use These Calendars").click();
      await frame.getByText("Derby", { exact: true }).waitFor();
      assert.equal(await frame.getByText("Trip").count(), 0);
      await manage();
      await choose(prefs, "Use work@example.invalid").click();
      await see.check();
      await choose(body, "Save Access").click();
      await pick("Work").check();
      await choose(body, "Use These Calendars").click();
      await frame.getByText("Stand-up", { exact: true }).waitFor();
      await frame.getByText("Derby", { exact: true }).waitFor();

      // Closed while the list is on its way: it never appears, and agents go on.
      await manage();
      await page.evaluate(() => { window.box.hold = new Promise((ok) => { window.box.release = ok; }); });
      await choose(prefs, "Change Calendars for home@example.invalid").click();
      await page.waitForFunction(() => window.box.private);
      await page.evaluate(() => { window.__emit("bubble-close"); });
      await page.waitForFunction(() => !document.querySelector("#bubble").classList.contains("live"));
      await page.evaluate(() => { window.box.release(); window.box.hold = null; });
      await page.waitForFunction(() => window.box.private === false);
      assert.equal(await pick("Football").count(), 0);
      assert.equal((await box()).calls.at(-1), "private-clear:0", "no page is left when agents start again");

      // Opening it starts reading at once, before its page has loaded, and reads only once.
      const before = (await box()).modes.filter((mode) => mode === "open").length;
      slow = 500;
      await show("widget:0");
      await frame.getByText("Derby", { exact: true }).waitFor();
      slow = 0;
      assert.deepEqual([ahead - before, (await box()).modes.filter((mode) => mode === "open").length - before], [1, 1]);
      const manual = (await box()).modes.filter((mode) => mode === "refresh").length;
      await choose(frame, "Refresh").click();
      await page.waitForFunction((n) => window.box.modes.filter((mode) => mode === "refresh").length === n, manual + 1);

      // Other days: asked for from one local midnight to another, and back.
      await choose(frame, "Later").click();
      await frame.getByText("Nothing in these 30 days.").waitFor();
      const [from, to] = (await box()).spans.at(-1).map((s) => new Date(s));
      assert.equal(Math.round((to - from) / 86400000), 30);
      assert.equal(from.toLocaleTimeString("en-GB", { timeZone: timezoneId, hour: "2-digit", minute: "2-digit" }), "00:00");
      await choose(frame, "Today").click();
      await frame.getByText("Derby", { exact: true }).waitFor();
      assert.deepEqual((await box()).spans.at(-1), [undefined, undefined]);

      // Allowed to change them: both calendars, and your own events only.
      await manage();
      await choose(prefs, "Manage home@example.invalid").click();
      await pick("Add and edit events").check();
      await pick("Delete events").check();
      await choose(body, "Save Access").click();
      await manage();
      await choose(prefs, "Change Calendars for home@example.invalid").click();
      await pick("Home <img src=x>").check();
      await choose(body, "Use These Calendars").click();
      await choose(frame, "Edit: Trip").waitFor();
      assert.equal(await choose(frame, "Edit: Invited").count() + await choose(frame, "Edit: Stand-up").count(), 0);
      const changes = async () => (await box()).changes, zone = await page.evaluate(() => Intl.DateTimeFormat().resolvedOptions().timeZone);
      await choose(frame, "New Event").click();
      const input = (name) => frame.getByLabel(name, { exact: true });
      const tomorrow = await page.evaluate(() => { const d = new Date(); d.setDate(d.getDate() + 1); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`; });
      await input("Title").fill("Training");
      await input("Calendar").selectOption({ label: "Football (home@example.invalid)" });
      await input("From").fill(tomorrow);
      await input("To").fill(tomorrow);
      await input("At").fill("18:00");
      await input("Until").fill("17:00");
      await choose(frame, "Save").click();
      await frame.getByText("It ends before it starts.").waitFor();
      assert.equal((await changes()).length, 0);
      await input("Until").fill("19:30");
      await input("Repeat").selectOption("week");
      await input("How many times (empty: no end)").fill("6");
      await shot("calendar-new");
      // (refused: said, and what you wrote is still there)
      await page.evaluate(() => { window.box.refuse = "Google Calendar is busy."; });
      await choose(frame, "Save").click();
      await frame.getByText("Google Calendar is busy.").waitFor();
      assert.equal(await input("Title").inputValue(), "Training");
      await page.evaluate(() => { window.box.refuse = ""; });
      await choose(frame, "Save").click();
      await frame.getByText("Training", { exact: true }).waitFor();
      const made = { do: "create", fields: { title: "Training", start: `${tomorrow}T18:00`, end: `${tomorrow}T19:30`, zone, repeat: { every: "week", times: 6 } } };
      assert.deepEqual(await changes(), [made, made]);
      // only what you changed goes along; a whole series keeps its days
      await choose(frame, "Edit: Derby").click();
      await input("Change").selectOption("all");
      assert.equal(await input("From").isVisible() || await input("At").isVisible(), false);
      await input("Place").fill("Pitch 3");
      await choose(frame, "Save").click();
      await frame.getByText("Pitch 3").waitFor();
      assert.deepEqual((await changes()).at(-1), { do: "edit", event: "e4", all: true, fields: { location: "Pitch 3" } });
      await choose(frame, "Edit: Trip").click();
      assert.equal(await input("At").isVisible(), false);
      await input("Title").fill("Long trip");
      await choose(frame, "Save").click();
      await frame.getByText("Long trip", { exact: true }).waitFor();
      assert.deepEqual((await changes()).at(-1), { do: "edit", event: "e2", all: false, fields: { title: "Long trip" } });
      await frame.getByRole("combobox", { name: "Move to another calendar: Birthday" }).selectOption({ label: "Football" });
      await page.waitForFunction(() => window.box.on.c2.some((e) => e.id === "e3"));
      // Luna asks before one is deleted.
      const dialog = page.getByRole("dialog");
      await choose(frame, "Delete all: Derby").click();
      await dialog.getByText("Delete every event of this series?").waitFor();
      await dialog.getByText("2 guests were invited.", { exact: false }).waitFor();
      await shot("calendar-delete");
      await choose(dialog, "Cancel").click();
      await frame.getByText("Derby", { exact: true }).waitFor();
      await choose(frame, "Delete: Long trip").click();
      await choose(dialog, "Delete Event").click();
      await page.waitForFunction(() => !window.box.on.c1.some((e) => e.id === "e2"));
      assert.equal(await frame.locator("b, img").count(), 0);

      // Turned off: no events, for that account only.
      await manage();
      await choose(prefs, "Manage home@example.invalid").click();
      await see.uncheck();
      await choose(body, "Save Access").click();
      await frame.getByText("Stand-up", { exact: true }).waitFor();
      assert.equal(await frame.getByText("Derby").count(), 0);
      await page.close();
      console.log(`PASS ${colorScheme}: default deny, Luna's calendar list, several calendars, other days, adding, editing, moving and confirmed deleting, private teardown, days in ${timezoneId}`);
    }
    assert.deepEqual(errors, []);
    console.log("ALL PASS");
  } finally {
    await browser.close();
    fs.rmSync(fixture, { force: true });
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
