'use strict';
/* Shared terminal for Term Pro and Term Pro Diagnostics.
 *
 * Text is streamed like a serial terminal: data is added to the current line
 * and a new line starts only after CR / LF (or when the sender changes).
 * Sending "test" twice with no line ending shows "testtest".
 *
 * cfg (the app's settings object) supplies:
 *   timestamps, show_dir, show_addr  - what each line shows
 *   special_chars                     - names | dots | hex | dec | text
 *   break_lines                       - new line on CR / LF
 */
const TermKit = (() => {
  const NAMES = ['NUL', 'SOH', 'STX', 'ETX', 'EOT', 'ENQ', 'ACK', 'BEL', 'BS', 'HT', 'LF', 'VT', 'FF', 'CR', 'SO', 'SI',
    'DLE', 'DC1', 'DC2', 'DC3', 'DC4', 'NAK', 'SYN', 'ETB', 'CAN', 'EM', 'SUB', 'ESC', 'FS', 'GS', 'RS', 'US'];
  const MAX_LINES = 5000, MAX_LINE_CHARS = 4000;
  const escH = s => String(s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

  let cfg = { timestamps: false, show_dir: false, show_addr: false, special_chars: 'names', break_lines: true };
  let onChange = () => {};
  const all = [];

  /* ---- drawing control characters ---- */
  function token(code, preview) {
    const mode = preview && cfg.special_chars === 'text' ? 'names' : cfg.special_chars;
    if (mode === 'text') return '';
    let t;
    if (mode === 'dots') t = '.';
    else if (mode === 'hex') t = '<' + code.toString(16).toUpperCase().padStart(2, '0') + '>';
    else if (mode === 'dec') t = '<' + code + '>';
    else t = '<' + (code === 127 ? 'DEL' : NAMES[code]) + '>';
    return `<span class="cc">${escH(t)}</span>`;
  }
  /** raw text -> HTML. preview = always show CR / LF and never hide control characters. */
  function render(raw, preview = false) {
    let out = '', run = '';
    for (const ch of raw) {
      const c = ch.codePointAt(0);
      if ((c === 13 || c === 10) && cfg.break_lines && !preview) continue; // the line break shows them
      if (c === 9) { run += '\t'; continue; }
      if (c < 32 || c === 127) { out += escH(run) + token(c, preview); run = ''; continue; }
      run += ch;
    }
    return out + escH(run);
  }

  /* ---- one terminal ---- */
  class Term {
    constructor(el) {
      this.el = el; this.wrap = el.parentElement;
      this.queue = []; this.paused = false; this.stick = true; this.open = null;
      el.addEventListener('scroll', () => { this.stick = el.scrollTop + el.clientHeight >= el.scrollHeight - 24; });
      el.addEventListener('contextmenu', e => { e.preventDefault(); showMenu(this, e.clientX, e.clientY); });
      all.push(this);
    }
    /** m = { kind: rx|tx|info|good|bad, dir, addr, text, ts, own? } */
    push(m) { this.queue.push(m); schedule(); }
    note(text, kind = 'info') { this.push({ kind, text, ts: nowTs(), dir: '', addr: null }); }
    clear() { this.el.innerHTML = ''; this.open = null; }
    setPaused(p) {
      this.paused = p; this.wrap.classList.toggle('paused', p);
      if (!p) { this.stick = true; this.el.scrollTop = this.el.scrollHeight; }
    }
    text(onlySelection) {
      const sel = window.getSelection();
      if (onlySelection && sel && !sel.isCollapsed && this.el.contains(sel.anchorNode)) return sel.toString();
      return Array.from(this.el.children).map(l => l.textContent).join('\n');
    }
    newLine(m) {
      const d = document.createElement('div');
      d.className = 'ln k-' + m.kind;
      d.innerHTML = `<span class="ts">${escH(m.ts)}</span>` +
        (m.dir ? `<span class="dir">${escH(m.dir)}</span>` : '') +
        (m.addr ? `<span class="addr">${escH(m.addr)}</span>` : '') + '<span class="tx"></span>';
      d._tx = d.lastChild;
      this.el.appendChild(d);
      return d;
    }
    flush() {
      if (!this.queue.length) return;
      const touched = new Set();
      for (const m of this.queue.splice(0)) {
        if (m.kind !== 'rx' && m.kind !== 'tx') {         // status messages: always a line of their own
          this.open = null;
          this.newLine(m)._tx.textContent = m.text;
          continue;
        }
        if (m.own) this.open = null;                    // caller wants this message on a line of its own
        const key = m.kind + '|' + (m.addr || '');
        let ln = this.open && this.open._key === key && this.open.isConnected ? this.open : null;
        for (const ch of m.text) {
          // a finished line stays open only to take the LF of a CR LF pair
          if (ln && ln._ended && !(ch === '\n' && ln._raw.endsWith('\r'))) ln = null;
          if (!ln) { ln = this.newLine(m); ln._key = key; ln._raw = ''; ln._ended = false; }
          ln._raw += ch; touched.add(ln);
          if ((cfg.break_lines && (ch === '\n' || ch === '\r')) || ln._raw.length >= MAX_LINE_CHARS) ln._ended = true;
        }
        this.open = ln;
      }
      touched.forEach(l => { l._tx.innerHTML = render(l._raw); });
      let extra = this.el.childElementCount - MAX_LINES;
      while (extra-- > 0) this.el.firstElementChild.remove();
      if (!this.paused && this.stick) this.el.scrollTop = this.el.scrollHeight;
    }
    rerender() { for (const l of this.el.children) if (l._raw != null) l._tx.innerHTML = render(l._raw); }
  }

  let pending = false;
  function schedule() {
    if (pending) return;
    pending = true;
    requestAnimationFrame(() => { pending = false; all.forEach(t => t.flush()); });
  }
  function nowTs() {
    const d = new Date(), p = (n, l = 2) => String(n).padStart(l, '0');
    return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}.${p(d.getMilliseconds(), 3)}`;
  }
  function applyClasses() {
    document.body.classList.toggle('show-ts', !!cfg.timestamps);
    document.body.classList.toggle('show-dir', !!cfg.show_dir);
    document.body.classList.toggle('show-addr', !!cfg.show_addr);
  }

  /* ---- right-click menu ---- */
  const SPECIAL = [['names', 'ASCII names', '<STX>'], ['dots', 'Dots', '.'], ['hex', 'Hexadecimal', '<02>'],
    ['dec', 'Decimal', '<2>'], ['text', 'Text mode', 'hidden']];
  let menu = null, menuTerm = null;
  function buildMenu() {
    menu = document.createElement('div');
    menu.className = 'ctx';
    menu.innerHTML = `
      <button data-t="timestamps" class="chk">Timestamps</button>
      <button data-t="show_dir" class="chk">RX / TX label</button>
      <button data-t="show_addr" class="chk">Sender IP : port</button>
      <hr>
      <button data-t="break_lines" class="chk">New line on CR / LF</button>
      <div class="has-sub"><button class="chk">Special characters<i class="ic arrow">&#xE76C;</i></button>
        <div class="ctx flyout">${SPECIAL.map(([v, l, x]) => `<button data-sc="${v}" class="chk radio">${l}<small>${escH(x)}</small></button>`).join('')}</div>
      </div>
      <hr>
      <button data-a="copy" class="chk">Copy<small>Ctrl+C</small></button>
      <button data-a="pause" class="chk">Pause auto-scroll</button>
      <button data-a="clear" class="chk">Clear window</button>`;
    document.body.appendChild(menu);
    menu.addEventListener('contextmenu', e => e.preventDefault());
    menu.addEventListener('click', async e => {
      const b = e.target.closest('button'); if (!b) return;
      if (b.dataset.t) { cfg[b.dataset.t] = !cfg[b.dataset.t]; changed(b.dataset.t); }
      else if (b.dataset.sc) { cfg.special_chars = b.dataset.sc; changed('special_chars'); }
      else if (b.dataset.a === 'copy') {
        try { await navigator.clipboard.writeText(menuTerm.text(true)); } catch {}
      } else if (b.dataset.a === 'pause') { menuTerm.setPaused(!menuTerm.paused); onChange('pause'); }
      else if (b.dataset.a === 'clear') menuTerm.clear();
      else return;                         // the "Special characters" row only opens its flyout
      hideMenu();
    });
    document.addEventListener('mousedown', e => { if (menu.classList.contains('show') && !menu.contains(e.target)) hideMenu(); });
    document.addEventListener('keydown', e => { if (e.key === 'Escape') hideMenu(); });
    window.addEventListener('blur', hideMenu);
    window.addEventListener('resize', hideMenu);
  }
  function changed(key) {
    applyClasses();
    if (key === 'special_chars' || key === 'break_lines') all.forEach(t => t.rerender());
    onChange(key);
  }
  function showMenu(term, x, y) {
    if (!menu) buildMenu();
    menuTerm = term;
    menu.querySelectorAll('[data-t]').forEach(b => b.classList.toggle('on', !!cfg[b.dataset.t]));
    menu.querySelectorAll('[data-sc]').forEach(b => b.classList.toggle('on', b.dataset.sc === cfg.special_chars));
    menu.querySelector('[data-a="pause"]').classList.toggle('on', term.paused);
    const sel = window.getSelection();
    menu.querySelector('[data-a="copy"]').firstChild.textContent =
      sel && !sel.isCollapsed && term.el.contains(sel.anchorNode) ? 'Copy selection' : 'Copy all';
    menu.classList.add('show');
    const r = menu.getBoundingClientRect(), W = innerWidth, H = innerHeight;
    menu.style.left = Math.min(x, W - r.width - 6) + 'px';
    menu.style.top = Math.min(y, H - r.height - 6) + 'px';
    // open the flyout on whichever side has room
    menu.classList.toggle('flip', Math.min(x, W - r.width - 6) + r.width + 190 > W);
  }
  function hideMenu() { if (menu) menu.classList.remove('show'); }

  return {
    Term, render, nowTs, applyClasses,
    init(settings, changeCb) { cfg = settings; onChange = changeCb || (() => {}); applyClasses(); },
    rerenderAll() { applyClasses(); all.forEach(t => t.rerender()); },
  };
})();
