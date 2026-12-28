//! Виджеты и векторные иконки WBS Live Wallpaper (egui 0.38).

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use egui::epaint::{CornerRadius, RectShape};
use egui::{
    pos2, vec2, Align2, Color32, CursorIcon, FontFamily, FontId, Frame, Margin, Painter, Pos2,
    Rect, Response, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui,
};

use super::theme::{alpha, mix, on_primary, Palette};
use crate::config::Accent;

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Текст без выбора/переноса — для measurements и заголовков.
pub fn text(ui: &mut Ui, s: impl Into<String>, size: f32, color: Color32) -> Response {
    ui.add(
        egui::Label::new(egui::RichText::new(s.into()).font(font(size)).color(color))
            .selectable(false),
    )
}

/// «Жирный» заголовок: у ANS-Regular нет отдельного Bold-начертания, поэтому
/// утолщаем синтетически несколькими проходами со смещением (faux-bold, как в
/// браузере WBS Kit).
pub fn text_bold(ui: &mut Ui, s: impl Into<String>, size: f32, color: Color32) -> Response {
    let galley = ui.painter().layout_no_wrap(s.into(), font(size), color);
    let bold = (size / 34.0).clamp(0.35, 0.95);
    let passes: &[(f32, f32)] = if size >= 20.0 {
        &[
            (0.0, 0.0),
            (bold, 0.0),
            (0.0, bold * 0.8),
            (bold, bold * 0.8),
            (bold * 0.5, bold * 0.4),
        ]
    } else {
        &[(0.0, 0.0), (bold, 0.0), (0.0, bold * 0.8)]
    };
    let (rect, resp) = ui.allocate_exact_size(
        vec2(galley.size().x + bold, galley.size().y + bold),
        Sense::hover(),
    );
    for (dx, dy) in passes {
        ui.painter().galley_with_override_text_color(
            rect.left_top() + vec2(*dx, *dy),
            galley.clone(),
            color,
        );
    }
    resp
}

/// Нарисовать готовый текст толще (faux-bold) — для кнопок и заголовков.
pub fn galley_bold(
    painter: &Painter,
    pos: Pos2,
    galley: std::sync::Arc<egui::Galley>,
    color: Color32,
    bold: f32,
) {
    painter.galley_with_override_text_color(pos, galley.clone(), color);
    if bold > 0.0 {
        painter.galley_with_override_text_color(pos + vec2(bold, 0.0), galley.clone(), color);
        painter.galley_with_override_text_color(pos + vec2(0.0, bold * 0.7), galley, color);
    }
}

/// Стеклянная панель WBSGlass (рецепт `.glass` из `wbsglass.css` WBS Kit):
/// глубокая тень, тёмная полупрозрачная подложка, радиальный тинт акцента,
/// внутреннее свечение, преломляющая кромка и верхний блик.
///
/// Фон рисуется через `Shape::Noop`-слот до содержимого, поэтому тинт и кромка
/// лежат под текстом (как `::before`/`::after` в CSS).
pub fn glass_panel<R>(
    ui: &mut Ui,
    pal: &Palette,
    radius: u8,
    margin: i8,
    add: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let idx = ui.painter().add(Shape::Noop);
    let frame = Frame::new()
        .corner_radius(radius)
        .inner_margin(Margin::same(margin));
    let resp = frame.show(ui, add);
    let rect = resp.response.rect;
    let shapes = glass_shapes(rect, radius, pal);
    ui.painter().set(idx, Shape::Vec(shapes));
    resp
}

/// Вертикальный градиент внутри скруглённого прямоугольника: середина — mesh,
/// верхняя и нижняя полосы высотой с радиус — скруглённые заливки.
fn vgrad_rounded(rect: Rect, radius: u8, top: Color32, bottom: Color32) -> Vec<Shape> {
    let cap = (radius as f32).min(rect.height() * 0.5);
    let h = rect.height().max(1.0);
    let at = |y: f32| mix(top, bottom, ((y - rect.top()) / h).clamp(0.0, 1.0));
    let mut out = Vec::new();
    let top_rect = Rect::from_min_max(rect.left_top(), pos2(rect.right(), rect.top() + cap));
    out.push(Shape::Rect(RectShape::filled(
        top_rect,
        CornerRadius {
            nw: radius,
            sw: 0,
            ne: radius,
            se: 0,
        },
        at(rect.top() + cap * 0.5),
    )));
    let bot_rect = Rect::from_min_max(pos2(rect.left(), rect.bottom() - cap), rect.right_bottom());
    out.push(Shape::Rect(RectShape::filled(
        bot_rect,
        CornerRadius {
            nw: 0,
            sw: radius,
            ne: 0,
            se: radius,
        },
        at(rect.bottom() - cap * 0.5),
    )));
    let inner = Rect::from_min_max(
        pos2(rect.left(), rect.top() + cap),
        pos2(rect.right(), rect.bottom() - cap),
    );
    if inner.height() > 0.0 {
        let mut mesh = egui::Mesh::default();
        let (ct, cb) = (at(inner.top()), at(inner.bottom()));
        mesh.colored_vertex(pos2(inner.left(), inner.top()), ct);
        mesh.colored_vertex(pos2(inner.right(), inner.top()), ct);
        mesh.colored_vertex(pos2(inner.left(), inner.bottom()), cb);
        mesh.colored_vertex(pos2(inner.right(), inner.bottom()), cb);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(1, 3, 2);
        out.push(Shape::mesh(mesh));
    }
    out
}

/// Все слои стеклянной панели (без содержимого) — для тестов и переиспользования.
pub fn glass_shapes(rect: Rect, radius: u8, pal: &Palette) -> Vec<Shape> {
    let mut out: Vec<Shape> = Vec::new();
    // Тень: 0 26px 60px -18px rgba(0,0,0,.72) + 0 6px 18px rgba(0,0,0,.28).
    out.push(Shape::Rect(
        RectShape::filled(
            rect.translate(vec2(0.0, 18.0)).shrink2(vec2(8.0, 2.0)),
            radius,
            pal.shadow,
        )
        .with_blur_width(40.0),
    ));
    out.push(Shape::Rect(
        RectShape::filled(
            rect.translate(vec2(0.0, 4.0)),
            radius,
            alpha(Color32::BLACK, 70),
        )
        .with_blur_width(14.0),
    ));
    // Подложка: rgba(26,27,32, surface).
    out.push(Shape::Rect(RectShape::filled(rect, radius, pal.glass)));
    // Тёмный вертикальный градиент (linear 180deg: rgba(0,0,0,.07) → rgba(0,0,0,.045)).
    if pal.tint_dark_top > 0.0005 || pal.tint_dark_bottom > 0.0005 {
        out.extend(vgrad_rounded(
            rect,
            radius,
            alpha(Color32::BLACK, (pal.tint_dark_top * 255.0) as u8),
            alpha(Color32::BLACK, (pal.tint_dark_bottom * 255.0) as u8),
        ));
    }
    // Радиальный тинт акцента (130% 100% at 8% 0%).
    if pal.tint_radial > 0.001 {
        let c = alpha(pal.accent_b, (pal.tint_radial * 255.0) as u8);
        out.push(radial_glow_shape(
            pos2(rect.left() + rect.width() * 0.08, rect.top()),
            rect.width().max(rect.height()) * 0.86,
            c,
        ));
    }
    if pal.glass_on {
        // Внутреннее свечение палитры: inset 0 0 24px rgb(accent / 0.07).
        out.push(Shape::Rect(RectShape::new(
            rect.shrink(1.0),
            radius.saturating_sub(1),
            Color32::TRANSPARENT,
            Stroke::new(18.0, alpha(pal.accent_b, if pal.dark { 16 } else { 12 })),
            StrokeKind::Inside,
        )));
        // Кромка-преломление (::after).
        out.push(rim_shape(rect, radius, pal));
        // Тонкая светлая грань по внешнему краю (inset 0 0 0 0.7px rgba(255,255,255,.30)).
        out.push(Shape::Rect(RectShape::new(
            rect.shrink(0.4),
            radius,
            Color32::TRANSPARENT,
            Stroke::new(0.8, alpha(Color32::WHITE, if pal.dark { 76 } else { 160 })),
            StrokeKind::Inside,
        )));
    } else {
        out.push(Shape::Rect(RectShape::new(
            rect.shrink(0.5),
            radius,
            Color32::TRANSPARENT,
            Stroke::new(1.0, pal.border_strong),
            StrokeKind::Inside,
        )));
    }
    // Верхний блик и нижняя тень (inset 0 1px 0 white .16 / inset 0 -1px 0 black .30).
    let rr = radius as f32;
    if rect.width() > 2.0 * rr + 4.0 {
        let yt = rect.top() + 1.0;
        out.push(Shape::line_segment(
            [pos2(rect.left() + rr, yt), pos2(rect.right() - rr, yt)],
            Stroke::new(1.0, pal.inset_hi),
        ));
        let yb = rect.bottom() - 1.0;
        out.push(Shape::line_segment(
            [pos2(rect.left() + rr, yb), pos2(rect.right() - rr, yb)],
            Stroke::new(1.0, pal.inset_lo),
        ));
    }
    out
}

