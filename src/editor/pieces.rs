use crate::{
    map::{SkateMap, TileKind},
    tile_texture,
};
use macroquad::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Piece {
    Tile(TileKind),
    Sweep(u8),
    Straight(u8),
}
use Piece::*;
use TileKind::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    Turns,
    Straights,
}

pub(super) const STRAIGHTS: [Piece; 8] = [
    Tile(Road),
    Straight(2),
    Straight(3),
    Straight(5),
    Tile(Boost),
    Tile(Ramp),
    Tile(Bridge),
    Tile(Jump),
];

impl Piece {
    pub fn label(self) -> String {
        match self {
            Sweep(n) => format!("{n}x{n}  /  {} m", 40 * n as u16 - 20),
            Tile(Arc { span, col, row }) => {
                format!("{span}x{span}  /  Column {}  Row {}", col + 1, span - row)
            }
            Straight(n) => format!("{n}x  /  {} m", 40 * n as u16),
            Tile(k) => k.short_label().to_owned(),
        }
    }

    pub fn has_preview(self) -> bool {
        matches!(self, Sweep(_) | Straight(_) | Tile(Arc { .. }))
    }

    pub fn cells(
        self,
        rotation: u8,
        mirrored: bool,
        mut visit: impl FnMut(usize, usize, TileKind),
    ) {
        match self {
            Tile(kind) => visit(0, 0, kind),
            Straight(n) => {
                for i in 0..n as usize {
                    if rotation.is_multiple_of(2) {
                        visit(i, 0, Road)
                    } else {
                        visit(0, i, Road)
                    }
                }
            }
            Sweep(span) => {
                let end = span - 1;
                for col in 0..span {
                    for row in 0..span {
                        let kind = Arc { span, col, row };
                        if !kind.track_connections(0, false).contains(&true) {
                            continue;
                        }
                        let mut x = if mirrored { end - col } else { col };
                        let mut z = end - row;
                        for _ in 0..rotation % 4 {
                            (x, z) = (end - z, x);
                        }
                        visit(x as usize, z as usize, kind);
                    }
                }
            }
        }
    }

    pub fn fits(self, map: &SkateMap, x: usize, z: usize, rotation: u8) -> bool {
        let (w, h) = match self {
            Tile(_) => (1, 1),
            Sweep(n) => (n, n),
            Straight(n) if rotation.is_multiple_of(2) => (n, 1),
            Straight(n) => (1, n),
        };
        x + w as usize <= map.width && z + h as usize <= map.height
    }

