'use strict';
/* Term Pro - Diagnostics: UI logic. The timer itself runs in Rust. */

const TAURI = window.__TAURI__;
const invoke = TAURI.core.invoke;
const listen = TAURI.event.listen;
const appWin = TAURI.window.getCurrentWindow();

const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));

const CARD_COLORS = { sent: '#b4a0ff', rate: '#3ccf91', recv: '#f0a830' };
const FIXED = 'Fixed string';
/* message types saved by v1.0.0 -> protocol ids */
const LEGACY = { 'Dims & Weight': 'dims-weight', 'Dims Only': 'dims-only', 'Volume MID': 'volume-mid', 'FedEx ADC 3.3.1': 'fedex-adc' };
const QUICK = [0.1, 0.25, 0.5, 1, 2, 5, 10, 30, 60];
const HIST = 90;

const DEF_CFG = {
  mode: FIXED, fixed: 'test', ending: 'crlf',
  len_min: 10, len_max: 120, wid_min: 10, wid_max: 80, hgt_min: 5, hgt_max: 60, wt_min: 0.1, wt_max: 30,
  bc_min: 10, bc_max: 30, bc_count: 1, bc_chars: 'digits', noread_pct: 0, zero_pct: 0,
  system: 'GBZFCAST1CWC001', interval_ms: 1000, count: 0,
};
const DEF = {
  link: 'tcp', host: '127.0.0.1', port: '8080',
  serial_port: '', baud: '9600', data_bits: '8', parity: 'None', stop_bits: '1', handshake: 'OFF',
  theme: 'orange', accent: 'orange', check_updates: true, update_seen: '',
  timestamps: true, show_dir: true, show_addr: false, special_chars: 'names', break_lines: true, tx_own_line: true,
};
const NUM_FIELDS = ['len_min', 'len_max', 'wid_min', 'wid_max', 'hgt_min', 'hgt_max', 'wt_min', 'wt_max',
  'bc_min', 'bc_max', 'noread_pct', 'zero_pct'];

let PROTOS = []; // protocols that can be generated
let S = {}, C = {}, VERSION = '1.0.0';
let term, stats = null, prevT = 0, samples = [];
const hist = { sent: [], rate: [], recv: [] };

/* ------------------------------------------------------------------ helpers */
function fmtBytes(n) {
  const u = ['B', 'KB', 'MB', 'GB', 'TB']; let i = 0; n = Number(n) || 0;
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
  return (i === 0 ? n.toFixed(0) : n < 10 ? n.toFixed(2) : n < 100 ? n.toFixed(1) : n.toFixed(0)) + ' ' + u[i];
}
function fmtDur(s) {
  s = Math.floor(s || 0); const h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60), x = s % 60;
  return h ? `${h}h ${m}m` : m ? `${m}m ${x}s` : `${x}s`;
}
function fmtSecs(ms) { const s = ms / 1000; return (s < 10 ? s.toFixed(1) : Math.round(s)) + ' s'; }
function toast(msg, kind = '') {
  const t = document.createElement('div');
  t.className = 'toast ' + kind; t.textContent = msg;
  $('#toasts').appendChild(t);
  setTimeout(() => t.remove(), kind === 'bad' ? 7000 : 4000);
}
async function call(cmd, args) {
  try { return await invoke(cmd, args); } catch (e) { toast(String(e), 'bad'); throw e; }
}
function setText(id, v) { const e = document.getElementById(id); if (e && e.textContent !== String(v)) e.textContent = v; }
function setState(id, on, text, busy) {
  const e = $('#' + id);
  e.querySelector('.sdot').className = 'sdot' + (on ? ' on' : busy ? ' busy' : '');
  e.querySelector('span').textContent = text;
}
let saveTimer = 0;
function save() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => invoke('save_settings', { settings: { ...S, cfg: C } }).catch(() => {}), 300);
}
function num(v, d) { const n = Number(v); return Number.isFinite(n) ? n : d; }

