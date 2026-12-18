'use strict';
/* Shared by Term Pro and Term Pro - Diagnostics: update popup and the version
   chip at the bottom left. The check itself is in src/update.rs. */

const UpdateKit = {
  found: null,

  /** S: the app's settings object (check_updates, update_seen). save(): stores it. toast(msg, kind). */
  init(S, version, save, toast) {
    Object.assign(UpdateKit, { S, version, save, toast });
    const d = document.createElement('dialog');
    d.id = 'updDlg';
    d.innerHTML = `<h3>Update available</h3><p id="updText"></p><ul id="updNotes"></ul>
      <div class="dlg-foot"><button class="btn" id="updLater">Later</button>
      <button class="btn primary" id="updGet"><i class="ic">&#xE896;</i>Get the update</button></div>`;
    document.body.appendChild(d);
    $('#updLater').onclick = () => d.close();
    $('#updGet').onclick = () => {
      d.close();
      invoke('open_link', { which: 'releases' }).catch(e => toast(String(e), 'bad'));
    };
    $('#sbVer').onclick = () => UpdateKit.found ? UpdateKit.popup() : UpdateKit.check(true);
    $('#setUpd').checked = !!S.check_updates;
    $('#setUpd').onchange = () => { S.check_updates = $('#setUpd').checked; save(); if (S.check_updates) UpdateKit.check(false); };
    $('#updNow').onclick = () => UpdateKit.check(true);
    // quietly, shortly after start-up and then twice a day while the app stays open
    const auto = () => { if (S.check_updates) UpdateKit.check(false); };
    setTimeout(auto, 3000);
    setInterval(auto, 12 * 3600 * 1000);
  },

  async check(manual) {
    const btn = $('#updNow');
    btn.disabled = true;
    try {
      const r = await invoke('check_update');
      UpdateKit.found = r;
      UpdateKit.mark();
      if (r && (manual || UpdateKit.S.update_seen !== r.version)) UpdateKit.popup();
      else if (!r && manual) UpdateKit.toast(`You have the latest version (${UpdateKit.version}).`, 'good');
    } catch (e) {
      if (manual) UpdateKit.toast(String(e), 'bad'); // an automatic check fails silently: many of these PCs are offline
    } finally { btn.disabled = false; }
  },

  mark() {
    const c = $('#sbVer'), r = UpdateKit.found;
    c.classList.toggle('upd', !!r);
    c.textContent = r ? `v${UpdateKit.version}  →  v${r.version} available` : 'v' + UpdateKit.version;
    c.title = r ? 'See what is new' : 'Check for updates';
  },

  /** The popup opens by itself once per new version; the chip stays until the app is updated. */
  popup() {
    const r = UpdateKit.found, d = $('#updDlg');
    if (d.open) return;
    $('#updText').textContent = `Version ${r.version} is ready. You have ${UpdateKit.version}.`;
    $('#updNotes').replaceChildren(...r.notes.map(n => Object.assign(document.createElement('li'), { textContent: n })));
    d.showModal();
    if (UpdateKit.S.update_seen !== r.version) { UpdateKit.S.update_seen = r.version; UpdateKit.save(); }
  },
};
