// No network or real media: exercise the injected bridge and the bubble's clock separately.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const ui = path.join(__dirname, '../../ui');
const fixture = path.join(ui, '__music-timing.html');
const rust = fs.readFileSync(path.join(__dirname, '../../src-tauri/src/widgets.rs'), 'utf8');
const bridge = rust.match(/pub const BRIDGE: &str = r#"([\s\S]*?)"#;/)[1];

async function checkBridge(browser) {
  const page = await browser.newPage();
  try {
    await page.addInitScript(() => {
      window.reports = [];
      window.__TAURI_INTERNALS__ = { invoke: async (cmd, args) => {
        if (cmd === 'widget_state') window.reports.push(args.state);
      } };
    });
    await page.addInitScript({ content: bridge });
    await page.route('**/*', r => r.fulfill({ contentType: 'text/html', body: '<audio></audio>' }));
    await page.goto('https://music.youtube.com/');
    const samples = await page.evaluate(() => {
      const m = document.querySelector('audio');
      const send = (type, fields) => {
        for (const [key, value] of Object.entries(fields)) Object.defineProperty(m, key, { value, configurable: true });
        const count = window.reports.length;
        m.dispatchEvent(new Event(type));
        return window.reports.length > count ? window.reports.at(-1) : null;
      };
      return [send('playing', { paused: false, currentTime: 42, duration: 180, readyState: 3 }),
        send('waiting', { readyState: 2 }), send('playing', { readyState: 3 }),
        send('ratechange', { playbackRate: 1.5 }), send('seeking', { seeking: true, currentTime: 41 }),
        send('seeked', { seeking: false }), send('ended', { ended: true, currentTime: 180 })];
    });
    assert.deepEqual(samples.map(s => s?.media?.advancing), [true, false, true, true, false, true, false]);
    assert.equal(samples[3].media.rate, 1.5);
    assert.equal(samples[4].media.t, 41);
    assert.equal(samples[1].media.playing, true, 'waiting does not turn Pause into Play');
    assert.equal(samples[6].media.playing, false);
    assert(samples.every(s => Number.isFinite(s.sampledAt)));

    const handoff = await page.evaluate(() => {
      const player = document.createElement('div');
      player.id = 'movie_player';
      document.body.append(player);
      let id = 'old', details = { videoId: id, title: 'Previous track', lengthSeconds: '395' };
      let duration = 395, time = 312, status = 1;
      player.getVideoData = () => ({ video_id: id });
      player.getPlayerResponse = () => ({ videoDetails: details });
      player.getDuration = () => duration;
      player.getCurrentTime = () => time;
      player.getPlayerState = () => status;
      const read = () => { window.__luna.report(true); return window.reports.at(-1).media; };
      const metadata = title => { navigator.mediaSession.metadata = new MediaMetadata({ title }); };
      metadata('Previous track');
      const old = read();
      metadata('Jimmy Cooks');
      id = 'new';
      const pending = read();
      details = { videoId: id, title: 'Jimmy Cooks', lengthSeconds: '218' };
      const knownLength = read();
      duration = 218; time = 0.4;
      const started = read();
      // Media changes first on the next transition; the old title must not inherit its clock.
      duration = 181; time = 0.2;
      const earlyMedia = read();
      id = 'third'; details = { videoId: id, title: 'Next track', lengthSeconds: '181' };
      status = 3;
      const next = read();
      time = 30;
      read();
      id = 'fourth'; details = { videoId: id, title: 'Same length', lengthSeconds: '181' };
      const sameLength = read();
      time = 0.5;
      const reset = read();
      return { old, pending, knownLength, started, earlyMedia, next, sameLength, reset };
    });
    assert.deepEqual([handoff.old.title, handoff.old.t, handoff.old.dur], ['Previous track', 312, 395]);
    assert.deepEqual([handoff.pending.title, handoff.pending.dur, handoff.pending.timingPending], ['Jimmy Cooks', 0, true]);
    assert.deepEqual([handoff.knownLength.title, handoff.knownLength.dur, handoff.knownLength.timingPending], ['Jimmy Cooks', 218, true]);
    assert.deepEqual([handoff.started.title, handoff.started.t, handoff.started.dur], ['Jimmy Cooks', 0.4, 218]);
    assert.deepEqual([handoff.earlyMedia.title, handoff.earlyMedia.dur, handoff.earlyMedia.timingPending], ['Jimmy Cooks', 218, true]);
    assert.deepEqual([handoff.next.title, handoff.next.t, handoff.next.dur, handoff.next.advancing], ['Next track', 0.2, 181, false]);
    assert.equal(handoff.sameLength.timingPending, true, 'matching duration alone does not confirm a new track');
    assert.deepEqual([handoff.reset.title, handoff.reset.t, handoff.reset.dur], ['Same length', 0.5, 181]);
  } finally {
    await page.close();
  }
}

async function checkBubble(browser) {
  const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
  const setup = `window.__LUNA_MODE='widget:0'; window.__MOCK={handle(cmd){
    if(cmd==='widget_info') return {name:'YouTube Music',label:'web-1',widget:{kind:'web',url:'https://music.youtube.com/'}};
  }};`;
  fs.writeFileSync(fixture, fs.readFileSync(path.join(ui, 'chat.html'), 'utf8').replace('<script src="chat.js"></script>',
    `<script>${setup}${mock}</script><script src="chat.js"></script>`));
  const page = await browser.newPage({ viewport: { width: 680, height: 900 } });
  try {
    const now = new Date('2026-01-01T00:00:00Z');
    await page.clock.install({ time: now });
    await page.clock.pauseAt(new Date(now.valueOf() + 1000));
    await page.goto(pathToFileURL(fixture).href);
    await page.clock.runFor(750);
    const send = (fields, age = 0) => page.evaluate(({ fields, age }) => window.__emit('widget-state', { label: 'web-1', state: {
      site: 'music.youtube.com', sampledAt: Date.now() - age,
      media: { title: 'Same title', t: 42, dur: 180, playing: true, advancing: true, rate: 1, volume: 0.5, ...fields },
    } }), { fields, age });
    const elapsed = () => page.locator('#w-seek').evaluate(x => Number(x.value));
    const near = async (expected, what) => { const actual = await elapsed(); assert(Math.abs(actual - expected) < 0.08, `${what}: expected ${expected}, got ${actual}`); };
    await send({ advancing: false });
    await page.clock.runFor(900);
    await near(42, 'buffering freezes time');
    assert.equal(await page.locator('#w-play').getAttribute('aria-label'), 'Pause');
    await send({ rate: 1.5 }, 200);
    await page.clock.runFor(600);
    await near(43.2, 'projection uses report time and playback rate');
    await send({ t: 42.5 });
    await near(42.5, 'a short seek or correction is not discarded');
    await page.clock.runFor(4000);
    await near(44, 'missing reports cannot run the clock indefinitely');
    await send({ t: 80 }, 60000);
    await near(80, 'an old cached report does not extrapolate while the page catches up');
    await send({ t: 10, advancing: false, playing: false });
    await page.locator('#w-seek').evaluate(r => { r.value = 23; r.dispatchEvent(new Event('change')); });
    await near(23, 'a paused seek shows its new target immediately');
    await send({ t: 23, advancing: false, playing: false });
    await page.locator('#w-play').evaluate(b => b.click());
    await near(23, 'resuming does not count time spent paused');
    await send({ title: 'Next track', timingPending: true, dur: 218, t: 0, advancing: false });
    assert.equal(await page.locator('#w-at').textContent(), '—');
    assert.equal(await page.locator('#w-dur').textContent(), '3:38');
    assert.equal(await page.locator('#w-seek').isDisabled(), true);
    await send({ title: 'Next track', dur: 218, t: 1.2 });
    await near(1.2, 'the next track starts on its own clock');
    assert.equal(await page.locator('#w-seek').isDisabled(), false);
  } finally {
    await page.close();
    fs.rmSync(fixture, { force: true });
  }
}

(async () => {
  const browser = await chromium.launch();
  try {
    const outcomes = await Promise.allSettled([checkBridge(browser), checkBubble(browser)]);
    for (const outcome of outcomes) if (outcome.status === 'rejected') console.error(outcome.reason);
    if (outcomes.some(result => result.status === 'rejected')) process.exitCode = 1;
    else console.log('ALL PASS');
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
