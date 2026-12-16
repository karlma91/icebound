use crate::storage as fs;
use std::{collections::VecDeque, error::Error, path::Path};

use glam::{Vec2, Vec3, vec2, vec3};
#[cfg(feature = "desktop")]
use macroquad::prelude::Color;
use serde::{Deserialize, Serialize};

pub const TILE_SIZE: f32 = 40.0;
pub const TRACK_WIDTH: f32 = TILE_SIZE * 0.5;
pub const PLAYER_RADIUS: f32 = 0.42;
pub const PLAYER_EYE_HEIGHT: f32 = 1.55;
pub const MAP_VERSION: u8 = 6;
pub const BRIDGE_HEIGHT: f32 = 8.;
pub const JUMP_HEIGHT: f32 = 4.;

pub fn tile_forward(rotation: u8) -> Vec3 {
    [Vec3::X, Vec3::Z, -Vec3::X, -Vec3::Z][rotation as usize % 4]
}

#[derive(Clone, Copy, Debug)]
pub struct DefaultMapSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub gold_time: f32,
    pub silver_time: f32,
    pub bronze_time: f32,
    points: &'static [(usize, usize)],
}

macro_rules! course {
    ($id:literal, $name:literal, $desc:literal, $gold:literal, $silver:literal, $bronze:literal, $points:expr) => {
        DefaultMapSpec {
            id: concat!("summit-", $id),
            name: $name,
            description: $desc,
            gold_time: $gold as f32,
            silver_time: $silver as f32,
            bronze_time: $bronze as f32,
            points: &$points,
        }
    };
}

