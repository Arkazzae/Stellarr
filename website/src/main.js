import { ShaderSky } from './sky.js';
import { Drift } from './drift.js';

function storageGet(key) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function storageSet(key, value) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Private windows and blocked storage only lose the remembered choice.
  }
}

function initAnnouncement() {
  const bar = document.getElementById('announce');
  if (storageGet('stellarr-announce-hidden') === '1') bar.hidden = true;
  bar.querySelector('.announce__close').addEventListener('click', () => {
    bar.hidden = true;
    storageSet('stellarr-announce-hidden', '1');
  });
}

function initDrawer() {
  const drawer = document.getElementById('drawer');
  const opener = document.querySelector('.nav .menu-button');
  // While the drawer covers the page, everything behind it is inert, so Tab
  // stays inside the drawer and screen readers skip the page.
  const background = [...document.body.children].filter((el) => el !== drawer && el.tagName !== 'SCRIPT');
  const setOpen = (open) => {
    drawer.classList.toggle('is-open', open);
    drawer.setAttribute('aria-hidden', String(!open));
    opener.setAttribute('aria-expanded', String(open));
    for (const el of background) el.inert = open;
    if (open) {
      drawer.scrollTop = 0;
      drawer.querySelector('[data-close]').focus({ preventScroll: true });
    } else {
      opener.focus({ preventScroll: true });
    }
  };
  opener.addEventListener('click', () => setOpen(true));
  drawer.querySelectorAll('[data-close]').forEach((el) => el.addEventListener('click', () => setOpen(false)));
  document.addEventListener('keydown', (event) => {
    if (event.key === 'Escape' && drawer.classList.contains('is-open')) setOpen(false);
  });
}

// The top bar sticks. It slides away while the page scrolls down and comes
// back on the first scroll up, unless focus or the open menu is inside it.
function initTopbar() {
  const bar = document.querySelector('.top');
  if (!bar) return;
  let last = scrollY;
  let queued = false;
  const update = () => {
    queued = false;
    const y = scrollY;
    const stuck = bar.getBoundingClientRect().top <= 0 && y > 0;
    bar.classList.toggle('is-stuck', stuck);
    if (Math.abs(y - last) < 6) return;
    const keep = bar.contains(document.activeElement) || document.querySelector('.drawer.is-open');
    bar.classList.toggle('is-hidden', y > last && y > bar.offsetHeight * 2 && !keep);
    last = y;
  };
  addEventListener(
    'scroll',
    () => {
      if (queued) return;
      queued = true;
      requestAnimationFrame(update);
    },
    { passive: true },
  );
  bar.addEventListener('focusin', () => bar.classList.remove('is-hidden'));
  update();
}

