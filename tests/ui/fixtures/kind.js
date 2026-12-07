const value = document.getElementById('value');
const status = document.getElementById('status');
const first = document.getElementById('first');
const second = document.getElementById('second');
second.onclick = () => {
  first.setAttribute('aria-selected', 'false');
  second.setAttribute('aria-selected', 'true');
};
document.getElementById('save').onclick = async () => {
  await luna.write(value.value);
  status.textContent = 'saved';
};
luna.changed((text) => { value.value = text; });
document.getElementById('fetch').onclick = async () => {
  const fetched = document.getElementById('fetched');
  try {
    const r = await luna.fetch('https://api.example.com/today');
    fetched.textContent = `${r.status} ${r.ok} ${r.json().sky} ${luna.version}`;
  } catch (e) { fetched.textContent = `refused: ${e.message}`; }
};
document.getElementById('link').onclick = () => luna.openLink('https://example.com/story');
document.getElementById('break').onclick = () => { throw new Error('fixture broke'); };
document.getElementById('animate').onclick = async () => {
  status.textContent = (await luna.animate('cheer', 'Done!')) ? 'animated' : 'no animation';
};
luna.read().then((text) => {
  value.value = text;
  status.textContent = 'ready';
  document.getElementById('notices').textContent = `notices ${luna.desktopNotices}`;
  luna.ready();
});
