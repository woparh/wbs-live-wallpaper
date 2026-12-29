/* WBS Live Wallpaper — ядро интерфейса: оболочка, «Обои», диалоги, события Tauri. */
(function () {
  const { icon, hydrateIcons, $, $$ } = window.WI;
  const T = window.__TAURI__;
  const invoke = function (cmd, args) { return T.core.invoke(cmd, args || {}); };
  const listen = function (ev, cb) { return T.event.listen(ev, cb); };

  const S = {
    snap: null, lib: { items: [], recent: [] }, libLoaded: false,
    page: 'wallpaper',
    libSelected: null, libSearch: '', libSort: 'name', libFilter: 'all', libView: 'list',
    previewSeq: -1, previewUrl: null,
    nowKey: '', libKey: '', pauseKey: '', lastTheme: '',
    refreshTimer: null, refreshBusy: false, refreshAgain: false,
    libTimer: null,
  };

  // ───────────── утилиты ─────────────
  function esc(s) {
    return String(s == null ? '' : s).replace(/[&<>"']/g, function (c) {
      return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c];
    });
  }
  function samePath(a, b) {
    if (!a || !b) return false;
    return String(a).replace(/\//g, '\\').toLowerCase() === String(b).replace(/\//g, '\\').toLowerCase();
  }
  function baseName(p) {
    if (!p) return '';
    const parts = String(p).split(/[\\/]/);
    return parts[parts.length - 1] || String(p);
  }
  function extOf(p) {
    const n = baseName(p);
    const i = n.lastIndexOf('.');
    return i > 0 ? n.slice(i + 1).toUpperCase() : '';
  }
  const IMG_EXT = ['JPG', 'JPEG', 'PNG', 'BMP', 'GIF', 'WEBP', 'TIF', 'TIFF'];
  function isImage(p) { return IMG_EXT.indexOf(extOf(p)) >= 0; }
  function fmtBytes(n) {
    n = Number(n) || 0;
    if (n >= 1073741824) return (n / 1073741824).toFixed(2).replace('.', ',') + ' ГБ';
    if (n >= 1048576) return (n / 1048576).toFixed(1).replace('.', ',') + ' МБ';
    if (n >= 1024) return Math.round(n / 1024) + ' КБ';
    return n + ' Б';
  }
  function fmtDuration(sec) {
    sec = Math.max(0, Math.round(Number(sec) || 0));
    const m = Math.floor(sec / 60), s = sec % 60;
    return m + ':' + (s < 10 ? '0' : '') + s;
  }
  function fmtDate(unix) {
    if (!unix) return '—';
    const d = new Date(unix * 1000);
    const p = function (x) { return x < 10 ? '0' + x : '' + x; };
    return p(d.getDate()) + '.' + p(d.getMonth() + 1) + '.' + d.getFullYear();
  }
  function plural(n, a, b, c) {
    const m10 = n % 10, m100 = n % 100;
    if (m10 === 1 && m100 !== 11) return a;
    if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return b;
    return c;
  }

  let toastTimer = null;
  function toast(msg, tone) {
    const el = $('#toast');
    if (!el) return;
    el.innerHTML = '<span class="toast-ico ' + (tone || 'ok') + '">' + icon(tone === 'warn' ? 'info' : 'check', 15) + '</span><span>' + esc(msg) + '</span>';
    el.hidden = false;
    el.classList.remove('show');
    void el.offsetWidth;
    el.classList.add('show');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(function () { el.classList.remove('show'); setTimeout(function () { el.hidden = true; }, 220); }, 2800);
  }

  // ───────────── модальные окна ─────────────
  let modalEsc = null;
  function closeModal() {
    $('#modal-root').innerHTML = '';
    if (modalEsc) { document.removeEventListener('keydown', modalEsc); modalEsc = null; }
  }
  function openModal(html, cls) {
    closeModal();
    const root = $('#modal-root');
    root.innerHTML = '<div class="modal-back" data-back><div class="modal glass ' + (cls || '') + '" role="dialog" aria-modal="true">' + html + '</div></div>';
    modalEsc = function (ev) { if (ev.key === 'Escape') { ev.preventDefault(); closeModal(); } };
    document.addEventListener('keydown', modalEsc);
    const back = root.querySelector('[data-back]');
    back.addEventListener('mousedown', function (ev) { if (ev.target === back) closeModal(); });
    return root.querySelector('.modal');
  }
  function confirmModal(opts) {
    return new Promise(function (resolve) {
      const m = openModal(
        '<div class="modal-head"><span class="ico tint-pink">' + icon('info', 18) + '</span><div><h3>' + esc(opts.title) + '</h3></div></div>' +
        '<p class="modal-text">' + esc(opts.text || '') + '</p>' +
        '<div class="modal-foot"><button type="button" class="btn" data-m="no">Отмена</button>' +
        '<button type="button" class="btn ' + (opts.danger ? 'primary danger-solid' : 'primary') + '" data-m="yes">' + esc(opts.confirmLabel || 'Подтвердить') + '</button></div>', 'modal-sm');
      const done = function (v) { closeModal(); resolve(v); };
      m.querySelector('[data-m="no"]').onclick = function () { done(false); };
      m.querySelector('[data-m="yes"]').onclick = function () { done(true); };
    });
  }

  // ───────────── Kit-дропдаун (вместо нативного select) ─────────────
  // Возвращает разметку: кнопка-поле + всплывающий список опций. Событие dd-change (bubbles) несёт detail.value.
  function ddHTML(id, value, options, aria, attrs) {
    const cur = options.find(function (o) { return String(o[0]) === String(value); }) || options[0];
    return '<div class="dd" id="' + esc(id) + '" data-dd' + (attrs || '') + '>' +
      '<button type="button" class="field dd-btn" aria-haspopup="listbox" aria-expanded="false" aria-label="' + esc(aria || '') + '">' +
        '<span class="dd-val">' + esc(cur[1]) + '</span>' +
        '<span class="ic-slot dd-ic">' + icon('chevronDown', 14) + '</span>' +
      '</button>' +
      '<div class="dd-menu" role="listbox" aria-label="' + esc(aria || '') + '" hidden>' +
        options.map(function (o) {
          const on = String(o[0]) === String(cur[0]);
          return '<button type="button" class="dd-opt' + (on ? ' active' : '') + '" role="option" aria-selected="' + (on ? 'true' : 'false') + '" data-val="' + esc(String(o[0])) + '">' + esc(o[1]) + '</button>';
        }).join('') +
      '</div></div>';
  }
  function ddSetValue(dd, value) {
    if (!dd) return;
    const v = String(value);
    let label = '';
    $$('.dd-opt', dd).forEach(function (o) {
      const on = o.dataset.val === v;
      o.classList.toggle('active', on);
      o.setAttribute('aria-selected', on ? 'true' : 'false');
      if (on) label = o.textContent;
    });
    const val = $('.dd-val', dd);
    if (val && label) val.textContent = label;
  }
  function ddCloseAll(except) {
    $$('.dd.open').forEach(function (d) {
      if (d === except) return;
      d.classList.remove('open');
      const m = $('.dd-menu', d); if (m) m.hidden = true;
      const b = $('.dd-btn', d); if (b) b.setAttribute('aria-expanded', 'false');
    });
  }
  function ddToggle(dd) {
    if (!dd) return;
    const open = !dd.classList.contains('open');
    ddCloseAll(dd);
    dd.classList.toggle('open', open);
    const m = $('.dd-menu', dd); if (m) m.hidden = !open;
    const b = $('.dd-btn', dd); if (b) b.setAttribute('aria-expanded', open ? 'true' : 'false');
    if (open) {
      const cur = $('.dd-opt.active', dd) || $('.dd-opt', dd);
      if (cur) cur.focus();
    }
  }
  function initDropdowns() {
    document.addEventListener('click', function (ev) {
      const opt = ev.target.closest('.dd-opt');
      if (opt) {
        const dd = opt.closest('.dd');
        const v = opt.dataset.val;
        const b = $('.dd-btn', dd);
        ddCloseAll();
        ddSetValue(dd, v);
        if (b) b.focus();
        dd.dispatchEvent(new CustomEvent('dd-change', { bubbles: true, detail: { value: v } }));
        return;
      }
      const btn = ev.target.closest('.dd-btn');
      if (btn) { ddToggle(btn.closest('.dd')); return; }
      if (!ev.target.closest('.dd')) ddCloseAll();
    });
    document.addEventListener('keydown', function (ev) {
      const open = $('.dd.open');
      if (!open) return;
      if (ev.key === 'Escape') {
        ev.preventDefault(); ev.stopPropagation();
        ddCloseAll();
        const b = $('.dd-btn', open); if (b) b.focus();
        return;
      }
      if (ev.key === 'ArrowDown' || ev.key === 'ArrowUp') {
        ev.preventDefault();
        const opts = $$('.dd-opt', open);
        const i = opts.indexOf(document.activeElement);
        const next = ev.key === 'ArrowDown' ? (i + 1) % opts.length : (i - 1 + opts.length) % opts.length;
        if (opts[next]) opts[next].focus();
        return;
      }
      if (ev.key === 'Tab') ddCloseAll();
    });
  }

  // ───────────── окно и тема ─────────────
  function setMax(max) {
    document.body.dataset.max = max ? '1' : '0';
    document.body.dataset.wbsgMax = max ? '1' : '0';
    const b = $('#win-max');
    if (b) {
      b.innerHTML = icon(max ? 'restore' : 'maximize', 14);
      b.title = max ? 'Восстановить' : 'Развернуть';
      b.setAttribute('aria-label', b.title);
    }
  }
  async function toggleMax() {
    try { setMax(await invoke('window_toggle_maximize')); } catch (e) { console.error(e); }
  }

  function resolvedTheme(cfg) {
    if (cfg.theme === 'auto') return window.matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
    return cfg.theme === 'light' ? 'light' : 'dark';
  }
  function applyChrome(snap, force) {
    if (!snap) return;
    const cfg = snap.config;
    const body = document.body;
    const theme = resolvedTheme(cfg);
    if (body.dataset.theme !== theme) { body.dataset.theme = theme; force = true; }
    if (body.dataset.accent !== cfg.accent) { body.dataset.accent = cfg.accent; }
    const glass = cfg.wbsglass.on ? 'on' : 'off';
    if (body.dataset.wbsglass !== glass) { body.dataset.wbsglass = glass; force = true; }
    body.style.setProperty('--wbsg-tint', String(cfg.wbsglass.tint));
    body.style.setProperty('--wbsg-refract', String(cfg.wbsglass.refract));
    body.style.setProperty('--wbsg-surface', String(cfg.wbsglass.surface));
    body.style.setProperty('--wbsg-frost', '52');
    body.style.setProperty('--wbsg-sat', '50');

    // статус-пилюля и ошибки
    const pill = $('#status-pill');
    pill.className = 'status-pill ' + (snap.status_tone || '');
    pill.querySelector('span').textContent = snap.status_label;
    const errBar = $('#error-bar');
    const errText = snap.error || (snap.status === 'error' ? (snap.config.video ? 'Не удалось открыть обои: ' + baseName(snap.config.video) : 'Обои не выбраны') : '');
    if (errText) { errText2(errBar, errText); } else { errBar.hidden = true; }

    // кнопка паузы
    const pkey = [snap.manual_pause, snap.status, snap.info ? 1 : 0].join('|');
    if (pkey !== S.pauseKey || force) {
      S.pauseKey = pkey;
      const b = $('#btn-pause');
      if (b) {
        const paused = !!snap.manual_pause;
        b.innerHTML = icon(paused ? 'play' : 'pause', 16) + '<span>' + (paused ? 'Продолжить' : 'Пауза') + '</span>';
        b.disabled = !snap.info && snap.status === 'idle';
        b.classList.toggle('is-paused', paused);
      }
    }
    // точка обновления
    const updReady = snap.update && (snap.update.phase === 'available' || snap.update.phase === 'ready');
    $('#rail-upd-dot').hidden = !updReady;
    const avc = $('#about-ver-chip');
    if (avc) avc.textContent = 'v' + snap.version;

    renderInspector(snap, force);
    if (S.page === 'settings') window.WSettings.sync(snap, force);
    if (S.page === 'about') window.WAbout.sync(snap, force);
    if (window.WPlaylist) window.WPlaylist.onSnap(snap);
  }
  function errText2(el, text) {
    el.hidden = false;
    el.querySelector('#error-text').textContent = text;
  }

  // ───────────── инспектор «Сейчас на экране» ─────────────
  function fitLabel(snap, id) {
    const f = (snap.fit_options || []).find(function (x) { return x.id === id; });
    return f ? f.label : id;
  }
  function renderInspector(snap, force) {
    if (!snap) return;
    const cfg = snap.config;
    const cur = snap.current || cfg.video || '';
    const name = snap.current_name || baseName(cfg.video) || 'Обои не выбраны';
    const key = JSON.stringify([cur, name, snap.info, snap.file_size, snap.status, snap.manual_pause, snap.overlay_pause, snap.overlay_reason, snap.attached, snap.error, cfg.fit, cfg.active_playlist, snap.active_playlist_name, snap.rotation_seconds, S.previewUrl]);
    if (key === S.nowKey && !force) return;
    S.nowKey = key;

    const has = !!cur;
    const img = $('#now-img');
    const ph = $('#now-placeholder');
    if (has && S.previewUrl) {
      if (img.getAttribute('src') !== S.previewUrl) img.src = S.previewUrl;
      img.hidden = false; ph.hidden = true;
    } else {
      img.hidden = true; ph.hidden = false;
      ph.querySelector('span:last-child').textContent = has ? (snap.info ? 'Кадр ещё не готов' : 'Подготовка превью…') : 'Обои не выбраны';
    }
    $('#now-name').textContent = name;
    $('#now-name').title = cur || '';
    const ext = extOf(cur);
    const chip = $('#now-format');
    if (ext) { chip.hidden = false; chip.textContent = ext; chip.className = 'chip ' + (isImage(cur) ? 'cyan' : 'green'); }
    else chip.hidden = true;

    let sub = snap.status_label;
    if (snap.status === 'paused' && snap.overlay_pause && snap.overlay_reason) sub = 'автопауза · ' + snap.overlay_reason;
    else if (snap.status === 'playing') sub = cfg.active_playlist ? 'плейлист · ' + (snap.active_playlist_name || cfg.active_playlist) : 'воспроизведение';
    else if (snap.status === 'paused') sub = 'пауза';
    else if (snap.status === 'idle') sub = 'ожидание';
    $('#now-sub').textContent = sub;

    // бейджи на превью
    const badges = [];
    if (snap.status === 'paused' || snap.manual_pause || snap.overlay_pause) badges.push('<span class="now-badge">' + icon(snap.manual_pause ? 'pause' : 'clock', 12) + (snap.overlay_pause ? 'Автопауза' : 'Пауза') + '</span>');
    if (cfg.active_playlist && snap.info) badges.push('<span class="now-badge">' + icon('listVideo', 12) + 'Плейлист' + (snap.rotation_seconds ? ' · ' + snap.rotation_seconds + ' с' : '') + '</span>');
    $('#now-badges').innerHTML = badges.join('');

    const libItem = S.lib.items.find(function (i) { return samePath(i.path, cur); });
    const size = snap.file_size || (libItem ? libItem.bytes : 0);
    const info = snap.info;
    const rows = [];
    if (info) rows.push(['Кадр', info.width + ' × ' + info.height]);
    else if (ext) rows.push(['Формат', isImage(cur) ? 'Изображение' : 'Видео']);
    if (info && info.fps > 0) rows.push(['Кадры', String(Math.round(info.fps * 100) / 100).replace('.', ',') + ' к/с']);
    if (info && info.duration_s > 0) rows.push(['Длительность', fmtDuration(info.duration_s)]);
    if (size > 0) rows.push(['Размер', fmtBytes(size)]);
    rows.push(['Раскладка', fitLabel(snap, cfg.fit)]);
    let plText = 'одиночный файл';
    if (cfg.active_playlist) {
      plText = snap.active_playlist_name || cfg.active_playlist;
      if (snap.rotation_seconds > 0) plText += ' · ' + snap.rotation_seconds + ' с';
      else if (snap.rotation_seconds === 0) plText += ' · вручную';
    }
    rows.push(['Плейлист', plText]);
    rows.push(['Движок', snap.attached ? 'Рабочий стол · привязан' : (snap.info ? 'подключение…' : '—')]);
    $('#now-kv').innerHTML = rows.map(function (r) {
      return '<div class="kv"><span>' + esc(r[0]) + '</span><b>' + esc(r[1]) + '</b></div>';
    }).join('');
  }

  async function syncPreview(snap) {
    if (snap.preview_seq === S.previewSeq) return;
    const seq = snap.preview_seq;
    S.previewSeq = seq;
    if (!seq) { S.previewUrl = null; renderInspector(S.snap, true); return; }
    try {
      const p = await invoke('get_preview');
      if (S.previewSeq === seq) {
        S.previewUrl = (p && p.seq === seq) ? p.url : null;
        renderInspector(S.snap, true);
      }
    } catch (e) { console.error(e); }
  }

  // ───────────── снимок состояния ─────────────
  function scheduleRefresh() {
    clearTimeout(S.refreshTimer);
    S.refreshTimer = setTimeout(function () { refreshSnapshot(); }, 70);
  }
  async function refreshSnapshot() {
    if (S.refreshBusy) { S.refreshAgain = true; return; }
    S.refreshBusy = true;
    let snap;
    try {
      snap = await invoke('snapshot');
    } catch (e) {
      S.refreshBusy = false;
      console.error('snapshot', e);
      return;
    }
    S.refreshBusy = false;
    const first = !S.snap;
    S.snap = snap;
    applyChrome(snap);
    if (first) await afterFirstSnapshot(snap);
    await syncPreview(snap);
    if (S.refreshAgain) { S.refreshAgain = false; scheduleRefresh(); }
  }

  async function afterFirstSnapshot(snap) {
    window.WSettings.build(snap);
    window.WSettings.bindHandlers({ set: setConfig, act: settingsAct });
    window.WSettings.sync(snap, true);
    window.WAbout.build(snap);
    window.WAbout.bindHandlers({ act: aboutAct, openUrl: openUrl });
    window.WAbout.sync(snap);
    window.WPlaylist.init({
      invoke: invoke, toast: toast, confirmModal: confirmModal, openModal: openModal, closeModal: closeModal,
      esc: esc, samePath: samePath, baseName: baseName, isImage: isImage, fmtBytes: fmtBytes, fmtDate: fmtDate,
      scheduleRefresh: scheduleRefresh, getSnap: function () { return S.snap; },
      getLibrary: function () { return S.lib; }, refreshLibrary: refreshLibrary,
    });
    await refreshLibrary();
    await window.WPlaylist.refresh();
    setMax(await invoke('window_is_maximized').catch(function () { return false; }));
  }

  async function setConfig(key, value) {
    try {
      const cfg = await invoke('set_config', { key: key, value: value });
      if (S.snap) S.snap.config = cfg;
      applyChrome(S.snap, true);
      scheduleRefresh();
    } catch (e) {
      toast('Не удалось сохранить: ' + e, 'warn');
      // Вернуть переключатели к фактическому состоянию из снимка.
      if (S.snap) applyChrome(S.snap, true);
    }
  }

  async function settingsAct(name) {
    try {
      if (name === 'force') { await invoke('force_apply'); toast('Применяю обои принудительно…'); }
      else if (name === 'fx-reset') await setConfig('effects', { brightness: 0, contrast: 0, saturation: 0, hue: 0, sharpness: 0 });
      else if (name === 'wbsg-reset') {
        const on = S.snap ? !!S.snap.config.wbsglass.on : true;
        await setConfig('wbsglass', { on: on, tint: 50, refract: 67, surface: 62 });
      }
      else if (name === 'export') {
        const r = await invoke('export_settings');
        if (r) toast('Настройки, плейлисты и избранное экспортированы');
      }
      else if (name === 'import') {
        const r = await invoke('import_settings');
        if (r) {
          toast('Настройки, плейлисты и избранное импортированы');
          await refreshLibrary();
          await window.WPlaylist.refresh(true);
          scheduleRefresh();
        }
      }
      else if (name === 'open-config') await invoke('open_config');
      else if (name === 'open-logs') await invoke('open_logs');
      else if (name === 'exit') {
        const ok = await confirmModal({ title: 'Выйти из программы?', text: 'Обои перестанут отображаться, а окно закроется. Программа останавливает рендер и полностью завершается.', confirmLabel: 'Выйти', danger: true });
        if (ok) await invoke('exit_app');
      }
    } catch (e) { toast(String(e), 'warn'); scheduleRefresh(); }
  }

  async function aboutAct(name) {
    try {
      if (name === 'check-update' || name === 'check') { await invoke('check_update'); scheduleRefresh(); }
      else if (name === 'fetch') { await invoke('fetch_update'); scheduleRefresh(); }
      else if (name === 'install') { const exit = await invoke('install_update'); if (!exit) scheduleRefresh(); }
    } catch (e) { toast(String(e), 'warn'); scheduleRefresh(); }
  }
  function openUrl(url) {
    invoke('open_url', { url: url }).catch(function () { toast('Не удалось открыть ссылку', 'warn'); });
  }

  // ───────────── библиотека ─────────────
  async function refreshLibrary() {
    try {
      const data = await invoke('library_list');
      S.lib = data;
      S.libLoaded = true;
      if (S.libSelected && !data.items.some(function (i) { return samePath(i.path, S.libSelected); })) S.libSelected = null;
      if (!S.libSelected && S.snap) {
        const cur = S.snap.current || S.snap.config.video;
        if (cur) {
          const hit = data.items.find(function (i) { return samePath(i.path, cur); });
          if (hit) S.libSelected = hit.path;
        }
      }
      renderLibrary();
      if (S.page === 'playlist' && window.WPlaylist) window.WPlaylist.onLibrary();
    } catch (e) { console.error('library_list', e); }
  }

  function visibleLibrary() {
    const items = S.lib.items.slice();
    let out;
    if (S.libFilter === 'fav') out = items.filter(function (i) { return i.favorite; });
    else if (S.libFilter === 'recent') {
      out = [];
      S.lib.recent.forEach(function (rp) {
        const hit = items.find(function (i) { return samePath(i.path, rp); });
        if (hit && out.indexOf(hit) < 0) out.push(hit);
      });
    } else out = items;
    const q = S.libSearch.trim().toLowerCase();
    if (q) out = out.filter(function (i) { return baseName(i.path).toLowerCase().indexOf(q) >= 0; });
    if (S.libFilter !== 'recent') {
      if (S.libSort === 'size') out.sort(function (a, b) { return (b.bytes || 0) - (a.bytes || 0); });
      else if (S.libSort === 'date') out.sort(function (a, b) { return (b.modified || 0) - (a.modified || 0); });
      else out.sort(function (a, b) { return baseName(a.path).localeCompare(baseName(b.path), 'ru', { numeric: true }); });
    }
    return out;
  }

  function renderLibrary(force) {
    const snap = S.snap;
    if (!snap || !S.libLoaded) return;
    const items = S.lib.items;
    const favCount = items.filter(function (i) { return i.favorite; }).length;
    const cur = snap.current || '';
    const cfg = snap.config;
    const key = JSON.stringify([items, S.lib.recent, S.libFilter, S.libSearch, S.libSort, S.libView, S.libSelected, cur, cfg.video, cfg.active_playlist]);
    if (key === S.libKey && !force) return;
    const prevSelected = S.libSelected;
    S.libKey = key;

    $('#lib-count').textContent = items.length + ' ' + plural(items.length, 'файл', 'файла', 'файлов') + ' · ' + favCount + ' в избранном';
    const out = visibleLibrary();
    const list = $('#lib-list');
    const empty = $('#lib-empty');
    list.classList.toggle('grid', S.libView === 'grid');
    if (!out.length) {
      list.innerHTML = '';
      empty.hidden = false;
      const noneFiltered = items.length > 0;
      $('#lib-empty-text').textContent = noneFiltered
        ? (S.libSearch.trim() ? 'По запросу «' + S.libSearch.trim() + '» ничего не найдено.' : (S.libFilter === 'fav' ? 'В избранном пока пусто — отметьте обои звёздочкой.' : 'Недавних обоев пока нет — поставьте что-нибудь из библиотеки.'))
        : 'Библиотека пуста. Добавьте видео или фото — они появятся здесь.';
      $('#lib-empty-add').hidden = noneFiltered;
    } else {
      empty.hidden = true;
      list.innerHTML = out.map(function (it) {
        const isCur = samePath(cur, it.path) || (!cfg.active_playlist && samePath(cfg.video || '', it.path) && !snap.current);
        const sel = S.libSelected && samePath(S.libSelected, it.path);
        const img = it.kind === 'image' || isImage(it.path);
        return '<div class="lib-row' + (sel ? ' selected' : '') + (isCur ? ' current' : '') + '" data-path="' + esc(it.path) + '" tabindex="0" role="button" aria-label="' + esc(baseName(it.path)) + '">' +
          '<span class="lib-thumb ' + (img ? 'img' : 'video') + '">' + icon(img ? 'image' : 'film', 19) + '</span>' +
          '<div class="lib-meta"><b>' + esc(baseName(it.path)) + '</b><small>' + (img ? 'Фото' : 'Видео') + ' · ' + fmtBytes(it.bytes) + ' · ' + fmtDate(it.modified) + '</small></div>' +
          (isCur ? '<span class="chip green now-chip">Сейчас</span>' : '') +
          '<div class="lib-row-actions">' +
            '<button type="button" class="icon-btn star' + (it.favorite ? ' on' : '') + '" data-act="fav" title="' + (it.favorite ? 'Убрать из избранного' : 'В избранное') + '" aria-label="Избранное">' + icon('star', 15) + '</button>' +
            '<button type="button" class="icon-btn danger" data-act="del" title="Удалить из библиотеки" aria-label="Удалить из библиотеки">' + icon('trash', 15) + '</button>' +
            '<button type="button" class="icon-btn play" data-act="apply" title="Поставить обоями" aria-label="Поставить обоями">' + icon('play', 14) + '</button>' +
          '</div></div>';
      }).join('');
      if (force && prevSelected) {
        // Прокручиваем только сам список: scrollIntoView сдвигал бы и страницу целиком.
        const row = list.querySelector('.lib-row.selected');
        if (row) {
          const rr = row.getBoundingClientRect(), lr = list.getBoundingClientRect();
          if (rr.bottom > lr.bottom) list.scrollTop += rr.bottom - lr.bottom + 8;
          else if (rr.top < lr.top) list.scrollTop -= lr.top - rr.top + 8;
        }
      }
    }
    if (S.page === 'playlist' && window.WPlaylist) window.WPlaylist.onSnap(snap);
  }

  async function applyVideo(path, quiet) {
    try {
      const lib = await invoke('apply_video', { path: path });
      S.libSelected = lib;
      if (!quiet) toast('Обои: ' + baseName(lib));
      await refreshLibrary();
      scheduleRefresh();
    } catch (e) { toast(String(e), 'warn'); scheduleRefresh(); }
  }

  async function pickVideo() {
    try {
      const lib = await invoke('pick_video_dialog');
      if (lib) {
        S.libSelected = lib;
        toast('Обои: ' + baseName(lib));
        await refreshLibrary();
        scheduleRefresh();
      }
    } catch (e) { toast(String(e), 'warn'); scheduleRefresh(); }
  }

  async function importDialog() {
    try {
      const rep = await invoke('import_dialog');
      if (!rep) return;
      await refreshLibrary();
      if (rep.paths.length) {
        S.libSelected = rep.paths[0];
        renderLibrary(true);
        const added = Math.max(0, rep.paths.length - rep.existing);
        const parts = [];
        if (added > 0) parts.push('добавлено: ' + added);
        if (rep.existing > 0) parts.push('уже в библиотеке: ' + rep.existing);
        if (rep.skipped > 0) parts.push('пропущено: ' + rep.skipped);
        toast('Библиотека · ' + parts.join(', '));
      } else {
        toast('Файлы не добавлены: формат не поддерживается', 'warn');
      }
    } catch (e) { toast(String(e), 'warn'); }
  }

  async function handleDropped(paths) {
    if (!paths || !paths.length) return;
    try {
      const rep = await invoke('import_paths', { paths: paths });
      await refreshLibrary();
      if (rep.paths.length) {
        await applyVideo(rep.paths[0], rep.paths.length === 1 ? false : true);
        if (rep.paths.length > 1) toast('Добавлено в библиотеку: ' + rep.paths.length);
      } else {
        toast('Формат не поддерживается', 'warn');
      }
    } catch (e) { toast(String(e), 'warn'); }
  }

  async function toggleFavorite(path) {
    try {
      const fav = await invoke('toggle_favorite', { path: path });
      await refreshLibrary();
      toast(fav ? 'Добавлено в избранное' : 'Убрано из избранного');
    } catch (e) { toast(String(e), 'warn'); }
  }
  async function deleteLibraryItem(path) {
    const ok = await confirmModal({
      title: 'Удалить файл из библиотеки?',
      text: baseName(path) + ' будет удалён из библиотеки и с диска. Если это текущие одиночные обои, ссылка в настройках сбросится.',
      confirmLabel: 'Удалить', danger: true,
    });
    if (!ok) return;
    try {
      await invoke('delete_library_item', { path: path });
      await refreshLibrary();
      toast('Удалено из библиотеки');
      scheduleRefresh();
    } catch (e) { toast('Не удалось удалить: ' + e, 'warn'); }
  }

  // ───────────── навигация ─────────────
  function goPage(page) {
    if (S.page === page) return;
    S.page = page;
    $$('.rail-item[data-page]').forEach(function (b) { b.classList.toggle('active', b.dataset.page === page); });
    $$('.page[data-view]').forEach(function (el) {
      if (el.dataset.view === page) {
        el.hidden = false;
        el.style.animation = 'none';
        void el.offsetWidth;
        el.style.animation = '';
      } else el.hidden = true;
    });
    $('#content').scrollTop = 0;
    if (page === 'wallpaper') { refreshLibrary(); scheduleRefresh(); }
    else if (page === 'playlist' && window.WPlaylist) window.WPlaylist.onPageEnter();
    else if (page === 'settings' && S.snap) window.WSettings.sync(S.snap, true);
    else if (page === 'about' && S.snap) window.WAbout.sync(S.snap, true);
  }

  // ───────────── привязка событий ─────────────
  function bindChrome() {
    $('#win-min').addEventListener('click', function () { invoke('window_minimize').catch(function () {}); });
    $('#win-max').addEventListener('click', toggleMax);
    $('#win-close').addEventListener('click', function () { invoke('window_hide').catch(function (e) { toast(String(e), 'warn'); }); });
    const tb = $('#titlebar');
    tb.addEventListener('dblclick', function (ev) { if (!ev.target.closest('button')) toggleMax(); });
    $$('.rail-item[data-page]').forEach(function (b) { b.addEventListener('click', function () { goPage(b.dataset.page); }); });
    $('#rail-add').addEventListener('click', pickVideo);
    let rt = null;
    window.addEventListener('resize', function () { clearTimeout(rt); rt = setTimeout(function () { invoke('window_is_maximized').then(setMax).catch(function () {}); }, 140); });
    window.matchMedia('(prefers-color-scheme: light)').addEventListener('change', function () { if (S.snap && S.snap.config.theme === 'auto') applyChrome(S.snap, true); });
  }

  function bindWallpaper() {
    $('#btn-pick').addEventListener('click', pickVideo);
    $('#lib-import').addEventListener('click', importDialog);
    $('#lib-empty-add').addEventListener('click', importDialog);
    $('#btn-prev').addEventListener('click', function () { invoke('prev_media').catch(function () {}); scheduleRefresh(); });
    $('#btn-next').addEventListener('click', function () { invoke('next_media').catch(function () {}); scheduleRefresh(); });
    $('#btn-pause').addEventListener('click', function () { invoke('toggle_pause').catch(function () {}); scheduleRefresh(); });
    $('#btn-force').addEventListener('click', function () { invoke('force_apply').catch(function () {}); toast('Применяю обои принудительно…'); scheduleRefresh(); });

    $('#lib-search').addEventListener('input', function (ev) { S.libSearch = ev.target.value; renderLibrary(); });
    $('#lib-filter').addEventListener('click', function (ev) {
      const b = ev.target.closest('button[data-val]');
      if (!b) return;
      S.libFilter = b.dataset.val;
      $$('#lib-filter button').forEach(function (x) { x.classList.toggle('active', x === b); });
      renderLibrary();
    });
    $('#lib-sort').addEventListener('dd-change', function (ev) { S.libSort = ev.detail.value; renderLibrary(); });
    $('#lib-view').addEventListener('click', function () {
      S.libView = S.libView === 'list' ? 'grid' : 'list';
      const b = $('#lib-view');
      b.innerHTML = icon(S.libView === 'grid' ? 'list' : 'grid', 15);
      b.title = S.libView === 'grid' ? 'Вид: сеткой' : 'Вид: списком';
      renderLibrary();
    });

    const list = $('#lib-list');
    list.addEventListener('click', function (ev) {
      const row = ev.target.closest('.lib-row');
      if (!row) return;
      const path = row.dataset.path;
      const act = ev.target.closest('[data-act]');
      if (act) {
        const a = act.dataset.act;
        if (a === 'fav') toggleFavorite(path);
        else if (a === 'del') deleteLibraryItem(path);
        else if (a === 'apply') applyVideo(path);
        return;
      }
      S.libSelected = path;
      renderLibrary(true);
    });
    list.addEventListener('dblclick', function (ev) {
      if (ev.target.closest('button')) return;
      const row = ev.target.closest('.lib-row');
      if (row) applyVideo(row.dataset.path);
    });
    list.addEventListener('keydown', function (ev) {
      if (ev.key !== 'Enter' && ev.key !== ' ') return;
      const row = ev.target.closest('.lib-row');
      if (!row || ev.target.closest('button')) return;
      ev.preventDefault();
      applyVideo(row.dataset.path);
    });
  }

  // ───────────── запуск ─────────────
  async function init() {
    hydrateIcons(document);
    initDropdowns();
    bindChrome();
    bindWallpaper();
    try {
      await listen('state-changed', scheduleRefresh);
      await listen('pick-video', function () { pickVideo(); });
      await listen('tauri://drag-enter', function () { $('#drop-veil').hidden = false; });
      await listen('tauri://drag-leave', function () { $('#drop-veil').hidden = true; });
      await listen('tauri://drag-drop', function (ev) {
        $('#drop-veil').hidden = true;
        const paths = (ev.payload && ev.payload.paths) || [];
        handleDropped(paths);
      });
    } catch (e) { console.error('listen', e); }
    await refreshSnapshot();
    setInterval(function () {
      if (document.hidden) return;
      refreshSnapshot();
    }, 1000);
    setInterval(function () {
      if (document.hidden) return;
      if (S.page === 'wallpaper' || S.page === 'playlist') refreshLibrary();
    }, 2000);
  }

  window.WUI = { toast: toast, confirmModal: confirmModal, openModal: openModal, closeModal: closeModal, invoke: invoke, ddHTML: ddHTML, ddSetValue: ddSetValue };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();
