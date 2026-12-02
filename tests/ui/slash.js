// "/" is whatever the agent offers: its settings with choices, its commands with their hints
const path = require('path');
const OUT = path.join(__dirname, 'out'); // (screenshots, for a look)
require('fs').mkdirSync(OUT, { recursive: true });
const { chromium } = require('playwright');
const fs = require('fs');
const UI = path.join(__dirname, '..', '..', 'ui');
(async () => {
  const b = await chromium.launch();
  const mock = fs.readFileSync(__dirname + '/mock.js', 'utf8');
  const handle = `(c, a) => {
    if (c === 'get_agents') return [{ id: 'pi', name: 'Pi', available: true, conversations: true, canDelete: true, commands: true },
      { id: 'claude', name: 'Claude Code', available: true, conversations: true, canDelete: true, commands: true },
      { id: 'custom:aider', name: 'Aider', available: true, conversations: false, canDelete: false, commands: false }];
    if (c === 'list_commands') return [
      { name: 'model', description: 'Select a model', hint: '[provider/model]', current: 'anthropic/opus',
        choices: [{ value: 'anthropic/sonnet', name: 'Sonnet', detail: 'anthropic' }, { value: 'anthropic/opus', name: 'Opus', detail: 'anthropic' }, { value: 'openai/gpt', name: 'GPT', detail: 'openai' }] },
      { name: 'compact', description: 'Compact the current context', hint: '[instructions]' },
      { name: 'skill:review', description: 'Review the changes', hint: '' }];
  }`;
  fs.writeFileSync(UI + '/__s.html', fs.readFileSync(UI + '/chat.html', 'utf8').replace('<script src="chat.js"></script>', `<script>window.__MOCK={handle:${handle}};window.__LUNA_ANCHOR={side:'above',tail:190};window.__LUNA_MODE='chat';${mock}</script><script src="chat.js"></script>`));
  const results = [];
  const check = (name, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${name}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
  for (const scheme of ['dark', 'light']) {
    const p = await (await b.newContext({ viewport: { width: 380, height: 520 }, colorScheme: scheme, deviceScaleFactor: 2 })).newPage();
    const errs = []; p.on('pageerror', (e) => errs.push(e.message));
    await p.goto('file://' + UI + '/__s.html'); await p.waitForTimeout(900);
    const rows = () => p.$$eval('#cmd-list .opt, #cmd-list .note', (l) => l.map((e) => e.innerText.replace(/\s+/g, ' ').trim()));
    const sent = () => p.evaluate(() => window.__calls.filter((c) => c[0] === 'send_message').map((c) => c[1].text));
    check('placeholder offers commands', (await p.$eval('#input', (e) => e.placeholder)) === 'Ask Pi · / for commands', await p.$eval('#input', (e) => e.placeholder));
    await p.type('#input', '/'); await p.waitForTimeout(300);
    let r = await rows();
    check('"/" lists the agent\'s own, in its order, a setting saying what it\'s on', r[0] === '/model Select a model · now Opus' && r[2].startsWith('/skill:review'), r);
    await p.screenshot({ path: OUT + `/slash-${scheme}.png` });
    await p.press('#input', 'Enter'); await p.waitForTimeout(200);
    r = await rows();
    check('a setting shows its choices, the one in use first', r[0] === 'Opus anthropic · in use' && r.length === 3, r);
    await p.screenshot({ path: OUT + `/slash-choices-${scheme}.png` });
    await p.type('#input', 'gp'); await p.waitForTimeout(150);
    check('choices filter as you type', JSON.stringify(await rows()) === JSON.stringify(['GPT openai']), await rows());
    await p.press('#input', 'Enter'); await p.waitForTimeout(250);
    check('a choice goes straight to the agent', JSON.stringify(await sent()) === JSON.stringify(['/model openai/gpt']) && (await p.$eval('#input', (e) => e.value)) === '', await sent());
    await p.type('#input', '/comp'); await p.waitForTimeout(150);
    await p.press('#input', 'Tab'); await p.waitForTimeout(200);
    check('a command that takes words shows what it takes', JSON.stringify(await rows()) === JSON.stringify(['[instructions]']) && (await p.$eval('#input', (e) => e.value)) === '/compact ', await rows());
    await p.type('#input', 'keep the plan'); await p.waitForTimeout(150);
    check('and steps aside as you type them', await p.$eval('#cmd-list', (e) => e.hidden), await rows());
    await p.press('#input', 'Enter'); await p.waitForTimeout(250);
    check('it goes as typed', (await sent()).pop() === '/compact keep the plan', await sent());
    await p.fill('#input', '/model zzz'); await p.dispatchEvent('#input', 'input'); await p.waitForTimeout(150);
    check('no choice matches: it says Enter sends it as typed', JSON.stringify(await rows()) === JSON.stringify(['No match · Enter sends it as typed']), await rows());
    await p.press('#input', 'Enter'); await p.waitForTimeout(250);
    check('and it does (the agent answers for itself)', (await sent()).pop() === '/model zzz', await sent());
    // an agent with no commands says so
    await p.click('#context-summary'); await p.waitForTimeout(400);
    await p.click('#sel-agent button[data-agent="custom:aider"]'); await p.waitForTimeout(400);
    await p.click('#btn-picker-close'); await p.waitForTimeout(400);
    check('one-message agent: plain placeholder', (await p.$eval('#input', (e) => e.placeholder)) === 'Ask Aider', await p.$eval('#input', (e) => e.placeholder));
    await p.type('#input', '/'); await p.waitForTimeout(200);
    check('and "/" says why there are no commands', JSON.stringify(await rows()) === JSON.stringify(['Aider takes one message at a time, so it has no commands here']), await rows());
    check(`${scheme}: no errors`, !errs.length, errs);
  }
  console.log(results.join('\n')); console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
  fs.unlinkSync(UI + '/__s.html'); await b.close();
})();
