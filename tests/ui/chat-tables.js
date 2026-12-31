// Markdown tables in restored and streaming replies, at the actual Chat pane width.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const fixture = path.join(ui, '__chat-tables.html');
const selection = { project: 'D:/Project', worktree: 'D:/Project', agent: 'pi', conversation: 'tables.jsonl', fork: false };
const saved = [
  'Intro with A | B in the sentence.', '',
  '| Step | Status |', '| --- | :---: |',
  '| **Build** | Done |', '| Test \\| check | `<img src=x>` |',
  `| A long instruction that should wrap | ${'VeryLongUnbrokenWord'.repeat(4)} |`,
  '| <img src=x onerror=alert(1)> | Plain text |', '',
  '| Not a table | Still text |', '| --- |', '',
  '```text', '| Code | Header |', '| --- | --- |', '```', '',
  'After the table.',
].join('\n');
const columns = Array.from({ length: 8 }, (_, i) => `Column ${i + 1}`);
const wide = [columns.join(' | '), columns.map(() => '---').join(' | '), columns.map(() => 'Some words').join(' | ')].join('\n');
(async () => {
  const browser = await chromium.launch({ ignoreDefaultArgs: ['--hide-scrollbars'] });
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const setup = `<script>
      const selection = ${JSON.stringify(selection)};
      window.__MOCK = {handle(cmd) {
        if (cmd === 'get_settings') return { chatWidth: 620, chatHeight: 600, customAgents: [], extraProjects: [] };
        if (cmd === 'get_snapshot') return { chat:1, selection, running:true, items:[${JSON.stringify({ id: 1, role: 'assistant', text: saved, meta: { history: true } })}] };
      }};
      window.__LUNA_ANCHOR = {side:'above',tail:150,room:700}; window.__LUNA_MODE = 'chat';
      ${mock}
    </script><script src="chat.js"></script>`;
    fs.writeFileSync(fixture, fs.readFileSync(path.join(ui, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>', () => setup));
    const page = await browser.newPage({ viewport: { width: 325, height: 780 }, reducedMotion: 'reduce' });
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await page.goto(pathToFileURL(fixture).href);
    const messages = page.locator('#messages');
    const restored = messages.locator('.assistant').filter({ hasText: 'Intro with A | B' });
    await restored.waitFor();
    assert.equal(await restored.getByRole('table').count(), 1, 'separator mismatch and fenced code do not create tables');
    assert.deepEqual(await restored.getByRole('columnheader').allTextContents(), ['Step', 'Status']);
    assert.equal(await restored.locator('td b').textContent(), 'Build');
    assert.equal(await restored.getByText('Test | check', { exact: true }).count(), 1);
    assert.equal(await restored.locator('td code').textContent(), '<img src=x>');
    assert.equal(await restored.locator('img').count(), 0);
    assert.equal(await restored.locator('pre code').textContent(), '| Code | Header |\n| --- | --- |');
    assert.equal(await restored.locator('th').last().evaluate((n) => getComputedStyle(n).textAlign), 'center');
    const normal = restored.locator('.reply-table');
    const measure = (locator) => locator.evaluate((n) => ({ width: n.clientWidth, scroll: n.scrollWidth }));
    const narrow = await measure(normal);
    assert.equal(narrow.width, narrow.scroll, 'two columns fit a narrow pane');
    const out = path.join(__dirname, 'out');
    fs.mkdirSync(out, { recursive: true });
    await normal.screenshot({ path: path.join(out, 'chat-table-narrow.png') });
    await page.setViewportSize({ width: 700, height: 780 });
    await page.waitForFunction((width) => document.querySelector('.reply-table').clientWidth > width, narrow.width);
    await normal.screenshot({ path: path.join(out, 'chat-table-wide.png') });
    await page.setViewportSize({ width: 325, height: 780 });
    await page.waitForFunction((width) => document.querySelector('.reply-table').clientWidth === width, narrow.width);

    const emit = (text) => page.evaluate((text) => window.__emit('chat', { kind: 'item', chat: 1,
      item: { id: 2, role: 'assistant', text, meta: {} } }), text);
    await emit('Streaming introduction.\n\nColumn 1 | Column 2');
    const live = messages.locator('.assistant').filter({ hasText: 'Streaming introduction.' });
    await live.getByText('Column 1 | Column 2', { exact: true }).waitFor();
    const intro = await live.getByText('Streaming introduction.', { exact: true }).elementHandle();
    await emit(`Streaming introduction.\n\n${wide}`);
    await live.getByRole('columnheader', { name: 'Column 8' }).waitFor();
    assert(await intro.evaluate((n) => n.isConnected), 'streaming leaves earlier paragraphs in place');
    const overflow = live.locator('.reply-table');
    const big = await measure(overflow);
    assert(big.scroll > big.width, 'wide tables scroll locally');
    assert.equal((await measure(messages)).scroll, (await measure(messages)).width, 'the transcript never scrolls sideways');
    await overflow.focus();
    await page.keyboard.press('ArrowRight');
    await page.waitForFunction(() => document.activeElement?.classList.contains('reply-table') && document.activeElement.scrollLeft > 0);
    await emit(`Streaming introduction.\n\n${wide}\n\n- A regular list item after the table`);
    await live.getByRole('listitem').waitFor();
    assert.equal(await live.locator('tbody tr').count(), 1);
    assert.deepEqual(errors, []);
    console.log('ALL PASS');
  } finally {
    fs.rmSync(fixture, { force: true });
    await browser.close();
  }
})().catch((error) => { console.error(error); process.exitCode = 1; });
