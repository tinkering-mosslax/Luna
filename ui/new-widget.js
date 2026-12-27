// New Widget: the choices behind the dotted + and naming a new widget. Once named, a
// widget (like a website or app chosen to customize) continues in its Customize chat,
// which is Chat itself (see chat.js, "a widget's Customize chat").
(() => {
  // `transition`: Chat's page crossfade (pageTransition), so New Widget's pages change
  // the same way as every other page on the glass.
  function attach(panel, { el, closeList, onTools, onToolsBack, onLeave, onStage, onNamed, retarget, transition = (change) => change() }) {
    const title = panel.querySelector('#draft-title'), body = panel.querySelector('#draft-body');
    const tools = panel.querySelector('#widget-tools');
    let stage = 'tools', name = '';

    function reset() {
      closeList();
      panel.hidden = tools.hidden = true;
      body.hidden = false;
      body.replaceChildren();
    }
    function open() {
      return transition(() => {
        panel.hidden = false;
        if (stage === 'tools') onTools();
        render();
      });
    }
    // A widget was added: the next + starts from the choices again.
    function finishNew() {
      stage = 'tools';
      name = '';
    }
    function openTools() {
      stage = 'tools';
      open();
    }
    function startNaming() {
      return transition(() => {
        stage = 'name';
        render();
      });
    }
    function back() {
      if (stage === 'tools') {
        if (!onToolsBack()) onLeave();
        return;
      }
      return transition(() => {
        stage = 'tools';
        onTools();
        render();
      });
    }
    panel.querySelector('#draft-back').addEventListener('click', back);

    function naming() {
      const form = el('form', 'draft-name-form');
      const input = el('input', 'field');
      input.type = 'text';
      input.placeholder = 'Name your widget';
      input.setAttribute('aria-label', 'Bubble name');
      input.required = true;
      input.maxLength = 48;
      input.value = name;
      const next = el('button', 'btn primary', 'Continue');
      const sync = () => { name = input.value; next.disabled = !name.trim(); };
      input.addEventListener('input', sync);
      form.addEventListener('submit', e => {
        e.preventDefault();
        if (!name.trim()) return;
        const named = name.trim().replace(/(^|[\s-])\p{L}/gu, ch => ch.toLocaleUpperCase());
        onNamed(named);
      });
      form.append(input, next);
      sync();
      return [form, input];
    }
    function render(focus = true) {
      closeList();
      panel.dataset.stage = stage;
      onStage(stage);
      if (stage !== 'tools' || (!tools.dataset.page && !tools.dataset.library && !tools.dataset.chats)) title.textContent = 'New Widget';
      tools.hidden = stage !== 'tools';
      body.hidden = !tools.hidden;
      if (!tools.hidden) {
        retarget();
        // Start at the heading, not on a choice. Tab reaches the first action normally.
        if (focus && !tools.dataset.page && !tools.dataset.chats && !tools.dataset.library) {
          title.focus({ preventScroll: true });
        }
        return;
      }
      const [contents, control] = naming();
      body.replaceChildren(contents);
      retarget();
      if (focus) control.focus({ preventScroll: true });
    }
    return { open, openTools, reset, back, startNaming, finishNew, get stage() { return stage; } };
  }
  window.lunaNewWidget = Object.freeze({ attach });
})();
