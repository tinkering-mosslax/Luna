// Browser stand-in for native build progress, including attempts to chat while paused.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const fixture = path.join(ui, '__local-chat-build.html');
const warning = 'Luna is reviewing or building an update. Chat replies resume when it finishes.';

(async () => {
  const browser = await chromium.launch();
  try {
    const setup = `
      window.__LUNA_MODE='chat'; window.__LUNA_ANCHOR={side:'above',tail:210,room:720};
      let selection = { project: 'F:/P', worktree: 'F:/P', agent: 'pi', conversation: 'c' };
      let automatic = false;
      const items = [{id: 1, role: 'info', text: 'Preparing your Luna build review.', meta: { buildWorking: true, buildNotice: 'build' }}];
      window.__paused = true;
      let next = 10;
      window.__MOCK = { handle(c, a) {
        if (c === 'get_projects') return { projects: [{ path: 'F:/P', name: 'P' }] };
        if (c === 'get_worktrees') return [{ path: 'F:/P', name: 'P' }, { path: 'F:/Other', name: 'Other' }];
        if (c === 'select') selection = a.selection;
        if (c === 'get_snapshot' || c === 'select') return { chat: 1, selection, items, chats: [] };
        if (c === 'chat_build_automation') {
          if (a.worktree !== 'F:/P' || a.worktree !== selection.worktree || a.chat !== 1) return null;
          if (a.enabled === undefined) return automatic;
          if (window.__buildError) throw new Error(window.__buildError);
          automatic = a.enabled;
          return automatic;
        }
        if (c === 'send_message') {
          if (window.__paused) throw ${JSON.stringify(warning)};
          const item = { id: next++, role: 'user', text: a.text };
          setTimeout(() => window.__emit('chat', { kind: 'item', chat: 1, item }), 20);
          return null;
        }
      } };`;
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const html = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    fs.writeFileSync(fixture, html.replace('<script src="chat.js"></script>', () => `<script>${setup}${mock}</script><script src="chat.js"></script>`));
    const p = await browser.newPage({ reducedMotion: 'reduce', viewport: { width: 540, height: 820 } });
    p.setDefaultTimeout(6000);
    await p.goto(pathToFileURL(fixture).href);
    const messages = p.locator('#messages');
    await messages.getByText('Preparing your Luna build review.').waitFor();
    const patch = (text, buildWorking, buildResult, chat = 1, build) => p.evaluate(({ text, buildWorking, buildResult, chat, build }) => window.__emit('chat', {
      kind: 'item', chat, item: { id: 1, role: 'info', text, meta: { buildWorking, buildNotice: 'build', buildResult, build: build && { ...build, started: Date.now() - build.ago } } }
    }), { text, buildWorking, buildResult, chat, build });
    const status = (chat, building) => p.evaluate(({ chat, building }) => window.__emit('chat', {
      kind: 'status', chat, busy: false, building
    }), { chat, building });
    const headerStatus = p.locator('#status');
    assert.equal(await headerStatus.textContent(), '');
    await patch('Running Rust tests. Chat replies resume when it finishes.', true, undefined, 1,
      { step: 'Running Rust tests', note: 'Chat replies resume when it finishes.', done: 1, ago: 60000 });
    await status(1, true);
    await headerStatus.getByText('Working', { exact: true }).waitFor();
    assert.equal(await headerStatus.getAttribute('title'), 'Building and testing this project.');
    assert.equal(await p.getByRole('button', { name: 'Stop', exact: true }).count(), 0);
    await status(2, false);
    assert.equal(await headerStatus.textContent(), 'Working');
    await messages.locator('.build-working').getByText('Running Rust tests', { exact: true }).waitFor();
    await messages.locator('.build-note-time').filter({ hasText: /^1:0\d$/ }).waitFor();
    await messages.locator('.build-note-time').filter({ hasText: /^1:0[2-9]$/ }).waitFor(); // (it counts by itself)
    assert.deepEqual(await messages.locator('.build-note-track i').evaluateAll((all) => all.map((i) => i.className)), ['done', 'now', '', '']);
    assert.equal(await messages.locator('.info').count(), 1);
    const card = messages.locator('.build-note');
    assert.equal(await card.locator('.build-note-dots i').count(), 3);
    assert.equal(await card.locator('.build-note-dots i').first().evaluate(e => getComputedStyle(e).animationName), 'none');
    const colors = [];
    for (const theme of ['light', 'dark']) {
      await p.evaluate(theme => { document.documentElement.dataset.theme = theme; }, theme);
      const palette = await card.evaluate(e => {
        const probe = document.createElement('span');
        probe.style.background = 'var(--well)';
        e.append(probe);
        const actual = getComputedStyle(e).backgroundColor, expected = getComputedStyle(probe).backgroundColor;
        probe.remove();
        return [actual, expected];
      });
      assert.equal(palette[0], palette[1]);
      colors.push(palette[0]);
      if (process.env.LUNA_BUILD_THEME_EVIDENCE) {
        await p.locator('#glass').screenshot({ path: path.join(process.env.LUNA_BUILD_THEME_EVIDENCE, 'build-chat-' + theme + '.png') });
      }
    }
    assert.notEqual(colors[0], colors[1]);
    console.log('PASS build card follows Luna light/dark colors, and dots honor Reduced Motion');
    const input = p.locator('#input');
    await input.fill('My unsent draft');
    await input.press('Enter');
    await p.locator('#composer-note').getByText(warning, { exact: true }).waitFor();
    assert.equal(await input.inputValue(), 'My unsent draft');
    assert.equal(await messages.getByText('My unsent draft').count(), 0);
    await p.bringToFront();
    await patch('Another chat failed.', false, 'Build failed.', 2);
    assert.equal(await messages.getByText('Another chat failed.').count(), 0);
    assert.equal(await p.locator('#composer-note').getByText('Build failed.').count(), 0);
    await patch('Windows build passed.', false, 'Build and tests passed.');
    await status(1, false);
    await messages.getByText('Windows build passed.').waitFor();
    assert.equal(await headerStatus.textContent(), '');
    console.log('PASS the normal Working indicator follows the build in its own chat');
    await p.locator('#composer-note').getByText('Build and tests passed.', { exact: true }).waitFor();
    console.log('PASS a visible build sends one in-chat completion notice, scoped to its own chat');
    assert.equal(await messages.locator('.build-working').count(), 0);
    assert.equal(await card.locator('.build-note-dots').count(), 0);
    assert.equal(await card.locator('.build-note-heading').innerText(), 'Build and test');
    await p.evaluate(() => { window.__paused = false; });
    await input.press('Enter');
    await messages.getByText('My unsent draft').waitFor();
    assert.equal(await messages.locator('.info').count(), 1);
    console.log('PASS Luna updates one build status row and keeps the draft until chat resumes');

    // New code that isn't being built says why, and one press builds it in this chat.
    const wait = (buildWait, chat = 1) => p.evaluate(({ buildWait, chat }) => window.__emit('chat', { kind: 'status', chat, busy: false, buildWait }), { buildWait, chat });
    const bar = p.locator('#build-wait'), here = bar.getByRole('button', { name: 'Build Here', exact: true });
    assert.equal(await bar.isVisible(), false);
    await wait({ text: 'New code in Google Tasks builds once the other chats finish.', build: null });
    await bar.getByText('once the other chats finish').waitFor();
    assert.equal(await here.isVisible(), false, 'nothing to press while it only has to wait');
    await wait({ text: 'For another chat', build: 'Google Tasks' }, 2);
    assert.equal(await bar.getByText('For another chat').count(), 0);
    await input.fill('Still my draft');
    await wait({ text: 'New code in Google Tasks is ready. Build it in this chat?', build: 'Google Tasks' });
    if (process.env.LUNA_BUILD_THEME_EVIDENCE) for (const theme of ['light', 'dark']) {
      await p.evaluate(theme => { document.documentElement.dataset.theme = theme; }, theme);
      await p.locator('#glass').screenshot({ path: path.join(process.env.LUNA_BUILD_THEME_EVIDENCE, 'build-wait-' + theme + '.png') });
    }
    await here.click();
    await messages.getByText('Build and test this update: Google Tasks', { exact: true }).waitFor();
    assert.deepEqual(await p.evaluate(() => window.__calls.filter(([c]) => c === 'send_message').at(-1)[1]), { chat: 1, text: 'Build and test this update: Google Tasks', files: [] });
    assert.equal(await input.inputValue(), 'Still my draft');
    await wait(null);
    await bar.waitFor({ state: 'hidden' });
    await input.fill('');
    console.log('PASS a waiting build says why, and Build Here builds it in this chat without touching the draft');

    // as it is after a restart: part of the transcript, not news
    const restore = (built, warn = false) => p.evaluate(({ built, warn }) => window.__emit('chat', { kind: 'reset', chat: 1, snapshot: { chat: 1,
      selection: { project: 'F:/P', worktree: 'F:/P', agent: 'pi', conversation: 'c' }, chats: [], busy: false,
      items: [{ id: 50, role: 'user', text: 'Fix it', meta: { history: true } }, { id: 51, role: 'info', text: 'It ended.', meta: { warn, buildNotice: 'build', built } }] } }), { built, warn });
    const now = Date.now(), hint = card.locator('.build-note-hint'), folder = card.getByRole('button', { name: 'Show in folder' });
    await restore({ at: now, preview: true, current: false });
    await hint.filter({ hasText: /^Finished at .+\. You’re not using this version yet\.$/ }).waitFor();
    await folder.click();
    assert.deepEqual(await p.evaluate(() => window.__calls.filter(([c]) => c === 'show_last_build').map(([, a]) => a)), [{ at: now }]);
    await restore({ at: now, preview: true, current: true });
    await hint.filter({ hasText: /You’re using this version\.$/ }).waitFor();
    await restore({ at: now - 3 * 86400000, preview: false, current: false }, true);
    await hint.filter({ hasText: /^Finished .*\d+.* at [^.]+\.$/ }).waitFor();
    assert.equal(await folder.count(), 0);
    assert.equal(await card.locator('.build-note-dots, .build-note-track:visible').count(), 0);
    console.log('PASS the latest result comes back after a restart: when, whether it is running, and its folder');
    await p.evaluate(() => window.__emit('chat', { kind: 'reset', chat: 1, snapshot: { chat: 1, selection: { project: 'F:/P', worktree: 'F:/P', agent: 'pi', conversation: 'c' }, chats: [], busy: false, items: [] } }));

    const toggle = p.getByRole('checkbox', { name: 'Automatic builds', exact: true });
    const notice = p.locator('#context .note-line'), worktree = p.locator('#sel-worktree');
    await p.locator('#context-summary').click();
    await toggle.waitFor();
    assert.equal(await toggle.isChecked(), false);
    assert.equal(await toggle.evaluate(e => getComputedStyle(e.closest('label')).justifyContent), 'space-between');
    await p.getByText('Build current and future registered Luna updates with your usual development permissions.', { exact: false }).waitFor();
    if (process.env.LUNA_BUILD_THEME_EVIDENCE) {
      for (const theme of ['light', 'dark']) {
        await p.evaluate(theme => { document.documentElement.dataset.theme = theme; }, theme);
        await p.locator('#glass').screenshot({ path: path.join(process.env.LUNA_BUILD_THEME_EVIDENCE, 'build-setting-' + theme + '.png') });
      }
    }
    await toggle.evaluate(e => {
      e.checked = true;
      e.dispatchEvent(new Event('change', { bubbles: true }));
    });
    assert.equal(await toggle.isChecked(), false);
    assert.equal(await p.evaluate(() => window.__calls.filter(([c, a]) => c === 'chat_build_automation' && a.enabled !== undefined).length), 0);
    await p.evaluate(() => { window.__buildError = 'The build setting could not be saved.'; });
    await toggle.click();
    await p.locator('#context .note-line.show').getByText('The build setting could not be saved.').waitFor();
    assert.equal(await toggle.isChecked(), false);
    await p.evaluate(() => { window.__buildError = ''; });
    let prompts = 0;
    const closePrompt = async dialog => { prompts++; await dialog.dismiss(); };
    p.on('dialog', closePrompt);
    await toggle.focus();
    await toggle.press('Space');
    await p.locator('#context .note-line.show').getByText('Automatic builds on for this project.').waitFor();
    assert.equal(await toggle.isChecked(), true);
    await p.waitForFunction(() => !document.querySelector('#context .note-line').classList.contains('show'));
    await worktree.selectOption('F:/Other');
    await p.waitForFunction(() => window.__calls.some(([name, a]) => name === 'chat_build_automation' && a.worktree === 'F:/Other'));
    await toggle.waitFor({ state: 'hidden' });
    await worktree.selectOption('F:/P');
    await toggle.waitFor();
    assert.equal(await toggle.isChecked(), true);
    await toggle.click();
    await notice.getByText('Automatic builds off for this project.').waitFor();
    assert.equal(await toggle.isChecked(), false);
    await p.locator('#btn-picker-close').click();
    await p.locator('#context-summary').click();
    await toggle.waitFor();
    assert.equal(await toggle.isChecked(), false, 'turning it off stays saved after reopening');
    assert.equal(prompts, 0);
    p.off('dialog', closePrompt);
    assert.deepEqual(await p.evaluate(() => window.__calls.filter(([c, a]) => c === 'chat_build_automation' && a.enabled !== undefined).map(([, a]) => a.enabled)), [true, true, false]);
    await p.locator('#btn-picker-close').click();
    await input.waitFor();
    assert.equal(await messages.getByText(/automatic builds (on|off)/i).count(), 0);
    assert.deepEqual(await p.evaluate(() => window.__calls.filter(([name]) => name === 'send_message').map(([, a]) => a.text)),
      ['My unsent draft', 'My unsent draft', 'Build and test this update: Google Tasks']);
    await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
    await p.locator('#settings').waitFor();
    assert.equal(await p.locator('#settings').getByText(/automatic builds/i).count(), 0);
    console.log('PASS Main Chat saves from the checkbox, scopes the permission, and dismisses setup notices without a transcript card');
    console.log('ALL PASS');
  } finally {
    await browser.close();
    fs.rmSync(fixture, { force: true });
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
