// Settings → Add a bubble with widget downloads (.lunawidget files in Downloads):
// a download shows marked New, the mark fades on hover and stays seen, one that lands
// while the gallery is open slides in without anything jumping, a newer one shows Update,
// and Add installs a download before adding its bubble.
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
      shortcuts: [], menuOrder: [], seenDownloads: [],
      kinds: [{ id: 'habits', name: 'Habits', about: 'Days in a row', ext: '.md', glyph: null, version: 1 }],
      downloads: [{ file: 'D:/Downloads/notes.lunawidget', id: 'notes', name: 'Notes', about: 'Quick notes', ext: '.md', version: 1, glyph: null }],
    });
    if (c === 'get_settings') return { maxShortcuts: 6, customAgents: [], extraProjects: [], ...st };
    if (c === 'save_settings') { Object.assign(st, a.settings); return null; }
    if (c === 'bubble_looks') return { yours: st.shortcuts.map(() => ({ icon: 'open', glyph: null })), removed: [] };
    if (c === 'list_kinds') return { kinds: st.kinds.map((k) => ({ ...k })), keepIn: 'C:/Users/me/Documents/Luna', folder: 'C:/kinds' };
    const fingerprint = (d) => d.fingerprint || d.id + '@' + d.version;
    if (c === 'list_downloads') return st.downloads.map((d) => ({ ...d, fingerprint: fingerprint(d) }));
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
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
    await p.waitForTimeout(700);
    const add = p.getByRole('button', { name: 'Add a bubble' });
    const tiles = () => p.$$eval('#bubble-card .card-content:not([inert]) .tiles .tile strong', (l) => l.map((e) => e.textContent));
    const tile = (name) => p.locator('#bubble-card .card-content:not([inert]) .tile').filter({ hasText: name });
    const saved = () => p.evaluate(() => window.__st);

    // a download is in the gallery from its first frame, by name, marked New
    await add.click();
    await p.waitForTimeout(350);
    check(`${scheme}: a download is listed by name among the widgets, marked New`,
      JSON.stringify(await tiles()) === JSON.stringify(['Website', 'App', 'Habits', 'NotesNew', 'Make your own']), await tiles());

    // hovering: the mark fades where it is (nothing moves) and stays seen
    const box = await tile('Notes').boundingBox();
    await tile('Notes').hover();
    await p.waitForTimeout(300);
    const badge = await tile('Notes').locator('.tile-badge').evaluate((e) => [e.classList.contains('gone'), +getComputedStyle(e).opacity]);
    const after = await tile('Notes').boundingBox();
    check(`${scheme}: hovering fades the New mark in place`, badge[0] && badge[1] === 0 && JSON.stringify(box) === JSON.stringify(after), [badge, box, after]);
    check(`${scheme}: and remembers it was seen`, JSON.stringify((await saved()).seenDownloads) === JSON.stringify(['notes@1']), (await saved()).seenDownloads);
    await add.click();
    await p.waitForTimeout(300);
    await add.click();
    await p.waitForTimeout(350);
    check(`${scheme}: a seen download isn't marked New again`, JSON.stringify(await tiles()) === JSON.stringify(['Website', 'App', 'Habits', 'Notes', 'Make your own']), await tiles());

    // one lands while the gallery is open: it slides in; the rest glide, the card eases
    await p.mouse.move(5, 5);
    await p.evaluate(() => {
      window.__frames = [];
      const tick = () => {
        const card = document.getElementById('bubble-card');
        const rows = [...card.querySelectorAll('.card-content:not([inert]) .tiles > *')].map((x) => [x.textContent.trim().slice(0, 8), x.getBoundingClientRect().top, +getComputedStyle(x).opacity]);
        window.__frames.push({ h: card.getBoundingClientRect().height, rows });
        if (window.__frames.length < 150) requestAnimationFrame(tick);
      };
      requestAnimationFrame(tick);
      window.__st.downloads.push({ file: 'D:/Downloads/alpha.lunawidget', id: 'alpha', name: 'Alpha', about: 'First by name', ext: '.md', version: 1, glyph: null });
    });
    await tile('Alpha').waitFor({ timeout: 4000 });
    await p.waitForTimeout(700);
    const frames = await p.evaluate(() => window.__frames);
    let rowStep = 0, heightStep = 0, entered = false;
    for (let i = 1; i < frames.length; i++) {
      heightStep = Math.max(heightStep, Math.abs(frames[i].h - frames[i - 1].h));
      for (const [name, top, opacity] of frames[i].rows) {
        const was = frames[i - 1].rows.find((r) => r[0] === name);
        if (was && opacity > 0.05 && was[2] > 0.05) rowStep = Math.max(rowStep, Math.abs(top - was[1]));
        if (name.startsWith('Alpha') && opacity < 0.9) entered = true;
      }
    }
    check(`${scheme}: a download arriving slides in, nothing jumps`, entered && rowStep <= 12 && heightStep <= 12, { entered, rowStep, heightStep });
    check(`${scheme}: it's marked New, in its place by name`, JSON.stringify(await tiles()) === JSON.stringify(['Website', 'App', 'AlphaNew', 'Habits', 'Notes', 'Make your own']), await tiles());

    // gone from Downloads while open: it fades out where it was
    await p.evaluate(() => { window.__st.downloads = window.__st.downloads.filter((d) => d.id !== 'alpha'); });
    await tile('Alpha').filter({ has: p.locator(':not([inert])') }).waitFor({ state: 'detached', timeout: 4000 }).catch(() => {});
    await p.waitForTimeout(500);
    check(`${scheme}: a download that's gone leaves the gallery`, JSON.stringify(await tiles()) === JSON.stringify(['Website', 'App', 'Habits', 'Notes', 'Make your own']), await tiles());

    // a newer copy of an installed widget: Update, from its ⋯ menu
    await p.evaluate(() => window.__st.downloads.push({ file: 'D:/Downloads/habits.lunawidget', id: 'habits', name: 'Habits', about: 'Days in a row', ext: '.md', version: 2, glyph: null }));
    await tile('Habits').locator('.tile-badge').filter({ hasText: 'Update' }).waitFor({ timeout: 4000 });
    await p.getByRole('button', { name: 'Options for Habits' }).click();
    await p.getByRole('menuitem', { name: 'Update', exact: true }).click();
    await p.waitForFunction(() => window.__st.kinds.find((k) => k.id === 'habits').version === 2);
    await p.waitForTimeout(500);
    check(`${scheme}: Update installs the newer copy; its mark goes`,
      await tile('Habits').locator('.tile-badge').count() === 0 && !(await saved()).downloads.some((d) => d.id === 'habits'), await tiles());

    // Add on a download installs it first, then adds its bubble
    await tile('Notes').click();
    await p.getByRole('textbox', { name: 'Bubble name' }).waitFor();
    const addSelected = p.locator('#bubble-card').getByRole('button', { name: 'Add', exact: true });
    await p.evaluate(() => { window.__st.replaceOnInstall = 'notes'; });
    await addSelected.click();
    await tile('Notes').getByText('Revised download').waitFor();
    const changedNotice = p.getByText('The download changed. Choose it again.');
    await changedNotice.waitFor();
    const blocked = await saved();
    check(`${scheme}: a replaced download returns to the refreshed gallery without installing or adding a bubble`,
      !blocked.kinds.some((k) => k.id === 'notes') && !blocked.shortcuts.some((s) => s.kind === 'notes') &&
      blocked.downloads.some((d) => d.id === 'notes'), blocked);
    await tile('Notes').click();
    await addSelected.click();
    await p.waitForFunction(() => window.__st.shortcuts.some((s) => s.kind === 'notes'));
    const st = await saved();
    check(`${scheme}: Add installs a download, then adds its bubble`,
      st.kinds.some((k) => k.id === 'notes') && !st.downloads.some((d) => d.id === 'notes') &&
      st.shortcuts.some((s) => s.kind === 'notes' && s.target.endsWith('Notes.md')), st);
    await p.waitForTimeout(400);
    check(`${scheme}: the card crossfades to the new bubble`, (await p.locator('#bubble-card .card-content:not([inert]) .card-head strong').textContent()) === 'Notes', '');
    const details = p.locator('#bubble-card .card-content:not([inert])');
    const remove = details.getByRole('button', { name: 'Remove', exact: true });
    const update = details.getByRole('button', { name: 'Update', exact: true });
    await remove.focus();
    await p.evaluate(() => window.__st.downloads.push({
      file: 'D:/Downloads/notes-v2.lunawidget', id: 'notes', name: 'Notes', about: 'Quick notes', ext: '.md', version: 2, glyph: null,
      caps: { network: ['example.org'], background: true },
    }));
    await update.waitFor({ timeout: 5000 });
    check(`${scheme}: update arrives above Remove without opening the gallery or stealing focus`,
      await remove.evaluate((e) => document.activeElement === e && e.previousElementSibling?.textContent === 'Update'), '');
    await p.evaluate(() => { window.__st.replaceOnInstall = 'notes'; });
    await update.click();
    const notice = p.getByText('The download changed. Choose it again.');
    await notice.waitFor();
    check(`${scheme}: a replaced update leaves the installed version and Update action intact`,
      (await saved()).kinds.find((k) => k.id === 'notes').version === 1 && await update.isVisible(), await saved());
    await update.click();
    await update.waitFor({ state: 'detached' });
    const updated = await saved();
    check(`${scheme}: card Update preserves the shortcut, keeps the card open and returns focus to Remove`,
      updated.kinds.find((k) => k.id === 'notes').version === 2 &&
      updated.shortcuts.find((s) => s.kind === 'notes').target === st.shortcuts.find((s) => s.kind === 'notes').target &&
      await remove.evaluate((e) => document.activeElement === e), updated);
    check(`${scheme}: the open card asks for new site and background permissions after Update`,
      await details.getByText('Wants to contact example.org and keep working while Luna runs').isVisible() &&
      await details.getByRole('button', { name: 'Allow', exact: true }).isVisible(), await details.innerText());
    // Reopening Settings loads fresh shortcut objects while the existing card stays selected.
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
    await p.waitForFunction(() => document.getElementById('settings').hidden);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
    await p.waitForFunction(() => !document.getElementById('settings').hidden);

    await remove.click();
    await p.waitForFunction(() => window.__st.archivedShortcuts?.some((s) => s.kind === 'notes'));
    const removed = await saved();
    check(`${scheme}: Remove after Settings refresh leaves only one archived copy and no active bubble`,
      !removed.shortcuts.some((s) => s.kind === 'notes') &&
      removed.archivedShortcuts.filter((s) => s.kind === 'notes').length === 1, removed);
    check(`${scheme}: no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
