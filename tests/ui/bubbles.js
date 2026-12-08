// Settings → Bubbles: her menu as it is (her order, her pictures, taken-out ones faded, +),
// tap one to see it, drag one to move it, + is a gallery, each kind asks just one thing
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__bb.html';
  const handle = `(c, a) => {
    const st = window.__st || (window.__st = { shortcuts: [{ name: 'YouTube Music', target: 'https://music.youtube.com/', kind: '' }], menuOrder: ['chat', 'https://music.youtube.com/', 'settings'], hiddenBubbles: ['chat', 'settings', 'orca'] });
    if (c === 'find_app') {
      if (a.input === 'Obsidian') return 'C:/Programs/Obsidian.lnk';
      throw new Error("I couldn't find that app.");
    }
    if (c === 'get_settings') return { maxShortcuts: 6, customAgents: [], extraProjects: [], ...st };
    if (c === 'save_settings') { Object.assign(st, a.settings); return null; }
    if (c === 'bubble_looks') return { yours: st.shortcuts.map((s) => ({ icon: s.target.startsWith('http') ? 'globe' : s.kind ? 'open' : s.target.includes('\\\\') ? 'folder' : 'open', glyph: null })) };
    if (c === 'list_kinds') return { kinds: st.widgetDeleted ? [] : [{ id: 'todo', name: 'To-do list', about: 'Keep tasks, with tabs and reminders', ext: '.md', glyph: null }], keepIn: 'C:\\\\Users\\\\me\\\\Documents\\\\Luna', folder: 'C:\\\\Users\\\\me\\\\AppData\\\\Roaming\\\\luna\\\\kinds' };
    if (c === 'delete_kind') {
      if (st.failDelete) throw new Error('The widget folder is busy.');
      st.widgetDeleted = true;
      const all = [...st.shortcuts, ...st.archivedShortcuts];
      const targets = all.filter((s) => s.kind === a.id).map((s) => s.target);
      st.shortcuts = st.shortcuts.filter((s) => s.kind !== a.id);
      st.archivedShortcuts = st.archivedShortcuts.filter((s) => s.kind !== a.id);
      st.menuOrder = st.menuOrder.filter((key) => !targets.includes(key));
      return { ...st, seenDownloads: [] };
    }
    if (c === 'pick_folder') return a.title === 'A folder for her bubble' ? 'D:\\\\Photos\\\\Trips' : 'D:\\\\Notes';
  }`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(800);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
    await p.waitForTimeout(800);
    const row = () => p.$$eval('#menu-row .mb:not(.removed)', (l) => l.map((e) => e.querySelector('.mb-name').textContent));
    // the card's live content (a switch briefly keeps the old content, fading, beside it)
    const card = () => p.$eval('#bubble-card', (e) => (e.hidden ? null : e.querySelector('.card-content:not([inert])')?.innerText.replace(/\s+/g, ' ').trim() ?? ''));
    const saved = () => p.evaluate(() => window.__st);
    await p.evaluate(() => document.querySelector('#menu-row').scrollIntoView({ block: 'center' }));
    check(`${scheme}: her menu as it is: her order, and + at the end`, JSON.stringify(await row()) === JSON.stringify(['Chat', 'YouTube Music', 'Settings', 'Add']), await row());
    check(`${scheme}: nothing else until you tap one`, (await card()) === null && (await p.$eval('#shortcut-cap', (e) => e.textContent)) === 'Drag one to move it. Tap one to see it.', await card());
    // tap one: what it is, and what can be done with it
    await p.click('#menu-row .mb:nth-child(2) .mb-face');
    await p.waitForTimeout(200);
    check(`${scheme}: tap one: what it is, and Remove`, (await card()) === 'YouTube Music Website · music.youtube.com Remove', await card());
    await p.click('#menu-row .mb:nth-child(1) .mb-face');
    await p.waitForTimeout(200);
    check(`${scheme}: Chat is permanent despite old hidden settings`, (await card()) === 'Chat Talk to your agents' && !(await p.$('#bubble-card .card-acts button')), await card());
    await p.click('#menu-row .mb:nth-child(3) .mb-face');
    await p.waitForTimeout(200);
    check(`${scheme}: Settings: always there`, (await card()) === 'Settings Always in her menu, so you can find your way back', await card());
    await p.click('#menu-row .mb:nth-child(3) .mb-face');
    await p.waitForTimeout(200);
    check(`${scheme}: tap it again: put away`, (await card()) === null, await card());
    // + : the gallery
    await p.click('#menu-row .mb.add .mb-face');
    await p.waitForTimeout(250);
    const add = p.getByRole('button', { name: 'Add a bubble' });
    await p.getByRole('button', { name: 'Close bubble details' }).click();
    check(`${scheme}: closing disables the card before collapsing`,
      await p.locator('#bubble-card').evaluate((e) => e.inert && !e.hidden), '');
    await p.locator('#bubble-card').waitFor({ state: 'hidden' });
    check(`${scheme}: Close leaves nothing selected and returns focus`,
      await p.locator('#bubble-card').isHidden() &&
      await p.locator('#menu-row [aria-pressed="true"]').count() === 0 &&
      await add.evaluate((e) => e === document.activeElement), '');
    await add.click();
    const tiles = await p.$$eval('#bubble-card .tile strong', (l) => l.map((e) => e.textContent));
    check(`${scheme}: + is a gallery of what a bubble can be`, JSON.stringify(tiles) === JSON.stringify(['Website', 'App', 'To-do list', 'Make your own']), tiles);
    const glyphs = await p.locator('#bubble-card .tile-face svg').evaluateAll((icons) => icons.map((icon) => icon.innerHTML));
    check(`${scheme}: local widgets have a fallback icon distinct from App`, glyphs[1] !== glyphs[2], glyphs);
    await p.screenshot({ path: OUT + `/bubbles-gallery-${scheme}.png` });
    // a website: its address, that's all
    await p.click('#bubble-card .tile:nth-child(1)');
    await p.waitForTimeout(200);
    check(`${scheme}: a website asks one thing: its address`, (await p.$$('#bubble-card input')).length === 1 && (await p.$eval('#bubble-card input', (e) => e.placeholder)) === 'example.com' && (await p.evaluate(() => document.activeElement.tagName)) === 'INPUT', '');
    await p.keyboard.type('github.com');
    await p.getByRole('button', { name: 'Create a custom website bubble…' }).click();
    check(`${scheme}: website customization opens the new-chat setup without adding a shortcut`,
      await p.getByRole('button', { name: 'Continue in new chat' }).isVisible() && !(await saved()).shortcuts.some((s) => s.target.includes('github.com')), '');
    await p.locator('#bubble-card').getByRole('button', { name: 'Back', exact: true }).click();
    await p.getByRole('textbox', { name: 'Website address' }).fill('github.com');
    await p.keyboard.press('Enter');
    await p.waitForTimeout(250);
    check(`${scheme}: added: in her row, and shown`, (await row()).includes('github.com') && (await card()) === 'github.com Website · github.com Remove', [await row(), await card()]);
    // right-click an active bubble: its own actions; Back returns to it
    const tileFace = (name) => p.locator('#menu-row .mb:not(.removed)').filter({ hasText: name }).locator('.mb-face');
    await tileFace('github.com').click({ button: 'right' });
    const activeMenu = p.getByRole('menu', { name: 'Bubble actions' });
    check(`${scheme}: right-clicking an active website offers Customize and Remove`,
      (await activeMenu.innerText()).trim().split(/\s*\n\s*/).join('|') === 'Customize website…|Remove', await activeMenu.innerText());
    await p.getByRole('menuitem', { name: 'Customize website…' }).click();
    await p.getByRole('button', { name: 'Continue in new chat' }).waitFor();
    await p.locator('#bubble-card').getByRole('button', { name: 'Back', exact: true }).click();
    check(`${scheme}: Back from customizing returns to that bubble`, (await card()) === 'github.com Website · github.com Remove', await card());
    await tileFace('Chat').click({ button: 'right' });
    check(`${scheme}: right-clicking Chat shows its card, with no actions`,
      (await card()) === 'Chat Talk to your agents' && await activeMenu.count() === 0, await card());
    // a to-do list: its name; kept quietly in Documents › Luna (or wherever you say)
    await p.click('#menu-row .mb.add .mb-face');
    await p.waitForTimeout(200);
    const todoTile = p.getByRole('button', { name: /^To-do list / });
    await todoTile.click({ button: 'right' });
    await p.getByRole('menuitem', { name: 'Edit widget', exact: true }).click();
    const projectPicker = p.getByRole('button', { name: 'Project', exact: true });
    await projectPicker.click();
    await p.getByRole('listbox').waitFor();
    check(`${scheme}: selected project menu omits the placeholder`,
      await p.getByRole('listbox').getByText('Choose a project', { exact: true }).count() === 0, '');
    await p.locator('#settings .sheet-body').evaluate((e) => e.scrollTop = e.scrollTop > 30 ? e.scrollTop - 25 : e.scrollTop + 25);
    await p.getByRole('listbox').waitFor({ state: 'hidden' });
    check(`${scheme}: scrolling Settings dismisses the project menu`, await projectPicker.getAttribute('aria-expanded') === 'false', '');
    check(`${scheme}: editing a gallery widget opens the shared chat setup`,
      await p.getByRole('button', { name: 'Continue in new chat' }).isVisible(), '');
    await p.locator('#bubble-card').getByRole('button', { name: 'Back', exact: true }).click();
    const trigger = p.getByRole('button', { name: 'Options for To-do list' });
    const tileBefore = await todoTile.elementHandle();
    await trigger.scrollIntoViewIfNeeded();
    await p.waitForTimeout(250);
    const layout = () => p.locator('#bubble-card').evaluate((e) => [e.offsetHeight, document.querySelector('#settings .sheet-body').scrollTop]);
    const before = await layout();
    await trigger.click();
    check(`${scheme}: overflow leaves the card, row and scroll position intact`,
      await tileBefore.evaluate((e) => e.isConnected) && JSON.stringify(before) === JSON.stringify(await layout()) &&
      await p.getByRole('menu', { name: 'Bubble actions' }).isVisible(), '');
    await p.keyboard.press('Escape');
    check(`${scheme}: Escape dismisses and returns focus`,
      await trigger.evaluate((e) => e === document.activeElement && e.getAttribute('aria-expanded') === 'false'), '');
    await trigger.click();
    await p.getByRole('menuitem', { name: 'Delete…', exact: true }).click();
    check(`${scheme}: first delete does not hide the widget`, await todoTile.isVisible() &&
      !(await saved()).widgetDeleted, '');
    await p.getByRole('menuitem', { name: 'Cancel', exact: true }).click();
    await p.getByRole('menuitem', { name: 'Delete…', exact: true }).click();
    await p.keyboard.press('Escape');
    await todoTile.click();
    await p.waitForTimeout(200);
    check(`${scheme}: a to-do list: just its name, and where it's kept`, (await p.$eval('#bubble-card input', (e) => e.value)) === 'To-do list' && (await p.$eval('#bubble-card .keep-line', (e) => e.textContent)) === 'Kept in Documents › Luna · Change', await card());
    await p.screenshot({ path: OUT + `/bubbles-todo-${scheme}.png` });
    await p.fill('#bubble-card input', 'Groceries');
    await p.click('#bubble-card .btn.primary');
    await p.waitForTimeout(250);
    const st = await saved();
    check(`${scheme}: its file named after it`, st.shortcuts.some((s) => s.kind === 'todo' && s.name === 'Groceries' && s.target === 'C:\\Users\\me\\Documents\\Luna\\Groceries.md') && (await card()) === 'Groceries To-do list · Luna › Groceries.md Remove', [st.shortcuts, await card()]);
    await tileFace('Groceries').click({ button: 'right' });
    check(`${scheme}: right-clicking an active widget offers Edit widget and Remove`,
      (await activeMenu.innerText()).trim().split(/\s*\n\s*/).join('|') === 'Edit widget|Remove', await activeMenu.innerText());
    await p.keyboard.press('Escape');
    // back from a step: the gallery again
    await p.click('#menu-row .mb.add .mb-face');
    await p.click('#bubble-card .tile:nth-child(2)');
    await p.waitForTimeout(150);
    await p.click('#bubble-card .back-link');
    await p.waitForTimeout(150);
    check(`${scheme}: back: the gallery again`, (await p.$$('#bubble-card .tile')).length === 4, '');
    await p.getByRole('button', { name: /^App / }).click();
    const appField = p.getByRole('textbox', { name: 'App name or path' });
    await appField.fill('Obsidan');
    await appField.press('Enter');
    await p.getByRole('alert').filter({ hasText: "couldn't find that app" }).waitFor();
    check(`${scheme}: typo is kept for correction and isn't saved`, await appField.inputValue() === 'Obsidan' &&
      !(await saved()).shortcuts.some((s) => s.target === 'Obsidan'), '');
    await appField.fill('Obsidian');
    await p.getByRole('button', { name: 'Create a custom app bubble…' }).click();
    check(`${scheme}: app customization shares the new-chat setup without adding a shortcut`,
      await p.getByRole('button', { name: 'Continue in new chat' }).isVisible() &&
      !(await saved()).shortcuts.some((s) => s.name === 'Obsidian'), '');
    await p.locator('#bubble-card').getByRole('button', { name: 'Back', exact: true }).click();
    check(`${scheme}: Back keeps the app name`, await appField.inputValue() === 'Obsidian', '');
    await appField.press('Enter');
    await p.waitForFunction(() => window.__st.shortcuts.some((s) => s.name === 'Obsidian' && s.target === 'C:/Programs/Obsidian.lnk'));
    check(`${scheme}: installed app saves its resolved shortcut`, (await row()).includes('Obsidian'), await row());
    await p.getByRole('button', { name: 'Remove', exact: true }).press('Enter');
    await p.waitForFunction(() => !window.__st.shortcuts.some((s) => s.name === 'Obsidian'));
    await p.waitForTimeout(400);
    // drag one to move it: the order is kept
    await p.waitForTimeout(600); // (the card's gentle scroll into view has settled)
    await p.evaluate(() => document.querySelector('#menu-row').scrollIntoView({ block: 'center' }));
    await p.waitForTimeout(100);
    const at = (n) => p.$eval(`#menu-row .mb:nth-child(${n}) .mb-face`, (e) => { const r = e.getBoundingClientRect(); return [r.left + r.width / 2, r.top + r.height / 2]; });
    const [x1, y1] = await at(1), [x3, y3] = await at(3);
    if (process.env.DBG) console.log('under', await p.evaluate(([x, y]) => { const e = document.elementFromPoint(x, y); return e && (e.className + '|' + (e.closest('.mb') || {}).dataset?.key); }, [x1, y1]), x1, y1);
    await p.mouse.move(x1, y1);
    await p.mouse.down();
    await p.mouse.move(x1 + 20, y1, { steps: 3 });
    await p.mouse.move(x3 + 12, y3, { steps: 8 });
    await p.waitForTimeout(100);
    if (process.env.DBG) console.log('mid-drag', JSON.stringify(await row()), [x1, y1, x3, y3], await p.evaluate(() => [...document.querySelectorAll('#menu-row .mb')].map((o) => [o.offsetLeft, o.offsetTop, o.className])), await p.evaluate(() => { const r = document.getElementById('menu-row'); return [r.offsetLeft, r.getBoundingClientRect().left]; }));
    await p.mouse.up();
    await p.waitForTimeout(300);
    check(`${scheme}: drag one to move it: her order is kept`, JSON.stringify((await saved()).menuOrder.slice(0, 3)) === JSON.stringify(['https://music.youtube.com/', 'settings', 'chat']) && JSON.stringify((await row()).slice(0, 3)) === JSON.stringify(['YouTube Music', 'Settings', 'Chat']), [(await saved()).menuOrder, await row()]);
    // full: no +, and it says so
    for (const t of ['a.com', 'b.com', 'c.com']) {
      if (!(await p.$('#bubble-card .tile'))) await p.click('#menu-row .mb.add .mb-face');
      await p.click('#bubble-card .tile:nth-child(1)');
      await p.keyboard.type(t);
      await p.keyboard.press('Enter');
      await p.waitForTimeout(150);
    }
    check(`${scheme}: six of yours: no +, and it says so`, !(await p.$('#menu-row .mb.add')) && (await p.$eval('#shortcut-cap', (e) => e.textContent)).startsWith("That's the most she can hold"), await row());
    await p.screenshot({ path: OUT + `/bubbles-full-${scheme}.png` });
    await p.locator('#menu-row .removed').getByRole('button', { name: 'Obsidian' }).click({ button: 'right' });
    check(`${scheme}: Restore is disabled with six active bubbles`, await p.getByRole('menuitem', { name: 'Restore' }).isDisabled(), '');
    for (const name of ['Groceries', 'YouTube Music', 'github.com', 'a.com', 'b.com', 'c.com']) {
      const bubble = p.getByRole('button', { name, exact: true });
      if (name === 'github.com') {
        // removing from the right-click menu does the same as the card's Remove
        await bubble.click({ button: 'right' });
        await p.getByRole('menuitem', { name: 'Remove', exact: true }).click();
      } else {
        if (await bubble.getAttribute('aria-pressed') !== 'true') await bubble.click();
        await p.locator('#bubble-card strong').filter({ hasText: name }).waitFor();
        await p.getByRole('button', { name: 'Remove', exact: true }).press('Enter');
      }
      await p.waitForFunction((name) => !window.__st.shortcuts.some((s) => s.name === name), name);
      if (name === 'Groceries') {
        const glide = await p.evaluate((name) => {
          const tile = [...document.querySelectorAll('#menu-row .mb')].find((x) => x.querySelector('.mb-name').textContent === name);
          return { puff: !!document.querySelector('.puff'), removed: tile?.classList.contains('removed'),
            moving: !!tile?.getAnimations().length };
        }, name);
        check(`${scheme}: Remove glides the same tile into the faded group, without dust`,
          !glide.puff && glide.removed && glide.moving, glide);
        await p.waitForTimeout(450); // let the glide settle
        const shade = () => p.evaluate((name) => getComputedStyle([...document.querySelectorAll('#menu-row .mb')]
          .find((x) => x.querySelector('.mb-name').textContent === name)).opacity, name);
        const focused = await shade();
        await p.evaluate(() => document.activeElement?.blur());
        check(`${scheme}: a faded tile keeps one shade whether focused or not`, focused === await shade(), [focused, await shade()]);
      }
      await p.waitForTimeout(400); // Wait for the settings row to refresh its icons after saving.
      check(`${scheme}: removing ${name} preserves Chat and Settings`,
        (await row()).includes('Chat') && (await row()).includes('Settings'), await row());
    }
    check(`${scheme}: after removing every widget, both built-ins remain`,
      JSON.stringify(await row()) === JSON.stringify(['Settings', 'Chat', 'Add']), await row());
    const removed = p.locator('#menu-row .mb.removed');
    check(`${scheme}: one grid shows active tiles and faded removed tiles`,
      await removed.count() === 7 && await p.locator('.menu-row').count() === 1 &&
      Number(await removed.first().evaluate((el) => getComputedStyle(el).opacity)) < 1, '');
    check(`${scheme}: removed shortcuts are kept`, (await saved()).archivedShortcuts.length === 7, await saved());
    await removed.getByRole('button', { name: 'Groceries', exact: true }).click();
    await p.getByRole('menuitem', { name: 'Restore', exact: true }).click();
    await p.waitForFunction(() => window.__st.shortcuts.some((s) => s.name === 'Groceries' && s.kind === 'todo'));
    await removed.getByRole('button', { name: 'Obsidian', exact: true }).click({ button: 'right' });
    const flyout = p.getByRole('menu', { name: 'Bubble actions' });
    await flyout.evaluate((e) => Promise.all(e.getAnimations().map((a) => a.finished)));
    const placement = () => flyout.evaluate((e) => {
      const box = e.getBoundingClientRect(), clip = e.parentElement.getBoundingClientRect();
      return { x: box.x, y: box.y, w: box.width, h: box.height,
        centerError: Math.abs((box.left + box.right - clip.left - clip.right) / 2) };
    });
    const beforeConfirm = await placement();
    const focusedItem = () => p.evaluate(() => document.activeElement?.textContent);
    const firstItem = await focusedItem();
    await p.keyboard.press('ArrowDown');
    const secondItem = await focusedItem();
    await p.keyboard.press('ArrowDown');
    check(`${scheme}: arrow keys move between menu actions and wrap`,
      firstItem === 'Restore' && secondItem === 'Delete shortcut…' && await focusedItem() === 'Restore',
      [firstItem, secondItem, await focusedItem()]);
    check(`${scheme}: removed menu shows only its two actions`,
      (await flyout.innerText()).trim().split(/\s*\n\s*/).join('|') === 'Restore|Delete shortcut…', await flyout.innerText());
    check(`${scheme}: active bubbles come first, then removed bubbles, then Add`,
      await p.locator('#menu-row').evaluate((row) => {
        const order = [...row.children].map((e) => e.classList.contains('add') ? 2 : e.classList.contains('removed') ? 1 : 0);
        return order.at(-1) === 2 && order.includes(1) && order.every((n, i) => !i || order[i - 1] <= n);
      }), '');
    await p.getByRole('menuitem', { name: 'Delete shortcut…', exact: true }).click();
    await p.getByRole('menuitem', { name: 'Delete shortcut', exact: true }).waitFor();
    check(`${scheme}: confirmation shows only Cancel and the final action`,
      (await flyout.innerText()).trim().split(/\s*\n\s*/).join('|') === 'Cancel|Delete shortcut', await flyout.innerText());
    const afterConfirm = await placement();
    check(`${scheme}: removed actions and confirmation share a centered, anchored surface`,
      beforeConfirm.centerError < 1 && afterConfirm.centerError < 1 && beforeConfirm.w === afterConfirm.w &&
      (Math.abs(beforeConfirm.y - afterConfirm.y) < 1 ||
       Math.abs(beforeConfirm.y + beforeConfirm.h - afterConfirm.y - afterConfirm.h) < 1),
      [beforeConfirm, afterConfirm]);
    await p.getByRole('menuitem', { name: 'Cancel', exact: true }).click();
    check(`${scheme}: cancelling delete keeps the shortcut`, await removed.getByRole('button', { name: 'Obsidian' }).count() === 1, '');
    await p.getByRole('menuitem', { name: 'Delete shortcut…', exact: true }).click();
    await p.getByRole('menuitem', { name: 'Delete shortcut', exact: true }).click();
    await p.waitForFunction(() => !window.__st.archivedShortcuts.some((s) => s.name === 'Obsidian'));
    const addBubble = p.getByRole('button', { name: 'Add a bubble' });
    if (!(await todoTile.isVisible())) await addBubble.click();
    await todoTile.scrollIntoViewIfNeeded();
    await todoTile.focus();
    await p.waitForTimeout(350); // Settle the card's scroll before opening a transient menu.
    await todoTile.press('Shift+F10');
    await p.getByRole('menuitem', { name: 'Delete…', exact: true }).click();
    check(`${scheme}: deleting a widget says its saved settings go with it, and saved lists stay`,
      (await p.locator('.bubble-action-flyout .menu-warn').innerText()) === 'Removes To-do list and its bubble, with its saved settings. Your saved lists and notes stay.',
      await p.locator('.bubble-action-flyout').innerText());
    await p.evaluate(() => { window.__st.failDelete = true; });
    const confirm = p.getByRole('menuitem', { name: 'Delete widget and bubbles', exact: true });
    await confirm.click();
    await p.getByText("Couldn't delete widget:", { exact: false }).waitFor();
    check(`${scheme}: a failed recycle leaves the installed widget and its bubbles alone`,
      await todoTile.isVisible() && (await saved()).shortcuts.some((s) => s.kind === 'todo'), await saved());
    await p.evaluate(() => { window.__st.failDelete = false; });
    await todoTile.press('Shift+F10');
    await p.getByRole('menuitem', { name: 'Delete…', exact: true }).click();
    await confirm.click();
    await todoTile.waitFor({ state: 'hidden' });
    await addBubble.click();
    await addBubble.click();
    const afterDelete = await saved();
    check(`${scheme}: gallery deletion removes the widget and its bubbles, but not other shortcuts`,
      afterDelete.widgetDeleted &&
      ![...afterDelete.shortcuts, ...afterDelete.archivedShortcuts].some((s) => s.kind === 'todo') &&
      afterDelete.archivedShortcuts.some((s) => s.name === 'YouTube Music') &&
      await todoTile.count() === 0 &&
      await p.getByText('Hidden from gallery', { exact: true }).count() === 0, await saved());
    check(`${scheme}: no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
