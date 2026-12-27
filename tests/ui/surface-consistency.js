// Every page on Luna's glass looks like the same surface: the same top edge and shade,
// the same Back, the same title, the same header height and rule, and the same section
// headings. Each page is opened in both themes, its header is measured, and its top edge
// is photographed; any page that differs from Chat is reported. Real Chat UI; mock host.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require('playwright');
const workspace = require('./fixtures/customize.cjs');
const ui = path.join(__dirname, '../../ui');
const fixture = path.join(ui, '__surface-consistency.html');

(async () => {
  const browser = await chromium.launch();
  const results = [];
  try {
    const mock = fs.readFileSync(path.join(__dirname, 'mock.js'), 'utf8');
    const setup = `
      window.__LUNA_MODE='chat';window.__LUNA_ANCHOR={side:'above',tail:210,room:720};
      const host = ${workspace.toString()};
      const root = 'D:/Luna/workspaces', at = (id) => root + '/' + id;
      const prefs = { maxShortcuts: 6, widgetWorkspaces: root, chatWidth: 380, chatHeight: 460,
        shortcuts: [{ name: 'To-do', kind: 'todo', target: 'D:/To-do.md', workspace: 'w-todo' }], archivedShortcuts: [] };
      const sel = (id, conversation) => ({ project: at(id), worktree: at(id), agent: 'pi', conversation });
      const home = { project: 'F:/Tinkering/Mosslax', worktree: 'F:/Tinkering/Mosslax', agent: 'pi', conversation: 'home' };
      window.__customize = { focus: 1, next: 10, serial: 0,
        drafts: { 'w-todo': { ws: { id: 'w-todo', path: at('w-todo'), name: 'To-do', adds: false } } },
        chats: { 2: { chat: 2, selection: sel('w-todo', 'todo-chat'), items: [{ id: 20, role: 'assistant', text: 'A reply.' }] } } };
      const info = (id, selection, title) => ({ id, selection, title, agentName: 'Pi', busy: false, unread: false, waitingForYou: false });
      window.__open = [info(1, home, 'Home chat'), info(2, sel('w-todo', 'todo-chat'), 'Sort the list')];
      const ordinary = (id) => ({ chat: id, chats: window.__open, selection: window.__open[id - 1].selection, busy: false,
        items: [{ id: 100 + id, role: 'assistant', text: 'Home transcript.' }] });
      window.__MOCK={handle(c,a){
        if (c === 'show_chat' && a.chat === 1) return ordinary(1);
        const result = host(c,a,prefs);
        if (result !== undefined) return result?.chat ? { ...result, chats: window.__open } : result;
        if(c==='get_agents') return [{ id:'pi', name:'Pi', available:true }];
        if(c==='get_settings') return structuredClone(prefs);
        if(c==='get_snapshot') return ordinary(1);
        if(c==='select') return ordinary(1);
        if(c==='widget_info') { const s=prefs.shortcuts[a.index];
          return {...s, widget: {kind:'launchCard', id:s.kind, destination:s.target, actionLabel:'Open'}}; }
      }};${mock}`;
    const source = fs.readFileSync(path.join(ui, 'chat.html'), 'utf8');
    fs.writeFileSync(fixture, source.replace('<script src="chat.js"></script>', () => `<script>${setup}</script><script src="chat.js"></script>`));

    for (const colorScheme of ['dark', 'light']) {
      const p = await browser.newPage({ colorScheme, reducedMotion: 'reduce', viewport: { width: 540, height: 820 } });
      const errors = [];
      p.on('pageerror', e => errors.push(e.message));
      p.setDefaultTimeout(6000);
      await p.goto(pathToFileURL(fixture).href);
      await p.locator('#bubble.live #messages').getByText('Home transcript.').waitFor();
      const settle = () => p.waitForTimeout(250);
      // What a page's header looks like, measured where it is drawn.
      const look = (name) => p.evaluate((name) => {
        const shown = [...document.querySelectorAll('.clip-inner > :is(.content, .sheet)')].find(el => {
          const s = getComputedStyle(el);
          return !el.hidden && s.visibility !== 'hidden' && Number(s.opacity) > 0.5 && s.display !== 'none'
            && (el.classList.contains('content') ? !document.querySelector('.sheet.open, #settings:not([hidden]), .fit:not([hidden])') : true);
        });
        if (!shown) return { name, missing: true };
        const head = shown.querySelector(':scope > .sheet-head, :scope > header.sheet-head');
        const s = (el, ...props) => el ? Object.fromEntries(props.map(k => [k, getComputedStyle(el)[k]])) : null;
        const back = head?.querySelector('.back-btn');
        const title = head?.querySelector('h2');
        const glass = document.getElementById('glass').getBoundingClientRect();
        const headBox = head?.getBoundingClientRect();
        const section = [...shown.querySelectorAll('.group-title')].find(t => { const r = t.getBoundingClientRect(); return r.width > 0 && r.left >= glass.left && r.right <= glass.right && t.nextElementSibling?.classList.contains('group') && t.nextElementSibling.getBoundingClientRect().height > 0; });
        return {
          name,
          surface: s(shown, 'backgroundColor', 'backgroundImage', 'boxShadow', 'borderTopWidth', 'filter', 'backdropFilter'),
          head: head && { ...s(head, 'backgroundColor', 'boxShadow', 'borderBottomWidth', 'borderBottomColor', 'paddingTop', 'paddingBottom'),
            top: Math.round(headBox.top - glass.top), height: Math.round(headBox.height) },
          back: back && { ...s(back, 'fontFamily', 'fontSize', 'fontWeight', 'color'), left: Math.round(back.getBoundingClientRect().left - glass.left),
            top: Math.round(back.getBoundingClientRect().top - glass.top) },
          title: title && s(title, 'fontFamily', 'fontSize', 'fontWeight', 'color', 'textTransform', 'letterSpacing'),
          section: section && s(section, 'fontFamily', 'fontSize', 'color', 'textTransform'),
          rows: section && (() => { const g = section.nextElementSibling, r = g?.firstElementChild; const b = (el) => el && el.getBoundingClientRect();
            return { title: Math.round(b(section).left - glass.left), group: g && Math.round(b(g).left - glass.left), groupRight: g && Math.round(glass.right - b(g).right),
              row: r && Math.round(b(r).left - glass.left), rowHeight: r && Math.round(b(r).height), gap: g && Math.round(b(g).top - b(section).bottom) }; })(),
        };
      }, name);
      const strip = async () => {
        const g = await p.locator('#glass').boundingBox();
        // The top edge and the shade just below it, away from the header's words.
        return p.screenshot({ clip: { x: Math.round(g.x + g.width - 40), y: Math.round(g.y), width: 24, height: 6 } });
      };
      const analyzer = async (a, b) => p.evaluate(async ([a, b]) => {
        const lum = async (b64) => {
          const img = new Image(); img.src = 'data:image/png;base64,' + b64; await img.decode();
          const c = Object.assign(document.createElement('canvas'), { width: img.width, height: img.height });
          const x = c.getContext('2d'); x.drawImage(img, 0, 0);
          const d = x.getImageData(0, 0, img.width, img.height).data, rows = [];
          for (let y = 0; y < img.height; y++) {
            let sum = 0;
            for (let i = 0; i < img.width; i++) { const k = 4 * (y * img.width + i); sum += 0.2126 * d[k] + 0.7152 * d[k + 1] + 0.0722 * d[k + 2]; }
            rows.push(sum / img.width);
          }
          return rows;
        };
        const ra = await lum(a), rb = await lum(b);
        return { diff: Math.max(...ra.map((v, i) => Math.abs(v - rb[i]))), a: ra.map(v => v.toFixed(1)), b: rb.map(v => v.toFixed(1)) };
      }, [a.toString('base64'), b.toString('base64')]);

      const pages = [];
      const record = async (name) => { await settle(); pages.push({ ...(await look(name)), strip: await strip() });
        if (process.env.SURFACE_SHOTS) { const g = await p.locator('#glass').boundingBox(); const dir = path.join(__dirname, 'out', 'surfaces'); fs.mkdirSync(dir, { recursive: true });
          await p.screenshot({ path: path.join(dir, `${colorScheme}-${String(pages.length).padStart(2, '0')}.png`), clip: { x: Math.floor(g.x) - 2, y: Math.floor(g.y) - 2, width: Math.ceil(g.width) + 4, height: Math.ceil(g.height) + 4 } }); } };

      await record('Chat');
      await p.click('#context-summary');
      await record('Chat → Chat With');
      await p.click('#btn-picker-close');
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'settings' }));
      await p.locator('#settings:not([hidden])').waitFor();
      await record('Luna Settings');
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget:0' }));
      await p.locator('#w-open').waitFor();
      await record('To-do');
      await p.click('#btn-widget-settings');
      await p.locator('#widget-prefs').getByRole('button', { name: 'Chats', exact: true }).waitFor();
      await record('To-do → Widget Settings');
      // Every row on the page starts its words at the same place as its neighbours.
      const starts = await p.evaluate(() => [...document.querySelectorAll('#widget-prefs .widget-edit-action')].map(r => Math.round(r.querySelector('.bubble-name').getBoundingClientRect().left)));
      if (new Set(starts).size !== 1) results.push(`FAIL ${colorScheme}: Widget Settings rows start their words at ${starts.join(', ')}`);
      await p.locator('#widget-prefs').getByRole('button', { name: 'Chats', exact: true }).click();
      await p.locator('#widget-chats .open-chat-pick').first().waitFor();
      await record('To-do → Chats (Chat With)');
      await p.locator('#widget-chats .open-chat-pick').first().click();
      await p.locator('#messages').getByText('A reply.').waitFor();
      await record('To-do → a conversation');
      await p.evaluate(() => window.__emit('bubble-show', { mode: 'widget-draft' }));
      await p.locator('#create-widget').waitFor();
      await record('New Widget');
      await p.click('#open-draft-chats');
      await p.locator('#draft-chats').waitFor();
      await record('New Widget → Chats');
      await p.click('#draft-back');
      await p.click('#create-widget');
      await p.locator('#draft-body input').waitFor();
      await record('New Widget → naming');
      await p.click('#draft-back');
      await p.click('#widget-library');
      await p.locator('#widget-library-page').waitFor();
      await record('New Widget → Widget Library');
      await p.click('#draft-back');
      await p.click('#add-website');
      await record('New Widget → Add Website');

      const [chat] = pages;
      const keys = ['surface', 'title', 'section'];
      for (const page of pages) {
        if (page.missing) { results.push(`FAIL ${colorScheme}: ${page.name} :: not visible`); continue; }
        const problems = [];
        const edge = await analyzer(page.strip, chat.strip);
        if (edge.diff > 1.5) problems.push(`top edge/shade differs from Chat (${edge.diff.toFixed(1)}: ${edge.a.join(' ')} vs ${edge.b.join(' ')})`);
        for (const k of keys) {
          if (!page[k] || !chat[k]) continue;
          for (const [prop, v] of Object.entries(page[k])) {
            if (k === 'title' && !chat.title) continue;
            if (chat[k][prop] !== v) problems.push(`${k}.${prop} ${v} vs Chat ${chat[k][prop]}`);
          }
        }
        // The chat's header has the chip in the middle, not a title: compare Back and the
        // header's own box with every other page instead.
        const ref = pages.find(x => x.name === 'Chat → Chat With');
        if (page.back && ref.back) for (const [prop, v] of Object.entries(page.back)) if (ref.back[prop] !== v) problems.push(`back.${prop} ${v} vs ${ref.back[prop]}`);
        if (page.head && ref.head) for (const prop of ['backgroundColor', 'boxShadow', 'borderBottomWidth', 'top', 'height']) {
          if (Math.abs((Number(page.head[prop]) || 0) - (Number(ref.head[prop]) || 0)) > 1 || (isNaN(Number(page.head[prop])) && page.head[prop] !== ref.head[prop])) problems.push(`head.${prop} ${page.head[prop]} vs ${ref.head[prop]}`);
        }
        const settings = pages.find(x => x.name === 'Luna Settings');
        if (page.rows && settings.rows) for (const prop of ['title', 'group', 'groupRight', 'row', 'gap']) if (page.rows.row !== null && page.rows.rowHeight && page.rows[prop] !== settings.rows[prop]) problems.push(`sections.${prop} ${page.rows[prop]} vs Luna Settings ${settings.rows[prop]}`);
        if (page.title && ref.title) for (const [prop, v] of Object.entries(page.title)) if (ref.title[prop] !== v) problems.push(`title.${prop} ${v} vs ${ref.title[prop]}`);
        results.push(`${problems.length ? 'FAIL' : 'PASS'} ${colorScheme}: ${page.name}${problems.length ? ' :: ' + problems.join('; ') : ''}  [head ${page.head?.top}+${page.head?.height}, back ${page.back?.left},${page.back?.top}, rows ${JSON.stringify(page.rows)}]`);
      }
      if (errors.length) results.push(`FAIL ${colorScheme}: page errors :: ${errors.join(' | ')}`);
      await p.close();
    }
  } finally {
    fs.rmSync(fixture, { force: true });
    await browser.close();
  }
  console.log(results.join('\n'));
  const failed = results.some(r => r.startsWith('FAIL'));
  console.log(failed ? 'SOME FAILED' : 'ALL PASS');
  assert(!failed);
})().catch(e => { console.error(e); process.exitCode = 1; });
