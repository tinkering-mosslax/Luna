// Drive the Google Calendar example through Luna's widget bridge with a stand-in native service:
// nothing is allowed at first, Luna's own list chooses the calendar, and the page gets that one only.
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
  const b = window.box = { calls: [], grants: {}, chosen: {}, private: false, busy: false, fail: "", more: false, hold: null };
  const mine = [
    { id: "home", email: "home@example.invalid", provider: "google", signedIn: true, may: [], holds: [] },
    { id: "work", email: "work@example.invalid", provider: "google", signedIn: true, may: ["mail.see"], holds: ["mail.see"] },
  ];
  const connect = { way: "account", ...manifest.connect }, kind = "google-calendar", target = "D:/Google Calendar.txt";
  const permissions = [
    { id: "mail.see", name: "See your inbox", service: "Email", words: "Mail", needs: null, providers: ["google"] },
    { id: "calendar.see", name: "See your events", service: "Calendar", words: "Titles and times in one calendar you choose", needs: null, providers: ["google"] },
  ];
  const lists = { home: [["c1", "Home <img src=x>"], ["c2", "Football"]], work: [["w1", "Work"]] };
  const grant = (id) => (b.grants[id] || []).filter((p) => mine.find((a) => a.id === id).may.includes(p));
  const title = (id) => lists[id].find(([c]) => c === b.chosen[id])?.[1] ?? null;
  const day = (n, h, m = 0) => { const d = new Date(); return new Date(d.getFullYear(), d.getMonth(), d.getDate() + n, h, m); };
  const date = (n) => { const d = day(n, 12); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`; };
  const open = () => { if (b.busy) throw "Pi is still working. Try again when it's done."; b.private = true; };
  const settings = { shortcuts: [{ name: "Google Calendar", kind, target, features: {} }], customAgents: [], extraProjects: [], maxShortcuts: 6, widgetSites: {} };
  window.shows = 100;
  window.__MOCK = { async handle(c, a) {
    if (c === "get_settings") return settings;
    if (c === "list_kinds") return { kinds: [{ id: kind, name: "Google Calendar", version: 1, caps: { connect } }], keepIn: "", folder: "" };
    if (c === "widget_info") return { name: "Google Calendar", target, kindVersion: 1, features: {}, options: [], private: true, connect, widget: { kind: "kind", id: kind, url: "http://luna-kind.localhost/google-calendar/" } };
    if (!/^(accounts_|widget_(mail|calendar))/.test(c)) return;
    b.calls.push(c);
    if (c === "accounts_status") return { offered: true, protected: true, permissions, providers: [{ id: "google", ready: true }], accounts: mine.map((x) => ({ ...x, widgets: [] })) };
    if (c === "accounts_widget") return { code: "1", changed: false, accounts: mine.map((x) => ({ id: x.id, email: x.email, provider: x.provider, may: grant(x.id), calendar: title(x.id) })) };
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
      return lists[a.id].map(([id, title]) => ({ id, title }));
    }
    if (c === "widget_calendar_use") {
      if (!lists[a.id].some(([id]) => id === a.calendar)) throw "Choose a calendar from the list again.";
      b.chosen[a.id] = a.calendar;
      return null;
    }
    if (c === "widget_calendar") {
      if (b.fail) throw b.fail;
      open();
      const some = mine.filter((x) => grant(x.id).includes("calendar.see") && b.chosen[x.id]);
      const event = (title, start, end) => ({ title, start: start.toISOString(), end: end.toISOString(), allDay: false });
      const of = { c1: [event("<b>Dinner</b>", day(1, 19), day(1, 20, 30)), { title: "Trip", start: date(-1), end: date(2), allDay: true }, { title: "Birthday", start: date(3), end: date(4), allDay: true }],
        c2: [event("Derby", day(2, 15), day(2, 17))], w1: [event("Stand-up", day(1, 9), day(1, 9, 15))] };
      return { accounts: some.map((x) => ({ id: x.id, email: x.email, service: "google", calendar: title(x.id) })),
        events: some.flatMap((x) => of[b.chosen[x.id]].map((e) => ({ account: x.id, ...e }))), problems: [], more: b.more };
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
          ahead = await page.evaluate(() => window.box.calls.filter((c) => c === "widget_calendar").length);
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
      assert.equal(await body.getByRole("checkbox").count(), 1, "only what this widget asks for");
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
      await choose(body, "Home <img src=x>").waitFor();
      assert.equal(await body.locator("img").count(), 0);
      assert.equal((await box()).private, true, "agents are paused while your calendars are on screen");
      await shot("calendar-choose");

      // Leaving without choosing clears the list first, then lets agents go on.
      await choose(body, "Back").click();
      await page.waitForFunction(() => window.box.private === false);
      await choose(body, "Choose Calendar for home@example.invalid").click();
      await choose(body, "Home <img src=x>").click();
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
      assert.ok(!JSON.stringify(await frame.locator("body").evaluate(() => luna.calendar())).includes("c1"), "it isn't told the calendar's id");

      // A problem is said, and Refresh tries again.
      await page.evaluate(() => { window.box.fail = "Couldn't reach Google Calendar. Check your internet connection."; });
      await choose(frame, "Refresh").click();
      await frame.getByText("Couldn't reach Google Calendar.", { exact: false }).waitFor();
      await page.evaluate(() => { window.box.fail = ""; window.box.more = true; });
      await choose(frame, "Refresh").click();
      await frame.getByText("There’s more in Google Calendar.").waitFor();

      // Another calendar, then a second account beside it.
      const manage = async () => {
        await page.locator("#btn-widget-settings").click();
        await choose(page.locator("#widget-prefs"), "Manage Account Access…").click();
      };
      await manage();
      await choose(body, "Change Calendar for home@example.invalid").click();
      await choose(body, "Football").click();
      await frame.getByText("Derby", { exact: true }).waitFor();
      assert.equal(await frame.getByText("Trip").count(), 0);
      await manage();
      await choose(body, "Use work@example.invalid").click();
      await see.check();
      await choose(body, "Save Access").click();
      await choose(body, "Work").click();
      await frame.getByText("Stand-up", { exact: true }).waitFor();
      await frame.getByText("Derby", { exact: true }).waitFor();

      // Closed while the list is on its way: it never appears, and agents go on.
      await manage();
      await page.evaluate(() => { window.box.hold = new Promise((ok) => { window.box.release = ok; }); });
      await choose(body, "Change Calendar for home@example.invalid").click();
      await page.waitForFunction(() => window.box.private);
      await page.evaluate(() => { window.__emit("bubble-close"); });
      await page.waitForFunction(() => !document.querySelector("#bubble").classList.contains("live"));
      await page.evaluate(() => { window.box.release(); window.box.hold = null; });
      await page.waitForFunction(() => window.box.private === false);
      assert.equal(await choose(body, "Football").count(), 0);
      assert.equal((await box()).calls.at(-1), "private-clear:0", "no page is left when agents start again");

      // Opening it starts reading at once, before its page has loaded, and reads only once.
      const before = await count("widget_calendar");
      slow = 500;
      await show("widget:0");
      await frame.getByText("Derby", { exact: true }).waitFor();
      slow = 0;
      assert.deepEqual([ahead - before, await count("widget_calendar") - before], [1, 1]);
      await choose(frame, "Refresh").click();
      await page.waitForFunction((n) => window.box.calls.filter((c) => c === "widget_calendar").length === n, before + 2);

      // Turned off: no events, for that account only.
      await manage();
      await choose(body, "Manage home@example.invalid").click();
      await see.uncheck();
      await choose(body, "Save Access").click();
      await frame.getByText("Stand-up", { exact: true }).waitFor();
      assert.equal(await frame.getByText("Derby").count(), 0);
      await page.close();
      console.log(`PASS ${colorScheme}: default deny, Luna's calendar list, one calendar per account, private teardown, days in ${timezoneId}`);
    }
    assert.deepEqual(errors, []);
    console.log("ALL PASS");
  } finally {
    await browser.close();
    fs.rmSync(fixture, { force: true });
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
