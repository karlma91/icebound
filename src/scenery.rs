use macroquad::prelude::*;
use std::cell::OnceCell;

use crate::map::{TRACK_WIDTH, TileKind};

pub const AMBER: Color = color_u8!(255, 182, 35, 255);
pub const MINT: Color = color_u8!(52, 255, 178, 255);
pub const STEEL: Color = color_u8!(17, 39, 66, 255);
pub const CYAN: Color = color_u8!(48, 222, 255, 255);

pub fn skyline(eye: Vec3, night: bool) {
    let sky = if night {
        color_u8!(9, 15, 63, 255)
    } else {
        color_u8!(23, 101, 190, 255)
    };
    let horizon = if night {
        color_u8!(108, 139, 210, 255)
    } else {
        color_u8!(255, 238, 211, 255)
    };
    let snow = if night {
        color_u8!(153, 198, 255, 255)
    } else {
        WHITE
    };
    let mut mesh = Mesh {
        vertices: Vec::with_capacity(1300),
        indices: Vec::with_capacity(1600),
        texture: None,
    };
    let mut face = |points: [Vec3; 3], colors: [Color; 3]| {
        let i = mesh.vertices.len() as u16;
        for (pos, color) in points.into_iter().zip(colors) {
            mesh.vertices
                .push(Vertex::new2(eye + pos, Vec2::ZERO, color));
        }
        mesh.indices.extend([i, i + 1, i + 2]);
    };
    for i in 0..48 {
        let radial = |n: i32| {
            let a = n as f32 * std::f32::consts::TAU / 48.;
            vec3(a.cos(), 0., a.sin())
        };
        let l = radial(i) * 950.;
        let r = radial(i + 1) * 950.;
        let up = Vec3::Y * 700.;
        face([l, r, l + up], [horizon, horizon, sky]);
        face([l + up, r, r + up], [sky, horizon, sky]);
        face([l + up, r + up, up], [sky; 3]);
        let peak = |n: i32| {
            let a = (n % 48) as f32;
            radial(n) * 640. + Vec3::Y * (135. + 62. * (a * 2.74).sin() + 32. * (a * 0.71).cos())
        };
        let a = peak(i);
        let b = peak(i + 1);
        let base = l * 0.6 - Vec3::Y * 26.;
        let end = r * 0.6 - Vec3::Y * 26.;
        let shade = if i % 2 == 0 {
            color_u8!(74, 111, 167, 255)
        } else {
            color_u8!(129, 166, 204, 255)
        };
        let p = a.lerp(base, 0.32);
        let q = b.lerp(end, 0.32);
        let spur = a.lerp(b, 0.4).lerp(base, 0.53);
        let ice = if a.y < b.y {
            snow
        } else {
            color_u8!(168, 206, 240, 255)
        };
        face([a, b, spur], [ice; 3]);
        face([a, p, spur], [ice; 3]);
        face([b, q, spur], [ice; 3]);
        face([p, base, spur], [shade, horizon, shade]);
        face([q, end, spur], [shade, horizon, shade]);
        face([base, end, spur], [horizon, horizon, shade]);
    }
    draw_mesh(&mesh);
    draw_sphere(
        eye + vec3(715., 294., -397.),
        47.,
        None,
        if night {
            WHITE
        } else {
            color_u8!(255, 248, 195, 255)
        },
    );
}

pub fn trackside(position: Vec3, seed: usize) {
    if seed.is_multiple_of(5) {
        draw_cube(position + Vec3::Y * 7., vec3(0.32, 14., 0.32), None, STEEL);
        draw_cube(position + Vec3::Y * 14., vec3(4., 2.1, 4.), None, STEEL);
        for y in [13.6, 14.4] {
            draw_cube(position + Vec3::Y * y, vec3(4.12, 0.55, 4.12), None, WHITE);
        }
    } else {
        let h = 9. + (seed % 9) as f32;
        draw_cube(position + Vec3::Y * 1.5, vec3(0.8, 3., 0.8), None, STEEL);
        for i in 0..3 {
            let base = position + Vec3::Y * h * (0.12 + i as f32 * 0.21);
            let radius = h * (0.29 - i as f32 * 0.05);
            for (offset, scale, color) in [
                (0., 1., color_u8!(20, 76, 93, 255)),
                (0.1, 0.86, color_u8!(220, 240, 255, 255)),
            ] {
                draw_cylinder_ex(
                    base + Vec3::Y * h * offset,
                    0.,
                    radius * scale,
                    h * 0.47,
                    None,
                    color,
                    DrawCylinderParams {
                        sides: 6,
                        ..Default::default()
                    },
                );
            }
        }
    }
}

