'use strict';
/* Term Pro v1 - UI logic. Talks to the Rust engine through Tauri commands/events. */

const TAURI = window.__TAURI__;
const invoke = TAURI.core.invoke;
const listen = TAURI.event.listen;
const appWin = TAURI.window.getCurrentWindow();

const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => Array.from(r.querySelectorAll(s));
const esc = s => String(s == null ? '' : s).replace(/[&<>"']/g,
  c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

/* Installed protocols (see src/protocol.rs). The Parser only exists while one is switched on. */
let PROTO = { installed: [], available: [], errors: [], active: '', epoch: -1 };
const proto = id => PROTO.installed.find(p => p.id === id);
const active = () => proto(PROTO.active);
const enabledProtos = () => PROTO.installed.filter(p => p.enabled);
const protoCols = p => p.fields.map(f => [f.id, f.label]);
const isNumeric = (p, id) => p.fields.some(f => f.id === id && f.numeric);
const CARD_COLORS = { server: '#4cc2ff', client: '#b4a0ff', serial: '#f0a830', thru: '#3ccf91', parser: '#ff6b9a' };
const MAX_ROWS = 2000, HIST = 90;

let S = {};
let VERSION = '1.0.0';
let page = 'server';
let stats = null, prev = null, prevT = 0;
const hist = { server: [], client: [], serial: [], thru: [], parser: [] };
const terms = {};
let records = [];
let selectedId = null;
let settingsPath = '';
let INSTALLED = false;

/* ------------------------------------------------------------------ helpers */
function fmtBytes(n) {
  const u = ['B', 'KB', 'MB', 'GB', 'TB']; let i = 0; n = Number(n) || 0;
  while (n >= 1024 && i < u.length - 1) { n /= 1024; i++; }
  return (i === 0 ? n.toFixed(0) : n < 10 ? n.toFixed(2) : n < 100 ? n.toFixed(1) : n.toFixed(0)) + ' ' + u[i];
}
function splitRate(bps) { const [v, u] = fmtBytes(bps).split(' '); return { v, u: u + '/s' }; }
function fmtDur(s) {
  s = Math.floor(s || 0); const h = Math.floor(s / 3600), m = Math.floor(s % 3600 / 60), x = s % 60;
  return h ? `${h}h ${m}m` : m ? `${m}m ${x}s` : `${x}s`;
}
function isZeroOrEmpty(v) { v = String(v ?? '').trim(); return v === '' || (!isNaN(Number(v)) && Number(v) === 0); }

function toast(msg, kind = '') {
  const t = document.createElement('div');
  t.className = 'toast ' + kind; t.textContent = msg;
  $('#toasts').appendChild(t);
  setTimeout(() => t.remove(), kind === 'bad' ? 7000 : 4000);
}
async function call(cmd, args) {
  try { return await invoke(cmd, args); }
  catch (e) { toast(String(e), 'bad'); throw e; }
}
let saveTimer = 0;
function saveSettings() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => invoke('save_settings', { settings: S }).catch(() => {}), 250);
}
function parsePort(v) { const p = Number(String(v).trim()); return Number.isInteger(p) && p >= 1 && p <= 65535 ? p : null; }

/* ------------------------------------------------------------------ appearance */
function applyAppearance(mica) {
  ThemeKit.apply(S.theme, S.accent);
  document.body.classList.toggle('solid', !mica);
  document.documentElement.style.setProperty('--ts', S.ts_color);
  document.documentElement.style.setProperty('--mono', `"${S.font_family}", "Cascadia Mono", Consolas, monospace`);
  document.documentElement.style.setProperty('--mono-size', S.font_size + 'px');
  TermKit.applyClasses();

  $('.main').classList.toggle('no-pane', !S.details_pane);
  $('#tbPane').classList.toggle('on', !!S.details_pane);
}

/* ------------------------------------------------------------------ pages */
const PAGE_META = {
  server: ['', 'TCP Server'], client: ['', 'TCP Client'], serial: ['', 'Serial'],
  protocols: ['\uEA86', 'Protocols'],
  parser: ['', 'Parser'], settings: ['', 'Settings'], about: ['', 'About'],
};
function selectPage(p) {
  page = p;
  $$('#tabs button').forEach(b => b.classList.toggle('active', b.dataset.page === p));
  $$('.page').forEach(s => s.classList.toggle('active', s.id === 'page-' + p));
  const isTerm = !!terms[p];
  $('#termTools').style.visibility = isTerm ? 'visible' : 'hidden';
  updatePauseBtn();
  renderPane();
  if (isTerm) { const t = terms[p]; if (t.stick && !t.paused) t.el.scrollTop = t.el.scrollHeight; }
}