/* ------------------------------------------------------------------ appearance */
/* Theme and accent are Diagnostics' own (Dark Orange by default); the terminal
   font and timestamp colour follow Term Pro. */
function applyAppearance(a) {
  ThemeKit.apply(S.theme, S.accent);
  const root = document.documentElement.style;
  root.setProperty('--ts', /^#[0-9a-f]{6}$/i.test(a.ts_color || '') ? a.ts_color : '#4cc2ff');
  root.setProperty('--mono', `"${a.font_family || 'Cascadia Mono'}", "Cascadia Mono", Consolas, monospace`);
  root.setProperty('--mono-size', Math.min(24, Math.max(8, num(a.font_size, 12))) + 'px');
}

/* ------------------------------------------------------------------ message settings */
function cfgForRust() {
  const c = { ...C };
  NUM_FIELDS.forEach(k => { c[k] = num(c[k], DEF_CFG[k]); });
  ['bc_min', 'bc_max', 'noread_pct', 'zero_pct'].forEach(k => { c[k] = Math.max(0, Math.round(c[k])); });
  c.bc_count = Math.round(num(c.bc_count, 1));
  c.interval_ms = Math.max(10, Math.round(num(c.interval_ms, 1000)));
  c.count = Math.max(0, Math.round(num(c.count, 0)));
  return c;
}
function showModeFields() {
  const p = PROTOS.find(x => x.id === C.mode), uses = p ? p.uses : [];
  $('#fixedRow').classList.toggle('hidden', !!p);
  $('#fixedHint').classList.toggle('hidden', !!p);
  $('#genBox').classList.toggle('hidden', !uses.length);
  const show = (cls, on) => $$('.' + cls).forEach(e => e.classList.toggle('hidden', !on));
  show('lenRow', uses.includes('length')); show('widRow', uses.includes('width')); show('hgtRow', uses.includes('height'));
  show('wtRow', uses.includes('weight'));
  show('bcRow', uses.includes('barcode')); show('nrRow', !!p && p.no_read && uses.includes('barcode'));
  show('fxRow', !!p && p.fedex); show('zeroRow', uses.some(u => u !== 'barcode'));
  $('#protoHint').classList.toggle('hidden', PROTOS.length > 0);
}
function fillModes() {
  const sel = $('#mode'); sel.innerHTML = '';
  sel.add(new Option(FIXED, FIXED));
  PROTOS.forEach(p => sel.add(new Option(p.name, p.id)));
  if (C.mode !== FIXED && !PROTOS.some(p => p.id === C.mode)) { C.mode = FIXED; cfgChanged(); }
  sel.value = C.mode;
  showModeFields();
}
/** protocols may have been added or removed in Term Pro since the last look */
async function reloadProtocols() {
  if (stats && stats.running) return; // never change a run that is under way
  try {
    const list = await invoke('get_protocols');
    if (JSON.stringify(list) === JSON.stringify(PROTOS)) return;
    PROTOS = list; fillModes(); refreshPreview();
  } catch { /* keep the list we have */ }
}
let cfgTimer = 0;
function cfgChanged() {
  save();
  clearTimeout(cfgTimer);
  cfgTimer = setTimeout(async () => {
    const cfg = cfgForRust();
    if (stats && stats.running) invoke('update_cfg', { cfg }).catch(() => {});
    refreshPreview();
  }, 150);
}
async function refreshPreview() {
  try {
    const text = await invoke('preview', { cfg: cfgForRust() });
    $('#preview').innerHTML = TermKit.render(text, true);
  } catch (e) { $('#preview').textContent = String(e); }
}
function markQuick() {
  $$('#quick button').forEach(b => b.classList.toggle('on', Number(b.dataset.s) * 1000 === C.interval_ms));
}

/* ------------------------------------------------------------------ stats */
async function poll() {
  let s;
  try { s = await invoke('stats'); } catch { return; }
  // rates over a rolling 2 s window, so a 0.5 s timer doesn't read as 0 between messages
  const now = performance.now();
  samples.push({ t: now, m: s.sent_msgs, o: s.sent_bytes, i: s.rx_bytes });
  while (samples.length > 2 && now - samples[1].t >= 2000) samples.shift();
  const a = samples[0], dt = (now - a.t) / 1000;
  const r = dt > 0.2
    ? { msgs: Math.max(0, (s.sent_msgs - a.m) / dt), out: Math.max(0, (s.sent_bytes - a.o) / dt), in: Math.max(0, (s.rx_bytes - a.i) / dt) }
    : { msgs: 0, out: 0, in: 0 };
  if (now - prevT >= 500) { push('sent', r.out); push('rate', r.msgs); push('recv', r.in); prevT = now; }
  s._r = r;
  stats = s;
  render();
}
function push(k, v) { const h = hist[k]; h.push(v); if (h.length > HIST) h.shift(); }
function spark(k) {
  const c = $('#sp-' + k); if (!c) return 0;
  const dpr = window.devicePixelRatio || 1, w = c.clientWidth, h = c.clientHeight;
  if (!w || !h) return 0;
  if (c.width !== Math.round(w * dpr) || c.height !== Math.round(h * dpr)) { c.width = Math.round(w * dpr); c.height = Math.round(h * dpr); }
  const g = c.getContext('2d');
  g.setTransform(dpr, 0, 0, dpr, 0, 0); g.clearRect(0, 0, w, h);
  const data = hist[k]; const max = Math.max(1e-9, ...data, 0);
  const step = w / (HIST - 1), color = CARD_COLORS[k];
  const pts = data.map((v, i) => [(HIST - data.length + i) * step, h - 2 - (max > 1e-9 ? v / max : 0) * (h - 8)]);
  if (pts.length < 2) return 0;
  g.beginPath(); pts.forEach(([x, y], i) => (i ? g.lineTo(x, y) : g.moveTo(x, y)));
  g.strokeStyle = color; g.lineWidth = 1.4; g.lineJoin = 'round'; g.stroke();
  g.lineTo(pts[pts.length - 1][0], h); g.lineTo(pts[0][0], h); g.closePath();
  const grd = g.createLinearGradient(0, 0, 0, h);
  grd.addColorStop(0, color + '40'); grd.addColorStop(1, color + '00');
  g.fillStyle = grd; g.fill();
  return Math.max(...data);
}
function render() {
  const s = stats; if (!s) return;
  const r = s._r;
  // cards
  setText('v-link', s.connected ? 'Live' : s.connecting ? '…' : 'Off');
  setText('u-link', s.connected ? (S.link === 'serial' ? 'serial' : 'TCP') : '');
  setText('s-link', s.connected ? `${s.link} · up ${fmtDur(s.link_secs)}` : s.connecting ? 'Connecting…' : 'Not connected');
  setText('v-sent', s.sent_msgs);
  setText('s-sent', fmtBytes(s.sent_bytes) + (s.errors ? ` · ${s.errors} error${s.errors === 1 ? '' : 's'}` : ''));
  setText('max-sent', fmtBytes(spark('sent')) + '/s');
  setText('v-rate', r.msgs < 10 ? r.msgs.toFixed(1) : Math.round(r.msgs));
  setText('s-rate', fmtBytes(r.out) + '/s out');
  const rm = spark('rate'); setText('max-rate', rm ? rm.toFixed(1) + '/s' : '');
  const [rv, ru] = fmtBytes(s.rx_bytes).split(' ');
  setText('v-recv', rv); setText('u-recv', ru);
  setText('s-recv', r.in ? fmtBytes(r.in) + '/s in' : 'Replies from the device');
  setText('max-recv', fmtBytes(spark('recv')) + '/s');
  const iv = cfgForRust().interval_ms;
  if (s.running) {
    setText('v-timer', s.next_ms == null ? 'Sending' : fmtSecs(s.next_ms));
    setText('u-timer', s.next_ms == null ? '' : 'to next');
    setText('s-timer', `Every ${fmtSecs(iv)} · running ${fmtDur(s.run_secs)}` + (C.count ? ` · ${C.count} max` : ''));
    $('#timerBar').style.width = (s.next_ms == null ? 100 : Math.max(0, Math.min(100, 100 - s.next_ms * 100 / iv))) + '%';
  } else {
    setText('v-timer', 'Idle'); setText('u-timer', '');
    setText('s-timer', s.connected ? 'Press Start to send on a timer' : 'Connect first');
    $('#timerBar').style.width = '0';
  }
  // controls
  const busy = s.connected || s.connecting;
  $('#connect').disabled = busy; $('#disconnect').disabled = !busy;
  $$('#linkSeg button').forEach(b => b.disabled = busy);
  ['host', 'port', 'serPort', 'serRefresh', 'serBaud', 'serData', 'serParity', 'serStop', 'serHs'].forEach(id => $('#' + id).disabled = busy);
  setState('linkState', s.connected, s.connected ? 'Connected' : s.connecting ? 'Connecting…' : 'Not connected', s.connecting);
  $('#start').disabled = !s.connected || s.running;
  $('#stop').disabled = !s.running;
  $('#once').disabled = !s.connected;
  // status bar
  setText('sbSent', fmtBytes(s.sent_bytes)); setText('sbRecv', fmtBytes(s.rx_bytes));
  setText('sbErr', s.errors); setText('sbSeq', s.seq);
  if (s.seq !== lastSeq) { lastSeq = s.seq; refreshPreview(); } // new random values for the next message
}
let lastSeq = 0;

/* ------------------------------------------------------------------ wiring */
function fillPorts(ports) {
  const sel = $('#serPort'); sel.innerHTML = '';
  if (!ports.length) sel.add(new Option('No ports found', ''));
  ports.forEach(p => sel.add(new Option(p.desc ? `${p.name} — ${p.desc}` : p.name, p.name)));
  if (ports.some(p => p.name === S.serial_port)) sel.value = S.serial_port;
}
function showLink() {
  $$('#linkSeg button').forEach(b => b.classList.toggle('on', b.dataset.v === S.link));
  $('#tcpBox').classList.toggle('hidden', S.link !== 'tcp');
  $('#serBox').classList.toggle('hidden', S.link !== 'serial');
  $('#connect').innerHTML = S.link === 'tcp' ? '<i class="ic">&#xE71B;</i>Connect' : '<i class="ic">&#xE768;</i>Open port';
}
function selectPage(p) {
  $$('#tabs button').forEach(b => b.classList.toggle('active', b.dataset.page === p));
  $('#page-gen').classList.toggle('active', p === 'gen');
  $('#page-gen-left').classList.toggle('active', p === 'gen');
  $('#page-about').classList.toggle('active', p === 'about');
  $('#page-settings').classList.toggle('active', p === 'settings');
  $('#termTools').style.visibility = p === 'gen' ? 'visible' : 'hidden';
}
function updatePauseBtn() {
  $('#tbPause').classList.toggle('on', term.paused);
  $('#tbPause').innerHTML = `<i class="ic">${term.paused ? '&#xE768;' : '&#xE769;'}</i>`;
}

function wire() {
  $('#wMin').onclick = () => appWin.minimize();
  $('#wMax').onclick = () => appWin.toggleMaximize();
  $('#wClose').onclick = () => appWin.close();
  const syncMax = async () => {
    const m = await appWin.isMaximized();
    $('#wMax').innerHTML = `<i class="ic">${m ? '&#xE923;' : '&#xE922;'}</i>`;
  };
  appWin.onResized(syncMax); syncMax();
  $$('#tabs button').forEach(b => b.onclick = () => selectPage(b.dataset.page));
  ThemeKit.build($('#themeGrid'), $('#accentSw'),
    (id, accent) => { S.theme = id; if (accent) S.accent = accent; ThemeKit.apply(S.theme, S.accent); render(); save(); },
    k => { S.accent = k; ThemeKit.apply(S.theme, S.accent); render(); save(); });
  $$('[data-url]').forEach(a => a.onclick = e => { e.preventDefault(); invoke('open_link', { which: a.dataset.url }).catch(() => {}); });

  // toolbar
  $('#tbClear').onclick = () => term.clear();
  $('#tbPause').onclick = () => { term.setPaused(!term.paused); updatePauseBtn(); };
  $('#tbCopy').onclick = async () => {
    try { await navigator.clipboard.writeText(term.text(false)); toast('Terminal text copied.', 'good'); } catch { toast('Could not copy.', 'bad'); }
  };
  $('#tbReset').onclick = async () => {
    await call('reset_counters').catch(() => {});
    Object.keys(hist).forEach(k => hist[k] = []); samples = [];
    refreshPreview(); poll();
  };

  // connection
  $$('#linkSeg button').forEach(b => b.onclick = () => { S.link = b.dataset.v; showLink(); save(); });
  const bind = (id, key) => { $('#' + id).value = S[key]; $('#' + id).onchange = () => { S[key] = $('#' + id).value; save(); }; };
  bind('host', 'host'); bind('port', 'port'); bind('serBaud', 'baud'); bind('serData', 'data_bits');
  bind('serParity', 'parity'); bind('serStop', 'stop_bits'); bind('serHs', 'handshake');
  $('#serPort').onchange = () => { S.serial_port = $('#serPort').value; save(); };
  $('#serRefresh').onclick = async () => fillPorts(await call('list_ports'));
  $('#connect').onclick = async () => {
    if (S.link === 'tcp') {
      const p = Number($('#port').value);
      if (!Number.isInteger(p) || p < 1 || p > 65535) return toast('Port must be a number between 1 and 65535.', 'bad');
      if (!$('#host').value.trim()) return toast('Enter the server IP or host name.', 'bad');
      const go = call('tcp_connect', { host: $('#host').value.trim(), port: p }).catch(() => {});
      setTimeout(poll, 50); await go;
    } else {
      const baud = Number($('#serBaud').value);
      if (!$('#serPort').value) return toast('Select a COM port (press refresh to rescan).', 'bad');
      if (!Number.isInteger(baud) || baud <= 0) return toast('Baud rate must be a positive number.', 'bad');
      await call('serial_open', { cfg: {
        port: $('#serPort').value, baud, data_bits: Number($('#serData').value),
        parity: $('#serParity').value, stop_bits: Number($('#serStop').value), handshake: $('#serHs').value,
      } }).catch(() => {});
    }
    poll();
  };
  $('#disconnect').onclick = () => call('disconnect').then(poll).catch(() => {});

  // message
  const mode = $('#mode');
  fillModes();
  window.addEventListener('focus', reloadProtocols);
  mode.onchange = () => {
    C.mode = mode.value;
    const p = PROTOS.find(x => x.id === C.mode);
    if (p) { C.ending = p.ending; $('#ending').value = C.ending; }
    showModeFields(); cfgChanged();
  };
  $('#fixed').value = C.fixed;
  $('#fixed').oninput = () => { C.fixed = $('#fixed').value; cfgChanged(); };
  $('#ending').value = C.ending;
  $('#ending').onchange = () => { C.ending = $('#ending').value; cfgChanged(); };
  NUM_FIELDS.forEach(k => {
    const e = $('#' + k); e.value = C[k];
    e.oninput = () => { C[k] = e.value === '' ? DEF_CFG[k] : num(e.value, DEF_CFG[k]); cfgChanged(); };
  });
  $('#bc_count').value = String(C.bc_count);
  $('#bc_count').onchange = () => { C.bc_count = Number($('#bc_count').value); cfgChanged(); };
  $('#bc_chars').value = C.bc_chars;
  $('#bc_chars').onchange = () => { C.bc_chars = $('#bc_chars').value; cfgChanged(); };
  $('#system').value = C.system;
  $('#system').oninput = () => { C.system = $('#system').value; cfgChanged(); };

  // timing
  $('#interval').value = C.interval_ms / 1000;
  $('#interval').oninput = () => {
    const v = Number($('#interval').value);
    if (Number.isFinite(v) && v > 0) { C.interval_ms = Math.max(10, Math.round(v * 1000)); markQuick(); cfgChanged(); }
  };
  QUICK.forEach(s => {
    const b = document.createElement('button');
    b.dataset.s = s; b.textContent = s < 1 ? s + ' s' : s >= 60 ? s / 60 + ' min' : s + ' s';
    b.onclick = () => { C.interval_ms = s * 1000; $('#interval').value = s; markQuick(); cfgChanged(); };
    $('#quick').appendChild(b);
  });
  markQuick();
  $('#count').value = C.count;
  $('#count').oninput = () => { C.count = Math.max(0, Math.round(num($('#count').value, 0))); cfgChanged(); };
  $('#start').onclick = () => call('start', { cfg: cfgForRust() }).then(poll).catch(() => {});
  $('#stop').onclick = () => call('stop').then(poll).catch(() => {});
  $('#once').onclick = () => call('send_once', { cfg: cfgForRust() }).then(() => { refreshPreview(); poll(); }).catch(() => {});

  // terminal options
  $('#ownLine').checked = !!S.tx_own_line;
  $('#ownLine').onchange = () => { S.tx_own_line = $('#ownLine').checked; save(); };

  // native feel: no browser menu / reload / find
  document.addEventListener('contextmenu', e => { if (!e.target.closest('input, .preview')) e.preventDefault(); });
  document.addEventListener('keydown', e => {
    if (e.key === 'F5' || e.key === 'F3' || (e.ctrlKey && ['r', 'f', 'g', 'p'].includes(e.key.toLowerCase()))) e.preventDefault();
  });
  window.addEventListener('resize', render);
}

/* ------------------------------------------------------------------ start */
async function init() {
  const d = await invoke('get_init');
  VERSION = d.version;
  const saved = d.settings || {};
  S = { ...DEF, ...saved };
  C = { ...DEF_CFG, ...(saved.cfg || {}) };
  delete S.cfg;
  PROTOS = d.protocols;
  if (LEGACY[C.mode]) C.mode = LEGACY[C.mode];
  if (!saved.cfg && PROTOS.length) { C.mode = PROTOS[0].id; C.ending = PROTOS[0].ending; }
  if (!['tcp', 'serial'].includes(S.link)) S.link = 'tcp';
  C.interval_ms = Math.max(10, Math.round(num(C.interval_ms, 1000)));
  if (!THEMES.some(t => t.id === S.theme)) S.theme = DEF.theme;
  if (!ACCENTS[S.accent]) S.accent = DEF.accent;
  applyAppearance(d.appearance || {});
  setText('sbVer', 'v' + VERSION); setText('aboutVer', 'Version ' + VERSION);
  if (d.installed) $('#sbMode').innerHTML = '<i class="ic">&#xE7B8;</i>Installed';

  TermKit.init(S, () => { updatePauseBtn(); save(); });
  term = new TermKit.Term($('#term'));
  fillPorts(d.ports);
  wire();
  showLink();
  term.note(`Term Pro Diagnostics v${VERSION}`);
  term.note('Connect to a TCP server or open a COM port, pick a message type and press Start.');
  await listen('term', e => { const m = e.payload; if (m.kind === 'tx' && S.tx_own_line) m.own = true; term.push(m); });
  await listen('state', () => poll());
  refreshPreview();
  await poll();
  setInterval(poll, 250);
  UpdateKit.init(S, VERSION, save, toast);
}

init()
  .catch(e => { document.body.insertAdjacentHTML('beforeend', `<pre style="position:fixed;inset:60px 20px auto;color:#f88">Diagnostics failed to start:\n${String(e && e.stack || e)}</pre>`); })
  .finally(() => appWin.show().then(() => appWin.setFocus()).catch(() => {}));