// Bots: the import ticks through its channels once it comes into view,
// and the /roll box under the channel really rolls.
function initBots() {
  const demo = document.getElementById('import-demo');
  if (demo) {
    const rows = [...demo.querySelectorAll('[data-messages]')];
    const total = demo.querySelector('[data-total]');
    const bar = demo.querySelector('.import__bar');
    const sum = rows.reduce((n, row) => n + Number(row.dataset.messages), 0);
    const format = new Intl.NumberFormat('en-US');
    const finish = () => {
      rows.forEach((row) => row.classList.add('is-done'));
      total.textContent = format.format(sum);
      bar.style.setProperty('--progress', 1);
    };
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) finish();
    else {
      const seen = new IntersectionObserver(
        ([entry]) => {
          if (!entry.isIntersecting) return;
          seen.disconnect();
          let copied = 0;
          rows.forEach((row, i) => {
            setTimeout(() => {
              row.classList.add('is-done');
              copied += Number(row.dataset.messages);
              total.textContent = format.format(copied);
              bar.style.setProperty('--progress', (i + 1) / rows.length);
            }, 500 + i * 650);
          });
        },
        { threshold: 0.6 },
      );
      seen.observe(demo);
    }
  }

  const form = document.getElementById('roll-form');
  if (!form) return;
  const log = document.querySelector('#bots-demo .chat__log');
  const input = form.elements.dice;
  let minute = 3;

  const message = (author, text, bot, time) => {
    const row = document.createElement('div');
    row.className = 'msg is-new';
    const face = bot
      ? '<span class="msg__bot" aria-hidden="true"><svg class="icon"><use href="#i-game" /></svg></span>'
      : '<img src="./src/images/avatars/09-echo-frog.webp" width="96" height="96" alt="" />';
    const name = bot
      ? `<b>${author}</b><span class="msg__tag">Bot</span>`
      : `<b class="msg__author--kenji">${author}</b>`;
    row.innerHTML = `${face}<div><p class="msg__meta">${name} ${time}</p><p class="msg__text"></p></div>`;
    const body = row.querySelector('.msg__text');
    if (bot) body.textContent = text;
    else {
      const cmd = document.createElement('span');
      cmd.className = 'msg__command';
      cmd.textContent = '/roll';
      body.append(cmd, ` ${text}`);
    }
    log.append(row);
    // The channel shows the latest few; older ones scroll off the top.
    while (log.children.length > 4) log.firstElementChild.remove();
    log.classList.toggle('is-full', log.scrollHeight > log.clientHeight + 1);
  };

  form.addEventListener('submit', (event) => {
    event.preventDefault();
    const match = input.value.trim().toLowerCase().match(/^(\d{0,2})d(\d{1,3})$/);
    const count = match ? Math.min(Math.max(Number(match[1] || 1), 1), 10) : 0;
    const sides = match ? Number(match[2]) : 0;
    const time = `21:${String(minute).padStart(2, '0')}`;
    minute = Math.min(minute + 1, 59);
    message('Kenji', input.value.trim() || '?', false, time);
    if (!count || sides < 2 || sides > 100) {
      setTimeout(() => message('Dice', 'Try something like 2d6: up to 10 dice, 2 to 100 sides.', true, time), 350);
    } else {
      const dice = Array.from({ length: count }, () => 1 + Math.floor(Math.random() * sides));
      const sum = dice.reduce((a, b) => a + b, 0);
      const list = dice.length === 1 ? `${dice[0]}` : `${dice.slice(0, -1).join(', ')} and ${dice.at(-1)}, ${sum} in total`;
      setTimeout(() => message('Dice', `Kenji rolled ${count}d${sides}: ${list}.`, true, time), 350);
    }
  });
}

// The hero's button hands over this computer's package. A browser names the
// system but seldom the distribution, and only some tell the processor, so
// whoever has no package here, or cannot be told apart, gets the whole list.
function initDownload() {
  const agent = navigator.userAgent;
  const [name, note, kind] =
    /Windows NT/.test(agent) ? ['Windows', 'For 64-bit Windows 10 or later.', 'windows']
    : /Macintosh/.test(agent) && navigator.maxTouchPoints < 2 ? ['Mac', 'For Apple silicon, macOS 13 or later.', 'macos']
    : /Ubuntu; Linux x86_64/.test(agent) ? ['Ubuntu', 'For 64-bit Ubuntu 22.04 or later.', 'deb']
    : /Fedora; Linux x86_64/.test(agent) ? ['Fedora', 'For 64-bit Fedora.', 'rpm']
    : /X11; Linux/.test(agent) ? ['Linux', 'As a deb, an rpm, an Arch package or an AppImage.']
    : [];
  if (!name) return;
  const button = document.getElementById('get-app');
  const label = button.querySelector('span');
  const about = document.getElementById('get-app-note');
  const all = document.getElementById('get-app-all');
  const own = kind && document.querySelector(`.systems a[href="/desktop-downloads/${kind}"]`);
  const before = [label.textContent, about.textContent];
  label.textContent = `Download for ${name}`;
  about.textContent = note;
  all.hidden = !kind;
  button.href = own ? own.href : '#download-linux';
  own?.classList.remove('btn--graphite');
  if (!own) return;
  navigator.userAgentData?.getHighEntropyValues?.(['architecture']).then(({ architecture }) => {
    if (!architecture || architecture === (kind === 'macos' ? 'arm' : 'x86')) return;
    [label.textContent, about.textContent] = before;
    all.hidden = true;
    button.href = '#download';
    own.classList.add('btn--graphite');
  }).catch(() => {});
}

function initSky() {
  for (const section of document.querySelectorAll('[data-sky]')) new ShaderSky(section);
}