/// Цвет кромки-преломления WBSGlass в точке `t` (0 — левый верх, 1 — правый низ, 140°).
fn rim_color(pal: &Palette, t: f32) -> Color32 {
    let w = Color32::WHITE;
    let a1 = pal.accent_b;
    let a2 = pal.accent_c;
    let stops: [(f32, Color32); 9] = [
        (0.00, alpha(w, 235)),
        (0.08, alpha(w, 128)),
        (0.22, alpha(w, 15)),
        (0.40, alpha(a2, 22)),
        (0.56, alpha(a2, 168)),
        (0.68, alpha(a1, 38)),
        (0.80, alpha(a1, 184)),
        (0.90, alpha(w, 28)),
        (1.00, alpha(w, 168)),
    ];
    let t = t.clamp(0.0, 1.0);
    for pair in stops.windows(2) {
        let (t0, c0) = pair[0];
        let (t1, c1) = pair[1];
        if t <= t1 {
            let k = if t1 > t0 { (t - t0) / (t1 - t0) } else { 1.0 };
            return mix(c0, c1, k.clamp(0.0, 1.0));
        }
    }
    stops[stops.len() - 1].1
}

/// Кромка-преломление: кольцо толщиной `ring_px` по контуру скруглённого прямоугольника
/// с диагональным градиентом 140° (белые блики на углах, accent2 и accent по середине).
pub fn rim_shape(rect: Rect, radius: u8, pal: &Palette) -> Shape {
    let r = (radius as f32)
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5)
        .max(1.0);
    let th = pal
        .ring_px
        .clamp(1.2, 8.0)
        .min(r * 0.85)
        .min(rect.width() * 0.2)
        .min(rect.height() * 0.2)
        .max(0.8);
    let mut pairs: Vec<(Pos2, Pos2)> = Vec::new();
    const ARC_STEPS: usize = 8;
    const EDGE_STEPS: usize = 4;
    let push_arc = |pairs: &mut Vec<(Pos2, Pos2)>, c: Pos2, a0: f32, a1: f32| {
        for i in 0..=ARC_STEPS {
            let a = a0 + (a1 - a0) * i as f32 / ARC_STEPS as f32;
            let d = vec2(a.cos(), a.sin());
            pairs.push((c + d * r, c + d * (r - th).max(0.1)));
        }
    };
    let (l, t_, ri, b) = (rect.left(), rect.top(), rect.right(), rect.bottom());
    use std::f32::consts::{FRAC_PI_2, PI};
    // По часовой стрелке, начиная с NE-дуги (верх → право).
    push_arc(&mut pairs, pos2(ri - r, t_ + r), -FRAC_PI_2, 0.0);
    for i in 1..EDGE_STEPS {
        let k = i as f32 / EDGE_STEPS as f32;
        let y = (t_ + r) + (b - r - (t_ + r)) * k;
        pairs.push((pos2(ri, y), pos2(ri - th, y)));
    }
    push_arc(&mut pairs, pos2(ri - r, b - r), 0.0, FRAC_PI_2);
    for i in 1..EDGE_STEPS {
        let k = i as f32 / EDGE_STEPS as f32;
        let x = (ri - r) + (l + r - (ri - r)) * k;
        pairs.push((pos2(x, b), pos2(x, b - th)));
    }
    push_arc(&mut pairs, pos2(l + r, b - r), FRAC_PI_2, PI);
    for i in 1..EDGE_STEPS {
        let k = i as f32 / EDGE_STEPS as f32;
        let y = (b - r) + (t_ + r - (b - r)) * k;
        pairs.push((pos2(l, y), pos2(l + th, y)));
    }
    push_arc(&mut pairs, pos2(l + r, t_ + r), PI, PI * 1.5);
    for i in 1..EDGE_STEPS {
        let k = i as f32 / EDGE_STEPS as f32;
        let x = (l + r) + (ri - r - (l + r)) * k;
        pairs.push((pos2(x, t_), pos2(x, t_ + th)));
    }
    // CSS 140deg: 0deg — вверх, по часовой → (sin140, -cos140) = (0.643, 0.766), вправо-вниз.
    let ang = 140f32.to_radians();
    let dir = vec2(ang.sin(), -ang.cos());
    let proj = |p: Pos2| p.x * dir.x + p.y * dir.y;
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.left_bottom(),
        rect.right_bottom(),
    ];
    let vmin = corners
        .iter()
        .map(|p| proj(*p))
        .fold(f32::INFINITY, f32::min);
    let vmax = corners
        .iter()
        .map(|p| proj(*p))
        .fold(f32::NEG_INFINITY, f32::max);
    let span = (vmax - vmin).max(1e-3);
    let col = |p: Pos2| {
        let c = rim_color(pal, (proj(p) - vmin) / span);
        alpha(c, (c.a() as f32 * 0.9) as u8)
    };
    let mut mesh = egui::Mesh::default();
    let n = pairs.len();
    for (outer, inner) in &pairs {
        mesh.colored_vertex(*outer, col(*outer));
        mesh.colored_vertex(*inner, col(*inner));
    }
    let n32 = n as u32;
    for i in 0..n32 {
        let j = if i + 1 == n32 { 0 } else { i + 1 };
        let (o_i, in_i, o_j, in_j) = (i * 2, i * 2 + 1, j * 2, j * 2 + 1);
        mesh.add_triangle(o_i, in_i, in_j);
        mesh.add_triangle(o_i, in_j, o_j);
    }
    Shape::mesh(mesh)
}

/// Лёгкая стеклянная плашка (радиус 12) — `.glass-soft` из WBS Kit.
pub fn card_soft(pal: &Palette, fill: Color32) -> Frame {
    Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, pal.border))
        .corner_radius(12)
        .inner_margin(Margin::same(10))
}

// ───────────────────────── Градиенты и свечение ─────────────────────────

/// Радиальное пятно как отдельная фигура: цвет в центре → прозрачность к краю.
pub fn radial_glow_shape(center: Pos2, radius: f32, color: Color32) -> Shape {
    if radius <= 0.0 || color.a() == 0 {
        return Shape::Noop;
    }
    let mut mesh = egui::Mesh::default();
    let n = 30usize;
    mesh.colored_vertex(center, color);
    let edge = alpha(color, 0);
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(center + vec2(a.cos(), a.sin()) * radius, edge);
    }
    for i in 0..n {
        let a = 1 + i as u32;
        let b = if i + 1 == n { 1 } else { 2 + i as u32 };
        mesh.add_triangle(0, a, b);
    }
    Shape::mesh(mesh)
}

