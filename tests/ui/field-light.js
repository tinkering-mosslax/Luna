// Focus lights the places you type without changing the existing controls.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const out = path.join(__dirname, 'out');
const fixture = path.join(ui, '__field-light.html');

(async () => {
  const browser = await chromium.launch();
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const setup = `window.__LUNA_MODE='chat';window.__LUNA_ANCHOR={side:'above',tail:220,room:780};${mock}`;
    const source = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    fs.writeFileSync(fixture, source.replace('<script src="chat.js"></script>', () => `<script>${setup}</script><script src="chat.js"></script>`));
    fs.mkdirSync(out, { recursive: true });
    for (const colorScheme of ['dark', 'light']) {
      const page = await browser.newPage({ colorScheme, viewport: { width: 440, height: 880 } });
      const errors = [];
      page.on('pageerror', e => errors.push(e.message));
      await page.goto(pathToFileURL(fixture).href);
      const message = page.getByRole('textbox', { name: 'Message' });
      const composer = page.locator('.composer-box');
      const button = page.locator('#btn-send');
      const checkButtonCenter = async state => {
        const diff = await composer.evaluate(el => {
          const bounds = el.getBoundingClientRect();
          const btn = el.querySelector('#btn-send').getBoundingClientRect();
          const svg = el.querySelector('#btn-send svg');
          const icon = svg.getBoundingClientRect();
          const art = svg.querySelector('path, rect').getBBox();
          return {
            vertical: btn.top + btn.height / 2 - (bounds.top + bounds.height / 2),
            iconX: icon.left + icon.width / 2 - (btn.left + btn.width / 2),
            iconY: icon.top + icon.height / 2 - (btn.top + btn.height / 2),
            artX: art.x + art.width / 2 - 12,
            artY: art.y + art.height / 2 - 12,
          };
        });
        for (const [axis, delta] of Object.entries(diff)) {
          assert(Math.abs(delta) < 0.6, `${colorScheme}, ${state}: ${axis} is off by ${delta}px`);
        }
      };
      await message.waitFor({ state: 'visible' });
      await checkButtonCenter('idle');
      const appearance = locator => locator.evaluate(async el => {
        await Promise.allSettled(el.getAnimations().map(a => a.finished));
        const { boxShadow, backgroundColor, outlineStyle } = getComputedStyle(el);
        return { boxShadow, backgroundColor, outlineStyle };
      });
      await message.click();
      await message.fill('Today’s notes');
      const chatFocus = await appearance(composer);
      assert.match(chatFocus.boxShadow, /0px 0px 8px/);
      assert.equal(chatFocus.outlineStyle, 'none');
      await page.screenshot({ path: path.join(out, `focus-chat-${colorScheme}.png`) });
      await message.blur();
      assert.doesNotMatch((await appearance(composer)).boxShadow, /0px 0px 8px/);
      assert.equal(await message.inputValue(), 'Today’s notes');
      await checkButtonCenter('one line');
      await page.setViewportSize({ width: 340, height: 760 });
      await message.fill('First line\nSecond line\nThird line');
      assert(await message.evaluate(el => el.clientHeight > 50));
      await checkButtonCenter('three lines, narrow window');
      await page.screenshot({ path: path.join(out, `center-multiline-${colorScheme}.png`) });
      await message.fill('');
      await page.evaluate(() => window.__emit('chat', { kind: 'status', busy: true, selection: { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi', conversation: '' } }));
      assert.equal(await button.getAttribute('aria-label'), 'Stop');
      await checkButtonCenter('Stop');
      await page.evaluate(() => window.__emit('tauri://drag-drop', { paths: ['D:/Notes.txt'] }));
      await page.locator('#attachments').getByText('Notes.txt').waitFor();
      assert.equal(await button.getAttribute('aria-label'), 'Send');
      await checkButtonCenter('attachment-only Send');
      await page.setViewportSize({ width: 440, height: 880 });

      await page.emulateMedia({ reducedMotion: 'reduce' });
      await page.click('#context-summary');
      const agentName = page.locator('#new-agent-name');
      const command = page.locator('#new-agent-cmd');
      await agentName.click();
      assert.deepEqual(await appearance(agentName), chatFocus, 'Mouse focus has exactly the same rim, glow, and fill as Chat');
      await page.keyboard.type('Example agent');
      await page.screenshot({ path: path.join(out, `focus-chat-agents-${colorScheme}.png`) });
      await page.keyboard.press('Tab');
      assert.equal(await command.evaluate(el => el === document.activeElement), true);
      assert.deepEqual(await appearance(command), chatFocus, 'Keyboard focus uses the same single rim');
      assert.doesNotMatch((await appearance(agentName)).boxShadow, /0px 0px 8px/);
      assert(await command.evaluate(el => getComputedStyle(el).transitionDuration.split(',').every(s => parseFloat(s) < 0.001)));
      assert.equal(await agentName.inputValue(), 'Example agent');
      await page.emulateMedia({ forcedColors: 'active' });
      assert.equal((await appearance(command)).outlineStyle, 'solid');
      await page.click('#btn-picker-close');
      await message.focus();
      assert.equal((await appearance(composer)).outlineStyle, 'solid');
      assert.deepEqual(errors, []);
      await page.close();
      console.log(`PASS ${colorScheme}: shared focus in the Chat composer and agent setup, keyboard and accessibility modes, and centered Send/Stop in each state`);
    }
    console.log('ALL PASS');
  } finally {
    await browser.close();
    fs.rmSync(fixture, { force: true });
  }
})().catch(err => { console.error(err); process.exitCode = 1; });
