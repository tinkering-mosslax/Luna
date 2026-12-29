// Back: the bubble glides into Luna, smoothly, and its window goes the moment it's in
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const page = UI + '/__sink.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={items:[{id:'1',role:'user',text:'hello'},{id:'2',role:'assistant',text:'Hi there.'}]};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  const p = await (await b.newContext({ viewport: { width: 680, height: 900 }, colorScheme: 'dark' })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  await p.goto('file://' + page);
  await p.waitForTimeout(1200);
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  // Timed against the motion itself (when its animation ends), not the wall clock, so a
  // busy machine that runs it a little late doesn't fail it. Traced until the window goes.
  const { trace, motionEnd } = await p.evaluate(() => new Promise((res) => {
    const b = document.getElementById('bubble'), out = [], t0 = performance.now();
    let motionEnd = null;
    b.addEventListener('animationend', (e) => {
      if (e.target === b && e.animationName === 'morph-out') motionEnd = Math.round(performance.now() - t0);
    });
    const calls = (name) => (window.__calls || []).filter((c) => c[0] === name).length;
    const f = () => {
      const shape = getComputedStyle(b);
      const anim = b.getAnimations().find(a => a.animationName === 'morph-out');
      // (once it has ended, the page is parked and the animation is gone: count it as done)
      const progress = anim?.effect.getComputedTiming().progress ?? (motionEnd != null ? 1 : 0);
      const glass = document.querySelector('#glass');
      const now = Math.round(performance.now() - t0);
      out.push([now, progress, +(+shape.opacity).toFixed(2), calls('show_luna_menu'), calls('back_to_menu'), glass.offsetWidth, glass.offsetHeight]);
      const gone = out.find((r) => r[4] > 0);
      if (now < 3000 && !(gone && now > gone[0] + 60)) requestAnimationFrame(f);
      else res({ trace: out, motionEnd });
    };
    document.getElementById('btn-back').click();
    requestAnimationFrame(f);
  }));
  console.log(trace.map((r) => r.join(' ')).join('\n'), '\nmotion ends', motionEnd);
  const tops = trace.map((r) => r[1]);
  const steps = tops.slice(1).map((v, i) => v - tops[i]);
  check('the close animation advances without reversing', steps.every(s => s >= -0.001) && Math.max(...tops) > 0.9, tops);
  check('the panel keeps its opening dismissal dimensions', trace.every(r => r[5] === trace[0][5] && r[6] === trace[0][6]), trace.map(r => r.slice(5)));
  const menuAt = trace.find((r) => r[3] > 0), goneAt = trace.find((r) => r[4] > 0);
  check('no separate menu request can start the row before its panel closes', !menuAt, { menuAt, motionEnd });
  check('its window goes once it is all the way in (and faded), not on a late guess',
    goneAt && motionEnd !== null && goneAt[0] >= motionEnd && goneAt[0] - motionEnd < 100 && trace.find((r) => r[0] >= goneAt[0] - 20)[2] < 0.1,
    { goneAt, motionEnd });
  // Opening a website widget's full page uses the same exit: a busy frame must not make
  // the separate page replace the bubble before the bubble has finished shrinking.
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0', showing: 2,
    ready: { widget: { name: "Music", target: "https://music.example.com/", label: "web-1", site: { host: "music.example.com", allowed: true }, widget: { kind: "kind", id: "music", url: "about:blank" } } } }));
  await p.locator('#bubble.live:not(.pop) #btn-widget-open').waitFor();
  const handoff = await p.evaluate(() => new Promise(resolve => {
    const b = document.getElementById('bubble');
    let ended = false;
    b.addEventListener('animationend', e => { if (e.target === b && e.animationName === 'morph-out') ended = true; });
    const start = window.__calls.length;
    const frame = () => {
      const calls = window.__calls.slice(start).map(([name]) => name);
      if (calls.includes('tuck_away') || calls.includes('widget_page')) resolve({ calls, ended });
      else requestAnimationFrame(frame);
    };
    document.getElementById('btn-widget-open').click();
    requestAnimationFrame(frame);
  }));
  check('Open full page waits for the same sink animation to finish', handoff.ended, handoff);
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings', showing: 3,
    anchor: { side: 'below', tail: 340, room: 800 } }));
  await p.locator('#bubble.live:not(.pop) #settings:not([hidden]) #btn-settings-close').waitFor();
  const below = await p.evaluate(() => new Promise(resolve => {
    const glass = document.querySelector('#glass'), frames = [];
    const before = [glass.offsetWidth, glass.offsetHeight];
    const start = window.__calls.length;
    const end = performance.now() + 2500;
    document.querySelector('#btn-settings-close').click();
    // A settings refresh that would otherwise re-size the open panel.
    window.__emit('settings-changed', { chatWidth: 510, chatHeight: 620, maxShortcuts: 6 });
    const frame = () => {
      frames.push([glass.offsetWidth, glass.offsetHeight]);
      const calls = window.__calls.slice(start).map(([cmd]) => cmd);
      if (calls.includes('back_to_menu') || performance.now() > end) resolve({ before, frames, calls });
      else requestAnimationFrame(frame);
    };
    frame();
  }));
  check('Settings below Luna holds its dimensions even if its settings change on close',
    below.frames.every(([w, h]) => w === below.before[0] && h === below.before[1]), below);
  check('Settings returns to the row only through the final dismissal',
    below.calls.includes('back_to_menu') && !below.calls.includes('show_luna_menu'), below.calls);
  // Seek the opening to deterministic frames rather than racing an actual click.
  for (const [showing, elapsed, side, mode] of [[4, 40, 'above', 'chat'], [5, 160, 'below', 'widget:0'], [6, 425, 'below', 'chat']]) {
    await p.evaluate(({ showing, side, mode }) => window.__emit('bubble-show', {
      mode, showing, anchor: { side, tail: 340, room: 800 },
      ...(mode !== 'chat' && { ready: { widget: { name: 'Notes', target: 'C:/Notes', widget: { kind: 'folder', path: 'C:/Notes' } } } }),
    }), { showing, side, mode });
    await p.locator('#bubble.live.pop').waitFor();
    const interrupted = await p.evaluate(({ showing, elapsed, side }) => {
      const bubble = document.getElementById('bubble');
      const glass = document.getElementById('glass');
      const content = document.getElementById('content');
      const tail = document.getElementById('tail');
      const sample = () => {
        const style = getComputedStyle(glass);
        const matrix = new DOMMatrixReadOnly(style.transform);
        const body = glass.getBoundingClientRect(), tip = tail.getBoundingClientRect();
        return { glass: Array.from(matrix.toFloat64Array()), glassAlpha: Number(style.opacity),
          text: Number(getComputedStyle(content).opacity),
          oneLayer: tail.parentElement === glass,
          join: side === 'below' ? body.top - tip.bottom : tip.top - body.bottom,
          tailWidth: tip.width, scaledTailWidth: tail.clientWidth * matrix.a };
      };
      for (const a of bubble.getAnimations({ subtree: true })) {
        if (!['bubble-in', 'glass-in', 'fade-in', 'contents-in'].includes(a.animationName)) continue;
        a.pause();
        a.currentTime = elapsed;
      }
      const before = sample();
      window.__emit('bubble-close', { showing });
      const after = sample();
      const pop = bubble.classList.contains('pop');
      const closing = bubble.classList.contains('closing');
      for (const a of bubble.getAnimations({ subtree: true })) {
        if (['glass-out', 'fade-out', 'contents-out', 'morph-out'].includes(a.animationName)) a.currentTime = 350;
      }
      return { before, after, pop, closing, during: sample() };
    }, { showing, elapsed, side });
    check(`closing at ${elapsed} ms takes over the opening without a size or opacity jump`,
      interrupted.closing && !interrupted.pop
      && interrupted.before.glass.every((v, i) => Math.abs(v - interrupted.after.glass[i]) < 0.02)
      && Math.abs(interrupted.before.glassAlpha - interrupted.after.glassAlpha) < 0.02
      && Math.abs(interrupted.before.text - interrupted.after.text) < 0.02
      && interrupted.during.text < 0.02, interrupted);
    check(`${mode} ${side} Luna: the tail stays attached to the glass during entrance and dismissal`,
      [interrupted.before, interrupted.after, interrupted.during].every(s => s.oneLayer
        && Math.abs(s.join) < 0.6 && Math.abs(s.tailWidth - s.scaledTailWidth) < 0.2)
      && interrupted.during.glassAlpha < 1, interrupted);
    await p.waitForFunction(showing => window.__calls.some(([cmd, args]) => cmd === 'tuck_away' && args.showing === showing), showing);
  }
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(page);
  await b.close();
})();
