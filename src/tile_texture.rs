use macroquad::prelude::*;
use std::{cell::RefCell, collections::HashMap};

use crate::map::{TILE_SIZE, TRACK_WIDTH, TileKind};

const SIZE: u16 = 384;
const HALF: f32 = TRACK_WIDTH / TILE_SIZE * 0.5;
thread_local! {
    static TILES: RefCell<HashMap<TileKind, (Texture2D, Option<Texture2D>)>> = RefCell::default();
    static TURN_ICONS: RefCell<HashMap<TileKind, Texture2D>> = RefCell::default();
}

// Opening the picker shouldn't allocate every full-resolution racing texture.
pub fn draw_turn_thumbnail(kind: TileKind, rect: Rect) {
    TURN_ICONS.with(|cache| {
        let mut icons = cache.borrow_mut();
        let icon = icons
            .entry(kind)
            .or_insert_with(|| Texture2D::from_image(&generate(kind, 64)));
        draw_texture_ex(
            icon,
            rect.x,
            rect.y,
            WHITE,
            DrawTextureParams {
                dest_size: Some(rect.size()),
                ..Default::default()
            },
        );
    });
}

fn with_texture(kind: TileKind, raised: bool, draw: impl FnOnce(&Texture2D)) {
    TILES.with(|cache| {
        let mut textures = cache.borrow_mut();
        let (tile, deck) = textures.entry(kind).or_insert_with(|| {
            let image = generate(kind, SIZE);
            let deck = (kind.heights().1 > 0.).then(|| {
                let s = SIZE as f32;
                Texture2D::from_image(&image.sub_image(Rect::new(
                    0.,
                    s * (0.5 - HALF),
                    s,
                    2. * s * HALF,
                )))
            });
            (Texture2D::from_image(&image), deck)
        });
        draw(if raised {
            deck.as_ref().expect("raised tile texture")
        } else {
            tile
        });
    });
}

pub fn draw_tile_2d(kind: TileKind, rotation: u8, mirrored: bool, x: f32, y: f32, size: f32) {
    with_texture(kind, false, |texture| {
        draw_texture_ex(
            texture,
            x,
            y,
            WHITE,
            DrawTextureParams {
                dest_size: Some(Vec2::splat(size)),
                rotation: (rotation % 4) as f32 * std::f32::consts::FRAC_PI_2,
                flip_x: mirrored && kind.is_turn(),
                ..Default::default()
            },
        )
    });
}

pub fn draw_tile_3d(center: Vec3, kind: TileKind, rotation: u8, mirrored: bool, tint: Color) {
    let mut u = crate::map::tile_forward(rotation) * TILE_SIZE;
    let mut v = u.cross(Vec3::Y);
    if mirrored && kind.is_turn() {
        u = -u;
    }
    let (low, high) = kind.heights();
    if high > 0. {
        let below = if kind == TileKind::Bridge {
            TileKind::Road
        } else {
            TileKind::Snow
        };
        draw_tile_3d(center, below, rotation.wrapping_add(1), false, tint);
        v *= TRACK_WIDTH / TILE_SIZE;
        let side = u + Vec3::Y * (high - low);
        for sign in [-1., 1.] {
            let edge = center - u * 0.5 + v * 0.498 * sign + Vec3::Y * low;
            draw_affine_parallelogram(edge, -Vec3::Y * 0.6, side, None, crate::scenery::STEEL);
            draw_affine_parallelogram(edge, Vec3::Y * 0.16, side, None, crate::scenery::CYAN);
        }
        if kind == TileKind::Bridge {
            draw_affine_parallelogram(
                center - (u + v) * 0.5 + Vec3::Y * (low - 0.55),
                v,
                u,
                None,
                crate::scenery::STEEL,
            );
        }
    }
    with_texture(kind, high > 0., |texture| {
        draw_affine_parallelogram(
            center - (u + v) * 0.5 + Vec3::Y * low,
            v,
            u + Vec3::Y * (high - low),
            Some(texture),
            tint,
        );
    });
}