thread_local! {
    static BOARDS: OnceCell<Vec<Texture2D>> = const { OnceCell::new() };
}

fn board(text: &str) -> Texture2D {
    let mut image = Image::gen_image_color(64, 9, STEEL);
    for (i, c) in text.chars().enumerate() {
        let rows = match c {
            'A' => [2, 5, 7, 5, 5],
            'C' => [7, 4, 4, 4, 7],
            'D' => [6, 5, 5, 5, 6],
            'E' => [7, 4, 6, 4, 7],
            'F' => [7, 4, 6, 4, 4],
            'G' => [7, 4, 5, 5, 7],
            'H' => [5, 5, 7, 5, 5],
            'I' => [7, 2, 2, 2, 7],
            'K' => [5, 5, 6, 5, 5],
            'L' => [4, 4, 4, 4, 7],
            'N' => [5, 7, 7, 7, 5],
            'O' => [7, 5, 5, 5, 7],
            'R' => [6, 5, 6, 5, 5],
            'S' => [7, 4, 7, 1, 7],
            'T' => [7, 2, 2, 2, 2],
            _ => [0; 5],
        };
        let x = (64 - text.len() * 5) / 2 + i * 5 + 1;
        for (y, row) in rows.iter().enumerate() {
            for col in 0..3 {
                if row & (4 >> col) != 0 {
                    image.set_pixel((x + col) as u32, y as u32 + 2, WHITE);
                }
            }
        }
    }
    let texture = Texture2D::from_image(&image);
    texture.set_filter(FilterMode::Nearest);
    texture
}

pub fn arch(center: Vec3, kind: TileKind, rotation: u8, cleared: bool, elapsed: f32) {
    let (label, color) = match (kind, cleared) {
        (TileKind::Checkpoint, false) => (0, AMBER),
        (TileKind::Checkpoint, true) => (1, MINT),
        (TileKind::Finish, false) => (2, color_u8!(255, 62, 103, 255)),
        (TileKind::Finish, true) => (3, MINT),
        _ => (4, CYAN),
    };
    let forward = if rotation.is_multiple_of(2) {
        Vec3::X
    } else {
        Vec3::Z
    };
    let right = forward.cross(Vec3::Y);
    let beam = |x, y, width, height, depth, tint| {
        draw_cube(
            center + right * x + Vec3::Y * y,
            right.abs() * width + Vec3::Y * height + forward * depth,
            None,
            tint,
        );
    };
    for sign in [-1., 1.] {
        let outer = (TRACK_WIDTH * 0.5 + 0.7) * sign;
        beam(outer, 4., 1.4, 8., 2., STEEL);
        beam(outer, 4., 0.63, 7.8, 2.16, color);
        beam(outer, 0.75, 1.4, 1.5, 2.5, STEEL);
        for n in 0..4 {
            let x = (TRACK_WIDTH * 0.5 - 0.45 - n as f32 * 0.85) * sign;
            let pulse = (elapsed * 2. - n as f32 * 0.2).rem_euclid(1.);
            beam(
                x,
                8.3,
                0.52,
                1.05,
                2.1,
                if pulse < 0.24 { WHITE } else { color },
            );
        }
    }
    let span = TRACK_WIDTH + 3.;
    beam(0., 8.3, span, 2.1, 2., STEEL);
    beam(0., 7.2, span, 0.24, 2.1, color);
    beam(0., 9.4, span, 0.24, 2.1, color);
    beam(0., 8.3, 12.6, 3.1, 2.3, color);
    BOARDS.with(|cache| {
        let signs = cache.get_or_init(|| {
            ["GATE", "CLEAR", "LOCKED", "FINISH", "START"]
                .map(board)
                .into()
        });
        for sign in [-1., 1.] {
            let top = center + Vec3::Y * 9.65 - (right * 6. + forward * 1.18) * sign;
            draw_affine_parallelogram(
                top,
                -Vec3::Y * 2.7,
                right * sign * 12.,
                Some(&signs[label]),
                WHITE,
            );
        }
    });
}
