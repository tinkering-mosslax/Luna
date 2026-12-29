// New Widget → Widget Library: optional entries, lifecycle, and separate add pages.
const assert = require('node:assert/strict');
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const workspace = require('./fixtures/customize.cjs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__bb.html';
  const handle = `(c, a) => {
    const st = window.__st || (window.__st = { shortcuts: [{ name: 'YouTube Music', target: 'https://music.youtube.com/', kind: 'youtube-music' }], menuOrder: ['chat', 'https://music.youtube.com/', 'settings'], hiddenBubbles: ['chat', 'settings', 'orca'] });
    const draft = (${workspace.toString()})(c, a, st);
    if (draft !== undefined) return draft;
    window.__draftReply = (text) => {
      if (text.startsWith('Label open button ')) {
        const label = text.slice('Label open button '.length);
        return { lines: ['Open Button: ' + label], patch: { launchLabel: label, features: { openButtonLabel: label } } };
      }
      if (text === 'Hide search') return { lines: ['Search: Hidden'], patch: { features: { options: { search: false } } } };
      if (text === 'Hide turntable, search, track position and full page button') return { lines: ['Search: Hidden'], patch: { features: { options: { search: false, turntable: false, position: false }, hideOpen: true } } };
      if (text === 'Rename to My Music') return { lines: ['Name: My Music'], patch: { name: 'My Music' } };
    };
    if (c === 'get_snapshot') return { selection: { project: 'Home', worktree: 'Home', agent: 'pi', conversation: '' }, chat: 1, items: [] };
    if (c === 'select') return { selection: a.selection, chat: 1, items: [] };
    if (c === 'find_app') {
      if (a.input === 'Obsidian') return 'C:/Programs/Obsidian.lnk';
      throw new Error("I couldn't find that app.");
    }
    if (c === 'widget_info') {
      const sc = st.shortcuts[a.index];
      if (sc.kind === 'youtube-music') return { name: sc.name, target: sc.target, features: sc.features,
        label: 'music-mock', kindVersion: 1, site: { host: 'music.youtube.com', allowed: true },
        options: ['search','turntable','position'].map(id => ({ id, label: id, on: sc.features?.options?.[id] ?? true })),
        widget: { kind: 'kind', id: sc.kind, url: 'http://luna-kind.localhost/music-fixture/' } };
      return { name: sc.name, target: sc.target, features: sc.features, widget: { kind: 'launchCard', destination: sc.target, actionLabel: sc.launchLabel } };
    }
    if (c === 'get_settings') return { maxShortcuts: 6, customAgents: [], extraProjects: [], widgetWorkspaces: 'D:/Luna/workspaces', ...st };
    if (c === 'save_settings') { Object.assign(st, a.settings); return null; }
    if (c === 'bubble_looks') return { yours: st.shortcuts.map((s) => ({ icon: s.target.startsWith('http') ? 'globe' : s.kind ? 'open' : s.target.includes('\\\\') ? 'folder' : 'open', glyph: null })) };
    if (c === 'list_kinds') return { kinds: [
      ...(!st.widgetDeleted ? [{ id: 'todo', name: 'To-do list', about: 'Keep tasks, with tabs and reminders', ext: '.md', glyph: null }] : []),
      ...(!st.musicDeleted ? [{ id: 'youtube-music', name: 'YouTube Music', caps: { site: 'music.youtube.com' } }] : []),
    ], keepIn: 'C:\\\\Users\\\\me\\\\Documents\\\\Luna', folder: 'C:\\\\Users\\\\me\\\\AppData\\\\Roaming\\\\luna\\\\kinds' };
    if (c === 'list_downloads') return st.discovered ? [{ id: 'weather', name: 'Weather Download', version: 1, file: 'D:/Downloads/weather.lunawidget', fingerprint: 'weather@1' }] : [];
    if (c === 'pick_widget_download') return { id: 'todo', name: 'To-do list', ext: '.md', file: 'D:/Downloads/todo.lunawidget', fingerprint: 'todo@1' };
    if (c === 'install_download') return 'todo';
    if (c === 'delete_kind') {
      if (st.failDelete) throw new Error('The widget folder is busy.');
      if (a.id === 'todo') st.widgetDeleted = true;
      if (a.id === 'youtube-music') st.musicDeleted = true;
      const all = [...st.shortcuts, ...st.archivedShortcuts];
      const targets = all.filter((s) => s.kind === a.id).map((s) => s.target);
      st.shortcuts = st.shortcuts.filter((s) => s.kind !== a.id);
      st.archivedShortcuts = st.archivedShortcuts.filter((s) => s.kind !== a.id);
      st.menuOrder = st.menuOrder.filter((key) => !targets.includes(key));
      if (st.holdDelete === a.id) {
        return new Promise(resolve => { window.__releaseDelete = () => {
          delete st.holdDelete;
          delete window.__releaseDelete;
          resolve({ ...st });
        }; });
      }
      return { ...st };
    }
    if (c === 'pick_folder') return a.title === 'A folder for her bubble' ? 'D:\\\\Photos\\\\Trips' : 'D:\\\\Notes';
  }`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));

  try {
  for (const scheme of ['dark', 'light']) {
    const ctx = await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: scheme, reducedMotion: scheme === 'dark' ? 'no-preference' : 'reduce' });
    const p = await ctx.newPage();
    const errors = [];
    p.on('pageerror', e => errors.push(e.message));
    await p.route('http://luna-kind.localhost/music-fixture/', r => r.fulfill({ contentType: 'text/html', body:
      '<p id="fixture-options"></p><script>addEventListener("message", e => { if (e.data.options) document.querySelector("p").textContent = JSON.stringify(e.data.options); }); parent.postMessage({luna:1,op:"hello"}, "*");</script>' }));
    const optionText = p.frameLocator('.kind-frame').locator('#fixture-options');
    await p.goto('file://' + page);
    await p.locator('#input').waitFor();
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    const library = () => p.getByRole('button', { name: /^Widget Library/ }).click();
    const back = () => p.locator('#draft-back').click();
    const request = p.locator('#input');
    const send = async (text) => {
      await request.fill(text);
      await p.getByRole('button', { name: 'Send', exact: true }).click();
    };
    const keep = () => p.getByRole('button', { name: 'Keep Changes', exact: true }).click();
    const card = p.locator('#bubble-card');
    const row = p.locator('#menu-row');
    assert(await row.isHidden());
    await p.getByRole('button', { name: 'Add App…', exact: true }).click();
    assert(await p.getByRole('heading', { name: 'Add App', exact: true }).isVisible());
    assert.equal(await p.locator('#widget-draft').getByRole('button', { name: 'Back', exact: true }).count(), 1);
    assert.equal(await card.evaluate(e => getComputedStyle(e).backgroundColor), 'rgba(0, 0, 0, 0)');
    const app = p.getByRole('textbox', { name: 'App name or path' });
    await app.fill('Obsidan');
    await app.press('Enter');
    await p.getByRole('alert').filter({ hasText: "couldn't find that app" }).waitFor();
    assert.equal(await app.inputValue(), 'Obsidan');
    await app.fill('Obsidian');
    await p.getByRole('textbox', { name: 'Shortcut display name' }).fill('My Notes');
    await p.getByRole('button', { name: 'Customize', exact: true }).click();
    await p.getByRole('button', { name: 'Add Widget', exact: true }).waitFor();
    assert.equal(await request.inputValue(), '');
    assert.deepEqual(await p.locator('#widget-review.simple-add button').allTextContents(), ['Reset Draft', 'Add Widget']);
    assert(!(await p.evaluate(() => window.__st.shortcuts.some(s => s.name === 'My Notes'))));
    await send('Label open button Open Notes');
    await p.getByText('Open Button: Open Notes', { exact: true }).waitFor();
    await p.locator('#btn-back').click();
    await p.locator('#draft-title', { hasText: /^New Widget$/ }).waitFor();
    await p.locator('#open-draft-chats').click();
    await p.locator('#draft-chat-list').getByRole('button', { name: /Draft: My Notes/ }).click();
    await p.getByText('Label open button Open Notes', { exact: true }).waitFor();
    await p.getByRole('button', { name: 'Add to Luna', exact: true }).click();
    await p.waitForFunction(() => window.__st.shortcuts.some(s => s.name === 'My Notes' && s.target === 'C:/Programs/Obsidian.lnk' && s.launchLabel === 'Open Notes'));
    await p.waitForFunction(() => window.__calls.some(([cmd]) => cmd === 'back_to_menu'));
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    await library();
    await p.getByRole('button', { name: 'Install Widget File…' }).click();
    await p.getByRole('textbox', { name: 'Bubble name' }).fill('Groceries');
    await card.getByRole('button', { name: 'Add', exact: true }).click();
    await p.waitForFunction(() => window.__st.shortcuts.some(s => s.name === 'Groceries' && s.kind === 'todo'));
    await p.getByRole('button', { name: /^New Widget/ }).waitFor();
    await library();
    assert.deepEqual(await row.locator('strong').allTextContents(), ['YouTube Music', 'My Notes', 'Groceries']);
    const trigger = row.getByRole('button', { name: 'Actions for Groceries' });
    const action = () => trigger.click();
    const musicActions = row.getByRole('button', { name: 'Actions for YouTube Music' });
    const notesActions = row.getByRole('button', { name: 'Actions for My Notes' });
    await musicActions.click();
    await p.waitForTimeout(220);
    // A real press and release across the old collapse duration: the next row must not move
    // out from under the pointer between pointerdown and click.
    await notesActions.scrollIntoViewIfNeeded();
    const box = await notesActions.boundingBox();
    await p.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await p.mouse.down();
    await p.waitForTimeout(180);
    await p.mouse.up();
    assert.equal(await notesActions.getAttribute('aria-expanded'), 'true');
    assert.equal(await musicActions.getAttribute('aria-expanded'), 'false');
    await p.keyboard.press('Escape');
    const opened = await trigger.evaluate(button => {
      button.click();
      const menu = button.parentElement.querySelector('.library-actions');
      const motion = menu.getAnimations().find(a => a.effect.getKeyframes().some(k => 'height' in k));
      if (!motion) return { animated: false, heights: [menu.getBoundingClientRect().height] };
      // Seek the actual animation: a busy renderer can skip every useful intermediate frame.
      motion.pause();
      const { duration } = motion.effect.getTiming();
      const heights = [0, 0.35, 1].map(progress => {
        motion.currentTime = duration * progress;
        return menu.getBoundingClientRect().height;
      });
      motion.finish();
      return { animated: true, heights };
    });
    if (scheme === 'dark') {
      const [start, middle, end] = opened.heights;
      assert(opened.animated && middle > start + 1 && middle < end - 1, JSON.stringify(opened));
    } else assert(!opened.animated && opened.heights[0] > 1, JSON.stringify(opened));
    await p.getByRole('menuitem', { name: 'Archive', exact: true }).click();
    const restore = row.getByRole('button', { name: 'Restore Groceries' });
    await restore.waitFor();
    await p.waitForFunction(() => window.__st.archivedShortcuts.some(s => s.name === 'Groceries'));
    assert.equal(await row.getByRole('button', { name: /Starting Point/ }).count(), 0);
    await p.evaluate(() => { window.__st.discovered = true; });
    await p.locator('#library-downloads').getByText('Weather Download', { exact: true }).waitFor();
    assert(await p.locator('#library-downloads').getByRole('button', { name: 'Install…', exact: true }).isVisible());
    assert(!await p.evaluate(() => window.__st.shortcuts.some(s => s.kind === 'weather')));
    await restore.click();
    await restore.waitFor({ state: 'hidden' });
    await p.waitForFunction(() => window.__st.shortcuts.some(s => s.name === 'Groceries'));
    await action();
    await p.getByRole('menuitem', { name: 'Delete…', exact: true }).click();
    await p.getByRole('menuitem', { name: 'Cancel', exact: true }).click();
    assert(!(await p.evaluate(() => window.__st.widgetDeleted)));
    await p.keyboard.press('Escape');
    await action();
    await p.getByRole('menuitem', { name: 'Delete…', exact: true }).click();
    const deleted = await p.getByRole('menuitem', { name: 'Delete Widget', exact: true }).evaluate(async button => {
      const row = button.closest('.library-entry');
      // Deletion awaits the host response before starting the row animation. Capture
      // it at creation so a slow frame cannot miss it before we sample the fold.
      let motion;
      const animate = row.animate;
      row.animate = function (...args) {
        motion = animate.apply(this, args);
        motion.pause();
        return motion;
      };
      try {
        button.click();
        const deadline = performance.now() + 3000;
        while (!motion && row.isConnected && performance.now() < deadline) {
          await new Promise(resolve => setTimeout(resolve, 20));
        }
        if (!motion) return { animated: false, removed: !row.isConnected };
        const { duration } = motion.effect.getTiming();
        const heights = [0, 0.6, 1].map(progress => {
          motion.currentTime = duration * progress;
          return row.getBoundingClientRect().height;
        });
        return { animated: true, heights };
      } finally {
        delete row.animate;
        motion?.finish();
      }
    });
    if (scheme === 'dark') {
      const [start, middle, end] = deleted.heights || [];
      assert(deleted.animated && middle > 1 && middle < start - 1 && end < 1, JSON.stringify(deleted));
    } else assert(!deleted.animated && deleted.removed, JSON.stringify(deleted));
    await p.waitForFunction(() => window.__st.widgetDeleted);
    await row.getByRole('button', { name: 'Actions for Groceries' }).waitFor({ state: 'hidden' });
    assert.deepEqual(await row.locator('strong').allTextContents(), ['YouTube Music', 'My Notes']);
    await back();
    // (pages change on the next frame, as one crossfade)
    await p.getByRole('button', { name: /^New Widget/ }).waitFor();
    await p.getByRole('button', { name: 'Add Website…', exact: true }).click();
    await p.getByRole('textbox', { name: 'Website address' }).fill('example.org');
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    const siteAddress = p.getByRole('textbox', { name: 'Website address' });
    await siteAddress.waitFor();
    assert.equal(await siteAddress.inputValue(), 'example.org');
    await p.getByRole('button', { name: 'Customize', exact: true }).click();
    await p.getByRole('button', { name: 'Add Widget', exact: true }).waitFor();
    assert.equal(await request.inputValue(), '');
    assert.deepEqual(await p.locator('#widget-review.simple-add button').allTextContents(), ['Reset Draft', 'Add Widget']);
    await send('Label open button Open Reference');
    await p.getByText('Open Button: Open Reference', { exact: true }).waitFor();
    await p.getByRole('button', { name: 'Add to Luna', exact: true }).click();
    await p.waitForFunction(() => window.__st.shortcuts.some(s => s.target === 'https://example.org' && s.launchLabel === 'Open Reference'));
    await p.waitForFunction(() => window.__calls.filter(([cmd]) => cmd === 'back_to_menu').length === 2);
    assert(await p.evaluate(() => window.__st.menuOrder.includes('https://example.org')));
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    await p.getByRole('button', { name: /^New Widget/ }).waitFor();
    assert(await p.getByRole('textbox', { name: 'Website address' }).isHidden());
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:1' }));
    await p.locator('#w-open').getByText('Open Notes', { exact: true }).waitFor();
    await p.locator('#btn-widget-settings').click();
    const destination = p.getByRole('checkbox', { name: 'Show Address' });
    await destination.uncheck();
    await p.waitForFunction(() => window.__st.shortcuts[1].features.hideDestination);
    await p.getByRole('button', { name: 'New Chat', exact: true }).click();
    await send('Label open button Read Notes');
    await keep();
    await p.waitForFunction(() => window.__st.shortcuts[1].launchLabel === 'Read Notes');
    await p.locator('#btn-back').click();
    await p.getByRole('button', { name: 'New Chat', exact: true }).waitFor();
    await p.locator('#btn-widget-back').click();
    await p.locator('#w-open').getByText('Read Notes', { exact: true }).waitFor();
    assert.equal(await p.evaluate(() => window.__st.shortcuts[1].launchLabel), 'Read Notes');
    assert(await p.locator('#widget-body .widget-path').isHidden());
    assert(!await p.evaluate(() => window.__calls.some(([command]) => command === 'widget_launch')));
    await p.locator('#w-open').click();
    await p.waitForFunction(() => window.__calls.some(([command, args]) => command === 'widget_launch' && args.index === 1));
    const dimensions = () => p.locator('#glass').evaluate(e => [e.offsetWidth, e.offsetHeight]);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
    await optionText.getByText(/"search":true/).waitFor();
    await p.waitForTimeout(300);
    const size = await dimensions();
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0:settings' }));
    const music = p.locator('#widget-prefs');
    const customize = music.getByRole('button', { name: 'New Chat', exact: true });
    await customize.waitFor();
    assert(await p.locator('#btn-widget-settings').isHidden());
    await p.waitForTimeout(300);
    assert.deepEqual(await dimensions(), size);
    await p.locator('#glass').screenshot({ path: path.join(OUT, `music-settings-${scheme}.png`) });
    // grab the grip where it ends up, not where the entrance has it on a busy machine
    await p.waitForFunction(() => !document.querySelector('#bubble').classList.contains('pop'));
    const grip = p.locator('.grip[data-edge="ne"]');
    const edge = await grip.boundingBox();
    const x = edge.x + edge.width / 2, y = edge.y + edge.height / 2;
    await p.mouse.move(x, y);
    await p.mouse.down();
    await p.mouse.move(x + 27, y - 48, { steps: 8 });
    await p.mouse.up();
    const bigger = await p.waitForFunction(() => {
      const saved = Object.entries(window.__st.pageSizes || {}).find(([k]) => JSON.parse(k)[0] === 'widget')?.[1];
      if (!saved) return false;
      const glass = document.querySelector('#glass');
      return glass.offsetWidth === saved[0] && glass.offsetHeight === saved[1] && saved;
    }).then(result => result.jsonValue());
    assert(bigger[0] > size[0] && bigger[1] > size[1]);
    await p.locator('#btn-widget-back').click();
    await optionText.getByText(/"search":true/).waitFor();
    await p.waitForFunction(([w, h]) => {
      const glass = document.querySelector('#glass');
      return glass.offsetWidth === w && glass.offsetHeight === h;
    }, bigger);
    await p.locator('#btn-widget-settings').click();
    await customize.waitFor();
    await grip.dblclick({ force: true });
    await p.waitForFunction(([w, h]) => {
      const glass = document.querySelector('#glass');
      return glass.offsetWidth === w && glass.offsetHeight === h;
    }, size);
    await customize.click();
    await request.waitFor();
    assert.deepEqual(await dimensions(), size, 'Music and Customize chat have identical dimensions');
    await send('Hide search');
    await p.getByRole('button', { name: 'Keep Original', exact: true }).click();
    await p.getByRole('button', { name: 'Keep Original', exact: true }).click();
    await p.getByRole('button', { name: 'Keep Original', exact: true }).waitFor({ state: 'hidden' });
    assert(!(await p.evaluate(() => window.__st.shortcuts[0].features)));
    await send('Hide turntable, search, track position and full page button');
    await keep();
    await p.waitForFunction(() => window.__st.shortcuts[0].features?.options?.search === false);
    await send('Rename to My Music');
    await keep();
    await p.waitForFunction(() => window.__st.shortcuts[0].name === 'My Music');
    await p.locator('#btn-back').click();
    await music.getByText('My Music', { exact: true }).waitFor();
    assert(await p.evaluate(() => window.__st.shortcuts.some(s => s.name === 'My Music' && s.target === 'https://music.youtube.com/')));
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
    await optionText.getByText('{"search":false,"turntable":false,"position":false}', { exact: true }).waitFor();
    assert(await p.locator('#btn-widget-open').isHidden());
    await p.locator('#btn-widget-settings').click();
    await music.getByRole('button', { name: 'Archive', exact: true }).click();
    await p.waitForFunction(() => window.__st.archivedShortcuts.some(s => s.name === 'My Music'));
    await p.waitForFunction(() => window.__calls.filter(([cmd]) => cmd === 'back_to_menu').length >= 3);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
    await library();
    await row.getByRole('button', { name: 'Restore My Music', exact: true }).click();
    await p.waitForFunction(() => window.__st.shortcuts.some(s => s.name === 'My Music'));
    await row.getByRole('button', { name: 'Actions for My Music', exact: true }).click();
    await row.getByRole('menuitem', { name: 'Delete…', exact: true }).click();
    await row.getByRole('menuitem', { name: 'Cancel', exact: true }).click();
    assert(await p.evaluate(() => window.__st.shortcuts.some(s => s.name === 'My Music')));
    await p.keyboard.press('Escape');
    await row.getByRole('button', { name: 'Actions for My Music', exact: true }).click();
    await row.getByRole('menuitem', { name: 'Delete…', exact: true }).click();
    await p.evaluate(() => { window.__st.holdDelete = 'youtube-music'; });
    await row.getByRole('menuitem', { name: 'Delete Widget', exact: true }).click();
    await p.waitForFunction(() => typeof window.__releaseDelete === 'function'
      && !window.__st.shortcuts.some(s => s.name === 'My Music'));
    assert(await p.evaluate(() => window.__st.shortcuts.some(s => s.name === 'My Notes')));
    assert(!await p.evaluate(() => window.__calls.some(([cmd]) => cmd === 'widget_sign_out')));
    const webIndex = await p.evaluate(() => window.__st.shortcuts.findIndex(s => s.target === 'https://example.org'));
    await p.evaluate(index => window.__emit('bubble-show', { mode: `widget:${index}:settings` }), webIndex);
    await music.getByRole('button', { name: 'Delete…', exact: true }).click();
    await music.getByRole('button', { name: 'Delete Widget', exact: true }).click();
    assert(await p.evaluate(() => window.__st.shortcuts.some(s => s.target === 'https://example.org')),
      'the second confirmation waits for the outstanding package deletion');
    await p.evaluate(() => window.__releaseDelete());
    await p.waitForFunction(() => !window.__st.shortcuts.some(s => s.target === 'https://example.org'));
    assert(await p.evaluate(() => window.__st.shortcuts.some(s => s.name === 'My Notes')));
    assert.deepEqual(errors, []);
    await ctx.close();
    console.log('PASS', scheme, 'dedicated add pages, library, archive, restore, and explicit deletion');
  }
  console.log('ALL PASS');
  } finally {
    fs.unlinkSync(page);
    await b.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