fn mix(a: Color, b: Color, amount: f32) -> Color {
    let t = amount.clamp(0., 1.);
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        1.,
    )
}

fn fleck(x: u32, y: u32) -> f32 {
    let mut n = x.wrapping_mul(0x9e3779b9) ^ y.wrapping_mul(0x85ebca6b);
    n = (n ^ (n >> 16)).wrapping_mul(0x7feb352d);
    (n ^ (n >> 15)) as f32 / u32::MAX as f32 - 0.5
}

// Periodic grain keeps the long ice lanes free of square tile seams.
fn frost(u: f32, v: f32, scale: u32) -> f32 {
    let p = vec2(u, v) * scale as f32;
    let x = p.x as u32 % scale;
    let y = p.y as u32 % scale;
    let x1 = (x + 1) % scale;
    let y1 = (y + 1) % scale;
    let f = p.fract();
    let w = f * f * (Vec2::splat(3.) - 2. * f);
    let row = |j| fleck(x, j) * (1. - w.x) + fleck(x1, j) * w.x;
    row(y) * (1. - w.y) + row(y1) * w.y
}

fn ice(t: f32, across: f32, grain: f32) -> Color {
    let v = across + 0.5;
    let d = across.abs() / HALF;
    let haze = frost(t, v, 7) * 0.26 + frost(t, v, 24) * 0.14 + frost(t, v, 92) * 0.08;
    let sweep = std::f32::consts::TAU * t;
    let gleam = (1. - (across * 9. + 0.8 * sweep.sin()).abs()).max(0.);
    let light = 0.58 - 0.42 * d * d + haze + 0.26 * gleam * gleam + grain * 0.055;
    let base = mix(
        color_u8!(31, 113, 182, 255),
        color_u8!(197, 247, 255, 255),
        light,
    );
    let edge = ((d - 0.63) * 5.).clamp(0., 1.);
    mix(base, WHITE, edge * (0.35 + grain * 0.34))
}

fn skate_marks(image: &mut Image, kind: TileKind) {
    let size = SIZE as usize;
    let pixels = image.get_image_data_mut();
    let repeats = match kind {
        TileKind::Arc { span, .. } => span as u32 * 2 - 1,
        _ => 1,
    };
    for i in 0..180 * repeats {
        let start = fleck(i, 1) + 0.5;
        let across = fleck(i, 2) * 0.39;
        let length = 0.045 + (fleck(i, 3) + 0.5) * 0.44;
        let slope = fleck(i, 4) * 0.36;
        let curve = fleck(i, 5) * 0.6;
        let steps = (length * SIZE as f32) as usize;
        for j in 0..steps {
            let f = j as f32 / steps as f32;
            let t = (start + f * length / repeats as f32).fract();
            let d = across + length * f * (slope + curve * (f - 1.));
            if d.abs() > HALF - 0.061 {
                continue;
            }
            let uv = if let TileKind::Arc { span, col, row } = kind {
                let (sin, cos) = (t * std::f32::consts::FRAC_PI_2).sin_cos();
                let radius = span as f32 - 0.5 + d;
                vec2(radius * cos - col as f32, 1. + row as f32 - radius * sin)
            } else if let Some(control) = kind.turn_control() {
                let a = t * std::f32::consts::FRAC_PI_2;
                let (sin, cos) = a.sin_cos();
                let r = 0.5 + d - (1. - control) * 0.14 * (2. * sin * cos).powi(2);
                vec2(r * cos, 1. - r * sin)
            } else {
                vec2(t, 0.5 + d)
            };
            let p = uv * SIZE as f32;
            if p.min_element() < 0. || p.x >= SIZE as f32 - 1. || p.y >= SIZE as f32 {
                continue;
            }
            let index = p.y as usize * size + p.x as usize;
            let fade = (1. - (2. * f - 1.).abs()) * 0.42;
            for (k, pixel) in pixels[index..index + 2].iter_mut().enumerate() {
                let target = if k == 0 {
                    WHITE
                } else {
                    color_u8!(37, 119, 167, 255)
                };
                *pixel = mix(Color::from(*pixel), target, fade).into();
            }
        }
    }
}