function initCallPanel() {
  const root = document.getElementById('call-demo');
  const spec = root.querySelector('.share__spec');
  const hint = root.querySelector('.panel__hint');

  // Each group is one Tab stop on its checked option. The arrow keys, Home and
  // End move the selection, as in a native radio group.
  const keys = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 };
  root.querySelectorAll('[role="radiogroup"]').forEach((group) => {
    const options = [...group.querySelectorAll('[role="radio"]')];
    const select = (option) => {
      for (const other of options) {
        const checked = other === option;
        other.setAttribute('aria-checked', String(checked));
        other.tabIndex = checked ? 0 : -1;
      }
      if (option.dataset.spec) spec.textContent = option.dataset.spec;
      if (option.dataset.hint) hint.textContent = option.dataset.hint;
    };
    options.forEach((option, index) => {
      option.tabIndex = option.getAttribute('aria-checked') === 'true' ? 0 : -1;
      option.addEventListener('click', () => select(option));
      option.addEventListener('keydown', (event) => {
        let next;
        if (event.key in keys) next = options[(index + keys[event.key] + options.length) % options.length];
        else if (event.key === 'Home') next = options[0];
        else if (event.key === 'End') next = options[options.length - 1];
        else return;
        event.preventDefault();
        select(next);
        next.focus();
      });
    });
  });

  const tabs = [...root.querySelectorAll('[role="tab"]')];
  const show = (tab) => {
    for (const other of tabs) {
      const selected = other === tab;
      other.setAttribute('aria-selected', String(selected));
      other.tabIndex = selected ? 0 : -1;
      document.getElementById(other.getAttribute('aria-controls')).hidden = !selected;
    }
    for (const stage of root.querySelectorAll('.call__stage > [data-stage]'))
      stage.hidden = stage.dataset.stage !== tab.dataset.stage;
  };
  tabs.forEach((tab, index) => {
    tab.addEventListener('click', () => show(tab));
    tab.addEventListener('keydown', (event) => {
      if (event.key !== 'ArrowRight' && event.key !== 'ArrowLeft') return;
      const next = tabs[(index + (event.key === 'ArrowRight' ? 1 : tabs.length - 1)) % tabs.length];
      show(next);
      next.focus();
    });
  });
  show(tabs[0]);
}

// Each message switches between its original and its translation, with the
// same Translate and Show original actions as the app.
function initTranslation() {
  for (const text of document.querySelectorAll('#theme-demo [data-original]')) {
    const action = text.parentElement.querySelector('.theme-room__action');
    const original = text.dataset.original;
    action.addEventListener('click', () => {
      const showing = text.lang === 'en' ? 'pl' : 'en';
      text.lang = showing;
      text.textContent = text.dataset[showing];
      action.textContent = showing === original ? 'Translate' : 'Show original';
    });
  }
}

function initCopy() {
  const button = document.getElementById('copy');
  const label = button.querySelector('span');
  const icon = button.querySelector('use');
  const command = document.querySelector('.command code').lastChild.textContent.trim();
  let timer;
  const flash = (copied) => {
    clearTimeout(timer);
    label.textContent = copied ? 'Copied' : 'Could not copy';
    if (copied) icon.setAttribute('href', '#i-check');
    timer = setTimeout(() => {
      label.textContent = 'Copy';
      icon.setAttribute('href', '#i-copy');
    }, 2000);
  };
  button.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(command);
      flash(true);
    } catch {
      flash(false);
    }
  });
}

