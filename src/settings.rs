use icebound::storage as fs;
use macroquad::prelude::*;

use crate::text::{draw_text, measure_text};
use serde::{Deserialize, Serialize};

const PATH: &str = "icebound-settings.json";
const LABELS: [&str; 7] = [
    "Mouse sensitivity",
    "Invert vertical look",
    "Field of view",
    "Sound volume",
    "Show best ghost",
    "Show carve meter",
    "Fullscreen",
];

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub sensitivity: u16,
    pub invert: bool,
    pub fov: u16,
    pub volume: u16,
    pub ghost: bool,
    pub carve: bool,
    pub fullscreen: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            sensitivity: 100,
            invert: false,
            fov: 62,
            volume: 100,
            ghost: true,
            carve: true,
            fullscreen: false,
        }
    }
}

impl Settings {
    pub fn load() -> Result<Self, Box<dyn std::error::Error>> {
        let text = match fs::read_to_string(PATH) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let s: Self = serde_json::from_str(&text)?;
        if !(10..=300).contains(&s.sensitivity) || !(45..=105).contains(&s.fov) || s.volume > 100 {
            return Err("Setting outside supported range".into());
        }
        Ok(s)
    }

    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        fs::write(PATH, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    pub fn look(&self, (yaw, pitch): (f32, f32)) -> (f32, f32) {
        let scale = self.sensitivity as f32 / 100.;
        (
            yaw * scale,
            pitch * scale * if self.invert { -1. } else { 1. },
        )
    }

    fn change(&mut self, row: usize, sign: i16) {
        match row {
            0 => {
                self.sensitivity = self
                    .sensitivity
                    .saturating_add_signed(sign * 5)
                    .clamp(10, 300)
            }
            1 => self.invert = !self.invert,
            2 => self.fov = self.fov.saturating_add_signed(sign).clamp(45, 105),
            3 => self.volume = self.volume.saturating_add_signed(sign * 5).min(100),
            4 => self.ghost = !self.ghost,
            5 => self.carve = !self.carve,
            6 => self.fullscreen = !self.fullscreen,
            _ => unreachable!(),
        }
    }

    fn row(index: usize) -> Rect {
        let w = (screen_width() - 80.).clamp(300., 680.);
        let h = ((screen_height() - 240.) / 7.).clamp(32., 64.);
        Rect::new(
            (screen_width() - w) * 0.5,
            185. + h * index as f32,
            w,
            h - 5.,
        )
    }

    pub fn update(&mut self, selected: &mut usize) {
        if is_key_pressed(KeyCode::Up) {
            *selected = selected.saturating_sub(1);
        }
        if is_key_pressed(KeyCode::Down) {
            *selected = (*selected + 1).min(LABELS.len() - 1);
        }
        if is_key_pressed(KeyCode::Left) {
            self.change(*selected, -1);
        }
        if is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::Enter) {
            self.change(*selected, 1);
        }
        if is_key_pressed(KeyCode::R) {
            *self = Self::default();
        }
        if is_mouse_button_pressed(MouseButton::Left) {
            let mouse = Vec2::from(mouse_position());
            for i in 0..LABELS.len() {
                let r = Self::row(i);
                if r.contains(mouse) {
                    *selected = i;
                    let dx = r.x + r.w - mouse.x;
                    if dx < 48. {
                        self.change(i, 1);
                    } else if (152. ..200.).contains(&dx) {
                        self.change(i, -1);
                    } else if matches!(i, 1 | 4 | 5 | 6) {
                        self.change(i, 1);
                    }
                }
            }
        }
    }

    pub fn draw(&self, selected: usize) {
        let toggle = |on: bool| {
            if on {
                "ON".to_owned()
            } else {
                "OFF".to_owned()
            }
        };
        let values = [
            format!("{}%", self.sensitivity),
            toggle(self.invert),
            format!("{} deg", self.fov),
            format!("{}%", self.volume),
            toggle(self.ghost),
            toggle(self.carve),
            toggle(self.fullscreen),
        ];
        for (i, label) in LABELS.iter().enumerate() {
            let r = Self::row(i);
            let tint = if selected == i {
                crate::scenery::CYAN
            } else {
                LIGHTGRAY
            };
            draw_rectangle(r.x, r.y, r.w, r.h, crate::scenery::STEEL);
            draw_rectangle(r.x, r.y, 4., r.h, tint);
            let y = r.y + r.h * 0.5 + 7.;
            draw_text(label, r.x + 22., y, 22., tint);
            for (offset, text) in [(176., "-"), (100., values[i].as_str()), (24., "+")] {
                let x = r.x + r.w - offset;
                if offset != 100. {
                    draw_rectangle(x - 24., r.y, 48., r.h, Color::new(0., 0., 0., 0.38));
                }
                draw_text(
                    text,
                    x - measure_text(text, None, 21, 1.).width * 0.5,
                    y,
                    21.,
                    WHITE,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_roundtrip_and_adjust_both_look_axes() {
        let mut s = Settings::default();
        s.change(0, 1);
        s.change(1, 1);
        s.change(3, -1);
        assert_eq!(s.look((1., 2.)), (1.05, -2.1));
        assert_eq!(s.volume, 95);
        assert_eq!(
            serde_json::from_str::<Settings>(&serde_json::to_string(&s).unwrap()).unwrap(),
            s
        );
    }
}
