// Runs every interface test, one after another, and says which passed.
//   cd tests/ui && npm install && npx playwright install chromium && node run.js
// Or one of them: node bubbles.js
const { execFileSync } = require('child_process');
const fs = require('fs');
const path = require('path');
const tests = fs.readdirSync(__dirname).filter((f) => f.endsWith('.js') && !['run.js', 'mock.js'].includes(f)).sort();
let failed = 0;
for (const t of tests) {
  let out = '';
  try {
    out = execFileSync(process.execPath, [path.join(__dirname, t)], { encoding: 'utf8', timeout: 180000, stdio: ['ignore', 'pipe', 'pipe'] });
  } catch (e) {
    out = String(e.stdout || '') + String(e.stderr || e.message);
  }
  const ok = out.includes('ALL PASS');
  if (!ok) failed++;
  console.log(`${ok ? 'PASS' : 'FAIL'} ${t}`);
  if (!ok) console.log(out.split('\n').filter((l) => /^FAIL|Error/.test(l)).slice(0, 5).map((l) => '    ' + l).join('\n'));
}
console.log(failed ? `${failed} of ${tests.length} failed` : `all ${tests.length} passed`);
process.exit(failed ? 1 : 0);