/// Радиальное пятно: цвет в центре → прозрачность к краю.
pub fn radial_glow(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    let shape = radial_glow_shape(center, radius, color);
    if !matches!(shape, Shape::Noop) {
        painter.add(shape);
    }
}

/// Точка внутри скруглённого прямоугольника (для снега: не выходить в прозрачные углы).
fn in_rounded(rect: Rect, radius: f32, p: Pos2) -> bool {
    if !rect.contains(p) {
        return false;
    }
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let cx = p.x.clamp(rect.left() + r, rect.right() - r);
    let cy = p.y.clamp(rect.top() + r, rect.bottom() - r);
    (p.x - cx).powi(2) + (p.y - cy).powi(2) <= r * r + 0.01
}

/// Снег WBS: три слоя частиц (16 / 26 / 38 с на проход), как `.snow-layer` в WBS Kit.
/// Детерминированный: позиция зависит только от времени `t` (секунды).
pub fn paint_snow(painter: &Painter, rect: Rect, pal: &Palette, t: f32) {
    let w = rect.width();
    let h = rect.height();
    if w < 120.0 || h < 120.0 {
        return;
    }
    let radius = 16.0;
    let mut seed: u64 = 0x51ED_270B_9F3A_1C7D;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        ((seed >> 11) as f64 / (1u64 << 53) as f64) as f32
    };
    let count = 46usize;
    let layer_dim: f32 = if pal.glass_on { 1.0 } else { 0.65 };
    let light_dim: f32 = if pal.dark { 1.0 } else { 0.42 };
    for i in 0..count {
        let layer = i % 3;
        let (size, duration, op) = match layer {
            0 => (0.9 + rnd() * 0.7, 16.0, 0.85),
            1 => (1.5 + rnd() * 0.8, 26.0, 0.62),
            _ => (2.3 + rnd() * 1.0, 38.0, 0.5),
        };
        let x0 = rnd() * w;
        let y0 = rnd() * (h + 30.0);
        let phase = rnd() * std::f32::consts::TAU;
        let sway = 5.0 + rnd() * 11.0;
        let tinted = rnd() < 0.35;
        let span = h + 30.0;
        let speed = span / duration;
        let y = (y0 + t * speed).rem_euclid(span) - 15.0;
        let x = x0 + (t * 0.45 + phase).sin() * sway;
        let p = pos2(rect.left() + x, rect.top() + y);
        if !in_rounded(rect.shrink(2.0), radius - 2.0, p) {
            continue;
        }
        let col = if tinted {
            mix(pal.snow, pal.accent_c, 0.4)
        } else {
            pal.snow
        };
        let a = (op * layer_dim * light_dim * 255.0) as u8;
        painter.circle_filled(p, size, alpha(col, a));
    }
}

fn grad3(a: Color32, b: Color32, c: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        mix(a, b, t * 2.0)
    } else {
        mix(b, c, (t - 0.5) * 2.0)
    }
}

/// Горизонтальный градиент a→b→c внутри прямоугольника со скруглёнными углами.
pub fn gradient_round_rect(
    painter: &Painter,
    rect: Rect,
    radius: u8,
    a: Color32,
    b: Color32,
    c: Color32,
) {
    let r = (radius as f32).min(rect.height() / 2.0);
    let w = rect.width();
    if w <= 2.0 * r + 1.0 {
        painter.rect_filled(rect, radius, b);
        return;
    }
    let col = |t: f32| grad3(a, b, c, t);
    // Левая скруглённая полоса.
    let left = Rect::from_min_max(rect.left_top(), pos2(rect.left() + r, rect.bottom()));
    let left_corner = CornerRadius {
        nw: radius,
        sw: radius,
        ne: 0,
        se: 0,
    };
    painter.rect_filled(left, left_corner, col(0.5 * r / w));
    // Правая скруглённая полоса.
    let right = Rect::from_min_max(pos2(rect.right() - r, rect.top()), rect.right_bottom());
    let right_corner = CornerRadius {
        nw: 0,
        sw: 0,
        ne: radius,
        se: radius,
    };
    painter.rect_filled(right, right_corner, col(1.0 - 0.5 * r / w));
    // Середина: N полос без скругления.
    let inner_l = rect.left() + r;
    let inner_w = w - 2.0 * r;
    let n = ((inner_w / 10.0).ceil() as usize).clamp(2, 48);
    for i in 0..n {
        let x0 = inner_l + inner_w * i as f32 / n as f32;
        let x1 = inner_l + inner_w * (i + 1) as f32 / n as f32;
        let t = ((x0 + x1) * 0.5 - rect.left()) / w;
        let strip = Rect::from_min_max(pos2(x0, rect.top()), pos2(x1 + 0.35, rect.bottom()));
        painter.rect_filled(strip, 0.0, col(t));
    }
}

/// Круг с горизонтальным градиентом a→b→c.
pub fn gradient_circle(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    a: Color32,
    b: Color32,
    c: Color32,
) {
    let n = 36usize;
    let left = center.x - radius;
    let w = radius * 2.0;
    let t_at = |x: f32| ((x - left) / w).clamp(0.0, 1.0);
    // Кольцо из двух радиусов: центр → середина → край.
    let mut mesh = egui::Mesh::default();
    let mid_r = radius * 0.55;
    // Вершина 0 — центр, 1..=n — среднее кольцо, n+1..=2n — край.
    mesh.colored_vertex(center, b);
    for i in 0..n {
        let ang = i as f32 / n as f32 * std::f32::consts::TAU;
        let d = vec2(ang.cos(), ang.sin());
        mesh.colored_vertex(
            center + d * mid_r,
            grad3(a, b, c, t_at(center.x + mid_r * d.x)),
        );
    }
    for i in 0..n {
        let ang = i as f32 / n as f32 * std::f32::consts::TAU;
        let d = vec2(ang.cos(), ang.sin());
        mesh.colored_vertex(
            center + d * radius,
            grad3(a, b, c, t_at(center.x + radius * d.x)),
        );
    }
    let n32 = n as u32;
    for i in 0..n32 {
        let next = if i + 1 == n32 { 0 } else { i + 1 };
        let mid_i = 1 + i;
        let mid_n = 1 + next;
        let out_i = 1 + n32 + i;
        let out_n = 1 + n32 + next;
        mesh.add_triangle(0, mid_i, mid_n);
        mesh.add_triangle(mid_i, out_i, out_n);
        mesh.add_triangle(mid_i, out_n, mid_n);
    }
    painter.add(Shape::mesh(mesh));
}

/// Вертикальный градиент фона окна: top → mid → bottom.
pub fn vertical_gradient(
    painter: &Painter,
    rect: Rect,
    top: Color32,
    mid: Color32,
    bottom: Color32,
) {
    let mut mesh = egui::Mesh::default();
    let ys = [
        rect.top(),
        (rect.top() + rect.bottom()) * 0.5,
        rect.bottom(),
    ];
    let cols = [top, mid, bottom];
    for (y, c) in ys.iter().zip(cols) {
        mesh.colored_vertex(pos2(rect.left(), *y), c);
        mesh.colored_vertex(pos2(rect.right(), *y), c);
    }
    for row in 0..2u32 {
        let a = row * 2;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    painter.add(Shape::mesh(mesh));
}

// ───────────────────────── Кнопки ─────────────────────────

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

impl Accent {
    pub fn uses_dark_text(self) -> bool {
        matches!(
            self,
            Accent::Amber | Accent::Pistachio | Accent::Ice | Accent::Coral
        )
    }
}

// ───────────────────────── Иконки ─────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Icon {
    Wallpaper,
    Settings,
    Info,
    Play,
    Pause,
    Folder,
    Minimize,
    Close,
    External,
    Power,
    Refresh,
    Check,
    DragDrop,
    RotateCcw,
}

