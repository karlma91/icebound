use macroquad::prelude::*;

use crate::text::{draw_text, measure_text};

use crate::{
    award::{Medal, padlock},
    gates::Gates,
    map::{Edge, SkateMap, TILE_SIZE, TileKind, WallKind, wall_segment},
    physics::{CarveRating, Player},
    records::{GhostSample, sample_ghost},
    replay::ReplayRun,
    scenery::{self, AMBER, CYAN, MINT, STEEL},
    tile_texture,
};

const RENDER_DISTANCE: f32 = 360.0;
const MAX_REPLAY_PATH_SEGMENTS: usize = 2_400;
// How quickly the chase camera swings round behind the skater, per second.
const CHASE_RATE: f32 = 6.5;
const CHASE_SNAP_DISTANCE: f32 = 80.0;

/// Smooth-follow camera. The mouse steers the skater; the camera trails the
/// heading, so a carve shows as the skater turning ahead of the view.
#[derive(Clone, Copy, Default)]
pub struct ChaseCamera {
    yaw: f32,
    anchor: Vec3,
    live: bool,
}

impl ChaseCamera {
    pub fn follow(&mut self, position: Vec3, yaw: f32, delta: f32) {
        if self.live && position.distance(self.anchor) < CHASE_SNAP_DISTANCE {
            self.yaw += turn_gap(self.yaw, yaw) * (1.0 - (-CHASE_RATE * delta).exp());
        } else {
            // First frame, restart, respawn or replay seek: cut, do not swing.
            self.yaw = yaw;
            self.live = true;
        }
        self.anchor = position;
    }

    fn lean(&self, player: &Player) -> f32 {
        let carve = turn_gap(self.yaw, player.yaw) * (player.speed() / 10.0).min(1.0);
        (carve * 1.7).clamp(-0.6, 0.6)
    }
}

fn turn_gap(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}

pub fn draw_world(
    map: &SkateMap,
    player: &Player,
    chase: &ChaseCamera,
    gates: &Gates,
    ghost: Option<GhostSample>,
    elapsed: f32,
    fov: u16,
) {
    clear_background(Color::from_rgba(10, 21, 31, 255));
    let ahead = vec3(chase.yaw.cos(), 0.0, chase.yaw.sin());
    // Looking up or down raises or lowers the camera around the skater.
    let tilt = (0.3 - player.pitch * 0.6).clamp(0.06, 1.25);
    let distance = 5.2 + (player.speed() * 0.03).min(2.5);
    let focus = player.position + vec3(0.0, 1.25, 0.0);
    set_camera(&Camera3D {
        position: focus - ahead * distance * tilt.cos() + Vec3::Y * distance * tilt.sin(),
        target: focus + ahead * 3.0,
        up: vec3(0.0, 1.0, 0.0),
        fovy: f32::from(fov).to_radians(),
        z_near: 0.08,
        z_far: 1500.,
        ..Default::default()
    });
    let night = matches!(
        map.id.as_str(),
        "summit-05" | "summit-10" | "summit-15" | "summit-16" | "summit-19" | "summit-24"
    );
    scenery::skyline(player.position, night);
    draw_plane(
        vec3(player.position.x, -0.4, player.position.z),
        Vec2::splat(550.),
        None,
        color_u8!(177, 207, 226, 255),
    );

    let (player_x, player_z) = SkateMap::world_to_cell(player.position);
    let render_cells = (RENDER_DISTANCE / TILE_SIZE).ceil() as isize + 2;
    let min_x = (player_x - render_cells).max(0) as usize;
    let max_x = (player_x + render_cells).min(map.width as isize - 1) as usize;
    let min_z = (player_z - render_cells).max(0) as usize;
    let max_z = (player_z + render_cells).min(map.height as isize - 1) as usize;

    for z in min_z..=max_z {
        for x in min_x..=max_x {
            let Some(cell) = map.cell(x, z) else {
                continue;
            };
            let center = SkateMap::tile_center(x, z);
            let distance = (center - player.position).length_squared();
            if distance > RENDER_DISTANCE * RENDER_DISTANCE {
                continue;
            }
            let distance_fade = (1.0 - distance.sqrt() / (RENDER_DISTANCE * 1.18)).clamp(0.55, 1.0);
            tile_texture::draw_tile_3d(
                center,
                cell.kind,
                cell.rotation,
                cell.mirrored,
                if night {
                    color_u8!(170, 193, 231, 255)
                } else {
                    WHITE
                },
            );
            match cell.kind {
                TileKind::Checkpoint | TileKind::Finish | TileKind::Start => {
                    let cleared = if cell.kind == TileKind::Finish {
                        gates.open(elapsed)
                    } else {
                        gates.collected(z * map.width + x, elapsed)
                    };
                    scenery::arch(center, cell.kind, cell.rotation, cleared, elapsed);
                }
                TileKind::Snow
                    if distance < 230. * 230.
                        && (cell.walls.iter().any(|w| *w != WallKind::None)
                            || (x * 13 + z * 7).is_multiple_of(17)) =>
                {
                    let seed = x * 37 + z * 23;
                    scenery::trackside(center, seed);
                }
                _ => {}
            }
            for edge in Edge::ALL {
                let wall = cell.walls[edge.index()];
                if wall != WallKind::None && wall_edge_is_primary(map, x, z, edge) {
                    draw_edge_wall(x, z, edge, wall, distance_fade);
                }
            }
        }
    }

    if let Some(sample) = ghost
        && (vec3(sample.x, sample.y, sample.z) - player.position).length_squared() > 1.
    {
        draw_ghost(sample);
    }
    if player.vertical_speed == 0.0 {
        model_push(Mat4::from_translation(player.position) * Mat4::from_rotation_y(-player.yaw));
        draw_cube(
            vec3(0.05, 0.02, 0.0),
            vec3(1.5, 0.01, 0.4),
            None,
            Color::new(0.0, 0.03, 0.08, 0.2),
        );
        model_pop();
    }
    draw_skater(
        player.position,
        player.yaw,
        chase.lean(player),
        SkaterKit {
            suit: color_u8!(22, 36, 66, 255),
            trim: CYAN,
            helmet: AMBER,
            blade: color_u8!(228, 242, 252, 255),
        },
    );
}

