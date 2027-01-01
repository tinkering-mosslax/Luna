// How Luna hosts a widget that works with a website (kind.json `site`), with a synthetic
// package (not YouTube Music): nothing of the site until it's allowed; then its page gets
// what the site's script reports, and its messages reach only that script; its Widget
// Settings choices; its height (`fitContent`); Open shows the site's whole page.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');

const ui = path.join(__dirname, '../../ui');
const fixtures = path.join(__dirname, 'fixtures');
const page = path.join(ui, '__site_widget_test.html');
const policy = fs.readFileSync(path.join(__dirname, '../../src-tauri/src/kinds.rs'), 'utf8')
  .match(/pub const PAGE_POLICY: &str = "([^"]+)"/)[1];
const boot = `window.__LUNA_MODE = 'chat'; window.__LUNA_ANCHOR = { side: 'above', tail: 340, room: 800 };
  const update = new URL(location.href).searchParams.has('update');
  window.allowed = update;
  window.version = 1;
  const reconnect = new URL(location.href).searchParams.has('reconnect');
  const fresh = new URL(location.href).searchParams.has('fresh');
  window.installed = !reconnect && !fresh;
  const download = { id: 'tunes', name: 'Tunes', file: 'D:/Downloads/tunes.lunawidget',
    fingerprint: 'tunes@1', version: 1, caps: { site: 'tunes.example.com', network: [] } };
  window.saved = { shortcuts: [{ name: 'Tunes', kind: 'tunes', target: 'https://tunes.example.com/', features: {} }] };
  if (fresh) window.saved.shortcuts = [];
  const info = () => ({ name: 'Tunes', target: 'https://tunes.example.com/', kindVersion: 1, fitContent: true,
    features: window.saved.shortcuts[0].features,
    options: [{ id: 'search', label: 'Search', on: window.saved.shortcuts[0].features?.options?.search ?? true }],
    site: { host: 'tunes.example.com', allowed: window.allowed },
    connect: window.connect || { way: 'site', host: 'tunes.example.com', why: 'Play your <b>tunes</b> here' },
    ...(window.allowed ? { label: 'web-1', state: { title: 'First report', site: 'tunes.example.com' } } : {}),
    widget: { kind: 'kind', id: 'tunes', url: 'http://luna-kind.localhost/tunes/' } });
  window.__MOCK = { handle(c, a) {
    if (c === 'widget_info') return info();
    if (c === 'get_settings') return { ...window.saved, widgetSites: window.allowed ? { tunes: 'https://tunes.example.com' } : {}, maxShortcuts: reconnect ? 1 : 6, customAgents: [], extraProjects: [] };
    if (c === 'save_settings') { Object.assign(window.saved, a.settings); return null; }
    if (c === 'list_kinds') return { kinds: window.installed ? [{ ...download, version: window.version }] : [], keepIn: '', folder: '' };
    if (c === 'list_downloads') return update && window.version === 1 ? [{ ...download, version: 2 }] : window.installed ? [] : [download];
    if (c === 'install_download') {
      if (a.fingerprint !== download.fingerprint) throw Error('Not the reviewed download');
      window.installed = true;
      // (as Luna does: a replaced package loses its site until it's allowed again)
      if (update) { window.version = 2; window.allowed = false; }
      return download.id;
    }
    if (c === 'grant_widget_site') {
      if (!window.installed || a.id !== download.id || (a.site && a.site !== download.caps.site)) throw Error('Wrong site');
      window.allowed = !!a.site;
      return { ...window.saved, maxShortcuts: 1, widgetSites: window.allowed ? { tunes: 'https://tunes.example.com' } : {} };
    }
    if (c === 'widget_act') { (window.acts = window.acts || []).push(a); return null; }
    if (c === 'widget_sign_out') { window.signedOut = a.index; return null; }
  } };`;