fn generate(kind: TileKind, size: u16) -> Image {
    let mut image = Image::gen_image_color(size, size, WHITE);
    let accent = match kind {
        TileKind::Checkpoint => color_u8!(255, 177, 31, 255),
        TileKind::Finish => color_u8!(255, 58, 99, 255),
        TileKind::Start => color_u8!(50, 250, 161, 255),
        TileKind::Ramp | TileKind::Bridge => color_u8!(175, 125, 255, 255),
        TileKind::Jump => color_u8!(255, 102, 69, 255),
        _ => color_u8!(18, 215, 255, 255),
    };
    let ink = color_u8!(10, 32, 65, 255);
    let blue = color_u8!(22, 80, 162, 255);
    for y in 0..size {
        for x in 0..size {
            let grain = fleck(x.into(), y.into());
            let u = (x as f32 + 0.5) / size as f32;
            let v = (y as f32 + 0.5) / size as f32;
            let signed = kind.lane_offset(u, v);
            let d = signed.abs();
            let rim = HALF - d;
            let t = if let TileKind::Arc { span, col, row } = kind {
                (row as f32 + 1. - v).atan2(col as f32 + u) / std::f32::consts::FRAC_PI_2
                    * (2. * span as f32 - 1.)
            } else if kind.is_turn() {
                (1. - v).atan2(u) / std::f32::consts::FRAC_PI_2
            } else {
                u
            };
            let mut color = if !kind.is_track() || rim < 0. {
                let snow = mix(
                    color_u8!(182, 209, 233, 255),
                    WHITE,
                    0.65 + frost(u, v, 8) * 0.28 + frost(u, v, 40) * 0.17 + grain * 0.12,
                );
                if kind.is_track() {
                    mix(snow, blue, 0.36 * (1. + rim * 15.).max(0.).powi(3))
                } else {
                    snow
                }
            } else if rim < 0.007 || (0.034..0.041).contains(&rim) {
                ink
            } else if rim < 0.034 {
                let phase = ((t + rim * 0.7) * 10.).fract();
                if phase < 0.48 {
                    WHITE
                } else if phase < 0.6 {
                    accent
                } else {
                    blue
                }
            } else if rim < 0.049 {
                accent
            } else if rim < 0.054 {
                WHITE
            } else {
                let mut surface = ice(t, signed, grain);
                if (0.067..0.071).contains(&rim) {
                    surface = mix(surface, blue, 0.62);
                } else if d < 0.004 && (t * 5.).fract() < 0.41 {
                    surface = mix(surface, WHITE, 0.65);
                }
                if matches!(kind, TileKind::Boost | TileKind::Ramp | TileKind::Jump) && d < 0.154 {
                    let chevron = (u + 0.64 * d - 0.22) * 4.;
                    if (0.0..2.46).contains(&chevron) {
                        surface = match chevron.fract() {
                            p if p < 0.10 => ink,
                            p if p < 0.28 => accent,
                            p if p < 0.39 => WHITE,
                            p if p < 0.46 => ink,
                            _ => mix(surface, blue, 0.4),
                        };
                    }
                }
                surface
            };
            if rim >= 0.05
                && matches!(
                    kind,
                    TileKind::Start | TileKind::Checkpoint | TileKind::Finish
                )
            {
                let line = (u - 0.5).abs();
                if line < 0.036 && kind == TileKind::Finish {
                    color = if (x / 9 + y / 9) % 2 == 0 { WHITE } else { ink };
                } else if line < 0.045 {
                    color = if line < 0.01 {
                        WHITE
                    } else if line < 0.032 {
                        accent
                    } else {
                        ink
                    };
                } else if line < 0.20 {
                    color = mix(color, accent, 0.36 * (1. - line * 5.) * (0.8 + grain * 0.4));
                }
            }
            image.set_pixel(x.into(), y.into(), color);
        }
    }
    if kind.is_track() && size == SIZE {
        skate_marks(&mut image, kind);
    }
    image
}
