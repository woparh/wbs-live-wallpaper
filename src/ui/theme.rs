//! Палитра и шрифт WBS Live Wallpaper: тёмная/светлая темы, 7 акцентов WBS Kit
//! и слой стекла WBSGlass (рецепт `wbsglass.css` из WBS Kit).

use std::sync::Arc;

use egui::{Color32, FontData, FontDefinitions, FontFamily};

use crate::config::{Accent, WbsGlass};

/// Тот же цвет с другой альфой (0–255). Учитывает, что Color32 хранит
/// премультиплицированные компоненты.
pub fn alpha(c: Color32, a: u8) -> Color32 {
    let [r, g, b, _] = c.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Смешать два цвета (включая альфу): `t = 0` → `a`, `t = 1` → `b`.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    Color32::from_rgba_unmultiplied(f(ar, br), f(ag, bg), f(ab, bb), f(aa, ba))
}

/// Токены WBS для конкретной темы и акцента.
#[derive(Debug, Clone)]
pub struct Palette {
    pub dark: bool,
    pub accent: Accent,
    pub text: Color32,
    pub muted: Color32,
    pub dim: Color32,
    /// Основное стекло панелей (радиус 20) с учётом `surface`.
    pub glass: Color32,
    /// Усиленное стекло (сайдбар, поповеры).
    pub glass_strong: Color32,
    /// Лёгкая подложка (чипы, сегменты, soft-панели).
    pub glass_low: Color32,
    /// Приподнятая подложка (hover, выбранные сегменты).
    pub glass_hi: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub shadow: Color32,
    /// Верхний блик inset (rgba(255,255,255,.16) в WBSGlass).
    pub inset_hi: Color32,
    /// Нижняя тень inset (rgba(0,0,0,.30) в WBSGlass).
    pub inset_lo: Color32,
    /// Три цвета акцента: start → mid → end (accent — mid, accent2 — end).
    pub accent_a: Color32,
    pub accent_b: Color32,
    pub accent_c: Color32,
    /// Цвет акцентного текста на фоне окна.
    pub accent_ink: Color32,
    /// Полупрозрачная заливка акцентом (выбранные пункты, бейджи).
    pub accent_soft: Color32,
    pub accent_soft_hi: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
    pub preview_bg: Color32,
    /// Фон вторичной кнопки.
    pub btn_fill: Color32,
    pub btn_fill_hover: Color32,
    pub btn_ghost_hover: Color32,
    pub close_hover: Color32,
    /// Цвет фоновых пятен (radial glow).
    pub glow_a: Color32,
    pub glow_b: Color32,
    pub glow_c: Color32,
    /// Верхняя/средняя/нижняя точки вуали фона окна.
    pub bg_top: Color32,
    pub bg_mid: Color32,
    pub bg_bottom: Color32,
    pub scroll_thumb: Color32,
    /// Цвет снежинок в фоне.
    pub snow: Color32,
    /// Толщина кромки-преломления WBSGlass, px (0.8 + refract × 0.055).
    pub ring_px: f32,
    /// Включён ли слой WBSGlass (полупрозрачное окно + стеклянные панели).
    pub glass_on: bool,
    /// Сила тинта акцента (0..1).
    pub tint_radial: f32,
    /// Тёмный вертикальный градиент панели сверху/снизу (доля, 0..1).
    pub tint_dark_top: f32,
    pub tint_dark_bottom: f32,
}

