// Settings shows what a widget can do before you add it, asks before it contacts a site,
// refuses one made for a newer Luna, asks before one keeps working in the background, and
// shows a bubble's last error with Clear.
const assert = require('assert');
const fs = require('fs');
const path = require('path');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');

(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
  const page = path.join(UI, '__perm.html');
  const handle = `(c, a) => {
    const st = window.__st || (window.__st = {
      shortcuts: [{ name: 'Weather', target: 'C:\\\\Docs\\\\Weather.md', kind: 'weather' }],
      archivedShortcuts: [], menuOrder: ['chat', 'C:\\\\Docs\\\\Weather.md', 'settings'], widgetGrants: {}, calls: [],
      errors: [{ kind: 'weather', target: 'C:\\\\Docs\\\\Weather.md', message: "Couldn't read Weather.md (file locked)", at: '12:03' }],
    });
    const caps = (o) => ({ network: [], notices: false, preload: false, reminders: false, animations: false, needsNewer: null, ...o });
    if (c === 'get_settings') return { maxShortcuts: 6, customAgents: [], extraProjects: [], ...st };
    if (c === 'save_settings') { Object.assign(st, a.settings); return null; }
    if (c === 'bubble_looks') return { yours: st.shortcuts.map(() => ({ icon: 'open', glyph: null })) };
    const kinds = [
      { id: 'weather', name: 'Weather', about: 'The forecast', ext: '.md', glyph: null, version: 1, caps: caps({ network: ['api.weather.com'], animations: true }) },
      { id: 'future', name: 'Future thing', about: 'From tomorrow', ext: '.md', glyph: null, version: 1, caps: caps({ needsNewer: '9.0.0' }) },
      { id: 'radar', name: 'Radar', about: 'Rain nearby', ext: '.md', glyph: null, version: 1, caps: caps({ network: ['api.radar.com'], background: true }) },
      { id: 'offline', name: 'Offline', about: 'Minds a list', ext: '.md', glyph: null, version: 1, caps: caps({ background: true, bubble: true }) },
      { id: 'notes', name: 'Notes', about: 'Plain notes', ext: '.md', glyph: null, version: st.updated ? 2 : 1, caps: caps(st.updated ? { background: true, bubble: true } : {}) },
    ];
    if (c === 'list_kinds') return { kinds, keepIn: 'C:\\\\Docs', folder: 'C:\\\\kinds' };
    if (c === 'pick_widget_download') {
      const k = kinds.find((item) => item.id === st.picked);
      return k && { ...k, file: 'D:/Downloads/' + k.id + '.lunawidget', fingerprint: k.id + '@1' };
    }
    if (c === 'install_download') { if (st.downloads?.length) { st.downloads = []; st.updated = true; return 'notes'; } return st.picked; }
    if (c === 'list_downloads') return st.downloads || [];
    if (c === 'grant_widget') { st.calls.push(['grant', a.id, a.sites, a.background]); st.widgetGrants = { ...st.widgetGrants, [a.id]: a.sites };
      // (like the host: a background page is allowed with its sites, and stops with them)
      st.widgetBackground = (st.widgetBackground || []).filter((id) => id !== a.id).concat(a.background === true ? [a.id] : []);
      return { maxShortcuts: 6, customAgents: [], extraProjects: [], ...st }; }
    if (c === 'widget_errors') return st.errors;
    if (c === 'clear_widget_error') { st.calls.push(['clear', a.kind, a.target]); st.errors = []; return null; }
  }`;
  fs.writeFileSync(page, fs.readFileSync(path.join(UI, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
    `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  try {
    const p = await (await b.newContext({ viewport: { width: 680, height: 900 } })).newPage();
    const errors = [];
    p.on('pageerror', (e) => errors.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(700);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    await p.waitForTimeout(700);
    // (a page opens on the next frame, as one crossfade: wait for it before acting in it)
    const openLibrary = async () => {
      await p.getByRole('button', { name: /^Widget Library/ }).click();
      await p.locator('#widget-library-page').waitFor();
    };
    const details = async (name) => {
      await p.getByRole('button', { name: `Actions for ${name}` }).click();
      await p.getByRole('menuitem', { name: 'Details', exact: true }).click();
    };
    await openLibrary();
    const card = () => p.$eval('#bubble-card', (e) => e.querySelector('.card-content:not([inert])')?.innerText.replace(/\s+/g, ' ').trim() ?? '');
    const st = () => p.evaluate(() => window.__st);

    // the bubble's card: what it can do, the site waiting for your OK, its last error
    await details('Weather');
    await p.locator('#bubble-card .kind-error').filter({ hasText: 'file locked' }).waitFor();
    let text = await card();
    assert(text.includes('Keeps its own file and settings · Contacts api.weather.com · Animations on Luna'), text);
    assert(text.includes('Wants to contact api.weather.com Allow'), text);
    assert(text.includes("Last error (12:03): Couldn't read Weather.md (file locked) Clear"), text);
    // Allow and Clear are real buttons, not underlined words: Allow stands out, and both
    // sit at the end of their line, in the same place.
    const look = await p.evaluate(() => {
      const content = document.querySelector('#bubble-card .card-content:not([inert])');
      const of = (sel) => { const e = content.querySelector(sel); const r = e.getBoundingClientRect(); return { cls: e.className, right: Math.round(r.right), width: Math.round(r.width), bg: getComputedStyle(e).backgroundImage }; };
      return { allow: of('.kind-allow > button'), clear: of('.kind-error > button'), line: Math.round(content.querySelector('.kind-allow').getBoundingClientRect().right) };
    });
    assert.match(look.allow.cls, /\bbtn\b.*\bprimary\b/, JSON.stringify(look));
    assert.match(look.clear.cls, /\bbtn\b/, JSON.stringify(look));
    assert(look.allow.bg.includes('gradient'), 'Allow has the accent fill');
    assert.equal(look.allow.right, look.clear.right, `same place (${JSON.stringify(look)})`);
    assert.equal(look.allow.right, look.line, 'at the end of the line');
    console.log('PASS Allow and Clear are buttons at the end of their line, Allow highlighted');
    // an error noted while the card is on show appears at once
    await p.evaluate(() => { window.__st.errors = [{ kind: 'weather', target: 'C:\\Docs\\Weather.md', message: 'Reported just now', at: '12:04' }]; window.__emit('widget-errors-changed', null); });
    await p.locator('#bubble-card .kind-error').filter({ hasText: 'Reported just now' }).waitFor();
    console.log('PASS an error reported while its card is open shows without reopening');
    await p.locator('#bubble-card .kind-error > button').click();
    assert(await p.locator('#bubble-card .kind-error').isHidden());
    assert.deepEqual((await st()).calls.at(-1), ['clear', 'weather', 'C:\\Docs\\Weather.md']);
    await p.locator('#bubble-card .kind-allow > button').click();
    await p.waitForFunction(() => !document.querySelector('#bubble-card .card-content:not([inert]) .kind-allow'));
    assert.deepEqual((await st()).calls.at(-1), ['grant', 'weather', ['api.weather.com'], false]);
    await p.getByRole('button', { name: 'Revoke internet access' }).click();
    await p.locator('#bubble-card .card-content:not([inert]) .kind-allow').waitFor();
    assert.deepEqual((await st()).calls.at(-1), ['grant', 'weather', [], false]);
    console.log('PASS a widget card shows what it can do, asks to allow its site, shows and clears its last error');

    const pick = async (id) => {
      await p.evaluate(id => { window.__st.picked = id; }, id);
      const install = p.getByRole('button', { name: 'Install Widget File…' });
      const back = p.locator('#draft-back');
      if (!await install.isVisible() && await p.locator('#bubble-card').isVisible()) await back.click();
      if (!await install.isVisible()) await openLibrary();
      await install.click();
    };
    await pick('future');
    await p.getByRole('textbox', { name: 'Bubble name' }).waitFor();
    text = await card();
    assert(text.includes('Needs Luna 9.0.0 or newer. Update Luna in Settings, Version.'), text);
    assert(await p.locator('#bubble-card .card-content:not([inert]) .card-form .btn.primary').isDisabled());
    console.log("PASS a widget for a newer Luna can't be installed from the file picker");

    const back = p.locator('#draft-back');
    await back.click();
    await p.locator('#bubble-card').waitFor({ state: 'hidden' });
    await pick('notes');
    await p.locator('#bubble-card .card-content:not([inert]) .card-form').waitFor();
    assert.equal(await p.locator('#bubble-card .card-content:not([inert]) .card-form .btn.primary').innerText(), 'Add');
    assert((await card()).includes('Keeps its own file and settings'));
    await back.click();
    await p.locator('#bubble-card').waitFor({ state: 'hidden' });
    await p.evaluate(() => { window.__st.widgetGrants = {}; window.__st.calls = []; });
    await pick('radar');
    const add = p.locator('#bubble-card .card-content:not([inert]) .card-form .btn.primary');
    assert.equal(await add.innerText(), 'Allow and add');
    assert((await card()).includes('Contacts api.radar.com · Keeps working while Luna runs'), await card());
    await p.fill('#bubble-card .card-content:not([inert]) .card-form .field', 'Radar at home');
    await add.click();
    await p.waitForFunction(() => window.__st.shortcuts.some((s) => s.name === 'Radar at home'));
    assert.deepEqual((await st()).calls, [['grant', 'radar', ['api.radar.com'], true]]);
    assert.deepEqual((await st()).widgetBackground, ['radar']);
    console.log('PASS a widget that contacts a site is added with Allow and add, which allows it');

    // an update that newly works in the background asks again, with its sites
    await p.evaluate(() => { window.__st.widgetBackground = []; window.__emit('settings-changed', { maxShortcuts: 6, customAgents: [], extraProjects: [], ...window.__st }); });
    // The completed Add returns to choices; reopen the installed bubble through the Library.
    await openLibrary();
    await details('Weather');
    await p.locator('#draft-back').click();
    await details('Radar at home');
    await p.locator('#bubble-card .card-content:not([inert]) .kind-allow').waitFor();
    text = await card();
    assert(text.includes('Wants to contact api.radar.com and keep working while Luna runs Allow'), text);
    await p.locator('#bubble-card .card-content:not([inert]) .kind-allow > button').click();
    await p.waitForFunction(() => !document.querySelector('#bubble-card .card-content:not([inert]) .kind-allow'));
    assert.deepEqual((await st()).widgetBackground, ['radar']);
    console.log('PASS a widget newly asking to work in the background is allowed again first');

    // one that keeps working but contacts no site: allowed as it's added, and can be stopped
    const live = p.locator('#bubble-card .card-content:not([inert])');
    await pick('offline');
    await live.locator('.card-form').waitFor();
    assert.equal(await live.locator('.card-form .btn.primary').innerText(), 'Allow and add');
    assert((await card()).includes('Keeps working while Luna runs · Messages over Luna’s head'), await card());
    await live.locator('.card-form .field').fill('Offline list');
    await live.locator('.card-form .btn.primary').click();
    await p.waitForFunction(() => window.__st.shortcuts.some((s) => s.name === 'Offline list'));
    assert.deepEqual((await st()).calls.at(-1), ['grant', 'offline', [], true]);
    await openLibrary();
    await details('Offline list');
    await live.getByRole('button', { name: 'Stop background work' }).click();
    await live.locator('.kind-allow').getByText('Wants to keep working while Luna runs').waitFor();
    assert.deepEqual((await st()).calls.at(-1), ['grant', 'offline', [], false]);
    await live.locator('.kind-allow > button').click();
    await live.getByRole('button', { name: 'Stop background work' }).waitFor();
    assert.deepEqual((await st()).calls.at(-1), ['grant', 'offline', [], true]);
    console.log('PASS a widget that only keeps working is allowed, stopped and allowed again');

    // an update that newly keeps working, with no sites to name (as the To-do list's does)
    await pick('notes');
    await live.locator('.card-form').waitFor();
    await live.locator('.card-form .field').fill('Plain notes');
    await live.locator('.card-form .btn.primary').click();
    await p.waitForFunction(() => window.__st.shortcuts.some((s) => s.name === 'Plain notes'));
    await p.evaluate(() => { window.__st.downloads = [{ file: 'D:/Downloads/notes.lunawidget', fingerprint: 'n@2', id: 'notes', name: 'Notes', about: '', ext: '.md', glyph: null, version: 2,
      caps: { network: [], background: true, bubble: true } }]; });
    await openLibrary();
    await details('Plain notes');
    await live.getByRole('button', { name: 'Allow and update' }).click({ timeout: 6000 });
    await live.getByRole('button', { name: 'Stop background work' }).waitFor();
    assert.deepEqual((await st()).calls.at(-1), ['grant', 'notes', [], true]);
    console.log('PASS one press updates a widget and allows it to keep working');

    await pick('weather');
    await p.locator('#bubble-card .card-content:not([inert]) strong').filter({ hasText: 'Weather' }).waitFor();
    assert.equal(await p.locator('#bubble-card .card-content:not([inert]) .card-form').count(), 0);
    assert.equal((await st()).shortcuts.filter((s) => s.kind === 'weather').length, 1);
    console.log('PASS picking a file for an installed widget opens its existing card, not a second Add step');
    assert.deepEqual(errors, []);
    console.log('ALL PASS');
  } finally {
    await b.close();
    fs.rmSync(page, { force: true });
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
