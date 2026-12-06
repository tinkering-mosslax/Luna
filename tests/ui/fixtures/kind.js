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
luna.read().then((text) => { value.value = text; status.textContent = 'ready'; });
