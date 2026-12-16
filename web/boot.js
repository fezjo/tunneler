// Game entry. `&open=<screen>` opens a menu overlay at boot.
const params = new URLSearchParams(location.search);
document.body.classList.add('font-silkscreen');

import('./src/main.ts');

const open = params.get('open');
const timer = setInterval(() => {
  if (document.body.dataset.ready !== '1') return;
  clearInterval(timer);
  if (open) document.getElementById(`menu-${open}`)?.click();
}, 50);