impl Icon {
    /// PNG-файл иконки из lucide (те же иконки, что в WBS Kit), 96×96, белый штрих.
    fn png(self) -> &'static [u8] {
        match self {
            Icon::Wallpaper => include_bytes!("../../assets/icons/images.png"),
            Icon::Settings => include_bytes!("../../assets/icons/settings.png"),
            Icon::Info => include_bytes!("../../assets/icons/info.png"),
            Icon::Play => include_bytes!("../../assets/icons/play.png"),
            Icon::Pause => include_bytes!("../../assets/icons/pause.png"),
            Icon::Folder => include_bytes!("../../assets/icons/folder-open.png"),
            Icon::Minimize => include_bytes!("../../assets/icons/minus.png"),
            Icon::Close => include_bytes!("../../assets/icons/x.png"),
            Icon::External => include_bytes!("../../assets/icons/external-link.png"),
            Icon::Power => include_bytes!("../../assets/icons/power.png"),
            Icon::Refresh => include_bytes!("../../assets/icons/refresh-cw.png"),
            Icon::Check => include_bytes!("../../assets/icons/check.png"),
            Icon::DragDrop => include_bytes!("../../assets/icons/upload.png"),
            Icon::RotateCcw => include_bytes!("../../assets/icons/rotate-ccw.png"),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Icon::Wallpaper => "images",
            Icon::Settings => "settings",
            Icon::Info => "info",
            Icon::Play => "play",
            Icon::Pause => "pause",
            Icon::Folder => "folder-open",
            Icon::Minimize => "minus",
            Icon::Close => "x",
            Icon::External => "external-link",
            Icon::Power => "power",
            Icon::Refresh => "refresh-cw",
            Icon::Check => "check",
            Icon::DragDrop => "upload",
            Icon::RotateCcw => "rotate-ccw",
        }
    }
}

fn decode_icon_png(bytes: &[u8]) -> Option<egui::ColorImage> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let raw = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => raw.to_vec(),
        png::ColorType::GrayscaleAlpha => raw
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|p| [255, 255, 255, p[1]])
            .collect(),
        png::ColorType::Grayscale => raw.iter().flat_map(|&g| [255, 255, 255, g]).collect(),
        png::ColorType::Rgb => raw
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        _ => return None,
    };
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [info.width as usize, info.height as usize],
        &rgba,
    ))
}

fn icon_texture(ctx: &egui::Context, icon: Icon) -> Option<TextureHandle> {
    static CACHE: OnceLock<Mutex<HashMap<Icon, TextureHandle>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(map) = cache.lock() {
        if let Some(t) = map.get(&icon) {
            return Some(t.clone());
        }
    }
    let img = decode_icon_png(icon.png())?;
    let tex = ctx.load_texture(
        format!("lucide-{}", icon.name()),
        img,
        TextureOptions::LINEAR,
    );
    if let Ok(mut map) = cache.lock() {
        map.insert(icon, tex.clone());
    }
    Some(tex)
}

/// Кнопка-иконка в заголовке (свернуть/закрыть): 34×30, скругление 10.
pub fn titlebar_button(
    ui: &mut Ui,
    pal: &Palette,
    icon: Icon,
    danger: bool,
    tooltip: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(36.0, 30.0), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let painter = ui.painter().clone();
    if t > 0.0 {
        let fill = if danger {
            alpha(pal.close_hover, (pal.close_hover.a() as f32 * t) as u8)
        } else {
            alpha(
                pal.btn_ghost_hover,
                (pal.btn_ghost_hover.a() as f32 * t) as u8,
            )
        };
        painter.rect_filled(rect, 10, fill);
    }
    let color = if danger && resp.hovered() {
        pal.err
    } else {
        mix(pal.muted, pal.text, t)
    };
    draw_icon(&painter, rect.center(), 16.0, icon, color, 1.7);
    if resp.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            10,
            Stroke::new(1.5, alpha(pal.accent_b, 180)),
            StrokeKind::Inside,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tooltip));
    resp
}