impl Palette {
    /// Базовая палитра (плотный режим). Для WBSGlass вызовите [`Palette::with_glass`].
    pub fn new(dark: bool, accent: Accent) -> Self {
        let (a, b, c) = accent.colors();
        let accent_a = Color32::from_rgb(a[0], a[1], a[2]);
        let accent_b = Color32::from_rgb(b[0], b[1], b[2]);
        let accent_c = Color32::from_rgb(c[0], c[1], c[2]);
        if dark {
            Self {
                dark,
                accent,
                text: Color32::from_rgb(0xee, 0xf2, 0xff),
                muted: Color32::from_rgb(0x98, 0xa3, 0xc8),
                dim: Color32::from_rgb(0x6d, 0x78, 0x9d),
                glass: Color32::from_rgba_unmultiplied(18, 24, 50, 200),
                glass_strong: Color32::from_rgba_unmultiplied(22, 30, 62, 232),
                glass_low: Color32::from_rgba_unmultiplied(255, 255, 255, 12),
                glass_hi: Color32::from_rgba_unmultiplied(255, 255, 255, 24),
                border: Color32::from_rgba_unmultiplied(255, 255, 255, 26),
                border_strong: Color32::from_rgba_unmultiplied(255, 255, 255, 47),
                shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 150),
                inset_hi: Color32::from_rgba_unmultiplied(255, 255, 255, 40),
                inset_lo: Color32::from_rgba_unmultiplied(0, 0, 0, 76),
                accent_a,
                accent_b,
                accent_c,
                accent_ink: mix(accent_b, Color32::WHITE, 0.55),
                accent_soft: alpha(accent_b, 46),
                accent_soft_hi: alpha(accent_b, 84),
                ok: Color32::from_rgb(0x34, 0xd3, 0x99),
                warn: Color32::from_rgb(0xfb, 0xbf, 0x24),
                err: Color32::from_rgb(0xfb, 0x71, 0x85),
                preview_bg: Color32::from_rgb(0x08, 0x0c, 0x1a),
                btn_fill: Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                btn_fill_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 32),
                btn_ghost_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 20),
                close_hover: Color32::from_rgba_unmultiplied(0xfb, 0x71, 0x85, 56),
                glow_a: alpha(accent_b, 46),
                glow_b: alpha(accent_c, 34),
                glow_c: Color32::from_rgba_unmultiplied(0x63, 0x66, 0xf1, 40),
                bg_top: Color32::from_rgb(0x0a, 0x0e, 0x1e),
                bg_mid: Color32::from_rgb(0x07, 0x0a, 0x15),
                bg_bottom: Color32::from_rgb(0x05, 0x07, 0x0f),
                scroll_thumb: Color32::from_rgba_unmultiplied(255, 255, 255, 50),
                snow: mix(accent_a, Color32::WHITE, 0.55),
                ring_px: 4.5,
                glass_on: false,
                tint_radial: 0.07,
                tint_dark_top: 0.07,
                tint_dark_bottom: 0.045,
            }
        } else {
            Self {
                dark,
                accent,
                text: Color32::from_rgb(0x14, 0x1a, 0x33),
                muted: Color32::from_rgb(0x4c, 0x57, 0x78),
                dim: Color32::from_rgb(0x7c, 0x87, 0xa6),
                glass: Color32::from_rgba_unmultiplied(255, 255, 255, 226),
                glass_strong: Color32::from_rgba_unmultiplied(255, 255, 255, 240),
                glass_low: Color32::from_rgba_unmultiplied(255, 255, 255, 120),
                glass_hi: Color32::from_rgba_unmultiplied(255, 255, 255, 200),
                border: Color32::from_rgba_unmultiplied(20, 28, 60, 30),
                border_strong: Color32::from_rgba_unmultiplied(20, 28, 60, 52),
                shadow: Color32::from_rgba_unmultiplied(30, 42, 96, 44),
                inset_hi: Color32::from_rgba_unmultiplied(255, 255, 255, 220),
                inset_lo: Color32::from_rgba_unmultiplied(20, 28, 60, 18),
                accent_a,
                accent_b,
                accent_c,
                accent_ink: mix(accent_b, Color32::from_rgb(0x10, 0x14, 0x2c), 0.30),
                accent_soft: alpha(accent_b, 36),
                accent_soft_hi: alpha(accent_b, 66),
                ok: Color32::from_rgb(0x0f, 0x9f, 0x6e),
                warn: Color32::from_rgb(0xc2, 0x7d, 0x08),
                err: Color32::from_rgb(0xd6, 0x3b, 0x52),
                preview_bg: Color32::from_rgb(0xdd, 0xe3, 0xf5),
                btn_fill: Color32::from_rgba_unmultiplied(255, 255, 255, 150),
                btn_fill_hover: Color32::from_rgba_unmultiplied(255, 255, 255, 220),
                btn_ghost_hover: Color32::from_rgba_unmultiplied(20, 28, 60, 16),
                close_hover: Color32::from_rgba_unmultiplied(0xd6, 0x3b, 0x52, 42),
                glow_a: alpha(accent_b, 34),
                glow_b: alpha(accent_c, 26),
                glow_c: Color32::from_rgba_unmultiplied(0x63, 0x66, 0xf1, 24),
                bg_top: Color32::from_rgb(0xf7, 0xf8, 0xff),
                bg_mid: Color32::from_rgb(0xee, 0xf1, 0xfc),
                bg_bottom: Color32::from_rgb(0xe5, 0xea, 0xfa),
                scroll_thumb: Color32::from_rgba_unmultiplied(20, 28, 60, 56),
                snow: accent_b,
                ring_px: 4.5,
                glass_on: false,
                tint_radial: 0.07,
                tint_dark_top: 0.0,
                tint_dark_bottom: 0.0,
            }
        }
    }

    /// Применить рецепт WBSGlass (или вернуть плотный режим, если стекло выключено).
    ///
    /// Тёмное стекло — точно по `wbsglass.css` WBS Kit:
    ///   surface 62 → заливка 0.597/0.624, кромка 4.5 px, тинт 0.07;
    ///   окно прозрачное, рабочий стол виден сквозь вуаль 0.64–0.76.
    /// Светлое стекло — та же геометрия в молочных тонах.
    pub fn with_glass(mut self, g: &WbsGlass) -> Self {
        self.ring_px = g.ring_px();
        self.glass_on = g.on;
        self.tint_radial = g.tint_radial().clamp(0.0, 0.14);
        if self.dark {
            self.tint_dark_top = g.tint_dark_top().clamp(0.0, 0.14);
            self.tint_dark_bottom = g.tint_dark_bottom().clamp(0.0, 0.14);
        } else {
            self.tint_dark_top = 0.0;
            self.tint_dark_bottom = 0.0;
        }
        if !g.on {
            // Плотный режим: непрозрачный фон и плотные панели.
            if self.dark {
                self.bg_top = Color32::from_rgb(0x0a, 0x0e, 0x1e);
                self.bg_mid = Color32::from_rgb(0x07, 0x0a, 0x15);
                self.bg_bottom = Color32::from_rgb(0x05, 0x07, 0x0f);
                self.glass = Color32::from_rgba_unmultiplied(18, 24, 50, 200);
                self.glass_strong = Color32::from_rgba_unmultiplied(22, 30, 62, 232);
            } else {
                self.bg_top = Color32::from_rgb(0xf7, 0xf8, 0xff);
                self.bg_mid = Color32::from_rgb(0xee, 0xf1, 0xfc);
                self.bg_bottom = Color32::from_rgb(0xe5, 0xea, 0xfa);
                self.glass = Color32::from_rgba_unmultiplied(255, 255, 255, 226);
                self.glass_strong = Color32::from_rgba_unmultiplied(255, 255, 255, 240);
            }
            return self;
        }
        let a_top = g.surface_alpha_top();
        let a_bot = g.surface_alpha_bottom();
        let mid_a = ((a_top + a_bot) * 0.5).clamp(0.18, 0.94);
        if self.dark {
            // Вторичный текст на полупрозрачных панелях светлее (как в WBSGlass Kit).
            self.muted = Color32::from_rgb(0xb6, 0xc1, 0xde);
            self.dim = Color32::from_rgb(0x9a, 0xa6, 0xc6);
            // Панель: rgba(30,31,36) → rgba(22,23,28); берём средний тон (26,27,32).
            self.glass = Color32::from_rgba_unmultiplied(26, 27, 32, (mid_a * 255.0) as u8);
            self.glass_strong = Color32::from_rgba_unmultiplied(
                22,
                23,
                28,
                ((mid_a + 0.24).min(0.97) * 255.0) as u8,
            );
            // Вуаль окна: linear rgba(8,11,24,.64) → rgba(4,6,13,.76).
            self.bg_top = Color32::from_rgba_unmultiplied(8, 11, 24, 163);
            self.bg_mid = Color32::from_rgba_unmultiplied(6, 9, 19, 179);
            self.bg_bottom = Color32::from_rgba_unmultiplied(4, 6, 13, 194);
            self.border = Color32::from_rgba_unmultiplied(255, 255, 255, 41);
            self.border_strong = Color32::from_rgba_unmultiplied(255, 255, 255, 66);
            self.glass_low = Color32::from_rgba_unmultiplied(255, 255, 255, 14);
            self.glass_hi = Color32::from_rgba_unmultiplied(255, 255, 255, 28);
            self.inset_hi = Color32::from_rgba_unmultiplied(255, 255, 255, 41);
            self.inset_lo = Color32::from_rgba_unmultiplied(0, 0, 0, 76);
            self.btn_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 18);
            self.btn_fill_hover = Color32::from_rgba_unmultiplied(255, 255, 255, 36);
            self.btn_ghost_hover = Color32::from_rgba_unmultiplied(255, 255, 255, 22);
            self.close_hover = Color32::from_rgba_unmultiplied(0xfb, 0x71, 0x85, 64);
            self.accent_soft = alpha(self.accent_b, 40);
            self.accent_soft_hi = alpha(self.accent_b, 78);
            self.glow_a = alpha(self.accent_b, 34);
            self.glow_b = alpha(self.accent_c, 26);
            self.glow_c = Color32::from_rgba_unmultiplied(0x63, 0x66, 0xf1, 30);
            self.scroll_thumb = Color32::from_rgba_unmultiplied(255, 255, 255, 60);
            self.snow = mix(self.accent_a, Color32::WHITE, 0.55);
        } else {
            // Светлое стекло: та же геометрия, молочная заливка и тёмный текст.
            let a_t = 0.42 + g.surface.min(100) as f32 * 0.0042;
            let a_b = 0.46 + g.surface.min(100) as f32 * 0.0042;
            let mid = ((a_t + a_b) * 0.5).clamp(0.3, 0.95);
            self.text = Color32::from_rgb(0x12, 0x18, 0x30);
            self.muted = Color32::from_rgb(0x3f, 0x4a, 0x6b);
            self.dim = Color32::from_rgb(0x5c, 0x67, 0x87);
            self.glass = Color32::from_rgba_unmultiplied(255, 255, 255, (mid * 255.0) as u8);
            self.glass_strong = Color32::from_rgba_unmultiplied(
                255,
                255,
                255,
                ((mid + 0.2).min(0.97) * 255.0) as u8,
            );
            self.bg_top = Color32::from_rgba_unmultiplied(244, 247, 255, 186);
            self.bg_mid = Color32::from_rgba_unmultiplied(238, 242, 254, 200);
            self.bg_bottom = Color32::from_rgba_unmultiplied(229, 235, 250, 214);
            self.border = Color32::from_rgba_unmultiplied(255, 255, 255, 190);
            self.border_strong = Color32::from_rgba_unmultiplied(255, 255, 255, 235);
            self.glass_low = Color32::from_rgba_unmultiplied(255, 255, 255, 110);
            self.glass_hi = Color32::from_rgba_unmultiplied(255, 255, 255, 190);
            self.inset_hi = Color32::from_rgba_unmultiplied(255, 255, 255, 235);
            self.inset_lo = Color32::from_rgba_unmultiplied(20, 28, 60, 24);
            self.btn_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 150);
            self.btn_fill_hover = Color32::from_rgba_unmultiplied(255, 255, 255, 225);
            self.btn_ghost_hover = Color32::from_rgba_unmultiplied(20, 28, 60, 16);
            self.close_hover = Color32::from_rgba_unmultiplied(0xd6, 0x3b, 0x52, 42);
            self.accent_soft = alpha(self.accent_b, 32);
            self.accent_soft_hi = alpha(self.accent_b, 62);
            self.glow_a = alpha(self.accent_b, 30);
            self.glow_b = alpha(self.accent_c, 26);
            self.glow_c = Color32::from_rgba_unmultiplied(0x63, 0x66, 0xf1, 22);
            self.scroll_thumb = Color32::from_rgba_unmultiplied(20, 28, 60, 70);
            self.snow = alpha(self.accent_b, 150);
        }
        self
    }
}

