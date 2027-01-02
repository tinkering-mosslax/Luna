// Customize for a widget that's on Luna: every change can be previewed (a new name, a card's
// words, a page), what the footer says, refused messages, and finding a chat again.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const workspace = require('./fixtures/customize.cjs');
const ui = path.join(__dirname, '../../ui');
const out = path.join(__dirname, 'out');
fs.mkdirSync(out, { recursive: true });
const fixture = path.join(ui, '__customize-chat.html');

(async () => {
  const browser = await chromium.launch();
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const setup = `
      window.__LUNA_MODE='chat';window.__LUNA_ANCHOR={side:'above',tail:210,room:720};window.__noContext=true;
      const host = ${workspace.toString()};
      const prefs = { maxShortcuts: 6, widgetWorkspaces: 'D:/Luna/workspaces', chatWidth: 360, chatHeight: 430, shortcuts: [
        { name: 'To-do list', kind: 'todo', target: 'D:/To-do.md', workspace: 'w-todo' },
        { name: 'Docs', kind: '', target: 'https://docs.example.org/', launchLabel: 'Open', workspace: 'w-docs' }] };
      window.__draftReply = text => text === 'Rename it' ? { lines: ['Name: My Tasks'], name: 'My Tasks', preview: 'http://luna-kind.localhost/_draft/t/' }
        : text === 'New words' ? { lines: ['Card text: Read me'], name: 'Docs', card: { text: 'Read me <b>first</b>', button: 'Go', address: 'https://docs.example.org/', direct: false } } : null;
      window.__MOCK={handle(c,a){
        const r = host(c,a,prefs); if (r !== undefined) return r;
        if(c==='get_agents') return [{ id:'pi',name:'Pi',available:true },{ id:'claude',name:'Claude Code',available:true }];
        if(c==='get_settings') return { ...prefs, archivedShortcuts: [] };
        if(c==='list_kinds') return {kinds:[],folder:'',keepIn:''};
        if(c==='get_snapshot') return {chat:1,selection:{project:'Home',worktree:'Home',agent:'pi',conversation:''},items:[]};
        if(c==='select') return {chat:1,selection:a.selection,items:[]};
        if(c==='widget_info') { const s=prefs.shortcuts[a.index]; return {...s, fitContent: !!window.__fits && !!s.kind, widget: s.kind ? {kind:'kind',id:s.kind,url:'about:blank'} : {kind:'launchCard',destination:s.target,actionLabel:'Open'}}; }
      }};${mock}`;
    fs.writeFileSync(fixture, fs.readFileSync(path.join(ui, 'chat.html'), 'utf8')
      .replace('<script src="chat.js"></script>', () => `<script>${setup}</script><script src="chat.js"></script>`));
    for (const colorScheme of ['dark', 'light']) {
      const p = await browser.newPage({ colorScheme, viewport: { width: 540, height: 800 } });
      const errors = [];
      p.on('pageerror', e => errors.push(e.message));
      p.setDefaultTimeout(6000);
      await p.route('http://luna-kind.localhost/_draft/t/', r => r.fulfill({ contentType: 'text/html', body: '<h1>Tasks page</h1>' }));
      await p.goto(pathToFileURL(fixture).href);
      const input = p.locator('#input'), use = name => p.getByRole('button', { name, exact: true });
      const review = p.locator('#widget-review'), context = p.locator('#chat-context');
      const customize = async (index) => {
        await p.evaluate(i => window.__emit('bubble-show', { mode: `widget:${i}:settings` }), index);
        await p.locator('#widget-prefs').getByRole('button', { name: 'New Chat', exact: true }).click();
        await p.waitForFunction(() => document.activeElement?.id === 'input');
      };
      // A widget that fits its content (YouTube Music's): its page, put away, mustn't hide the chat.
      await p.evaluate(() => { window.__fits = true; });
      await customize(0);
      await p.waitForTimeout(500);
      assert.deepEqual(await p.evaluate(() => { const s = getComputedStyle(document.querySelector('#bubble .content')); return [s.opacity, s.pointerEvents !== 'none']; }), ['1', true], 'its chat shows');
      await p.evaluate(() => { window.__fits = false; window.__emit('bubble-close'); });
      await p.waitForFunction(() => !document.querySelector('#bubble').classList.contains('live'));
      const send = async text => { await input.fill(text); await input.press('Enter'); };

      await customize(0);
      assert.equal(await input.getAttribute('placeholder'), 'Describe a change');
      assert.equal(await context.textContent(), 'Context: 0%', 'nothing sent yet is not unknown');
      assert(await review.isHidden());
      // The reported case: only its name changed. It still has a Preview, under the new name.
      await send('Rename it');
      await review.getByText('Name: My Tasks', { exact: true }).waitFor();
      assert.deepEqual(await review.locator('button').allTextContents(), ['Preview', 'Keep Original', 'Keep Changes']);
      await use('Preview').click();
      await p.frameLocator('#widget-preview iframe').getByRole('heading', { name: 'Tasks page' }).waitFor();
      assert.equal(await p.locator('#widget-preview-title').textContent(), 'My Tasks');
      // laid out as the widget will be: the standard header, the page, then the decision
      const box = s => p.locator(s).boundingBox();
      const [glass, head, body, foot] = [await box('#glass'), await box('#widget-preview .sheet-head'), await box('#widget-preview-body'), await box('.widget-preview-foot')];
      assert.equal(head.height, 43);
      assert(Math.abs((await box('#widget-preview-title')).x + (await box('#widget-preview-title')).width / 2 - (glass.x + glass.width / 2)) < 4, 'title centred, as in every header');
      assert(body.y >= head.y + head.height && foot.y >= body.y + body.height - 0.5 && foot.y + foot.height <= glass.y + glass.height);
      assert.deepEqual(await p.locator('.widget-preview-foot button').allTextContents(), ['Keep Original', 'Keep Changes']);
      await p.locator('#glass').screenshot({ path: path.join(out, `customize-preview-${colorScheme}.png`) });
      await use('Back to Chat').click();
      assert(await p.locator('#widget-preview').isHidden() && await review.isVisible());
      assert.deepEqual(await p.evaluate(() => window.__calls.filter(([c]) => c === 'widget_draft_keep')), []);
      // Usage once the agent reports it.
      await p.evaluate(() => { const c = Object.values(window.__customize.chats).at(-1); c.context = { used: 21000, limit: 1000000 }; });
      await send('Thanks');
      await context.getByText('Context: 2%', { exact: true }).waitFor();
      // Refused before it's sent: your words stay.
      await p.evaluate(() => { window.__refuseCustomize = true; });
      await send('Make it blue');
      await p.locator('#composer-note', { hasText: 'Customize works with Pi and Claude Code.' }).waitFor();
      assert.equal(await input.inputValue(), 'Make it blue');
      await p.evaluate(() => { window.__refuseCustomize = false; });
      await input.fill('');

      // The reported case: closed by a click outside with the change undecided, then New Chat.
      // It's a new one, and nothing of the first (its words, its change) is in it.
      const messages = p.locator('#messages');
      const outside = async () => {
        const n = await p.evaluate(() => window.__calls.filter(([c]) => c === 'tuck_away').length);
        await p.evaluate(() => window.__emit('bubble-close', { outside: true }));
        await p.waitForFunction(n => window.__calls.filter(([c]) => c === 'tuck_away').length > n, n);
      };
      await outside();
      await customize(0);
      assert.equal(await messages.getByText('Rename it', { exact: true }).count(), 0);
      assert(await review.isHidden(), 'the other chat’s change waits with that chat');
      assert.equal(await context.textContent(), 'Context: 0%');
      // Another agent, still new; words not sent yet are kept for the next New Chat.
      await p.locator('#context-summary').click();
      await p.locator('#sel-agent').getByRole('radio', { name: 'Claude Code' }).click();
      await p.locator('#btn-picker-close').click();
      assert.equal(await messages.getByText('Rename it', { exact: true }).count(), 0);
      await input.fill('Half a thought');
      await outside();
      await customize(0);
      assert.equal(await input.inputValue(), 'Half a thought');
      await input.press('Enter');
      await messages.getByText('Half a thought', { exact: true }).waitFor();
      await outside();
      await customize(0);
      assert.equal(await input.inputValue(), '');
      assert.equal(await messages.getByText('Half a thought', { exact: true }).count(), 0, 'sent: it is in Chats now');

      // The first is under this widget's Chats, as it was, with its change still to decide.
      await p.locator('#btn-back').click();
      await p.locator('#widget-prefs').getByRole('button', { name: 'Chats', exact: true }).click();
      await p.locator('#widget-chats .open-chat-pick').nth(1).waitFor();
      assert.equal(await p.locator('#widget-chats .open-chat-pick').count(), 2);
      const opened = await p.evaluate(() => Object.values(window.__customize.chats).find(c => c.items.some(i => i.text === 'Rename it')).selection.conversation);
      await p.locator('#widget-chats .open-chat-pick', { hasText: opened }).click();
      await messages.getByText('Rename it', { exact: true }).waitFor();
      await review.getByText('Name: My Tasks', { exact: true }).waitFor();
      // Deciding from the preview.
      await use('Preview').click();
      await p.locator('#btn-preview-discard').click();
      await use('Keep Original').waitFor();
      assert(await p.locator('#widget-preview').isHidden());
      await review.getByRole('button', { name: 'Keep', exact: true }).click();
      await p.locator('#btn-back').click();

      // A card has no page: the card itself is the preview, its words as words.
      await customize(1);
      await send('New words');
      await use('Preview').click();
      const card = p.locator('.widget-preview-card');
      await card.getByText('Read me <b>first</b>', { exact: true }).waitFor();
      assert.equal(await card.getByRole('button').textContent(), 'Go');
      await p.locator('#glass').screenshot({ path: path.join(out, `customize-card-${colorScheme}.png`) });
      await use('Back to Chat').click();

      // + → New Widget, the same rule: words not sent come back; once sent, + starts over
      // (even under the same name) and the chat is in + → Chats.
      const plus = () => p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
      const nameIt = async () => {
        await p.locator('#create-widget').click();
        await p.getByRole('textbox', { name: 'Bubble name' }).fill('Trip');
        await use('Continue').click();
        await p.waitForFunction(() => document.activeElement?.id === 'input');
      };
      await outside();
      await plus();
      await nameIt();
      await input.fill('Packing');
      await outside();
      await plus();
      await p.waitForFunction(() => document.activeElement?.id === 'input');
      assert.equal(await input.inputValue(), 'Packing', 'not sent: still there');
      await input.press('Enter');
      await messages.getByText('Packing', { exact: true }).waitFor();
      await outside();
      await plus();
      await p.locator('#create-widget').waitFor();
      await nameIt();
      assert.equal(await messages.getByText('Packing', { exact: true }).count(), 0, 'sent: a new one is new');
      await p.locator('#btn-back').click();
      await p.locator('#open-draft-chats').click();
      await p.locator('#draft-chat-list .open-chat-pick').first().click();
      await messages.getByText('Packing', { exact: true }).waitFor();
      assert.deepEqual(errors, []);
      await p.close();
      console.log(`PASS ${colorScheme}: previews of a name and a card, context, refused words, and its saved chat`);
    }
    console.log('ALL PASS');
  } finally {
    fs.rmSync(fixture, { force: true });
    await browser.close();
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