/// Прямоугольная кнопка с иконкой и подписью (secondary).
pub fn button_with_icon(
    ui: &mut Ui,
    pal: &Palette,
    label: &str,
    icon: Icon,
    kind: ButtonKind,
    enabled: bool,
) -> Response {
    let f = font(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), f, Color32::WHITE);
    let pad_x = 16.0;
    let icon_sz = 16.0;
    let gap = 8.0;
    let width = galley.size().x + pad_x * 2.0 + icon_sz + gap;
    let h = 38.0;
    let (rect, resp) = ui.allocate_exact_size(
        vec2(width, h),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    let hovered = enabled && resp.hovered();
    let focused = enabled && resp.has_focus();
    let pressed = enabled && resp.is_pointer_button_down_on();
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), hovered, 0.12);
    let radius = 12u8;
    let painter = ui.painter().clone();
    let dim = if enabled { 1.0 } else { 0.5 };
    let a = |c: Color32| -> Color32 { alpha(c, (c.a() as f32 * dim) as u8) };
    let text_color;
    let icon_color;
    match kind {
        ButtonKind::Primary => {
            let (ca, cb, cc) = (
                pal.accent_b,
                mix(pal.accent_b, pal.accent_c, 0.5),
                pal.accent_c,
            );
            if enabled {
                let glow = alpha(cb, if pal.dark { 64 } else { 46 } + (t * 28.0) as u8);
                let gr = Rect::from_center_size(
                    rect.center() + vec2(0.0, 4.0),
                    rect.size() + vec2(2.0, 2.0),
                );
                painter.add(RectShape::filled(gr, radius + 2, glow).with_blur_width(14.0));
            }
            let lift = |c: Color32| {
                if pressed {
                    mix(c, Color32::BLACK, 0.08)
                } else if t > 0.0 {
                    mix(c, Color32::WHITE, 0.07 * t)
                } else {
                    c
                }
            };
            gradient_round_rect(
                &painter,
                rect,
                radius,
                a(lift(ca)),
                a(lift(cb)),
                a(lift(cc)),
            );
            text_color = a(on_primary(pal.accent));
            icon_color = text_color;
        }
        _ => {
            painter.rect_filled(rect, radius, a(mix(pal.btn_fill, pal.btn_fill_hover, t)));
            let border = if t > 0.0 {
                mix(pal.border_strong, alpha(pal.accent_b, 150), t)
            } else {
                pal.border_strong
            };
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, a(border)),
                StrokeKind::Inside,
            );
            let hl = Rect::from_min_max(
                pos2(rect.left() + 9.0, rect.top() + 1.0),
                pos2(rect.right() - 9.0, rect.top() + 2.0),
            );
            painter.rect_filled(hl, 1, a(pal.inset_hi));
            text_color = a(pal.text);
            icon_color = a(mix(pal.muted, pal.text, t.max(0.4)));
        }
    }
    let dy = if pressed { 1.0 } else { 0.0 };
    let start_x = rect.center().x - (icon_sz + gap + galley.size().x) * 0.5;
    draw_icon(
        &painter,
        pos2(start_x + icon_sz * 0.5, rect.center().y + dy),
        icon_sz,
        icon,
        icon_color,
        1.8,
    );
    let pos = pos2(
        start_x + icon_sz + gap,
        rect.center().y - galley.size().y * 0.5 + dy,
    );
    galley_bold(&painter, pos, galley, text_color, 0.35);
    if focused {
        painter.rect_stroke(
            rect.expand(3.0),
            radius + 3,
            Stroke::new(2.0, alpha(pal.accent_b, 170)),
            StrokeKind::Outside,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    resp
}

/// Иконка в квадрате `size` с центром `center`: растр lucide (как в WBS Kit),
/// тонируется в `color`. Если текстура недоступна — запасной векторный вариант.
pub fn draw_icon(painter: &Painter, center: Pos2, size: f32, icon: Icon, color: Color32, w: f32) {
    if let Some(tex) = icon_texture(painter.ctx(), icon) {
        let rect = Rect::from_center_size(center, vec2(size, size));
        painter.image(
            tex.id(),
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            color,
        );
    } else {
        draw_icon_vector(painter, center, size, icon, color, w);
    }
}

fn draw_icon_vector(
    painter: &Painter,
    center: Pos2,
    size: f32,
    icon: Icon,
    color: Color32,
    w: f32,
) {
    let s = size;
    let p = |x: f32, y: f32| center + vec2((x - 0.5) * s, (y - 0.5) * s);
    let line = |pts: &[(f32, f32)]| {
        let v: Vec<Pos2> = pts.iter().map(|&(x, y)| p(x, y)).collect();
        painter.add(Shape::line(v, Stroke::new(w, color)));
    };
    let seg = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([p(a.0, a.1), p(b.0, b.1)], Stroke::new(w, color));
    };
    match icon {
        Icon::Wallpaper => {
            let r = Rect::from_min_max(p(0.08, 0.16), p(0.92, 0.84));
            painter.rect_stroke(r, 0.14 * s, Stroke::new(w, color), StrokeKind::Inside);
            painter.add(Shape::convex_polygon(
                vec![p(0.42, 0.34), p(0.42, 0.66), p(0.68, 0.5)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Settings => {
            let rows = [(0.26, 0.38), (0.5, 0.64), (0.74, 0.44)];
            for (y, kx) in rows {
                let r = 0.085 * s;
                seg((0.12, y), (kx - 0.11, y));
                seg((kx + 0.11, y), (0.88, y));
                painter.circle_stroke(p(kx, y), r, Stroke::new(w, color));
            }
        }
        Icon::Info => {
            painter.circle_stroke(center, 0.4 * s, Stroke::new(w, color));
            painter.circle_filled(p(0.5, 0.32), 0.06 * s, color);
            seg((0.5, 0.46), (0.5, 0.7));
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(
                vec![p(0.3, 0.2), p(0.3, 0.8), p(0.8, 0.5)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            let r1 = Rect::from_min_max(p(0.28, 0.2), p(0.43, 0.8));
            let r2 = Rect::from_min_max(p(0.57, 0.2), p(0.72, 0.8));
            painter.rect_filled(r1, 0.04 * s, color);
            painter.rect_filled(r2, 0.04 * s, color);
        }
        Icon::Folder => {
            line(&[
                (0.1, 0.78),
                (0.1, 0.3),
                (0.4, 0.3),
                (0.5, 0.4),
                (0.9, 0.4),
                (0.9, 0.78),
                (0.1, 0.78),
            ]);
        }
        Icon::Minimize => {
            seg((0.24, 0.72), (0.76, 0.72));
        }
        Icon::Close => {
            seg((0.26, 0.26), (0.74, 0.74));
            seg((0.74, 0.26), (0.26, 0.74));
        }
        Icon::External => {
            line(&[(0.56, 0.22), (0.78, 0.22), (0.78, 0.44)]);
            seg((0.78, 0.22), (0.42, 0.58));
            line(&[
                (0.4, 0.3),
                (0.22, 0.3),
                (0.22, 0.78),
                (0.7, 0.78),
                (0.7, 0.6),
            ]);
        }
        Icon::Power => {
            let c = p(0.5, 0.55);
            let r = 0.3 * s;
            let mut pts = Vec::new();
            let start = -std::f32::consts::FRAC_PI_2 + 0.6;
            let end = std::f32::consts::PI * 1.5 - 0.6;
            let steps = 20;
            for i in 0..=steps {
                let a = start + (end - start) * i as f32 / steps as f32;
                pts.push(c + vec2(a.cos(), a.sin()) * r);
            }
            painter.add(Shape::line(pts, Stroke::new(w, color)));
            seg((0.5, 0.14), (0.5, 0.5));
        }
        Icon::Refresh => {
            let c = p(0.5, 0.52);
            let r = 0.32 * s;
            let start = -std::f32::consts::FRAC_PI_2 + 0.5;
            let end = start + std::f32::consts::TAU * 0.78;
            let mut pts = Vec::new();
            for i in 0..=22 {
                let a = start + (end - start) * i as f32 / 22.0;
                pts.push(c + vec2(a.cos(), a.sin()) * r);
            }
            painter.add(Shape::line(pts, Stroke::new(w, color)));
            // Наконечник стрелки у начала дуги.
            let tip = c + vec2(start.cos(), start.sin()) * r;
            let dir = vec2(-start.sin(), start.cos());
            let norm = vec2(start.cos(), start.sin());
            painter.line_segment(
                [tip, tip - dir * 0.2 * s + norm * 0.14 * s],
                Stroke::new(w, color),
            );
            painter.line_segment(
                [tip, tip - dir * 0.2 * s - norm * 0.14 * s],
                Stroke::new(w, color),
            );
        }
        Icon::Check => {
            line(&[(0.2, 0.52), (0.42, 0.73), (0.8, 0.28)]);
        }
        Icon::DragDrop => {
            seg((0.5, 0.14), (0.5, 0.6));
            line(&[(0.32, 0.44), (0.5, 0.62), (0.68, 0.44)]);
            line(&[(0.18, 0.7), (0.18, 0.84), (0.82, 0.84), (0.82, 0.7)]);
        }
        // Эти иконки есть только в растровом наборе lucide.
        _ => {}
    }
}

// ───────────────────────── Тумблер ─────────────────────────

pub fn toggle(ui: &mut Ui, pal: &Palette, on: bool, enabled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        vec2(44.0, 24.0),
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    let t = ui.ctx().animate_bool_with_time(resp.id.with("t"), on, 0.12);
    let track = Rect::from_center_size(rect.center(), vec2(44.0, 24.0));
    let off = if pal.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 36)
    } else {
        Color32::from_rgba_unmultiplied(20, 28, 60, 52)
    };
    let on_col = if enabled {
        pal.accent_b
    } else {
        mix(pal.accent_b, pal.bg_mid, 0.5)
    };
    let fill = mix(off, on_col, t);
    let painter = ui.painter().clone();
    painter.rect_filled(track, 12, fill);
    let stroke = if t > 0.5 {
        alpha(pal.accent_a, 110)
    } else {
        pal.border_strong
    };
    painter.rect_stroke(track, 12, Stroke::new(1.0, stroke), StrokeKind::Inside);
    let kx = egui::lerp((track.left() + 12.0)..=(track.right() - 12.0), t);
    let knob = pos2(kx, track.center().y);
    if pal.dark {
        painter.circle_filled(
            knob + vec2(0.0, 1.0),
            9.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, 60),
        );
    }
    painter.circle_filled(knob, 9.0, Color32::from_rgb(0xff, 0xff, 0xff));
    if resp.hovered() && enabled {
        painter.circle_stroke(knob, 9.0, Stroke::new(1.5, alpha(pal.accent_b, 160)));
    }
    if resp.has_focus() {
        painter.rect_stroke(
            track.expand(3.0),
            15,
            Stroke::new(2.0, alpha(pal.accent_b, 170)),
            StrokeKind::Outside,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, ""));
    resp
}

// ───────────────────────── Сегментированный переключатель ─────────────────────────

/// Возвращает `Some(new_value)`, если пользователь выбрал другой пункт.
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    pal: &Palette,
    options: &[(T, &str)],
    current: T,
    fill_width: bool,
    enabled: bool,
) -> Option<T> {
    if options.is_empty() {
        return None;
    }
    let f = font(12.5);
    let pad = 14.0;
    let h = 34.0;
    let widths: Vec<f32> = options
        .iter()
        .map(|(_, label)| {
            ui.painter()
                .layout_no_wrap((*label).to_owned(), f.clone(), Color32::WHITE)
                .size()
                .x
                + pad * 2.0
        })
        .collect();
    let natural: f32 = widths.iter().sum::<f32>() + 6.0;
    let width = if fill_width {
        ui.available_width().max(natural)
    } else {
        natural
    };
    let (rect, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 12, pal.glass_low);
    painter.rect_stroke(rect, 12, Stroke::new(1.0, pal.border), StrokeKind::Inside);

    let item_total = width - 6.0;
    let mut x = rect.left() + 3.0;
    let mut chosen = None;
    for (i, (val, label)) in options.iter().enumerate() {
        let w = if fill_width {
            let share: f32 = widths.iter().sum::<f32>();
            item_total * (widths[i] / share)
        } else {
            widths[i]
        };
        let item = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(w, h - 6.0));
        x += w;
        let id = ui.scope_id().with(("seg", i, label));
        let resp = ui.interact(
            item,
            id,
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let selected = *val == current;
        let t = ui
            .ctx()
            .animate_bool_with_time(resp.id.with("h"), resp.hovered() && enabled, 0.12);
        if selected {
            painter.rect_filled(item, 9, pal.glass_hi);
            painter.rect_stroke(
                item,
                9,
                Stroke::new(1.0, alpha(pal.accent_b, 140)),
                StrokeKind::Inside,
            );
        } else if t > 0.0 {
            painter.rect_filled(
                item,
                9,
                alpha(
                    pal.btn_ghost_hover,
                    (pal.btn_ghost_hover.a() as f32 * t) as u8,
                ),
            );
        }
        if resp.has_focus() {
            painter.rect_stroke(
                item.expand(1.5),
                10,
                Stroke::new(1.8, alpha(pal.accent_b, 180)),
                StrokeKind::Outside,
            );
        }
        let tc = if selected {
            pal.text
        } else {
            mix(pal.muted, pal.text, t)
        };
        let g = painter.layout_no_wrap((*label).to_owned(), f.clone(), tc);
        painter.galley_with_override_text_color(item.center() - g.size() * 0.5, g, tc);
        if selected {
            painter.circle_filled(pos2(item.left() + 9.0, item.center().y), 2.2, pal.accent_b);
        }
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, selected, *label)
        });
        if resp.clicked() && enabled && !selected {
            chosen = Some(*val);
        }
    }
    chosen
}