/* ------------------------------------------------------------------ terminals (see term.js) */
function setupTerm(which) { terms[which] = new TermKit.Term($('#term-' + which)); }
function termPush(m) { const t = terms[m.which]; if (t) t.push(m); }
function localLine(which, text, kind = 'info') { terms[which].note(text, kind); }
/** a setting changed from a terminal's right-click menu */
function onTermMenu() {
  $('#setTs').checked = !!S.timestamps; $('#setDir').checked = !!S.show_dir; $('#setAddr').checked = !!S.show_addr;
  $('#setBreak').checked = !!S.break_lines; $('#setSpecial').value = S.special_chars;
  updatePauseBtn(); saveSettings();
}
function updatePauseBtn() {
  const t = terms[page]; const paused = !!(t && t.paused);
  $('#tbPause').classList.toggle('on', paused);
  $('#tbPause').innerHTML = `<i class="ic">${paused ? '' : ''}</i>`;
  $('#tbPause').title = paused ? 'Resume auto-scroll' : 'Pause auto-scroll';
}

function buildSendbox(which) {
  const box = $(`.sendbox[data-which="${which}"]`);
  for (let i = 0; i < 3; i++) {
    const inp = document.createElement('input');
    inp.placeholder = 'Type a message…  (<STX> <ETX> <CR> <LF> send control characters)';
    inp.spellcheck = false;
    const btn = document.createElement('button');
    btn.className = 'btn primary s' + (i + 1);
    btn.innerHTML = `<i class="ic"></i>Send ${i + 1}`;
    const send = () => call(which + '_send', { text: inp.value }).catch(() => {});
    btn.onclick = send;
    inp.addEventListener('keydown', e => { if (e.key === 'Enter') { e.preventDefault(); send(); } });
    box.appendChild(inp);
    if (i === 0) {
      const le = document.createElement('select');
      le.className = 'le'; le.title = 'Line ending added to each message';
      ['None', 'CR', 'LF', 'CRLF'].forEach(v => le.add(new Option(v, v)));
      le.onchange = () => { S.line_ending = le.value; $$('select.le').forEach(x => x.value = le.value); saveSettings(); };
      box.appendChild(le);
    } else {
      box.appendChild(Object.assign(document.createElement('span'), { className: 'spacer' }));
    }
    box.appendChild(btn);
  }
}

