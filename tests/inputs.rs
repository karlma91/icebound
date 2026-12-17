use icebound::{
    map::{SkateMap, TILE_SIZE, TileKind},
    physics::ideal_turn_rate,
    race::{FIXED_DT, HZ, Input, MAX_BYTES, Race, verify},
    records::{RecordBook, sample_ghost},
};
use serde_json::{Value, json};

const W: [bool; 4] = [true, false, false, false];

/// A minimal lane-following driver for the campaign tests. It steers along a
/// polyline of world-space points with ideal-rate carve assists; the campaign
/// courses hand it their own centers, and open-snow scenarios hand it a
/// hand-made line.
struct Driver {
    centers: Vec<(f32, f32)>,
    progress: usize,
    resync: bool,
}

impl Driver {
    fn with_centers(centers: Vec<(f32, f32)>) -> Self {
        assert!(centers.len() >= 2, "driver needs a centerline");
        Self {
            centers,
            progress: 0,
            resync: false,
        }
    }

    fn for_map(map: &SkateMap) -> Self {
        Self::with_centers(
            map.route_centers()
                .into_iter()
                .map(|c| (c.x, c.y))
                .collect(),
        )
    }

    fn input(&mut self, race: &Race, reset: bool) -> Input {
        let pos = race.player.position;
        let speed = race.player.speed();
        let last = self.centers.len() - 1;
        if self.resync {
            self.resync = false;
            self.progress = self.nearest(pos.x, pos.z, 0, last);
        } else {
            // Only snap to a node once the kart is truly near it; a far node
            // would make the aim cut diagonally across the map.
            let cand = self.nearest(
                pos.x,
                pos.z,
                self.progress.saturating_sub(4),
                (self.progress + 12).min(last),
            );
            let (cx, cz) = self.centers[cand];
            if (cx - pos.x).powi(2) + (cz - pos.z).powi(2) < 25.0 * 25.0 || cand <= self.progress {
                self.progress = cand;
            }
        }
        // Aim at the first node ahead of the kart, extended by the lookahead.
        let last_node = last;
        let mut aim = (self.progress + 1).min(last_node);
        let (ax, az) = self.centers[self.progress];
        let (bx, bz) = self.centers[aim];
        let mut acc = (bx - ax).hypot(bz - az);
        let want = (speed * 0.5 + 20.0).min(120.0);
        while aim < last_node && acc < want {
            aim += 1;
            let (ax, az) = self.centers[aim - 1];
            let (bx, bz) = self.centers[aim];
            acc += (bx - ax).hypot(bz - az);
        }
        let (tx, tz) = self.centers[aim];
        let desired = (tz - pos.z).atan2(tx - pos.x);
        let err = (desired - race.player.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        let brake = speed > 45.0 && err.abs() > 0.45;
        // Quantized analog trim keeps input runs long enough to compress well.
        let look = ((err * 0.4).clamp(-0.02, 0.02) / 0.002).round() * 0.002;
        if reset {
            self.resync = true;
        }
        Input::new([!brake, brake, err < -0.06, err > 0.06], [look, 0.], reset)
    }

    fn nearest(&self, x: f32, z: f32, lo: usize, hi: usize) -> usize {
        let mut best = lo;
        let mut bd = f32::MAX;
        for i in lo..=hi {
            let (cx, cz) = self.centers[i];
            let d = (cx - x).powi(2) + (cz - z).powi(2);
            if d < bd {
                bd = d;
                best = i;
            }
        }
        best
    }
}

fn first_light() -> Race {
    let map = SkateMap::default_map(0);
    let mut race = Race::new(&map);
    let mut driver = Driver::for_map(&map);
    for _ in 0..40_000 {
        race.tick(&map, driver.input(&race, false));
        if race.finished() {
            return race;
        }
    }
    panic!("First Light did not finish");
}

#[test]
fn boost_reaches_1000_kmh_and_crosses_gate_at_full_speed() {
    let mut map = SkateMap::blank(8, 5, "custom-1");
    map.set(1, 2, TileKind::Start);
    map.set(2, 2, TileKind::Boost);
    map.set(3, 2, TileKind::Checkpoint);
    map.set(4, 2, TileKind::Finish);
    let mut race = Race::new(&map);
    race.player.velocity = glam::Vec2::X * 275.;
    for _ in 0..80 {
        race.tick(&map, Input::new(W, [0., 0.], false));
        if race.finished() {
            break;
        }
    }
    assert!(race.finished());
    assert_eq!(race.gates.splits.len(), 1);
    assert!((race.player.speed() * 3.6 - 1000.).abs() < 0.001);
}

#[test]
fn brake_does_not_launch_reverse_or_turn_and_overrides_forward() {
    let map = SkateMap::default_map(0);
    for up in [false, true] {
        let mut race = Race::new(&map);
        let brake = Input::new([up, true, false, false], [0., 0.], false);
        let start = race.player.position;
        race.tick(&map, brake);
        assert_eq!(race.player.position, start);
        assert!(!race.started());
        race.tick(&map, Input::new(W, [0., 0.], false));
        race.player.velocity = glam::Vec2::X * 30.;
        race.player.yaw = 1.;
        for _ in 0..HZ {
            let before = race.player.speed();
            race.tick(&map, brake);
            assert!(race.player.speed() < before);
            assert_eq!(race.player.velocity.y, 0.);
            assert!(race.player.velocity.x >= 0.);
        }
        assert!((race.player.speed() - 3.).abs() < 0.001);
        for _ in 0..2 * HZ {
            race.tick(&map, brake);
        }
        assert_eq!(race.player.speed(), 0.);
    }
}

#[test]
fn stadium_ghosts_still_play_but_cannot_post_as_new_runs() {
    // A slow W-only run on a tiny custom course: no steering, no braking and
    // far below every speed cap, so its physics is identical under every
    // rules version and an old ghost tagged with rules=2 replays exactly.
    let mut map = SkateMap::blank(8, 5, "stadium-ghost");
    map.set(1, 2, TileKind::Start);
    map.set(3, 2, TileKind::Checkpoint);
    map.set(4, 2, TileKind::Finish);
    let mut race = Race::new(&map);
    for _ in 0..2000 {
        race.tick(&map, Input::new(W, [0., 0.], false));
        if race.finished() {
            break;
        }
    }
    assert!(race.finished());
    let mut payload = serde_json::to_value(race.recording()).unwrap();
    payload["rules"] = json!(2);
    let old: icebound::race::Recording = serde_json::from_value(payload).unwrap();
    assert!(old.playback(&map, race.elapsed()).is_ok());
    assert_eq!(
        verify(&serde_json::to_vec(&old).unwrap()).unwrap_err(),
        "unsupported replay rules"
    );
}

#[test]
fn live_inputs_rebuild_every_tick_after_json_roundtrip() {
    let map = SkateMap::default_map(0);
    let mut race = Race::new(&map);
    race.tick(&map, Input::new([false; 4], [0.35, -0.19], false));
    assert!(!race.started());
    let mut states = vec![race.player];
    let mut checkpoint_reset = None;
    let mut driver = Driver::for_map(&map);
    for i in 0..40_000 {
        let mut keys = W;
        let mut look = [0., 0.];
        if i < 20 {
            keys[3] = true;
            look = [0.001, 0.002];
        }
        if i == 20 {
            keys = [false, true, true, false];
        }
        if i == 21 {
            keys = [true, true, true, true];
        }
        let reset = i == 40 || checkpoint_reset == Some(i);
        let input = if i < 22 {
            Input::new(keys, look, reset)
        } else {
            driver.input(&race, reset)
        };
        race.tick(&map, input);
        states.push(race.player);
        if checkpoint_reset.is_none() && !race.gates.splits.is_empty() {
            checkpoint_reset = Some(i + 100);
        }
        if race.finished() {
            break;
        }
    }
    assert!(race.finished());
    let bytes = serde_json::to_vec(race.recording()).unwrap();
    let result = verify(&bytes).unwrap();
    assert_eq!(result.map_id, map.id);
    assert_eq!(result.seconds, race.elapsed());
    assert_eq!(result.hz, HZ);
    assert_eq!(result.ticks as usize, states.len() - 1);
    assert_eq!(result.gates, 1);
    let mut book = RecordBook {
        map_id: map.id.clone(),
        entries: vec![],
    };
    book.submit("TEST", &race);
    let encoded = serde_json::to_value(&book).unwrap();
    assert!(encoded["entries"][0].get("ghost").is_none());
    let saved: RecordBook = serde_json::from_value(encoded).unwrap();
    let samples = saved.best().unwrap().playback(&map).unwrap();
    assert_eq!(samples.len(), states.len());
    for (tick, (sample, live)) in samples.iter().zip(states).enumerate() {
        assert_eq!(sample.time, tick as f32 / HZ as f32);
        assert_eq!([sample.x, sample.y, sample.z], live.position.to_array());
        assert_eq!(
            (sample.yaw, sample.pitch, sample.speed),
            (live.yaw, live.pitch, live.speed())
        );
    }
    let gates: Vec<_> = samples
        .iter()
        .filter_map(|s| s.gate.map(|id| (id, s.time)))
        .collect();
    assert_eq!(gates, race.gates.splits);
    assert_eq!(samples.iter().filter(|s| s.respawn).count(), 2);
    let b = checkpoint_reset.unwrap() as usize;
    assert!(
        sample_ghost(&samples, (samples[b].time + samples[b + 1].time) * 0.5)
            .unwrap()
            .x
            == samples[b].x
    );
    let right = samples[1].controls.unwrap();
    assert!(right.up && !right.down);
    let expected = (ideal_turn_rate(0.) + 0.001 / FIXED_DT).to_degrees();
    assert!((right.degrees_per_second - expected).abs() < 0.001);
    let left = samples[21].controls.unwrap();
    assert!(!left.up && left.down && left.degrees_per_second < 0.);
    let both = samples[22].controls.unwrap();
    assert!(both.up && both.down && both.degrees_per_second == 0.);
}

#[test]
fn compressed_recording_must_end_on_the_exact_finish_tick() {
    let race = first_light();
    let payload = serde_json::to_value(race.recording()).unwrap();
    let inputs = payload["inputs"].as_array().unwrap();
    assert!(!inputs.is_empty());
    // Any run shifted by a tick moves the whole replay off the finish tick.
    let last = inputs
        .iter()
        .rposition(|run| run[0].as_u64().unwrap() >= 2)
        .expect("a run long enough to tamper with");
    let n = inputs[last][0].as_u64().unwrap();
    for (ticks, reason) in [
        (n + 1, "inputs after finish"),
        (n - 1, "no valid finish"),
        (72_001, "invalid replay length"),
        (u32::MAX as u64, "invalid replay length"),
    ] {
        let mut changed = payload.clone();
        changed["inputs"][last][0] = json!(ticks);
        assert_eq!(
            verify(&serde_json::to_vec(&changed).unwrap()).unwrap_err(),
            reason
        );
    }
}

#[test]
fn verifier_accepts_only_supported_campaign_inputs() {
    let race = first_light();
    let payload = serde_json::to_value(race.recording()).unwrap();
    for (path, value) in [
        ("/map_id", json!("custom")),
        ("/rules", json!(1)),
        ("/layout", json!("other")),
        ("/inputs", json!([])),
        ("/inputs/0/1/keys/0", Value::Bool(false)),
        ("/inputs/0/1/look/0", json!(i32::MIN)),
        ("/aim/1", json!(1_350_001)),
    ] {
        let mut changed = payload.clone();
        *changed.pointer_mut(path).unwrap() = value;
        assert!(
            verify(&serde_json::to_vec(&changed).unwrap()).is_err(),
            "{path}"
        );
    }
    for field in [
        "seconds", "time", "ghost", "position", "map", "speed", "gates",
    ] {
        let mut changed = payload.clone();
        changed[field] = json!(1);
        assert!(
            verify(&serde_json::to_vec(&changed).unwrap()).is_err(),
            "{field}"
        );
    }
    assert!(verify(&vec![0; MAX_BYTES + 1]).is_err());
    let mut map = SkateMap::default_map(0);
    map.set(4, 8, TileKind::Road);
    assert!(race.recording().playback(&map, race.elapsed()).is_err());
}

#[test]
fn verifier_does_not_award_a_finish_with_missing_gates() {
    let map = SkateMap::default_map(5);
    let mut race = Race::new(&map);
    // Lift Off is open snow: skirt every gate and cross the finish plane from
    // the west so the run can never open the finish.
    let centers: Vec<(f32, f32)> = [(3, 12), (9, 12), (9, 5), (10, 5), (11, 5)]
        .into_iter()
        .map(|(x, z)| ((x as f32 + 0.5) * TILE_SIZE, (z as f32 + 0.5) * TILE_SIZE))
        .collect();
    let mut driver = Driver::with_centers(centers);
    let mut locked = false;
    for _ in 0..20_000 {
        let (_, crossing) = race.tick(&map, driver.input(&race, false));
        if matches!(crossing, Some(icebound::gates::Crossing::Locked(_))) {
            locked = true;
            break;
        }
    }
    assert!(locked);
    assert_eq!(
        verify(&serde_json::to_vec(race.recording()).unwrap()).unwrap_err(),
        "no valid finish"
    );
}