(async () => {
  const b = await chromium.launch();
  try {
    const html = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    fs.writeFileSync(page, html.replace('<script src="chat.js"></script>',
      `<script>${boot}\n${mock}</script><script src="chat.js"></script>`));
    const p = await b.newPage({ viewport: { width: 680, height: 900 } });
    const errors = [];
    p.on('pageerror', (e) => errors.push(e.message));
    const serve = (page) => page.route('http://luna-kind.localhost/**', (route) => {
      const headers = { 'Content-Security-Policy': policy, 'Access-Control-Allow-Origin': '*' };
      const resource = new URL(route.request().url()).pathname;
      if (resource === '/tunes/') {
        return route.fulfill({ headers, contentType: 'text/html',
          body: fs.readFileSync(path.join(fixtures, 'site-kind.html'), 'utf8').replace('<head>',
            '<head><link rel="stylesheet" href="/_luna/kit.css"><script src="/_luna/kit.js"></script>') });
      }
      const files = { '/_luna/kit.js': [path.join(ui, 'kinds/kit.js'), 'text/javascript'], '/_luna/kit.css': [path.join(ui, 'kinds/kit.css'), 'text/css'] };
      if (files[resource]) return route.fulfill({ headers, path: files[resource][0], contentType: files[resource][1] });
      return route.fulfill({ status: 404 });
    });
    await serve(p);
    await p.goto(pathToFileURL(page).href);
    await p.locator('#bubble.live').waitFor();
    const show = (mode, showing) => p.evaluate(([mode, showing]) => window.__emit('bubble-show', { mode, showing }), [mode, showing]);

    // 1. Not allowed yet: no page, no site, just what it would do.
    await show('widget:0', 1);
    await p.locator('#widget-body .widget-empty').getByText(/uses tunes\.example\.com, signed in as you\. It can see and do what you can there/).waitFor();
    assert.equal(await p.locator('.kind-frame').count(), 0, 'nothing of the widget runs before you allow its site');
    console.log('PASS a site widget shows nothing of the site until it is allowed');

    // 2. Allowed: its page gets the site's report, and only its own site's.
    // Connect is right there, and the widget opens in place.
    await p.locator('#widget-body').getByRole('button', { name: 'Connect', exact: true }).click();
    const frame = p.frameLocator('.kind-frame');
    await frame.locator('#state').getByText('First report', { exact: true }).waitFor();
    assert.deepEqual(JSON.parse(await frame.locator('#options').textContent()), { search: true });
    await p.evaluate(() => window.__emit('widget-state', { label: 'web-2', state: { title: 'Someone else' } }));
    await p.evaluate(() => window.__emit('widget-state', { label: 'web-1', state: { title: 'Now playing' } }));
    await frame.locator('#state').getByText('Now playing', { exact: true }).waitFor();
    console.log('PASS its page gets what its own site reports, not another site');

    // 3. Its messages go to its own script, with its own bubble; sign-out goes to Luna.
    await p.locator('#bubble.live:not(.pop)').waitFor();
    await frame.locator('#play').click();
    await frame.locator('#state[data-sent="ok"]').waitFor();
    assert.deepEqual(await p.evaluate(() => window.acts), [{ index: 0, label: 'web-1', message: { action: 'play', value: 1 } }]);
    await frame.locator('#signout').click();
    await p.waitForFunction(() => window.signedOut === 0);
    console.log('PASS its messages reach only its own script, and sign-out goes through Luna');

    const account = p.locator('#btn-widget-account'), settings = p.locator('#btn-widget-settings');
    assert(await account.isHidden());
    const report = signedIn => p.evaluate(signedIn => window.__emit('widget-state', {
      label: 'web-1', state: { title: 'Now playing', signedIn },
    }), signedIn);
    await report(true);
    await account.waitFor();
    const a = await account.boundingBox(), s = await settings.boundingBox();
    assert.equal(a.y + a.height / 2, s.y + s.height / 2, 'Account and Widget Settings share a row');
    assert(a.x + a.width <= s.x, 'Account sits beside Settings, not over it');
    await account.click();
    await frame.locator('#state[data-account="opened"]').waitFor();
    await report(false);
    await account.waitFor({ state: 'hidden' });
    await report(true);
    await account.waitFor();
    console.log('PASS the site Account button shares the Settings row and calls only its own widget');

    // 4. It fits its content: the frame follows the page's height (and the bubble with it).
    await p.waitForFunction(() => /px$/.test(document.querySelector('.kind-frame').style.height));
    const before = await p.locator('.kind-frame').evaluate(f => parseFloat(f.style.height));
    // Change the content in the iframe itself, not by clicking a moving target while
    // the host is following the first height change.
    const tall = enabled => frame.locator('#extra').evaluate((el, on) => el.classList.toggle('tall', on), enabled);
    await tall(true);
    await p.waitForFunction(h => parseFloat(document.querySelector('.kind-frame').style.height) > h + 100, before);
    await tall(false);
    await p.waitForFunction(h => Math.abs(parseFloat(document.querySelector('.kind-frame').style.height) - h) < 2, before);
    console.log('PASS a page that fits its content grows and shrinks with it');

    // 5. Its choices in Widget Settings: saved on the bubble, given to the page at once.
    await p.locator('#btn-widget-settings').click();
    const toggle = p.locator('#widget-prefs label.item').filter({ hasText: 'Search' }).locator('input');
    await toggle.waitFor();
    assert(await account.isHidden());
    assert.equal(await toggle.isChecked(), true);
    await toggle.click();
    await p.waitForFunction(() => window.saved.shortcuts[0].features?.options?.search === false);
    await p.locator('#btn-widget-back').click();
    await frame.locator('#options').getByText('{"search":false}', { exact: true }).waitFor();
    assert.ok(await p.locator('#widget-prefs').isHidden());
    await account.waitFor();
    console.log('PASS its own choices are saved on its bubble and reach its page');

    // 6. Full page: the widget tucks away, then Luna shows the site's whole page.
    await p.waitForFunction(() => !document.querySelector('#bubble').classList.contains('page-motion') && !document.querySelector('.kind-frame').closest('[inert]'));
    await p.waitForTimeout(250);
    await p.evaluate(() => { window.__calls.length = 0; });
    await frame.locator('#full').click();
    await p.waitForFunction(() => window.__calls.some((c) => c[0] === 'widget_page'), null, { timeout: 3000 });
    assert.deepEqual(await p.evaluate(() => window.__calls.map((c) => c[0]).filter((c) => ['tuck_away', 'widget_page'].includes(c))), ['tuck_away', 'widget_page']);
    console.log('PASS Open shows the site\'s whole page after the widget tucks away');
    assert.deepEqual(errors, []);

    // An update keeps working with its site from the one press that installed it.
    const up = await b.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' });
    await up.goto(pathToFileURL(page).href + '?update');
    await up.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    await up.getByRole('button', { name: /^Widget Library/ }).click();
    // On its own row above the widgets, without opening Details.
    const updates = up.locator('#library-updates'), row = updates.locator('li');
    await row.waitFor();
    assert.match(await row.innerText(), /Tunes update\s+Works with tunes\.example\.com, signed in as you\s+Allow and update/);
    assert((await updates.boundingBox()).y < (await up.locator('#menu-row').boundingBox()).y);
    assert(await up.locator('#library-downloads').isHidden(), 'listed once');
    fs.mkdirSync(path.join(__dirname, 'out'), { recursive: true });
    await up.screenshot({ path: path.join(__dirname, 'out/library-update.png') });
    await row.getByRole('button', { name: 'Allow and update Tunes', exact: true }).click();
    await up.getByText('Tunes is up to date').waitFor();
    assert.deepEqual(await up.evaluate(() => [window.version, window.allowed]), [2, true]);
    await updates.waitFor({ state: 'hidden' });
    await up.getByRole('button', { name: 'Actions for Tunes', exact: true }).click();
    await up.getByRole('menuitem', { name: 'Details', exact: true }).click();
    const card = up.locator('#bubble-card .card-content:not([inert])');
    await card.getByText('Connected to tunes.example.com', { exact: true }).waitFor();
    assert.equal(await card.getByRole('button', { name: 'Allow', exact: true }).count(), 0, 'nothing left to allow');
    console.log('PASS one press updates a site widget and keeps it working with its site');

    // Connect goes on to the website's own sign-in when it says you're signed out there, once.
    const joined = await b.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' });
    await serve(joined);
    const count = (name) => joined.evaluate((n) => window.__calls.filter((c) => c[0] === n).length, name);
    const says = (state) => joined.evaluate((s) => window.__emit('widget-state', { label: 'web-1', state: s }), state);
    const connect = async () => {
      await joined.goto(pathToFileURL(page).href);
      await joined.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0', showing: 1 }));
      await joined.locator('#widget-body strong').getByText('Play your <b>tunes</b> here', { exact: true }).waitFor();
      await joined.locator('#widget-body').getByRole('button', { name: 'Connect', exact: true }).click();
      await joined.frameLocator('.kind-frame').locator('#state').getByText('First report', { exact: true }).waitFor();
    };
    await connect();
    assert.equal(await count('widget_page'), 0, 'nothing until the site says');
    await says({ title: 'Guest', signIn: true });
    await joined.waitForFunction(() => window.__calls.some((c) => c[0] === 'widget_page'));
    assert.deepEqual(await joined.evaluate(() => window.acts), [{ index: 0, label: 'web-1', message: { action: 'signin' } }]);
    await connect();
    await says({ title: 'Mine', signIn: false });
    await says({ title: 'Guest', signIn: true });
    await joined.waitForTimeout(400);
    assert.equal(await count('widget_page'), 0, 'already signed in: it never opens later by itself');
    // Opening it another day, signed out, is not pressing Connect.
    await joined.goto(pathToFileURL(page).href);
    await joined.evaluate(() => { window.allowed = true; window.__emit('bubble-show', { mode: 'widget:0', showing: 1 }); });
    await joined.frameLocator('.kind-frame').locator('#state').getByText('First report', { exact: true }).waitFor();
    await says({ title: 'Guest', signIn: true });
    await joined.waitForTimeout(400);
    assert.equal(await count('widget_page'), 0);
    // A way this Luna can't connect yet: says so, runs nothing, offers nothing.
    for (const [connect, words] of [
      [{ way: 'account', services: ['google', 'microsoft'], reads: 'mail', why: 'See your emails' }, 'needs your Google or Microsoft account to read your email'],
      [{ way: 'key', host: 'api.example.com', why: '' }, 'needs a key from api.example.com'],
      [{ way: 'unknown', why: '' }, 'in a way this version of Luna doesn’t know'],
    ]) {
      await joined.goto(pathToFileURL(page).href);
      await joined.evaluate((c) => { window.connect = c; window.allowed = true; window.__emit('bubble-show', { mode: 'widget:0', showing: 1 }); }, connect);
      await joined.locator('#widget-body .widget-empty').getByText(words, { exact: false }).waitFor();
      assert.equal(await joined.locator('.kind-frame, #widget-body button').count(), 0);
    }
    console.log('PASS Connect opens the website sign-in once when needed, and other ways say they are not ready');

    // Its page goes on asking its site after the widget is put away, and is turned down. What it
    // says about that is for nobody: it isn't there when the widget opens again.
    const away = await b.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' });
    await serve(away);
    await away.goto(pathToFileURL(page).href);
    await away.evaluate(() => { window.allowed = true; window.__emit('bubble-show', { mode: 'widget:0', showing: 1 }); });
    const closed = await (await away.waitForSelector('#widget-body iframe')).contentFrame();
    await closed.waitForFunction(() => window.luna?.site);
    await closed.evaluate(() => { setInterval(() => luna.site.send({ action: 'report' }).catch((e) => { window.refused = true; luna.say(String(e?.message || e)); }), 60); });
    await away.waitForTimeout(300);
    assert.equal(await away.locator('.note-line.show').count(), 0, 'nothing to say while it is open');
    await away.evaluate(() => window.__emit('bubble-close', {}));
    await closed.waitForFunction(() => window.refused);
    await away.waitForTimeout(200);
    assert.equal(await away.locator('.note-line.show').count(), 0, 'nor once it is put away');
    console.log('PASS a widget that is put away says nothing');

    // Widget Settings: the website comes first, in the same words, with what you can do about it.
    const own = await b.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' });
    await serve(own);
    await own.goto(pathToFileURL(page).href);
    await own.evaluate(() => { window.allowed = true; window.__emit('bubble-show', { mode: 'widget:0', showing: 1 }); });
    await own.frameLocator('.kind-frame').locator('#state').getByText('First report', { exact: true }).waitFor();
    const report2 = (signIn) => own.evaluate((s) => window.__emit('widget-state', { label: 'web-1', state: { title: 'Now', signIn: s } }), signIn);
    const prefs = own.locator('#widget-prefs'), row2 = prefs.locator('.account-row');
    const openPrefs = async () => { await own.locator('#btn-widget-settings').click(); await row2.waitFor(); };
    await report2(false);
    await openPrefs();
    assert.equal(await prefs.locator('.group-title').first().textContent(), 'Connection');
    assert.match(await row2.innerText(), /^tunes\.example\.com\s+Signed in\s+Disconnect$/);
    await own.locator('#btn-widget-back').click();
    await own.waitForFunction(() => document.querySelector('#widget-prefs').hidden);
    await report2(true);
    await openPrefs();
    assert.match(await row2.innerText(), /^tunes\.example\.com\s+Signed out\s+Sign In\s+Disconnect$/);
    await row2.getByRole('button', { name: 'Disconnect' }).click();
    await own.locator('#widget-body').getByRole('button', { name: 'Connect', exact: true }).waitFor();
    assert.equal(await own.locator('.kind-frame').count(), 0, 'its page is gone at once');
    assert.equal(await own.evaluate(() => window.allowed), false);
    await openPrefs();
    assert.match(await row2.innerText(), /Not connected\s+Connect…$/);
    await row2.getByRole('button', { name: 'Connect…' }).click();
    await own.locator('#widget-body').getByRole('button', { name: 'Connect', exact: true }).click();
    await own.locator('.note-line.show').getByText('Connecting to tunes.example.com…').waitFor();
    await own.frameLocator('.kind-frame').locator('#state').getByText('First report', { exact: true }).waitFor();
    await report2(false);
    await own.locator('.note-line.show').getByText('Connected. You’re signed in.').waitFor();
    await report2(true);
    await openPrefs();
    await own.evaluate(() => { window.__calls.length = 0; });
    await row2.getByRole('button', { name: 'Sign In' }).click();
    await own.waitForFunction(() => window.__calls.some((c) => c[0] === 'widget_page'));
    console.log('PASS Widget Settings says whether it is connected, and connects, signs in and disconnects');

    // A new one: adding it connects nothing. It opens, and asks there.
    const added = await b.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' });
    await added.goto(pathToFileURL(page).href + '?fresh');
    await added.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    await added.getByRole('button', { name: /^Widget Library/ }).click();
    await added.locator('#library-downloads').getByRole('button', { name: 'Install…', exact: true }).click();
    await added.getByText('Next, you connect it to tunes.example.com.').waitFor();
    await added.getByRole('button', { name: 'Add', exact: true }).click();
    await added.waitForFunction(() => window.__calls.some((c) => c[0] === 'show_widget'));
    assert.deepEqual(await added.evaluate(() => [window.installed, window.allowed, window.__calls.find((c) => c[0] === 'show_widget')[1]]),
      [true, false, { kind: 'tunes', target: 'https://tunes.example.com/' }]);
    await added.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0', showing: 1 }));
    await added.locator('#widget-body').getByRole('button', { name: 'Connect', exact: true }).waitFor();
    console.log('PASS a new widget opens on Connect, and nothing is connected before that');

    // Installing for a migrated bubble repairs it even when the menu has no free slot.
    const repair = await b.newPage({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' });
    await repair.goto(pathToFileURL(page).href + '?reconnect');
    await repair.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    await repair.getByRole('button', { name: /^Widget Library/ }).click();
    await repair.locator('#library-downloads').getByRole('button', { name: 'Install…', exact: true }).click();
    await repair.getByText('Use the existing Tunes bubble. Its chats and settings stay.').waitFor();
    assert.deepEqual(await repair.evaluate(() => [window.installed, window.allowed]), [false, false]);
    await repair.getByRole('button', { name: 'Allow and install', exact: true }).click();
    await repair.waitForFunction(() => window.installed && window.allowed);
    assert.deepEqual(await repair.evaluate(() => window.saved.shortcuts),
      [{ name: 'Tunes', kind: 'tunes', target: 'https://tunes.example.com/', features: {} }]);
    console.log('PASS a migrated bubble gets its reviewed package without adding a duplicate or needing a free slot');
    console.log('ALL PASS');
  } finally {
    fs.rmSync(page, { force: true });
    await b.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
