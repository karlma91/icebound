use glam::Vec3;

use crate::map::{SkateMap, TRACK_WIDTH, TileKind};

#[derive(Debug, PartialEq)]
pub enum Crossing {
    Checkpoint(usize),
    Locked(usize),
    Finish,
}

#[derive(Default)]
pub struct Gates {
    pub total: usize,
    pub splits: Vec<(usize, f32)>,
    pub track: Vec<usize>,
}

impl Gates {
    pub fn new(map: &SkateMap) -> Self {
        let track = map
            .cells
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.kind.is_track().then_some(i))
            .collect();
        Self {
            total: map.checkpoint_count(),
            splits: Vec::new(),
            track,
        }
    }

    pub fn collected(&self, index: usize, time: f32) -> bool {
        self.splits.iter().any(|&(i, t)| i == index && t <= time)
    }

    pub fn open(&self, time: f32) -> bool {
        self.splits.len() == self.total && self.splits.last().is_none_or(|&(_, t)| t <= time)
    }

    pub fn advance(&mut self, map: &SkateMap, from: Vec3, to: Vec3, time: f32) -> Option<Crossing> {
        // At 1,000 km/h a tick covers <2.32 m; the opening ends 10 m inside the cell.
        let (x, z, cell) = map.cell_at_world(to)?;
        if !matches!(cell.kind, TileKind::Checkpoint | TileKind::Finish) {
            return None;
        }
        let center = SkateMap::tile_center(x, z);
        let normal = if cell.rotation.is_multiple_of(2) {
            Vec3::X
        } else {
            Vec3::Z
        };
        let a = (from - center).dot(normal);
        let b = (to - center).dot(normal);
        if !((a < 0.0 && b >= 0.0) || (a > 0.0 && b <= 0.0)) {
            return None;
        }
        let hit = from.lerp(to, a / (a - b));
        if hit.y + crate::map::PLAYER_EYE_HEIGHT > 6.75
            || (hit - center).dot(normal.cross(Vec3::Y)).abs() > TRACK_WIDTH * 0.5
        {
            return None;
        }
        if cell.kind == TileKind::Finish {
            return Some(if self.open(time) {
                Crossing::Finish
            } else {
                Crossing::Locked(self.total - self.splits.len())
            });
        }
        let index = z * map.width + x;
        if self.collected(index, time) {
            return None;
        }
        self.splits.push((index, time));
        Some(Crossing::Checkpoint(index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::DEFAULT_MAPS;

    #[test]
    fn crossing_requires_the_opening_not_the_tile() {
        let mut map = SkateMap::blank(5, 5, "line");
        map.set_rotated(2, 2, TileKind::Finish, 3);
        let mut gates = Gates::new(&map);
        let c = SkateMap::tile_center(2, 2);
        let step = Vec3::Z * 0.25;
        let outside = c + Vec3::X * (TRACK_WIDTH * 0.5 + 0.1);
        assert_eq!(
            gates.advance(&map, outside - step, outside + step, 1.),
            None
        );
        assert_eq!(gates.advance(&map, c - step * 2., c - step, 2.), None);
        assert_eq!(gates.advance(&map, c - Vec3::X, c + Vec3::X, 3.), None);
        assert_eq!(gates.advance(&map, c + step, c, 4.), Some(Crossing::Finish));
        assert_eq!(gates.advance(&map, c, c - step, 5.), None);
    }

    #[test]
    fn all_locations_required_in_any_order_even_with_duplicate_labels() {
        let mut map = SkateMap::blank(6, 4, "any");
        map.set_checkpoint(1, 1, 255);
        map.set_checkpoint(2, 1, 255);
        map.set(3, 1, TileKind::Finish);
        let mut gates = Gates::new(&map);
        let mut cross = |x, time| {
            let c = SkateMap::tile_center(x, 1);
            gates.advance(&map, c + Vec3::X * 0.2, c - Vec3::X * 0.2, time)
        };
        assert_eq!(cross(2, 1.), Some(Crossing::Checkpoint(8)));
        assert_eq!(cross(2, 2.), None);
        assert_eq!(cross(3, 3.), Some(Crossing::Locked(1)));
        assert_eq!(cross(1, 4.), Some(Crossing::Checkpoint(7)));
        assert_eq!(cross(3, 5.), Some(Crossing::Finish));
        assert!(!gates.open(3.9));
        assert!(gates.open(4.));
        assert!(!Gates::new(&map).open(5.));
    }

    #[test]
    fn every_default_map_has_its_gates_and_one_start_and_finish() {
        for i in 0..DEFAULT_MAPS.len() {
            let map = SkateMap::default_map(i);
            let gates = map
                .cells
                .iter()
                .filter(|cell| cell.kind == TileKind::Checkpoint)
                .count();
            assert!(gates >= 1, "{} has no gates", map.name);
            assert_eq!(
                map.cells
                    .iter()
                    .filter(|cell| cell.kind == TileKind::Start)
                    .count(),
                1,
                "{}",
                map.name
            );
            assert_eq!(
                map.cells
                    .iter()
                    .filter(|cell| cell.kind == TileKind::Finish)
                    .count(),
                1,
                "{}",
                map.name
            );
        }
    }
}
