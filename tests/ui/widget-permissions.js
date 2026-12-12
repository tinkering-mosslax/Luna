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
    if (c === 'list_kinds') return { kinds: [
      { id: 'weather', name: 'Weather', about: 'The forecast', ext: '.md', glyph: null, version: 1, caps: caps({ network: ['api.weather.com'], animations: true }) },
      { id: 'future', name: 'Future thing', about: 'From tomorrow', ext: '.md', glyph: null, version: 1, caps: caps({ needsNewer: '9.0.0' }) },
      { id: 'radar', name: 'Radar', about: 'Rain nearby', ext: '.md', glyph: null, version: 1, caps: caps({ network: ['api.radar.com'], background: true }) },
      { id: 'notes', name: 'Notes', about: 'Plain notes', ext: '.md', glyph: null, version: 1, caps: caps({}) },
    ], keepIn: 'C:\\\\Docs', folder: 'C:\\\\kinds' };
    if (c === 'list_downloads') return st.discarded ? [] : [{ file: 'C:/Users/me/Downloads/future-sample.lunawidget', id: 'unwanted', name: 'Unwanted download', about: 'Not for me', ext: '.md', version: 1, glyph: null, fingerprint: 'f1', caps: caps({}) }];
    if (c === 'discard_download') { st.calls.push(['discard', a.file, a.fingerprint]); st.discarded = true; return null; }
    if (c === 'grant_widget') { st.calls.push(['grant', a.id, a.sites, a.background]); st.widgetGrants = { ...st.widgetGrants, [a.id]: a.sites };
      // (like the host: a background page is allowed with its sites, and stops with them)
      st.widgetBackground = (st.widgetBackground || []).filter((id) => id !== a.id).concat(a.sites.length && a.background === true ? [a.id] : []);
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
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
    await p.waitForTimeout(700);
    const card = () => p.$eval('#bubble-card', (e) => e.querySelector('.card-content:not([inert])')?.innerText.replace(/\s+/g, ' ').trim() ?? '');
    const st = () => p.evaluate(() => window.__st);

    // the bubble's card: what it can do, the site waiting for your OK, its last error
    await p.locator('#menu-row .mb').filter({ hasText: 'Weather' }).locator('.mb-face').click();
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

    // the gallery: a widget made for a newer Luna says so and can't be added
    await p.click('#menu-row .mb.add .mb-face');
    await p.waitForTimeout(300);
    const future = p.getByRole('button', { name: /^Future thing / });
    assert((await future.innerText()).includes('Needs Luna 9.0.0 or newer'));
    await future.click();
    await p.waitForTimeout(300);
    text = await card();
    assert(text.includes('Needs Luna 9.0.0 or newer. Update Luna in Settings, Version.'), text);
    assert(await p.locator('#bubble-card .card-form .btn.primary').isDisabled());
    console.log('PASS a widget for a newer Luna says so in the gallery and can\'t be added');

    // a plain widget: Add; one that contacts a site: Allow and add, and the site is allowed
    await p.locator('#bubble-card .back-link').click();
    await p.waitForTimeout(300);
    await p.getByRole('button', { name: /^Notes / }).click();
    await p.waitForTimeout(300);
    assert.equal(await p.locator('#bubble-card .card-form .btn.primary').innerText(), 'Add');
    assert((await card()).includes('Keeps its own file and settings'));
    await p.locator('#bubble-card .back-link').click();
    await p.waitForTimeout(300);
    await p.evaluate(() => { window.__st.widgetGrants = {}; window.__st.calls = []; });
    await p.getByRole('button', { name: /^Radar / }).click();
    await p.waitForTimeout(300);
    const add = p.locator('#bubble-card .card-form .btn.primary');
    assert.equal(await add.innerText(), 'Allow and add');
    assert((await card()).includes('Contacts api.radar.com · Keeps working while Luna runs'), await card());
    await p.fill('#bubble-card .card-form .field', 'Radar at home');
    await add.click();
    await p.waitForFunction(() => window.__st.shortcuts.some((s) => s.name === 'Radar at home'));
    assert.deepEqual((await st()).calls, [['grant', 'radar', ['api.radar.com'], true]]);
    assert.deepEqual((await st()).widgetBackground, ['radar']);
    console.log('PASS a widget that contacts a site is added with Allow and add, which allows it');

    // an update that newly works in the background asks again, with its sites
    await p.evaluate(() => { window.__st.widgetBackground = []; window.__emit('settings-changed', { maxShortcuts: 6, customAgents: [], extraProjects: [], ...window.__st }); });
    // (the card is drawn afresh when shown: look at another bubble, then back)
    await p.locator('#menu-row .mb').filter({ hasText: 'Weather' }).locator('.mb-face').click();
    await p.waitForTimeout(400);
    await p.locator('#menu-row .mb').filter({ hasText: 'Radar at home' }).locator('.mb-face').click();
    await p.locator('#bubble-card .card-content:not([inert]) .kind-allow').waitFor();
    text = await card();
    assert(text.includes('Wants to contact api.radar.com and keep working while Luna runs Allow'), text);
    await p.locator('#bubble-card .card-content:not([inert]) .kind-allow > button').click();
    await p.waitForFunction(() => !document.querySelector('#bubble-card .card-content:not([inert]) .kind-allow'));
    assert.deepEqual((await st()).widgetBackground, ['radar']);
    console.log('PASS a widget newly asking to work in the background is allowed again first');

    // one bubble per widget: Weather has its bubble, so its tile is dim and does nothing;
    // its ⋯ still works, and Website, App and Make your own don't change
    await p.click('#menu-row .mb.add .mb-face');
    await p.waitForTimeout(300);
    const weather = p.getByRole('button', { name: /^Weather / });
    assert.equal(await weather.getAttribute('aria-disabled'), 'true');
    assert((await weather.innerText()).includes('Already on Luna'));
    assert(Number(await weather.evaluate((e) => getComputedStyle(e).opacity)) < 0.5);
    await weather.evaluate((e) => e.click()); // (a click that reaches it anyway does nothing)
    await p.waitForTimeout(250);
    assert.equal(await p.locator('#bubble-card .card-content:not([inert]) .card-form').count(), 0, 'no Add step for it');
    await p.getByRole('button', { name: 'Options for Weather' }).click();
    assert(await p.getByRole('menuitem', { name: /Delete/ }).isVisible());
    await p.keyboard.press('Escape');
    for (const other of [/^Website /, /^App /, /^Notes /, /^Make your own /]) {
      assert.notEqual(await p.getByRole('button', { name: other }).getAttribute('aria-disabled'), 'true', String(other));
    }
    console.log('PASS a widget with its bubble already is dim in the gallery and can\'t be added again');

    // a download you don't want: its ⋯ moves it to the Recycle Bin
    if (!(await p.getByRole('button', { name: 'Options for Unwanted download' }).isVisible())) await p.click('#menu-row .mb.add .mb-face');
    await p.waitForTimeout(300);
    await p.getByRole('button', { name: 'Options for Unwanted download' }).click();
    await p.getByRole('menuitem', { name: 'Delete', exact: true }).click();
    await p.waitForFunction(() => window.__st.discarded);
    await p.getByRole('button', { name: /^Unwanted download / }).waitFor({ state: 'detached' });
    const discarded = (await st()).calls.at(-1);
    assert(discarded[0] === 'discard' && discarded[1].endsWith('future-sample.lunawidget') && discarded[2] === 'f1', JSON.stringify(discarded));
    console.log('PASS a download not added yet can be moved to the Recycle Bin from the gallery');
    assert.deepEqual(errors, []);
    console.log('ALL PASS');
  } finally {
    await b.close();
    fs.rmSync(page, { force: true });
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