/* ------------------------------------------------------------------ stats + cards */
async function poll() {
  let s;
  try { s = await invoke('stats'); } catch { return; }
  const now = performance.now();
  if (prev) {
    const dt = Math.max(0.05, (now - prevT) / 1000);
    const rate = (a, b) => Math.max(0, (a - b) / dt);
    const rs = rate(s.rx_server, prev.rx_server), rc = rate(s.rx_client, prev.rx_client),
      rr = rate(s.rx_serial, prev.rx_serial), tx = rate(s.sent, prev.sent);
    push('server', rs); push('client', rc); push('serial', rr);
    push('thru', rs + rc + rr + tx);
    push('parser', rate(s.total, prev.total));
    s._rate = { rs, rc, rr, tx, rx: rs + rc + rr };
  } else {
    s._rate = { rs: 0, rc: 0, rr: 0, tx: 0, rx: 0 };
  }
  prev = s; prevT = now; stats = s;
  renderStats();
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
function setText(id, v) { const e = document.getElementById(id); if (e && e.textContent !== String(v)) e.textContent = v; }
function setState(id, on, text, busy) {
  const e = $('#' + id);
  e.querySelector('.sdot').className = 'sdot' + (on ? ' on' : busy ? ' busy' : '');
  e.querySelector('span').textContent = text;
}

function renderStats() {
  const s = stats; if (!s) return;
  const r = s._rate;
  // server card
  setText('v-server', s.server ? s.clients.length : 'Off');
  setText('u-server', s.server ? (s.clients.length === 1 ? 'client' : 'clients') : '');
  setText('s-server', s.server ? `Port ${s.server_port} · ${fmtBytes(r.rs)}/s in` : 'Not listening');
  setText('max-server', s.server ? fmtBytes(spark('server')) + '/s' : (spark('server'), ''));
  // client card
  setText('v-client', s.client ? 'Live' : s.connecting ? '…' : 'Off');
  setText('s-client', s.client ? `${s.client_peer} · ${fmtBytes(r.rc)}/s in` : s.connecting ? `Connecting to ${s.client_peer}` : 'Disconnected');
  setText('max-client', s.client ? fmtBytes(spark('client')) + '/s' : (spark('client'), ''));
  // serial card
  setText('v-serial', s.serial ? 'Open' : 'Closed');
  setText('s-serial', s.serial ? s.serial_desc : 'No port open');
  setText('max-serial', s.serial ? fmtBytes(spark('serial')) + '/s' : (spark('serial'), ''));
  // throughput card
  const tr = splitRate(r.rx + r.tx);
  setText('v-thru', tr.v); setText('u-thru', tr.u);
  setText('s-thru', `R: ${fmtBytes(r.rx)}/s   S: ${fmtBytes(r.tx)}/s`);
  setText('max-thru', fmtBytes(spark('thru')) + '/s');
  // parser card
  setText('v-parser', s.records);
  const ap = active(), rated = !!ap && ap.result;
  const rate = s.total ? Math.round(s.good * 100 / s.total) : null;
  setText('s-parser', !ap ? '' : !rated ? ap.name : rate == null ? 'No reads yet' : `Read rate ${rate}%`);
  const pm = spark('parser'); setText('max-parser', pm ? pm.toFixed(1) + '/s' : '');

  // connection pages
  $('#srvStart').disabled = s.server; $('#srvStop').disabled = !s.server; $('#srvPort').disabled = s.server;
  setState('srvState', s.server, s.server ? (s.clients.length ? `Listening — ${s.clients.length} connected` : `Listening on port ${s.server_port}`) : 'Server stopped');
  const busy = s.client || s.connecting;
  $('#cliConnect').disabled = busy; $('#cliDisconnect').disabled = !busy;
  $('#cliHost').disabled = busy; $('#cliPort').disabled = busy;
  setState('cliState', s.client, s.client ? `Connected to ${s.client_peer}` : s.connecting ? 'Connecting…' : 'Disconnected', s.connecting);
  $('#serOpen').disabled = s.serial; $('#serClose').disabled = !s.serial;
  ['serPort', 'serBaud', 'serData', 'serParity', 'serStop', 'serHs', 'serRefresh'].forEach(id => $('#' + id).disabled = s.serial);
  setState('serState', s.serial, s.serial ? 'Open' : 'Port closed');

  // parser KPIs
  setText('pRecords', s.records);
  $('#pRateBox').style.display = rated ? '' : 'none';
  setText('pRate', rate == null ? '–' : rate + '%');
  $('#pRateBox').className = 'kpi' + (rate == null ? '' : rate >= 95 ? ' good' : rate >= 80 ? ' warn' : ' bad');
  $('#pWeb').innerHTML = `<i class="ic"></i>${s.web ? 'Web view (live)' : 'Web view'}`;

  // toolbar + status bar
  const tb = $('#tbLog');
  tb.classList.toggle('logging', !!s.log);
  tb.querySelector('span').textContent = s.log ? 'Stop log' : 'Log';
  tb.title = s.log ? 'Logging to ' + s.log + ' — click to stop' : 'Start a session log';
  setText('sbSent', fmtBytes(s.sent));
  setText('sbRecv', fmtBytes(s.rx_server + s.rx_client + s.rx_serial));
  setText('sbClients', s.clients.length);
  $('#sbLog').className = s.log ? 'on' : '';
  $('#sbLog').innerHTML = s.log ? `Log <b>recording</b>` : 'Log <b>off</b>';
  $('#sbLog').title = s.log || '';
  $('#sbWeb').style.display = s.web || PROTO.installed.some(p => p.enabled && p.web_view) ? '' : 'none';
  setText('sbWeb', s.web ? 'Web view ' + s.web.replace('http://', '').replace(/\/$/, '') : 'Web view off');

  if (page === 'server' || page === 'client' || page === 'serial') renderPane();
}

/* ------------------------------------------------------------------ details pane */
function kv(rows) {
  return '<dl class="kv">' + rows.map(([k, v, bad]) => `<dt>${esc(k)}</dt><dd class="${bad ? 'bad' : ''}">${v === '' || v == null ? '—' : esc(v)}</dd>`).join('') + '</dl>';
}
function item(icon, label, value, sub) {
  return `<div class="item"><div class="badge"><i class="ic">${icon}</i></div><div><small>${esc(label)}</small><span>${esc(value)}</span>${sub ? `<div class="sub2">${esc(sub)}</div>` : ''}</div></div>`;
}
function tips(lines) {
  return `<div class="tips"><b><i class="ic"></i>Tips</b>${lines.map(esc).join('<br>')}</div>`;
}
let paneText = '';
function renderPane() {
  const [icon, title] = PAGE_META[page];
  $('#paneIcon').textContent = icon;
  let html = '', txt = '';
  const s = stats;
  if (page === 'server') {
    $('#paneTitle').textContent = 'TCP Server';
    const ips = Array.from($('#srvIp').options).map(o => o.value);
    html += item('', 'Status', s && s.server ? `Listening on port ${s.server_port}` : 'Stopped', s && s.server ? 'Up ' + fmtDur(s.server_secs) : '');
    html += item('', 'This PC', ips[0] || '—', ips.slice(1).join(' · '));
    html += item('', 'Received', s ? fmtBytes(s.rx_server) : '0 B', s && s._rate ? fmtBytes(s._rate.rs) + '/s now' : '');
    html += '<h4>Connected clients</h4>';
    if (s && s.clients.length) html += s.clients.map(c => item('', 'Client', c.addr, 'Connected ' + fmtDur(c.secs))).join('');
    else html += '<div class="tips">No clients connected.</div>';
    html += tips(['Clients connect to the IP shown above.', 'Send broadcasts to every connected client.']);
    txt = `TCP Server\n${s && s.server ? 'Listening on ' + s.server_port : 'Stopped'}\n` + (s ? s.clients.map(c => c.addr).join('\n') : '');
  } else if (page === 'client') {
    $('#paneTitle').textContent = 'TCP Client';
    html += item('', 'Status', s && s.client ? 'Connected' : s && s.connecting ? 'Connecting…' : 'Disconnected', s && s.client ? 'Up ' + fmtDur(s.client_secs) : '');
    html += item('', 'Remote', s && s.client_peer ? s.client_peer : `${$('#cliHost').value}:${$('#cliPort').value}`);
    html += item('', 'Received', s ? fmtBytes(s.rx_client) : '0 B', s && s._rate ? fmtBytes(s._rate.rc) + '/s now' : '');
    html += tips(['Ping checks the host is reachable before connecting.', ...(active() ? ['Received data is fed to the Parser tab too.'] : [])]);
    txt = `TCP Client\n${s && s.client_peer}`;
  } else if (page === 'serial') {
    $('#paneTitle').textContent = 'Serial';
    const opt = $('#serPort').selectedOptions[0];
    html += item('', 'Status', s && s.serial ? 'Open' : 'Closed', s && s.serial ? 'Up ' + fmtDur(s.serial_secs) : '');
    html += item('', 'Port', s && s.serial ? s.serial_desc : (opt ? opt.textContent : 'No ports found'));
    html += item('', 'Received', s ? fmtBytes(s.rx_serial) : '0 B', s && s._rate ? fmtBytes(s._rate.rr) + '/s now' : '');
    html += tips(['Press refresh after plugging in a USB serial adapter.', 'Mark / Space parity are not supported.']);
    txt = `Serial\n${s && s.serial_desc}`;
  } else if (page === 'parser') {
    const r = records.find(x => x.id === selectedId), p = active();
    if (!p) { $('#paneTitle').textContent = 'Parser'; }
    else if (r) {
      $('#paneTitle').textContent = r.values.package || 'Record';
      const cols = protoCols(p);
      html += kv([['Time', r.ts], ...cols.map(([id, h]) => [h, r.values[id], isNumeric(p, id) && isZeroOrEmpty(r.values[id])]),
        ...(p.result ? [['Result', r.good ? 'GOOD READ' : 'NO READ', !r.good]] : [])]);
      html += `<h4>Raw message</h4><div class="raw">${esc(r.raw)}</div>`;
      txt = cols.map(([id, h]) => `${h}: ${r.values[id] || ''}`).join('\n') + '\nRaw: ' + r.raw;
    } else {
      $('#paneTitle').textContent = p.title || p.name;
      html += tips(['Select a record to see its details.', 'Select it again to clear the selection.', 'Empty or zero dimensions are highlighted.']);
      html += item('', 'Protocol', p.name, 'Version ' + p.version);
      if (p.web_view) html += item('', 'Web view', 'Live FedEx feed in your browser', 'Parser › Web view');
      if (p.sim_xml) html += item('', 'SIM XML', 'Export this format for the SICK SIM', 'Parser › SIM XML');
      txt = p.name;
    }
  } else if (page === 'protocols') {
    $('#paneTitle').textContent = 'Protocols';
    html += tips(['A protocol teaches the Parser to read one kind of message.', 'With none switched on, the Parser is hidden.', 'Protocol files hold data only, so they can\'t run anything on this PC.']);
    html += item('\uEA86', 'Installed', String(PROTO.installed.length), enabledProtos().length + ' switched on');
    if (active()) html += item('\uE73E', 'In use', active().name, 'Change it on the Parser tab');
    txt = PROTO.installed.map(p => `${p.name} ${p.version}${p.enabled ? '' : ' (off)'}`).join('\n');
  } else if (page === 'settings') {
    $('#paneTitle').textContent = 'Settings';
    html += tips(['Changes save automatically.', 'Delete the settings file to reset everything.']);
    html += item('', 'Settings file', settingsPath);
    txt = settingsPath;
  } else {
    $('#paneTitle').textContent = 'Term Pro';
    html += item('', 'Version', VERSION, 'Rust · Tauri · WebView2');
    html += INSTALLED
      ? item('', 'Installed', 'Installed with Setup', 'Uninstall from Settings > Apps > Installed apps')
      : item('', 'Portable', 'Runs from any folder or USB stick', 'Nothing is installed');
    txt = 'Term Pro v' + VERSION;
  }
  const body = $('#paneBody');
  if (body.dataset.html !== html) { body.innerHTML = html; body.dataset.html = html; }
  paneText = txt;
}

/* ------------------------------------------------------------------ parser table */
/** column ids in the user's order: saved order first, then any new ones */
function colOrder(p) {
  const ids = p.fields.map(f => f.id);
  const order = ((S.col_order || {})[p.id] || []).filter(i => ids.includes(i));
  ids.forEach(i => { if (!order.includes(i)) order.push(i); });
  return order;
}
function shownCols(p) {
  const hidden = new Set((S.col_hidden || {})[p.id] || []);
  const head = Object.fromEntries(protoCols(p));
  return colOrder(p).filter(i => !hidden.has(i)).map(i => [i, head[i]]);
}
function renderTable() {
  const p = active(); if (!p) return;
  const cols = shownCols(p);
  $('#pTable thead').innerHTML = '<tr><th>Time</th>' +
    cols.map(([i, h]) => `<th class="${isNumeric(p, i) ? 'num' : ''}">${esc(h)}</th>`).join('') +
    (p.result ? '<th>Result</th>' : '') + '<th style="width:100%"></th></tr>';
  const tb = $('#pTable tbody'); tb.innerHTML = '';
  const frag = document.createDocumentFragment();
  for (let i = records.length - 1; i >= 0; i--) frag.appendChild(rowEl(records[i], cols, p));
  tb.appendChild(frag);
  $('#pEmpty').style.display = records.length ? 'none' : '';
  $('#pXml').style.display = p.sim_xml ? '' : 'none';
  $('#pWeb').style.display = p.web_view ? '' : 'none';
}
function rowEl(r, cols, p) {
  const tr = document.createElement('tr');
  tr.dataset.id = r.id;
  if (r.id === selectedId) tr.classList.add('sel');
  tr.innerHTML = `<td class="ts">${esc(r.ts)}</td>` + cols.map(([id]) => {
    const v = r.values[id] ?? ''; const num = isNumeric(p, id);
    return `<td class="${num ? 'num' : ''}${num && isZeroOrEmpty(v) ? ' bad' : ''}">${v === '' ? (num ? '—' : '') : esc(v)}</td>`;
  }).join('') + (p.result ? `<td><span class="pill ${r.good ? 'good' : 'bad'}">${r.good ? 'GOOD READ' : 'NO READ'}</span></td>` : '') + '<td></td>';
  return tr;
}
function onRecord(r) {
  const p = active();
  if (!p || r.mode !== p.id) return;
  records.push(r);
  const tb = $('#pTable tbody');
  if (records.length > MAX_ROWS) { const old = records.shift(); const el = tb.querySelector(`tr[data-id="${old.id}"]`); if (el) el.remove(); }
  tb.insertBefore(rowEl(r, shownCols(p), p), tb.firstChild);
  $('#pEmpty').style.display = 'none';
}
function openColumns() {
  const p = active(); if (!p) return;
  const mode = p.id;
  S.col_order = S.col_order || {}; S.col_hidden = S.col_hidden || {};
  const order = colOrder(p);
  const hidden = new Set(S.col_hidden[mode] || []);
  const head = Object.fromEntries(protoCols(p));
  const list = $('#colsList');
  const draw = () => {
    list.innerHTML = '';
    order.forEach((id, i) => {
      const row = document.createElement('div'); row.className = 'colrow';
      row.innerHTML = `<label><input type="checkbox" ${hidden.has(id) ? '' : 'checked'}>${esc(head[id])}</label>
        <button title="Move up" ${i === 0 ? 'disabled' : ''}><i class="ic"></i></button>
        <button title="Move down" ${i === order.length - 1 ? 'disabled' : ''}><i class="ic"></i></button>`;
      const [cb, up, dn] = [row.querySelector('input'), ...row.querySelectorAll('button')];
      cb.onchange = () => {
        if (!cb.checked && order.length - hidden.size <= 1) { cb.checked = true; toast('At least one column must stay visible.'); return; }
        cb.checked ? hidden.delete(id) : hidden.add(id); commit();
      };
      up.onclick = () => { [order[i - 1], order[i]] = [order[i], order[i - 1]]; commit(); draw(); };
      dn.onclick = () => { [order[i + 1], order[i]] = [order[i], order[i + 1]]; commit(); draw(); };
      list.appendChild(row);
    });
  };
  const commit = () => { S.col_order[mode] = [...order]; S.col_hidden[mode] = [...hidden]; saveSettings(); renderTable(); };
  draw();
  $('#colsDlg').showModal();
}

/* ------------------------------------------------------------------ protocols */
/** Shows the installed protocols and hides or shows everything about the Parser. */
function applyProtocols(view) {
  const changed = view.epoch !== PROTO.epoch;
  PROTO = view;
  S.parser_mode = PROTO.active;
  const on = !!active();
  document.body.classList.toggle('no-parser', !on);
  $('#webSettings').style.display = PROTO.installed.some(p => p.enabled && p.web_view) ? '' : 'none';
  const sel = $('#pMode'); sel.innerHTML = '';
  enabledProtos().forEach(p => sel.add(new Option(p.name, p.id)));
  sel.value = PROTO.active;
  if (changed) { records = []; selectedId = null; } // the engine cleared its records too
  renderTable(); renderProtocols();
  if (!on && page === 'parser') selectPage('protocols');
}
function renderProtocols() {
  const row = (p, ctl) => `<div class="srow proto${p.enabled ? '' : ' off'}" data-id="${esc(p.id)}">
    <div><b>${esc(p.name)} <span class="pver">${esc(p.version)}</span></b><small>${esc(p.description || 'No description')}</small>
    ${p.author ? `<small class="by">By ${esc(p.author)}</small>` : ''}</div><div class="inline">${ctl}</div></div>`;
  $('#protoList').innerHTML = PROTO.installed.length
    ? PROTO.installed.map(p => row(p, `<button class="btn danger" data-act="remove">Remove</button>
        <label class="switch" title="Switch on or off"><input type="checkbox" data-act="enable" ${p.enabled ? 'checked' : ''}><i></i></label>`)).join('')
    : '<div class="srow none"><div><b>No protocols yet</b><small>Term Pro works as a plain terminal. Add a protocol to turn on the Parser.</small></div></div>';
  $('#protoErrors').innerHTML = PROTO.errors.map(e =>
    `<div class="srow perr"><div><b>${esc(e.file)}</b><small>Not loaded: ${esc(e.error)}</small></div></div>`).join('');
  $('#protoMore').style.display = PROTO.available.length ? '' : 'none';
  $('#protoAvail').innerHTML = PROTO.available.map(p => row({ ...p, enabled: true }, '<button class="btn" data-act="add">Add</button>')).join('');
}
async function refreshProtocols() { applyProtocols(await call('get_protocols')); renderPane(); poll(); }
function wireProtocols() {
  $('#protoImport').onclick = async () => {
    const r = await call('protocol_import').catch(() => null); if (!r) return;
    r.done.forEach(m => toast(m, 'good')); r.failed.forEach(m => toast(m, 'bad'));
    if (r.done.length) refreshProtocols();
  };
  $('#page-protocols').addEventListener('click', async e => {
    const b = e.target.closest('button[data-act]'); if (!b) return;
    const id = b.closest('.proto').dataset.id;
    if (b.dataset.act === 'add') {
      b.disabled = true;
      const m = await call('protocol_add', { id }).catch(() => null);
      if (m) toast(m, 'good');
    } else {
      const p = proto(id);
      const extra = p.included ? 'You can add it again at any time.' : 'You will need its file to add it again.';
      if (!confirm(`Remove ${p.name}? ${extra}`)) return;
      const m = await call('protocol_remove', { id }).catch(() => null);
      if (m) toast(m, 'good');
    }
    refreshProtocols();
  });
  $('#protoList').addEventListener('change', async e => {
    if (e.target.dataset.act !== 'enable') return;
    await call('protocol_enable', { id: e.target.closest('.proto').dataset.id, on: e.target.checked }).catch(() => {});
    refreshProtocols();
  });
}

/* ------------------------------------------------------------------ wiring */
function fillPorts(ports) {
  const sel = $('#serPort'); sel.innerHTML = '';
  if (!ports.length) sel.add(new Option('No ports found', ''));
  ports.forEach(p => sel.add(new Option(p.desc ? `${p.name} — ${p.desc}` : p.name, p.name)));
  if (ports.some(p => p.name === S.serial_port)) sel.value = S.serial_port;
}
function fillIps(ips) { const sel = $('#srvIp'); sel.innerHTML = ''; ips.forEach(ip => sel.add(new Option(ip, ip))); }

function wire() {
  // window controls
  $('#wMin').onclick = () => appWin.minimize();
  $('#wMax').onclick = () => appWin.toggleMaximize();
  $('#wClose').onclick = () => appWin.close();
  const syncMax = async () => {
    const m = await appWin.isMaximized();
    $('#wMax').innerHTML = `<i class="ic">${m ? '' : ''}</i>`;
    $('#wMax').title = m ? 'Restore' : 'Maximise';
  };
  appWin.onResized(syncMax); syncMax();

  $$('#tabs button').forEach(b => b.onclick = () => selectPage(b.dataset.page));
  $$('.card[data-go]').forEach(c => c.onclick = () => selectPage(c.dataset.go));

  // toolbar
  $('#tbClear').onclick = () => { const t = terms[page]; if (t) t.clear(); };
  $('#tbPause').onclick = () => {
    const t = terms[page]; if (!t) return;
    t.setPaused(!t.paused);
    updatePauseBtn();
  };
  $('#tbCopy').onclick = async () => {
    const t = terms[page]; if (!t) return;
    try { await navigator.clipboard.writeText(t.text(false)); toast('Terminal text copied.', 'good'); } catch { toast('Could not copy.', 'bad'); }
  };
  $('#tbLog').onclick = async () => {
    if (stats && stats.log) { await call('log_stop').catch(() => {}); }
    else { const p = await call('log_start').catch(() => null); if (p) toast('Logging to ' + p, 'good'); }
    poll();
  };
  $('#tbPane').onclick = () => { S.details_pane = !S.details_pane; applyAppearance(!document.body.classList.contains('solid')); saveSettings(); };
  $('#paneCopy').onclick = async () => { try { await navigator.clipboard.writeText(paneText); toast('Details copied.', 'good'); } catch {} };

  // server
  $('#srvIpRefresh').onclick = async () => fillIps(await call('list_ips'));
  $('#srvStart').onclick = () => {
    const p = parsePort($('#srvPort').value);
    if (!p) return toast('Port must be a number between 1 and 65535.', 'bad');
    call('server_start', { port: p }).then(poll).catch(() => {});
  };
  $('#srvStop').onclick = () => call('server_stop').then(poll).catch(() => {});

  // client
  $('#cliConnect').onclick = () => {
    const p = parsePort($('#cliPort').value);
    if (!p) return toast('Port must be a number between 1 and 65535.', 'bad');
    call('client_connect', { host: $('#cliHost').value, port: p }).then(poll).catch(() => {});
  };
  $('#cliDisconnect').onclick = () => call('client_disconnect').then(poll).catch(() => {});
  $('#cliPing').onclick = () => call('client_ping', { host: $('#cliHost').value }).catch(() => {});

  // serial
  $('#serRefresh').onclick = async () => { fillPorts(await call('list_ports')); renderPane(); };
  $('#serPort').onchange = renderPane;
  $('#serOpen').onclick = () => {
    const baud = Number($('#serBaud').value);
    if (!$('#serPort').value) return toast('Select a COM port (press refresh to rescan).', 'bad');
    if (!Number.isInteger(baud) || baud <= 0) return toast('Baud rate must be a positive number.', 'bad');
    call('serial_open', { cfg: {
      port: $('#serPort').value, baud, data_bits: Number($('#serData').value),
      parity: $('#serParity').value, stop_bits: Number($('#serStop').value), handshake: $('#serHs').value,
    } }).then(poll).catch(() => {});
  };
  $('#serClose').onclick = () => call('serial_close').then(poll).catch(() => {});

  // parser
  const pm = $('#pMode');
  pm.onchange = async () => {
    await call('parser_set_mode', { mode: pm.value }).catch(() => {});
    refreshProtocols();
  };
  $('#pTable tbody').addEventListener('click', e => {
    const tr = e.target.closest('tr'); if (!tr) return;
    const id = Number(tr.dataset.id);
    selectedId = selectedId === id ? null : id;
    $$('#pTable tbody tr.sel').forEach(x => x.classList.remove('sel'));
    if (selectedId != null) tr.classList.add('sel');
    if (!S.details_pane && selectedId != null) { S.details_pane = true; applyAppearance(!document.body.classList.contains('solid')); saveSettings(); }
    renderPane();
  });
  $('#pClear').onclick = async () => {
    if (records.length && !confirm('Clear all parsed records?')) return;
    await call('parser_clear').catch(() => {});
    records = []; selectedId = null; renderTable(); renderPane(); poll();
  };
  $('#pExport').onclick = async () => {
    if (!records.length) return toast('Nothing to export yet.');
    const msg = await call('export_csv', { cols: shownCols(active()) }).catch(() => null);
    if (msg) toast(msg, 'good');
  };
  $('#pXml').onclick = async () => {
    const msg = await call('export_sim_xml').catch(() => null);
    if (msg) toast(msg, 'good');
  };
  $('#pWeb').onclick = async () => { const u = await call('webview_open').catch(() => null); if (u) toast('Web view running at ' + u, 'good'); poll(); };
  $('#pCols').onclick = openColumns;
  $('#colsDone').onclick = () => $('#colsDlg').close();

  wireProtocols();

  // settings
  ThemeKit.build($('#themeGrid'), $('#accentSw'),
    async (id, accent) => {
      S.theme = id;
      if (accent) S.accent = accent; // each dark theme brings its matching accent; change it after if you like
      saveSettings();
      const mica = await call('set_theme', { theme: S.theme }).catch(() => false);
      applyAppearance(mica); renderStats();
    },
    k => { S.accent = k; applyAppearance(!document.body.classList.contains('solid')); saveSettings(); renderStats(); });
  $$('[data-url]').forEach(a => a.onclick = e => { e.preventDefault(); call('open_link', { which: a.dataset.url }).catch(() => {}); });
  const bindChk = (id, key) => { $(id).checked = !!S[key]; $(id).onchange = () => { S[key] = $(id).checked; applyAppearance(!document.body.classList.contains('solid')); saveSettings(); }; };
  bindChk('#setTs', 'timestamps'); bindChk('#setDir', 'show_dir'); bindChk('#setAddr', 'show_addr');
  $('#setBreak').checked = !!S.break_lines;
  $('#setBreak').onchange = () => { S.break_lines = $('#setBreak').checked; TermKit.rerenderAll(); saveSettings(); };
  $('#setSpecial').value = S.special_chars;
  $('#setSpecial').onchange = () => { S.special_chars = $('#setSpecial').value; TermKit.rerenderAll(); saveSettings(); };
  $('#setTsColor').value = S.ts_color;
  $('#setTsColor').oninput = () => { S.ts_color = $('#setTsColor').value; applyAppearance(!document.body.classList.contains('solid')); saveSettings(); };
  if (![...$('#setFont').options].some(o => o.value === S.font_family)) $('#setFont').add(new Option(S.font_family));
  $('#setFont').value = S.font_family;
  $('#setFont').onchange = () => { S.font_family = $('#setFont').value; applyAppearance(!document.body.classList.contains('solid')); saveSettings(); };
  $('#setFontSize').value = S.font_size;
  $('#setFontSize').onchange = () => {
    const v = Math.min(24, Math.max(8, Math.round(Number($('#setFontSize').value) || 12)));
    $('#setFontSize').value = v; S.font_size = v; applyAppearance(!document.body.classList.contains('solid')); saveSettings();
  };
  $('#setWebPort').value = S.webview_port;
  $('#setWebPort').onchange = () => {
    const p = parsePort($('#setWebPort').value);
    if (!p || p < 1024) { toast('Web view port must be between 1024 and 65535.', 'bad'); $('#setWebPort').value = S.webview_port; return; }
    S.webview_port = p; saveSettings();
  };
  $('#setOpenFolder').onclick = () => call('open_data_folder').catch(() => {});

  // block the browser context menu / reload / find keys so it feels like a native app
  // (terminals have their own right-click menu, see term.js)
  document.addEventListener('contextmenu', e => { if (!e.target.closest('input, .raw, td')) e.preventDefault(); });
  document.addEventListener('keydown', e => {
    if (e.key === 'F5' || e.key === 'F3' || (e.ctrlKey && ['r', 'f', 'g', 'p'].includes(e.key.toLowerCase()))) e.preventDefault();
  });
  window.addEventListener('resize', renderStats);
}

/* ------------------------------------------------------------------ start */
async function init() {
  const d = await invoke('get_init');
  VERSION = d.version; S = d.settings; settingsPath = d.settings_path; INSTALLED = !!d.installed;
  if (INSTALLED) $('#sbMode').innerHTML = '<i class="ic">&#xE7B8;</i>Installed';
  setText('sbVer', 'v' + VERSION); setText('aboutVer', 'Version ' + VERSION);
  TermKit.init(S, onTermMenu);
  ['server', 'client', 'serial'].forEach(w => { setupTerm(w); buildSendbox(w); });
  $$('select.le').forEach(x => x.value = S.line_ending);
  fillIps(d.ips); fillPorts(d.ports);
  $('#srvPort').value = S.server_port; $('#cliHost').value = S.client_host; $('#cliPort').value = S.client_port;
  $('#serBaud').value = S.baud; $('#serData').value = S.data_bits;
  $('#serParity').value = ['None', 'Even', 'Odd'].includes(S.parity) ? S.parity : 'None';
  $('#serStop').value = S.stop_bits === '2' ? '2' : '1';
  $('#serHs').value = ['OFF', 'RTS/CTS', 'XON/XOFF'].includes(S.handshake) ? S.handshake : 'OFF';
  wire();
  applyAppearance(false);
  applyProtocols(d.protocols);
  records = d.records.filter(r => r.mode === PROTO.active);
  renderTable();
  localLine('server', `Welcome to Term Pro v${VERSION}`);
  localLine('server', "Pick a port and press 'Start server' to begin listening.");
  localLine('client', `Welcome to Term Pro v${VERSION}`);
  localLine('client', "Enter the remote IP / port and press 'Connect'.");
  localLine('serial', `Welcome to Term Pro v${VERSION}`);
  localLine('serial', "Pick a COM port and press 'Open port'.");
  await listen('term', e => termPush(e.payload));
  await listen('record', e => onRecord(e.payload));
  await listen('state', () => poll());
  selectPage('server');
  await poll();
  setInterval(poll, 500);
  UpdateKit.init(S, VERSION, saveSettings, toast);
}

init()
  .catch(e => { document.body.classList.add('solid'); document.body.insertAdjacentHTML('beforeend', `<pre style="position:fixed;inset:60px 20px auto;color:#f88">Term Pro failed to start:\n${esc(e && e.stack || e)}</pre>`); })
  .finally(() => appWin.show().then(() => appWin.setFocus()).catch(() => {}));
