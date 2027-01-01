// A reply streaming in draws only what can still change. However it arrives, it must end up
// (and look, at every step) exactly as if it were drawn whole.
// Another run: LUNA_STREAM_SEED=7 LUNA_STREAM_REPLIES=2000 node chat-stream.js
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const fixture = path.join(ui, '__chat-stream.html');
const seed = Number(process.env.LUNA_STREAM_SEED || 1), replies = Number(process.env.LUNA_STREAM_REPLIES || 300);
(async () => {
  const browser = await chromium.launch();
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    fs.writeFileSync(fixture, fs.readFileSync(path.join(ui, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
      () => `<script>window.__LUNA_MODE='chat';window.__MOCK={items:[]};${mock}</script><script src="chat.js"></script>`));
    const p = await browser.newPage({ reducedMotion: 'reduce', viewport: { width: 540, height: 820 } });
    const errors = [];
    p.on('pageerror', (e) => errors.push(e.message));
    await p.goto(pathToFileURL(fixture).href);
    await p.locator('#bubble.live').waitFor();

    const wrong = await p.evaluate(({ seed, replies }) => {
      let s = seed >>> 0;
      const rand = () => ((s = (Math.imul(s, 1664525) + 1013904223) >>> 0) / 2 ** 32);
      const parts = ['word ', 'more words', '\n', '\n\n', '\n\n\n', '\n \n', '**', '*', '_', '`', '``', '```', '```js\n', '```\n', '\n```\n\n',
        '- item\n', '1. one\n', '# Head\n', '| A | B |\n| --- | :-: |\n', '| 1 | 2 |\n', '[a](https://e.com/b)', '[', '](', '<b>', '&', '\\|'];
      const put = (id, text) => {
        window.__emit('chat', { kind: 'item', chat: null, item: { id, role: 'assistant', text } });
        return document.querySelector(`#messages [data-id="${id}"]`).innerHTML;
      };
      let id = 0;
      for (let n = 0; n < replies; n++) {
        const streaming = ++id;
        let text = '';
        for (let i = 0; i < 25; i++) {
          // (now and then it's replaced by something else, as when a message is put right)
          text = rand() < 0.03 ? parts[Math.floor(rand() * parts.length)] : text + parts[Math.floor(rand() * parts.length)];
          const got = put(streaming, text), whole = put(++id, text);
          document.querySelector(`#messages [data-id="${id}"]`).remove();
          if (got !== whole) return { text, got, whole };
        }
      }
      return null;
    }, { seed, replies });
    assert.equal(wrong, null, JSON.stringify(wrong, null, 1));
    console.log(`PASS ${replies} random replies (seed ${seed}) stream in exactly as they'd be drawn whole`);

    // What's settled stays the same element, and the work for a new word doesn't grow with the reply.
    const long = await p.evaluate(() => {
      const row = () => document.querySelector('#messages [data-id="900000"]');
      const put = (text) => window.__emit('chat', { kind: 'item', chat: null, item: { id: 900000, role: 'assistant', text } });
      let text = 'First **paragraph**.\n\n';
      put(text);
      const first = row().firstChild;
      for (let i = 0; i < 2000; i++) text += `Paragraph ${i} with \`code\`.\n\n`;
      put(text + 'The ');
      let parsed = 0;
      const html = Object.getOwnPropertyDescriptor(Element.prototype, 'innerHTML');
      Object.defineProperty(HTMLTemplateElement.prototype, 'innerHTML', { ...html, set(v) { parsed += v.length; html.set.call(this, v); }, configurable: true });
      put(text + 'The end.');
      delete HTMLTemplateElement.prototype.innerHTML;
      return { same: row().firstChild === first, parsed, last: row().lastChild.textContent };
    });
    assert.equal(long.same, true);
    assert.equal(long.last, 'The end.');
    assert.ok(long.parsed < 200, `only the last paragraph is read again, not ${long.parsed} characters`);
    assert.deepEqual(errors, []);
    console.log('PASS a long reply costs no more per word than a short one');
    console.log('ALL PASS');
  } finally {
    await browser.close();
    fs.rmSync(fixture, { force: true });
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
