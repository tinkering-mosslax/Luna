// Load the real site bridge without contacting YouTube or signing in.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('playwright');

const rust = fs.readFileSync(path.join(__dirname, '../../src-tauri/src/widgets.rs'), 'utf8');
const bridge = rust.match(/pub const BRIDGE: &str = r#"([\s\S]*?)"#;/)[1];
const out = path.join(__dirname, 'out');
fs.mkdirSync(out, { recursive: true });
const profile = fs.mkdtempSync(path.join(out, 'music-profile-'));
const music = 'https://music.youtube.com/';

async function open() {
  const context = await chromium.launchPersistentContext(profile);
  await context.addInitScript(() => {
    window.__TAURI_INTERNALS__ = { invoke: async () => {} };
  });
  await context.addInitScript({ content: bridge });
  await context.route('**/*', r => r.fulfill({ contentType: 'text/html', body: '<audio></audio>' }));
  return context;
}

(async () => {
  let context;
  try {
    context = await open();
    let p = context.pages()[0];
    await p.goto(music);
    // No live playback, decoder or media server is required. Drive the media lifecycle
    // events on real HTMLMediaElements; the paused flag stands in for playback.
    const activate = async () => p.evaluate(() => {
      const m = document.querySelector('audio');
      Object.defineProperty(m, 'paused', { value: false });
      m.dispatchEvent(new Event('play'));
      return m.volume;
    });
    const setVolume = v => p.evaluate(value => window.__luna.act('volume', value), v);
    const volume = () => p.locator('audio').evaluate(m => m.volume);

    assert.equal(await activate(), 1);
    assert.equal(await p.locator('audio').evaluate(m => { m.volume = 0.65; return m.volume; }), 0.65);
    await setVolume(0.28);
    assert.equal(await volume(), 0.28);
    // Read in the same turn, before the queued volumechange event can repair a spike.
    assert.equal(await p.locator('audio').evaluate(m => { m.volume = 1; return m.volume; }), 0.28);
    // A detached replacement can start playback before the document sees a play event.
    assert.equal(await p.evaluate(() => {
      const m = new Audio();
      m.play().catch(() => {});
      const atStart = m.volume;
      m.pause();
      return atStart;
    }), 0.28);
    assert.equal(await p.locator('audio').evaluate(m => {
      const next = document.createElement('audio');
      m.replaceWith(next);
      next.dispatchEvent(new Event('loadedmetadata'));
      return next.volume;
    }), 0.28);
    await p.reload();
    assert.equal(await activate(), 0.28);
    console.log('PASS a site reset cannot raise volume even briefly, and new media starts at the saved level');

    await context.close();
    context = await open();
    p = context.pages()[0];
    await p.goto(music);
    assert.equal(await activate(), 0.28);
    await setVolume(0);
    await p.reload();
    assert.equal(await activate(), 0);
    await setVolume(0.42);
    assert.deepEqual(await p.locator('audio').evaluate(m => [m.volume, m.muted]), [0.42, false]);
    console.log('PASS volume survives a browser-process restart, and zero survives reload');

    await p.goto('https://example.test/');
    await setVolume(0.12); // No active media: other widgets keep their old behaviour.
    assert.equal(await activate(), 1);
    console.log('PASS other sites retain their existing volume behavior');
    console.log('ALL PASS');
  } finally {
    if (context) await context.close();
    fs.rmSync(profile, { recursive: true, force: true });
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