// ───────────────────────── Свотч акцента ─────────────────────────

pub fn swatch(ui: &mut Ui, pal: &Palette, accent: Accent, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(64.0, 58.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let painter = ui.painter().clone();
    let (a, b, c) = accent.colors();
    let ca = Color32::from_rgb(a[0], a[1], a[2]);
    let cb = Color32::from_rgb(b[0], b[1], b[2]);
    let cc = Color32::from_rgb(c[0], c[1], c[2]);
    let center = pos2(rect.center().x, rect.top() + 16.0);
    let r = 11.0 + 1.0 * t;
    if selected {
        painter.circle_stroke(center, 17.0 + 0.5 * t, Stroke::new(2.0, pal.accent_ink));
    } else if t > 0.0 {
        painter.circle_stroke(
            center,
            16.0,
            Stroke::new(
                1.0,
                alpha(pal.border_strong, (pal.border_strong.a() as f32 * t) as u8),
            ),
        );
    }
    // Подложка под свотчем: в светлой теме — белое кольцо-разделитель.
    painter.circle_filled(
        center,
        r + 1.5,
        if pal.dark {
            alpha(Color32::WHITE, 18)
        } else {
            alpha(Color32::WHITE, 230)
        },
    );
    gradient_circle(&painter, center, r, ca, cb, cc);
    if selected {
        let check = if accent.uses_dark_text() {
            Color32::from_rgb(0x12, 0x16, 0x2a)
        } else {
            Color32::WHITE
        };
        draw_icon(&painter, center, 11.0, Icon::Check, check, 2.0);
    }
    let tc = if selected { pal.text } else { pal.muted };
    let g = painter.layout_no_wrap(accent.label().to_owned(), font(11.0), tc);
    painter.galley_with_override_text_color(
        pos2(
            rect.center().x - g.size().x * 0.5,
            rect.bottom() - g.size().y - 1.0,
        ),
        g,
        tc,
    );
    if resp.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            12,
            Stroke::new(1.8, alpha(pal.accent_b, 180)),
            StrokeKind::Inside,
        );
    }
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, accent.label())
    });
    resp
}

// ───────────────────────── Чипы и плашки ─────────────────────────

/// Небольшой чип метаданных; возвращает занятый прямоугольник.
pub fn chip(ui: &mut Ui, pal: &Palette, label: &str) -> Rect {
    let f = font(11.5);
    let g = ui.painter().layout_no_wrap(label.to_owned(), f, pal.text);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 24.0), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 8, pal.glass_low);
    painter.rect_stroke(rect, 8, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    painter.galley_with_override_text_color(rect.center() - g.size() * 0.5, g, pal.text);
    rect
}

/// Цветная пилюля статуса с точкой. Возвращает занятый прямоугольник.
/// Маленькая подпись-заголовок группы (uppercase-стиль WBS).
pub fn section_label(ui: &mut Ui, pal: &Palette, label: &str) {
    ui.add_space(2.0);
    text(ui, label, 11.5, pal.dim);
    ui.add_space(2.0);
}

/// Разделитель-линия на всю ширину.
pub fn divider(ui: &mut Ui, pal: &Palette) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, pal.border);
}

/// Строка настройки: заголовок + описание слева, контрол справа.
/// Возвращает `(rect, место под контрол)`. Контрол добавляется вызывающим кодом
/// через `ui.put(rect, ...)` или `ui.scope_builder`.
pub fn setting_row(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    subtitle: &str,
    control: impl FnOnce(&mut Ui, Rect),
) {
    let full_w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(full_w, 46.0), Sense::hover());
    let painter = ui.painter().clone();
    let tx = rect.left() + 34.0;
    let g1 = painter.layout_no_wrap(title.to_owned(), font(14.0), pal.text);
    let g2 = painter.layout_no_wrap(subtitle.to_owned(), font(12.0), pal.muted);
    painter.galley_with_override_text_color(
        pos2(tx, rect.center().y - g1.size().y - 1.0),
        g1,
        pal.text,
    );
    painter.galley_with_override_text_color(pos2(tx, rect.center().y + 2.0), g2, pal.muted);
    let control_rect = Rect::from_min_max(
        pos2(rect.right() - 340.0, rect.top()),
        pos2(rect.right(), rect.bottom()),
    );
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(control_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    control(&mut child, control_rect);
}

/// Значение ползунка (0–100) по координате указателя: рабочая зона — между
/// центрами бегунка в крайних положениях (отступ 11 px от краёв).
fn slider_value_at(px: f32, left: f32, right: f32) -> u8 {
    let x0 = left + 11.0;
    let x1 = right - 11.0;
    (((px - x0) / (x1 - x0) * 100.0).round()).clamp(0.0, 100.0) as u8
}

