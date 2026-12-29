/* WBS Live Wallpaper — страница «О программе» (Kit .about-hero/.about-grid/.kv). */
(function () {
  const { icon, logoSVG, $ } = window.WI;
  let built = false;
  let act = null;
  let openUrl = null;
  let updKey = '';

  function kv(rows) {
    return rows.map(function (r) {
      return '<div class="kv"><span>' + r[0] + '</span><b>' + r[1] + '</b></div>';
    }).join('');
  }

  function build(snap) {
    const root = $('#about-root');
    if (built) return;
    const v = snap.version || '2.0.0';
    const hero =
      '<section class="glass sheen about-hero">' +
        '<div class="sheen-line"></div>' +
        '<div class="about-logo">' + logoSVG(64) + '</div>' +
        '<div class="about-info">' +
          '<div class="about-name">WBS Live Wallpaper</div>' +
          '<div class="about-chips">' +
            '<span class="chip">v' + v + '</span>' +
            '<span class="chip cyan">WopBlockStudio (WBS)</span>' +
            '<span class="chip green" id="about-upd-chip">Обновления</span>' +
          '</div>' +
          '<p>Живые видео и фото обои за иконками рабочего стола Windows. Рендер на D3D11 и Media Foundation, слой обоев под иконками в классическом Windows и в оболочке RustyFiles, библиотека, плейлисты с автосменой, автопаузы и дельта-обновления.</p>' +
          '<div class="about-actions">' +
            '<button type="button" class="btn primary" id="btn-check-update">' + icon('refresh', 16) + '<span>Проверить обновления</span></button>' +
            '<button type="button" class="btn" data-url="https://github.com/woparh/wbs-live-wallpaper">' + icon('external', 15) + 'GitHub</button>' +
            '<button type="button" class="btn ghost" data-url="https://wopblockstudio.ru">' + icon('globe', 15) + 'wopblockstudio.ru</button>' +
          '</div>' +
        '</div>' +
      '</section>' +
      '<section class="glass upd-panel" id="upd-panel" hidden></section>' +
      '<div class="about-grid">' +
        '<section class="glass about-card"><div class="card-head"><div class="card-title">' +
          '<span class="ico tint-violet">' + icon('sliders', 17) + '</span><div><h3>Сборка</h3><small>Версия и движок</small></div></div></div>' +
          '<div class="kv-list" id="about-build"></div></section>' +
        '<section class="glass about-card"><div class="card-head"><div class="card-title">' +
          '<span class="ico tint-cyan">' + icon('monitor', 17) + '</span><div><h3>Система</h3><small>Автозапуск, обои и папки</small></div></div></div>' +
          '<div class="kv-list" id="about-system"></div></section>' +
      '</div>' +
      '<div class="about-foot hint">© 2026 WopBlockStudio (WBS). Условия лицензии — в файле LICENSE.txt рядом с программой. Сторонние компоненты: Rust, Tauri, WebView2, Windows API.</div>';
    root.innerHTML = hero;

    root.addEventListener('click', function (ev) {
      const urlBtn = ev.target.closest('[data-url]');
      if (urlBtn) { openUrl(urlBtn.dataset.url); return; }
      if (ev.target.closest('#btn-check-update')) { act('check-update'); return; }
      const u = ev.target.closest('[data-upd-act]');
      if (u) act(u.dataset.updAct);
    });
    built = true;
  }

  function updateChip(state, text, cls) {
    const el = $('#about-upd-chip');
    if (!el) return;
    el.textContent = text;
    el.className = 'chip ' + cls;
  }

  function panel(html, tone) {
    const p = $('#upd-panel');
    if (!p) return;
    p.className = 'glass upd-panel' + (tone ? ' ' + tone : '');
    p.innerHTML = html;
  }

  function renderUpdate(u) {
    const key = JSON.stringify(u);
    if (key === updKey) return;
    updKey = key;
    const spin = '<span class="ic-slot-spin">' + icon('refresh', 16) + '</span>';
    if (u.phase === 'checking') {
      updateChip('u', 'Проверяем…', 'cyan');
      panel('<div class="upd-row"><span class="upd-ico spin-wrap">' + icon('refresh', 18) + '</span><div class="upd-txt"><b>Проверяем обновления…</b><small>Запрос манифеста в фоне</small></div></div>', '');
    } else if (u.phase === 'uptodate') {
      updateChip('u', 'Актуальная версия', 'green');
      panel('<div class="upd-row"><span class="upd-ico ok">' + icon('check', 18) + '</span><div class="upd-txt"><b>Установлена последняя версия</b><small>WBS Live Wallpaper ' + u.current_version + ' — обновлений нет</small></div></div>', '');
    } else if (u.phase === 'available') {
      updateChip('u', 'Доступно обновление', 'amber');
      const kind = u.kind === 'patch' ? 'дельта-патч' : (u.kind === 'setup' ? 'установщик' : 'нет подходящего файла');
      const btn = u.kind === 'none' ? '' : '<button type="button" class="btn primary sm" data-upd-act="fetch">' + icon('download', 15) + (u.kind === 'patch' ? 'Скачать патч' : 'Скачать установщик') + '</button>';
      panel(
        '<div class="upd-row"><span class="upd-ico accent">' + icon('sparkles', 18) + '</span><div class="upd-txt">' +
          '<b>Доступна версия ' + (u.latest_version || '') + '</b>' +
          '<small>' + (u.kind === 'patch' ? 'Обновление придёт дельта-патчем — скачается только изменённая часть.' : u.kind === 'setup' ? 'Для вашей версии доступен полный установщик.' : 'В манифесте нет файла для этой версии.') + '</small>' +
          (u.notes ? '<p class="upd-notes">' + escapeHtml(u.notes) + '</p>' : '') +
        '</div><div class="upd-actions">' + btn + '</div></div>', 'accent'
      );
    } else if (u.phase === 'downloading') {
      updateChip('u', 'Загрузка…', 'cyan');
      const pct = u.total > 0 ? Math.min(100, Math.round(u.done / u.total * 100)) : 0;
      panel(
        '<div class="upd-row"><span class="upd-ico spin-wrap">' + icon('download', 18) + '</span><div class="upd-txt">' +
          '<b>Скачиваем обновление ' + (u.latest_version || '') + ' — ' + pct + '%</b>' +
          '<div class="upd-bar"><i style="width:' + pct + '%"></i></div>' +
          '<small>' + fmtSize(u.done) + ' из ' + fmtSize(u.total) + '</small>' +
        '</div></div>', ''
      );
    } else if (u.phase === 'ready') {
      updateChip('u', 'Готово к установке', 'amber');
      panel(
        '<div class="upd-row"><span class="upd-ico ok">' + icon('check', 18) + '</span><div class="upd-txt">' +
          '<b>Обновление ' + (u.latest_version || '') + ' готово</b>' +
          '<small>Патч проверен по SHA-256 и применён. Программа перезапустится и установит новую версию.</small>' +
        '</div><div class="upd-actions"><button type="button" class="btn primary sm" data-upd-act="install">' + icon('rocket', 15) + 'Установить и перезапустить</button></div></div>', 'accent'
      );
    } else if (u.phase === 'installing') {
      updateChip('u', 'Установка…', 'cyan');
      panel('<div class="upd-row"><span class="upd-ico spin-wrap">' + icon('refresh', 18) + '</span><div class="upd-txt"><b>Устанавливаем обновление…</b><small>Программа перезапустится автоматически</small></div></div>', '');
    } else if (u.phase === 'error') {
      updateChip('u', 'Ошибка проверки', 'amber');
      panel('<div class="upd-row"><span class="upd-ico warn">' + icon('info', 18) + '</span><div class="upd-txt"><b>Не удалось проверить обновления</b><small>' + escapeHtml(u.error || 'Неизвестная ошибка') + '</small></div>' +
        '<div class="upd-actions"><button type="button" class="btn sm" data-upd-act="check">' + icon('refresh', 14) + 'Повторить</button></div></div>', 'warn');
    } else {
      updateChip('u', 'Обновления', '');
      const p = $('#upd-panel');
      if (p) { p.hidden = true; p.innerHTML = ''; }
    }
    const btn = $('#btn-check-update');
    if (btn) btn.disabled = (u.phase === 'checking' || u.phase === 'downloading' || u.phase === 'installing');
    const p = $('#upd-panel');
    if (p && u.phase !== 'idle') p.hidden = false;
  }

  function escapeHtml(s) {
    return String(s).replace(/[&<>"']/g, function (c) {
      return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c];
    });
  }

  function fmtSize(n) {
    n = Number(n) || 0;
    if (n >= 1048576) return (n / 1048576).toFixed(1).replace('.', ',') + ' МБ';
    if (n >= 1024) return Math.round(n / 1024) + ' КБ';
    return n + ' Б';
  }

  function sync(snap) {
    if (!snap) return;
    const build = $('#about-build');
    if (build) {
      build.innerHTML = kv([
        ['Версия', 'v' + snap.version],
        ['Канал', 'Стабильная'],
        ['Движок', 'D3D11 + Media Foundation'],
        ['Рабочий стол', 'классический Windows и RustyFiles'],
        ['Интерфейс', 'Tauri 2 · WebView2'],
        ['Обновления', 'дельта-патчи qbsdiff'],
        ['Лицензия', 'WopBlockStudio (WBS)'],
      ]);
    }
    const sys = $('#about-system');
    if (sys) {
      sys.innerHTML = kv([
        ['Автозапуск', snap.config.autostart ? 'включён' : 'выключен'],
        ['Текущие обои', escapeHtml(snap.current_name || 'не выбраны')],
        ['Плейлист', snap.config.active_playlist ? escapeHtml(snap.active_playlist_name || snap.config.active_playlist) : 'одиночный файл'],
        ['Настройки', '%APPDATA%\\WBS Live Wallpaper'],
        ['Логи и библиотека', '%LOCALAPPDATA%\\WBS Live Wallpaper'],
      ]);
    }
    renderUpdate(snap.update || { phase: 'idle' });
  }

  function bindHandlers(handlers) {
    act = handlers.act;
    openUrl = handlers.openUrl;
  }

  window.WAbout = { build: build, sync: sync, bindHandlers: bindHandlers };
})();
