/* WBS Live Wallpaper — страница «Плейлисты»: список, редактор, выбор обоев из библиотеки. */
(function () {
  const { icon, $, $$ } = window.WI;
  let A = null;
  let playlists = [];
  let selectedId = null;
  let draft = null;
  let dirty = false;
  let sideKey = '', editorKey = '', libKey = '';
  let saveTimer = null;
  let lastSnap = null;
  const MAX_ITEMS = 64;
  const INTERVALS = [[0, 'Вручную'], [10, '10 секунд'], [30, '30 секунд'], [60, '1 минута'], [300, '5 минут'], [900, '15 минут'], [3600, '1 час']];

  function plural(n, a, b, c) {
    const m10 = n % 10, m100 = n % 100;
    if (m10 === 1 && m100 !== 11) return a;
    if (m10 >= 2 && m10 <= 4 && (m100 < 12 || m100 > 14)) return b;
    return c;
  }
  function secLabel(s) {
    const hit = INTERVALS.find(function (i) { return i[0] === s; });
    if (hit) return s === 0 ? 'вручную' : hit[1];
    return s + ' с';
  }
  function everyLabel(s) {
    if (s === 0) return 'смена вручную';
    if (s === 60) return 'каждую минуту';
    if (s === 3600) return 'каждый час';
    return 'каждые ' + secLabel(s);
  }
  function clone(x) { return JSON.parse(JSON.stringify(x)); }

  async function refresh(force) {
    let lists;
    try { lists = await A.invoke('playlists_list'); } catch (e) { console.error(e); return; }
    playlists = lists;
    const still = selectedId && lists.some(function (p) { return p.id === selectedId; });
    if (!still) {
      selectedId = lists.length ? lists[0].id : null;
      loadDraft();
    } else if (force || !draft || draft.id !== selectedId) {
      loadDraft();
    }
    renderSide(true);
    renderEditor(true);
  }

  function loadDraft() {
    clearTimeout(saveTimer);
    const pl = playlists.find(function (p) { return p.id === selectedId; });
    draft = pl ? clone(pl) : null;
    dirty = false;
    editorKey = '';
  }

  // ───────────── левая колонка ─────────────
  function renderSide(force) {
    if (!A) return;
    const active = lastSnap ? lastSnap.config.active_playlist : null;
    const key = JSON.stringify([playlists, selectedId, active]);
    if (key === sideKey && !force) return;
    sideKey = key;
    $('#pl-count').textContent = playlists.length + ' из 16';
    $('#pl-empty').hidden = playlists.length > 0;
    $('#pl-list').innerHTML = playlists.map(function (pl) {
      const n = pl.items.length;
      const meta = n + ' ' + plural(n, 'файл', 'файла', 'файлов') + ' · ' + secLabel(pl.seconds) + (pl.shuffle ? ' · перемешивание' : '') + (pl.loop ? '' : ' · без цикла');
      const isActive = active === pl.id;
      return '<button type="button" class="pl-item' + (pl.id === selectedId ? ' active' : '') + '" data-id="' + A.esc(pl.id) + '" aria-pressed="' + (pl.id === selectedId) + '">' +
        '<span class="pl-item-ico">' + icon('listVideo', 16) + '</span>' +
        '<span class="pl-item-txt"><b>' + A.esc(pl.name || 'Плейлист') + '</b><small>' + meta + '</small></span>' +
        (isActive ? '<span class="chip green">Играет</span>' : '') +
      '</button>';
    }).join('');
  }

  // ───────────── редактор ─────────────
  function renderEditor(force) {
    if (!A) return;
    const root = $('#pl-editor');
    const active = lastSnap ? lastSnap.config.active_playlist : null;
    const key = JSON.stringify([draft, selectedId]);
    if (key === editorKey && !force) return;
    editorKey = key;
    if (!draft) {
      root.innerHTML = '<div class="empty-box pl-none">' + icon('listVideo', 36) +
        '<b>Плейлист не выбран</b><span>Создайте новый плейлист или выберите существующий слева.</span>' +
        '<button type="button" class="btn primary sm" data-pl="new">' + icon('plus', 15) + 'Новый плейлист</button></div>';
      return;
    }
    const lib = A.getLibrary().items;
    const intervals = INTERVALS.slice();
    if (!intervals.some(function (i) { return i[0] === draft.seconds; })) intervals.push([draft.seconds, draft.seconds + ' с']);
    const rows = draft.items.map(function (p, i) {
      const it = lib.find(function (x) { return A.samePath(x.path, p); });
      const img = A.isImage(p);
      const name = A.baseName(p);
      const meta = (img ? 'Фото' : 'Видео') + (it ? ' · ' + A.fmtBytes(it.bytes) : '');
      return '<div class="pl-row" data-idx="' + i + '">' +
        '<span class="pl-idx">' + (i + 1) + '</span>' +
        '<span class="lib-thumb sm ' + (img ? 'img' : 'video') + '">' + icon(img ? 'image' : 'film', 15) + '</span>' +
        '<div class="lib-meta"><b>' + A.esc(name) + (it ? '' : ' <span class="chip amber-chip">не найден</span>') + '</b><small>' + meta + '</small></div>' +
        '<button type="button" class="icon-btn danger" data-pl-remove="' + i + '" title="Убрать из плейлиста" aria-label="Убрать из плейлиста">' + icon('x', 15) + '</button>' +
      '</div>';
    }).join('');
    const itemsHtml = rows || '<div class="empty-box sm pl-empty-items">' + icon('image', 28) + '<span>В плейлисте пока нет обоев.<br>Нажмите «Добавить из библиотеки» — файлы можно выбрать сразу несколько.</span></div>';
    root.innerHTML =
      '<div class="pl-ed-head">' +
        '<div class="pl-ed-title"><span class="pl-ed-ico">' + icon('pencil', 16) + '</span>' +
          '<input type="text" class="field pl-name" id="pl-name" maxlength="48" value="' + A.esc(draft.name) + '" placeholder="Название плейлиста" aria-label="Название плейлиста" autocomplete="off" spellcheck="false">' +
          '<span class="chip green" id="pl-playing-chip"' + (active === draft.id ? '' : ' hidden') + '><i class="pulse-dot"></i>Играет</span>' +
        '</div>' +
        '<div class="pl-ed-actions">' +
          '<button type="button" class="btn primary sm" data-pl="play">' + icon('play', 15) + 'Запустить</button>' +
          '<button type="button" class="btn sm" data-pl="save">' + icon('save', 14) + 'Сохранить</button>' +
          '<button type="button" class="btn icon sm ghost danger" data-pl="delete" title="Удалить плейлист" aria-label="Удалить плейлист">' + icon('trash', 15) + '</button>' +
        '</div>' +
      '</div>' +
      '<div class="pl-opts">' +
        '<div class="pl-opt"><span class="label">Интервал смены</span>' +
          window.WUI.ddHTML('pl-interval', draft.seconds, intervals, 'Интервал смены') +
          '<div class="hint">Через сколько секунд переключать на следующий элемент. Видео всегда зацикливается.</div></div>' +
        '<div class="pl-tgls">' +
          '<div class="pl-tgl"><div class="txt"><b>' + icon('shuffle', 14) + 'Перемешивать</b><small>Случайный порядок внутри круга; новый круг — тем же порядком</small></div>' +
            '<button type="button" class="toggle' + (draft.shuffle ? ' on' : '') + '" role="switch" aria-label="Перемешивать" data-pl-toggle="shuffle"></button></div>' +
          '<div class="pl-tgl"><div class="txt"><b>' + icon('repeat', 14) + 'По кругу</b><small>После последнего элемента вернуться к первому; иначе автосмена остановится</small></div>' +
            '<button type="button" class="toggle' + (draft.loop ? ' on' : '') + '" role="switch" aria-label="По кругу" data-pl-toggle="loop"></button></div>' +
        '</div>' +
      '</div>' +
      '<div class="pl-items-head"><div><b>Обои в плейлисте</b><small>' + draft.items.length + ' из ' + MAX_ITEMS + ' · ' + everyLabel(draft.seconds) + '</small></div>' +
        '<div class="pl-items-act">' +
          '<button type="button" class="btn sm" data-pl="add">' + icon('plus', 14) + 'Добавить из библиотеки</button>' +
          '<button type="button" class="btn sm ghost danger" data-pl="clear"' + (draft.items.length ? '' : ' disabled') + '>Очистить</button>' +
        '</div></div>' +
      '<div class="pl-items">' + itemsHtml + '</div>' +
      '<div class="card-foot"><span class="hint">Изменения сохраняются на диск автоматически; активный плейлист подхватывает новый состав без перезапуска.</span></div>';
  }

  // ───────────── сохранение и действия ─────────────
  function queueSave(delay) {
    dirty = true;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(function () { saveDraft(false, false); }, delay || 800);
  }

  async function saveDraft(showToast, structural) {
    clearTimeout(saveTimer);
    if (!draft) return false;
    if (!String(draft.name || '').trim()) draft.name = 'Плейлист';
    const payload = { id: draft.id, name: draft.name, items: draft.items.slice(), seconds: draft.seconds, shuffle: !!draft.shuffle, loop: !!draft.loop };
    try {
      const lists = await A.invoke('playlist_save', { pl: payload });
      playlists = lists;
      const saved = lists.find(function (p) { return p.id === payload.id; });
      if (saved) draft = clone(saved);
      dirty = false;
      renderSide(true);
      if (structural) renderEditor(true);
      if (showToast) A.toast('Плейлист сохранён');
      A.scheduleRefresh();
      return true;
    } catch (e) {
      A.toast(String(e), 'warn');
      renderEditor(true);
      return false;
    }
  }

  async function playDraft() {
    const ok = await saveDraft(false, false);
    if (!ok) return;
    if (!draft || !draft.items.length) { A.toast('Плейлист пуст — добавьте обои из библиотеки', 'warn'); return; }
    try {
      await A.invoke('playlist_play', { id: draft.id });
      A.toast('Плейлист запущен');
      A.scheduleRefresh();
    } catch (e) { A.toast(String(e), 'warn'); }
  }

  async function newPlaylist() {
    try {
      const pl = await A.invoke('playlist_new');
      playlists.push(pl);
      selectedId = pl.id;
      loadDraft();
      renderSide(true);
      renderEditor(true);
      A.toast('Создан новый плейлист');
      A.scheduleRefresh();
    } catch (e) { A.toast(String(e), 'warn'); }
  }

  async function deleteDraft() {
    if (!draft) return;
    const name = draft.name || 'Плейлист';
    const ok = await A.confirmModal({ title: 'Удалить плейлист?', text: '«' + name + '» будет удалён. Файлы в библиотеке останутся на месте.', confirmLabel: 'Удалить', danger: true });
    if (!ok) return;
    try {
      playlists = await A.invoke('playlist_delete', { id: draft.id });
      selectedId = playlists.length ? playlists[0].id : null;
      loadDraft();
      renderSide(true);
      renderEditor(true);
      A.toast('Плейлист удалён');
      A.scheduleRefresh();
    } catch (e) { A.toast(String(e), 'warn'); }
  }

  async function selectPlaylist(id) {
    if (id === selectedId) return;
    if (dirty) await saveDraft(false, false);
    selectedId = id;
    loadDraft();
    renderSide(true);
    renderEditor(true);
  }

  // ───────────── выбор обоев из библиотеки ─────────────
  function openPicker() {
    if (!draft) return;
    const picked = new Set();
    const modal = A.openModal(
      '<div class="modal-head"><span class="ico tint-violet">' + icon('listVideo', 18) + '</span>' +
        '<div class="modal-title"><h3>Добавить обои в плейлист</h3><small>«' + A.esc(draft.name || 'Плейлист') + '» · до ' + MAX_ITEMS + ' элементов</small></div>' +
        '<button type="button" class="btn icon sm ghost" data-x aria-label="Закрыть">' + icon('x', 15) + '</button></div>' +
      '<div class="search-box picker-search"><span>' + icon('search', 15) + '</span><input type="search" class="field" id="pick-search" placeholder="Поиск в библиотеке…" autocomplete="off" spellcheck="false"></div>' +
      '<div class="pick-list" id="pick-list"></div>' +
      '<div class="modal-foot"><span class="hint" id="pick-count">Ничего не выбрано</span><span class="spacer"></span>' +
        '<button type="button" class="btn" data-x>Отмена</button>' +
        '<button type="button" class="btn primary" id="pick-add" disabled>' + icon('plus', 15) + 'Добавить</button></div>', 'modal-lg');
    const listEl = modal.querySelector('#pick-list');
    const searchEl = modal.querySelector('#pick-search');
    const countEl = modal.querySelector('#pick-count');
    const addBtn = modal.querySelector('#pick-add');

    function inDraft(p) { return draft.items.some(function (x) { return A.samePath(x, p); }); }
    function draw() {
      const q = searchEl.value.trim().toLowerCase();
      const lib = A.getLibrary().items.filter(function (it) { return !inDraft(it.path); });
      const cand = lib.filter(function (it) { return !q || A.baseName(it.path).toLowerCase().indexOf(q) >= 0; });
      if (!A.getLibrary().items.length) {
        listEl.innerHTML = '<div class="empty-box sm">' + icon('image', 28) + '<span>Библиотека пуста — сначала добавьте обои на странице «Обои».</span></div>';
      } else if (!cand.length) {
        listEl.innerHTML = '<div class="empty-box sm">' + icon('check', 28) + '<span>' + (q ? 'По запросу ничего не найдено.' : 'Все обои из библиотеки уже в этом плейлисте.') + '</span></div>';
      } else {
        listEl.innerHTML = cand.map(function (it) {
          const img = it.kind === 'image' || A.isImage(it.path);
          const on = picked.has(it.path);
          return '<button type="button" class="pick-row' + (on ? ' on' : '') + '" data-path="' + A.esc(it.path) + '" aria-pressed="' + on + '">' +
            '<span class="pick-check">' + icon('check', 12, 3) + '</span>' +
            '<span class="lib-thumb sm ' + (img ? 'img' : 'video') + '">' + icon(img ? 'image' : 'film', 15) + '</span>' +
            '<span class="lib-meta"><b>' + A.esc(A.baseName(it.path)) + '</b><small>' + (img ? 'Фото' : 'Видео') + ' · ' + A.fmtBytes(it.bytes) + (it.favorite ? ' · избранное' : '') + '</small></span></button>';
        }).join('');
      }
      const n = picked.size;
      const room = MAX_ITEMS - draft.items.length;
      countEl.textContent = n ? 'Выбрано: ' + n + (n > room ? ' (поместится ' + room + ')' : '') : 'Ничего не выбрано';
      addBtn.disabled = n === 0 || room <= 0;
    }
    modal.addEventListener('click', function (ev) {
      if (ev.target.closest('[data-x]')) { A.closeModal(); return; }
      const row = ev.target.closest('.pick-row');
      if (row) {
        const p = row.dataset.path;
        if (picked.has(p)) picked.delete(p); else picked.add(p);
        row.classList.toggle('on', picked.has(p));
        row.setAttribute('aria-pressed', picked.has(p) ? 'true' : 'false');
        const n = picked.size;
        const room = MAX_ITEMS - draft.items.length;
        countEl.textContent = n ? 'Выбрано: ' + n + (n > room ? ' (поместится ' + room + ')' : '') : 'Ничего не выбрано';
        addBtn.disabled = n === 0 || room <= 0;
      }
    });
    searchEl.addEventListener('input', draw);
    addBtn.addEventListener('click', async function () {
      const room = MAX_ITEMS - draft.items.length;
      let added = 0;
      const lib = A.getLibrary().items;
      for (const it of lib) {
        if (added >= room) break;
        if (picked.has(it.path) && !inDraft(it.path)) { draft.items.push(it.path); added++; }
      }
      A.closeModal();
      if (!added) { A.toast('В плейлисте уже максимум элементов', 'warn'); return; }
      dirty = true;
      await saveDraft(false, true);
      A.toast('В плейлист добавлено: ' + added);
    });
    draw();
    setTimeout(function () { searchEl.focus(); }, 30);
  }

  // ───────────── привязка и внешние вызовы ─────────────
  function init(api) {
    A = api;
    $('#pl-new').addEventListener('click', newPlaylist);
    $('#pl-list').addEventListener('click', function (ev) {
      const b = ev.target.closest('.pl-item');
      if (b) selectPlaylist(b.dataset.id);
    });
    const ed = $('#pl-editor');
    ed.addEventListener('input', function (ev) {
      if (ev.target.id === 'pl-name') {
        if (!draft) return;
        draft.name = ev.target.value;
        queueSave(850);
      }
    });
    ed.addEventListener('dd-change', function (ev) {
      if (ev.target.id === 'pl-interval' && draft) {
        draft.seconds = parseInt(ev.detail.value, 10) || 0;
        saveDraft(false, true);
      }
    });
    ed.addEventListener('click', function (ev) {
      if (!draft) {
        if (ev.target.closest('[data-pl="new"]')) newPlaylist();
        return;
      }
      const tg = ev.target.closest('[data-pl-toggle]');
      if (tg) {
        const key = tg.dataset.plToggle;
        draft[key] = !draft[key];
        dirty = true;
        saveDraft(false, true);
        return;
      }
      const rm = ev.target.closest('[data-pl-remove]');
      if (rm) {
        const i = parseInt(rm.dataset.plRemove, 10);
        if (i >= 0 && i < draft.items.length) {
          draft.items.splice(i, 1);
          dirty = true;
          saveDraft(false, true);
        }
        return;
      }
      const btn = ev.target.closest('[data-pl]');
      if (!btn) return;
      const a = btn.dataset.pl;
      if (a === 'play') playDraft();
      else if (a === 'save') saveDraft(true, false);
      else if (a === 'delete') deleteDraft();
      else if (a === 'add') openPicker();
      else if (a === 'clear') {
        if (!draft.items.length) return;
        A.confirmModal({ title: 'Очистить плейлист?', text: 'Все обои будут убраны из «' + (draft.name || 'Плейлист') + '». Файлы в библиотеке останутся.', confirmLabel: 'Очистить', danger: true }).then(function (ok) {
          if (!ok || !draft) return;
          draft.items = [];
          dirty = true;
          saveDraft(false, true).then(function () { A.toast('Плейлист очищен'); });
        });
      }
    });
  }

  function onSnap(snap) {
    if (!A || !snap) return;
    lastSnap = snap;
    renderSide(false);
    const chip = $('#pl-playing-chip');
    if (chip && draft) chip.hidden = snap.config.active_playlist !== draft.id;
  }

  function onLibrary() {
    if (!A || !draft) return;
    const k = A.getLibrary().items.map(function (i) { return i.path + ':' + i.bytes; }).join('|');
    if (k === libKey) return;
    libKey = k;
    const ae = document.activeElement;
    if (ae && ae.id === 'pl-name') return;
    renderEditor(true);
  }

  function onPageEnter() {
    refresh(false);
  }

  window.WPlaylist = { init: init, refresh: refresh, onSnap: onSnap, onLibrary: onLibrary, onPageEnter: onPageEnter };
})();
