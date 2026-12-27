// An open chat must leave the computer alone: no redraws when nothing happens, and one shared
// beat, 30 a second, while an agent works. (Luna draws in software, so each one costs the video or game
// beside her; a smooth endless animation makes 60 a second.)
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const UI = path.join(__dirname, '..', '..', 'ui');
const fixture = path.join(UI, '__quiet.html');

(async () => {
  const browser = await chromium.launch();
  const results = [];
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    fs.writeFileSync(fixture, fs.readFileSync(path.join(UI, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
      () => `<script>window.__MOCK={items:[{id:1,role:'user',text:'Hello'}]};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
    const p = await browser.newPage({ viewport: { width: 680, height: 900 } });
    await p.goto(pathToFileURL(fixture).href);
    await p.locator('#bubble.live:not(.pop)').waitFor();
    await p.waitForTimeout(800);
    const emit = (x) => p.evaluate((x) => window.__emit('chat', x), x);
    const redraws = async () => {
      await browser.startTracing(p, { categories: ['viz'] });
      await p.waitForTimeout(3000);
      const { traceEvents } = JSON.parse((await browser.stopTracing()).toString());
      return traceEvents.filter((e) => e.name === 'DirectRenderer::DrawFrame' && e.ph !== 'E').length / 3;
    };
    const check = async (name, most) => {
      const n = await redraws();
      results.push(`${n <= most ? 'PASS' : 'FAIL'} ${name}: ${n.toFixed(1)} redraws a second (at most ${most})`);
    };
    // (the caret in the message box blinks: two a second)
    await check('open, nothing happening', 3);
    await emit({ kind: 'status', busy: true, running: true, chats: [] });
    await p.locator('.typing').waitFor();
    await p.waitForTimeout(900);
    const moves = await p.evaluate(() => document.getAnimations().filter((a) => ['dots', 'pulse'].includes(a.animationName) && a.playState === 'running').length);
    results.push(`${moves === 4 ? 'PASS' : 'FAIL'} the dots and Working do move (${moves})`);
    await check('an agent working', 34);
    // smooth: over a breath, the dot of Working never takes a visible jump
    const sizes = await p.evaluate(() => {
      const a = document.getAnimations().find((a) => a.animationName === 'pulse'), out = [];
      a.pause();
      for (let t = 0; t <= 1333; t += 100 / 3) { a.currentTime = t; const s = getComputedStyle(a.effect.target, a.effect.pseudoElement); out.push([new DOMMatrix(s.transform).a, +s.opacity]); }
      a.play();
      return out;
    });
    const jump = (k) => Math.max(...sizes.slice(1).map((s, i) => Math.abs(s[k] - sizes[i][k])));
    results.push(`${jump(0) < 0.04 && jump(1) < 0.05 && Math.min(...sizes.map((s) => s[0])) < 0.62 ? 'PASS' : 'FAIL'} Working breathes smoothly (at most ${(jump(0) * 6).toFixed(2)} px a frame)`);
    await emit({ kind: 'status', busy: false, running: true, chats: [] });
    await p.waitForTimeout(900);
    await check('done', 3);
    console.log(results.join('\n'));
    console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
    if (results.some((r) => r.startsWith('FAIL'))) process.exitCode = 1;
  } finally {
    fs.rmSync(fixture, { force: true });
    await browser.close();
  }
})().catch((e) => { console.error(e); process.exitCode = 1; });
