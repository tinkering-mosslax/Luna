// Runs every interface test, one after another, and says which passed.
//   cd tests/ui && npm install && npx playwright install chromium && node run.js
// Or one of them: node bubbles.js
const { execFileSync } = require('child_process');
const fs = require('fs');
const path = require('path');
const optional = new Set(['due.js', 'due-bubble.js', 'kinds.js', 'tabs.js', 'when-test.js']);
const includeOptional = !!process.env.LUNA_TEST_KINDS;
const tests = fs.readdirSync(__dirname).filter((f) => f.endsWith('.js') &&
  !['run.js', 'mock.js'].includes(f) && (includeOptional || !optional.has(f))).sort();
let failed = 0;
for (const t of tests) {
  let out = '';
  let ok = false;
  try {
    // Page motion captures hundreds of screenshots and can exceed five minutes
    // while still making progress. Leave the ordinary watchdog unchanged.
    const timeout = (t === 'page-motion.js' ? 15 : 5) * 60_000;
    out = execFileSync(process.execPath, [path.join(__dirname, t)], { encoding: 'utf8', timeout, stdio: ['ignore', 'pipe', 'pipe'] });
    ok = out.trimEnd().split(/\r?\n/).at(-1) === 'ALL PASS';
  } catch (e) {
    out = [e.stdout, e.stderr, e.message].filter(Boolean).join('\n');
  }
  if (!ok) failed++;
  console.log(`${ok ? 'PASS' : 'FAIL'} ${t}`);
  if (!ok) {
    // Keep the failing locator and call log, not just Playwright's error type.
    const lines = out.trimEnd().split(/\r?\n/);
    console.log(out.trim() ? lines.slice(-60).map((line) => '    ' + line).join('\n') : '    No passing summary');
  }
}
console.log(failed ? `${failed} of ${tests.length} failed` : `${tests.length} passed${includeOptional ? ' (including standalone To-do)' : ' (core only)'}`);
process.exit(failed ? 1 : 0);
