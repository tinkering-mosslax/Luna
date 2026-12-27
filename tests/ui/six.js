// Up to six optional bubbles: New Widget adds them and the Library reports capacity.
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const p = await (await b.newContext({ viewport: { width: 380, height: 620 } })).newPage();
  const page = UI + '/__6.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle(cmd,args){ if(cmd==='save_settings') {Object.assign(window.__saved ||= {}, args.settings); return null;}
    if(cmd==='get_settings') return {maxShortcuts:6, shortcuts:[], archivedShortcuts:[], ...window.__saved}; }};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  try {
  await p.goto('file://' + page);
  const open = async (showing) => {
    await p.evaluate(showing => window.__emit('bubble-show', { mode: 'widget-draft', showing }), showing);
    await p.locator('#bubble.live:not(.pop, .settle, .closing) #widget-draft:not([hidden])').waitFor();
  };
  await open(1);
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  const cap = () => p.$eval('#shortcut-cap', (e) => e.textContent);
  const add = p.getByRole('button', { name: 'Add Website…', exact: true });
  for (let i = 1; i <= 6; i++) {
    await add.click();
    const site = p.getByRole('textbox', { name: 'Website address' });
    await site.fill(`site${i}.example.com`);
    await site.press('Enter');
    await p.waitForFunction(count => window.__calls.filter(([cmd]) => cmd === 'back_to_menu').length === count, i);
    await open(i + 1);
  }
  await p.getByRole('button', { name: /^Widget Library/ }).click();
  const n = await p.locator('#menu-row .library-entry').count();
  check('the Library shows six optional entries, not Chat and Settings', n === 6, n);
  check('and then says the menu is full and disables adding shortcuts', (await cap()).includes('menu is full') && await p.locator('#add-website').isDisabled(), await cap());
  const saved = await p.evaluate(() => (window.__calls || []).filter((c) => c[0] === 'save_settings' && c[1].settings.shortcuts).pop()[1].settings.shortcuts.length);
  check('all six are kept', saved === 6, saved);
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings', showing: 8 }));
  const manage = p.locator('#settings-widget-library');
  await manage.click();
  await p.locator('#draft-title', { hasText: 'Widget Library' }).waitFor();
  await p.locator('#menu-row').getByRole('button', { name: 'Actions for site1.example.com' }).click();
  await p.getByRole('menuitem', { name: 'Archive', exact: true }).click();
  await p.getByRole('button', { name: 'Restore site1.example.com' }).waitFor();
  await p.locator('#draft-back').click();
  await p.locator('#settings:not([hidden])').waitFor();
  check('the full-menu Library opens from Settings and returns there after a slot is freed',
    await manage.isHidden() && (await p.evaluate(() => window.__saved.shortcuts.length)) === 5, '');
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  if (results.some((r) => r.startsWith('FAIL'))) process.exitCode = 1;
  } catch (error) {
    console.error(await p.evaluate(() => ({
      title: document.querySelector('#draft-title')?.textContent,
      bubble: document.querySelector('#bubble')?.className,
      calls: window.__calls?.slice(-10),
    })), errs);
    throw error;
  } finally {
    await b.close();
    fs.rmSync(page, { force: true });
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
