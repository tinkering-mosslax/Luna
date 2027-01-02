// Choosing another chat in the picker: nothing under Project moves or changes before the chat is there.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const fixture = path.join(ui, '__picker-switch.html');

(async () => {
  const browser = await chromium.launch();
  try {
    // Luna's answers take a moment, as they do in the app.
    const setup = `
      window.__LUNA_MODE='chat'; window.__LUNA_ANCHOR={side:'above',tail:210,room:720};
      const at = (conversation, worktree = 'F:/P') => ({ project: 'F:/P', worktree, agent: 'pi', conversation });
      const all = { 1: at('a'), 2: at('b'), 3: at('c', 'F:/Other') };
      const chats = Object.entries(all).map(([id, selection]) => ({ id: +id, title: 'Chat ' + id, selection, agentName: 'Pi' }));
      let shown = 1;
      const soon = (ms, value) => new Promise((done) => setTimeout(done, ms, value));
      const snap = () => ({ chat: shown, selection: all[shown], items: [{ id: shown * 10, role: 'user', text: 'Hello ' + shown }], chats });
      window.__MOCK = { handle(c, a) {
        if (c === 'get_projects') return { projects: [{ path: 'F:/P', name: 'P' }] };
        if (c === 'get_worktrees') return soon(40, [{ path: 'F:/P', name: 'P' }, { path: 'F:/Other', name: 'Other' }]);
        if (c === 'list_conversations') return soon(60, ['a', 'b', 'c'].map((id, i) => ({ id, title: 'Chat ' + (i + 1) })));
        if (c === 'show_chat') { shown = a.chat; return snap(); }
        if (c === 'select') { shown = +Object.keys(all).find((id) => all[id].conversation === a.selection.conversation) || shown; return snap(); }
        if (c === 'get_snapshot') return snap();
        if (c === 'chat_build_automation') return soon(60, a.worktree === 'F:/P' ? true : null);
      } };`;
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const html = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    fs.writeFileSync(fixture, html.replace('<script src="chat.js"></script>', () => `<script>${setup}${mock}</script><script src="chat.js"></script>`));
    // What the picker shows in every frame it's out, from a click on.
    const watch = (p, press) => p.evaluate(`(${((press) => new Promise((done) => {
      const seen = new Set(), began = performance.now(), $ = (s) => document.querySelector(s);
      const look = () => {
        if ($('#context').classList.contains('open')) seen.add(JSON.stringify([Math.round($('#btn-add-folder').getBoundingClientRect().top),
          $('#sel-worktree').value, $('#sel-conversation').selectedOptions[0]?.text, $('#chat-build-row').hidden]));
        if (performance.now() - began < 700) requestAnimationFrame(look); else done([...seen].map((s) => JSON.parse(s)));
      };
      look();
      press();
    })).toString()})(${press})`);
    for (const reducedMotion of ['no-preference', 'reduce']) {
      for (const [chat, worktree] of [[2, 'F:/P'], [3, 'F:/Other']]) {
        const p = await browser.newPage({ viewport: { width: 640, height: 900 }, reducedMotion });
        const errors = [];
        p.on('pageerror', (e) => errors.push(e.message));
        await p.goto(pathToFileURL(fixture).href);
        await p.locator('#messages').getByText('Hello 1').waitFor();
        await p.locator('#context-summary').click();
        await p.locator('#chat-build-toggle').waitFor();
        await p.waitForTimeout(500);
        const seen = await watch(p, `() => document.querySelector('[data-chat="${chat}"] .open-chat-pick').click()`);
        assert.equal(seen.length, 1, `to chat ${chat}, ${reducedMotion}: ${JSON.stringify(seen)}`);
        await p.locator('#messages').getByText('Hello ' + chat).waitFor();
        // Opened again, it's all about that chat.
        await p.locator('#context-summary').click();
        await p.waitForFunction(([worktree, name]) => document.querySelector('#sel-worktree').value === worktree
          && document.querySelector('#sel-conversation').selectedOptions[0]?.text === name, [worktree, 'Chat ' + chat]);
        await p.locator('#chat-build-toggle').waitFor({ state: chat === 2 ? 'visible' : 'hidden' });
        if (chat === 2) {
          // The same from the Conversation list.
          await p.waitForTimeout(500);
          const again = await watch(p, () => {
            const list = document.querySelector('#sel-conversation');
            list.value = 'a';
            list.dispatchEvent(new Event('change', { bubbles: true }));
          });
          // (the name you chose shows at once)
          assert.equal(new Set(again.map(([top, tree, , hidden]) => JSON.stringify([top, tree, hidden]))).size, 1, JSON.stringify(again));
          await p.locator('#messages').getByText('Hello 1').waitFor();
          // Another worktree: the picker stays, and the row goes once, when it's known not to apply.
          await p.locator('#context-summary').click();
          await p.locator('#chat-build-toggle').waitFor();
          await p.waitForTimeout(500);
          const moved = await watch(p, () => {
            const list = document.querySelector('#sel-worktree');
            list.value = 'F:/Other';
            list.dispatchEvent(new Event('change', { bubbles: true }));
          });
          assert.deepEqual(moved.map(([, , , hidden]) => hidden).filter((h, i, all) => h !== all[i - 1]), [false, true]);
        }
        assert.deepEqual(errors, []);
        await p.close();
      }
      console.log(`PASS ${reducedMotion}: the rows under Project hold still while another chat opens, and are right afterwards`);
    }
    console.log('ALL PASS');
  } finally {
    await browser.close();
    fs.rmSync(fixture, { force: true });
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
