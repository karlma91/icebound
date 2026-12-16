use glam::{Vec2, Vec3, vec2, vec3};

use crate::map::{PLAYER_RADIUS, SkateMap, TILE_SIZE, TileKind, tile_forward};

const BASE_ACCELERATION: f32 = 24.0;
const W_SPEED_LIMIT: f32 = 50.0 / 3.6; // 50 km/h in simulation units (m/s)
const TURN_ACCELERATION: f32 = 10.0;
pub const MAX_SPEED: f32 = 1000. / 3.6;
const MIN_SPEED_FOR_TURN_RATING: f32 = 3.0;
const BOOST_SPEED: f32 = 8.0;
const TURN_RESPONSE_SMOOTHING: f32 = 2.4;
const SHARP_TURN_START: f32 = 2.8;
const SHARP_TURN_RAMP: f32 = 0.3;
const TURN_GAIN_WIDTH: f32 = 2.6;
const PERFECT_TURN_HALF_WIDTH: f32 = 0.18;
// Cosine of the largest gap (about 1 degree) between travel and blade that
// still counts as the edge already being set.
const EDGE_ALIGNED: f32 = 0.9998;

#[derive(Clone, Copy, Debug, Default)]
pub struct MovementInput {
    pub forward: f32,
    pub yaw_delta: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct CarveRating {
    pub score: f32,
    pub actual_rate: f32,
    pub ideal_rate: f32,
    pub turn_ratio: f32,
    pub speed_gain: f32,
    pub turn_direction: f32,
    pub sharp_exposure: f32,
    pub active: bool,
}

impl Default for CarveRating {
    fn default() -> Self {
        Self {
            score: 0.0,
            actual_rate: 0.0,
            ideal_rate: 0.0,
            turn_ratio: 0.0,
            speed_gain: 0.0,
            turn_direction: 0.0,
            sharp_exposure: 0.0,
            active: false,
        }
    }
}

impl CarveRating {
    pub fn label(self) -> &'static str {
        if !self.active {
            return "SET YOUR EDGE";
        }
        if self.speed_gain < 0.0 && self.turn_ratio > SHARP_TURN_START {
            "EDGE SCRUB"
        } else if (self.turn_ratio - 1.).abs() <= PERFECT_TURN_HALF_WIDTH {
            "PERFECT CARVE"
        } else if self.turn_ratio > 1.0 {
            "WIDEN TURN"
        } else {
            "TIGHTEN TURN"
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Player {
    pub position: Vec3,
    pub vertical_speed: f32,
    pub velocity: Vec2,
    pub yaw: f32,
    pub pitch: f32,
    pub carve: CarveRating,
    pub last_boost_cell: Option<(usize, usize)>,
}

impl Player {
    pub fn spawn(map: &SkateMap) -> Self {
        Self {
            vertical_speed: 0.,
            position: map
                .start_position()
                .expect("validated maps always contain a start"),
            velocity: Vec2::ZERO,
            yaw: map.spawn_yaw,
            pitch: 0.0,
            carve: CarveRating::default(),
            last_boost_cell: None,
        }
    }

    pub fn view_forward(&self) -> Vec3 {
        vec3(
            self.yaw.cos() * self.pitch.cos(),
            self.pitch.sin(),
            self.yaw.sin() * self.pitch.cos(),
        )
        .normalize()
    }

    pub fn speed(&self) -> f32 {
        self.velocity.length()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct StepResult {
    pub boosted: bool,
    pub wall_impact: f32,
}

pub fn simulate_player(
    player: &mut Player,
    map: &SkateMap,
    input: MovementInput,
    delta: f32,
) -> StepResult {
    simulate_motion(player, map, input, delta, crate::race::RULES)
}

pub(crate) fn simulate_motion(
    player: &mut Player,
    map: &SkateMap,
    input: MovementInput,
    delta: f32,
    rules: u16,
) -> StepResult {
    let speed_limit = if rules < 4 { 72. } else { MAX_SPEED };
    let delta = delta.clamp(0.0, 1.0 / 20.0);
    if delta <= 0.0 {
        return StepResult::default();
    }

    let previous = player.position;
    let cell_kind = map.surface_at(previous);
    let (surface_accel, rolling_drag) = if player.vertical_speed != 0. {
        (0., 0.)
    } else {
        surface_parameters(cell_kind)
    };

    // Keep race math independent of the host's trigonometric library.
    let (sin, cos) = libm::sincosf(player.yaw);
    let forward = vec2(cos, sin);
    let braking = input.forward < 0. && rules != 2;
    let wish_direction = if braking {
        // Retain 10% per second, without redirecting momentum toward the camera.
        player.velocity *= libm::expf(-std::f32::consts::LN_10 * delta);
        if player.speed() < 0.1 {
            player.velocity = Vec2::ZERO;
        }
        Vec2::ZERO
    } else {
        (forward * input.forward).normalize_or_zero()
    };
    if rules >= 5 && wish_direction.length_squared() > 0.0 {
        // Setting the edge again after coasting only keeps the momentum that
        // already runs along the blade. This tick's own steering is excluded,
        // so holding W through a carve is unaffected.
        let speed = player.speed();
        if speed > 0.0 {
            let (sin, cos) = libm::sincosf(player.yaw - input.yaw_delta);
            let along = player.velocity.dot(vec2(cos, sin)) / speed;
            if along < EDGE_ALIGNED {
                player.velocity *= along.max(0.0);
            }
        }
    }
    let previous_velocity_angle = libm::atan2f(player.velocity.y, player.velocity.x);
    let entry_speed = player.speed();
    if wish_direction.length_squared() > 0.0 {
        if entry_speed < W_SPEED_LIMIT {
            align_and_accelerate_to_w_limit(
                &mut player.velocity,
                wish_direction,
                BASE_ACCELERATION * surface_accel,
                delta,
            );
        } else {
            player.velocity = wish_direction * entry_speed;
        }
    }

    let speed_before_drag = player.speed();
    let raw_ideal_rate = ideal_turn_rate(speed_before_drag);
    let actual_signed_rate = input.yaw_delta / delta;
    let velocity_angle = libm::atan2f(player.velocity.y, player.velocity.x);
    let heading_change = if player.velocity.length_squared() > f32::EPSILON {
        (velocity_angle - previous_velocity_angle + std::f32::consts::PI)
            .rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI
    } else {
        0.0
    };
    let heading_signed_rate = heading_change / delta;
    let signed_turn_rate = if actual_signed_rate.abs() >= 0.08 {
        actual_signed_rate
    } else {
        heading_signed_rate
    };
    let raw_turn_rate = actual_signed_rate.abs().max(heading_change.abs() / delta);
    let turning = player.vertical_speed == 0.
        && speed_before_drag >= MIN_SPEED_FOR_TURN_RATING
        && raw_turn_rate >= 0.08
        && wish_direction.length_squared() > 0.0
        && input.forward > 0.0;
    if turning {
        let filter = 1.0 - libm::expf(-TURN_RESPONSE_SMOOTHING * delta);
        let measured_rate = lerp(player.carve.actual_rate, raw_turn_rate, filter);
        let ideal_rate = if player.carve.ideal_rate > 0.0 {
            lerp(player.carve.ideal_rate, raw_ideal_rate, filter * 0.55)
        } else {
            raw_ideal_rate
        };
        let raw_ratio = if raw_ideal_rate > 0.0 {
            raw_turn_rate / raw_ideal_rate
        } else {
            1.0
        };
        let ratio = if ideal_rate > 0.0 {
            measured_rate / ideal_rate
        } else {
            1.0
        };
        let raw_score = turn_response(ratio);
        let score = lerp(player.carve.score, raw_score, filter * 0.7);
        let mut raw_speed_gain = 0.0;
        let direction = signed_turn_rate.signum();
        let previous_direction = player.carve.turn_direction;
        let reversed =
            previous_direction != 0.0 && direction != 0.0 && previous_direction != direction;
        let sharp_exposure = if reversed || raw_ratio <= SHARP_TURN_START {
            0.0
        } else {
            (player.carve.sharp_exposure + delta).min(SHARP_TURN_RAMP)
        };

        if raw_ratio > SHARP_TURN_START && sharp_exposure >= SHARP_TURN_RAMP * 0.45 {
            let exposure = (sharp_exposure / SHARP_TURN_RAMP).clamp(0.0, 1.0);
            let loss_rate = sharp_turn_loss_rate(raw_ratio) * exposure;
            // Starting acceleration must not cancel sustained edge scrub.
            player.velocity = wish_direction * entry_speed * (1.0 - loss_rate * delta).max(0.1);
            raw_speed_gain = -player.velocity.length() * loss_rate;
        } else if score > 0.35 && speed_before_drag >= MIN_SPEED_FOR_TURN_RATING {
            let fast_turn_bonus = 0.7 + ratio.clamp(0.0, SHARP_TURN_START) * 0.6;
            raw_speed_gain = TURN_ACCELERATION * score * score * fast_turn_bonus;
            let direction = player.velocity.normalize_or_zero();
            let remaining = (speed_limit - player.velocity.length()).max(0.0);
            player.velocity += direction * (raw_speed_gain * delta).min(remaining);
        }
        let speed_gain = lerp(player.carve.speed_gain, raw_speed_gain, filter * 0.55);

        player.carve = CarveRating {
            score,
            actual_rate: measured_rate,
            ideal_rate,
            turn_ratio: ratio,
            speed_gain,
            turn_direction: direction,
            sharp_exposure,
            active: true,
        };
    } else {
        let decay = 1.0 - libm::expf(-TURN_RESPONSE_SMOOTHING * 0.45 * delta);
        player.carve = CarveRating {
            score: player.carve.score * (1.0 - delta * 4.0),
            actual_rate: lerp(player.carve.actual_rate, 0.0, decay),
            ideal_rate: lerp(player.carve.ideal_rate, raw_ideal_rate, decay),
            turn_ratio: lerp(player.carve.turn_ratio, 0.0, decay),
            speed_gain: lerp(player.carve.speed_gain, 0.0, decay),
            turn_direction: 0.0,
            sharp_exposure: lerp(player.carve.sharp_exposure, 0.0, decay),
            active: player.carve.active && player.carve.score > 0.04,
        };
    }

    let drag_factor = 1.0 - (rolling_drag * delta);
    player.velocity *= drag_factor.max(0.0);
    if player.velocity.length() > speed_limit {
        player.velocity = player.velocity.normalize() * speed_limit;
    }

    let mut result = StepResult::default();
    move_with_collision(
        player,
        map,
        vec3(player.velocity.x * delta, 0.0, player.velocity.y * delta),
        &mut result,
    );

    update_height(player, map, previous, delta);
    if let Some((x, z, cell)) = map.cell_at_world(player.position) {
        if cell.kind == TileKind::Boost
            && player.position.y == 0.
            && cell.on_lane(player.position - SkateMap::tile_center(x, z))
        {
            if !braking && player.last_boost_cell != Some((x, z)) && !player.velocity.is_nan() {
                if player.velocity.length_squared() > 0.01 {
                    let forward = player.velocity.normalize();
                    let added = (speed_limit - player.velocity.length()).min(BOOST_SPEED);
                    player.velocity += forward * added;
                } else {
                    player.velocity = forward * BOOST_SPEED;
                }
                result.boosted = true;
            }
            player.last_boost_cell = Some((x, z));
        } else {
            player.last_boost_cell = None;
        }
    }

    result
}

fn update_height(player: &mut Player, map: &SkateMap, from: Vec3, dt: f32) {
    let Some((x, z, cell)) = map.cell_at_world(player.position) else {
        return;
    };
    let (low, high) = cell.kind.heights();
    let offset = player.position - SkateMap::tile_center(x, z);
    let t = 0.5 + offset.dot(tile_forward(cell.rotation)) / TILE_SIZE;
    let surface = if high > 0. && cell.on_lane(offset) {
        low + (high - low) * t
    } else {
        0.
    };
    if player.vertical_speed == 0. && (from.y - surface).abs() <= 0.8 {
        player.position.y = surface;
        return;
    }
    if let Some((a, b, old)) = map.cell_at_world(from)
        && old.kind == TileKind::Jump
        && (a, b) != (x, z)
        && (SkateMap::tile_center(x, z) - SkateMap::tile_center(a, b))
            .dot(tile_forward(old.rotation))
            > 0.
        && from.y > 3.5
        && player.vertical_speed == 0.
    {
        let along = (player.position - from).dot(tile_forward(old.rotation)) / dt;
        if along > 0. {
            player.vertical_speed = (along * 0.23).min(10.);
        }
    }
    // Only land from above. Crossing the lower road never snaps up to the deck.
    let floor = if from.y + 0.001 >= surface {
        surface
    } else {
        0.
    };
    player.vertical_speed -= 18. * dt;
    player.position.y += player.vertical_speed * dt;
    if player.position.y <= floor {
        player.position.y = floor;
        player.vertical_speed = 0.;
    }
}

fn align_and_accelerate_to_w_limit(
    velocity: &mut Vec2,
    direction: Vec2,
    acceleration: f32,
    dt: f32,
) {
    let speed = (velocity.length() + acceleration * dt).min(W_SPEED_LIMIT);
    *velocity = direction * speed;
}

fn lerp(start: f32, end: f32, amount: f32) -> f32 {
    start + (end - start) * amount.clamp(0.0, 1.0)
}

fn surface_parameters(kind: TileKind) -> (f32, f32) {
    match kind {
        TileKind::Snow => (0.55, 0.85),
        TileKind::Boost => (1.05, 0.0),
        TileKind::Road
        | TileKind::Ramp
        | TileKind::Bridge
        | TileKind::Jump
        | TileKind::Turn90
        | TileKind::Turn120
        | TileKind::Turn140
        | TileKind::Turn160
        | TileKind::Arc { .. }
        | TileKind::Start
        | TileKind::Checkpoint
        | TileKind::Finish => (1.0, 0.0),
    }
}

pub fn ideal_turn_rate(speed: f32) -> f32 {
    1.38 * (2.35 / (1.0 + speed * 0.075)).clamp(0.42, 2.35)
}

pub fn turn_response(ratio: f32) -> f32 {
    let distance = (ratio - 1.0).abs();
    if distance <= PERFECT_TURN_HALF_WIDTH {
        1.0
    } else {
        (1.0 - (distance - PERFECT_TURN_HALF_WIDTH) / TURN_GAIN_WIDTH).clamp(0.0, 1.0)
    }
}

fn sharp_turn_loss_rate(ratio: f32) -> f32 {
    if ratio <= SHARP_TURN_START {
        return 0.0;
    }
    ((ratio - SHARP_TURN_START) * 1.15).min(2.6)
}

fn move_with_collision(
    player: &mut Player,
    map: &SkateMap,
    movement: Vec3,
    result: &mut StepResult,
) {
    let longest_axis = movement.x.abs().max(movement.z.abs());
    let step_count = (longest_axis / (PLAYER_RADIUS * 0.45)).ceil().max(1.0) as usize;
    let mut step = movement / step_count as f32;

    for _ in 0..step_count {
        if step.x != 0.0 {
            let start_x = player.position.x;
            let candidate_x = start_x + step.x;
            if map.collides_circle(candidate_x, player.position.z, PLAYER_RADIUS) {
                let safe = binary_search_axis(map, player.position.z, start_x, candidate_x, true);
                player.position.x = safe;
                result.wall_impact = result.wall_impact.max(player.velocity.x.abs());
                player.velocity.x = 0.0;
                step.x = 0.0;
            } else {
                player.position.x = candidate_x;
            }
        }

        if step.z != 0.0 {
            let start_z = player.position.z;
            let candidate_z = start_z + step.z;
            if map.collides_circle(player.position.x, candidate_z, PLAYER_RADIUS) {
                let safe = binary_search_axis(map, player.position.x, start_z, candidate_z, false);
                player.position.z = safe;
                result.wall_impact = result.wall_impact.max(player.velocity.y.abs());
                player.velocity.y = 0.0;
                step.z = 0.0;
            } else {
                player.position.z = candidate_z;
            }
        }
    }
}

fn binary_search_axis(map: &SkateMap, fixed: f32, start: f32, target: f32, moving_x: bool) -> f32 {
    let mut low = 0.0;
    let mut high = 1.0;
    for _ in 0..10 {
        let fraction = (low + high) * 0.5;
        let candidate = start + (target - start) * fraction;
        let collides = if moving_x {
            map.collides_circle(candidate, fixed, PLAYER_RADIUS)
        } else {
            map.collides_circle(fixed, candidate, PLAYER_RADIUS)
        };
        if collides {
            high = fraction;
        } else {
            low = fraction;
        }
    }
    start + (target - start) * low
}

#[cfg(test)]
mod tests {
    use crate::map::{Edge, WallKind};

    use super::*;

    fn open_map() -> SkateMap {
        let mut map = SkateMap::blank(12, 12, "physics");
        for z in 1..11 {
            for x in 1..11 {
                map.set(x, z, TileKind::Road);
            }
        }
        map.set(2, 8, TileKind::Start);
        map.set(9, 2, TileKind::Finish);
        map
    }

    #[test]
    fn overpass_supports_both_levels_and_descends_to_ice() {
        let mut map = open_map();
        for z in [3, 4, 6, 7] {
            map.set_rotated(5, z, TileKind::Road, 1);
        }
        map.set_rotated(4, 5, TileKind::Ramp, 0);
        map.set_rotated(5, 5, TileKind::Bridge, 0);
        map.set_rotated(6, 5, TileKind::Ramp, 2);
        for (start, velocity, top) in [
            ((3, 5), vec2(40., 0.), 8.),
            ((7, 5), vec2(-40., 0.), 8.),
            ((5, 3), vec2(0., 40.), 0.),
        ] {
            let mut p = Player::spawn(&map);
            p.position = SkateMap::tile_center(start.0, start.1);
            p.velocity = velocity;
            for i in 1..=480 {
                simulate_player(&mut p, &map, MovementInput::default(), 1. / 120.);
                if i == 240 {
                    assert_eq!(p.position.y, top);
                }
            }
            assert_eq!(p.position.y, 0.);
            assert_eq!(p.vertical_speed, 0.);
            assert_eq!(p.velocity, velocity);
        }
    }

    #[test]
    fn snowy_margins_do_not_boost_or_launch() {
        for kind in [TileKind::Boost, TileKind::Ramp, TileKind::Jump] {
            let mut map = open_map();
            map.set(3, 8, kind);
            let mut player = Player::spawn(&map);
            player.position = SkateMap::tile_center(3, 8) + Vec3::Z * 11.;
            player.velocity = Vec2::X * 35.;
            for _ in 0..120 {
                let step = simulate_player(&mut player, &map, MovementInput::default(), 1. / 120.);
                assert!(!step.boosted);
                assert_eq!(player.position.y, 0.);
            }
            assert!(player.speed() < 20.);
        }
    }

    #[test]
    fn jump_launches_and_lands_with_momentum() {
        let mut map = open_map();
        map.set_rotated(3, 8, TileKind::Jump, 0);
        let mut p = Player::spawn(&map);
        p.velocity = vec2(35., 0.);
        let mut peak = 0_f32;
        for _ in 0..480 {
            simulate_player(&mut p, &map, MovementInput::default(), 1. / 120.);
            peak = peak.max(p.position.y);
        }
        assert!(peak > crate::map::JUMP_HEIGHT + 1.);
        assert_eq!(p.position.y, 0.);
        assert_eq!(p.vertical_speed, 0.);
        assert_eq!(p.speed(), 35.);
    }

    #[test]
    fn ideal_carve_targets_twenty_percent_more_yaw_than_previous_tuning() {
        for speed in [10_f32, 30., 60., 72.] {
            let old = 1.15 * (2.35 / (1. + speed * 0.075)).clamp(0.42, 2.35);
            assert!((ideal_turn_rate(speed) / old - 1.20).abs() < 0.001);
        }
    }

    #[test]
    fn ice_preserves_momentum_and_long_speed_reduces_ideal_turn_rate() {
        let map = open_map();
        let mut player = Player::spawn(&map);
        simulate_player(
            &mut player,
            &map,
            MovementInput {
                forward: 1.0,
                ..Default::default()
            },
            1.0 / 60.0,
        );
        let initial = player.velocity.x;
        simulate_player(&mut player, &map, MovementInput::default(), 1.0 / 60.0);
        assert!(initial > 0.0);
        assert!(player.velocity.x > initial * 0.95);
        assert!(ideal_turn_rate(60.0) < ideal_turn_rate(10.0));
    }

    #[test]
    fn wall_collision_stops_the_normal_component() {
        let mut map = open_map();
        map.set_wall(3, 8, Edge::East, WallKind::Solid);
        let mut player = Player::spawn(&map);
        player.position = SkateMap::tile_center(3, 8);
        player.position.x += crate::map::TILE_SIZE * 0.5 - PLAYER_RADIUS - 0.1;
        player.velocity = vec2(40.0, 0.0);
        let result = simulate_player(&mut player, &map, MovementInput::default(), 1.0 / 20.0);
        assert_eq!(player.velocity.x, 0.0);
        assert!(result.wall_impact > 0.0);
        assert!(!map.collides_circle(player.position.x, player.position.z, PLAYER_RADIUS));
    }

    #[test]
    fn snow_slows_momentum_more_than_the_race_surface() {
        let mut map = open_map();
        let mut road_player = Player::spawn(&map);
        road_player.velocity = vec2(20.0, 0.0);
        map.set(2, 8, TileKind::Start);
        simulate_player(&mut road_player, &map, MovementInput::default(), 1.0 / 20.0);

        let mut snow_player = Player::spawn(&map);
        map.set(2, 8, TileKind::Snow);
        snow_player.position = SkateMap::tile_center(2, 8);
        snow_player.velocity = vec2(20.0, 0.0);
        simulate_player(&mut snow_player, &map, MovementInput::default(), 1.0 / 20.0);
        assert!(snow_player.speed() < road_player.speed());
    }

    #[test]
    fn precise_turn_exceeds_start_speed_and_straight_skating_keeps_the_gain() {
        let mut map = open_map();
        map.set_rotated(6, 5, TileKind::Road, 1);
        map.set_rotated(6, 6, TileKind::Road, 1);
        let mut player = Player::spawn(&map);
        player.position = SkateMap::tile_center(6, 5) - Vec3::X * 6.;
        player.velocity = vec2(W_SPEED_LIMIT, 0.0);
        for _ in 0..60 {
            let yaw_step = ideal_turn_rate(player.speed()) / 60.0;
            player.yaw += yaw_step;
            simulate_player(
                &mut player,
                &map,
                MovementInput {
                    forward: 1.0,
                    yaw_delta: yaw_step,
                },
                1.0 / 60.0,
            );
        }
        let exit_speed = player.speed();
        assert!(exit_speed * 3.6 > 50.0);
        for _ in 0..60 {
            simulate_player(
                &mut player,
                &map,
                MovementInput {
                    forward: 1.0,
                    ..Default::default()
                },
                1.0 / 60.0,
            );
        }
        assert!((player.speed() - exit_speed).abs() < 0.001);
    }

    #[test]
    fn active_turns_follow_the_view_without_lateral_drift() {
        let map = open_map();
        let mut player = Player::spawn(&map);
        player.position = SkateMap::tile_center(6, 5);
        player.velocity = vec2(24.0, 0.0);
        player.yaw = 0.7;
        simulate_player(
            &mut player,
            &map,
            MovementInput {
                forward: 1.0,
                yaw_delta: 0.012,
            },
            1.0 / 60.0,
        );
        let direction = player.velocity.normalize();
        let view = vec2(player.yaw.cos(), player.yaw.sin());
        assert!(direction.dot(view) > 0.9999);
    }

    #[test]
    fn over_sharp_turns_scrub_speed_instead_of_drifting() {
        let map = open_map();
        let mut player = Player::spawn(&map);
        player.position = SkateMap::tile_center(6, 5);
        player.velocity = vec2(W_SPEED_LIMIT, 0.0);
        for _ in 0..36 {
            let yaw_step = ideal_turn_rate(player.speed()) * 4.0 / 60.0;
            player.yaw += yaw_step;
            simulate_player(
                &mut player,
                &map,
                MovementInput {
                    forward: 1.0,
                    yaw_delta: yaw_step,
                },
                1.0 / 60.0,
            );
        }
        assert!(player.speed() < W_SPEED_LIMIT - 2.0);
        assert!(player.carve.speed_gain < 0.0);
    }

    #[test]
    fn road_coasting_does_not_lose_speed() {
        let map = open_map();
        let mut player = Player::spawn(&map);
        player.velocity = vec2(32.0, 0.0);
        for _ in 0..120 {
            simulate_player(&mut player, &map, MovementInput::default(), 1.0 / 60.0);
        }
        assert!((player.speed() - 32.0).abs() < 0.001);
    }

    #[test]
    fn fast_turns_remain_gainable_while_only_extreme_overshoot_loses() {
        let mild = sharp_turn_loss_rate(1.5);
        let sharp = sharp_turn_loss_rate(4.0);
        assert_eq!(mild, 0.0);
        assert!(sharp > 1.0 && sharp < 2.0);
    }

    #[test]
    fn turn_telemetry_filters_single_frame_rate_spikes() {
        let map = open_map();
        let mut player = Player::spawn(&map);
        player.position = SkateMap::tile_center(6, 5);
        player.velocity = vec2(12.0, 0.0);
        player.yaw += 0.08;
        simulate_player(
            &mut player,
            &map,
            MovementInput {
                forward: 1.0,
                yaw_delta: 0.08,
            },
            1.0 / 60.0,
        );
        let filtered_spike = player.carve.actual_rate;
        assert!(
            filtered_spike < 1.5,
            "the widget must not show a raw 4.8 deg/frame spike as 275 deg/s"
        );

        player.yaw -= 0.001;
        simulate_player(
            &mut player,
            &map,
            MovementInput {
                forward: 1.0,
                yaw_delta: -0.001,
            },
            1.0 / 60.0,
        );
        assert!(player.carve.actual_rate < filtered_spike);
    }

    #[test]
    fn turn_gain_response_remains_useful_across_a_wide_window() {
        assert!(turn_response(0.55) > 0.6);
        assert!(turn_response(1.50) > 0.6);
        assert!(turn_response(1.0) == 1.0);
        assert_eq!(turn_response(0.88), 1.0);
        assert_eq!(turn_response(1.12), 1.0);
    }

    #[test]
    fn changing_turn_direction_resets_edge_scrub() {
        let map = open_map();
        let mut player = Player::spawn(&map);
        player.position = SkateMap::tile_center(6, 5);
        player.velocity = vec2(30.0, 0.0);
        player.carve.turn_direction = 1.0;
        player.carve.sharp_exposure = SHARP_TURN_RAMP;
        player.yaw -= 0.08;
        simulate_player(
            &mut player,
            &map,
            MovementInput {
                forward: 1.0,
                yaw_delta: -0.08,
            },
            1.0 / 60.0,
        );
        assert!(player.speed() >= 30.0);
        assert_eq!(player.carve.sharp_exposure, 0.0);
    }

    #[test]
    fn pushing_off_after_turning_while_coasting_only_keeps_aligned_speed() {
        let map = open_map();
        let push = MovementInput {
            forward: 1.0,
            ..Default::default()
        };
        for (turned, kept) in [(0.0_f32, 1.0_f32), (1.0, 1.0_f32.cos()), (2.0, 0.0)] {
            let mut player = Player::spawn(&map);
            player.position = SkateMap::tile_center(6, 5);
            player.yaw = 0.0;
            player.velocity = vec2(30.0, 0.0);
            // Coast with W released while the view swings round.
            for _ in 0..60 {
                let yaw_delta = turned / 60.0;
                player.yaw += yaw_delta;
                simulate_player(
                    &mut player,
                    &map,
                    MovementInput {
                        forward: 0.0,
                        yaw_delta,
                    },
                    1.0 / 120.0,
                );
            }
            assert!((player.velocity - vec2(30.0, 0.0)).length() < 0.001);
            simulate_player(&mut player, &map, push, 1.0 / 120.0);
            let expected = (30.0 * kept).max(BASE_ACCELERATION / 120.0);
            assert!(
                (player.speed() - expected).abs() < 0.05,
                "turned {turned}: {} vs {expected}",
                player.speed()
            );
            let before = player.speed();
            simulate_player(&mut player, &map, push, 1.0 / 120.0);
            assert!(player.speed() >= before, "the loss happens once");
        }
    }

    #[test]
    fn older_rules_keep_their_recorded_redirect() {
        let map = open_map();
        let mut player = Player::spawn(&map);
        player.position = SkateMap::tile_center(6, 5);
        player.yaw = 1.5;
        player.velocity = vec2(30.0, 0.0);
        let push = MovementInput {
            forward: 1.0,
            ..Default::default()
        };
        simulate_motion(&mut player, &map, push, 1.0 / 120.0, 4);
        assert!((player.speed() - 30.0).abs() < 0.001);
    }

    #[test]
    fn w_alone_caps_at_50_kmh() {
        let map = open_map();
        let mut player = Player::spawn(&map);
        for _ in 0..180 {
            simulate_player(
                &mut player,
                &map,
                MovementInput {
                    forward: 1.0,
                    ..Default::default()
                },
                1.0 / 60.0,
            );
        }
        assert!((player.speed() * 3.6 - 50.0).abs() < 0.001);
    }
}
