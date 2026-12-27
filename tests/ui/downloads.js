// Pick an individual .lunawidget; inspect, install, update, and archive without a gallery.
const path = require('path');
const fs = require('fs');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__dl.html';
  const handle = `(c, a) => {
    const st = window.__st || (window.__st = {
      shortcuts: [], menuOrder: [],
      kinds: [{ id: 'habits', name: 'Habits', about: 'Days in a row', ext: '.md', glyph: null, version: 1 }],
      downloads: [{ file: 'D:/Downloads/notes.lunawidget', id: 'notes', name: 'Notes', about: 'Quick notes', ext: '.md', version: 1, glyph: null }],
    });
    if (c === 'get_settings') return { maxShortcuts: 6, customAgents: [], extraProjects: [], ...st };
    if (c === 'save_settings') { Object.assign(st, a.settings); return null; }
    if (c === 'bubble_looks') return { yours: st.shortcuts.map(() => ({ icon: 'open', glyph: null })), removed: [] };
    if (c === 'list_kinds') return { kinds: st.kinds.map((k) => ({ ...k })), keepIn: 'C:/Users/me/Documents/Luna', folder: 'C:/kinds' };
    const fingerprint = (d) => d.fingerprint || d.id + '@' + d.version;
    if (c === 'pick_widget_download') {
      const picked = st.downloads.find((d) => d.id === (st.pickId || 'notes'));
      return picked && !st.cancelPick ? { ...picked, fingerprint: fingerprint(picked) } : null;
    }
    if (c === 'list_downloads') return st.slowDownloads ? new Promise((done) => setTimeout(() => done(st.downloads.map((d) => ({ ...d, fingerprint: fingerprint(d) }))), st.slowDownloads)) : st.downloads.map((d) => ({ ...d, fingerprint: fingerprint(d) }));
    if (c === 'grant_widget') {
      st.widgetGrants = { ...st.widgetGrants, [a.id]: a.sites };
      st.widgetBackground = a.background ? [a.id] : [];
      return { maxShortcuts: 6, customAgents: [], extraProjects: [], ...st };
    }
    if (c === 'install_download') {
      const d = st.downloads.find((x) => x.file === a.file);
      if (d && st.replaceOnInstall === d.id) {
        st.replaceOnInstall = null;
        d.fingerprint = fingerprint(d) + ':replaced';
        d.about = 'Revised download';
      }
      if (!d || a.fingerprint !== fingerprint(d)) throw 'download-changed';
      st.kinds = st.kinds.filter((k) => k.id !== d.id).concat({ id: d.id, name: d.name, about: d.about, ext: d.ext, glyph: null, version: d.version, caps: d.caps });
      st.downloads = st.downloads.filter((x) => x.id !== d.id);
      return d.id;
    }
  }`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: scheme })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(600);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    const pick = p.getByRole('button', { name: 'Install Widget File…' });
    const library = p.getByRole('button', { name: /^Widget Library/ });
    await library.waitFor();
    check(`${scheme}: import isn't in the + menu`, !await pick.isVisible(), '');
    await library.click();
    const saved = () => p.evaluate(() => window.__st);
    const addSelected = p.locator('#bubble-card').getByRole('button', { name: 'Add', exact: true });
    await p.evaluate(() => { window.__st.cancelPick = true; });
    await pick.click();
    check(`${scheme}: cancelling file selection doesn't open the card or install anything`,
      await p.locator('#bubble-card').isHidden() && !(await saved()).shortcuts.length, await saved());
    await p.evaluate(() => { window.__st.cancelPick = false; });
    await pick.click();
    await p.getByRole('textbox', { name: 'Bubble name' }).waitFor();
    check(`${scheme}: confirmation names the selected file without adding it`,
      await p.getByRole('textbox', { name: 'Bubble name' }).inputValue() === 'Notes' && !(await saved()).shortcuts.length, await saved());
    await p.evaluate(() => { window.__st.replaceOnInstall = 'notes'; });
    await addSelected.click();
    await p.getByText('The download changed. Choose it again.').waitFor();
    const blocked = await saved();
    check(`${scheme}: a changed file is neither installed nor added`,
      !blocked.kinds.some((k) => k.id === 'notes') && !blocked.shortcuts.length, blocked);
    await pick.click();
    await addSelected.click();
    await p.waitForFunction(() => window.__st.shortcuts.some((s) => s.kind === 'notes'));
    const st = await saved();
    check(`${scheme}: Add installs a download, then adds its bubble`,
      st.kinds.some((k) => k.id === 'notes') && !st.downloads.some((d) => d.id === 'notes') &&
      st.shortcuts.some((s) => s.kind === 'notes' && s.target.endsWith('Notes.md')), st);
    await library.waitFor();
    check(`${scheme}: a successful installation returns to the original choices`, await library.isVisible(), '');
    await library.click();
    await p.getByRole('button', { name: 'Actions for Notes', exact: true }).click();
    await p.getByRole('menuitem', { name: 'Details', exact: true }).click();
    const details = p.locator('#bubble-card .card-content:not([inert])');
    const archive = details.getByRole('button', { name: 'Archive', exact: true });
    const update = details.getByRole('button', { name: 'Allow and update', exact: true });
    await archive.focus();
    await p.evaluate(() => window.__st.downloads.push({
      file: 'D:/Downloads/notes-v2.lunawidget', id: 'notes', name: 'Notes', about: 'Quick notes', ext: '.md', version: 2, glyph: null,
      caps: { network: ['example.org'], background: true },
    }));
    await update.waitFor({ timeout: 5000 });
    check(`${scheme}: update arrives above Archive without opening the gallery or stealing focus`,
      await archive.evaluate((e) => document.activeElement === e && e.previousElementSibling?.textContent === 'Allow and update'), '');
    const said = await details.getByText('New in this update: Contacts example.org · Keeps working while Luna runs').isVisible();
    await p.evaluate(() => { window.__st.replaceOnInstall = 'notes'; });
    await update.click();
    const notice = p.getByText('The download changed. Choose it again.');
    await notice.waitFor();
    check(`${scheme}: a replaced update leaves the installed version and Update action intact`,
      (await saved()).kinds.find((k) => k.id === 'notes').version === 1 && await update.isVisible(), await saved());
    await update.click();
    await update.waitFor({ state: 'detached' });
    const updated = await saved();
    check(`${scheme}: card Update preserves the shortcut, keeps the card open and returns focus to Archive`,
      updated.kinds.find((k) => k.id === 'notes').version === 2 &&
      updated.shortcuts.find((s) => s.kind === 'notes').target === st.shortcuts.find((s) => s.kind === 'notes').target &&
      await archive.evaluate((e) => document.activeElement === e), updated);
    check(`${scheme}: the button's one press also allowed exactly what the card said was new`,
      said && await p.evaluate(() => JSON.stringify(window.__st.widgetGrants?.notes) === '["example.org"]' && window.__st.widgetBackground?.includes('notes')) &&
      !await details.getByRole('button', { name: 'Allow', exact: true }).count(), await details.innerText());
    // Access turned off stays off through an update, which then asks for nothing.
    await details.getByRole('button', { name: 'Revoke internet access', exact: true }).click();
    await p.evaluate(() => window.__st.downloads.push({
      file: 'D:/Downloads/notes-v3.lunawidget', id: 'notes', name: 'Notes', about: 'Quick notes', ext: '.md', version: 3, glyph: null,
      caps: { network: ['example.org', 'new.example.org'], background: true },
    }));
    const plain = details.getByRole('button', { name: 'Update', exact: true });
    await plain.click({ timeout: 6000 });
    await plain.waitFor({ state: 'detached' });
    check(`${scheme}: an update never turns back on what you revoked`,
      await p.evaluate(() => !window.__st.widgetGrants?.notes?.length) &&
      await details.getByRole('button', { name: 'Allow', exact: true }).isVisible(), await saved());
    // Reopening Settings loads fresh shortcut objects while the existing card stays selected.
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
    await p.waitForFunction(() => document.getElementById('settings').hidden);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    await details.getByRole('button', { name: 'Archive', exact: true }).waitFor();
    check(`${scheme}: the unfinished Library details page resumes after closing`, await details.isVisible(), '');
    await p.locator('#draft-back').click();
    const entry = p.locator('#menu-row .library-entry').filter({ hasText: updated.shortcuts.find(s => s.kind === 'notes').name });
    await entry.getByRole('button', { name: /^Actions for/ }).click();
    await entry.getByRole('menuitem', { name: 'Archive', exact: true }).click();
    await p.waitForFunction(() => window.__st.archivedShortcuts?.some((s) => s.kind === 'notes'));
    const removed = await saved();
    check(`${scheme}: Archive after Settings refresh leaves only one archived copy and no active bubble`,
      !removed.shortcuts.some((s) => s.kind === 'notes') &&
      removed.archivedShortcuts.filter((s) => s.kind === 'notes').length === 1, removed);
    check(`${scheme}: no errors`, !errs.length, errs);
  }
  // Read when Luna's menu comes out: the update is there on the Library's first frame, however
  // slow the reading is.
  {
    const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, reducedMotion: 'reduce' })).newPage();
    await p.goto('file://' + page);
    await p.waitForTimeout(600);
    await p.evaluate(() => window.__emit('bubble-close', {}));
    await p.waitForFunction(() => window.__calls.some(([c]) => c === 'tuck_away'));
    const instant = await p.evaluate(async () => {
      const k = { id: 'todo', name: 'To-do list', about: '', ext: '.md', glyph: null }, st = window.__st;
      Object.assign(st, { kinds: [{ ...k, version: 15, caps: { network: [] } }], shortcuts: [{ name: 'To-Do Lists', target: 'C:/Docs/To-do.md', kind: 'todo' }], slowDownloads: 600,
        downloads: [{ ...k, file: 'D:/Download/todo.lunawidget', version: 16, caps: { network: [], background: true } }] });
      window.__emit('settings-changed', { maxShortcuts: 6, customAgents: [], extraProjects: [], ...st });
      window.__emit('library-preload');
      await new Promise((r) => setTimeout(r, 900));
      st.slowDownloads = 60000; // nothing read from here on can help
      window.__emit('bubble-show', { mode: 'widget-draft', showing: 5 });
      while (!document.querySelector('#bubble.live #widget-library')?.getClientRects().length) await new Promise(requestAnimationFrame);
      document.getElementById('widget-library').click();
      await new Promise(requestAnimationFrame);
      return document.querySelector('#library-updates:not([hidden]) button')?.textContent;
    });
    check("an update read ahead shows on the Library's first frame", instant === 'Allow and update', instant);
  }
  // A download that was there before + opened: read on the way in, so it must be drawn as the
  // Library opens (nothing about it changes afterwards), and again each time it's reopened.
  {
    const p = await (await b.newContext({ viewport: { width: 680, height: 900 } })).newPage();
    await p.goto('file://' + page);
    await p.waitForTimeout(600);
    await p.evaluate(() => {
      const k = { id: 'todo', name: 'To-do list', about: '', ext: '.md', glyph: null };
      const st = window.__st;
      st.kinds = [{ ...k, version: 15, caps: { network: [] } }];
      st.shortcuts = [{ name: 'To-Do Lists', target: 'C:/Docs/To-do.md', kind: 'todo' }];
      st.downloads = [{ ...k, file: 'D:/Download/todo.lunawidget', fingerprint: 'todo@16', version: 16, caps: { network: [], background: true, bubble: true } }];
      // (reading the files takes longer than everything else the screen waits for)
      st.slowDownloads = 600;
      window.__emit('settings-changed', { maxShortcuts: 6, customAgents: [], extraProjects: [], ...st });
      window.__emit('bubble-show', { mode: 'widget-draft' });
    });
    const library = p.getByRole('button', { name: /^Widget Library/ });
    const update = p.locator('#library-updates').getByRole('button', { name: 'Allow and update To-do list' });
    await library.waitFor();
    await p.waitForTimeout(1500); // Downloads has been read by now
    for (const time of ['first', 'second']) {
      await library.click();
      check(`an update already in Downloads shows in the Library (${time} time)`, await update.waitFor({ timeout: 3000 }).then(() => true, () => false), await p.locator('#widget-library-page').innerText());
      await p.locator('#draft-back').click();
      await library.waitFor();
    }
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
  if (results.some((r) => r.startsWith('FAIL'))) process.exitCode = 1;
})();