#[derive(Clone, Copy)]
struct SkaterKit {
    suit: Color,
    trim: Color,
    helmet: Color,
    blade: Color,
}

fn model_push(matrix: Mat4) {
    unsafe { get_internal_gl() }
        .quad_gl
        .push_model_matrix(matrix);
}

fn model_pop() {
    unsafe { get_internal_gl() }.quad_gl.pop_model_matrix();
}

/// A box between two points of the skater's side profile (x ahead, y up).
fn limb(from: Vec2, to: Vec2, z: f32, thickness: f32, width: f32, color: Color) {
    let middle = (from + to) * 0.5;
    let span = to - from;
    model_push(
        Mat4::from_translation(vec3(middle.x, middle.y, z))
            * Mat4::from_rotation_z(span.y.atan2(span.x)),
    );
    draw_cube(
        Vec3::ZERO,
        vec3(span.length() + thickness * 0.5, thickness, width),
        None,
        color,
    );
    model_pop();
}

/// A tucked skater balanced on one long blade, both boots in line.
fn draw_skater(position: Vec3, yaw: f32, lean: f32, kit: SkaterKit) {
    // Local x runs along the blade, y up, z to the skater's right.
    model_push(
        Mat4::from_translation(position)
            * Mat4::from_rotation_y(-yaw)
            * Mat4::from_rotation_x(lean),
    );
    draw_cube(
        vec3(0.05, 0.06, 0.0),
        vec3(1.7, 0.09, 0.045),
        None,
        kit.blade,
    );
    limb(
        vec2(0.88, 0.06),
        vec2(1.02, 0.17),
        0.0,
        0.07,
        0.045,
        kit.blade,
    );
    draw_cube(vec3(0.0, 0.15, 0.0), vec3(1.2, 0.07, 0.09), None, kit.trim);
    for boot in [0.3, -0.3] {
        draw_cube(
            vec3(boot, 0.28, 0.0),
            vec3(0.34, 0.2, 0.16),
            None,
            kit.helmet,
        );
    }
    let hip = vec2(0.0, 0.98);
    let neck = vec2(0.52, 1.36);
    for (ankle, knee, z) in [
        (vec2(0.28, 0.36), vec2(0.5, 0.74), 0.06),
        (vec2(-0.3, 0.36), vec2(-0.06, 0.68), -0.06),
    ] {
        limb(ankle, knee, z, 0.14, 0.15, kit.suit);
        limb(knee, hip, z, 0.17, 0.17, kit.suit);
    }
    limb(hip, neck, 0.0, 0.27, 0.42, kit.suit);
    limb(vec2(0.1, 1.2), vec2(0.42, 1.43), 0.0, 0.06, 0.12, kit.trim);
    for side in [-0.25, 0.25] {
        limb(
            vec2(0.46, 1.32),
            vec2(0.14, 1.2),
            side,
            0.11,
            0.11,
            kit.suit,
        );
        limb(vec2(0.14, 1.2), vec2(-0.2, 1.2), side, 0.1, 0.1, kit.trim);
    }
    draw_cube(vec3(0.66, 1.5, 0.0), Vec3::splat(0.26), None, kit.helmet);
    draw_cube(vec3(0.77, 1.5, 0.0), vec3(0.07, 0.1, 0.22), None, kit.suit);
    model_pop();
}

fn draw_edge_wall(x: usize, z: usize, edge: Edge, kind: WallKind, brightness: f32) {
    let (start, end) = wall_segment(x, z, edge);
    let height = if kind == WallKind::Glass { 1.8 } else { 1.28 };
    let center = (start + end) * 0.5 + vec3(0.0, height * 0.5, 0.0);
    let size = if (start.x - end.x).abs() < f32::EPSILON {
        vec3(0.32, height, TILE_SIZE)
    } else {
        vec3(TILE_SIZE, height, 0.32)
    };
    let color = with_brightness(kind.color(), brightness);
    draw_cube(center, size, None, color);
    let trim = vec3(size.x + 0.11, 0.18, size.z + 0.11);
    draw_cube(
        center + Vec3::Y * height * 0.5,
        trim,
        None,
        if kind == WallKind::Neon { PINK } else { CYAN },
    );
    draw_cube(center - Vec3::Y * height * 0.42, trim, None, STEEL);
    for t in [0.125, 0.375, 0.625, 0.875] {
        draw_cube(
            start.lerp(end, t) + Vec3::Y * height * 0.5,
            vec3(0.52, height, 0.52),
            None,
            STEEL,
        );
    }
}

fn wall_edge_is_primary(map: &SkateMap, x: usize, z: usize, edge: Edge) -> bool {
    match edge {
        Edge::North | Edge::West => true,
        Edge::East => x + 1 == map.width,
        Edge::South => z + 1 == map.height,
    }
}

fn draw_ghost(sample: GhostSample) {
    draw_ghost_colored(sample, comparison_color(0));
}

pub fn draw_replay_comparison_ghost(sample: GhostSample, run_index: usize) {
    draw_ghost_colored(sample, comparison_color(run_index));
}

fn draw_ghost_colored(sample: GhostSample, base: Color) {
    let body = Color::new(base.r, base.g, base.b, 0.28);
    let bright = Color::new(base.r, base.g, base.b, 0.5);
    draw_skater(
        vec3(sample.x, sample.y, sample.z),
        sample.yaw,
        0.0,
        SkaterKit {
            suit: body,
            trim: bright,
            helmet: bright,
            blade: bright,
        },
    );
}

fn with_brightness(mut color: Color, brightness: f32) -> Color {
    color.r *= brightness;
    color.g *= brightness;
    color.b *= brightness;
    color
}