/// Текст на цветной primary-кнопке: тёмный для светлых акцентов, белый для тёмных.
pub fn on_primary(accent: Accent) -> Color32 {
    match accent {
        Accent::Amber | Accent::Pistachio | Accent::Ice | Accent::Coral => {
            Color32::from_rgb(0x12, 0x16, 0x2a)
        }
        _ => Color32::from_rgb(0xff, 0xff, 0xff),
    }
}

/// Встроенный шрифт ANS-Regular ставим первым для текста и моноширинного.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let data = FontData::from_static(include_bytes!("../../assets/ANS-Regular.otf"));
    fonts.font_data.insert("ANS".to_owned(), Arc::new(data));
    for fam in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(fam)
            .or_default()
            .insert(0, "ANS".to_owned());
    }
    ctx.set_fonts(fonts);
}

/// Применить палитру к глобальным стилям egui: прозрачные панели, без лишних рамок,
/// короткие анимации ≤120 мс.
pub fn apply(ctx: &egui::Context, pal: &Palette) {
    let mut visuals = if pal.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = pal.glass_strong;
    visuals.extreme_bg_color = pal.preview_bg;
    visuals.override_text_color = Some(pal.text);
    visuals.selection.bg_fill = pal.accent_soft_hi;
    visuals.selection.stroke = egui::Stroke::new(1.0, pal.text);
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, pal.border);
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, pal.border);
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, pal.accent_b);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, pal.accent_b);
    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        style.animation_time = 0.12;
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.interact_size = egui::vec2(36.0, 32.0);
        style.spacing.scroll.bar_width = 8.0;
        style.spacing.scroll.floating = false;
        style.spacing.scroll.bar_inner_margin = 2.0;
        style.spacing.scroll.bar_outer_margin = 2.0;
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_have_contrasting_text() {
        for dark in [true, false] {
            for on in [true, false] {
                let p = Palette::new(dark, Accent::Amethyst).with_glass(&WbsGlass {
                    on,
                    ..Default::default()
                });
                assert_eq!(p.dark, dark);
                assert_ne!(p.text, p.bg_top);
                assert!(p.glass.a() > 0);
                assert_eq!(p.glass_on, on);
            }
        }
    }

    #[test]
    fn wbsglass_recipe_matches_kit() {
        let g = WbsGlass::default();
        // 62 × 0.0056 + 0.25 = 0.5972; 62 × 0.0062 + 0.24 = 0.6244.
        assert!((g.surface_alpha_top() - 0.5972).abs() < 1e-3);
        assert!((g.surface_alpha_bottom() - 0.6244).abs() < 1e-3);
        // 0.8 + 67 × 0.055 = 4.485 px.
        assert!((g.ring_px() - 4.485).abs() < 1e-3);
        // 50 × 0.0014 = 0.07.
        assert!((g.tint_radial() - 0.07).abs() < 1e-4);
        let p = Palette::new(true, Accent::Amethyst).with_glass(&g);
        // Вуаль 0.64–0.76: окно остаётся прозрачным.
        let a = p.bg_bottom.a() as f32 / 255.0;
        assert!((a - 0.76).abs() < 0.02, "{a}");
        let top = p.bg_top.a() as f32 / 255.0;
        assert!((top - 0.64).abs() < 0.02, "{top}");
        assert!(
            p.glass.a() < 200 && p.glass.a() > 120,
            "заливка панели {}",
            p.glass.a()
        );
    }

    #[test]
    fn mix_endpoints() {
        let a = Color32::from_rgb(0, 0, 0);
        let b = Color32::from_rgb(100, 200, 50);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 0.5), Color32::from_rgb(50, 100, 25));
    }

    #[test]
    fn alpha_keeps_rgb_of_translucent_colors() {
        let c = Color32::from_rgba_unmultiplied(255, 255, 255, 150);
        let d = alpha(c, 60);
        assert_eq!(d.to_srgba_unmultiplied(), [255, 255, 255, 60]);
        let dark = Color32::from_rgba_unmultiplied(18, 24, 50, 117);
        let got = alpha(dark, 200).to_srgba_unmultiplied();
        assert_eq!(got[3], 200);
        for (a, b) in got.iter().zip([18u8, 24, 50]) {
            assert!((*a as i32 - b as i32).abs() <= 2, "{got:?}");
        }
    }

    #[test]
    fn on_primary_is_readable_for_every_accent() {
        for a in Accent::ALL {
            let bg = Color32::from_rgb(a.colors().1[0], a.colors().1[1], a.colors().1[2]);
            let fg = on_primary(a);
            let lum =
                |c: Color32| 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32;
            assert!((lum(bg) - lum(fg)).abs() > 70.0, "{a:?}");
        }
    }
}
