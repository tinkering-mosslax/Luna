// tools/pack-widget.js packs a widget folder the way Luna reads it: format 1, the folder's
// name as id, every file (subfolders too) in base64, hidden files left out; and it refuses
// a folder that isn't a widget. No browser needed.
const fs = require('fs');
const os = require('os');
const path = require('path');
const { pack } = require('../../tools/pack-widget.js');

const results = [];
const check = (n, ok, got) => results.push(`${ok ? 'PASS' : 'FAIL'} ${n}${ok ? '' : ' :: ' + JSON.stringify(got)}`);
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'luna-pack-'));
const widget = path.join(root, 'notes');
fs.mkdirSync(path.join(widget, 'fonts'), { recursive: true });
fs.writeFileSync(path.join(widget, 'kind.json'), JSON.stringify({ name: 'Notes', file: 'Notes.md', version: 3 }));
fs.writeFileSync(path.join(widget, 'view.html'), '<p>notes</p>');
fs.writeFileSync(path.join(widget, 'fonts', 'a.woff2'), Buffer.from([0, 1, 2, 255]));
fs.writeFileSync(path.join(widget, '.DS_Store'), 'hidden');

const packed = pack(widget);
const json = JSON.parse(packed.text);
check('packs format 1 with the folder name as id', json.luna === 1 && json.id === 'notes' && packed.version === 3, json);
check('every file goes in, by its path, hidden ones left out',
  JSON.stringify(Object.keys(json.files).sort()) === JSON.stringify(['fonts/a.woff2', 'kind.json', 'view.html']), Object.keys(json.files));
check('files round-trip as base64', Buffer.from(json.files['fonts/a.woff2'], 'base64').equals(Buffer.from([0, 1, 2, 255])), '');

const refused = (label, setup) => {
  const dir = path.join(root, label);
  fs.mkdirSync(dir, { recursive: true });
  setup(dir);
  try { pack(dir); return false; } catch (_) { return true; }
};
check('refuses a folder without view.html', refused('no-page', (d) => fs.writeFileSync(path.join(d, 'kind.json'), '{"version":1}')), '');
check('refuses a kind.json without a version', refused('no-version', (d) => {
  fs.writeFileSync(path.join(d, 'kind.json'), '{"name":"x"}');
  fs.writeFileSync(path.join(d, 'view.html'), 'x');
}), '');
check('refuses a folder name that can\'t be an id', refused('Not An Id', (d) => {
  fs.writeFileSync(path.join(d, 'kind.json'), '{"version":1}');
  fs.writeFileSync(path.join(d, 'view.html'), 'x');
}), '');

fs.rmSync(root, { recursive: true, force: true });
console.log(results.join('\n'));
console.log(results.every((r) => r.startsWith('PASS')) ? 'ALL PASS' : 'SOME FAILED');
process.exit(results.every((r) => r.startsWith('PASS')) ? 0 : 1);