pub fn draw_replay_overview(
    map: &SkateMap,
    runs: &[ReplayRun],
    view_center: Vec2,
    view_tile: f32,
    elapsed: f32,
    duration: f32,
) {
    clear_background(Color::from_rgba(7, 14, 22, 255));
    set_default_camera();
    let layout = ReplayMapLayout {
        x: screen_width() * 0.5 - view_center.x / TILE_SIZE * view_tile,
        y: screen_height() * 0.5 - view_center.y / TILE_SIZE * view_tile,
        tile: view_tile,
    };

    draw_replay_map(map, &layout);
    for (index, run) in runs.iter().enumerate() {
        draw_replay_path(&run.samples, &layout, index);
        if let Some(sample) = sample_ghost(&run.samples, elapsed) {
            let marker = layout.world_point(sample.x, sample.z);
            draw_circle(marker.x, marker.y, 7.0, WHITE);
            draw_circle_lines(marker.x, marker.y, 11.0, 3.0, comparison_color(index));
        }
    }
    draw_rectangle(0., 0., screen_width(), 84., STEEL);
    draw_rectangle(0., screen_height() - 144., screen_width(), 144., STEEL);
    draw_text_shadow("REPLAY  /  ROUTE ANALYSIS", 28.0, 42.0, 30.0, SKYBLUE);
    draw_text(
        if runs.len() > 1 {
            format!(
                "{} RUN COMPARISON  |  primary {}",
                runs.len(),
                runs[0].label
            )
        } else {
            runs[0].label.clone()
        },
        31.0,
        67.0,
        16.0,
        Color::from_rgba(165, 199, 214, 255),
    );
    for (text, y, size, color) in [
        (
            "RED: lost or missed speed   GREEN: optimal speed creation",
            43.0,
            17.0,
            Color::from_rgba(183, 209, 220, 255),
        ),
        (
            "Drag: pan   Wheel: zoom   R: reset   Arrows: seek   Space: play",
            67.0,
            15.0,
            GOLD,
        ),
    ] {
        let width = measure_text(text, None, size as u16, 1.0).width;
        draw_text(text, screen_width() - width - 28.0, y, size, color);
    }

    draw_replay_run_times(runs);
    if let Some(sample) = sample_ghost(&runs[0].samples, elapsed) {
        draw_inputs(sample, screen_height() - 280.);
    }
    draw_replay_legend(40.0, screen_height() - 49.0, 360.0);
    draw_replay_timeline(elapsed, duration);
    draw_first_person_replay_button();
}

pub fn replay_timeline_time_from_mouse(duration: f32) -> Option<f32> {
    let rect = replay_timeline_rect();
    let (x, y) = mouse_position();
    if x < rect.x || x > rect.x + rect.w || y < rect.y || y > rect.y + rect.h {
        return None;
    }
    Some(duration * ((x - rect.x) / rect.w).clamp(0.0, 1.0))
}

fn replay_timeline_rect() -> Rect {
    Rect::new(
        40.,
        screen_height() - 111.0,
        (screen_width() - 410.).max(100.),
        40.0,
    )
}

