use macroquad::prelude::*;

use crate::map::DefaultMapSpec;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medal {
    Bronze,
    Silver,
    Gold,
}

impl Medal {
    pub fn earned(spec: &DefaultMapSpec, time: f32) -> Option<Self> {
        if time <= spec.gold_time {
            Some(Self::Gold)
        } else if time <= spec.silver_time {
            Some(Self::Silver)
        } else if time <= spec.bronze_time {
            Some(Self::Bronze)
        } else {
            None
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Gold => "GOLD MEDAL",
            Self::Silver => "SILVER MEDAL",
            Self::Bronze => "BRONZE MEDAL",
        }
    }

    pub fn color(self) -> Color {
        match self {
            Self::Gold => color_u8!(255, 207, 56, 255),
            Self::Silver => color_u8!(208, 229, 250, 255),
            Self::Bronze => color_u8!(244, 143, 77, 255),
        }
    }

    pub fn draw(self, center: Vec2, radius: f32) {
        let metal = self.color();
        let shadow = Color::new(metal.r * 0.52, metal.g * 0.46, metal.b * 0.4, 1.);
        let point = |x, y| center + vec2(x, y) * radius;
        for side in [-1., 1.] {
            let a = point(0., 0.45);
            let b = point(0.7 * side, 0.35);
            let c = point(1.05 * side, 1.65);
            let d = point(0.37 * side, 1.78);
            draw_triangle(a, b, c, shadow);
            draw_triangle(a, c, d, metal);
        }
        for (size, tint) in [(1.08, BLACK), (1., shadow), (0.91, metal), (0.74, shadow)] {
            draw_poly(center.x, center.y, 12, radius * size, 15., tint);
        }
        let star = |i: usize| {
            let angle = (i as f32 - 2.5) * std::f32::consts::PI / 5.;
            center
                + Vec2::from_angle(angle) * radius * if i.is_multiple_of(2) { 0.65 } else { 0.31 }
        };
        for i in 0..10 {
            draw_triangle(
                center,
                star(i),
                star(i + 1),
                if i % 2 == 0 { WHITE } else { metal },
            );
        }
    }

    pub fn reveal(self, center: Vec2, age: f32, radius: f32) {
        let t = (age / 0.55).clamp(0., 1.);
        let scale = 1. - (1. - t).powi(3) + 0.16 * (t * std::f32::consts::PI).sin();
        for i in 0..24 {
            let angle = i as f32 * std::f32::consts::TAU / 24.;
            let direction = Vec2::from_angle(angle);
            let shimmer = (age * 3. + angle * 5.).sin();
            let start = center + direction * radius * scale;
            let end = center + direction * radius * scale * (1.65 + 0.25 * shimmer);
            draw_line(
                start.x,
                start.y,
                end.x,
                end.y,
                2.,
                self.color().with_alpha(0.42 + shimmer * 0.2),
            );
        }
        self.draw(center, radius * scale);
    }
}

pub fn padlock(center: Vec2, size: f32, open: bool, tint: Color) {
    let p = |x, y| center + vec2(x, y) * size;
    let mut prev = p(-0.52, 0.);
    for i in 0..=12 {
        let angle = std::f32::consts::PI * i as f32 / 12.;
        let next = p(
            -0.52 * angle.cos(),
            -0.42 - 0.52 * angle.sin() - if open { 0.3 } else { 0. },
        );
        draw_line(prev.x, prev.y, next.x, next.y, size * 0.22, tint);
        prev = next;
    }
    if !open {
        draw_line(prev.x, prev.y, prev.x, center.y, size * 0.22, tint);
    }
    draw_rectangle(
        center.x - 0.8 * size,
        center.y - 0.12 * size,
        1.6 * size,
        size,
        tint,
    );
    draw_circle(center.x, center.y + 0.26 * size, size * 0.16, BLACK);
    draw_rectangle(
        center.x - 0.08 * size,
        center.y + 0.26 * size,
        0.16 * size,
        0.37 * size,
        BLACK,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::DEFAULT_MAPS;

    #[test]
    fn medals_include_exact_target_times() {
        for spec in &DEFAULT_MAPS {
            assert_eq!(Medal::earned(spec, spec.gold_time), Some(Medal::Gold));
            assert_eq!(Medal::earned(spec, spec.silver_time), Some(Medal::Silver));
            assert_eq!(Medal::earned(spec, spec.bronze_time), Some(Medal::Bronze));
            assert_eq!(Medal::earned(spec, spec.bronze_time + 0.01), None);
        }
    }
}