/// Ползунок WBSGlass (0–100), как `.wbsg-range` в WBS Kit: трек 4 px,
/// заливка accent → accent2, бегунок 22×14 белый. Возвращает новое значение при изменении.
pub fn slider(ui: &mut Ui, pal: &Palette, value: u8, enabled: bool, label: &str) -> Option<u8> {
    let w = 164.0;
    let (rect, resp) = ui.allocate_exact_size(
        vec2(w, 28.0),
        if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    let painter = ui.painter().clone();
    let x0 = rect.left() + 11.0;
    let x1 = rect.right() - 11.0;
    let mut v = value.min(100) as f32;
    if enabled {
        if resp.dragged() || resp.clicked() {
            if let Some(p) = ui.ctx().pointer_interact_pos() {
                v = slider_value_at(p.x, rect.left(), rect.right()) as f32;
            }
        }
        if resp.has_focus() {
            let step = if ui.input(|i| i.modifiers.shift) {
                5.0
            } else {
                1.0
            };
            if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                v -= step;
            }
            if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                v += step;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Home)) {
                v = 0.0;
            }
            if ui.input(|i| i.key_pressed(egui::Key::End)) {
                v = 100.0;
            }
        }
    }
    let v = v.clamp(0.0, 100.0);
    let cy = rect.center().y;
    let track = Rect::from_min_max(pos2(rect.left(), cy - 2.0), pos2(rect.right(), cy + 2.0));
    let track_col = if pal.dark {
        Color32::from_rgba_unmultiplied(255, 255, 255, 41)
    } else {
        Color32::from_rgba_unmultiplied(20, 28, 60, 46)
    };
    painter.rect_filled(track, 99, track_col);
    let tx = x0 + (x1 - x0) * v / 100.0;
    if tx > rect.left() + 2.0 {
        let fill = Rect::from_min_max(pos2(rect.left(), cy - 2.0), pos2(tx + 1.0, cy + 2.0));
        gradient_round_rect(
            &painter,
            fill,
            2,
            pal.accent_b,
            mix(pal.accent_b, pal.accent_c, 0.5),
            pal.accent_c,
        );
    }
    let thumb = Rect::from_center_size(pos2(tx, cy), vec2(22.0, 14.0));
    painter.add(Shape::Rect(
        RectShape::filled(
            thumb.translate(vec2(0.0, 1.5)),
            7,
            Color32::from_rgba_unmultiplied(0, 0, 0, 110),
        )
        .with_blur_width(4.0),
    ));
    painter.rect_filled(thumb, 99, Color32::WHITE);
    painter.rect_stroke(
        thumb,
        99,
        Stroke::new(0.6, Color32::from_rgba_unmultiplied(0, 0, 0, 70)),
        StrokeKind::Inside,
    );
    if enabled && (resp.hovered() || resp.dragged()) {
        painter.rect_stroke(
            thumb.expand(3.0),
            99,
            Stroke::new(1.5, alpha(pal.accent_b, 120)),
            StrokeKind::Outside,
        );
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            10,
            Stroke::new(1.6, alpha(pal.accent_b, 190)),
            StrokeKind::Inside,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, enabled, label));
    let new_v = v.round() as u8;
    if enabled && new_v != value.min(100) {
        Some(new_v)
    } else {
        None
    }
}

/// Строка настройки с ползунком: заголовок и описание слева, ползунок и значение справа.
pub fn slider_row(
    ui: &mut Ui,
    pal: &Palette,
    title: &str,
    subtitle: &str,
    value: u8,
    enabled: bool,
    label: &str,
) -> Option<u8> {
    let full_w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(vec2(full_w, 44.0), Sense::hover());
    let painter = ui.painter().clone();
    let tx = rect.left() + 34.0;
    let tc = if enabled { pal.text } else { pal.dim };
    painter.text(
        pos2(tx, rect.top() + 13.0),
        Align2::LEFT_CENTER,
        title,
        font(13.5),
        tc,
    );
    painter.text(
        pos2(tx, rect.top() + 31.0),
        Align2::LEFT_CENTER,
        subtitle,
        font(11.5),
        pal.muted,
    );
    let val_x = rect.right() - 2.0;
    painter.text(
        pos2(val_x, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{}", value.min(100)),
        font(13.0),
        if enabled { pal.text } else { pal.dim },
    );
    let slider_rect = Rect::from_min_max(
        pos2(rect.right() - 34.0 - 8.0 - 164.0, rect.top() + 8.0),
        pos2(rect.right() - 38.0, rect.bottom() - 8.0),
    );
    let mut changed = None;
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(slider_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    if let Some(v) = slider(&mut child, pal, value, enabled, label) {
        changed = Some(v);
    }
    changed
}

/// Фон окна WBSGlass: полупрозрачная вуаль `.app-bg` (сквозь неё виден рабочий стол),
/// радиальные акценты палитры, приглушённая аврора и снег — всё по рецепту WBS Kit.
/// `t` — время в секундах для снега.
pub fn paint_background(painter: &Painter, rect: Rect, pal: &Palette, t: f32) {
    let r = rect.shrink(0.5);
    let radius = 16u8;
    let cap = radius as f32;
    // Верхняя скруглённая полоса вуали.
    let top_strip = Rect::from_min_max(r.left_top(), pos2(r.right(), r.top() + cap));
    painter.rect_filled(
        top_strip,
        CornerRadius {
            nw: radius,
            sw: 0,
            ne: radius,
            se: 0,
        },
        pal.bg_top,
    );
    // Нижняя скруглённая полоса.
    let bot_strip = Rect::from_min_max(pos2(r.left(), r.bottom() - cap), r.right_bottom());
    painter.rect_filled(
        bot_strip,
        CornerRadius {
            nw: 0,
            sw: radius,
            ne: 0,
            se: radius,
        },
        pal.bg_bottom,
    );
    // Середина: градиент top → mid → bottom.
    let inner = Rect::from_min_max(
        pos2(r.left(), r.top() + cap),
        pos2(r.right(), r.bottom() - cap),
    );
    if inner.height() > 2.0 {
        vertical_gradient(painter, inner, pal.bg_top, pal.bg_mid, pal.bg_bottom);
    }
    let w = r.width();
    let h = r.height();
    // Радиальные акценты .app-bg: 1100×620 at 6% -14% (accent .13),
    // 900×560 at 104% -4% (accent2 .09), 900×720 at 52% 122% (indigo .09).
    radial_glow(
        painter,
        pos2(r.left() + w * 0.10, r.top() - h * 0.08),
        w * 0.56,
        pal.glow_a,
    );
    radial_glow(
        painter,
        pos2(r.left() + w * 0.94, r.top() - h * 0.02),
        w * 0.44,
        pal.glow_b,
    );
    radial_glow(
        painter,
        pos2(r.left() + w * 0.50, r.bottom() + h * 0.14),
        w * 0.50,
        pal.glow_c,
    );
    if pal.glass_on {
        // Приглушённая аврора (.app-bg::after, opacity .36): accent, accent2, indigo, pink.
        let k: f32 = if pal.dark { 1.0 } else { 0.55 };
        radial_glow(
            painter,
            pos2(r.left() + w * 0.20, r.top() + h * 0.20),
            w * 0.42,
            alpha(pal.accent_b, (26.0 * k) as u8),
        );
        radial_glow(
            painter,
            pos2(r.left() + w * 0.82, r.top() + h * 0.13),
            w * 0.36,
            alpha(pal.accent_c, (20.0 * k) as u8),
        );
        radial_glow(
            painter,
            pos2(r.left() + w * 0.62, r.top() + h * 0.84),
            w * 0.44,
            alpha(Color32::from_rgb(0x63, 0x66, 0xf1), (24.0 * k) as u8),
        );
        radial_glow(
            painter,
            pos2(r.left() + w * 0.32, r.top() + h * 0.80),
            w * 0.32,
            alpha(Color32::from_rgb(0xec, 0x48, 0x99), (12.0 * k) as u8),
        );
    }
    // Снег поверх фона, под панелями.
    paint_snow(painter, rect, pal, t);
    // Тонкая внешняя грань окна.
    painter.rect_stroke(
        r,
        radius,
        Stroke::new(1.0, pal.border_strong),
        StrokeKind::Inside,
    );
}

/// Пилюля статуса по абсолютным координатам (для заголовка).
pub fn paint_status_pill(
    painter: &Painter,
    pal: &Palette,
    rect: Rect,
    label: &str,
    color: Color32,
    filled: bool,
) {
    if filled {
        painter.rect_filled(rect, 13, alpha(color, if pal.dark { 40 } else { 30 }));
        painter.rect_stroke(
            rect,
            13,
            Stroke::new(1.0, alpha(color, 110)),
            StrokeKind::Inside,
        );
    } else {
        painter.rect_filled(rect, 13, pal.glass_low);
        painter.rect_stroke(rect, 13, Stroke::new(1.0, pal.border), StrokeKind::Inside);
    }
    let dot = pos2(rect.left() + 12.0, rect.center().y);
    if pal.dark {
        painter.circle_filled(dot, 5.5, alpha(color, 50));
    }
    painter.circle_filled(dot, 3.5, color);
    let g = painter.layout_no_wrap(label.to_owned(), font(12.0), pal.text);
    let pos = pos2(rect.left() + 21.0, rect.center().y - g.size().y * 0.5);
    let tc = if filled {
        mix(pal.text, color, 0.15)
    } else {
        pal.text
    };
    painter.galley_with_override_text_color(pos, g, tc);
}

/// Цветная плашка-уведомление (ошибка, подсказка) на всю ширину.
pub fn notice(ui: &mut Ui, pal: &Palette, icon: Icon, color: Color32, title: &str, body: &str) {
    let w = ui.available_width();
    let body_g = ui
        .painter()
        .layout(body.to_owned(), font(12.5), pal.muted, (w - 62.0).max(80.0));
    let h = (body_g.size().y + 42.0).max(46.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 12, alpha(color, if pal.dark { 28 } else { 22 }));
    painter.rect_stroke(
        rect,
        12,
        Stroke::new(1.0, alpha(color, 110)),
        StrokeKind::Inside,
    );
    draw_icon(
        &painter,
        pos2(rect.left() + 24.0, rect.top() + 23.0),
        18.0,
        icon,
        color,
        1.9,
    );
    let tg = painter.layout_no_wrap(title.to_owned(), font(13.0), mix(pal.text, color, 0.1));
    painter.galley_with_override_text_color(
        pos2(rect.left() + 46.0, rect.top() + 10.0),
        tg,
        mix(pal.text, color, 0.1),
    );
    painter.galley_with_override_text_color(
        pos2(rect.left() + 46.0, rect.top() + 29.0),
        body_g,
        pal.muted,
    );
}

/// Строка-ссылка на всю ширину карточки: иконка, заголовок, подпись справа.
pub fn link_row(ui: &mut Ui, pal: &Palette, icon: Icon, title: &str, hint: &str) -> Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), 0.12);
    let painter = ui.painter().clone();
    if t > 0.0 {
        painter.rect_filled(
            rect,
            10,
            alpha(
                pal.btn_ghost_hover,
                (pal.btn_ghost_hover.a() as f32 * t) as u8,
            ),
        );
    } else if pal.dark {
        // Лёгкая подложка, чтобы строки читались как элементы, а не голый текст.
        painter.rect_filled(rect, 10, Color32::from_rgba_unmultiplied(255, 255, 255, 6));
    }
    draw_icon(
        &painter,
        pos2(rect.left() + 18.0, rect.center().y),
        17.0,
        icon,
        mix(pal.accent_ink, pal.text, t * 0.4),
        1.8,
    );
    painter.text(
        pos2(rect.left() + 38.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        font(13.0),
        mix(pal.muted, pal.text, 0.55 + 0.45 * t),
    );
    if !hint.is_empty() {
        painter.text(
            pos2(rect.right() - 12.0, rect.center().y),
            Align2::RIGHT_CENTER,
            hint,
            font(12.0),
            pal.dim,
        );
    }
    if resp.has_focus() {
        painter.rect_stroke(
            rect.shrink(1.0),
            9,
            Stroke::new(1.6, alpha(pal.accent_b, 190)),
            StrokeKind::Inside,
        );
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, title));
    resp
}

