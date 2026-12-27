// A host double for Customize navigation. Draft validation/install belongs to Rust tests.
// Inline this function in the browser document (it has no Node dependencies).
module.exports = function customizeHost(cmd, args, prefs) {
  const root = 'D:/Luna/workspaces';
  const h = window.__customize ||= { drafts: {}, chats: {}, focus: 1, next: 1, serial: 0 };
  const chats = () => Object.values(h.chats).map(c => ({ id: c.chat, selection: c.selection,
    title: c.selection.conversation || 'New Conversation', agentName: c.selection.agent }));
  const snapshot = c => structuredClone({ ...c, chats: chats() });
  if (cmd === 'widget_workspace') {
    if (args.draft) return h.drafts[args.draft]?.ws;
    const sc = args.scope && prefs.shortcuts.find(s => (s.kind || '') === args.scope[0] && s.target === args.scope[1]);
    if (!sc && !args.intake) throw Error('Widget not found');
    if (sc?.workspace && h.drafts[sc.workspace]) return h.drafts[sc.workspace].ws;
    const id = sc?.workspace || `mock-${++h.serial}`;
    if (sc) sc.workspace = id;
    const ws = { id, path: `${root}/${id}`, name: sc?.name || args.intake.name, adds: !sc };
    h.drafts[id] = { ws, intake: args.intake, change: null };
    return ws;
  }
  if (cmd === 'widget_draft') {
    const d = h.drafts[args.id];
    if (!d) throw Error('Draft not found');
    // as the host: each chat of a widget on Luna has its own draft; a new widget is one
    const change = d.ws.adds ? d.change : d.byChat?.[args.chat];
    return { adds: d.ws.adds, changes: [...(d.ws.adds && d.intake?.opens ? [`Opens: ${d.intake.opens}`] : []), ...(change?.lines || [])],
      problems: [], fingerprint: `draft-${h.serial}`, preview: change?.preview, card: change?.card, name: change?.name, asks: !!change?.asks, network: change?.network || [], background: false };
  }
  if (cmd === 'widget_drafts') return Object.values(h.drafts).filter(d => d.ws.adds).reverse()
    .map(d => ({ id: d.ws.id, path: d.ws.path, name: d.ws.name }));
  if (cmd === 'delete_conversation' && args.cwd.startsWith(root)) {
    const c = Object.values(h.chats).find(c => c.selection.conversation === args.id && c.selection.worktree === args.cwd);
    if (c) delete h.chats[c.chat];
    return null;
  }
  if (cmd === 'widget_draft_forget') {
    if (!h.drafts[args.id]?.ws.adds) throw Error("That's a widget's own Customize folder.");
    delete h.drafts[args.id];
    return null;
  }
  if (cmd === 'widget_draft_discard') { const d = h.drafts[args.id]; if (d.ws.adds) d.change = null; else delete d.byChat?.[args.chat]; return null; }
  if (cmd === 'widget_draft_keep') {
    const d = h.drafts[args.id];
    const change = d.ws.adds ? d.change : d.byChat?.[args.chat];
    if (args.fingerprint !== `draft-${h.serial}` || (change?.asks && !args.allow)) throw Error('Draft changed');
    let sc = prefs.shortcuts.find(s => s.workspace === args.id);
    if (d.ws.adds && !sc) {
      sc = { workspace: args.id, name: d.ws.name, target: d.intake?.opens || `D:/${d.ws.name}.json`, kind: '', launchLabel: 'Open' };
      prefs.shortcuts.push(sc);
      (prefs.menuOrder ||= []).push(sc.target);
    }
    const patch = change?.patch || {};
    if (patch.features) patch.features = { ...sc.features, ...patch.features };
    Object.assign(sc, patch);
    d.ws.adds = false;
    d.change = null;
    delete d.byChat?.[args.chat];
    return { kind: sc.kind, target: sc.target };
  }
  if (cmd === 'get_worktrees' && args.path.startsWith(root)) return [{ path: args.path, name: args.path }];
  if (cmd === 'show_chat' && h.chats[args.chat]) { h.focus = args.chat; return snapshot(h.chats[h.focus]); }
  if (cmd === 'close_chat' && h.chats[args.chat]) {
    const selection = h.chats[args.chat].selection;
    delete h.chats[args.chat];
    if (h.focus !== args.chat) return { chats: chats() };
    return customizeHost('select', { selection: { ...selection, conversation: '' } }, prefs);
  }
  if (cmd === 'select' && args.selection.worktree.startsWith(root) && window.__slowSelect && !args.__late) {
    return new Promise((done) => setTimeout(() => done(customizeHost('select', { ...args, __late: true }, prefs)), window.__slowSelect));
  }
  if (cmd === 'select' && args.selection.worktree.startsWith(root)) {
    const s = args.selection;
    const old = s.conversation && Object.values(h.chats).find(c => c.selection.conversation === s.conversation && c.selection.agent === s.agent && c.selection.worktree === s.worktree);
    const c = old || { chat: ++h.next, selection: { ...s }, items: [], busy: false, model: 'Example Model', context: window.__noContext ? null : { used: 2000, limit: 8000 } };
    h.chats[c.chat] = c;
    h.focus = c.chat;
    return snapshot(c);
  }
  if (cmd === 'list_conversations' && args.cwd.startsWith(root)) {
    return Object.values(h.chats).filter(c => c.selection.worktree === args.cwd && c.selection.agent === args.agent && c.selection.conversation)
      .map(c => ({ id: c.selection.conversation, title: c.selection.conversation, updatedMs: Date.now() }));
  }
  if (cmd === 'send_message' && h.chats[args.chat]) {
    if (window.__refuseCustomize) throw 'Customize works with Pi and Claude Code.';
    const c = h.chats[args.chat], id = c.selection.worktree.slice(root.length + 1);
    const d = h.drafts[id];
    const it = { id: ++h.serial, role: 'user', text: args.text };
    if (!c.selection.conversation) c.selection.conversation = `Conversation ${c.chat}`;
    c.items.push(it);
    window.__emit('chat', { kind: 'item', chat: c.chat, item: it });
    const change = window.__draftReply?.(args.text, d);
    if (change) { if (d.ws.adds) d.change = change; else (d.byChat ||= {})[c.selection.conversation] = change; }
    window.__emit('chat', { kind: 'status', chat: c.chat, selection: { ...c.selection }, chats: chats(), completedReply: true, busy: false, model: c.model, context: c.context });
    return null;
  }
};
