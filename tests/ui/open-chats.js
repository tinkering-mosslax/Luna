// Open chats: the picker lists them (working, a new reply, needs you); picking one shows
// it as it is; what another chat says never lands in the one on screen; and Send, Stop and
// an answer go to the chat they were done in.
const path = require('path');
const fs = require('fs');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
fs.mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const page = UI + '/__open-chats.html';
  const here = { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi', fork: false };
  const setup = `
    const here = ${JSON.stringify(here)};
    const A = { id: 1, selection: { ...here, conversation: 'a.jsonl' }, title: 'please tidy the logs for me', agentName: 'Pi', busy: true, unread: false, waitingForYou: false };
    const B = { id: 2, selection: { ...here, project: 'F:/Code/Notes', worktree: 'F:/Code/Notes', conversation: 'b.jsonl' }, title: 'how can we write some docs', agentName: 'Pi', busy: false, unread: true, waitingForYou: false };
    let nextChat = 3;
    let active = A.id;
    let hidden = [];
    window.__MOCK = {
      handle(cmd, args) {
        if (cmd === 'list_conversations') return args.agent === 'pi' ? [
          args.cwd === here.worktree ? { id: 'a.jsonl', title: 'Tidy the logs', updatedMs: Date.now() }
            : { id: 'b.jsonl', title: 'Write the README', updatedMs: Date.now() },
        ] : [];
        if (cmd === 'open_chat_titles') {
          const titles = [
            { selection: A.selection, title: 'Tidy the logs' },
            { selection: B.selection, title: 'Write the README' },
          ];
          if (window.__delayTitleOnce) {
            window.__delayTitleOnce = false;
            return new Promise(resolve => {
              window.__staleTitles = () => resolve(titles.map(t => ({ ...t, title: 'Stale name' })));
            });
          }
          return titles;
        }
        if (cmd === 'save_settings') hidden = args.settings.hiddenProjects || hidden;
        if (cmd === 'get_projects') return { projects: [
          { path: here.project, name: 'Mosslax' },
          { path: 'F:/Code/Notes', name: 'Notes' },
        ].filter((p) => !hidden.includes(p.path)) };
        if (cmd === 'get_worktrees' && window.__delayWorktrees) {
          return new Promise(resolve => {
            window.__worktreeReplies[args.path] = () => resolve([{ path: args.path, name: args.path }]);
          });
        }
        if (cmd === 'select') {
          const { selection } = args;
          if (args.resume && selection.agent === 'pi') {
            active = A.id;
            return { chat: active, chats: [A, B], selection: A.selection, busy: false,
              items: [{ id: 1, role: 'user', text: 'tidy the logs', meta: {} }] };
          }
          active = nextChat++;
          return { chat: active, chats: [A, B], selection, busy: false,
            items: selection.conversation ? [{ id: 99, role: 'assistant', text: 'Saved reply', meta: {} }] : [] };
        }
        if (cmd === 'close_chat') {
          if (args.chat === A.id && active === A.id) {
            active = nextChat++;
            return { chat: active, chats: [B], selection: { ...here, conversation: '' }, busy: false, items: [] };
          }
          const chats = args.chat === A.id ? [B] : [];
          // The native host publishes the new list before close_chat resolves.
          window.__emit('chat', { chats });
          return { chats };
        }
        if (cmd === 'get_snapshot') return { chat: 1, chats: [A, B], selection: A.selection, busy: true, running: true, unread: false, agentName: 'Pi', items: [{ id: 1, role: 'user', text: 'tidy the logs', meta: {} }] };
        if (cmd === 'show_chat' && args.chat === 2) {
          active = B.id;
          return { chat: active, chats: [{ ...A }, { ...B, unread: false }], selection: B.selection, busy: false, running: true, unread: false, agentName: 'Pi',
            items: [{ id: 10, role: 'user', text: 'write the readme', meta: {} }, { id: 11, role: 'assistant', text: 'Here it is.', meta: {} }, { id: 12, role: 'permission', text: 'README.md', meta: { requestId: '7', tool: 'Write', status: 'pending' } }] };
        }
      },
    };`;
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>${setup};window.__LUNA_ANCHOR={side:'above',tail:190};${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  const p = await (await b.newContext({ viewport: { width: 420, height: 640 }, deviceScaleFactor: 2 })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  await p.goto('file://' + page);
  await p.waitForTimeout(1000);
  const calls = (cmd) => p.evaluate((c) => window.__calls.filter((x) => x[0] === c).map((x) => x[1]), cmd);
  const texts = () => p.$$eval('#messages .msg', (l) => l.map((e) => e.textContent.trim()));

  check('a reply waiting in another chat: a dot on the chip', await p.$eval('#context-summary', (e) => e.classList.contains('attn')), 'no dot');
  await p.click('#context-summary');
  await p.waitForTimeout(400);
  const rows = await p.$$eval('#open-chats li', (l) => l.map((e) => [e.querySelector('.bubble-name > span').textContent, e.querySelector('.chat-state').textContent, e.classList.contains('current')]));
  check('the picker lists the open chats', JSON.stringify(rows) === JSON.stringify([['Tidy the logs', 'Working', true], ['Write the README', 'New reply', false]]), rows);
  await p.screenshot({ path: OUT + '/open-chats.png' });

  // what B's agent says while A is on screen stays out of A
  await p.evaluate(() => {
    window.__emit('chat', { kind: 'item', chat: 2, item: { id: 20, role: 'assistant', text: 'from B', meta: {} } });
    window.__emit('chat', { kind: 'delta', chat: 2, id: 1, text: ' (B)' });
  });
  await p.waitForTimeout(100);
  check("another chat's words stay out", JSON.stringify(await texts()) === JSON.stringify(['tidy the logs']), await texts());

  // B, as it is; the picker closes on it
  await p.click('#open-chats li:nth-child(2) .open-chat-pick');
  await p.waitForTimeout(500);
  check('picking a chat shows it', (await calls('show_chat')).some((a) => a.chat === 2) && (await texts()).includes('Here it is.'), await texts());
  check('and closes the picker', !(await p.$eval('#context', (e) => e.classList.contains('open'))), 'still open');
  const titles = () => p.locator('#open-chats .bubble-name > span').allTextContents();
  await p.evaluate(() => { window.__delayTitleOnce = true; });
  await p.click('#context-summary');
  await p.waitForFunction(() => typeof window.__staleTitles === 'function');
  check('saved titles stay visible after switching worktrees, even before refresh',
    JSON.stringify(await titles()) === JSON.stringify(['Tidy the logs', 'Write the README']), await titles());
  await p.click('#btn-picker-close');
  await p.waitForSelector('#context-summary[aria-expanded="false"]');
  await p.click('#context-summary');
  await p.waitForSelector('#context-summary[aria-expanded="true"]');
  await p.evaluate(() => window.__staleTitles());
  await p.evaluate(() => new Promise(resolve => requestAnimationFrame(resolve)));
  check('a superseded metadata lookup cannot replace the titles',
    JSON.stringify(await titles()) === JSON.stringify(['Tidy the logs', 'Write the README']), await titles());
  await p.click('#btn-picker-close');
  // A's reply arrives late: not drawn in B
  await p.evaluate(() => window.__emit('chat', { kind: 'item', chat: 1, item: { id: 2, role: 'assistant', text: 'logs tidied', meta: {} } }));
  await p.waitForTimeout(100);
  check("A's late reply stays in A", !(await texts()).includes('logs tidied'), await texts());

  // the approval, Send and Stop: all for B
  await p.click('#messages >> text=Allow');
  await p.waitForTimeout(100);
  const allow = (await calls('answer_permission')).pop();
  check('an answer goes to its chat', allow && allow.chat === 2 && allow.requestId === '7', allow);
  await p.fill('#input', 'and a licence');
  await p.click('#btn-send');
  await p.waitForTimeout(100);
  const sent = (await calls('send_message')).pop();
  check('Send goes to the chat on screen', sent && sent.chat === 2 && sent.text === 'and a licence', sent);
  await p.evaluate((h) => window.__emit('chat', { kind: 'status', chat: 2, shown: true, busy: true, unread: false, waitingForYou: false, selection: { ...h, conversation: 'b.jsonl' } }), here);
  await p.waitForTimeout(100);
  await p.click('#btn-send');
  await p.waitForTimeout(100);
  const stop = (await calls('stop_agent')).pop();
  check('Stop goes to the chat on screen', stop && stop.chat === 2, stop);

  const picker = '#context-summary';
  const projectButton = '.select-wrap:has(#sel-project) .select-btn';
  const conversationButton = '.select-wrap:has(#sel-conversation) .select-btn';
  const closed = () => p.waitForFunction(() => !document.querySelector('#context').classList.contains('open'));
  await p.click(picker);
  await p.click(conversationButton);
  await p.locator('.select-list .opt').filter({ hasText: 'New Conversation' }).click();
  await closed();
  check('New Conversation switches straight into an empty chat',
    (await calls('select')).at(-1)?.selection.conversation === '' && !(await texts()).length, await texts());

  await p.click(picker);
  await p.click(projectButton);
  await p.locator(`.select-list .opt[data-value="${here.project}"]`).click();
  await p.waitForFunction(path => window.__calls.some(([cmd, args]) => cmd === 'select' && args.selection.project === path), here.project);
  if (!(await p.locator('#context').evaluate(e => e.classList.contains('open')))) await p.click(picker);
  await p.click(conversationButton);
  await p.locator('.select-list .opt').filter({ hasText: 'Tidy the logs' }).click();
  await closed();
  check('choosing a saved conversation switches straight into it', (await texts()).includes('Saved reply'), await texts());

  await p.click(picker);
  await p.click(projectButton);
  check('one project list without source headings or a duplicate path row',
    await p.locator('.select-list .opt').count() === 2 &&
      await p.locator('.select-list .grp, #extra-list').count() === 0);
  const projectRow = p.locator(`.select-list .opt[data-value="${here.project}"]`);
  await projectRow.hover();
  await projectRow.getByRole('button', { name: 'Remove', exact: true }).click();
  await projectRow.getByRole('button', { name: 'Keep' }).click();
  check('Keep leaves the project alone', !(await calls('save_settings')).length);
  await projectRow.getByRole('button', { name: 'Remove', exact: true }).click();
  await p.getByText('Remove from Luna?', { exact: true }).waitFor();
  await projectRow.getByRole('button', { name: 'Remove', exact: true }).click();
  await projectRow.waitFor({ state: 'detached' });
  check('Remove hides a project without closing the current chat',
    (await calls('save_settings')).at(-1)?.settings.hiddenProjects.includes(here.project) &&
      (await texts()).includes('Saved reply'), await texts());
  await p.click(projectButton);
  await p.click(projectButton);
  check('the project stays out on reopening the dropdown',
    await p.locator('.select-list .opt').filter({ hasText: 'Mosslax' }).count() === 0);
  await p.click(projectButton);

  const removeA = p.getByRole('button', { name: 'Remove Tidy the logs from Open chats' });
  // Freeze the exit before its first frame. Check that fading and folding
  // happen together, even when the host has already sent the new list.
  await p.evaluate(() => {
    const animate = Element.prototype.animate;
    Element.prototype.animate = function (frames, options) {
      const motion = animate.call(this, frames, options);
      if (this.matches('#open-chats li') && frames.at(-1)?.height === '0px') motion.pause();
      return motion;
    };
    window.__restoreRowAnimate = () => { Element.prototype.animate = animate; };
  });
  await removeA.click();
  await p.waitForFunction(() => document.getAnimations().some(a => a.id === 'chat-row-exit'));
  const folding = await p.evaluate(() => {
    const motion = document.getAnimations().find(a => a.id === 'chat-row-exit');
    const row = motion.effect.target, next = row.nextElementSibling;
    motion.currentTime = 0;
    const start = [row.offsetHeight, next.offsetTop];
    motion.currentTime = 90;
    const half = [row.offsetHeight, next.offsetTop];
    const opacity = parseFloat(getComputedStyle(row).opacity);
    window.__restoreRowAnimate();
    motion.finish();
    return half[0] > 0 && half[0] < start[0] && half[1] < start[1] && opacity > 0 && opacity < 1;
  });
  check('removed chat fades as the row below glides up', folding);
  await removeA.waitFor({ state: 'detached' });
  check('focus moves to the surviving chat',
    await p.locator('#open-chats .open-chat-pick').evaluate(b => b === document.activeElement));
  check('a working chat can be removed without changing the shown transcript',
    (await calls('close_chat')).at(-1)?.chat === 1 && (await texts()).includes('Saved reply'), await texts());
  await p.getByRole('button', { name: 'Remove Write the README from Open chats' }).click();
  await p.locator('#open-chats-empty').waitFor({ state: 'visible' });
  check('Open chats stays visible when empty', await p.locator('#open-chats li').count() === 0);

  const isNewConversation = async () => !(await texts()).length && (await p.getAttribute(picker, 'title')).endsWith('› New Conversation');
  for (const leave of ['Back', 'outside click']) {
    await p.reload();
    await p.click(picker);
    await removeA.click();
    await removeA.waitFor({ state: 'detached' });
    check(`removing the current chat starts a new conversation (${leave})`, await isNewConversation(), await texts());
    // If the picker is open, its own Back returns to the transcript first.
    if (await p.locator('#context').evaluate((e) => e.classList.contains('open'))) await p.click('#btn-picker-close');
    if (leave === 'Back') await p.click('#btn-back');
    else await p.mouse.click(1, 1);
    const command = leave === 'Back' ? 'back_to_menu' : 'tuck_away';
    await p.waitForFunction((cmd) => window.__calls.some(([c]) => c === cmd), command);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
    await p.waitForSelector('#bubble.live');
    check(`reopening after ${leave} stays in the new conversation`, await isNewConversation(), await texts());
    await p.click(picker);
    check(`the removed row stays gone and the other chat stays listed (${leave})`,
      await removeA.count() === 0 && await p.getByRole('button', { name: 'Remove Write the README from Open chats' }).count() === 1);
  }

  await p.reload();
  await p.click(picker);
  await p.locator('#sel-agent [data-agent="claude"]').click();
  await p.waitForFunction(() => document.querySelector('[data-agent="claude"]').getAttribute('aria-checked') === 'true');
  check('an agent with no previous open chat shows a blank composer',
    (await calls('select')).at(-1)?.resume === true && !(await texts()).length, await texts());
  check('changing agent keeps the other open chats’ saved titles',
    JSON.stringify(await titles()) === JSON.stringify(['Tidy the logs', 'Write the README']), await titles());
  await p.locator('#sel-agent [data-agent="pi"]').click();
  await p.waitForFunction(() => document.querySelector('#messages').textContent.includes('tidy the logs'));
  check('switching back requests and displays the old chat', (await calls('select')).at(-1)?.resume === true, await texts());
  await p.click(conversationButton);
  await p.locator('.select-list .opt').filter({ hasText: 'New Conversation' }).click();
  await closed();
  check('choosing New Conversation does not request resume', !(await calls('select')).at(-1)?.resume && !(await texts()).length, await texts());

  await p.reload();
  await p.locator('#bubble.live').waitFor();
  await p.evaluate(() => {
    window.__delayWorktrees = true;
    window.__worktreeReplies = {};
    const project = document.getElementById('sel-project');
    for (const path of ['F:/Code/Notes', 'F:/Tinkering/Mosslax']) {
      project.value = path;
      project.dispatchEvent(new Event('change'));
    }
    window.__worktreeReplies['F:/Tinkering/Mosslax']();
  });
  await p.waitForFunction(() => window.__calls.some(([cmd]) => cmd === 'select'));
  await p.evaluate(() => window.__worktreeReplies['F:/Code/Notes']());
  await p.evaluate(() => new Promise(resolve => requestAnimationFrame(resolve)));
  const selections = await calls('select');
  check('a late project lookup cannot select an old worktree', selections.length === 1 &&
    selections[0].selection.worktree === here.worktree, selections);

  // The naming job can finish after the picker has been left open for a while.
  await p.reload();
  await p.click(picker);
  const aRow = p.locator('#open-chats [data-chat="1"]');
  const aTitle = aRow.locator('.bubble-name > span');
  await aTitle.filter({ hasText: /^Tidy the logs$/ }).waitFor();
  const aRemove = aRow.locator('.icon-btn');
  await p.waitForFunction(() => !document.getElementById('context').inert); // (it can't be focused before)
  await aRemove.focus();
  const selection = { ...here, conversation: 'a.jsonl' };
  await p.evaluate(selection => window.__emit('chat-title', {
    selection: { ...selection, worktree: 'F:/Code/Notes' }, title: 'Wrong workspace',
  }), selection);
  check('a title event from a different worktree cannot rename the row', (await aTitle.textContent()) === 'Tidy the logs');
  await p.evaluate(selection => window.__emit('chat-title', { selection, title: 'Review Log Retention' }), selection);
  await aTitle.filter({ hasText: /^Review Log Retention$/ }).waitFor();
  check('a finished title job renames only its exact row without resetting focus or Working',
    JSON.stringify(await titles()) === JSON.stringify(['Review Log Retention', 'Write the README']) &&
      await aRemove.evaluate(b => document.activeElement === b) &&
      await aRemove.getAttribute('aria-label') === 'Remove Review Log Retention from Open chats' &&
      await aRow.locator('.chat-state').textContent() === 'Working', await titles());
  for (const control of ['.icon-btn', '.open-chat-pick']) {
    await aRow.locator(control).focus();
    const moved = await p.evaluate(control => {
      const chats = [...document.querySelectorAll('#open-chats li')].map(li => ({ id: Number(li.dataset.chat),
        selection: { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi', conversation: `${li.dataset.chat}.jsonl` },
        title: `Chat ${li.dataset.chat} ${control}`, agentName: 'Pi', busy: true }));
      const before = document.activeElement;
      window.__emit('chat', { kind: 'status', chat: 99, chats });
      return { redrawn: !before.isConnected, on: document.activeElement.closest('#open-chats li')?.dataset.chat, same: document.activeElement.matches(control) };
    }, control);
    check(`news from another chat leaves the keyboard on ${control}`, moved.redrawn && moved.on === '1' && moved.same, moved);
  }

  await p.emulateMedia({ reducedMotion: 'reduce' });
  await p.reload();
  await p.click(picker);
  await p.evaluate(() => {
    window.__rowAnimations = 0;
    const animate = Element.prototype.animate;
    Element.prototype.animate = function (frames, options) {
      if (this.matches('#open-chats li')) window.__rowAnimations++;
      return animate.call(this, frames, options);
    };
  });
  await removeA.click();
  await removeA.waitFor({ state: 'detached' });
  check('Reduced Motion removes the row without an animation', await p.evaluate(() => window.__rowAnimations === 0));

  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
  if (results.some((r) => r.startsWith('FAIL'))) process.exitCode = 1;
})();
