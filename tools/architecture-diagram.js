// Luna's architecture as a diagram: docs/architecture.svg, drawn from the description
// below. Change the description whenever the architecture changes, then run
//   node tools/architecture-diagram.js
// The browser suite's architecture-diagram.js check fails while the saved image differs
// from what this draws. No dependencies: plain SVG, laid out by hand.
const fs = require('fs');
const path = require('path');

const OUT = path.join(__dirname, '..', 'docs', 'architecture.svg');

// ---------- the description ----------

// Columns: what's on screen, Luna's Rust host, and what lives outside her. Each host
// module sits level with what it talks to, so most arrows run straight across.
const COLUMN = { screen: 30, host: 470, outside: 950 };
const WIDTH = 300;
const ROW = [110, 222, 334, 446, 558, 670];

const groups = [
  { col: 'screen', title: 'On screen' },
  { col: 'host', title: 'Rust host (src-tauri/src)', note: 'lib.rs routes every command and event to these modules.' },
  { col: 'outside', title: 'Outside Luna' },
];

const boxes = {
  luna: { col: 'screen', row: 0, title: 'Luna on the desktop', lines: ['cat_native/: sprite, menu, notices;', '+ when there is room; widget popup', 'summon; exclusive-display move'] },
  panel: { col: 'screen', row: 1, title: 'Chat, Settings and widget sheets', lines: ['ui/chat.js: shell, Chat manages agents', 'Library manages widgets and downloads', 'shared chat picker; widget height cache'] },
  page: { col: 'screen', row: 2, title: 'Widget page', lines: ['a kind\'s view.html in a sealed', 'iframe, with ui/kinds/kit.js', 'optional luna.site messages via host'] },
  worker: { col: 'screen', row: 3, title: 'Background pages', lines: ['hidden ui/worker.html: allowed', 'widgets\' pages in sealed iframes'] },

  lib: { col: 'host', row: 0, title: 'lib.rs + bubble.rs + approval.rs', lines: ['startup, settings and shortcuts;', 'places windows; routes Chat Find keys;', 'atomic widget revision activation'] },
  agent: { col: 'host', row: 1, title: 'agent.rs + widget_edit.rs', lines: ['per-chat agents, approvals, Open chats;', 'tool-less widget editor; scoped agent jobs;', 'approved local builds; one low-disk retry'] },
  host: { col: 'host', row: 2, title: 'widget_host.rs + widget_net.rs', lines: ['file, preferences and HTTPS by bubble;', 'signed-in WebView2 with exact-origin grant;', 'background.rs: allowed pages, cache'] },
  kinds: { col: 'host', row: 3, title: 'kinds.rs + kind_animation.rs', lines: ['serves sealed widget pages;', 'serves cached review snapshots'] },
  package: { col: 'host', row: 4, title: 'kind_package.rs', lines: ['checks selected .lunawidget files;', 'stages installs and updates'] },
  reminders: { col: 'host', row: 5, title: 'reminders.rs + widget_notices.rs', lines: ['checklist times, to-do count; notices;', 'widget_bubble.rs: messages over Luna'] },

  config: { col: 'outside', row: 0, title: 'config.json + widgets.json', lines: ['settings and shortcut commits in config;', 'widgets.json projects active and archived;', 'widget-workspaces: one draft per chat'] },
  agents: { col: 'outside', row: 1, title: 'Agent connections', lines: ['Chat: connected Pi, Claude, ACP (stdio);', 'terminal history by folder; widget broker', 'uses Pi or Claude with no tools'] },
  apps: { col: 'outside', row: 2, title: 'Browser and apps', lines: ['websites open in the browser;', 'apps launch directly'] },
  widgets: { col: 'outside', row: 3, title: '%APPDATA%\\luna\\kinds', lines: ['one folder per widget: kind.json,', 'widget UI, controls and optional site script'] },
  downloads: { col: 'outside', row: 4, title: 'Downloads', lines: ['widget downloads, .lunawidget;', 'moved to the Recycle Bin once added'] },
  files: { col: 'outside', row: 5, title: 'Documents\\Luna', lines: ['each bubble\'s kept file', '(a checklist, notes, ...)'] },
};

// Arrows: from box, to box, a few words. Sides default to right -> left; `at` places an
// end along its side; `via` bends it through the gap at that x (`labelY`: where its label
// sits on that run, clear of the rows); `both`: it goes both ways.
const arrows = [
  { from: 'luna', to: 'lib', label: 'menu, status', both: true },
  { from: 'panel', to: 'lib', label: 'show, tuck, pending cards', toAt: 0.75, both: true },
  { from: 'page', to: 'panel', label: 'luna.* bridge', fromSide: 'top', toSide: 'bottom', both: true },
  { from: 'worker', to: 'host', label: 'tick, fetch, cache', toAt: 0.8, both: true },
  { from: 'lib', to: 'config', label: 'save, load', both: true },
  { from: 'agent', to: 'agents', label: 'chat / bounded edit', both: true },
  { from: 'host', to: 'apps', label: 'open, or host site', fromAt: 0.3, toAt: 0.3 },
  { from: 'host', to: 'kinds', label: 'which widget', fromSide: 'bottom', toSide: 'top' },
  { from: 'kinds', to: 'widgets', label: 'read, recycle', fromAt: 0.3, toAt: 0.3 },
  { from: 'package', to: 'downloads', label: 'read, recycle', fromAt: 0.75, toAt: 0.75 },
  { from: 'package', to: 'widgets', label: 'install', fromAt: 0.3, toAt: 0.75, via: 880, labelY: 532 },
  { from: 'reminders', to: 'files', label: 'checklists', fromAt: 0.3, toAt: 0.3 },
  { from: 'reminders', to: 'config', label: 'notices', fromAt: 0.75, toAt: 0.75, via: 850, labelY: 196 },
  { from: 'host', to: 'files', label: 'kept file', fromAt: 0.75, toAt: 0.75, via: 915, labelY: 644, both: true },
];

