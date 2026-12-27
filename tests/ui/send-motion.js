// Sending a message moves the conversation as one: every row on screen glides up by the
// same distance, the new message rises with them from behind the composer and fades in,
// and nothing jumps, overshoots or scrolls past the end. Each frame is sampled. A long
// message (the composer shrinking back to one line) and the typing dots and a reply that
// follow are covered too, in both themes, and Reduced Motion moves nothing.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const fixture = path.join(ui, '__send-motion.html');

(async () => {
  // Headless Chromium normally hides scrollbars; keep its layout scrollbar so the
  // overflow test exercises the same width change as the Windows chat surface.
  const browser = await chromium.launch({ ignoreDefaultArgs: ['--hide-scrollbars'] });
  const results = [];
  const check = (ok, name, detail = '') => results.push(`${ok ? 'PASS' : 'FAIL'} ${name}${ok || !detail ? '' : ' :: ' + detail}`);
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const setup = `
      window.__LUNA_MODE='chat';window.__LUNA_ANCHOR={side:'above',tail:210,room:720};
      const sel = { project: 'F:/P', worktree: 'F:/P', agent: 'pi', conversation: 'c' };
      const items = Array.from({ length: 14 }, (_, i) => ({ id: i + 1, role: i % 2 ? 'assistant' : 'user',
        text: i % 2 ? 'A reply that takes a line or two of the glass to say what it says.' : 'A question ' + i }));
      let next = 100;
      window.__MOCK = { handle(c, a) {
        if (c === 'get_agents') return [{ id: 'pi', name: 'Pi', available: true }];
        if (c === 'get_projects') return { projects: [{ path: 'F:/P', name: 'P' }] };
        if (c === 'get_worktrees') return [{ path: 'F:/P', name: 'P' }];
        if (c === 'get_snapshot' || c === 'select') return { chat: 1, selection: sel, items, chats: [] };
        if (c === 'send_message') {
          const item = { id: next++, role: 'user', text: a.text };
          setTimeout(() => window.__emit('chat', { kind: 'item', chat: 1, item }), window.__echoDelay ?? 30);
          return null;
        }
      } };${mock}`;
    const source = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    fs.writeFileSync(fixture, source.replace('<script src="chat.js"></script>', () => `<script>${setup}</script><script src="chat.js"></script>`));

    for (const [colorScheme, reducedMotion] of [['dark', 'no-preference'], ['light', 'no-preference'], ['dark', 'reduce']]) {
      const p = await browser.newPage({ colorScheme, reducedMotion, viewport: { width: 540, height: 820 } });
      const errors = [];
      p.on('pageerror', e => errors.push(e.message));
      p.setDefaultTimeout(6000);
      await p.goto(pathToFileURL(fixture).href);
      await p.locator('#bubble.live #messages').getByText('A question 12').waitFor();
      await p.waitForTimeout(900); // (the bubble's own opening has finished)
      const input = p.locator('#input');
      const tag = `${colorScheme}${reducedMotion === 'reduce' ? ' reduced' : ''}`;

      // Sample every frame: each row's drawn top, the scroll position and its limit.
      const sample = (ms) => p.evaluate((ms) => new Promise(resolve => {
        const m = document.getElementById('messages'), frames = [], start = performance.now();
        const look = () => {
          const rows = [...m.children].map(r => ({ id: r.dataset.id || r.className, top: r.getBoundingClientRect().top,
            opacity: Number(getComputedStyle(r).opacity) }));
          frames.push({ t: performance.now() - start, rows, scrollTop: m.scrollTop, max: m.scrollHeight - m.clientHeight,
            box: m.getBoundingClientRect().bottom, boxTop: m.getBoundingClientRect().top,
            gliding: !!m.lastElementChild?.style.translate || m.getAnimations({ subtree: true }).some(a => a.id === 'row-fade') });
          if (performance.now() - start < ms) requestAnimationFrame(look); else resolve(frames);
        };
        look();
      }), ms);

      const judge = (name, frames, sentText) => {
        const problems = [];
        const ids = new Set(frames.flatMap(f => f.rows.map(r => r.id)));
        // the rows that were there before the send and stay inside the transcript (rows scrolled
        // above its top edge are hidden by it)
        const last = frames.at(-1);
        const stayed = [...ids].filter(id => frames[0].rows.some(r => r.id === id) && last.rows.some(r => r.id === id)
          && frames.every(f => { const r = f.rows.find(x => x.id === id); return !r || r.top + 4 >= f.boxTop; }));
        for (const id of stayed) {
          const path = frames.map(f => f.rows.find(r => r.id === id)?.top).filter(v => v != null);
          const total = Math.abs(path.at(-1) - path[0]);
          const times = frames.filter(f => f.rows.some(r => r.id === id)).map(f => f.t);
          let worst = 0;
          // a glide spreads the move over time: no single frame (one 60 Hz frame, or two
          // if the test machine dropped one) may carry nearly half of it
          for (let i = 1; i < path.length; i++) if (times[i] - times[i - 1] < 40) worst = Math.max(worst, Math.abs(path[i] - path[i - 1]));
          if (total > 8 && worst > total * 0.45) problems.push(`row ${id} jumps ${worst.toFixed(0)} of ${total.toFixed(0)} px in one frame`);
          const dir = Math.sign(path.at(-1) - path[0]);
          for (let i = 1; i < path.length; i++) if (Math.sign(path[i] - path[i - 1]) === -dir && Math.abs(path[i] - path[i - 1]) > 1) {
            problems.push(`row ${id} reverses`); break;
          }
        }
        for (const f of frames) if (f.scrollTop > f.max + 1) { problems.push('scrolls past the end'); break; }
        if (sentText) {
          const row = frames.map(f => f.rows.find(r => r.id !== undefined && !frames[0].rows.some(x => x.id === r.id))).find(Boolean);
          if (!row) problems.push('the sent message never appeared');
          else {
            const id = row.id, firstSeen = frames.find(f => f.rows.some(r => r.id === id));
            const seen = frames.filter(f => f.rows.some(r => r.id === id)).map(f => f.rows.find(r => r.id === id));
            if (seen[0].opacity > 0.5) problems.push(`appears at opacity ${seen[0].opacity.toFixed(2)}`);
            const times = frames.filter(f => f.rows.some(r => r.id === id)).map(f => f.t);
            let worst = 0;
            for (let i = 1; i < seen.length; i++) if (times[i] - times[i - 1] < 40) worst = Math.max(worst, Math.abs(seen[i].top - seen[i - 1].top));
            const total = Math.abs(seen.at(-1).top - seen[0].top);
            if (total > 8 && worst > total * 0.45) problems.push(`the message jumps ${worst.toFixed(0)} of ${total.toFixed(0)} px`);
            void firstSeen;
          }
        }
        check(!problems.length, `${tag}: ${name}`, problems.join('; '));
      };

      // 1. A short message.
      await input.fill('Short one');
      const short = sample(700);
      await input.press('Enter');
      const shortFrames = await short;
      if (reducedMotion === 'reduce') {
        check(!shortFrames.some(f => f.gliding), `${tag}: Reduced Motion skips the send glide and fade`);
      } else judge('a short message rises with the conversation', shortFrames, true);
      await p.waitForTimeout(400);

      // 2. A long message: the composer shrinks back to one line as it goes.
      await input.fill(Array.from({ length: 5 }, (_, i) => `Line ${i + 1} of a longer message`).join('\n'));
      await p.waitForTimeout(200);
      const tall = await input.evaluate(e => e.offsetHeight);
      const long = sample(800);
      await input.press('Enter');
      const longFrames = await long;
      if (reducedMotion !== 'reduce') {
        check(tall > 60, `${tag}: (the long message made the composer tall)`, String(tall));
        judge('a long message: the composer shrinks and the conversation glides', longFrames, true);
      }
      await p.waitForTimeout(400);

      // 3. The typing dots, then a reply, while following the end.
      const dots = sample(500);
      await p.evaluate(() => window.__emit('chat', { kind: 'status', chat: 1, busy: true, chats: [] }));
      const dotFrames = await dots;
      if (reducedMotion !== 'reduce') judge('the typing dots join without a jump', dotFrames, false);
      await p.waitForTimeout(300);
      // The three dots are always one colour (only their height moves); with Reduced Motion
      // they stand still (an infinite loop cut short would strobe).
      const look = await p.evaluate(() => new Promise(resolve => {
        const dots = [...document.querySelectorAll('#messages .typing i')], seen = new Set(), tones = new Set();
        let n = 0;
        const frame = () => {
          const styles = dots.map(d => getComputedStyle(d));
          seen.add(styles.map(s => s.opacity + '/' + s.transform).join());
          for (const s of styles) tones.add(s.opacity + ' ' + s.backgroundColor);
          if (++n < 40) requestAnimationFrame(frame);
          else resolve({ dots: dots.length, looks: seen.size, tones: [...tones], running: dots.some(d => d.getAnimations().length) });
        };
        requestAnimationFrame(frame);
      }));
      check(look.dots === 3 && look.tones.length === 1, `${tag}: the typing dots share one colour`, JSON.stringify(look));
      if (reducedMotion === 'reduce') {
        check(look.looks === 1 && !look.running, `${tag}: the typing dots stand still`, JSON.stringify(look));
      }
      const reply = sample(600);
      await p.evaluate(() => window.__emit('chat', { kind: 'item', chat: 1, item: { id: 500, role: 'assistant', text: 'Here is a short answer.' } }));
      const replyFrames = await reply;
      if (reducedMotion !== 'reduce') judge('a reply replaces the dots without a jump', replyFrames, false);
      await p.waitForTimeout(400);

      // 4. The same streaming reply wraps twice in quick succession, without re-entering.
      const stream = sample(700);
      const wrapped = 'Here is a short answer. The next few words wrap onto additional lines in this bubble.';
      await p.evaluate(async (wrapped) => {
        const update = text => window.__emit('chat', { kind: 'item', chat: 1, item: { id: 500, role: 'assistant', text } });
        update(wrapped);
        await new Promise(resolve => setTimeout(resolve, 55));
        update(wrapped + ' And here are more details that take up another line or two.');
      }, wrapped);
      const streamFrames = await stream;
      if (reducedMotion !== 'reduce') {
        judge('a reply keeps gliding as it wraps in quick succession', streamFrames, false);
        check(streamFrames.some(f => f.gliding), `${tag}: streaming line wraps use the glide`);
      } else check(!streamFrames.some(f => f.gliding), `${tag}: Reduced Motion skips the streaming glide`);

      // Every message ends fully shown.
      const faded = await p.evaluate(() => [...document.querySelectorAll('#messages .msg')].filter(m => Number(getComputedStyle(m).opacity) < 0.99).length);
      check(faded === 0, `${tag}: every message ends fully shown`, `${faded} faded`);
      // Everything ends exactly at the end of the conversation, at rest (the glide may
      // still be finishing on a loaded machine; it must come to rest, within 1.5 s).
      await p.waitForFunction(() => ![...document.getElementById('messages').children].some(r => r.style.translate),
        null, { timeout: 1500 }).catch(() => {});
      const end = await p.evaluate(() => {
        const m = document.getElementById('messages');
        return { gap: m.scrollHeight - m.clientHeight - m.scrollTop, moving: m.lastElementChild?.style.translate ? 1 : 0 };
      });
      check(end.gap <= 4 && end.moving === 0, `${tag}: it settles at the latest message`, JSON.stringify(end));
      // A short chat starts without overflow. As a streamed reply grows, the vertical
      // scrollbar must not steal space from existing user bubbles (including wrapped text).
      const prompt = p.locator('#messages [data-id="601"]');
      await p.evaluate(() => window.__emit('chat', { kind: 'reset', chat: 1, snapshot: {
        selection: sel, busy: true, chats: [], items: [{ id: 601, role: 'user',
          text: 'Give me a few ideas for a rainy afternoon, with enough explanation to wrap this message.' }]
      } }));
      await prompt.waitFor();
      const edges = await p.evaluate(async () => {
        const m = document.getElementById('messages'), samples = [];
        const frame = () => new Promise(resolve => requestAnimationFrame(resolve));
        const measure = () => {
          const row = m.querySelector('[data-id="601"]').getBoundingClientRect();
          samples.push({ left: row.left, right: row.right, width: m.clientWidth,
            overflowing: m.scrollHeight > m.clientHeight });
        };
        await frame();
        measure();
        for (const paragraphs of [1, 5, 18, 2, 18]) {
          const text = Array.from({ length: paragraphs }, (_, i) => `${i + 1}. Try making a stop-motion movie with a phone and a small household object.`).join('\n\n');
          window.__emit('chat', { kind: 'item', chat: 1, item: { id: 602, role: 'assistant', text } });
          for (let i = 0; i < 22; i++) { await frame(); measure(); }
        }
        return samples;
      });
      const first = edges[0];
      check(!first.overflowing && edges.some(f => f.overflowing), `${tag}: the reply crosses the scrollbar threshold`);
      const drift = Math.max(...edges.map(e => Math.max(Math.abs(e.left - first.left), Math.abs(e.right - first.right))));
      check(drift <= 0.5 && edges.every(e => e.width === first.width),
        `${tag}: user messages hold both horizontal edges as a reply streams`,
        `${drift.toFixed(1)} px drift; transcript widths ${[...new Set(edges.map(e => e.width))].join(', ')}`);
      check(!errors.length, `${tag}: no errors`, errors.join(' | '));
      await p.close();
    }
  } finally {
    fs.rmSync(fixture, { force: true });
    await browser.close();
  }
  console.log(results.join('\n'));
  const failed = results.some(r => r.startsWith('FAIL'));
  console.log(failed ? 'SOME FAILED' : 'ALL PASS');
  assert(!failed);
})().catch(e => { console.error(e); process.exitCode = 1; });