fn draw_replay_timeline(elapsed: f32, duration: f32) {
    let rect = replay_timeline_rect();
    let progress = if duration > 0.0 {
        (elapsed / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    draw_rectangle(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        Color::new(0.015, 0.045, 0.065, 0.94),
    );
    draw_rectangle_lines(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        1.5,
        Color::from_rgba(75, 144, 169, 255),
    );
    draw_rectangle(
        rect.x + 8.,
        rect.y + rect.h * 0.5 - 3.,
        rect.w - 16.,
        6.,
        STEEL,
    );
    draw_rectangle(
        rect.x + 8.0,
        rect.y + rect.h * 0.5 - 3.0,
        (rect.w - 16.0) * progress,
        6.0,
        SKYBLUE,
    );
    draw_circle(
        rect.x + 8.0 + (rect.w - 16.0) * progress,
        rect.y + rect.h * 0.5,
        9.0,
        WHITE,
    );
    draw_centered_text(
        &format!("{}  /  {}", format_time(elapsed), format_time(duration)),
        rect.x + rect.w * 0.5,
        rect.y - 9.0,
        14.0,
        WHITE,
    );
}

fn draw_replay_run_times(runs: &[ReplayRun]) {
    let x = screen_width() - 310.0;
    let y = 100.0;
    let width = 280.0;
    let height = 46.0 + runs.len() as f32 * 43.0;
    draw_rectangle(x, y, width, height, Color::new(0.015, 0.045, 0.065, 0.9));
    draw_rectangle_lines(
        x,
        y,
        width,
        height,
        1.5,
        Color::from_rgba(75, 144, 169, 255),
    );
    draw_text("RUN TIMES", x + 14.0, y + 24.0, 17.0, SKYBLUE);
    for (index, run) in runs.iter().enumerate() {
        let row_y = y + 52.0 + index as f32 * 43.0;
        let color = comparison_color(index);
        draw_rectangle(x + 14.0, row_y - 13.0, 22.0, 22.0, color);
        draw_centered_text(&(index + 1).to_string(), x + 25.0, row_y + 3.0, 12.0, BLACK);
        let compact_label = run.label.split("  |  ").next().unwrap_or(&run.label);
        draw_text(
            compact_label,
            x + 44.0,
            row_y + 1.0,
            11.0,
            Color::from_rgba(205, 225, 233, 255),
        );
        let run_time = run.samples.last().map(|sample| sample.time).unwrap_or(0.0);
        draw_text(
            format_time(run_time),
            x + width - 76.0,
            row_y + 1.0,
            15.0,
            color,
        );
    }
}

pub fn replay_first_person_button_hovered() -> bool {
    let rect = first_person_replay_button_rect();
    let (x, y) = mouse_position();
    x >= rect.x && x <= rect.x + rect.w && y >= rect.y && y <= rect.y + rect.h
}

fn first_person_replay_button_rect() -> Rect {
    Rect::new(screen_width() - 326.0, screen_height() - 73.0, 286.0, 48.0)
}

fn draw_first_person_replay_button() {
    let rect = first_person_replay_button_rect();
    let hovered = replay_first_person_button_hovered();
    draw_rectangle(
        rect.x + 3.0,
        rect.y + 4.0,
        rect.w,
        rect.h,
        Color::new(0.0, 0.0, 0.0, 0.5),
    );
    draw_rectangle(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        Color::new(0.04, 0.11, 0.15, 0.96),
    );
    draw_rectangle_lines(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        if hovered { 3.0 } else { 2.0 },
        if hovered { WHITE } else { SKYBLUE },
    );
    draw_centered_text(
        "CHASE CAM REPLAY",
        rect.x + rect.w * 0.5,
        rect.y + 31.0,
        16.0,
        if hovered { LIME } else { SKYBLUE },
    );
}

pub fn draw_menu_background(map: &SkateMap, route: &[Vec2], ghost: &[GhostSample], elapsed: f32) {
    clear_background(Color::from_rgba(5, 13, 21, 255));
    set_default_camera();
    let marker_world = menu_marker(route, ghost, elapsed).unwrap_or_else(|| {
        map.start_position()
            .map(|start| vec2(start.x, start.z))
            .unwrap_or(Vec2::ZERO)
    });
    let tile = 61.0;
    let layout = ReplayMapLayout {
        x: screen_width() * 0.58 - marker_world.x / TILE_SIZE * tile,
        y: screen_height() * 0.56 - marker_world.y / TILE_SIZE * tile,
        tile,
    };
    draw_replay_map(map, &layout);

    if ghost.len() >= 2 {
        draw_replay_path(ghost, &layout, 0);
    } else if route.len() >= 2 {
        for pair in route.windows(2) {
            let start = layout.world_point(pair[0].x, pair[0].y);
            let end = layout.world_point(pair[1].x, pair[1].y);
            let midpoint = (pair[0] + pair[1]) * 0.5;
            let color = speed_creation_color(menu_speed_quality(map, midpoint));
            draw_line(
                start.x,
                start.y,
                end.x,
                end.y,
                7.0,
                Color::new(0.0, 0.0, 0.0, 0.62),
            );
            draw_line(start.x, start.y, end.x, end.y, 4.0, color);
        }
    }
    let marker = layout.world_point(marker_world.x, marker_world.y);
    for radius in [30.0, 19.0, 11.0] {
        draw_circle_lines(
            marker.x,
            marker.y,
            radius,
            2.0,
            Color::new(0.30, 0.95, 1.0, 0.18),
        );
    }
    draw_circle(marker.x, marker.y, 6.0, WHITE);
    draw_circle_lines(marker.x, marker.y, 11.0, 3.0, SKYBLUE);
    draw_rectangle(
        0.0,
        0.0,
        screen_width(),
        screen_height(),
        Color::new(0.005, 0.028, 0.065, 0.76),
    );
}

fn menu_marker(route: &[Vec2], ghost: &[GhostSample], elapsed: f32) -> Option<Vec2> {
    if ghost.len() >= 2 {
        let progress = (elapsed * 0.055).rem_euclid(1.0) * (ghost.len() - 1) as f32;
        let index = progress.floor() as usize;
        let next = (index + 1).min(ghost.len() - 1);
        let start = vec2(ghost[index].x, ghost[index].z);
        let end = vec2(ghost[next].x, ghost[next].z);
        Some(start.lerp(end, progress.fract()))
    } else if route.len() >= 2 {
        let progress = (elapsed * 0.045).rem_euclid(1.0) * (route.len() - 1) as f32;
        let index = progress.floor() as usize;
        let next = (index + 1).min(route.len() - 1);
        Some(route[index].lerp(route[next], progress.fract()))
    } else {
        None
    }
}

fn menu_speed_quality(map: &SkateMap, point: Vec2) -> f32 {
    map.cell_at_world(vec3(point.x, 0.0, point.y))
        .map(|(_, _, cell)| match cell.kind {
            TileKind::Turn90 | TileKind::Arc { .. } => 0.55,
            TileKind::Turn120 => 0.68,
            TileKind::Turn140 => 0.82,
            TileKind::Turn160 => 0.98,
            TileKind::Boost | TileKind::Jump => 0.95,
            TileKind::Ramp | TileKind::Bridge => 0.65,
            TileKind::Start => 0.18,
            TileKind::Road => 0.32,
            TileKind::Checkpoint => 0.46,
            TileKind::Finish => 0.4,
            TileKind::Snow => 0.04,
        })
        .unwrap_or(0.04)
}

fn draw_replay_map(map: &SkateMap, layout: &ReplayMapLayout) {
    draw_rectangle(
        layout.x - 8.0,
        layout.y - 8.0,
        layout.tile * map.width as f32 + 16.0,
        layout.tile * map.height as f32 + 16.0,
        Color::from_rgba(12, 24, 34, 255),
    );
    let xs = ((-layout.x / layout.tile) as usize)
        ..map
            .width
            .min(((screen_width() - layout.x) / layout.tile).ceil() as usize);
    let zs = ((-layout.y / layout.tile) as usize)
        ..map
            .height
            .min(((screen_height() - layout.y) / layout.tile).ceil() as usize);
    for z in zs.clone() {
        for x in xs.clone() {
            let Some(cell) = map.cell(x, z) else {
                continue;
            };
            let px = layout.x + x as f32 * layout.tile;
            let py = layout.y + z as f32 * layout.tile;
            tile_texture::draw_tile_2d(
                cell.kind,
                cell.rotation,
                cell.mirrored,
                px,
                py,
                layout.tile,
            );
            if cell.kind == TileKind::Checkpoint && layout.tile > 16.0 {
                draw_centered_text(
                    &(u16::from(cell.checkpoint) + 1).to_string(),
                    px + layout.tile * 0.5,
                    py + layout.tile * 0.68,
                    layout.tile * 0.5,
                    WHITE,
                );
            }
        }
    }
    for z in zs {
        for x in xs.clone() {
            let cell = map.cell(x, z).expect("replay map iterates within bounds");
            for edge in Edge::ALL {
                let wall = cell.walls[edge.index()];
                if wall != WallKind::None && wall_edge_is_primary(map, x, z, edge) {
                    draw_topdown_wall(
                        layout.x + x as f32 * layout.tile,
                        layout.y + z as f32 * layout.tile,
                        layout.tile,
                        edge,
                        wall,
                    );
                }
            }
        }
    }
    draw_rectangle_lines(
        layout.x,
        layout.y,
        layout.tile * map.width as f32,
        layout.tile * map.height as f32,
        2.0,
        Color::from_rgba(116, 157, 177, 255),
    );
}

fn draw_topdown_wall(x: f32, y: f32, tile: f32, edge: Edge, kind: WallKind) {
    let (start, end) = match edge {
        Edge::North => (vec2(x, y), vec2(x + tile, y)),
        Edge::East => (vec2(x + tile, y), vec2(x + tile, y + tile)),
        Edge::South => (vec2(x, y + tile), vec2(x + tile, y + tile)),
        Edge::West => (vec2(x, y), vec2(x, y + tile)),
    };
    draw_line(
        start.x,
        start.y,
        end.x,
        end.y,
        if kind == WallKind::Neon { 4.0 } else { 2.5 },
        kind.color(),
    );
}

fn draw_replay_path(samples: &[GhostSample], layout: &ReplayMapLayout, run_index: usize) {
    if samples.is_empty() {
        return;
    }

    let stride = samples.len().div_ceil(MAX_REPLAY_PATH_SEGMENTS).max(1);
    let mut previous_index = 0;
    let mut index = stride.min(samples.len() - 1);
    while index < samples.len() && previous_index < samples.len() - 1 {
        let start_sample = samples[previous_index];
        let end_sample = samples[index];
        let discontinuity = samples[previous_index + 1..=index]
            .iter()
            .any(|s| s.respawn);
        previous_index = index;
        index = (index + stride).min(samples.len() - 1);
        if discontinuity {
            continue;
        }
        let start = layout.world_point(start_sample.x, start_sample.z);
        let end = layout.world_point(end_sample.x, end_sample.z);
        let color =
            speed_creation_color((start_sample.speed_creation + end_sample.speed_creation) * 0.5);
        draw_line(
            start.x,
            start.y,
            end.x,
            end.y,
            7.0,
            comparison_color(run_index).with_alpha(0.48),
        );
        draw_line(start.x, start.y, end.x, end.y, 3.0, color);
    }

    if let Some(first) = samples.first() {
        let start = layout.world_point(first.x, first.z);
        draw_circle(start.x, start.y, 7.0, WHITE);
        draw_circle_lines(start.x, start.y, 11.0, 2.0, WHITE);
    }
    if let Some(last) = samples.last() {
        let finish = layout.world_point(last.x, last.z);
        draw_circle(finish.x, finish.y, 8.0, comparison_color(run_index));
        draw_circle_lines(finish.x, finish.y, 12.0, 2.0, WHITE);
        draw_centered_text(
            &(run_index + 1).to_string(),
            finish.x,
            finish.y - 14.0,
            13.0,
            WHITE,
        );
    }
}

pub fn comparison_color(index: usize) -> Color {
    match index % 8 {
        0 => SKYBLUE,
        1 => PINK,
        2 => GOLD,
        3 => LIME,
        4 => ORANGE,
        5 => VIOLET,
        6 => WHITE,
        _ => Color::from_rgba(64, 255, 203, 255),
    }
}

fn draw_replay_legend(x: f32, y: f32, width: f32) {
    const STEPS: usize = 72;
    let step_width = width / STEPS as f32;
    draw_text("SPEED LOST", x, y - 8.0, 14.0, RED);
    let optimal_width = measure_text("OPTIMAL", None, 14, 1.0).width;
    draw_text("OPTIMAL", x + width - optimal_width, y - 8.0, 14.0, LIME);
    for step in 0..STEPS {
        draw_rectangle(
            x + step as f32 * step_width,
            y,
            step_width + 1.0,
            12.0,
            speed_creation_color(step as f32 / (STEPS - 1) as f32),
        );
    }
    draw_rectangle_lines(x, y, width, 12.0, 1.0, Color::new(1.0, 1.0, 1.0, 0.35));
}

fn speed_creation_color(value: f32) -> Color {
    let value = value.clamp(0.0, 1.0);
    if value < 0.5 {
        blend_color(RED, GOLD, value * 2.0)
    } else {
        blend_color(GOLD, LIME, (value - 0.5) * 2.0)
    }
}

fn blend_color(start: Color, end: Color, amount: f32) -> Color {
    let amount = amount.clamp(0.0, 1.0);
    Color::new(
        start.r + (end.r - start.r) * amount,
        start.g + (end.g - start.g) * amount,
        start.b + (end.b - start.b) * amount,
        1.0,
    )
}

struct ReplayMapLayout {
    x: f32,
    y: f32,
    tile: f32,
}

impl ReplayMapLayout {
    fn world_point(&self, world_x: f32, world_z: f32) -> Vec2 {
        vec2(
            self.x + world_x / TILE_SIZE * self.tile,
            self.y + world_z / TILE_SIZE * self.tile,
        )
    }
}

fn draw_inputs(sample: GhostSample, y: f32) {
    let x = 24.;
    let Some(input) = sample.controls else {
        draw_text_shadow("LEGACY REPLAY  /  NO INPUTS", x, y + 22., 16., LIGHTGRAY);
        return;
    };
    draw_rectangle(x, y, 248., 116., STEEL);
    draw_rectangle(x, y, 248., 3., CYAN);
    draw_text("INPUTS", x + 10., y + 23., 16., WHITE);
    draw_text("TURN  /  DEG/S", x + 116., y + 23., 15., CYAN);
    let field = |offset: f32, top: f32, width: f32, text: &str, active: bool| {
        draw_rectangle(
            x + offset,
            y + top,
            width,
            35.,
            if active {
                MINT
            } else {
                color_u8!(30, 54, 77, 255)
            },
        );
        draw_centered_text(
            text,
            x + offset + width * 0.5,
            y + top + 23.,
            18.,
            if active { BLACK } else { LIGHTGRAY },
        );
    };
    field(97., 33., 54., "W", input.up);
    field(97., 72., 54., "S", input.down);
    let rate = input.degrees_per_second;
    for (left, offset, value) in [(true, 9., -rate), (false, 155., rate)] {
        field(
            offset,
            72.,
            84.,
            &format!("{:.1}", value.max(0.)),
            value > 0.,
        );
        draw_centered_text(
            if left { "LEFT" } else { "RIGHT" },
            x + offset + 42.,
            y + 60.,
            15.,
            if value > 0. { MINT } else { LIGHTGRAY },
        );
    }
}

pub fn draw_replay_hud(sample: GhostSample, label: &str, duration: f32, complete: bool) {
    set_default_camera();
    draw_inputs(sample, screen_height() - 232.);
    draw_text_shadow("REPLAY", 30.0, 46.0, 32.0, SKYBLUE);
    draw_text(
        label,
        31.0,
        70.0,
        15.0,
        Color::from_rgba(166, 199, 214, 255),
    );
    draw_text_shadow(
        &format!("{:05.1}", sample.speed * 3.6),
        screen_width() - 210.0,
        48.0,
        34.0,
        speed_creation_color(sample.speed_creation),
    );
    let speed = format!("{:05.1}", sample.speed * 3.6);
    let speed_width = measure_text(&speed, None, 34, 1.0).width;
    draw_text(
        "KM/H",
        (screen_width() - 210.0 + speed_width + 10.0).max(screen_width() - 88.0),
        47.0,
        16.0,
        LIGHTGRAY,
    );
    draw_text_shadow(
        &format_time(sample.time),
        screen_width() - 210.0,
        79.0,
        22.0,
        WHITE,
    );

    let meter_width = 420.0_f32.min(screen_width() * 0.46);
    let meter_x = (screen_width() - meter_width) * 0.5;
    let meter_y = screen_height() - 78.0;
    draw_rectangle(
        meter_x,
        meter_y,
        meter_width,
        24.0,
        Color::new(0.015, 0.035, 0.055, 0.78),
    );
    draw_rectangle(
        meter_x + 3.0,
        meter_y + 3.0,
        (meter_width - 6.0) * sample.speed_creation,
        7.0,
        speed_creation_color(sample.speed_creation),
    );
    draw_centered_text(
        if sample.speed_creation >= 0.88 {
            "OPTIMAL SPEED CREATION"
        } else if sample.speed_creation >= 0.55 {
            "BUILDING SPEED"
        } else {
            "SPEED LOST"
        },
        screen_width() * 0.5,
        meter_y - 9.0,
        15.0,
        speed_creation_color(sample.speed_creation),
    );

    let timeline_y = screen_height() - 38.0;
    let timeline_width = screen_width() - 48.0;
    draw_rectangle(
        24.0,
        timeline_y,
        timeline_width,
        4.0,
        Color::new(0.3, 0.42, 0.48, 0.5),
    );
    let progress = if duration > 0.0 {
        (sample.time / duration).clamp(0.0, 1.0)
    } else {
        1.0
    };
    draw_rectangle(24.0, timeline_y, timeline_width * progress, 4.0, SKYBLUE);
    draw_text(
        if complete {
            "Replay complete   R/Space: route overview again   Esc: main menu"
        } else {
            "Left/Right: seek 1s   R/Space: route overview   Esc: main menu"
        },
        24.0,
        screen_height() - 14.0,
        14.0,
        Color::from_rgba(154, 183, 197, 255),
    );
}

pub struct HudState<'a> {
    pub elapsed: f32,
    pub gates: &'a Gates,
    pub map: &'a SkateMap,
    pub run_started: bool,
    pub carve: bool,
    pub ghost: Option<GhostSample>,
}

pub fn draw_play_hud(player: &Player, state: HudState) {
    set_default_camera();
    let width = screen_width();
    let height = screen_height();

    let open = state.gates.open(state.elapsed);
    let tint = if open { MINT } else { AMBER };
    let panel = Color::new(0.018, 0.062, 0.13, 0.9);
    draw_rectangle(22., 22., 208., 98., panel);
    draw_rectangle(22., 22., 4., 98., CYAN);
    draw_text(
        if state.run_started {
            "TIME TRIAL"
        } else {
            "W   /   SKATE TO START"
        },
        40.,
        46.,
        16.,
        CYAN,
    );
    draw_text(format_time(state.elapsed), 38., 82., 42., WHITE);
    draw_text(
        format!(
            "GATES    {} / {}",
            state.gates.splits.len(),
            state.gates.total
        ),
        40.,
        108.,
        19.,
        tint,
    );
    let x = width - 232.;
    draw_rectangle(x, 22., 210., 177., panel);
    draw_rectangle(x, 22., 210., 3., tint);
    draw_centered_text(
        if open {
            "FINISH OPEN"
        } else {
            "GATES   /   ANY ORDER"
        },
        x + 105.,
        49.,
        17.,
        tint,
    );
    let pos = |i| vec2((i % state.map.width) as f32, (i / state.map.width) as f32) + 0.5;
    let here = vec2(player.position.x, player.position.z) / TILE_SIZE;
    let mut min = here;
    let mut max = here;
    for &i in &state.gates.track {
        min = min.min(pos(i));
        max = max.max(pos(i));
    }
    let scale = (185. / (max.x - min.x + 1.)).min(126. / (max.y - min.y + 1.));
    let point = |p: Vec2| vec2(x + 105., 124.) + (p - (min + max) * 0.5) * scale;
    for &i in &state.gates.track {
        let p = point(pos(i)) - scale * 0.5;
        let tint = match state.map.cells[i].kind {
            TileKind::Jump => color_u8!(255, 102, 69, 255),
            TileKind::Bridge | TileKind::Ramp => color_u8!(175, 125, 255, 255),
            TileKind::Boost => CYAN,
            _ => color_u8!(75, 119, 157, 255),
        };
        draw_rectangle(p.x, p.y, scale + 0.5, scale + 0.5, tint);
    }
    for &i in &state.gates.track {
        let p = point(pos(i));
        match state.map.cells[i].kind {
            TileKind::Checkpoint => {
                if state.gates.collected(i, state.elapsed) {
                    draw_circle_lines(p.x, p.y, 4., 2., MINT);
                } else {
                    draw_circle(p.x, p.y, 4., AMBER);
                }
            }
            TileKind::Finish => {
                draw_rectangle(p.x - 4., p.y - 4., 8., 8., if open { MINT } else { PINK })
            }
            _ => {}
        }
    }
    if let Some(ghost) = state.ghost {
        let p = point(vec2(ghost.x, ghost.z) / TILE_SIZE);
        draw_circle(p.x, p.y, 4., CYAN);
    }
    let p = point(here);
    let dir = vec2(player.yaw.cos(), player.yaw.sin());
    draw_circle(p.x, p.y, 7., STEEL);
    draw_triangle(
        p + dir * 9.,
        p - dir * 4. + dir.perp() * 5.,
        p - dir * 4. - dir.perp() * 5.,
        WHITE,
    );
    draw_rectangle(width - 228., height - 117., 206., 76., panel);
    draw_text(
        format!("{:05.1}", player.speed() * 3.6),
        width - 214.,
        height - 74.,
        40.,
        WHITE,
    );
    draw_text("KM/H", width - 80., height - 74., 16., CYAN);
    draw_rectangle(
        width - 212.,
        height - 61.,
        174. * (player.speed() / icebound::physics::MAX_SPEED).min(1.),
        5.,
        CYAN,
    );
    if state.run_started && state.carve {
        draw_carve_meter(player.carve, width * 0.5, height - 66.0);
    } else if !state.run_started {
        draw_centered_notice(
            "READY",
            if open {
                "Cross the finish line to set a time"
            } else {
                "Cross every amber gate in any order, then finish"
            },
            CYAN,
        );
    }
    draw_text_shadow(
        "R   Retry     B   Respawn     G   Ghost     H   Help     F8   Sound     Esc   Menu",
        24.,
        height - 16.,
        16.,
        WHITE,
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FinishAction {
    Retry,
    Replay,
    Next,
}

fn finish_buttons(has_next: bool) -> impl Iterator<Item = (FinishAction, Rect)> {
    let n = if has_next { 3 } else { 2 };
    let width = 510. / n as f32;
    let left = screen_width() * 0.5 - 255.;
    let top = screen_height() * 0.5 + 66.;
    [
        FinishAction::Retry,
        FinishAction::Replay,
        FinishAction::Next,
    ]
    .into_iter()
    .take(n)
    .enumerate()
    .map(move |(i, action)| {
        (
            action,
            Rect::new(left + width * i as f32 + 4., top, width - 8., 48.),
        )
    })
}

pub fn finish_click(has_next: bool) -> Option<FinishAction> {
    if !is_mouse_button_pressed(MouseButton::Left) {
        return None;
    }
    let mouse = Vec2::from(mouse_position());
    finish_buttons(has_next).find_map(|(action, r)| r.contains(mouse).then_some(action))
}

pub struct FinishProgress {
    pub campaign: Option<&'static crate::map::DefaultMapSpec>,
    pub next: Option<usize>,
    pub unlocked: Option<usize>,
    pub age: f32,
}

fn finish_delta(elapsed: f32, best: f32) -> (String, Color) {
    let gap = elapsed - best;
    if gap.abs() < 0.005 {
        ("0.00".to_owned(), LIGHTGRAY)
    } else {
        (format!("{gap:+.2}"), if gap < 0. { MINT } else { RED })
    }
}

#[test]
fn finish_delta_uses_signed_hundredths_and_direction_colors() {
    assert_eq!(finish_delta(12.89, 13.), ("-0.11".into(), MINT));
    assert_eq!(finish_delta(13.11, 13.), ("+0.11".into(), RED));
    assert_eq!(finish_delta(13., 13.), ("0.00".into(), LIGHTGRAY));
}

pub fn draw_finish(
    name: &str,
    elapsed: f32,
    best: Option<f32>,
    gates: usize,
    speed: f32,
    progress: FinishProgress,
) {
    set_default_camera();
    let x = screen_width() * 0.5;
    let y = screen_height() * 0.5 - 181.;
    let FinishProgress {
        campaign,
        next,
        unlocked,
        age,
    } = progress;
    let medal = campaign.and_then(|spec| Medal::earned(spec, elapsed));
    let award = medal.map_or(
        if campaign.is_some() {
            "NO MEDAL"
        } else {
            "CUSTOM COURSE"
        },
        Medal::title,
    );
    let color = medal.map_or(CYAN, Medal::color);
    draw_rectangle(
        0.,
        0.,
        screen_width(),
        screen_height(),
        Color::new(0.01, 0.03, 0.08, 0.46),
    );
    draw_rectangle(x - 274., y, 548., 362., STEEL);
    draw_rectangle(x - 274., y, 548., 5., color);
    if let Some(medal) = medal {
        let radius = ((y - 8.) / 3.25).clamp(12., 48.);
        medal.reveal(vec2(x, y - radius * 1.45), age, radius);
    }
    draw_centered_text(
        &format!("{}   /   {}", name.to_uppercase(), award),
        x,
        y + 42.,
        21.,
        color,
    );
    draw_centered_text("COURSE COMPLETE", x, y + 81., 31., WHITE);
    draw_centered_text(&format_time(elapsed), x, y + 143., 66., WHITE);
    if let Some(t) = best {
        let label = if elapsed < t {
            "NEW LOCAL RECORD".to_owned()
        } else {
            format!("LOCAL RECORD    {}", format_time(t))
        };
        let (gap, tint) = finish_delta(elapsed, t);
        let label_width = measure_text(&label, None, 22, 1.).width;
        let gap_width = measure_text(&gap, None, 28, 1.).width;
        let left = x - (label_width + 24. + gap_width) * 0.5;
        draw_text(&label, left, y + 179., 22., WHITE);
        draw_text(&gap, left + label_width + 24., y + 180., 28., tint);
    } else {
        draw_centered_text("FIRST LOCAL RECORD", x, y + 179., 22., MINT);
    }
    draw_centered_text(
        &format!(
            "{gates} {} cleared     /     {:.1} km/h at finish",
            if gates == 1 { "gate" } else { "gates" },
            speed * 3.6
        ),
        x,
        y + 215.,
        18.,
        WHITE,
    );
    draw_rectangle(x - 274., y + 231., 548., 131., Color::new(0., 0., 0., 0.28));
    for (action, r) in finish_buttons(next.is_some()) {
        let hover = r.contains(Vec2::from(mouse_position()));
        let label = match action {
            FinishAction::Retry => "RETRY    R",
            FinishAction::Replay => "VIEW REPLAY    V",
            FinishAction::Next => "NEXT MAP    ENTER",
        };
        let primary = action == FinishAction::Next;
        let fill = if primary { MINT } else { STEEL };
        draw_rectangle(r.x, r.y, r.w, r.h, if hover { WHITE } else { fill });
        draw_rectangle_lines(r.x, r.y, r.w, r.h, 2., if primary { MINT } else { CYAN });
        draw_centered_text(
            label,
            r.x + r.w * 0.5,
            r.y + 30.,
            17.,
            if hover || primary { STEEL } else { WHITE },
        );
    }
    if let Some(index) = unlocked {
        let pulse = (age * 5.).cos() * 0.08 + 0.2;
        draw_rectangle(x - 251., y + 302., 502., 26., MINT.with_alpha(pulse));
        padlock(vec2(x - 231., y + 316.), 8., true, MINT);
        draw_centered_text(
            &format!(
                "MAP UNLOCKED   /   {:02}   {}",
                index + 1,
                crate::map::DEFAULT_MAPS[index].name
            ),
            x,
            y + 321.,
            18.,
            MINT,
        );
    } else if let Some(index) = next {
        draw_centered_text(
            &format!(
                "Up next: {:02}   /   {}",
                index + 1,
                crate::map::DEFAULT_MAPS[index].name
            ),
            x,
            y + 321.,
            17.,
            MINT,
        );
    }
    draw_centered_text(
        if cfg!(target_arch = "wasm32") {
            "F6  Download replay    L  Leaderboard    Esc  Menu"
        } else {
            "L   Leaderboard       Esc   Map menu"
        },
        x,
        y + 345.,
        16.,
        CYAN,
    );
}

pub fn draw_centered_notice(title: &str, subtitle: &str, color: Color) {
    set_default_camera();
    let width = 500.0_f32.min(screen_width() - 50.0);
    let x = (screen_width() - width) * 0.5;
    // High enough to leave the skater in view.
    let y = screen_height() * 0.2;
    draw_rectangle(x, y, width, 110.0, Color::new(0.015, 0.035, 0.055, 0.86));
    draw_rectangle_lines(x, y, width, 110.0, 2.0, color);
    draw_centered_text(title, screen_width() * 0.5, y + 44.0, 30.0, color);
    draw_centered_text(
        subtitle,
        screen_width() * 0.5,
        y + 78.0,
        18.0,
        Color::from_rgba(210, 228, 235, 255),
    );
}

pub fn draw_toast(message: &str, ttl: f32) {
    if ttl <= 0.0 {
        return;
    }
    set_default_camera();
    let width = measure_text(message, None, 18, 1.0).width + 40.0;
    let x = (screen_width() - width) * 0.5;
    draw_rectangle(
        x,
        92.0,
        width,
        37.0,
        Color::new(0.02, 0.06, 0.08, (ttl * 2.0).min(0.92)),
    );
    draw_centered_text(message, screen_width() * 0.5, 117.0, 18.0, WHITE);
}

pub fn draw_overlay_panel(title: &str, lines: &[String], footer: &str) {
    set_default_camera();
    let width = 620.0_f32.min(screen_width() - 60.0);
    let height = (92.0 + lines.len() as f32 * 31.0).min(screen_height() - 100.0);
    let x = (screen_width() - width) * 0.5;
    let y = (screen_height() - height) * 0.5;
    draw_rectangle(
        0.0,
        0.0,
        screen_width(),
        screen_height(),
        Color::new(0.005, 0.015, 0.025, 0.64),
    );
    draw_rectangle(x, y, width, height, Color::new(0.025, 0.07, 0.105, 0.98));
    draw_rectangle_lines(
        x,
        y,
        width,
        height,
        2.0,
        Color::from_rgba(91, 179, 207, 255),
    );
    draw_text_shadow(title, x + 28.0, y + 40.0, 28.0, SKYBLUE);
    for (index, line) in lines.iter().enumerate() {
        draw_text(
            line,
            x + 30.0,
            y + 76.0 + index as f32 * 31.0,
            18.0,
            Color::from_rgba(211, 229, 236, 255),
        );
    }
    draw_text(
        footer,
        x + 30.0,
        y + height - 20.0,
        14.0,
        Color::from_rgba(139, 174, 191, 255),
    );
}

fn draw_carve_meter(rating: CarveRating, center_x: f32, y: f32) {
    let width = 410.0_f32.min(screen_width() * 0.42);
    let x = center_x - width * 0.5;
    draw_rectangle(
        x - 12.,
        y - 36.,
        width + 24.,
        65.,
        Color::new(0.01, 0.04, 0.09, 0.86),
    );
    draw_text("WIDE", x, y - 14., 14., LIGHTGRAY);
    draw_text("TIGHT", x + width - 40., y - 14., 14., LIGHTGRAY);
    draw_centered_text(rating.label(), center_x, y - 14., 17., WHITE);
    const STEPS: usize = 101;
    let step = width / STEPS as f32;
    for i in 0..STEPS {
        let ratio = 2. * i as f32 / (STEPS - 1) as f32;
        draw_rectangle(x + i as f32 * step, y, step + 0.5, 14., carve_color(ratio));
    }
    let marker = x + width * rating.turn_ratio.clamp(0., 2.) * 0.5;
    draw_line(marker, y - 6., marker, y + 20., 7., BLACK);
    draw_line(marker, y - 5., marker, y + 19., 3., WHITE);
}

fn carve_color(ratio: f32) -> Color {
    speed_creation_color(1. - (ratio - 1.).abs())
}

#[cfg(test)]
#[test]
fn carve_gradient_mirrors_replay_colors_around_ideal() {
    for (offset, expected) in [(0., LIME), (0.5, GOLD), (1., RED)] {
        for ratio in [1. - offset, 1. + offset] {
            assert_eq!(
                <[u8; 4]>::from(carve_color(ratio)),
                <[u8; 4]>::from(expected)
            );
        }
    }
}

fn draw_text_shadow(text: &str, x: f32, y: f32, size: f32, color: Color) {
    draw_text(text, x + 2.0, y + 3.0, size, Color::new(0.0, 0.0, 0.0, 0.7));
    draw_text(text, x, y, size, color);
}

fn draw_centered_text(text: &str, x: f32, y: f32, size: f32, color: Color) {
    let width = measure_text(text, None, size as u16, 1.0).width;
    draw_text(text, x - width * 0.5, y, size, color);
}

pub fn format_time(seconds: f32) -> String {
    let centiseconds = (seconds * 100.0).max(0.0).round() as u32;
    let minutes = centiseconds / 6_000;
    let seconds = (centiseconds / 100) % 60;
    let centiseconds = centiseconds % 100;
    format!("{minutes:02}:{seconds:02}.{centiseconds:02}")
}
