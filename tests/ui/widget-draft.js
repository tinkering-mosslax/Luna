// Real Chat/New Widget UI; mock agent, workspace host, and preview page.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const workspace = require('./fixtures/customize.cjs');
const ui = path.join(__dirname, '../../ui');
const out = path.join(__dirname, 'out');
fs.mkdirSync(out, { recursive: true });
const fixture = path.join(ui, '__widget-draft.html');

(async () => {
  const browser = await chromium.launch();
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const setup = `
      window.__LUNA_MODE='chat';window.__LUNA_ANCHOR={side:location.search.includes('below')?'below':'above',tail:210,room:720};
      const host = ${workspace.toString()};
      const prefs = { maxShortcuts: 6, widgetWorkspaces: 'D:/Luna/workspaces', chatWidth: 360, chatHeight: 430,
        shortcuts: [{ name: 'YouTube Music', kind: 'youtube-music', target: 'https://music.youtube.com/' }] };
      const roster = window.__roster = [
        { id:'pi',name:'Pi',available:true }, {id:'claude',name:'Claude Code',available:true},
        {id:'custom:codex',name:'Codex',available:false,conversations:true,commands:true},
        {id:'custom:gemini',name:'Gemini CLI',available:true}, {id:'custom:test',name:'My Agent',available:true}];
      window.__draftReply = text => text === 'Make a reading widget' ? {
        lines: ['New Widget Page: Reading (2 files)'], preview: 'http://luna-kind.localhost/_draft/test/',
        asks:true, network:['api.example.org'], patch:{ target:'D:/Reading.json', kind:'draft-page', opens:'https://example.org' }
      } : null;
      window.__MOCK={handle(c,a){
        if (c === 'select' && a.selection?.worktree?.startsWith(prefs.widgetWorkspaces) && window.__failWidgetSelection) {
          window.__failWidgetSelection = false;
          throw new Error('Synthetic widget selection failure');
        }
        if (c === 'widget_workspace' && a.scope && window.__holdWorkspace) return new Promise(resolve => {
          window.__releaseWorkspace = () => { window.__holdWorkspace = false; resolve(host(c,a,prefs)); };
        });
        if (c === 'widget_drafts' && window.__holdDrafts) return new Promise(resolve => {
          window.__releaseDrafts = () => { window.__holdDrafts = false; resolve(host(c,a,prefs)); };
        });
        const result = host(c,a,prefs);
        if (c === 'list_conversations' && a.cwd?.startsWith(prefs.widgetWorkspaces) && window.__holdHistory && ++window.__historyReads > 1) {
          return new Promise(resolve => window.__heldHistory.push(() => resolve(result || [])));
        }
        if (result !== undefined) return result;
        if(c==='get_agents') return structuredClone(roster);
        if(c==='get_settings') return { ...prefs, archivedShortcuts: [] };
        if(c==='save_settings'){Object.assign(prefs,a.settings);return null;}
        if(c==='list_kinds') return {kinds:[],folder:'D:/Local kinds',keepIn:'D:/Mock data'};
        if(c==='get_snapshot') return {chat:1,selection:{project:'Home',worktree:'Home',agent:'pi',conversation:''},items:[]};
        if(c==='select') {
          const snapshot = {chat:1,selection:a.selection,items:[]};
          if (window.__holdOrdinary) return new Promise(resolve => {
            window.__releaseOrdinary = () => { window.__holdOrdinary = false; resolve(snapshot); };
          });
          return snapshot;
        }
        if(c==='widget_info') { const s=prefs.shortcuts[a.index];
          return {...s, widget: s.kind === 'youtube-music'
            ? {kind:'kind', id:s.kind, url:'about:blank'}
            : {kind:'launchCard', id:s.kind, destination:s.target, actionLabel:'Open'}}; }
      }};${mock}`;
    const source = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    fs.writeFileSync(fixture, source.replace('<script src="chat.js"></script>', () => `<script>${setup}</script><script src="chat.js"></script>`));
    for (const [colorScheme, side, reducedMotion] of [['dark', 'above', 'no-preference'], ['light', 'below', 'reduce']]) {
      const p = await browser.newPage({ colorScheme, reducedMotion, viewport: { width: 540, height: 800 } });
      const errors = [];
      p.on('pageerror', e => { errors.push(e.message); console.error(e); });
      p.setDefaultTimeout(6000);
      await p.route('http://luna-kind.localhost/_draft/test/', r => r.fulfill({ contentType: 'text/html', body: '<h1>Reading Preview</h1>' }));
      await p.goto(pathToFileURL(fixture).href + '?' + side);
      const show = mode => p.evaluate(mode => window.__emit('bubble-show', { mode }), mode);
      const input = p.locator('#input'), chip = p.locator('#context-summary'), panel = p.locator('#widget-draft');
      const use = (name) => p.getByRole('button', { name, exact: true });
      await input.fill('Ordinary unsent text');
      await show('widget-draft');
      await panel.waitFor();
      assert.equal(await panel.locator('.widget-tool-list > button').first().getAttribute('id'), 'open-draft-chats');
      assert.equal(await p.evaluate(() => document.activeElement?.id), 'draft-title', 'opening + does not preselect an action');
      await p.keyboard.press('Tab');
      assert.equal(await p.evaluate(() => document.activeElement?.id), 'open-draft-chats', 'the first action still takes keyboard focus');
      await panel.getByRole('button', { name: /^New Widget/ }).click();
      const name = panel.getByRole('textbox', { name: 'Bubble name' });
      await p.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Bubble name');
      assert(await use('Continue').isDisabled());
      await name.fill('Errand list');
      await p.locator('#draft-back').click();
      await use('Add Website…').click();
      await p.getByRole('textbox', { name: 'Website address' }).fill('example.org');
      await use('Customize').click();
      const quickAdd = p.locator('#widget-review.simple-add');
      await quickAdd.waitFor();
      await p.getByText('What should this website widget do?', { exact: true }).waitFor();
      assert.deepEqual(await quickAdd.locator('button').allTextContents(), ['Reset Draft', 'Add Widget']);
      await use('Reset Draft').click();
      await p.locator('#composer-note', { hasText: 'Draft reset. Your chat is still here.' }).waitFor();
      assert(!await quickAdd.getByText(/example\.org/).count());
      assert.equal(await p.getByText('Ready to Add', { exact: true }).count(), 0);
      await p.locator('#widget-review').screenshot({ path: path.join(out, `widget-add-inline-${colorScheme}.png`) });
      assert.equal(await input.inputValue(), '');
      await chip.getByText(/example\.org/).waitFor();
      await p.locator('#chat-context', { hasText: /^Context: 25%$/ }).waitFor();
      await p.locator('#chat-model', { hasText: /^Model: Example Model$/ }).waitFor();
      await chip.click();
      const pills = p.locator('#sel-agent');
      assert.deepEqual(await pills.getByRole('radio').allTextContents(), ['Pi', 'Claude Code', 'Codex', 'Gemini CLI', 'My Agent']);
      // the chosen agent looks as it does in Chat; only one not found is unavailable
      assert.deepEqual(await pills.locator('[aria-disabled=true]').allTextContents(), ['Codex']);
      // (read in one step: the list may redraw between finding a pill and measuring it)
      assert.equal(await p.evaluate(() => getComputedStyle(document.querySelector('#sel-agent [aria-checked=true]')).opacity), '1');
      // the chosen agent shows at once, even while Luna takes a moment to switch to it
      await p.evaluate(() => { window.__slowSelect = 900; });
      await pills.getByRole('radio', { name:'Claude Code' }).click();
      await p.waitForFunction(() => document.querySelector('#sel-agent [aria-checked=true]')?.textContent === 'Claude Code'
        && document.querySelector('#summary-text').textContent.endsWith('Claude'), null, { timeout: 300 });
      assert.equal(await p.locator('#summary-text b').textContent(), 'example.org', 'the widget, bright, comes first');
      await p.waitForFunction(() => window.__customize && Object.values(window.__customize.chats).some((c) => c.selection.agent === 'claude'));
      await p.evaluate(() => { window.__slowSelect = 0; });
      await p.evaluate(() => {
        window.__roster.splice(3, 1, { id: 'custom:new', name: 'New Agent', available: true });
        window.__TAURI__.core.invoke('get_settings').then(s => window.__emit('settings-changed', { ...s, customAgents: [{ id:'new' }] }));
      });
      await pills.getByRole('radio', { name: 'New Agent' }).waitFor();
      assert.equal(await pills.getByRole('radio', { name: 'Gemini CLI' }).count(), 0);
      await pills.getByRole('radio', { name: 'Pi' }).click();
      await p.waitForFunction(() => document.querySelector('#sel-agent [aria-checked=true]')?.textContent === 'Pi');
      await p.locator('#btn-picker-close').click();
      await p.waitForFunction(() => document.activeElement?.id === 'input');
      // its agent only writes a draft, so there are no commands to offer
      assert.equal(await input.getAttribute('placeholder'), 'Describe your widget');
      await input.fill('/');
      await p.waitForTimeout(150);
      assert(await p.locator('#cmd-list').isHidden());
      const send = async (text) => { await input.fill(text); await input.press('Enter'); };
      await send('Plan the card');
      // Back starts clean; the conversation just used moves into Chats.
      await p.locator('#btn-back').click();
      await panel.waitFor();
      await p.locator('#create-widget').click();
      await name.fill('Name only');
      await use('Continue').click();
      await p.getByText('What should this widget help you do?', { exact: true }).waitFor();
      await p.locator('#btn-back').click();
      await panel.waitFor();
      const page = p.locator('#draft-chat-list');
      const openChatsTab = p.locator('#open-draft-chats');
      assert(await openChatsTab.evaluate((row) => row.parentElement.firstElementChild === row));
      assert(!await page.isVisible());
      await p.evaluate(() => {
        window.__holdDrafts = true;
        window.__chatEntries = 0;
        const start = document.startViewTransition.bind(document);
        window.__startPageChange = start;
        document.startViewTransition = (update) => start(async () => {
          await update();
          if (!document.getElementById('draft-chats').hidden) window.__chatEntries++;
        });
      });
      await openChatsTab.click();
      await p.waitForFunction(() => typeof window.__releaseDrafts === 'function');
      assert(await openChatsTab.isVisible(), 'the existing menu stays visible while history loads');
      assert(!await page.isVisible(), 'there is no empty intermediate page');
      await p.evaluate(() => window.__releaseDrafts());
      await page.getByText(/Draft: example\.org/).waitFor();
      assert.equal(await page.getByText(/Name only/i).count(), 0, 'naming alone is not saved as a chat');
      if (reducedMotion !== 'reduce') await p.waitForFunction(() => window.__chatEntries === 1);
      assert.equal(await p.evaluate(() => window.__chatEntries), reducedMotion === 'reduce' ? 0 : 1,
        'Chats opens as one page change, already filled');
      await p.evaluate(() => { document.startViewTransition = window.__startPageChange; });
      assert(!await p.locator('#create-widget').isVisible());
      await p.locator('#draft-back').click();
      await p.locator('#create-widget').click();
      await name.fill('Errand list');
      await use('Continue').click();
      await chip.getByText(/Errand List/).waitFor();
      await send('Errand plan');
      await chip.click();
      const chats = p.locator('#widget-chats');
      await p.locator('#sel-agent').waitFor();
      assert(!await p.locator('#widget-chats-box').isVisible(), 'unfinished chats only appear in + → Chats');
      assert(!await p.locator('#open-chats').isVisible());
      await p.locator('#btn-picker-close').click();
      await p.locator('#btn-back').click();
      await panel.waitFor();
      if (!await openChatsTab.isVisible()) await p.locator('#draft-back').click();
      await openChatsTab.click();
      await page.locator('li').nth(1).waitFor();
      const made = await page.locator('small').allTextContents();
      assert(made.some(t => t.startsWith('Draft: example.org')) && made.some(t => t.startsWith('Draft: Errand List')), made);
      await page.locator('li', { hasText: 'Draft: example.org' }).locator('.open-chat-pick').click();
      await chip.getByText(/example\.org/).waitFor();
      await p.getByText('Plan the card', { exact: true }).waitFor();
      await send('Make a reading widget');
      const review = p.getByRole('region', { name: 'Widget Draft' });
      await review.getByText('Contact api.example.org').waitFor();
      assert(!await review.evaluate(el => el.classList.contains('simple-add')), 'permission changes remain visible');
      await use('Preview').click();
      const frame = p.locator('#widget-preview iframe');
      assert.equal(await frame.getAttribute('sandbox'), 'allow-scripts');
      await p.frameLocator('#widget-preview iframe').getByRole('heading', { name: 'Reading Preview' }).waitFor();
      assert.deepEqual(await p.evaluate(() => window.__calls.filter(([c]) => c === 'widget_draft_keep')), []);
      await use('Back to Chat').click();
      await use('Discard').click();
      await use('Discard Draft').click();
      await use('Add Widget').waitFor();
      await p.locator('#btn-new').click();
      await p.getByText('Make a reading widget', { exact: true }).waitFor({ state: 'hidden' });
      await p.locator('#btn-back').click();
      await openChatsTab.click();
      await page.locator('li', { hasText: 'Draft: example.org' }).locator('.open-chat-pick').click();
      await p.getByText('Make a reading widget', { exact: true }).waitFor();
      await send('Make a reading widget');
      await use('Allow and Add').click();
      await p.waitForFunction(() => window.__calls.some(([c, a]) => c === 'widget_draft_keep' && a.allow));
      // added: its chats left New Widget's list for the widget's own
      await p.waitForFunction(() => window.__calls.some(([c]) => c === 'back_to_menu'));
      await show('widget-draft');
      await openChatsTab.click();
      await p.locator('#draft-title', { hasText: /^Chats$/ }).waitFor();
      await page.locator('li').first().waitFor();
      assert.deepEqual((await page.locator('small').allTextContents()).map(t => t.split(' · ')[0]), ['Draft: Errand List']);
      await p.locator('#glass').screenshot({ path: path.join(out, `new-widget-chats-${colorScheme}.png`) });
      await page.locator('.open-chat-pick').first().click();
      await chip.getByText(/Errand List/).waitFor();
      await p.getByText('Errand plan', { exact: true }).waitFor();
      await p.locator('#btn-back').click();
      await p.locator('#draft-title', { hasText: /^New Widget$/ }).waitFor();
      await openChatsTab.click();
      await p.locator('#draft-title', { hasText: /^Chats$/ }).waitFor();
      assert(!await p.locator('#create-widget').isVisible());
      await page.getByRole('button', { name: /^Delete chat:/ }).first().click();
      await page.getByRole('button', { name: 'Keep', exact: true }).click();
      await page.getByRole('button', { name: /^Delete chat:/ }).first().click();
      await page.getByRole('button', { name: 'Delete Chat', exact: true }).click();
      await p.getByText('No unfinished widget chats yet.').waitFor();
      await p.locator('#draft-back').click();
      await openChatsTab.waitFor();
      await show('widget:1:settings');
      await p.evaluate(() => { window.__holdWorkspace = true; window.__releaseWorkspace = null; });
      const historyRow = use('Chats');
      await historyRow.click();
      await p.waitForFunction(() => typeof window.__releaseWorkspace === 'function');
      assert.equal(await historyRow.getAttribute('aria-busy'), 'true');
      assert.equal(await historyRow.locator('small').textContent(), 'Browse saved chats');
      assert(await historyRow.isVisible());
      await p.evaluate(() => {
        window.__holdHistory = true;
        window.__historyReads = 0; // allow the selection's own metadata lookup
        window.__heldHistory = [];
        window.__releaseWorkspace();
      });
      await p.waitForFunction(() => window.__heldHistory.length > 0);
      assert(await historyRow.isVisible(), 'Settings is still visible while the saved chats load');
      assert.equal(await p.locator('#context').evaluate(el => el.classList.contains('open')), false,
        'no half-built picker can appear before history arrives');
      await p.evaluate(() => {
        window.__holdHistory = false;
        for (const finish of window.__heldHistory.splice(0)) finish();
      });
      await chip.getByText(/example\.org/).waitFor();
      await p.locator('#widget-chats-title', { hasText: /^Chats$/ }).waitFor();
      await chats.locator('li').first().waitFor();
      assert.equal(await chats.locator('li').count(), 1);

      // Back from Settings → Chats must not reveal a blank composer or blank
      // panel, even if the backend has not yet restored ordinary Chat.
      // Every page change is one View Transition, captured from a complete page
      // and ending on a complete page: nothing is changed before or after it.
      await p.evaluate(() => {
        if (window.__pageChanges) return;
        window.__pageChanges = [];
        const start = document.startViewTransition.bind(document);
        const page = () => ({
          list: document.getElementById('context').classList.contains('open')
            ? document.getElementById('widget-chats').children.length : -1,
          settings: !document.getElementById('widget').hidden && !document.getElementById('widget-prefs').hidden,
          transcript: getComputedStyle(document.getElementById('content')).visibility === 'visible'
            && !document.getElementById('context').classList.contains('open') && document.getElementById('widget').hidden,
        });
        document.startViewTransition = (update) => {
          const record = { before: page() };
          window.__pageChanges.push(record);
          return start(async () => { await update(); record.after = page(); });
        };
      });
      const pageChanges = () => p.evaluate(() => window.__pageChanges.length);
      const lastChange = () => p.evaluate(() => window.__pageChanges.at(-1));
      const back = p.locator('#btn-picker-close');
      const backFromList = async (to) => {
        const before = await pageChanges();
        const rows = await chats.locator('li').count();
        if (reducedMotion === 'reduce') await p.keyboard.press('Escape');
        else await back.click();
        await p.waitForFunction(() => !document.getElementById('context').classList.contains('open'));
        if (reducedMotion === 'reduce') {
          assert.equal(await pageChanges(), before, 'Reduced Motion swaps without a crossfade');
          return;
        }
        await p.waitForFunction(n => window.__pageChanges.length > n && window.__pageChanges.at(-1).after, before);
        assert.equal(await pageChanges(), before + 1, 'one page change, not a fade and a second reveal');
        const change = await lastChange();
        assert.deepEqual(change.before, { list: rows, settings: false, transcript: false }, 'the old page is the full list');
        assert.equal(change.after.list, -1);
        assert(change.after[to], `Back ends on the complete ${to} page`);
      };
      const openList = async (open) => {
        const before = await pageChanges();
        await open();
        await chats.locator('li').first().waitFor();
        if (reducedMotion === 'reduce') return assert.equal(await pageChanges(), before);
        await p.waitForFunction(n => window.__pageChanges.length > n && window.__pageChanges.at(-1).after, before);
        const change = await lastChange();
        assert(change.after.list > 0, 'Chats appears with its rows already there');
        assert.equal(change.before.list, -1);
      };
      await p.evaluate(() => { window.__holdOrdinary = true; });
      await backFromList('settings');
      await p.waitForFunction(() => typeof window.__releaseOrdinary === 'function');
      assert(await p.locator('#widget-title', { hasText: 'Widget Settings' }).isVisible());
      assert.equal(await p.locator('#widget').evaluate(el => getComputedStyle(el).opacity), '1');
      assert.equal(await p.locator('#context').evaluate(el => el.classList.contains('open')), false);
      assert.equal(await p.locator('#content').evaluate(el => getComputedStyle(el).visibility), 'hidden');
      await p.evaluate(() => window.__releaseOrdinary());
      await p.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Chats');

      // The same picker opened from an actual chat still goes back to its transcript.
      await openList(() => use('Chats').click());
      await chats.locator('.open-chat-pick').first().click();
      const savedMessage = p.locator('#messages').getByText('Make a reading widget', { exact: true }).first();
      await savedMessage.waitFor();
      await p.evaluate(() => {
        window.__holdHistory = true;
        window.__historyReads = 1; // the header doesn't need to change selection
      });
      await chip.click();
      await p.waitForFunction(() => window.__heldHistory.length > 0);
      assert(await savedMessage.isVisible(), 'the transcript stays visible while the list loads');
      assert.equal(await chip.getAttribute('aria-expanded'), 'false');
      await openList(() => p.evaluate(() => {
        window.__holdHistory = false;
        for (const finish of window.__heldHistory.splice(0)) finish();
      }));
      await backFromList('transcript');
      await savedMessage.waitFor();
      assert.equal(await p.evaluate(() => document.activeElement?.id), 'input');
      await p.evaluate(() => {
        window.__holdHistory = true;
        window.__historyReads = 1;
      });
      await chip.click();
      await p.waitForFunction(() => window.__heldHistory.length > 0);
      await show('chat');
      await p.waitForFunction(() => !document.getElementById('bubble').classList.contains('widget-chat'));
      await input.waitFor();
      await p.evaluate(async () => {
        window.__holdHistory = false;
        for (const finish of window.__heldHistory.splice(0)) finish();
        await new Promise(requestAnimationFrame);
      });
      assert.equal(await chip.getAttribute('aria-expanded'), 'false', 'late widget history cannot open over Main Chat');
      await chip.click();
      assert(!await p.locator('#widget-chats-box').isVisible(), 'widget history never remains in Main Chat’s picker');
      assert.equal(await chats.locator('li').count(), 0, 'the hidden picker contains no stale widget rows');
      await p.locator('#btn-picker-close').click();
      assert.equal(await input.inputValue(), 'Ordinary unsent text');
      assert.equal(await p.getByText('Make a reading widget', { exact: true }).count(), 0);
      await show('widget:0:settings');
      await p.evaluate(() => { window.__failWidgetSelection = true; });
      await use('New Chat').click();
      await p.waitForFunction(() => !window.__failWidgetSelection);
      await p.locator('#widget-prefs').getByRole('button', { name: 'New Chat', exact: true }).waitFor();
      assert(!await input.isVisible(), 'a failed workspace switch returns to Settings, not ordinary Chat under a widget title');
      await show('chat');
      await input.waitFor();
      assert.equal(await input.inputValue(), 'Ordinary unsent text');
      await show('widget:0:settings');
      await p.evaluate(() => { window.__holdWorkspace = true; window.__releaseWorkspace = null; });
      const openCalls = () => p.evaluate(() => window.__calls.filter(([cmd, a]) => cmd === 'widget_workspace' && a.scope).length);
      const before = await openCalls();
      await use('New Chat').click();
      await p.getByText('Opening Chat…', { exact: true }).waitFor();
      await use('New Chat').click();
      assert.equal(await openCalls(), before + 1, 'a slow open must not start two chats');
      await p.evaluate(() => window.__releaseWorkspace());
      await p.locator('#summary-text').getByText(/YouTube Music/).waitFor();
      assert.equal(await p.getByText('Make a reading widget', { exact: true }).count(), 0);
      await send('First music chat');
      await input.fill('Half typed');
      await p.locator('#btn-back').click();
      await use('New Chat').waitFor();
      await p.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'New Chat');
      await show('chat');
      await input.waitFor();
      assert.equal(await input.inputValue(), 'Ordinary unsent text');
      await show('widget:0:settings');
      await use('New Chat').click();
      await p.locator('#summary-text').getByText(/YouTube Music/).waitFor();
      assert.equal(await input.inputValue(), '', 'New Chat clears the unsent draft');
      assert.equal(await p.getByText('First music chat', { exact: true }).count(), 0, 'a fresh chat each time');
      await send('Second music chat');
      const [first, second] = await p.evaluate(() => ['First music chat', 'Second music chat'].map(text =>
        Object.values(window.__customize.chats).find(c => c.items.some(i => i.text === text)).selection.conversation));
      const pickMusicChat = async (title, message) => {
        await chip.click();
        await chats.locator(`li[data-key$=${JSON.stringify(`${JSON.stringify(title)}]`)}] .open-chat-pick`).click();
        await p.locator('#messages').getByText(message, { exact: true }).waitFor();
      };
      await input.fill('Second draft\nwith a second line');
      await pickMusicChat(first, 'First music chat');
      assert.equal(await input.inputValue(), 'Half typed', 'the first chat keeps only its own draft');
      await pickMusicChat(second, 'Second music chat');
      assert.equal(await input.inputValue(), 'Second draft\nwith a second line', 'the second draft is restored independently');
      await chip.click();
      const firstRow = chats.locator('li').filter({ hasText: first });
      const secondRow = chats.locator('li').filter({ hasText: second });
      const survivingRow = await secondRow.elementHandle();
      await firstRow.getByRole('button', { name: /^Delete chat:/ }).click();
      const deleted = await firstRow.elementHandle();
      await p.evaluate(() => {
        window.__widgetExit = null;
        const animate = Element.prototype.animate;
        Element.prototype.animate = function (frames, options) {
          const motion = animate.call(this, frames, options);
          if (this.matches('#widget-chats li') && frames.at(-1)?.height === '0px') {
            window.__widgetExit = motion;
            motion.pause();
          }
          return motion;
        };
      });
      await p.getByRole('button', { name: 'Delete Chat', exact: true }).click();
      if (reducedMotion !== 'reduce') {
        await p.waitForFunction(() => !!window.__widgetExit);
        assert(await deleted.evaluate(row => {
          const motion = window.__widgetExit;
          motion.currentTime = 0;
          const height = row.offsetHeight;
          motion.currentTime = 90;
          const opacity = parseFloat(getComputedStyle(row).opacity);
          const folding = row.offsetHeight > 0 && row.offsetHeight < height && opacity > 0 && opacity < 1;
          motion.finish();
          return folding;
        }), 'widget chat fades and folds at the same time');
      }
      await firstRow.waitFor({ state: 'detached' });
      if (reducedMotion === 'reduce') assert(await p.evaluate(() => !window.__widgetExit));
      assert(await survivingRow.evaluate(row => row.isConnected), 'removal must not rebuild surviving rows');
      assert(await secondRow.locator('.open-chat-pick').evaluate(el => el === document.activeElement), 'surviving chat takes keyboard focus');
      await p.locator('#btn-picker-close').click();
      await p.locator('#btn-back').click();
      await p.locator('#widget-prefs').getByRole('button', { name: 'New Chat', exact: true }).waitFor();
      assert.deepEqual(errors, []);
      await p.close();
      console.log('PASS', colorScheme, side, 'connected roster, real Chat surface, draft review and workspace separation');
    }
    console.log('ALL PASS');
  } finally {
    fs.rmSync(fixture, { force: true });
    await browser.close();
  }
})().catch(e => { console.error(e); process.exitCode = 1; });