// ---------- drawing ----------

const INK = '#1c1c21';
const MUTED = '#626269';
const FILL = '#f3f3f7';
const LINE_H = 15;

const esc = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
const height = (b) => 30 + b.lines.length * LINE_H;
const frame = (b) => ({ x: COLUMN[b.col], y: ROW[b.row], w: WIDTH, h: height(b) });

// a point on one side of a box, `at` of the way along it
function side(b, which, at = 0.5) {
  const f = frame(b);
  if (which === 'left') return [f.x, f.y + f.h * at];
  if (which === 'right') return [f.x + f.w, f.y + f.h * at];
  if (which === 'top') return [f.x + f.w * at, f.y];
  return [f.x + f.w * at, f.y + f.h];
}

function draw() {
  const out = [];
  const W = COLUMN.outside + WIDTH + 30, H = 823;
  const groupTop = 74, groupBottom = ROW.at(-1) + 60 + 36;
  out.push(`<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" font-family="Manrope, 'Segoe UI', sans-serif">`);
  out.push(`<defs><marker id="head" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0 0 10 5 0 10z" fill="${MUTED}"/></marker></defs>`);
  out.push(`<rect width="${W}" height="${H}" fill="#ffffff"/>`);
  out.push(`<text x="30" y="40" font-size="20" font-weight="700" fill="${INK}">Luna architecture</text>`);
  out.push(`<text x="30" y="60" font-size="12" fill="${MUTED}">Drawn by tools/architecture-diagram.js. Update it with every architecture change (see AGENTS.md).</text>`);
  for (const g of groups) {
    const x = COLUMN[g.col] - 14, w = WIDTH + 28;
    out.push(`<rect x="${x}" y="${groupTop}" width="${w}" height="${groupBottom - groupTop}" rx="14" fill="#fafafc" stroke="#d8d8de"/>`);
    out.push(`<text x="${x + 14}" y="${groupTop + 22}" font-size="12" font-weight="700" letter-spacing="0.06em" fill="${MUTED}">${esc(g.title.toUpperCase())}</text>`);
    if (g.note) out.push(`<text x="${x + 14}" y="${groupBottom - 12}" font-size="11" fill="${MUTED}">${esc(g.note)}</text>`);
  }
  for (const a of arrows) {
    const [x1, y1] = side(boxes[a.from], a.fromSide || 'right', a.fromAt);
    const [x2, y2] = side(boxes[a.to], a.toSide || 'left', a.toAt);
    // straight, or bent at `via`: across, down (or up) the gap, across again
    const points = a.via ? [[x1, y1], [a.via, y1], [a.via, y2], [x2, y2]] : [[x1, y1], [x2, y2]];
    const start = a.both ? ' marker-start="url(#head)"' : '';
    out.push(`<polyline points="${points.map((pt) => pt.join(',')).join(' ')}" fill="none" stroke="${MUTED}" stroke-width="1.4"${start} marker-end="url(#head)"/>`);
    // the label sits on the middle of the arrow (of its run down the gap, if it bends)
    const [mx, my] = a.via ? [a.via, a.labelY ?? (y1 + y2) / 2] : [(x1 + x2) / 2, (y1 + y2) / 2];
    const w = a.label.length * 6.2 + 12;
    out.push(`<rect x="${mx - w / 2}" y="${my - 9}" width="${w}" height="18" rx="9" fill="#ffffff" stroke="#e4e4ea"/>`);
    out.push(`<text x="${mx}" y="${my + 4}" font-size="11" text-anchor="middle" fill="${MUTED}">${esc(a.label)}</text>`);
  }
  for (const b of Object.values(boxes)) {
    const f = frame(b);
    out.push(`<rect x="${f.x}" y="${f.y}" width="${f.w}" height="${f.h}" rx="10" fill="${FILL}" stroke="${INK}" stroke-width="1.2"/>`);
    out.push(`<text x="${f.x + 14}" y="${f.y + 21}" font-size="14" font-weight="700" fill="${INK}">${esc(b.title)}</text>`);
    b.lines.forEach((line, i) => out.push(`<text x="${f.x + 14}" y="${f.y + 21 + (i + 1) * LINE_H}" font-size="12" fill="${MUTED}">${esc(line)}</text>`));
  }
  out.push(`<text x="30" y="804" font-size="12" fill="${MUTED}">accounts/: Luna owns sign-in, per-widget grants, confirmations and provider calls; Mail and Calendar widgets own their pages. Calendar edits, Tasks and Drive are offline designs.</text>`);
  out.push('</svg>');
  return out.join('\n') + '\n';
}

if (require.main === module) {
  fs.writeFileSync(OUT, draw());
  console.log(`wrote ${path.relative(process.cwd(), OUT)}`);
}
module.exports = { draw, OUT };