    pub fn place(
        self,
        map: &mut SkateMap,
        x: usize,
        z: usize,
        rotation: u8,
        mirror: bool,
        gate: u8,
    ) -> Result<(), &'static str> {
        if !self.fits(map, x, z, rotation) {
            return Err("Piece extends outside the map");
        }
        if let Tile(kind) = self
            && !self.has_preview()
        {
            if kind == Start {
                for cell in &mut map.cells {
                    if cell.kind == Start {
                        cell.kind = Road;
                    }
                }
            }
            if kind == Checkpoint {
                map.set_checkpoint(x, z, gate);
            } else {
                map.set(x, z, kind);
            }
            map.auto_orient(x, z);
            if kind == Start {
                map.spawn_yaw =
                    map.cell(x, z).unwrap().rotation as f32 * std::f32::consts::FRAC_PI_2;
            }
        } else {
            self.cells(rotation, mirror, |dx, dz, kind| {
                map.set_rotated(x + dx, z + dz, kind, rotation);
                map.cell_mut(x + dx, z + dz).unwrap().mirrored = mirror && kind.is_turn();
            });
        }
        Ok(())
    }

    pub fn icon(self, center: Vec2, size: f32) {
        match self {
            Tile(k) => tile_texture::draw_tile_2d(
                k,
                0,
                false,
                center.x - size / 2.,
                center.y - size / 2.,
                size,
            ),
            Straight(n) => {
                let side = size / n as f32;
                for i in 0..n {
                    tile_texture::draw_tile_2d(
                        Road,
                        0,
                        false,
                        center.x - size / 2. + i as f32 * side,
                        center.y - side / 2.,
                        side,
                    );
                }
            }
            Sweep(n) => {
                let pivot = center + vec2(-0.5, 0.5) * size;
                let width = size / n as f32 * 0.5;
                for (w, color) in [(width + 3., BLUE), (width, SKYBLUE), (1., WHITE)] {
                    for i in 0..32 {
                        let point = |j: i32| {
                            pivot
                                + Vec2::from_angle(-(j as f32) * std::f32::consts::FRAC_PI_2 / 32.)
                                    * (size - width)
                        };
                        let (a, b) = (point(i), point(i + 1));
                        draw_line(a.x, a.y, b.x, b.y, w, color);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::TILE_SIZE;

    #[test]
    fn individual_segments_rebuild_the_same_sweep_in_every_orientation() {
        for span in 2..=5 {
            for rotation in 0..4 {
                for mirror in [false, true] {
                    let mut full = SkateMap::blank(7, 7, "sweep");
                    let mut parts = full.clone();
                    let sweep = Sweep(span);
                    sweep.place(&mut full, 1, 1, rotation, mirror, 0).unwrap();
                    sweep.cells(rotation, mirror, |x, z, kind| {
                        let piece = Tile(kind);
                        assert!(piece.has_preview());
                        assert!(piece.fits(&parts, 6, 6, rotation));
                        piece
                            .place(&mut parts, 1 + x, 1 + z, rotation, mirror, 0)
                            .unwrap();
                    });
                    assert_eq!(parts.cells, full.cells);
                }
            }
        }
    }

    #[test]
    fn sweep_radii_survive_rotation_flip_and_json() {
        for span in 2..=5 {
            for rotation in 0..4 {
                for mirror in [false, true] {
                    let mut map = SkateMap::blank(9, 9, "sweep");
                    Sweep(span)
                        .place(&mut map, 1, 1, rotation, mirror, 0)
                        .unwrap();
                    let map: SkateMap =
                        serde_json::from_slice(&serde_json::to_vec(&map).unwrap()).unwrap();
                    let n = span as f32;
                    for i in 0..=180 {
                        let a = (i as f32 + 0.5) / 181. * std::f32::consts::FRAC_PI_2;
                        for offset in [-0.27f32, -0.24, 0., 0.24, 0.27] {
                            let r = n - 0.5 + offset;
                            let (mut u, mut v) = (r * a.cos(), n - r * a.sin());
                            if mirror {
                                u = n - u;
                            }
                            for _ in 0..rotation {
                                (u, v) = (n - v, u);
                            }
                            let point = vec3(1. + u, 0., 1. + v) * TILE_SIZE;
                            assert_eq!(map.surface_at(point).is_track(), offset.abs() < 0.25);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn footprint_is_atomic_and_race_markers_are_required() {
        let mut map = SkateMap::blank(6, 6, "test");
        for piece in [Sweep(5), Straight(5)] {
            let before = map.cells.clone();
            assert!(piece.place(&mut map, 3, 3, 1, false, 0).is_err());
            assert_eq!(before, map.cells);
        }
        Straight(5).place(&mut map, 2, 0, 1, false, 0).unwrap();
        for z in 0..5 {
            assert_eq!(map.cell(2, z).unwrap().rotation, 1);
        }
        assert!(map.validate().is_err());
        Tile(Start).place(&mut map, 2, 0, 0, false, 0).unwrap();
        assert!(map.validate().is_err());
        Tile(Finish).place(&mut map, 2, 4, 0, false, 0).unwrap();
        Tile(Start).place(&mut map, 2, 1, 0, false, 0).unwrap();
        assert_eq!(map.cell(2, 0).unwrap().kind, Road);
        assert!(map.validate().is_ok());
        map.set(2, 1, Snow);
        assert!(map.validate().is_err());
    }
}