pub const DEFAULT_MAPS: [DefaultMapSpec; 25] = [
    course!(
        "01",
        "First Light",
        "Boost, hop the jump and glide over the causeway",
        12,
        17,
        27,
        [(2, 13), (16, 13)]
    ),
    course!(
        "02",
        "Turning Point",
        "Four corners, four carve angles, one clean line",
        27,
        39,
        59,
        [(4, 16), (13, 16), (13, 9), (8, 9), (8, 4), (12, 4)]
    ),
    course!(
        "03",
        "Glass River",
        "Thread the glass rails and cross beneath the bridge",
        31,
        45,
        68,
        [(3, 10), (14, 10), (14, 16), (8, 16), (8, 4), (12, 4)]
    ),
    course!(
        "04",
        "Over and Over",
        "Climb two overpasses and dive back through the grid",
        40,
        58,
        88,
        [(4, 6), (18, 6), (18, 16), (9, 16), (9, 2), (14, 2), (14, 11)]
    ),
    course!(
        "05",
        "Aurora Circuit",
        "The grand tour: three bridges, a jump and every turn",
        46,
        67,
        101,
        [(3, 18), (21, 18), (21, 7), (9, 7), (9, 21), (17, 21), (17, 13), (5, 13)]
    ),
    course!(
        "06",
        "Lift Off",
        "Ride up the coral ramp for airtime",
        22,
        32,
        47,
        [(3, 10), (13, 10), (13, 5), (10, 5)]
    ),
    course!(
        "07",
        "Snow Line",
        "Cut the inside of the square",
        23,
        34,
        50,
        [(3, 12), (11, 12), (11, 5), (6, 5), (6, 8)]
    ),
    course!(
        "08",
        "Viaduct",
        "Pass under the deck then climb over it",
        26,
        38,
        56,
        [(3, 9), (12, 9), (12, 5), (7, 5), (7, 13)]
    ),
    course!(
        "09",
        "Twin Bays",
        "Pick a line across the inlet",
        28,
        41,
        61,
        [(3, 5), (10, 5), (10, 10), (14, 10), (14, 3), (19, 3)]
    ),
    course!(
        "10",
        "Sundial",
        "Loop across your opening straight",
        30,
        44,
        66,
        [(3, 7), (15, 7), (15, 12), (9, 12), (9, 3), (5, 3)]
    ),
    course!(
        "11",
        "Ice Shelf",
        "Launch into the northern switchback",
        31,
        45,
        68,
        [(3, 12), (12, 12), (12, 9), (6, 9), (6, 5), (16, 5)]
    ),
    course!(
        "12",
        "Crosswind",
        "Cross the spine from the west",
        32,
        47,
        70,
        [(3, 13), (10, 13), (10, 4), (5, 4), (5, 8), (17, 8)]
    ),
    course!(
        "13",
        "Ribbon",
        "Three long linked sweeps",
        34,
        50,
        74,
        [
            (3, 14),
            (13, 14),
            (13, 10),
            (5, 10),
            (5, 6),
            (16, 6),
            (16, 3)
        ]
    ),
    course!(
        "14",
        "High Road",
        "Thread the lower road before the climb",
        36,
        53,
        79,
        [
            (3, 9),
            (16, 9),
            (16, 4),
            (7, 4),
            (7, 14),
            (12, 14),
            (12, 12)
        ]
    ),
    course!(
        "15",
        "Orbit",
        "Two overpasses on one return",
        38,
        56,
        84,
        [
            (3, 13),
            (9, 13),
            (9, 4),
            (15, 4),
            (15, 13),
            (20, 13),
            (20, 8),
            (4, 8)
        ]
    ),
    course!(
        "16",
        "Afterglow",
        "Descend the long split staircase",
        39,
        57,
        86,
        [
            (3, 4),
            (14, 4),
            (14, 8),
            (8, 8),
            (8, 12),
            (18, 12),
            (18, 16),
            (5, 16)
        ]
    ),
    course!(
        "17",
        "Sidewinder",
        "Switch back onto the high line",
        41,
        60,
        90,
        [
            (3, 10),
            (18, 10),
            (18, 4),
            (10, 4),
            (10, 15),
            (5, 15),
            (5, 13),
            (3, 13)
        ]
    ),
    course!(
        "18",
        "North Star",
        "A four-corner spiral with an escape",
        43,
        63,
        94,
        [
            (3, 16),
            (18, 16),
            (18, 4),
            (6, 4),
            (6, 12),
            (14, 12),
            (14, 8),
            (3, 8)
        ]
    ),
    course!(
        "19",
        "Dusk Relay",
        "Transfer between two elevated lanes",
        45,
        66,
        99,
        [
            (3, 9),
            (21, 9),
            (21, 4),
            (15, 4),
            (15, 15),
            (8, 15),
            (8, 5),
            (4, 5)
        ]
    ),
    course!(
        "20",
        "Sky Hook",
        "Take the high return across two straights",
        47,
        69,
        104,
        [
            (3, 16),
            (19, 16),
            (19, 11),
            (6, 11),
            (6, 6),
            (15, 6),
            (15, 20),
            (4, 20)
        ]
    ),
    course!(
        "21",
        "Turbine",
        "Chain two loops in opposing directions",
        49,
        72,
        108,
        [
            (3, 11),
            (23, 11),
            (23, 5),
            (15, 5),
            (15, 17),
            (8, 17),
            (8, 5),
            (4, 5),
            (4, 8)
        ]
    ),
    course!(
        "22",
        "Elevator",
        "A triple crossing with quick exits",
        51,
        75,
        113,
        [
            (3, 17),
            (8, 17),
            (8, 4),
            (14, 4),
            (14, 17),
            (20, 17),
            (20, 4),
            (25, 4),
            (25, 10),
            (4, 10)
        ]
    ),
    course!(
        "23",
        "Hollow Peak",
        "Carve out of the winding inner basin",
        54,
        79,
        119,
        [
            (3, 19),
            (23, 19),
            (23, 4),
            (6, 4),
            (6, 15),
            (18, 15),
            (18, 9),
            (12, 9),
            (12, 22)
        ]
    ),
    course!(
        "24",
        "Night Weave",
        "Weave back over the opening sprint",
        57,
        84,
        126,
        [
            (3, 12),
            (26, 12),
            (26, 5),
            (21, 5),
            (21, 20),
            (14, 20),
            (14, 5),
            (8, 5),
            (8, 20),
            (3, 20)
        ]
    ),
    course!(
        "25",
        "Summit",
        "Two high lines across three valleys",
        62,
        92,
        138,
        [
            (3, 19),
            (9, 19),
            (9, 4),
            (16, 4),
            (16, 19),
            (23, 19),
            (23, 4),
            (29, 4),
            (29, 9),
            (4, 9),
            (4, 14),
            (28, 14)
        ]
    ),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TileKind {
    #[default]
    Snow,
    Road,
    Turn90,
    Turn120,
    Turn140,
    Turn160,
    Boost,
    Start,
    Checkpoint,
    Finish,
    Ramp,
    Bridge,
    Jump,
    /// One grid square of a quarter-circle, measured from its lower-left pivot.
    Arc {
        span: u8,
        col: u8,
        row: u8,
    },
}

impl TileKind {
    pub fn heights(self) -> (f32, f32) {
        match self {
            Self::Ramp => (0., BRIDGE_HEIGHT),
            Self::Bridge => (BRIDGE_HEIGHT, BRIDGE_HEIGHT),
            Self::Jump => (0., JUMP_HEIGHT),
            _ => (0., 0.),
        }
    }
    pub const ALL: [Self; 13] = [
        Self::Snow,
        Self::Road,
        Self::Turn90,
        Self::Turn120,
        Self::Turn140,
        Self::Turn160,
        Self::Boost,
        Self::Start,
        Self::Checkpoint,
        Self::Finish,
        Self::Ramp,
        Self::Bridge,
        Self::Jump,
    ];

    pub fn short_label(self) -> &'static str {
        match self {
            Self::Snow => "SNOW",
            Self::Road => "ROAD",
            Self::Turn90 => "90 L/R",
            Self::Turn120 => "120 L/R",
            Self::Turn140 => "140 L/R",
            Self::Turn160 => "160 L/R",
            Self::Arc { .. } => "SWEEP",
            Self::Boost => "BOOST",
            Self::Start => "START",
            Self::Checkpoint => "GATE",
            Self::Finish => "FINISH",
            Self::Ramp => "RAMP",
            Self::Bridge => "BRIDGE",
            Self::Jump => "JUMP",
        }
    }

    pub fn is_track(self) -> bool {
        self != Self::Snow
    }

    pub fn is_turn(self) -> bool {
        matches!(
            self,
            Self::Turn90 | Self::Turn120 | Self::Turn140 | Self::Turn160 | Self::Arc { .. }
        )
    }

    pub fn turn_control(self) -> Option<f32> {
        match self {
            Self::Turn90 => Some(1.0),
            Self::Turn120 => Some(0.78),
            Self::Turn140 => Some(0.56),
            Self::Turn160 => Some(0.34),
            _ => None,
        }
    }

    /// Signed distance from the racing line in tile units, before rotation or mirroring.
    pub fn lane_offset(self, u: f32, v: f32) -> f32 {
        if let Self::Arc { span, col, row } = self {
            let p = vec2(col as f32 + u, row as f32 + 1. - v);
            return p.length() - (span as f32 - 0.5);
        }
        let Some(curve) = self.turn_control() else {
            return v - 0.5;
        };
        let z = 1. - v;
        let r2 = u * u + z * z;
        // sin(2 * angle) vanishes with a smooth tangent at both ends of the bend.
        let bend = 2. * u * z / r2.max(f32::EPSILON);
        r2.sqrt() - 0.5 + (1. - curve) * 0.14 * bend * bend
    }

    pub fn track_connections(self, rotation: u8, mirrored: bool) -> [bool; 4] {
        if self == Self::Bridge {
            return [true; 4];
        }
        if !self.is_track() {
            return [false; 4];
        }
        let mut connections = [false; 4];
        if let Self::Arc { .. } = self {
            // Distance from the pivot increases monotonically along each cell edge.
            let [nw, ne, sw, se] =
                [(0., 0.), (1., 0.), (0., 1.), (1., 1.)].map(|(u, v)| self.lane_offset(u, v));
            let half = TRACK_WIDTH / (2. * TILE_SIZE);
            connections =
                [(nw, ne), (se, ne), (sw, se), (sw, nw)].map(|(a, b)| a <= half && b >= -half);
            if mirrored {
                connections.swap(1, 3);
            }
        } else if self.is_turn() {
            connections[Edge::South.index()] = true;
            connections[if mirrored { Edge::East } else { Edge::West }.index()] = true;
        } else {
            connections[Edge::East.index()] = true;
            connections[Edge::West.index()] = true;
        }
        let mut rotated = [false; 4];
        for edge in Edge::ALL {
            if connections[edge.index()] {
                rotated[rotate_edge(edge, rotation).index()] = true;
            }
        }
        rotated
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum WallKind {
    #[default]
    None,
    Solid,
    Glass,
    Neon,
}

impl WallKind {
    pub const ALL: [Self; 4] = [Self::None, Self::Solid, Self::Glass, Self::Neon];

    pub fn short_label(self) -> &'static str {
        match self {
            Self::None => "ERASE",
            Self::Solid => "SOLID",
            Self::Glass => "GLASS",
            Self::Neon => "NEON",
        }
    }

    #[cfg(feature = "desktop")]
    pub fn color(self) -> Color {
        match self {
            Self::None => Color::new(0.0, 0.0, 0.0, 0.0),
            Self::Solid => Color::from_rgba(110, 128, 146, 255),
            Self::Glass => Color::from_rgba(112, 213, 229, 105),
            Self::Neon => Color::from_rgba(193, 83, 235, 225),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    North,
    East,
    South,
    West,
}

impl Edge {
    pub const ALL: [Self; 4] = [Self::North, Self::East, Self::South, Self::West];

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn opposite(self) -> Self {
        match self {
            Self::North => Self::South,
            Self::East => Self::West,
            Self::South => Self::North,
            Self::West => Self::East,
        }
    }

    pub const fn neighbor(self, x: isize, z: isize) -> (isize, isize) {
        match self {
            Self::North => (x, z - 1),
            Self::East => (x + 1, z),
            Self::South => (x, z + 1),
            Self::West => (x - 1, z),
        }
    }

    pub const fn clockwise(self) -> Self {
        match self {
            Self::North => Self::East,
            Self::East => Self::South,
            Self::South => Self::West,
            Self::West => Self::North,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cell {
    pub kind: TileKind,
    #[serde(default)]
    pub rotation: u8,
    #[serde(default)]
    pub mirrored: bool,
    #[serde(default)]
    pub checkpoint: u8,
    #[serde(default)]
    pub walls: [WallKind; 4],
}

impl Cell {
    pub fn on_lane(&self, offset: Vec3) -> bool {
        if !self.kind.is_track() {
            return false;
        }
        let forward = tile_forward(self.rotation);
        let across = offset.dot(forward.cross(Vec3::Y));
        if !self.kind.is_turn() {
            return across.abs() <= TRACK_WIDTH * 0.5;
        }
        let along = offset.dot(forward) * if self.mirrored { -1. } else { 1. };
        self.kind
            .lane_offset(0.5 + along / TILE_SIZE, 0.5 + across / TILE_SIZE)
            .abs()
            <= TRACK_WIDTH / (2. * TILE_SIZE)
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            kind: TileKind::Snow,
            rotation: 0,
            mirrored: false,
            checkpoint: 0,
            walls: [WallKind::None; 4],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SkateMap {
    pub version: u8,
    pub id: String,
    pub name: String,
    pub width: usize,
    pub height: usize,
    pub spawn_yaw: f32,
    pub cells: Vec<Cell>,
}

impl SkateMap {
    pub fn valid_name(name: &str) -> bool {
        let name = name.trim();
        (1..=32).contains(&name.len())
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b" ._-'!".contains(&c))
            && name.bytes().any(|c| c.is_ascii_alphanumeric())
            && !name.eq_ignore_ascii_case("Untitled Custom Map")
            && !name.eq_ignore_ascii_case("Untitled iceway")
    }

    pub fn validate_public(&self) -> Result<(), &'static str> {
        if !Self::valid_name(&self.name) || self.name != self.name.trim() {
            return Err("Enter a course name");
        }
        if !self
            .id
            .strip_prefix("custom-")
            .is_some_and(|s| (1..=20).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit()))
        {
            return Err("Invalid custom course ID");
        }
        if !(1..=MAP_VERSION).contains(&self.version)
            || !(2..=128).contains(&self.width)
            || !(2..=128).contains(&self.height)
            || self.cells.len() != self.width * self.height
            || !self.spawn_yaw.is_finite()
            || self.spawn_yaw.abs() > std::f32::consts::TAU
            || self.cells.iter().any(|c| c.rotation > 3)
        {
            return Err("Invalid course dimensions or orientation");
        }
        self.validate()
            .map_err(|_| "Check the start, finish and turn pieces")
    }

    pub fn blank(width: usize, height: usize, id: impl Into<String>) -> Self {
        let mut map = Self {
            version: MAP_VERSION,
            id: id.into(),
            name: "Untitled iceway".to_owned(),
            width,
            height,
            spawn_yaw: 0.0,
            cells: vec![Cell::default(); width * height],
        };
        map.make_border(WallKind::Solid);
        map
    }

    pub fn default_map(index: usize) -> Self {
        let index = index % DEFAULT_MAPS.len();
        let spec = DEFAULT_MAPS[index];
        let mut map = Self::blank(36, 28, spec.id);
        map.name = spec.name.to_owned();
        let points = spec.points;
        let route = place_route(&mut map, points);

        const TURN_KINDS: [TileKind; 4] = [
            TileKind::Turn90,
            TileKind::Turn120,
            TileKind::Turn140,
            TileKind::Turn160,
        ];
        let mut corner_index = 0;
        for index in 1..points.len() - 1 {
            let previous_vertical = points[index - 1].0 == points[index].0;
            let next_vertical = points[index].0 == points[index + 1].0;
            if previous_vertical != next_vertical {
                let point = points[index];
                let kind = TURN_KINDS[corner_index % TURN_KINDS.len()];
                map.set(point.0, point.1, kind);
                map.orient_turn_between(point, points[index - 1], points[index + 1]);
                if corner_index % 2 == 1 {
                    let outside = edge_toward(point, points[index - 1]).opposite();
                    map.set_wall(point.0, point.1, outside, WallKind::Neon);
                }
                corner_index += 1;
            }
        }
        let start = route[0];
        let finish = *route.last().expect("default routes contain a finish");
        map.set(start.0, start.1, TileKind::Start);
        map.set(finish.0, finish.1, TileKind::Finish);
        map.spawn_yaw = route_heading(route[0], route[1]);
        // The second traversal of each crossing goes over the first.
        let mut seen = vec![false; map.cells.len()];
        for (i, &(x, z)) in route.iter().enumerate() {
            if std::mem::replace(&mut seen[z * map.width + x], true) {
                let (ax, az) = route[i - 1];
                let (bx, bz) = route[i + 1];
                let rot = map.cell(x, z).unwrap().rotation;
                map.set_rotated(ax, az, TileKind::Ramp, rot);
                map.set(x, z, TileKind::Bridge);
                map.set_rotated(bx, bz, TileKind::Ramp, (rot + 2) % 4);
            }
        }
        let tier = index / 5;
        let first = route[1];
        map.set(first.0, first.1, TileKind::Boost);
        if tier > 0 {
            for section in route.windows(5).skip(1) {
                if section[1..]
                    .iter()
                    .all(|&(x, z)| map.cell(x, z).unwrap().kind == TileKind::Road)
                {
                    let (x, z) = section[1];
                    map.set(x, z, TileKind::Jump);
                    break;
                }
            }
        }
        if index < SHOWCASE_GATES.len() {
            showcase(&mut map, &route, index);
        }
        let count = if index < SHOWCASE_GATES.len() {
            SHOWCASE_GATES[index]
        } else {
            1 + index.div_ceil(4)
        };
        for n in 0..count {
            let fraction = (n + 1) as f32 / (count + 1) as f32;
            let (x, z) =
                route_cell_near(&map, &route, fraction, TileKind::Road).expect("space for gate");
            map.set_checkpoint(x, z, n as u8);
        }
        for n in 1..=tier {
            if let Some((x, z)) =
                route_cell_near(&map, &route, n as f32 / (tier + 1) as f32, TileKind::Road)
            {
                map.set(x, z, TileKind::Boost);
            }
        }
        map
    }

    pub fn make_border(&mut self, kind: WallKind) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        for x in 0..self.width {
            self.set_wall(x, 0, Edge::North, kind);
            self.set_wall(x, self.height - 1, Edge::South, kind);
        }
        for z in 0..self.height {
            self.set_wall(0, z, Edge::West, kind);
            self.set_wall(self.width - 1, z, Edge::East, kind);
        }
    }

    pub fn in_bounds(&self, x: isize, z: isize) -> bool {
        x >= 0 && z >= 0 && (x as usize) < self.width && (z as usize) < self.height
    }

    pub fn cell(&self, x: usize, z: usize) -> Option<&Cell> {
        self.cells.get(z.checked_mul(self.width)?.checked_add(x)?)
    }

    pub fn cell_mut(&mut self, x: usize, z: usize) -> Option<&mut Cell> {
        let index = z.checked_mul(self.width)?.checked_add(x)?;
        self.cells.get_mut(index)
    }

    pub fn set(&mut self, x: usize, z: usize, kind: TileKind) {
        if let Some(cell) = self.cell_mut(x, z) {
            cell.kind = kind;
            if kind != TileKind::Checkpoint {
                cell.checkpoint = 0;
            }
        }
    }

    pub fn set_rotated(&mut self, x: usize, z: usize, kind: TileKind, rotation: u8) {
        self.set(x, z, kind);
        if let Some(cell) = self.cell_mut(x, z) {
            cell.rotation = rotation % 4;
        }
    }

    pub fn rotate(&mut self, x: usize, z: usize, amount: i8) {
        if let Some(cell) = self.cell_mut(x, z) {
            cell.rotation = (cell.rotation as i8 + amount).rem_euclid(4) as u8;
        }
    }

    pub fn mirror(&mut self, x: usize, z: usize) {
        if let Some(cell) = self.cell_mut(x, z)
            && cell.kind.is_turn()
        {
            cell.mirrored = !cell.mirrored;
        }
    }

    pub fn auto_orient(&mut self, x: usize, z: usize) {
        let Some(cell) = self.cell(x, z).copied() else {
            return;
        };
        if !cell.kind.is_track() {
            return;
        }

        let mut best_rotation = 0;
        let mut best_mirrored = false;
        let mut best_score = i32::MIN;
        let mirrors = if cell.kind.is_turn() {
            [false, true].as_slice()
        } else {
            [false].as_slice()
        };
        for mirrored in mirrors {
            for rotation in 0..4 {
                let score = self.orientation_score(x, z, cell.kind, rotation, *mirrored);
                if score > best_score {
                    best_score = score;
                    best_rotation = rotation;
                    best_mirrored = *mirrored;
                }
            }
        }
        if let Some(cell) = self.cell_mut(x, z) {
            cell.rotation = best_rotation;
            cell.mirrored = best_mirrored;
        }
    }

    fn orient_turn_between(
        &mut self,
        center: (usize, usize),
        previous: (usize, usize),
        next: (usize, usize),
    ) {
        let incoming = edge_toward(center, previous);
        let outgoing = edge_toward(center, next);
        let Some(cell) = self.cell(center.0, center.1).copied() else {
            return;
        };
        for mirrored in [false, true] {
            for rotation in 0..4 {
                let connections = cell.kind.track_connections(rotation, mirrored);
                if connections[incoming.index()] && connections[outgoing.index()] {
                    if let Some(cell) = self.cell_mut(center.0, center.1) {
                        cell.rotation = rotation;
                        cell.mirrored = mirrored;
                    }
                    return;
                }
            }
        }
    }

    fn orientation_score(
        &self,
        x: usize,
        z: usize,
        kind: TileKind,
        rotation: u8,
        mirrored: bool,
    ) -> i32 {
        let connections = kind.track_connections(rotation, mirrored);
        let mut score = 0;
        for edge in Edge::ALL {
            let (neighbor_x, neighbor_z) = edge.neighbor(x as isize, z as isize);
            if !self.in_bounds(neighbor_x, neighbor_z) {
                if connections[edge.index()] {
                    score -= 1;
                }
                continue;
            }
            let neighbor = self
                .cell(neighbor_x as usize, neighbor_z as usize)
                .expect("neighbor bounds checked");
            if !neighbor.kind.is_track() {
                continue;
            }
            let neighbor_connects = neighbor
                .kind
                .track_connections(neighbor.rotation, neighbor.mirrored)[edge.opposite().index()];
            if connections[edge.index()] && neighbor_connects {
                score += 5;
            } else if connections[edge.index()] || neighbor_connects {
                score -= 3;
            }
        }
        score
    }

    pub fn set_checkpoint(&mut self, x: usize, z: usize, order: u8) {
        if let Some(cell) = self.cell_mut(x, z) {
            cell.kind = TileKind::Checkpoint;
            cell.checkpoint = order;
        }
    }

    pub fn set_wall(&mut self, x: usize, z: usize, edge: Edge, kind: WallKind) {
        if let Some(cell) = self.cell_mut(x, z) {
            cell.walls[edge.index()] = kind;
        }
        let (neighbor_x, neighbor_z) = edge.neighbor(x as isize, z as isize);
        if self.in_bounds(neighbor_x, neighbor_z)
            && let Some(neighbor) = self.cell_mut(neighbor_x as usize, neighbor_z as usize)
        {
            neighbor.walls[edge.opposite().index()] = kind;
        }
    }

    pub fn world_to_cell(position: Vec3) -> (isize, isize) {
        (
            (position.x / TILE_SIZE).floor() as isize,
            (position.z / TILE_SIZE).floor() as isize,
        )
    }

    pub fn tile_center(x: usize, z: usize) -> Vec3 {
        vec3(
            (x as f32 + 0.5) * TILE_SIZE,
            0.0,
            (z as f32 + 0.5) * TILE_SIZE,
        )
    }

    pub fn cell_at_world(&self, position: Vec3) -> Option<(usize, usize, &Cell)> {
        let (x, z) = Self::world_to_cell(position);
        if !self.in_bounds(x, z) {
            return None;
        }
        let x = x as usize;
        let z = z as usize;
        self.cell(x, z).map(|cell| (x, z, cell))
    }

    pub fn surface_at(&self, position: Vec3) -> TileKind {
        let Some((x, z, cell)) = self.cell_at_world(position) else {
            return TileKind::Snow;
        };
        let offset = position - Self::tile_center(x, z);
        if cell.kind == TileKind::Bridge && position.y < BRIDGE_HEIGHT * 0.5 {
            return if offset.dot(tile_forward(cell.rotation)).abs() <= TRACK_WIDTH * 0.5 {
                TileKind::Road
            } else {
                TileKind::Snow
            };
        }
        if cell.on_lane(offset) {
            cell.kind
        } else {
            TileKind::Snow
        }
    }

    pub fn collides_circle(&self, x: f32, z: f32, radius: f32) -> bool {
        let map_width = self.width as f32 * TILE_SIZE;
        let map_height = self.height as f32 * TILE_SIZE;
        if x - radius < 0.0 || z - radius < 0.0 || x + radius > map_width || z + radius > map_height
        {
            return true;
        }

        let min_x = ((x - radius) / TILE_SIZE).floor() as isize - 1;
        let max_x = ((x + radius) / TILE_SIZE).floor() as isize + 1;
        let min_z = ((z - radius) / TILE_SIZE).floor() as isize - 1;
        let max_z = ((z + radius) / TILE_SIZE).floor() as isize + 1;

        for cell_z in min_z..=max_z {
            for cell_x in min_x..=max_x {
                if !self.in_bounds(cell_x, cell_z) {
                    continue;
                }
                let cell = self
                    .cell(cell_x as usize, cell_z as usize)
                    .expect("bounds checked");
                for edge in Edge::ALL {
                    if cell.walls[edge.index()] == WallKind::None {
                        continue;
                    }
                    let (start, end) = wall_segment(cell_x as usize, cell_z as usize, edge);
                    if distance_to_segment_squared(x, z, start, end) <= radius * radius {
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn start_position(&self) -> Option<Vec3> {
        self.cells
            .iter()
            .position(|cell| cell.kind == TileKind::Start)
            .map(|index| Self::tile_center(index % self.width, index / self.width))
    }

    pub fn checkpoint_count(&self) -> usize {
        self.cells
            .iter()
            .filter(|cell| cell.kind == TileKind::Checkpoint)
            .count()
    }

    pub fn route_centers(&self) -> Vec<Vec2> {
        let Some(start) = self
            .cells
            .iter()
            .position(|cell| cell.kind == TileKind::Start)
        else {
            return Vec::new();
        };
        let Some(finish) = self
            .cells
            .iter()
            .position(|cell| cell.kind == TileKind::Finish)
        else {
            return Vec::new();
        };

        // A bridge has two independent paths; reserve a second layer for its vertical road.
        let layer = self.cells.len();
        let mut previous = vec![usize::MAX; layer * 2];
        let mut queue = VecDeque::from([start]);
        previous[start] = start;
        while let Some(index) = queue.pop_front() {
            if index == finish {
                break;
            }
            let x = (index % layer) % self.width;
            let z = (index % layer) / self.width;
            let cell = self.cells[index % layer];
            let connections = cell.kind.track_connections(cell.rotation, cell.mirrored);
            for edge in Edge::ALL {
                let vertical = matches!(edge, Edge::North | Edge::South);
                if cell.kind == TileKind::Bridge && vertical != (index >= layer) {
                    continue;
                }
                if !connections[edge.index()] || cell.walls[edge.index()] != WallKind::None {
                    continue;
                }
                let (next_x, next_z) = edge.neighbor(x as isize, z as isize);
                if !self.in_bounds(next_x, next_z) {
                    continue;
                }
                let next_x = next_x as usize;
                let next_z = next_z as usize;
                let next_index = next_z * self.width + next_x;
                let next = self.cells[next_index];
                let next_index = if next.kind == TileKind::Bridge && vertical {
                    next_index + layer
                } else {
                    next_index
                };
                let next_connections = next.kind.track_connections(next.rotation, next.mirrored);
                if previous[next_index] == usize::MAX
                    && next.kind.is_track()
                    && next_connections[edge.opposite().index()]
                {
                    previous[next_index] = index;
                    queue.push_back(next_index);
                }
            }
        }
        if previous[finish] == usize::MAX {
            return Vec::new();
        }

        let mut indices = Vec::new();
        let mut cursor = finish;
        loop {
            indices.push(cursor % layer);
            if cursor == start {
                break;
            }
            cursor = previous[cursor];
        }
        indices.reverse();
        indices
            .into_iter()
            .map(|index| {
                let center = Self::tile_center(index % self.width, index / self.width);
                vec2(center.x, center.z)
            })
            .collect()
    }

    pub fn next_checkpoint_order(&self) -> u8 {
        let mut missing = 0;
        let mut occupied: Vec<u8> = self
            .cells
            .iter()
            .filter(|cell| cell.kind == TileKind::Checkpoint)
            .map(|cell| cell.checkpoint)
            .collect();
        occupied.sort_unstable();
        occupied.dedup();
        for order in occupied {
            if order == missing {
                missing = missing.saturating_add(1);
            } else if order > missing {
                break;
            }
        }
        missing
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.cells.iter().any(|c|matches!(c.kind,TileKind::Arc{span,col,row} if !(2..=5).contains(&span)||col>=span||row>=span)) {
            return Err("invalid wide turn segment".to_owned());
        }
        if self
            .cells
            .iter()
            .filter(|cell| cell.kind == TileKind::Start)
            .count()
            != 1
        {
            return Err("map needs exactly one start tile".to_owned());
        }
        if !self.cells.iter().any(|cell| cell.kind == TileKind::Finish) {
            return Err("map needs at least one finish tile".to_owned());
        }
        Ok(())
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), Box<dyn Error>> {
        if !Self::valid_name(&self.name) {
            return Err("Enter a course name".into());
        }
        self.validate()?;
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let contents = serde_json::to_string_pretty(self)?;
        fs::write(path, contents)?;
        Ok(())
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self, Box<dyn Error>> {
        let contents = fs::read_to_string(path)?;
        let map: Self = serde_json::from_str(&contents)?;
        map.validate()?;
        Ok(map)
    }
}

fn edge_toward(center: (usize, usize), target: (usize, usize)) -> Edge {
    if target.0 < center.0 {
        Edge::West
    } else if target.0 > center.0 {
        Edge::East
    } else if target.1 < center.1 {
        Edge::North
    } else {
        Edge::South
    }
}

fn place_route(map: &mut SkateMap, points: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut route = Vec::new();
    for segment in points.windows(2) {
        let (mut x, mut z) = segment[0];
        let (end_x, end_z) = segment[1];
        if x != end_x && z != end_z {
            continue;
        }
        loop {
            if route.last().copied() != Some((x, z)) {
                route.push((x, z));
            }
            let rotation = match edge_toward(segment[0], segment[1]) {
                Edge::East => 0,
                Edge::South => 1,
                Edge::West => 2,
                Edge::North => 3,
            };
            map.set_rotated(x, z, TileKind::Road, rotation);
            if (x, z) == (end_x, end_z) {
                break;
            }
            x = x
                .checked_add_signed((end_x as isize - x as isize).signum())
                .expect("route remains inside map");
            z = z
                .checked_add_signed((end_z as isize - z as isize).signum())
                .expect("route remains inside map");
        }
    }
    route
}

/// Campaign courses 1-5 double as a feature tour: extra gates plus deliberate
/// jumps, overpasses, boost pads and glass rails on top of the generated basics.
const SHOWCASE_GATES: [usize; 5] = [1, 3, 3, 3, 4];

fn showcase(map: &mut SkateMap, route: &[(usize, usize)], index: usize) {
    let is_road = |map: &SkateMap, at: (usize, usize)| {
        map.cell(at.0, at.1)
            .is_some_and(|cell| cell.kind == TileKind::Road)
    };
    match index {
        0 => {
            // Runway: hop the jump, roll across the raised causeway, late boost.
            let jump = route[4];
            if is_road(map, jump) {
                let rot = heading(route, 4);
                map.set_rotated(jump.0, jump.1, TileKind::Jump, rot);
            }
            let (ramp, deck, exit) = (route[9], route[10], route[11]);
            if is_road(map, ramp) && is_road(map, deck) && is_road(map, exit) {
                let rot = heading(route, 10);
                map.set_rotated(ramp.0, ramp.1, TileKind::Ramp, rot);
                map.set(deck.0, deck.1, TileKind::Bridge);
                map.set_rotated(exit.0, exit.1, TileKind::Ramp, (rot + 2) % 4);
            }
            let boost = route[13];
            if is_road(map, boost) {
                map.set(boost.0, boost.1, TileKind::Boost);
            }
        }
        1 => {
            glass_corridor(map, route, 1, 8);
            let boost = route[28];
            if is_road(map, boost) {
                map.set(boost.0, boost.1, TileKind::Boost);
            }
        }
        2 => {
            glass_corridor(map, route, 1, 4);
            glass_corridor(map, route, 36, 38);
            let boost = route[14];
            if is_road(map, boost) {
                map.set(boost.0, boost.1, TileKind::Boost);
            }
        }
        3 => {
            glass_corridor(map, route, 57, 60);
            let boost = route[28];
            if is_road(map, boost) {
                map.set(boost.0, boost.1, TileKind::Boost);
            }
        }
        _ => {
            // Aurora Circuit: a jump on the clean upper straight, two boosts and
            // a glass finish chute that opens around the final bridge.
            let jump = route[59];
            if is_road(map, jump) {
                let rot = heading(route, 59);
                map.set_rotated(jump.0, jump.1, TileKind::Jump, rot);
            }
            for boost in [route[2], route[36]] {
                if is_road(map, boost) {
                    map.set(boost.0, boost.1, TileKind::Boost);
                }
            }
            glass_corridor(map, route, 72, 82);
        }
    }
}

/// Glass rails on both sides of a straight run of the route.
fn glass_corridor(map: &mut SkateMap, route: &[(usize, usize)], from: usize, to: usize) {
    for index in from..=to {
        let (x, z) = route[index];
        let Some(cell) = map.cell(x, z).copied() else {
            continue;
        };
        if cell.kind != TileKind::Road {
            continue;
        }
        let (first, second) = if cell.rotation.is_multiple_of(2) {
            (Edge::North, Edge::South)
        } else {
            (Edge::East, Edge::West)
        };
        map.set_wall(x, z, first, WallKind::Glass);
        map.set_wall(x, z, second, WallKind::Glass);
    }
}

/// Travel heading (tile rotation) at a route position.
fn heading(route: &[(usize, usize)], index: usize) -> u8 {
    let (from, to) = if index + 1 < route.len() {
        (route[index], route[index + 1])
    } else {
        (route[index - 1], route[index])
    };
    match edge_toward(from, to) {
        Edge::East => 0,
        Edge::South => 1,
        Edge::West => 2,
        Edge::North => 3,
    }
}

fn route_heading(start: (usize, usize), next: (usize, usize)) -> f32 {
    if next.0 > start.0 {
        0.0
    } else if next.0 < start.0 {
        std::f32::consts::PI
    } else if next.1 > start.1 {
        std::f32::consts::FRAC_PI_2
    } else {
        -std::f32::consts::FRAC_PI_2
    }
}

fn route_cell_near(
    map: &SkateMap,
    route: &[(usize, usize)],
    fraction: f32,
    kind: TileKind,
) -> Option<(usize, usize)> {
    let target = ((route.len().saturating_sub(1)) as f32 * fraction) as usize;
    for offset in 0..route.len() {
        let candidates = [
            target.saturating_sub(offset),
            (target + offset).min(route.len() - 1),
        ];
        for index in candidates {
            let point = route[index];
            if map
                .cell(point.0, point.1)
                .is_some_and(|cell| cell.kind == kind)
            {
                return Some(point);
            }
        }
    }
    None
}

pub fn wall_segment(x: usize, z: usize, edge: Edge) -> (Vec3, Vec3) {
    let left = x as f32 * TILE_SIZE;
    let top = z as f32 * TILE_SIZE;
    match edge {
        Edge::North => (vec3(left, 0.0, top), vec3(left + TILE_SIZE, 0.0, top)),
        Edge::East => (
            vec3(left + TILE_SIZE, 0.0, top),
            vec3(left + TILE_SIZE, 0.0, top + TILE_SIZE),
        ),
        Edge::South => (
            vec3(left, 0.0, top + TILE_SIZE),
            vec3(left + TILE_SIZE, 0.0, top + TILE_SIZE),
        ),
        Edge::West => (vec3(left, 0.0, top), vec3(left, 0.0, top + TILE_SIZE)),
    }
}

fn rotate_edge(mut edge: Edge, amount: u8) -> Edge {
    for _ in 0..amount % 4 {
        edge = edge.clockwise();
    }
    edge
}

fn distance_to_segment_squared(x: f32, z: f32, start: Vec3, end: Vec3) -> f32 {
    let dx = end.x - start.x;
    let dz = end.z - start.z;
    let length_squared = dx * dx + dz * dz;
    if length_squared <= f32::EPSILON {
        return (x - start.x) * (x - start.x) + (z - start.z) * (z - start.z);
    }
    let amount = (((x - start.x) * dx + (z - start.z) * dz) / length_squared).clamp(0.0, 1.0);
    let nearest_x = start.x + dx * amount;
    let nearest_z = start.z + dz * amount;
    (x - nearest_x) * (x - nearest_x) + (z - nearest_z) * (z - nearest_z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_and_mirrored_ice_matches_each_lane_opening() {
        for kind in TileKind::ALL
            .into_iter()
            .filter(|k| k.is_track() && *k != TileKind::Bridge)
        {
            for rotation in 0..4 {
                for mirrored in [true, false] {
                    let cell = Cell {
                        kind,
                        rotation,
                        mirrored,
                        ..Default::default()
                    };
                    for (i, axis) in [-Vec3::Z, Vec3::X, Vec3::Z, -Vec3::X]
                        .into_iter()
                        .enumerate()
                    {
                        let middle = axis * TILE_SIZE * 0.5;
                        let right = axis.cross(Vec3::Y);
                        for x in [-10.1, -9.9, 0., 9.9, 10.1] {
                            assert_eq!(
                                cell.on_lane(middle + right * x),
                                kind.track_connections(rotation, mirrored)[i] && x.abs() <= 10.,
                                "{kind:?}, rotation {rotation}, mirrored {mirrored}, edge {i}, x {x}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn curves_and_bridge_shoulders_are_snow_on_the_correct_level() {
        let mut map = SkateMap::blank(3, 3, "edge");
        let center = SkateMap::tile_center(1, 1);
        map.set(1, 1, TileKind::Turn90);
        assert_eq!(map.surface_at(center + vec3(-6., 0., 6.)), TileKind::Turn90);
        assert_eq!(map.surface_at(center + vec3(-16., 0., 16.)), TileKind::Snow);
        assert_eq!(map.surface_at(center + vec3(6., 0., -6.)), TileKind::Snow);
        map.set(1, 1, TileKind::Bridge);
        for (offset, low, high) in [
            (Vec3::X, TileKind::Snow, TileKind::Bridge),
            (Vec3::Z, TileKind::Road, TileKind::Snow),
        ] {
            let point = center + offset * 14.;
            assert_eq!(map.surface_at(point), low);
            assert_eq!(map.surface_at(point + Vec3::Y * BRIDGE_HEIGHT), high);
        }
    }

    #[test]
    fn starter_is_playable_and_has_one_gate() {
        let map = SkateMap::default_map(0);
        assert!(map.validate().is_ok());
        assert_eq!(map.checkpoint_count(), 1);
        assert!(map.start_position().is_some());
    }

    #[test]
    fn all_default_maps_are_generated_with_preview_routes() {
        for (index, spec) in DEFAULT_MAPS.iter().enumerate() {
            let map = SkateMap::default_map(index);
            assert!(map.validate().is_ok(), "default map {index} is invalid");
            let route_len = map.route_centers().len();
            assert!(route_len > 6, "default map {index} has no complete route");
            let expected: usize = spec
                .points
                .windows(2)
                .map(|p| p[0].0.abs_diff(p[1].0) + p[0].1.abs_diff(p[1].1))
                .sum();
            assert_eq!(
                route_len,
                expected + 1,
                "full route including both levels on {index}"
            );
            assert!(spec.gold_time < spec.silver_time && spec.silver_time < spec.bronze_time);
            assert!(!DEFAULT_MAPS[..index].iter().any(|s| s.id == spec.id));
            assert_eq!(map.id, spec.id);
        }
    }

    #[test]
    fn disconnected_start_and_finish_only_map_is_valid() {
        let mut map = SkateMap::blank(12, 12, "snow-crossing");
        map.set(2, 8, TileKind::Start);
        map.set(9, 2, TileKind::Finish);
        assert!(map.validate().is_ok());
        assert!(map.route_centers().is_empty());
    }

    #[test]
    fn circle_collision_detects_edge_walls() {
        let mut map = SkateMap::blank(8, 8, "test");
        map.set_wall(3, 3, Edge::North, WallKind::Solid);
        let edge = SkateMap::tile_center(3, 3);
        assert!(map.collides_circle(edge.x, edge.z - TILE_SIZE * 0.5 + 0.1, PLAYER_RADIUS));
        assert!(!map.collides_circle(edge.x, edge.z, PLAYER_RADIUS));
        assert!(map.collides_circle(-1.0, 1.0, PLAYER_RADIUS));
    }

    #[test]
    fn editor_auto_orientation_matches_neighboring_road_ends() {
        let mut map = SkateMap::blank(8, 8, "connections");
        map.set_rotated(2, 4, TileKind::Road, 0);
        map.set_rotated(3, 3, TileKind::Road, 1);
        map.set(3, 4, TileKind::Turn90);
        map.auto_orient(3, 4);

        let turn = map.cell(3, 4).unwrap();
        let connections = turn.kind.track_connections(turn.rotation, turn.mirrored);
        assert!(connections[Edge::West.index()]);
        assert!(connections[Edge::North.index()]);
    }

    #[test]
    fn every_default_turn_matches_both_neighboring_road_ends() {
        for map_index in 0..DEFAULT_MAPS.len() {
            let map = SkateMap::default_map(map_index);
            for z in 0..map.height {
                for x in 0..map.width {
                    let cell = map.cell(x, z).unwrap();
                    if !cell.kind.is_turn() {
                        continue;
                    }
                    let connections = cell.kind.track_connections(cell.rotation, cell.mirrored);
                    let matched = Edge::ALL
                        .into_iter()
                        .filter(|edge| {
                            let (next_x, next_z) = edge.neighbor(x as isize, z as isize);
                            if !map.in_bounds(next_x, next_z) {
                                return false;
                            }
                            let neighbor = map.cell(next_x as usize, next_z as usize).unwrap();
                            connections[edge.index()]
                                && neighbor.kind.is_track()
                                && neighbor
                                    .kind
                                    .track_connections(neighbor.rotation, neighbor.mirrored)
                                    [edge.opposite().index()]
                        })
                        .count();
                    assert_eq!(matched, 2, "map {map_index} turn at {x},{z} is not matched");
                }
            }
        }
    }
}