/// Небольшой бейдж-тег без точки статуса.
pub fn tag(ui: &mut Ui, pal: &Palette, label: &str) -> Rect {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font(11.5), pal.accent_ink);
    let (rect, _) = ui.allocate_exact_size(vec2(g.size().x + 20.0, 24.0), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 12, pal.accent_soft);
    painter.rect_stroke(
        rect,
        12,
        Stroke::new(1.0, alpha(pal.accent_b, 100)),
        StrokeKind::Inside,
    );
    painter.galley_with_override_text_color(rect.center() - g.size() * 0.5, g, pal.accent_ink);
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_maps_pointer_to_value() {
        // Ползунок 164 px: бегунок 22 px, рабочая зона 142 px от left+11 до right-11.
        assert_eq!(slider_value_at(0.0, 0.0, 164.0), 0);
        assert_eq!(slider_value_at(11.0, 0.0, 164.0), 0);
        assert_eq!(slider_value_at(82.0, 0.0, 164.0), 50);
        assert_eq!(slider_value_at(153.0, 0.0, 164.0), 100);
        assert_eq!(slider_value_at(999.0, 0.0, 164.0), 100);
        assert_eq!(slider_value_at(-50.0, 0.0, 164.0), 0);
    }

    /// Все градиентные меши должны быть валидными: индексы в пределах вершин,
    /// иначе epaint паникует при тесселяции (ловили «Invalid mesh» на свотчах).
    #[test]
    fn gradient_meshes_are_valid() {
        for dark in [true, false] {
            for accent in Accent::ALL {
                let pal = Palette::new(dark, accent).with_glass(&crate::config::WbsGlass {
                    on: true,
                    ..Default::default()
                });
                let ctx = egui::Context::default();
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let p = ui.painter().clone();
                    radial_glow(&p, pos2(100.0, 100.0), 80.0, alpha(pal.accent_b, 80));
                    gradient_circle(
                        &p,
                        pos2(60.0, 60.0),
                        14.0,
                        pal.accent_a,
                        pal.accent_b,
                        pal.accent_c,
                    );
                    gradient_round_rect(
                        &p,
                        Rect::from_min_size(pos2(10.0, 10.0), vec2(160.0, 38.0)),
                        12,
                        pal.accent_a,
                        pal.accent_b,
                        pal.accent_c,
                    );
                    vertical_gradient(
                        &p,
                        Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 200.0)),
                        pal.bg_top,
                        pal.bg_mid,
                        pal.bg_bottom,
                    );
                    paint_background(
                        &p,
                        Rect::from_min_size(pos2(0.0, 0.0), vec2(1040.0, 700.0)),
                        &pal,
                        1.5,
                    );
                    // WBSGlass: панель с кромкой-преломлением и снегом.
                    let card = Rect::from_min_size(pos2(40.0, 40.0), vec2(420.0, 260.0));
                    for s in glass_shapes(card, 20, &pal) {
                        p.add(s);
                    }
                    paint_snow(
                        &p,
                        Rect::from_min_size(pos2(0.0, 0.0), vec2(1040.0, 700.0)),
                        &pal,
                        7.0,
                    );
                });
                out.textures_delta.clear();
                let prims = ctx.tessellate(out.shapes, 1.0);
                assert!(
                    !prims.is_empty(),
                    "нет геометрии для {accent:?} dark={dark}"
                );
            }
        }
    }
}
