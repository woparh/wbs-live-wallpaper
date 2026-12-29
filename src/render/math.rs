//! Чистая математика раскладки видео на экране.
//!
//! Возвращаемые множители `(scale_x, scale_y)` применяются в шейдере к UV
//! полноэкранного квада как `uv' = (uv - 0.5) * scale + 0.5`. Всё, что вышло
//! за пределы [0, 1], закрашивается чёрным.
//!
//! Поэтому:
//! - `scale < 1` — используется только центральная часть текстуры (кадр
//!   увеличен и обрезан по краям: cover, «По центру» для кадра больше экрана);
//! - `scale > 1` — UV расходятся от центра за пределы кадра, вокруг остаётся
//!   чёрное поле (contain, «По центру» для кадра меньше экрана).

pub fn cover_uv(tex_aspect: f32, screen_aspect: f32) -> (f32, f32) {
    if tex_aspect <= 0.0 || screen_aspect <= 0.0 {
        return (1.0, 1.0);
    }
    if screen_aspect > tex_aspect {
        // Экран шире видео: заполняем по ширине, обрезаем верх и низ.
        (1.0, tex_aspect / screen_aspect)
    } else {
        // Экран уже видео: заполняем по высоте, обрезаем бока.
        (screen_aspect / tex_aspect, 1.0)
    }
}

pub fn contain_uv(tex_aspect: f32, screen_aspect: f32) -> (f32, f32) {
    if tex_aspect <= 0.0 || screen_aspect <= 0.0 {
        return (1.0, 1.0);
    }
    if screen_aspect > tex_aspect {
        // Экран шире видео: видео уже экрана, по бокам чёрные поля.
        (screen_aspect / tex_aspect, 1.0)
    } else {
        // Экран выше видео: видео ниже экрана, сверху и снизу чёрные поля.
        (1.0, tex_aspect / screen_aspect)
    }
}

/// Растянуть на весь экран: UV идут от 0 до 1 без поправки на пропорции.
pub fn stretch_uv() -> (f32, f32) {
    (1.0, 1.0)
}

/// По центру в натуральную величину (1 пиксель кадра = 1 пиксель экрана):
/// множитель UV = размер экрана / размер кадра. Кадр меньше экрана — вокруг
/// чёрное поле, кадр больше экрана — обрезается по центру.
pub fn center_uv(tex_w: u32, tex_h: u32, screen_w: u32, screen_h: u32) -> (f32, f32) {
    if tex_w == 0 || tex_h == 0 || screen_w == 0 || screen_h == 0 {
        return (1.0, 1.0);
    }
    (
        screen_w as f32 / tex_w as f32,
        screen_h as f32 / tex_h as f32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) {
        // Относительный допуск: f32 на масштабах 1920 даёт доли пикселя.
        assert!((a - b).abs() < 1e-4 * b.abs().max(1.0), "{a} != {b}");
    }

    /// Какая часть экрана занята кадром по оси: при scale > 1 — доля 1/scale,
    /// при scale < 1 — весь экран.
    fn visible(scale: f32) -> f32 {
        (1.0 / scale).min(1.0)
    }

    #[test]
    fn stretch_is_identity() {
        assert_eq!(stretch_uv(), (1.0, 1.0));
    }

    #[test]
    fn center_uses_native_pixels() {
        assert_eq!(center_uv(1920, 1080, 1920, 1080), (1.0, 1.0));
        // Кадр меньше экрана: поля вокруг, на экране ровно tex_w x tex_h пикселей.
        let (sx, sy) = center_uv(800, 600, 1920, 1080);
        approx(sx, 2.4);
        approx(sy, 1.8);
        approx(visible(sx) * 1920.0, 800.0);
        approx(visible(sy) * 1080.0, 600.0);
        // Кадр больше экрана: центральная часть 1:1.
        let (sx, sy) = center_uv(3840, 2160, 1920, 1080);
        approx(sx, 0.5);
        approx(sy, 0.5);
        assert_eq!(center_uv(0, 1080, 1920, 1080), (1.0, 1.0));
        assert_eq!(center_uv(800, 600, 0, 0), (1.0, 1.0));
    }

    #[test]
    fn same_aspect_is_identity() {
        let a = 16.0 / 9.0;
        assert_eq!(cover_uv(a, a), (1.0, 1.0));
        assert_eq!(contain_uv(a, a), (1.0, 1.0));
    }

    #[test]
    fn cover_four_by_three_on_sixteen_by_nine() {
        let (sx, sy) = cover_uv(4.0 / 3.0, 16.0 / 9.0);
        approx(sx, 1.0);
        approx(sy, 0.75);
        // Заполняет весь экран без чёрных полей.
        approx(visible(sx) * 1920.0, 1920.0);
        approx(visible(sy) * 1080.0, 1080.0);
        // Видимая часть кадра 800x600 — полная ширина и 75% высоты, т.е. 16:9.
        approx(800.0 / (0.75 * 600.0), 16.0 / 9.0);
    }

    #[test]
    fn cover_ultrawide_video_on_wide_screen() {
        let (sx, sy) = cover_uv(21.0 / 9.0, 16.0 / 9.0);
        approx(sx, (16.0 / 9.0) / (21.0 / 9.0));
        approx(sy, 1.0);
        // Заполняет экран, обрезая бока ультраширокого кадра.
        approx(visible(sx) * 1920.0, 1920.0);
        approx(visible(sy) * 1080.0, 1080.0);
    }

    #[test]
    fn contain_four_by_three_on_sixteen_by_nine() {
        let (sx, sy) = contain_uv(4.0 / 3.0, 16.0 / 9.0);
        approx(sx, (16.0 / 9.0) / (4.0 / 3.0));
        approx(sy, 1.0);
        // Кадр 1440x1080 по центру экрана 1920x1080, поля по 240 px.
        approx(visible(sx) * 1920.0, 1440.0);
        approx(visible(sy) * 1080.0, 1080.0);
        approx((visible(sx) * 1920.0) / (visible(sy) * 1080.0), 4.0 / 3.0);
    }

    #[test]
    fn contain_tall_video_on_wide_screen() {
        let (sx, sy) = contain_uv(9.0 / 16.0, 16.0 / 9.0);
        approx(sx, (16.0 / 9.0) / (9.0 / 16.0));
        approx(sy, 1.0);
        // Вертикальный кадр: ширина 1920 / sx, высота 1080 — пропорции 9:16.
        approx((visible(sx) * 1920.0) / (visible(sy) * 1080.0), 9.0 / 16.0);
    }

    #[test]
    fn contain_ultrawide_video_on_wide_screen() {
        let (sx, sy) = contain_uv(21.0 / 9.0, 16.0 / 9.0);
        approx(sx, 1.0);
        approx(sy, (21.0 / 9.0) / (16.0 / 9.0));
        // Поля сверху и снизу, кадр на всю ширину.
        approx(visible(sx) * 1920.0, 1920.0);
        approx(visible(sy) * 1080.0, 1080.0 / ((21.0 / 9.0) / (16.0 / 9.0)));
    }

    #[test]
    fn zero_or_negative_aspect_is_safe() {
        assert_eq!(cover_uv(0.0, 1.77), (1.0, 1.0));
        assert_eq!(contain_uv(1.33, -1.0), (1.0, 1.0));
    }
}
