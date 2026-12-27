// Saved-conversation search is title-only, including results from other worktrees.
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__f.html';
  const handle = `(c, a) => {
    if (c === 'list_conversations') return [
      { id: 'L1', title: 'Weekly groceries', updatedMs: Date.now() - 7200e3, recent: false },
      { id: 'L2', title: 'Shipping labels', updatedMs: Date.now() - 9000e3, recent: false }];
    if (c === 'search_conversations') return a.query === 'zzz' ? [] : [
      { agent: 'pi', cwd: 'F:/Tinkering/Mosslax', id: 'L1', title: 'Weekly groceries', updatedMs: Date.now() - 7200e3, snippet: '…order the shipping boxes too' },
      { agent: 'claude', cwd: 'F:/Tinkering/Purrca', id: 'c-1', title: 'Fix the shipping total', updatedMs: Date.now() - 3600e3 },
      { agent: 'pi', cwd: 'F:/Elsewhere/notes', id: 'F:/p/s.jsonl', title: 'Shipping notes', updatedMs: Date.now() - 86400e3 * 3, snippet: '' }];
    if (c === 'get_worktrees') return [{ path: a.path, name: a.path.split('/').pop(), isMain: true }];
  }`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 380, height: 620 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + page);
    await p.waitForTimeout(900);
    await p.click('#context-summary');
    await p.waitForTimeout(500);
    check('no search box of its own any more', !(await p.$('#conv-search')), 'still there');
    for (const name of ['project', 'worktree', 'conversation']) {
      const trigger = p.locator(`.select-wrap:has(#sel-${name}) .select-btn`);
      // Add options and enough background content to exercise two independent scrollers.
      await p.evaluate(name => {
        const select = document.querySelector(`#sel-${name}`);
        for (let i = 0; i < 35; i++) select.add(new Option(`Scroll fixture ${i}`, `fixture-${i}`));
        const tail = Object.assign(document.createElement('div'), { id: 'scroll-fixture' });
        tail.style.flex = '0 0 650px';
        document.querySelector('#picker').append(tail);
      }, name);
      await trigger.click();
      const list = p.locator('.select-list');
      await list.evaluate(el => Promise.all(el.getAnimations().map(a => a.finished)));
      const measure = () => list.evaluate(el => ({
        top: el.getBoundingClientRect().top, left: el.getBoundingClientRect().left,
        scroll: el.scrollTop, background: document.querySelector('#picker').scrollTop,
        searchTop: el.querySelector('.list-search')?.getBoundingClientRect().top,
      }));
      const start = await measure(), rect = await list.boundingBox();
      await p.mouse.move(rect.x + rect.width / 2, rect.y + rect.height / 2);
      await p.mouse.wheel(0, 4000);
      await p.waitForFunction(() => document.querySelector('.select-list').scrollTop > 100);
      await p.mouse.wheel(0, 600);
      await p.waitForTimeout(100);
      const end = await measure();
      check(`${scheme} ${name}: wheel scrolls options without moving the menu or page`,
        start.top === end.top && start.left === end.left && start.background === end.background &&
        start.searchTop === end.searchTop, { start, end });
      if (name === 'conversation') {
        // Navigate back to early rows from the bottom. The sticky search bar must not cover the active option.
        await p.mouse.move(2, 2);
        await p.keyboard.press('ArrowDown');
        const active = await list.evaluate(el => ({
          top: el.querySelector('.opt.active').getBoundingClientRect().top,
          searchBottom: el.querySelector('.list-search').getBoundingClientRect().bottom,
          background: document.querySelector('#picker').scrollTop,
        }));
        check(`${scheme} conversation: keyboard reveals the active row below Search without scrolling the page`,
          active.top + 0.5 >= active.searchBottom && active.background === start.background, active);
      }
      // Scrolling the page itself must not leave a floating menu detached from its opener.
      const picker = p.locator('#picker');
      const pageRect = await picker.boundingBox();
      await p.mouse.move(pageRect.x + 5, pageRect.y + pageRect.height / 2);
      await p.evaluate(() => {
        window.__listExit = null;
        document.addEventListener('scroll', function record(e) {
          if (e.target.id !== 'picker') return;
          document.removeEventListener('scroll', record, true);
          const exiting = document.querySelector('.select-list[inert]');
          window.__listExit = exiting?.getAnimations()[0] || null;
        }, true);
      });
      await p.mouse.wheel(0, 120);
      await p.waitForFunction(top => document.querySelector('#picker').scrollTop > top, start.background);
      await p.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      const collapsed = await trigger.getAttribute('aria-expanded') === 'false';
      const exit = await p.evaluate(() => {
        const effect = window.__listExit?.effect;
        return effect && { frames: effect.getKeyframes(), duration: effect.getTiming().duration,
          inert: effect.target.inert };
      });
      check(`${scheme} ${name}: scrolling the background immediately disables the menu and fades it out`,
        collapsed && exit?.inert && exit.duration === 190 && +exit.frames.at(-1).opacity === 0 &&
        /inset\(-6px -8px 95%/.test(exit.frames.at(-1).clipPath) && !/scale/.test(exit.frames.at(-1).transform), exit);
      if (!collapsed) await p.keyboard.press('Escape');
      await list.waitFor({ state: 'detached' });
      await p.evaluate(name => {
        document.querySelectorAll(`#sel-${name} option[value^="fixture-"]`).forEach(el => el.remove());
        document.querySelector('#scroll-fixture').remove();
        document.querySelector('#picker').scrollTop = 0;
      }, name);
    }
    const conv = p.locator('#conversation-row .select-btn');
    const reopened = await conv.evaluate(btn => {
      btn.click();
      btn.click();
      btn.click();
      return document.querySelectorAll('.select-list').length === 1 &&
        !document.querySelector('.select-list').inert && btn.getAttribute('aria-expanded') === 'true';
    });
    check(`${scheme}: rapid reopen leaves one live menu`, reopened);
    await p.keyboard.press('Escape');
    await p.locator('.select-list').waitFor({ state: 'detached' });
    await p.emulateMedia({ reducedMotion: 'reduce' });
    await conv.click();
    const reducedExit = await conv.evaluate(btn => {
      btn.click();
      return btn.getAttribute('aria-expanded') === 'false' && !document.querySelector('.select-list');
    });
    check(`${scheme}: Reduced Motion dismisses immediately`, reducedExit);
    await p.emulateMedia({ reducedMotion: 'no-preference' });
    await conv.click();
    await p.waitForTimeout(300);
    check('the Conversation field explains that it searches titles', (await p.$eval('.select-list .list-search input', (e) => e.placeholder)) === 'Search conversation titles', '');
    await p.type('.select-list .list-search input', 'shipping');
    await p.waitForTimeout(80);
    const visible = () => p.$$eval('.select-list .opt, .select-list .grp, .select-list .list-none', (l) => l.filter((e) => !e.hidden).map((e) => e.innerText.replace(/\s+/g, ' ').trim()));
    let v = await visible();
    check('at once: this folder by title, and it says it is looking further', v[0].startsWith('Shipping labels') && v.some((t) => t === 'Looking everywhere…'), v);
    await p.waitForTimeout(500);
    v = await visible();
    check('title matches here and elsewhere, without a transcript-only match or snippet',
      v[0].startsWith('Shipping labels') && v[1].toLowerCase() === 'more matches' &&
      v[2] === 'Fix the shipping total Claude Code · Purrca · 1h ago' &&
      v[3].startsWith('Shipping notes Pi · notes · 3d ago') && v.length === 4, v);
    const surface = await p.locator('.select-list').evaluate((el) => getComputedStyle(el).backgroundColor);
    check(`${scheme}: search results use a solid surface`, /^rgb\(/.test(surface), surface);
    await p.screenshot({ path: OUT + `/search-${scheme}.png` });
    await p.fill('.select-list .list-search input', 'zzz');
    await p.waitForTimeout(500);
    v = await visible();
    check('nothing anywhere: it says so', JSON.stringify(v) === JSON.stringify(['Nothing matches']), v);
    // pick one from elsewhere, with the keyboard
    await p.fill('.select-list .list-search input', 'shipping');
    await p.waitForTimeout(500);
    for (let i = 0; i < 2; i++) await p.keyboard.press('ArrowDown');
    await p.keyboard.press('Enter');
    await p.waitForTimeout(500);
    const chosen = await p.evaluate(() => window.__calls.filter((c) => c[0] === 'select').pop()[1].selection);
    check('it opens where it lives', chosen.agent === 'pi' && chosen.project === 'F:/Elsewhere/notes' && chosen.worktree === 'F:/Elsewhere/notes' && chosen.conversation === 'F:/p/s.jsonl', chosen);
    const after = await p.evaluate(() => ({
      listOpen: !!document.querySelector('.select-list'),
      pickerOpen: document.querySelector('#context').classList.contains('open'),
      summary: document.querySelector('#context-summary').textContent.trim(),
    }));
    check('it closes the picker and shows the new folder in the chat header', !after.listOpen && !after.pickerOpen && /\bnotes\b/.test(after.summary), after);
    check(`${scheme} no errors`, !errs.length, errs);
  }
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
  if (results.some(r => r.startsWith('FAIL'))) process.exitCode = 1;
})();
