// Page changes inside the bubble must never flicker. Each change is frozen frame by frame
// (every 20 ms of its crossfade) and photographed. A frame fails if the change pops at its
// start or end, or if the glass dims toward empty in the middle (a blank or half-built
// frame). Real Chat UI and To-do widget; mock host.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const workspace = require('./fixtures/customize.cjs');
const ui = path.join(__dirname, '../../ui');
const fixture = path.join(ui, '__page-motion.html');

const STEPS = [0, 20, 40, 60, 80, 100, 120, 140, 160];
// How far a frame may differ from the page it starts or ends on (mean luminance, 0–255),
// and how much of the pages' "ink" (text and controls against the glass) it must keep.
const POP = 2.5, KEEP = 0.72, BRIGHT = 1.35;

(async () => {
  const browser = await chromium.launch();
  const results = [];
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const setup = `
      window.__LUNA_MODE='chat';window.__LUNA_ANCHOR={side:'above',tail:210,room:720};
      const host = ${workspace.toString()};
      const root = 'D:/Luna/workspaces', at = (id) => root + '/' + id;
      const prefs = { maxShortcuts: 6, widgetWorkspaces: root, chatWidth: 380, chatHeight: 460,
        shortcuts: [{ name: 'To-do', kind: 'todo', target: 'D:/To-do.md', workspace: 'w-todo' }], archivedShortcuts: [] };
      const sel = (id, conversation) => ({ project: at(id), worktree: at(id), agent: 'pi', conversation });
      const home = { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi', conversation: 'home' };
      window.__customize = { focus: 1, next: 10, serial: 0,
        drafts: { 'w-todo': { ws: { id: 'w-todo', path: at('w-todo'), name: 'To-do', adds: false } } },
        chats: { 2: { chat: 2, selection: sel('w-todo', 'todo-chat'),
          items: [{ id: 19, role: 'user', text: 'Sort my list by due date' }, { id: 20, role: 'assistant', text: 'Sorted: three tasks are due this week, two next week.' }] } } };
      const info = (id, selection, title) => ({ id, selection, title, agentName: 'Pi', busy: false, unread: false, waitingForYou: false });
      window.__open = [info(1, home, 'Home chat'), info(2, sel('w-todo', 'todo-chat'), 'Sort the list'),
        info(3, { ...home, conversation: 'other' }, 'Other open chat')];
      const ordinary = (id) => ({ chat: id, chats: window.__open, selection: window.__open[id - 1].selection, busy: false,
        items: [{ id: 100 + id, role: 'assistant', text: (id === 1 ? 'Home' : 'Other') + ' transcript with a few words on the glass.' }] });
      window.__MOCK={handle(c,a){
        if (c === 'show_chat' && (a.chat === 1 || a.chat === 3)) return ordinary(a.chat);
        const result = host(c,a,prefs);
        if (result !== undefined) return result?.chat ? { ...result, chats: window.__open } : result;
        if(c==='get_agents') return [{ id:'pi', name:'Pi', available:true }];
        if(c==='get_settings') return structuredClone(prefs);
        if(c==='get_snapshot') return ordinary(1);
        if(c==='select') return ordinary(1);
        if(c==='widget_info') { const s=prefs.shortcuts[a.index];
          return {...s, widget: {kind:'launchCard', id:s.kind, destination:s.target, actionLabel:'Open'}}; }
      }};${mock}`;
    const source = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    fs.writeFileSync(fixture, source.replace('<script src="chat.js"></script>', () => `<script>${setup}</script><script src="chat.js"></script>`));
    const analyzer = await browser.newPage();
    // Mean luminance difference from another picture, and "ink": how far, on average,
    // pixels are from the glass colour (the most common luminance).
    const measure = (png, base) => analyzer.evaluate(async ([shot, against]) => {
      const pixels = async (b64) => {
        const img = new Image();
        img.src = 'data:image/png;base64,' + b64;
        await img.decode();
        const canvas = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height });
        const context = canvas.getContext('2d');
        context.drawImage(img, 0, 0);
        const data = context.getImageData(0, 0, img.width, img.height).data, lum = new Float32Array(data.length / 4);
        for (let i = 0; i < lum.length; i++) lum[i] = 0.2126 * data[4 * i] + 0.7152 * data[4 * i + 1] + 0.0722 * data[4 * i + 2];
        return lum;
      };
      const lum = await pixels(shot);
      const histogram = new Uint32Array(256);
      for (const l of lum) histogram[Math.round(l)]++;
      const glass = histogram.indexOf(Math.max(...histogram));
      let ink = 0;
      for (const l of lum) ink += Math.abs(l - glass);
      let diff = null;
      if (against) {
        const other = await pixels(against);
        diff = 0;
        for (let i = 0; i < lum.length; i++) diff += Math.abs(lum[i] - other[i]);
        diff /= lum.length;
      }
      return { ink: ink / lum.length, diff };
    }, [png.toString('base64'), base?.toString('base64')]);

    for (const [colorScheme, reducedMotion] of [['dark', 'no-preference'], ['light', 'no-preference'], ['dark', 'reduce']]) {
      const p = await browser.newPage({ colorScheme, reducedMotion, viewport: { width: 540, height: 820 } });
      const errors = [];
      p.on('pageerror', e => errors.push(e.message));
      p.setDefaultTimeout(6000);
      await p.goto(pathToFileURL(fixture).href);
      await p.locator('#bubble.live #messages').getByText(/Home transcript/).waitFor();
      await p.evaluate(() => {
        const start = document.startViewTransition.bind(document);
        window.__changes = 0;
        document.startViewTransition = (update) => {
          const motion = start(update);
          window.__changes++;
          window.__motion = motion;
          if (!window.__arm) return motion;
          window.__arm = false;
          motion.ready.then(() => {
            window.__frames = document.getAnimations().filter(a => String(a.effect?.pseudoElement || '').startsWith('::view-transition'));
            for (const a of window.__frames) a.pause();
          }, () => {});
          return motion;
        };
      });
      const area = async () => {
        const box = await p.locator('#bubble').boundingBox();
        return { x: Math.floor(box.x), y: Math.floor(box.y), width: Math.ceil(box.width), height: Math.ceil(box.height) };
      };
      const settle = () => p.evaluate(() => new Promise(r => {
        const frame = window.__raf || requestAnimationFrame;
        frame(() => frame(r));
      }));
      // While a crossfade is photographed, the glass's spring (driven by
      // requestAnimationFrame) is held where it is, so each picture shows the
      // crossfade alone; it carries on afterwards.
      const holdSpring = () => p.evaluate(() => {
        window.__raf = window.requestAnimationFrame;
        window.__rafQueue = [];
        window.requestAnimationFrame = (cb) => { window.__rafQueue.push(cb); return 0; };
      });
      const releaseSpring = () => p.evaluate(() => {
        // (on a busy machine the press can be noticed later: let nothing stay held)
        if (!window.__raf) return;
        window.requestAnimationFrame = window.__raf;
        window.__raf = null;
        for (const cb of window.__rafQueue.splice(0)) requestAnimationFrame(cb);
      });
      const quiet = () => p.waitForFunction(() => !document.getAnimations().some(a => a.playState === 'running'));
      // Wait for the glass's own spring too (it isn't a Web Animation).
      const still = () => p.waitForFunction(() => new Promise(resolve => {
        const glass = document.getElementById('glass');
        let last = glass.style.height, same = 0;
        const look = () => {
          same = glass.style.height === last ? same + 1 : 0;
          last = glass.style.height;
          if (same >= 4) resolve(true); else requestAnimationFrame(look);
        };
        requestAnimationFrame(look);
      }));
      const step = async (label, target, done) => {
        await quiet();
        await still();
        // The pointer presses the control first, as a person's would; the page as it
        // looks then is what the change must start from.
        await target.hover();
        await p.mouse.down();
        await quiet();
        await settle();
        const clip = await area();
        const before = await p.screenshot({ clip });
        // Back, which both pages share, must stay steady (unless it is what was pressed).
        const backBox = label.includes('Back') ? null : await p.evaluate(() => {
          const g = document.getElementById('glass').getBoundingClientRect();
          const back = [...document.querySelectorAll('.back-btn')].find(b => {
            const r = b.getBoundingClientRect(), page = b.closest('.content, .sheet'), s = getComputedStyle(page);
            return r.width && r.top >= g.top - 1 && s.visibility !== 'hidden' && Number(s.opacity) > 0.5;
          });
          if (!back) return null;
          const r = back.getBoundingClientRect();
          return { x: Math.floor(r.x), y: Math.floor(r.y), width: Math.ceil(r.width), height: Math.ceil(r.height) };
        });
        if (label.startsWith('Open Chats →')) assert.ok(backBox, 'the picker Back must be in the sampled area');
        const backBefore = backBox && await p.screenshot({ clip: backBox });
        const backFrames = [];
        const changes = await p.evaluate(() => { window.__frames = null; window.__arm = true; return window.__changes; });
        if (reducedMotion !== 'reduce') await holdSpring();
        await p.mouse.up();
        const animated = reducedMotion !== 'reduce';
        const frames = [];
        if (animated) {
          await p.waitForFunction(() => Array.isArray(window.__frames) && window.__frames.length > 0, null, { polling: 20 });
          for (const t of STEPS) {
            await p.evaluate(t => { for (const a of window.__frames) a.currentTime = t; }, t);
            await settle();
            frames.push(await p.screenshot({ clip }));
            // (a taller strip: on a page that changes height, Back rides the glass's edge)
            if (backBox) backFrames.push(await p.screenshot({ clip: { ...backBox, y: Math.max(0, backBox.y - 220), height: backBox.height + 440 } }));
          }
        }
        // The page it ends on: the crossfade's last frame must match it exactly. (The
        // glass then springs to the new page's size, as it does for any size change.)
        let after;
        if (animated) {
          await p.evaluate(() => { for (const a of window.__frames) a.finish(); });
          await p.evaluate(() => window.__motion.finished.catch(() => {}));
          after = await p.screenshot({ clip });
          await releaseSpring();
        }
        await done();
        await quiet();
        await still();
        const settled = await p.screenshot({ clip });
        after ||= settled;
        const { ink: inkBefore } = await measure(before);
        const { ink: inkAfter } = await measure(after);
        const { diff: whole } = await measure(settled, before);
        const made = await p.evaluate(() => window.__changes) - changes;
        const name = `${colorScheme}${animated ? '' : ' reduced'}: ${label}`;
        const problems = [];
        if (animated && made !== 1) problems.push(`${made} page changes`);
        if (!animated && made !== 0) problems.push('crossfaded with Reduced Motion');
        if (whole < 1) problems.push('the page did not change');
        const inks = [];
        if (process.env.PAGE_MOTION_FRAMES && name.includes(process.env.PAGE_MOTION_FRAMES)) {
          const dir = path.join(__dirname, 'out', 'page-motion');
          fs.mkdirSync(dir, { recursive: true });
          const base = name.replace(/[^a-z0-9]+/gi, '-');
          fs.writeFileSync(path.join(dir, `${base}-before.png`), before);
          frames.forEach((f, i) => fs.writeFileSync(path.join(dir, `${base}-${String(STEPS[i]).padStart(3, '0')}.png`), f));
          fs.writeFileSync(path.join(dir, `${base}-after.png`), after);
          fs.writeFileSync(path.join(dir, `${base}-settled.png`), settled);
        }
        for (const [i, frame] of frames.entries()) {
          const { ink, diff } = await measure(frame, i === 0 ? before : i === frames.length - 1 ? after : null);
          inks.push(ink.toFixed(1));
          if (i === 0 && diff > POP) problems.push(`pops at its start (${diff.toFixed(1)})`);
          if (i === frames.length - 1 && diff > POP) problems.push(`pops at its end (${diff.toFixed(1)})`);
          if (ink < KEEP * Math.min(inkBefore, inkAfter)) problems.push(`dims toward empty glass at ${STEPS[i]} ms (${ink.toFixed(1)})`);
          if (ink > BRIGHT * Math.max(inkBefore, inkAfter)) problems.push(`flashes brighter at ${STEPS[i]} ms (${ink.toFixed(1)})`);
        }
        // Back must be there, whole and at full strength, in every frame (it may move).
        for (const [i, frame] of backFrames.entries()) {
          const best = await analyzer.evaluate(async ([strip, back]) => {
            const read = async (b64) => {
              const img = new Image(); img.src = 'data:image/png;base64,' + b64; await img.decode();
              const c = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height });
              const x = c.getContext('2d'); x.drawImage(img, 0, 0);
              const d = x.getImageData(0, 0, img.width, img.height).data, lum = new Float32Array(img.width * img.height);
              for (let k = 0; k < lum.length; k++) lum[k] = 0.2126 * d[4 * k] + 0.7152 * d[4 * k + 1] + 0.0722 * d[4 * k + 2];
              return { lum, w: img.width, h: img.height };
            };
            const s = await read(strip), b = await read(back);
            // only Back's own pixels (its arrow and word), not the glass around them
            const hist = new Uint32Array(256);
            for (const l of b.lum) hist[Math.round(l)]++;
            const glass = hist.indexOf(Math.max(...hist));
            const ink = [];
            for (let k = 0; k < b.lum.length; k++) if (Math.abs(b.lum[k] - glass) > 40) ink.push(k);
            let best = Infinity;
            for (let oy = 0; oy + b.h <= s.h; oy++) {
              let sum = 0;
              for (const k of ink) {
                const x = k % b.w, y = (k - x) / b.w;
                sum += Math.abs(s.lum[(oy + y) * s.w + x] - b.lum[k]);
              }
              best = Math.min(best, sum / ink.length);
            }
            return best;
          }, [frame.toString('base64'), backBefore.toString('base64')]);
          // (a moving Back sits between pixels and resamples a little: ~30; half-faded is ~110)
          if (best > 55) { problems.push(`Back dims at ${STEPS[i]} ms (${best.toFixed(1)})`); break; }
        }
        results.push(`${problems.length ? 'FAIL' : 'PASS'} ${name}${problems.length ? ' :: ' + problems.join('; ') : ''}` +
          (frames.length ? `  [ink ${inkBefore.toFixed(1)} → ${inks.join(' ')} → ${inkAfter.toFixed(1)}]` : ''));
      };

      // Main Chat: the chip and Back.
      await p.waitForTimeout(800);
      await step('Chat → Chat With (chip)', p.locator('#context-summary'),
        () => p.waitForFunction(() => document.getElementById('context').classList.contains('open')));
      const composer = text => p.waitForFunction(text => document.activeElement?.id === 'input' &&
        !document.getElementById('context').classList.contains('open') && document.getElementById('messages').textContent.includes(text), text);
      const openRow = id => p.locator(`#open-chats [data-chat="${id}"] .open-chat-pick`);
      await step('Open Chats → another transcript', openRow(3), () => composer('Other transcript'));
      await step('Chat → Chat With again (chip)', p.locator('#context-summary'), () => openRow(3).waitFor());
      await step('Open Chats → current transcript', openRow(3), () => composer('Other transcript'));
      await step('Chat → Chat With for Back', p.locator('#context-summary'), () => openRow(3).waitFor());
      await step('Chat With → Back to Chat', p.locator('#btn-picker-close'), () => composer('Other transcript'));

      await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
      await p.locator('#btn-widget-settings').waitFor();
      await p.locator('#w-open').waitFor(); // the launch card itself, not just its header
      await p.waitForTimeout(800); // (the bubble's own opening, 0.7 s, has finished)
      const prefs = p.locator('#widget-prefs');
      const chats = () => prefs.getByRole('button', { name: 'Chats', exact: true });
      const list = p.locator('#widget-chats .open-chat-pick');
      const transcript = p.locator('#messages').getByText('Sorted: three tasks are due this week, two next week.');

      await step('widget → Widget Settings', p.locator('#btn-widget-settings'), () => chats().waitFor());
      await step('Widget Settings → Chats', chats(), () => list.first().waitFor());
      await step('Chats → Back to Widget Settings', p.locator('#btn-picker-close'),
        () => p.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === 'Chats'));
      await chats().click();
      await list.first().waitFor();
      await quiet();
      await step('Chats → a conversation', list.first(), () => transcript.waitFor());
      await step('conversation → its Chats list', p.locator('#context-summary'), () => list.first().waitFor());
      await step('its Chats list → Back to the conversation', p.locator('#btn-picker-close'),
        () => p.waitForFunction(() => document.activeElement?.id === 'input'));
      await step('conversation → Back to Widget Settings', p.locator('#btn-back'), () => chats().waitFor());
      await step('Widget Settings → Back to the widget', p.locator('#btn-widget-back'),
        () => p.waitForFunction(() => document.getElementById('widget-prefs').hidden));
      // A click during a crossfade still works (here, Back on the new page), and is never
      // taken for a click outside the bubble.
      if (reducedMotion !== 'reduce') {
        await p.locator('#btn-widget-settings').click();
        await chats().click();
        await list.first().waitFor();
        await quiet();
        await p.evaluate(() => { window.__arm = true; window.__frames = null; });
        await p.locator('#btn-picker-close').click();
        await p.waitForFunction(() => Array.isArray(window.__frames) && window.__frames.length > 0, null, { polling: 20 });
        await p.evaluate(() => { for (const a of window.__frames) a.currentTime = 60; });
        const back = await p.locator('#btn-widget-back').boundingBox();
        await p.mouse.click(back.x + back.width / 2, back.y + back.height / 2);
        await p.waitForTimeout(400);
        const [closing, went] = await p.evaluate(() => [document.getElementById('bubble').classList.contains('closing'),
          document.getElementById('widget-prefs').hidden && !document.getElementById('widget').hidden]);
        results.push(`${went && !closing ? 'PASS' : 'FAIL'} ${colorScheme}: a click during a crossfade reaches the new page${went ? '' : ' :: it was lost'}${closing ? ' :: it closed the bubble' : ''}`);
        await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
        await p.locator('#w-open').waitFor();
      }

      // New Widget's own pages use the same change.
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
      const create = p.locator('#create-widget');
      await create.waitFor();
      await p.waitForTimeout(800);
      const draftBack = p.locator('#draft-back');
      await step('New Widget → Chats', p.locator('#open-draft-chats'), () => p.locator('#draft-chats').waitFor());
      await step('Chats → Back to New Widget', draftBack, () => create.waitFor());
      await step('New Widget → naming', create, () => p.locator('#draft-body input').waitFor());
      await step('naming → Back to New Widget', draftBack, () => create.waitFor());
      await step('New Widget → Widget Library', p.locator('#widget-library'), () => p.locator('#widget-library-page').waitFor());
      await step('Widget Library → Back to New Widget', draftBack, () => create.waitFor());
      if (errors.length) results.push(`FAIL ${colorScheme}: page errors :: ${errors.join(' | ')}`);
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
