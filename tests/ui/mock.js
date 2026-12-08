// stand-in for Tauri in a plain browser
(() => {
  const listeners = {};
  const S = window.__MOCK || {};
  const items = S.items || [];
  window.__emit = (ev, payload) => (listeners[ev] || []).forEach((f) => f({ payload }));
  window.__TAURI__ = {
    core: { invoke: async (cmd, args) => {
      (window.__calls = window.__calls || []).push([cmd, args]);
      if (S.handle) { const r = S.handle(cmd, args); if (r !== undefined) return r; }
      switch (cmd) {
        case "get_settings": return { maxShortcuts: 6, claudePermissionMode: "ask", idleMinutes: 10, wander: true, perch: true, speed: 1, catScale: 1, talkGreetings: true, talkAgent: true, talkWellbeing: true, isWindows: true, autostart: true, claudePath: "", piPath: "", extraProjects: [], customAgents: [] };
        case "get_agents": return [{ id: "pi", name: "Pi", available: true }, { id: "claude", name: "Claude Code", available: true }];
        case "get_projects": return { projects: [{ path: "F:/Tinkering/Mosslax", name: "Mosslax" }, { path: "F:/Tinkering/Purrca", name: "Purrca" }, { path: "F:/Code/Notes", name: "Notes" }] };
        case "get_worktrees": return [{ path: "F:/Tinkering/Mosslax", name: "Mosslax", isMain: true }];
        case "list_conversations": return [];
        case "get_snapshot": return { selection: { project: "F:/Tinkering/Mosslax", worktree: "F:/Tinkering/Mosslax", agent: "pi", conversation: "", fork: false }, busy: !!S.busy, running: true, items };
        case "list_commands": return [
          { name: "skill:review", description: "Review the current changes for bugs and style", source: "skill" },
          { name: "skill:brave-search", description: "Web search via Brave API", source: "skill" },
          { name: "standup", description: "Write my daily standup from today's commits", source: "prompt" },
          { name: "skill:pdf-tools", description: "Extract text and tables from PDFs", source: "skill" }];
        case "update_info": return { current: "0.1.0", newer: window.__MOCK.newer || null };
        case "select": return { selection: args.selection, busy: false, running: true, items: [] };
        default: return null;
      }
    } },
    event: { emit: async (ev, payload) => (window.__emitted = window.__emitted || []).push([ev, payload]), listen: async (ev, f) => { (listeners[ev] = listeners[ev] || []).push(f); return () => {}; } },
    window: { getCurrentWindow: () => ({ close: () => (window.__closed = true) }) },
  };
})();
