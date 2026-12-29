/* WBS Live Wallpaper — страница «Настройки» (Kit .set-group/.set-row/.pal-grid/.wbsg-panel). */
(function () {
  const { icon, $, $$ } = window.WI;
  let last = null;
  let setCfg = null;
  let doAct = null;
  const timers = {};

  const FX = [
    ['brightness', 'Яркость', -100, 100, '%'],
    ['contrast', 'Контраст', -100, 100, '%'],
    ['saturation', 'Насыщенность', -100, 100, '%'],
    ['hue', 'Оттенок', -180, 180, '°'],
    ['sharpness', 'Резкость', 0, 100, '%'],
  ];
  const WBSG_ROWS = [
    ['tint', 'Тинт палитры', 'Сколько цвета акцента в стекле'],
    ['refract', 'Преломление на краях', 'Толщина яркой кромки-линзы у панелей'],
    ['surface', 'Плотность поверхности', 'Непрозрачность подложки под текстом'],
  ];

  function group(id, ico, color, title, sub, body) {
    return (
      '<section class="glass set-group open wide" data-group="' + id + '">' +
        '<div class="set-group-head">' +
          '<span class="set-group-ico" style="color:' + color + '">' + icon(ico, 16) + '</span>' +
          '<span class="set-group-txt"><b>' + title + '</b><small>' + sub + '</small></span>' +
        '</div>' +
        '<div class="set-group-body">' + body + '</div>' +
      '</section>'
    );
  }

  function toggleRow(key, title, hint) {
    return (
      '<div class="set-row"><div class="txt"><b>' + title + '</b><small>' + hint + '</small></div>' +
      '<button type="button" class="toggle" role="switch" aria-label="' + title + '" data-toggle="' + key + '"></button></div>'
    );
  }

  function build(snap) {
    const root = $('#settings-root');
    if (!root.attrsBuilt) {
      const accents = snap.accents || [];
      const pal = accents.map(function (a) {
        return '<button type="button" class="pal-card" data-accent="' + a.id + '">' +
          '<span class="pal-sw" style="background:linear-gradient(135deg,' + a.colors[0] + ' 0%,' + a.colors[1] + ' 48%,' + a.colors[2] + ' 100%)"></span>' +
          '<span class="pal-name">' + a.label + '</span>' +
          '<span class="pal-check">' + icon('check', 10, 3) + '</span></button>';
      }).join('');
      const cfg0 = snap.config || {};
      const fitOpts = (snap.fit_options || []).map(function (f) { return [f.id, f.label]; });
      const fpsOpts = [[0, 'Как в ролике'], [24, '24 к/с'], [30, '30 к/с'], [60, '60 к/с'], [120, '120 к/с']];
      const speeds = (snap.speed_steps || [0.5, 0.75, 1, 1.25, 1.5]).map(function (v) {
        return '<button type="button" data-val="' + v + '">' + String(v).replace('.', ',') + '×</button>';
      }).join('');
      const fxRows = FX.map(function (f) {
        return '<div class="fx-row"><span class="fx-name">' + f[1] + '</span>' +
          '<input type="range" class="range" data-fx="' + f[0] + '" min="' + f[2] + '" max="' + f[3] + '" step="1" aria-label="' + f[1] + '">' +
          '<span class="fx-val" data-fx-val="' + f[0] + '">0' + f[4] + '</span></div>';
      }).join('');
      const wbsgRows = WBSG_ROWS.map(function (r) {
        return '<div class="wbsg-row"><div class="wbsg-row__txt"><b>' + r[1] + '</b><small>' + r[2] + '</small></div>' +
          '<div class="wbsg-ctl"><input type="range" class="wbsg-range" data-wbsg="' + r[0] + '" min="0" max="100" step="1" aria-label="' + r[1] + '">' +
          '<span class="wbsg-val" data-wbsg-val="' + r[0] + '">50</span></div></div>';
      }).join('');

      const appearance =
        '<div class="set-col"><span class="label">Тема оформления</span>' +
          '<div class="seg" data-seg="theme" role="group" aria-label="Тема оформления">' +
            '<button type="button" data-val="dark">' + icon('moon', 14) + 'Тёмная</button>' +
            '<button type="button" data-val="light">' + icon('sun', 14) + 'Светлая</button>' +
            '<button type="button" data-val="auto">' + icon('monitor', 14) + 'Авто</button>' +
          '</div><div class="hint">«Авто» следует светлой или тёмной схеме Windows.</div></div>' +
        '<div class="set-col"><span class="label">Акцентная палитра</span>' +
          '<div class="pal-grid" id="pal-grid">' + pal + '</div></div>' +
        '<div class="wbsg-panel" id="wbsg-panel">' +
          '<div class="wbsg-head"><div class="wbsg-head__txt"><b>' + icon('sparkles', 15) + 'Стекло WBSGlass</b>' +
            '<small>Прозрачное окно: сквозь него виден рабочий стол, панели собирают блики и цвет палитры</small></div>' +
            '<div class="wbsg-head__ctl"><button type="button" class="btn sm wbsg-reset" data-act="wbsg-reset">Сбросить</button>' +
            '<button type="button" class="toggle wbsg-toggle" role="switch" aria-label="WBSGlass" data-wbsg-on></button></div></div>' +
          '<div class="wbsg-body">' + wbsgRows +
            '<div class="hint wbsg-hint">WBSGlass работает поверх Liquid Glass: выключите — и окно станет плотным, как обычное окно WBS Kit.</div>' +
          '</div></div>';

      const playback =
        '<div class="set-col"><span class="label">Раскладка на экране</span>' +
          window.WUI.ddHTML('set-fit', cfg0.fit, fitOpts, 'Раскладка на экране', ' data-select="fit"') +
          '<div class="hint">«Заполнить» обрезает края, «Вписать» добавляет поля.</div></div>' +
        '<div class="set-col"><span class="label">Предел частоты кадров</span>' +
          window.WUI.ddHTML('set-fps', cfg0.fps_limit == null ? 0 : cfg0.fps_limit, fpsOpts, 'Предел частоты кадров', ' data-select="fps_limit"') +
          '<div class="hint">«Как в ролике» — без ограничения; меньше — тише вентиляторы и меньше расход батареи.</div></div>' +
        '<div class="set-col"><span class="label">Скорость воспроизведения</span>' +
          '<div class="seg" data-seg="speed" role="group" aria-label="Скорость">' + speeds + '</div></div>' +
        '<div class="set-col"><span class="label">Принудительное применение</span>' +
          '<div class="set-inline"><button type="button" class="btn sm" data-act="force">' + icon('shield', 15) + 'Применить сейчас</button></div>' +
          '<div class="hint">Перепривязать обои к рабочему столу, если их закрыли окна или Проводник.</div></div>' +
        '<div class="set-col span2 fx-box"><div class="fx-head"><div><b>Эффекты кадра</b>' +
          '<small>Яркость, контраст, насыщенность, оттенок и резкость — применяются на лету</small></div>' +
          '<button type="button" class="btn sm ghost" data-act="fx-reset">' + icon('refresh', 14) + 'Сбросить</button></div>' +
          fxRows + '</div>';

      const autopause =
        toggleRow('pause_on_fullscreen', 'Пауза на полном экране', 'Не тратить ресурсы, когда поверх идут игры, видео или презентация') +
        toggleRow('pause_on_battery', 'Пауза от батареи', 'Останавливать обои, когда ноутбук работает без зарядного устройства') +
        toggleRow('pause_on_lock', 'Пауза при блокировке', 'Останавливать рендер, пока сеанс Windows заблокирован') +
        toggleRow('pause_on_remote', 'Пауза в удалённом сеансе', 'Не рисовать обои в подключении RDP');

      const launch =
        toggleRow('autostart', 'Автозапуск при входе в Windows', 'Запись в HKCU\\Run — запуск свёрнутым в трей, без прав администратора') +
        toggleRow('start_minimized', 'Запускать свёрнутым в трей', 'Окно не появится при старте — программа сразу начнёт показывать обои') +
        toggleRow('hotkeys', 'Глобальные горячие клавиши', 'Ctrl+Alt+P — пауза, Ctrl+Alt+N — следующие обои, Ctrl+Alt+B — предыдущие') +
        toggleRow('check_updates', 'Проверять обновления при запуске', 'Один запрос манифеста в фоне; скачивание и установка — только по кнопке');

      const data =
        '<div class="set-row"><div class="txt"><b>Резервная копия настроек</b>' +
          '<small>Экспорт и импорт config.json, плейлистов и избранного одним JSON-файлом</small></div>' +
          '<div class="set-inline"><button type="button" class="btn sm" data-act="export">' + icon('download', 14) + 'Экспорт</button>' +
          '<button type="button" class="btn sm" data-act="import">' + icon('upload', 14) + 'Импорт</button></div></div>' +
        '<div class="set-row"><div class="txt"><b>Папки приложения</b>' +
          '<small>Настройки и плейлисты — в %APPDATA%, логи и библиотека — в %LOCALAPPDATA%</small></div>' +
          '<div class="set-inline"><button type="button" class="btn sm" data-act="open-config">' + icon('folder', 14) + 'Настройки</button>' +
          '<button type="button" class="btn sm" data-act="open-logs">' + icon('folder', 14) + 'Логи</button></div></div>' +
        '<div class="set-row"><div class="txt"><b>Завершение работы</b>' +
          '<small>Закрытие окна скрывает программу в трей и не останавливает обои</small></div>' +
          '<div class="set-inline"><button type="button" class="btn sm danger" data-act="exit">' + icon('power', 14) + 'Выйти из программы</button></div></div>';

      root.innerHTML =
        group('appearance', 'palette', '#c4b5fd', 'Внешний вид', 'Тема, акцентная палитра и стекло WBSGlass', appearance) +
        group('playback', 'monitor', '#67e8f9', 'Обои и воспроизведение', 'Раскладка, скорость, частота кадров и эффекты', playback) +
        group('autopause', 'pause', '#fcd34d', 'Автопаузы', 'Когда автоматически останавливать воспроизведение', autopause) +
        group('launch', 'rocket', '#6ee7b7', 'Запуск и система', 'Автозапуск, трей, горячие клавиши и обновления', launch) +
        group('data', 'folderOpen', '#f9a8d4', 'Данные и обслуживание', 'Резервные копии, папки и выход из программы', data);
      root.attrsBuilt = true;
      bind(root);
    }
  }

  function fmtFx(key, v) {
    const f = FX.find(function (x) { return x[0] === key; });
    const unit = f ? f[4] : '';
    return (v > 0 && key !== 'sharpness' && key !== 'hue' ? '+' : '') + v + unit;
  }

  function setRangeFill(el) {
    const v = (Number(el.value) - Number(el.min)) / (Number(el.max) - Number(el.min)) * 100;
    el.style.setProperty('--v', String(isFinite(v) ? v : 0));
    el.style.setProperty('--fill', 'calc(11px + (100% - 22px) * ' + (isFinite(v) ? v : 0) + ' / 100)');
  }

  function bind(root) {
    root.addEventListener('click', function (ev) {
      const segBtn = ev.target.closest('.seg button');
      if (segBtn) {
        const seg = segBtn.closest('.seg');
        const key = seg.dataset.seg;
        let val = segBtn.dataset.val;
        if (key === 'speed') val = parseFloat(val);
        seg.querySelectorAll('button').forEach(function (b) { b.classList.toggle('active', b === segBtn); });
        setCfg(key, val);
        return;
      }
      const palBtn = ev.target.closest('.pal-card');
      if (palBtn) {
        setCfg('accent', palBtn.dataset.accent);
        return;
      }
      const tg = ev.target.closest('.toggle[data-toggle]');
      if (tg) {
        const key = tg.dataset.toggle;
        const cur = last && last.config ? !!last.config[key] : tg.classList.contains('on');
        tg.classList.toggle('on', !cur);
        setCfg(key, !cur);
        return;
      }
      if (ev.target.closest('[data-wbsg-on]')) {
        const cur = last && last.config ? !!last.config.wbsglass.on : false;
        const next = !cur;
        const panel = $('#wbsg-panel');
        const btn = $('[data-wbsg-on]');
        if (panel) panel.classList.toggle('is-on', next);
        if (btn) btn.classList.toggle('on', next);
        setCfg('wbsglass', Object.assign({}, last.config.wbsglass, { on: next }));
        return;
      }
      const actBtn = ev.target.closest('[data-act]');
      if (actBtn) doAct(actBtn.dataset.act);
    });

    root.addEventListener('dd-change', function (ev) {
      const dd = ev.target.closest('.dd[data-select]');
      if (dd) {
        const key = dd.dataset.select;
        setCfg(key, key === 'fps_limit' ? parseInt(ev.detail.value, 10) : ev.detail.value);
      }
    });

    root.addEventListener('input', function (ev) {
      const t = ev.target;
      if (t.matches('input[data-wbsg]')) {
        const param = t.dataset.wbsg;
        const val = parseInt(t.value, 10);
        const valEl = root.querySelector('[data-wbsg-val="' + param + '"]');
        if (valEl) valEl.textContent = String(val);
        t.style.setProperty('--v', String(val));
        document.body.style.setProperty('--wbsg-' + param, String(val));
        if (last && last.config) last.config.wbsglass[param] = val;
        clearTimeout(timers['wbsg-' + param]);
        timers['wbsg-' + param] = setTimeout(function () {
          if (last && last.config) setCfg('wbsglass', Object.assign({}, last.config.wbsglass));
        }, 140);
        return;
      }
      if (t.matches('input[data-fx]')) {
        const key = t.dataset.fx;
        const val = parseInt(t.value, 10);
        setRangeFill(t);
        const valEl = root.querySelector('[data-fx-val="' + key + '"]');
        if (valEl) valEl.textContent = fmtFx(key, val);
        if (last && last.config) last.config.effects[key] = val;
        clearTimeout(timers['fx-' + key]);
        timers['fx-' + key] = setTimeout(function () {
          if (last && last.config) setCfg('effects', Object.assign({}, last.config.effects));
        }, 160);
      }
    });
  }

  function sync(snap, force) {
    if (!snap) return;
    const cfg = snap.config;
    const root = $('#settings-root');
    if (!root || !root.attrsBuilt) return;
    // Не перебиваем значения, пока пользователь тянет ползунок.
    const active = document.activeElement;
    const dragging = active && active.matches && active.matches('input[type=range]');
    last = snap;

    $$('.seg[data-seg]', root).forEach(function (seg) {
      const key = seg.dataset.seg;
      let cur = key === 'speed' ? Number(cfg.speed) : cfg[key];
      let best = null;
      seg.querySelectorAll('button').forEach(function (b) {
        const v = key === 'speed' ? parseFloat(b.dataset.val) : b.dataset.val;
        if (key === 'speed') {
          if (best === null || Math.abs(v - cur) < Math.abs(best - cur)) best = v;
        }
        b.classList.toggle('active', key === 'speed' ? Math.abs(v - cur) < 0.001 : v === cur);
      });
      if (key === 'speed' && best !== null) {
        seg.querySelectorAll('button').forEach(function (b) {
          b.classList.toggle('active', Math.abs(parseFloat(b.dataset.val) - best) < 0.001);
        });
      }
    });
    $$('.dd[data-select]', root).forEach(function (dd) {
      window.WUI.ddSetValue(dd, String(cfg[dd.dataset.select]));
    });
    $$('.toggle[data-toggle]', root).forEach(function (tg) {
      tg.classList.toggle('on', !!cfg[tg.dataset.toggle]);
      tg.setAttribute('aria-checked', cfg[tg.dataset.toggle] ? 'true' : 'false');
    });
    $$('.pal-card', root).forEach(function (c) {
      c.classList.toggle('active', c.dataset.accent === cfg.accent);
    });
    const g = cfg.wbsglass;
    const panel = $('#wbsg-panel', root);
    if (panel) panel.classList.toggle('is-on', !!g.on);
    const wgBtn = $('[data-wbsg-on]', root);
    if (wgBtn) {
      wgBtn.classList.toggle('on', !!g.on);
      wgBtn.setAttribute('aria-checked', g.on ? 'true' : 'false');
    }
    WBSG_ROWS.forEach(function (r) {
      const key = r[0];
      const el = $('input[data-wbsg="' + key + '"]', root);
      const valEl = $('[data-wbsg-val="' + key + '"]', root);
      if (valEl) valEl.textContent = String(g[key]);
      if (el && (!dragging || active !== el)) {
        el.value = String(g[key]);
        el.style.setProperty('--v', String(g[key]));
      }
    });
    const wgReset = $('[data-act="wbsg-reset"]', root);
    if (wgReset) wgReset.disabled = (g.tint === 50 && g.refract === 67 && g.surface === 62);
    const fx = cfg.effects;
    let fxDefault = true;
    FX.forEach(function (f) {
      const key = f[0];
      const v = fx[key] || 0;
      if (v !== 0) fxDefault = false;
      const el = $('input[data-fx="' + key + '"]', root);
      const valEl = $('[data-fx-val="' + key + '"]', root);
      if (valEl) valEl.textContent = fmtFx(key, v);
      if (el && (!dragging || active !== el)) {
        el.value = String(v);
        setRangeFill(el);
      }
    });
    const fxReset = $('[data-act="fx-reset"]', root);
    if (fxReset) fxReset.disabled = fxDefault;
  }

  function bindHandlers(handlers) {
    setCfg = handlers.set;
    doAct = handlers.act;
  }

  window.WSettings = { build: build, sync: sync, bindHandlers: bindHandlers };
})();