// Palette values match web/src/stellarr/design/themes.ts.
const THEME_PALETTES = {
  midnight: {
    label: 'Midnight',
    accent: '#6f65d1',
    onAccent: '#ffffff',
    dark: { rail: '#18181b', main: '#222327', active: '#33343a', text: '#f3f4f6', muted: '#b9bec9', faint: '#9aa0ad', border: '#292e39', shade: 'rgba(24, 24, 27, 0.8)' },
    light: { rail: '#f2f2f6', main: '#ffffff', active: '#e4e4ec', text: '#18181b', muted: '#434652', faint: '#626675', border: '#dcdce5', shade: 'rgba(255, 255, 255, 0.82)' },
  },
  slate: {
    label: 'Slate',
    accent: '#6f65d1',
    onAccent: '#ffffff',
    dark: { rail: '#1e1f22', main: '#2b2d31', active: '#3f4147', text: '#f2f3f5', muted: '#b5bac1', faint: '#afb3bb', border: '#3f4147', shade: 'rgba(30, 31, 34, 0.8)' },
    light: { rail: '#f1f2f4', main: '#ffffff', active: '#e3e5e8', text: '#1e1f22', muted: '#474a51', faint: '#5f646d', border: '#d8dade', shade: 'rgba(255, 255, 255, 0.82)' },
  },
  evergreen: {
    label: 'Evergreen',
    accent: '#1db954',
    onAccent: '#000000',
    dark: { rail: '#121212', main: '#1a1a1a', active: '#333333', text: '#e8e8e8', muted: '#a7a7a7', faint: '#a0a0a0', border: '#282828', shade: 'rgba(18, 18, 18, 0.8)' },
    light: { rail: '#f0f4f1', main: '#ffffff', active: '#dfe8e1', text: '#121814', muted: '#3b473e', faint: '#56645a', border: '#d4dfd7', shade: 'rgba(255, 255, 255, 0.82)' },
  },
  harbor: {
    label: 'Harbor',
    accent: '#1a9fff',
    onAccent: '#000000',
    dark: { rail: '#171a21', main: '#1b2838', active: '#335573', text: '#f1f1f1', muted: '#c7d5e0', faint: '#d1d9df', border: '#2a475e', shade: 'rgba(23, 26, 33, 0.8)' },
    light: { rail: '#eef3f8', main: '#ffffff', active: '#dce7f2', text: '#13202d', muted: '#3c5064', faint: '#556c82', border: '#cfdceb', shade: 'rgba(255, 255, 255, 0.82)' },
  },
  amethyst: {
    label: 'Amethyst',
    accent: '#9146ff',
    onAccent: '#ffffff',
    dark: { rail: '#0e0e10', main: '#18181b', active: '#323239', text: '#efeff1', muted: '#adadb8', faint: '#a4a4ae', border: '#35353b', shade: 'rgba(14, 14, 16, 0.8)' },
    light: { rail: '#f4f1f8', main: '#ffffff', active: '#e7e0f2', text: '#181520', muted: '#494258', faint: '#635b73', border: '#dfd7ec', shade: 'rgba(255, 255, 255, 0.82)' },
  },
  ink: {
    label: 'Ink',
    accent: '#58a6ff',
    onAccent: '#000000',
    dark: { rail: '#0d1117', main: '#161b22', active: '#272e38', text: '#f0f6fc', muted: '#b1bac4', faint: '#a8b1bb', border: '#30363d', shade: 'rgba(13, 17, 23, 0.8)' },
    light: { rail: '#f0f3f6', main: '#ffffff', active: '#dfe5ec', text: '#0d1117', muted: '#424a53', faint: '#57606a', border: '#d0d7de', shade: 'rgba(255, 255, 255, 0.82)' },
  },
};

function initThemeDemo() {
  const root = document.getElementById('theme-demo');
  if (!root) return;
  const room = root.querySelector('.theme-room');
  const label = room.querySelector('.theme-room__label');
  const walls = [...room.querySelectorAll('[data-wall-img]')];
  const state = { palette: 'midnight', scheme: 'dark', wall: 'none' };
  const keys = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 };

  const paint = () => {
    const preset = THEME_PALETTES[state.palette];
    const surface = preset[state.scheme];
    room.dataset.palette = state.palette;
    room.dataset.scheme = state.scheme;
    room.dataset.wall = state.wall;
    room.style.setProperty('--t-accent', preset.accent);
    room.style.setProperty('--t-rail', surface.rail);
    room.style.setProperty('--t-main', surface.main);
    room.style.setProperty('--t-active', surface.active);
    room.style.setProperty('--t-text', surface.text);
    room.style.setProperty('--t-muted', surface.muted);
    room.style.setProperty('--t-faint', surface.faint);
    room.style.setProperty('--t-border', surface.border);
    room.style.setProperty('--t-shade', surface.shade);
    label.textContent = preset.label;
    for (const img of walls) img.hidden = img.dataset.wallImg !== state.wall;
  };

  root.querySelectorAll('[role="radiogroup"]').forEach((group) => {
    const axis = group.dataset.themeGroup;
    const options = [...group.querySelectorAll('[role="radio"]')];
    const select = (option) => {
      for (const other of options) {
        const checked = other === option;
        other.setAttribute('aria-checked', String(checked));
        other.tabIndex = checked ? 0 : -1;
      }
      state[axis] = option.dataset.value;
      paint();
    };
    options.forEach((option, index) => {
      option.tabIndex = option.getAttribute('aria-checked') === 'true' ? 0 : -1;
      option.addEventListener('click', () => select(option));
      option.addEventListener('keydown', (event) => {
        let next;
        if (event.key in keys) next = options[(index + keys[event.key] + options.length) % options.length];
        else if (event.key === 'Home') next = options[0];
        else if (event.key === 'End') next = options[options.length - 1];
        else return;
        event.preventDefault();
        select(next);
        next.focus();
      });
    });
  });

  paint();
}

initAnnouncement();
initDrawer();
initTopbar();
initDownload();
initSky();
new Drift('.story__art, .hosting__art, .install__art');
initCallPanel();
initTranslation();
initBots();
initThemeDemo();
initCopy();
