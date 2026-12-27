// The chat's top bar never piles up (Back, who you're talking to, what it's doing), her
// chatter has its switches in Settings, and a newer version shows (and opens) there
const { chromium } = require('playwright');
const fs = require('fs');
const UI = __dirname + '/../../ui';
const handle = `(c, a) => {
  const st = window.__st || (window.__st = { talkGreetings: true, talkAgent: true, talkWellbeing: true, wander: true, perch: true, idleMinutes: 10, customAgents: [], connectedBuiltins: [], extraProjects: [] });
  if (c === 'get_settings') return { maxShortcuts: 6, ...st };
  if (c === 'get_agents') return [...st.connectedBuiltins.map(id => ({ id, name: id === 'pi' ? 'Pi' : 'Claude Code', available: true })), ...st.customAgents.map(a => ({ id: 'custom:' + a.id, name: a.name, available: true }))];
  if (c === 'agent_status' && a.id === 'custom:codex') {
    return { installed: true, signedIn: st.codexSignedIn !== false, canSignIn: true, how: 'Logged in using ChatGPT' };
  }
  if (c === 'save_settings') { Object.assign(st, a.settings); return null; }
}`;
(async () => {
  const b = await chromium.launch();
  const page = UI + '/__more.html';
  fs.writeFileSync(page, fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:340,room:800};window.__LUNA_MODE='chat';${fs.readFileSync(__dirname + '/mock.js', 'utf8')}</script><script src="chat.js"></script>`));
  const p = await (await b.newContext({ viewport: { width: 680, height: 900 } })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  const results = [];
  const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  await p.goto('file://' + page);
  await p.waitForTimeout(900);
  // the top bar with a long name and a long status, in the narrowest bubble
  const bar = await p.evaluate(() => {
    document.getElementById('summary-text').innerHTML = '<b>Claude</b> · Second Brain · main';
    const s = document.getElementById('status');
    s.textContent = 'Needs your OK';
    s.className = 'status ask';
    const box = (id) => document.getElementById(id).getBoundingClientRect();
    const a = box('btn-back'), c = box('context-summary'), t = box('status'), n = box('btn-new'), h = document.querySelector('.chat-head').getBoundingClientRect();
    return { apart: a.right <= c.left && c.right <= t.left && t.right <= n.left, inside: n.right <= h.right + 0.5, cut: document.getElementById('summary-text').scrollWidth > document.getElementById('summary-text').clientWidth };
  });
  check('top bar: Back, the name and the status never overlap; the name gives way', bar.apart && bar.inside && bar.cut, bar);
  // Settings: her chatter, as saved, and a switch saves on the tap
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
  await p.waitForTimeout(700);
  await p.locator('#glass').screenshot({ path: __dirname + '/out/grouped-luna-settings.png' });
  const on = await p.$$eval('#set-talk-greetings, #set-talk-agent, #set-talk-wellbeing', (l) => l.map((e) => e.checked));
  check('chatter: three switches, showing what is saved', on.length === 3 && on.every(Boolean), on);
  await p.click('label:has(#set-talk-wellbeing)');
  await p.waitForTimeout(200);
  check('a switch saves on the tap', (await p.evaluate(() => window.__st.talkWellbeing)) === false, await p.evaluate(() => window.__st));
  // the version, and a newer one when it is out
  check('version shows; nothing to get while she is up to date', (await p.textContent('#version')) === '0.1.0' && (await p.isHidden('#btn-update')), await p.textContent('#version'));
  await p.evaluate(() => window.__emit('update-available', { version: '0.2.0', url: 'https://github.com/tinkering-mosslax/Luna/releases/tag/v0.2.0' }));
  await p.waitForTimeout(100);
  check('a newer version: offered by its number', (await p.isVisible('#btn-update')) && (await p.textContent('#btn-update')).trim() === 'Get version 0.2.0', await p.textContent('#btn-update'));
  await p.click('#btn-update');
  const opened = await p.evaluate(() => (window.__calls || []).find((c) => c[0] === 'open_link'));
  check('tap: its release page opens', opened && opened[1].url.endsWith('/v0.2.0'), opened);
  const shortcut = p.getByRole('button', { name: 'Change Summon Shortcut' });
  await shortcut.click();
  await shortcut.press('Alt+Shift+K');
  await p.waitForFunction(() => window.__st.summonHotkey === 'Alt+Shift+K');
  check('Luna Settings saves a recorded summon shortcut', await shortcut.innerText() === 'Alt+Shift+K');
  await p.locator('#summon-shortcut-reset').click();
  await p.waitForFunction(() => window.__st.summonHotkey === 'Ctrl+Alt+L');
  check('Luna Settings does not include widget tools', await p.locator('#settings #install-widget-file').count() === 0);
  check('global Settings does not contain agent controls',
    await p.locator('#settings #agent-presets, #settings #set-idle').count() === 0);
  await p.evaluate(() => window.__emit('bubble-show', { mode: 'chat' }));
  await p.waitForFunction(() => document.getElementById('settings').hidden && document.getElementById('bubble').classList.contains('live'));
  const agents = p.locator('#chat-agent-management');
  if (!await p.locator('#context').evaluate(e => e.classList.contains('open'))) await p.click('#context-summary');
  check('Agent presets are visible and there is no duplicate Added Agents list', await agents.isVisible()
    && await agents.locator('#custom-agent-list').count() === 0
    && await agents.getByRole('button', { name: 'Mistral Vibe' }).isVisible()
    && await agents.getByRole('button', { name: 'GitHub Copilot' }).isVisible());
  check('Connect Your Own Agent is visible without a disclosure', await agents.getByRole('heading', { name: 'Connect Your Own Agent' }).isVisible() && await agents.locator('summary').count() === 0);
  const presets = agents.locator('#agent-presets');
  const pi = presets.getByRole('button', { name: 'Pi', exact: true });
  const claude = presets.getByRole('button', { name: 'Claude Code', exact: true });
  const codex = presets.getByRole('button', { name: 'Codex', exact: true });
  check('a fresh profile has no agent radios and all three presets are available',
    await p.locator('#sel-agent [role="radio"]').count() === 0 && !await pi.isDisabled() && !await claude.isDisabled() && !await codex.isDisabled());
  await pi.click();
  await p.locator('#sel-agent').getByRole('radio', { name: 'Pi', exact: true }).waitFor();
  await claude.click();
  await p.locator('#sel-agent').getByRole('radio', { name: 'Claude Code', exact: true }).waitFor();
  await codex.click();
  await p.locator('#sel-agent').getByRole('radio', { name: 'Codex', exact: true }).waitFor();
  check('added presets are dimmed and cannot be added twice', await pi.isDisabled() && await claude.isDisabled() && await codex.isDisabled());
  const order = await presets.locator('button').evaluateAll(buttons => buttons.map(b => ({ label: b.textContent, disabled: b.disabled })));
  check('connected presets move behind all unconnected presets',
    order.slice(0, -3).every(b => !b.disabled) && order.slice(-3).map(b => b.label).join() === 'Pi,Claude Code,Codex', order);
  const claudePill = p.locator('#sel-agent').getByRole('radio', { name: 'Claude Code', exact: true });
  await claudePill.click({ button: 'right', force: true });
  const menu = p.getByRole('menu', { name: 'Manage Claude Code' });
  await menu.evaluate(e => { e.dataset.testOriginal = 'yes'; });
  await claudePill.click({ button: 'right', force: true });
  check('a second right-click leaves the original menu open', await menu.getAttribute('data-test-original') === 'yes');
  const piPill = p.locator('#sel-agent').getByRole('radio', { name: 'Pi', exact: true });
  const codexPill = p.locator('#sel-agent').getByRole('radio', { name: 'Codex', exact: true });
  for (const [pill, expected] of [[piPill, 'Pi'], [codexPill, 'Codex'], [claudePill, 'Claude Code']]) {
    await pill.click({ button: 'right', force: true });
    const activeMenu = p.getByRole('menu', { name: `Manage ${expected}` });
    check(`switching to ${expected} reuses the open menu with one panel in the layout`,
      await activeMenu.getAttribute('data-test-original') === 'yes' &&
      await p.locator('#agent-pill-row .library-actions').count() === 1 &&
      await pill.getAttribute('aria-expanded') === 'true');
    check(`${expected} shows only its name and the common action when setup is not needed`,
      (await activeMenu.locator('.agent-context-status').innerText()) === expected &&
      await activeMenu.locator('.agent-context-note').isHidden() &&
      await activeMenu.getByRole('menuitem', { name: 'Disconnect…', exact: true }).count() === 1);
  }
  await p.evaluate(() => { window.__st.codexSignedIn = false; });
  await codexPill.click({ button: 'right', force: true });
  const codexMenu = p.getByRole('menu', { name: 'Manage Codex' });
  await codexMenu.getByRole('menuitem', { name: 'Sign In', exact: true }).waitFor();
  check('a required sign-in is shown without a redundant connection label',
    await codexMenu.getByText('Connected', { exact: true }).count() === 0 &&
    (await codexMenu.locator('.agent-context-note').innerText()) === 'Sign-In Required');
  await p.evaluate(() => { window.__st.codexSignedIn = true; });
  await claudePill.click({ button: 'right', force: true });
  await p.getByRole('menuitem', { name: 'Disconnect…', exact: true }).click();
  await p.getByRole('menuitem', { name: 'Cancel', exact: true }).click();
  await p.keyboard.press('Escape');
  check('Cancel keeps the connection', await claude.isDisabled());
  await claudePill.press('Shift+F10');
  await p.getByRole('menuitem', { name: 'Disconnect…', exact: true }).click();
  await p.getByRole('menuitem', { name: 'Disconnect Agent', exact: true }).click();
  await claudePill.waitFor({ state: 'detached' });
  check('disconnect removes only the selected agent and makes its preset available', !await claude.isDisabled() && await pi.isDisabled() && await codex.isDisabled());
  const name = agents.getByLabel('Display Name');
  await name.fill('My Example');
  await agents.getByLabel('Command or Executable Path').fill('my-agent');
  await agents.getByLabel('Arguments').fill('--acp');
  await agents.getByRole('button', { name: 'Connect Agent' }).click();
  await p.waitForFunction(() => window.__st.customAgents.some(a => a.name === 'My Example' && a.command === 'my-agent' && a.args === '--acp'));
  check('Connecting a custom agent saves the displayed name, command, and arguments', true);
  check('Project precedes Agent; there are no duplicate Agent sections',
    await p.locator('#sel-project').evaluate(el => Boolean(el.compareDocumentPosition(document.querySelector('#sel-agent')) & Node.DOCUMENT_POSITION_FOLLOWING)) &&
    await p.locator('#picker .group-title').getByText('Agents', { exact: true }).count() === 0);
  const idle = agents.locator('#set-idle');
  await p.waitForFunction(() => document.getElementById('set-idle').value === '10');
  const agentControls = { idle: await idle.inputValue(), codex: await agents.getByRole('button', { name: 'Codex', exact: true }).isVisible() };
  check('Chat has agent setup, including the saved idle value', agentControls.idle === '10' && agentControls.codex, agentControls);
  await idle.fill('12');
  await idle.press('Enter');
  await p.waitForFunction(() => window.__st.idleMinutes === 12);
  check('no errors', !errs.length, errs);
  console.log(results.join('\n'));
  const passed = results.every((r) => r.startsWith('PASS'));
  console.log(passed ? 'ALL PASS' : 'SOME FAILED');
  if (!passed) process.exitCode = 1;
  fs.unlinkSync(page);
  await b.close();
})();
