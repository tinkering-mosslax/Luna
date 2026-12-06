// Pack a widget folder into one .lunawidget file, the download Luna lists in Settings →
// Add a bubble (see src-tauri/src/kind_package.rs, which reads it with the same rules).
//   node tools/pack-widget.js <widget folder> [output folder]
// The folder's name is the widget's id. It needs kind.json and view.html; every other
// file beside them (scripts, styles, pictures, fonts in subfolders) goes in too, except
// hidden ones (.git, .DS_Store). Raise kind.json's "version" before packing an update.
const fs = require('fs');
const path = require('path');

const FORMAT = 1; // the .lunawidget format Luna reads ("luna" in the file)
const MAX_BYTES = 4 * 1024 * 1024;
const MAX_FILES = 64;

const validId = (id) => /^[a-z0-9-]{1,40}$/.test(id);
// a path inside the folder: no empty, hidden or parent parts, no drive or backslash
const safeRelative = (p) => p.length > 0 && p.length <= 200 &&
  p.split('/').every((part) => part && !part.startsWith('.') && !/[\\:]/.test(part));

function pack(folder) {
  const id = path.basename(path.resolve(folder));
  if (!validId(id)) throw new Error(`"${id}" can't be a widget id: use lowercase letters, digits and dashes.`);
  const files = {};
  const walk = (dir, prefix) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true }).sort((a, b) => a.name.localeCompare(b.name))) {
      if (entry.name.startsWith('.')) continue;
      const rel = prefix ? `${prefix}/${entry.name}` : entry.name;
      if (entry.isDirectory()) walk(path.join(dir, entry.name), rel);
      else if (entry.isFile()) {
        if (!safeRelative(rel)) throw new Error(`"${rel}" can't be in a widget.`);
        files[rel] = fs.readFileSync(path.join(dir, entry.name)).toString('base64');
      }
    }
  };
  walk(folder, '');
  for (const required of ['kind.json', 'view.html']) {
    if (!files[required]) throw new Error(`A widget needs ${required}.`);
  }
  const manifest = JSON.parse(Buffer.from(files['kind.json'], 'base64').toString('utf8'));
  if (!Number.isInteger(manifest.version) || manifest.version < 1) throw new Error('kind.json needs a "version" of 1 or more.');
  if (Object.keys(files).length > MAX_FILES) throw new Error(`A widget can have at most ${MAX_FILES} files.`);
  const text = JSON.stringify({ luna: FORMAT, id, files });
  if (Buffer.byteLength(text) > MAX_BYTES) throw new Error('The widget is over 4 MB once packed.');
  return { id, version: manifest.version, text };
}

if (require.main === module) {
  const [folder, out = '.'] = process.argv.slice(2);
  if (!folder) {
    console.error('Usage: node tools/pack-widget.js <widget folder> [output folder]');
    process.exit(2);
  }
  try {
    const { id, version, text } = pack(folder);
    const file = path.join(out, `${id}.lunawidget`);
    fs.writeFileSync(file, text);
    console.log(`wrote ${file} (${id}, version ${version})`);
  } catch (err) {
    console.error(err.message);
    process.exit(1);
  }
}
module.exports = { pack, FORMAT };
