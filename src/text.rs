//! Text drawing with one global size multiplier. Modules import these in place of
//! macroquad's functions so every label, measurement and centering scales together.

use macroquad::prelude::{Color, Font, TextDimensions};

/// Multiplies every font size in the game.
pub const FONT_SCALE: f32 = 1.15;

pub fn draw_text(
    text: impl AsRef<str>,
    x: f32,
    y: f32,
    font_size: f32,
    color: Color,
) -> TextDimensions {
    macroquad::text::draw_text(text, x, y, font_size * FONT_SCALE, color)
}

pub fn measure_text(
    text: impl AsRef<str>,
    font: Option<&Font>,
    font_size: u16,
    font_scale: f32,
) -> TextDimensions {
    let size = (font_size as f32 * FONT_SCALE).round() as u16;
    macroquad::text::measure_text(text, font, size, font_scale)
}
