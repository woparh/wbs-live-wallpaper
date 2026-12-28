//! Чистая математика раскладки видео на экране.
//!
//! Возвращаемые множители `(scale_x, scale_y)` применяются к UV полноэкранного
//! квада как `uv' = (uv - 0.5) * scale + 0.5`. Значения ≤ 1.0 означают, что
//! используется только часть текстуры (обрезка в режиме cover) либо что часть
//! экрана выходит за пределы [0, 1] и закрашивается чёрным (contain).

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
        (tex_aspect / screen_aspect, 1.0)
    } else {
        // Экран выше видео: видео ниже экрана, сверху и снизу чёрные поля.
        (1.0, screen_aspect / tex_aspect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx(a: f32, b: f32) {
        assert!((a - b).abs() < 1e-5, "{a} != {b}");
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
    }

    #[test]
    fn cover_ultrawide_video_on_wide_screen() {
        let (sx, sy) = cover_uv(21.0 / 9.0, 16.0 / 9.0);
        approx(sx, (16.0 / 9.0) / (21.0 / 9.0));
        approx(sy, 1.0);
    }

    #[test]
    fn contain_four_by_three_on_sixteen_by_nine() {
        let (sx, sy) = contain_uv(4.0 / 3.0, 16.0 / 9.0);
        approx(sx, 0.75);
        approx(sy, 1.0);
    }

    #[test]
    fn contain_tall_video_on_wide_screen() {
        let (sx, sy) = contain_uv(9.0 / 16.0, 16.0 / 9.0);
        approx(sx, (9.0 / 16.0) / (16.0 / 9.0));
        approx(sy, 1.0);
    }

    #[test]
    fn zero_or_negative_aspect_is_safe() {
        assert_eq!(cover_uv(0.0, 1.77), (1.0, 1.0));
        assert_eq!(contain_uv(1.33, -1.0), (1.0, 1.0));
    }
}
