use icebound::{
    map::{SkateMap, TileKind},
    physics::ideal_turn_rate,
    race::{FIXED_DT, HZ, Input, MAX_BYTES, Race, verify},
    records::{RecordBook, sample_ghost},
};
use serde_json::{Value, json};

const W: [bool; 4] = [true, false, false, false];

fn first_light() -> Race {
    let map = SkateMap::default_map(0);
    let mut race = Race::new(&map);
    for _ in 0..4800 {
        race.tick(&map, Input::new(W, [0., 0.], false));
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
    let race = first_light();
    let mut payload = serde_json::to_value(race.recording()).unwrap();
    payload["rules"] = json!(2);
    let old: icebound::race::Recording = serde_json::from_value(payload).unwrap();
    assert!(
        old.playback(&SkateMap::default_map(0), race.elapsed())
            .is_ok()
    );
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
    for i in 0..9600 {
        let mut keys = W;
        if i < 20 {
            keys[3] = true;
        }
        if i == 20 {
            keys = [false, true, true, false];
        }
        if i == 21 {
            keys = [true, true, true, true];
        }
        let look = if i < 20 { [0.001, 0.002] } else { [0., 0.] };
        let reset = i == 40 || checkpoint_reset == Some(i);
        race.tick(&map, Input::new(keys, look, reset));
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
    assert_eq!(
        sample_ghost(&samples, (samples[b].time + samples[b + 1].time) * 0.5)
            .unwrap()
            .x,
        samples[b].x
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
    let mut payload = serde_json::to_value(race.recording()).unwrap();
    assert_eq!(payload["inputs"].as_array().unwrap().len(), 1);
    let n = payload["inputs"][0][0].as_u64().unwrap();
    assert_eq!(n, 3080);
    for (ticks, reason) in [
        (0, "invalid replay length"),
        (n - 1, "no valid finish"),
        (n + 1, "inputs after finish"),
        (72001, "invalid replay length"),
        (u32::MAX as u64, "invalid replay length"),
    ] {
        payload["inputs"][0][0] = json!(ticks);
        assert_eq!(
            verify(&serde_json::to_vec(&payload).unwrap()).unwrap_err(),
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
    let map = SkateMap::default_map(0);
    let mut race = Race::new(&map);
    // Skirt the checkpoint's opening on the snow shoulder, glide back to the
    // centerline and cross the finish without ever collecting the gate.
    let mut locked = false;
    for _ in 0..9600 {
        let pos = race.player.position;
        let offset = 17.
            * ((pos.x - 150.).clamp(0., 150.) / 150.)
            * ((660. - pos.x).clamp(0., 140.) / 140.);
        let desired = (540. + offset - pos.z).atan2(100.);
        let err = (desired - race.player.yaw + std::f32::consts::PI)
            .rem_euclid(std::f32::consts::TAU)
            - std::f32::consts::PI;
        let look = (err * 0.35).clamp(-0.03, 0.03);
        let (_, crossing) = race.tick(&map, Input::new(W, [look, 0.], false));
        if matches!(crossing, Some(icebound::gates::Crossing::Locked(1))) {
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
