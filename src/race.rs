use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::{
    gates::{Crossing, Gates},
    map::{DEFAULT_MAPS, SkateMap},
    physics::{MovementInput, Player, StepResult, ideal_turn_rate, simulate_motion},
    records::{Controls, GhostSample},
};

// Bump when the simulation or input encoding changes.
pub const RULES: u16 = 4;
pub const HZ: u32 = 120;
pub const FIXED_DT: f32 = 1. / HZ as f32;
const MAX_TICKS: u32 = 600 * HZ;
pub const MAX_BYTES: usize = 6 * 1024 * 1024;
const MICRO: f32 = 1_000_000.;
const FULL_TURN: i32 = 6_283_185;
const MAX_PITCH: i32 = 1_350_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    keys: [bool; 4],
    look: [i32; 2],
    respawn: bool,
}

impl Input {
    pub fn new(keys: [bool; 4], look: [f32; 2], respawn: bool) -> Self {
        Self {
            keys,
            look: look.map(|angle| ((angle * MICRO).round() as i32).clamp(-FULL_TURN, FULL_TURN)),
            respawn,
        }
    }

    fn launches(self, rules: u16) -> bool {
        if rules == 2 {
            self.keys[0] != self.keys[1]
        } else {
            self.keys[0] && !self.keys[1]
        }
    }

    fn assist(self, speed: f32) -> f32 {
        (f32::from(self.keys[3]) - f32::from(self.keys[2])) * ideal_turn_rate(speed) * FIXED_DT
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recording {
    rules: u16,
    map_id: String,
    layout: String,
    aim: [i32; 2],
    inputs: Vec<(u32, Input)>,
}

// Compatibility tag, not a trust decision. Verification always constructs its own map.
pub fn layout(map: &SkateMap) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    let mut feed = |byte: u8| hash = (hash ^ byte as u64).wrapping_mul(0x100000001b3);
    (map.width as u64)
        .to_le_bytes()
        .into_iter()
        .for_each(&mut feed);
    (map.height as u64)
        .to_le_bytes()
        .into_iter()
        .for_each(&mut feed);
    map.spawn_yaw.to_le_bytes().into_iter().for_each(&mut feed);
    for cell in &map.cells {
        use crate::map::TileKind;
        if let TileKind::Arc { span, col, row } = cell.kind {
            [13, span, col, row].into_iter().for_each(&mut feed);
        } else {
            // Preserve the original tile numbers used by existing stadium ghosts.
            feed(
                TileKind::ALL
                    .iter()
                    .position(|&k| k == cell.kind)
                    .expect("base tile") as u8,
            );
        }
        feed(cell.rotation);
        feed(cell.mirrored as u8);
        feed(cell.checkpoint);
        for wall in cell.walls {
            feed(wall as u8);
        }
    }
    format!("{hash:016x}")
}

pub struct Race {
    pub player: Player,
    pub gates: Gates,
    ticks: u32,
    finished: bool,
    respawn: (Vec3, f32),
    recording: Recording,
    controls: Controls,
}

impl Race {
    pub fn new(map: &SkateMap) -> Self {
        let player = Player::spawn(map);
        Self {
            player,
            gates: Gates::new(map),
            ticks: 0,
            controls: Controls::default(),
            finished: false,
            respawn: (player.position, player.yaw),
            recording: Recording {
                rules: RULES,
                map_id: map.id.clone(),
                layout: layout(map),
                aim: [0, 0],
                inputs: Vec::new(),
            },
        }
    }

    pub fn started(&self) -> bool {
        self.ticks != 0
    }
    pub fn finished(&self) -> bool {
        self.finished
    }
    pub fn elapsed(&self) -> f32 {
        self.ticks as f32 / HZ as f32
    }
    pub fn recording(&self) -> &Recording {
        &self.recording
    }

    fn aim(&mut self, map: &SkateMap, aim: [i32; 2]) {
        self.player.yaw = (map.spawn_yaw + aim[0] as f32 / MICRO).rem_euclid(std::f32::consts::TAU);
        self.player.pitch = aim[1] as f32 / MICRO;
    }

    pub fn tick(&mut self, map: &SkateMap, input: Input) -> (StepResult, Option<Crossing>) {
        if self.finished {
            return (StepResult::default(), None);
        }
        if !self.started() && !input.launches(RULES) {
            // Free look before launch cannot advance physics, charge a turn or touch a gate.
            let [yaw, pitch] = if input.respawn {
                [0, 0]
            } else {
                self.recording.aim
            };
            let assist = (input.assist(0.) * MICRO).round() as i32;
            self.recording.aim = [
                (yaw + input.look[0] + assist).rem_euclid(FULL_TURN),
                (pitch + input.look[1]).clamp(-MAX_PITCH, MAX_PITCH),
            ];
            self.aim(map, self.recording.aim);
            return (StepResult::default(), None);
        }
        if !self.started() {
            self.aim(map, self.recording.aim);
        }
        if let Some((count, last)) = self.recording.inputs.last_mut()
            && *last == input
        {
            *count += 1;
        } else {
            self.recording.inputs.push((1, input));
        }
        self.advance(map, input)
    }

    fn advance(&mut self, map: &SkateMap, input: Input) -> (StepResult, Option<Crossing>) {
        let player = &mut self.player;
        if input.respawn {
            player.position = self.respawn.0;
            player.yaw = self.respawn.1;
            player.pitch = 0.;
            player.velocity = Vec2::ZERO;
            player.vertical_speed = 0.;
            player.carve = Default::default();
            player.last_boost_cell = None;
        }
        let [up, down, _, _] = input.keys;
        let yaw_delta = input.look[0] as f32 / MICRO + input.assist(player.speed());
        self.controls = Controls {
            up,
            down,
            degrees_per_second: (yaw_delta / FIXED_DT).to_degrees(),
        };
        player.yaw = (player.yaw + yaw_delta).rem_euclid(std::f32::consts::TAU);
        let limit = MAX_PITCH as f32 / MICRO;
        player.pitch = (player.pitch + input.look[1] as f32 / MICRO).clamp(-limit, limit);
        let from = player.position;
        let legacy = self.recording.rules == 2;
        let movement = MovementInput {
            forward: if down && !legacy {
                -1.
            } else {
                f32::from(up) - f32::from(down)
            },
            yaw_delta,
        };
        let step = simulate_motion(player, map, movement, FIXED_DT, self.recording.rules);
        self.ticks += 1;
        let crossing =
            self.gates
                .advance(map, from, player.position, self.ticks as f32 / HZ as f32);
        match crossing {
            Some(Crossing::Checkpoint(index)) => {
                self.respawn = (
                    SkateMap::tile_center(index % map.width, index / map.width),
                    player.yaw,
                );
            }
            Some(Crossing::Finish) => self.finished = true,
            _ => {}
        }
        (step, crossing)
    }
}

impl Recording {
    pub fn map_id(&self) -> &str {
        &self.map_id
    }

    fn simulate(
        &self,
        map: &SkateMap,
        limit: u32,
        mut observe: impl FnMut(&Race, bool),
    ) -> Result<Race, &'static str> {
        if !(2..=RULES).contains(&self.rules) {
            return Err("unsupported replay rules");
        }
        let mut race = Race::new(map);
        race.recording.rules = self.rules;
        if self.map_id != map.id || self.layout != race.recording.layout {
            return Err("course layout mismatch");
        }
        if !(0..FULL_TURN).contains(&self.aim[0])
            || !(-MAX_PITCH..=MAX_PITCH).contains(&self.aim[1])
        {
            return Err("invalid starting aim");
        }
        if !self
            .inputs
            .first()
            .is_some_and(|(_, input)| input.launches(self.rules))
        {
            return Err("recording must start with movement");
        }
        let mut remaining = limit;
        for &(count, input) in &self.inputs {
            if count == 0 || count > remaining {
                return Err("invalid replay length");
            }
            remaining -= count;
            if input
                .look
                .iter()
                .any(|v| !(-FULL_TURN..=FULL_TURN).contains(v))
            {
                return Err("invalid control value");
            }
        }
        race.aim(map, self.aim);
        observe(&race, false);
        for &(count, input) in &self.inputs {
            for _ in 0..count {
                if race.finished {
                    return Err("inputs after finish");
                }
                race.advance(map, input);
                observe(&race, input.respawn);
            }
        }
        if !race.finished {
            return Err("no valid finish");
        }
        Ok(race)
    }

    pub fn playback(
        &self,
        map: &SkateMap,
        expected_time: f32,
    ) -> Result<Vec<GhostSample>, &'static str> {
        let mut samples = Vec::new();
        let mut previous_speed = 0.;
        let mut gates = 0;
        let limit = ((expected_time * HZ as f32).round() as u32).min(HZ * 3600);
        let race = self.simulate(map, limit, |race, respawn| {
            let player = &race.player;
            let speed = player.speed();
            let gain = ((speed - previous_speed) * HZ as f32 / 27.).clamp(0., 1.);
            previous_speed = speed;
            let score = if player.carve.active {
                player.carve.score * 0.72 + gain * 0.28
            } else {
                gain * 0.45
            };
            let mut sample = GhostSample::new(
                race.elapsed(),
                player.position,
                player.yaw,
                player.pitch,
                speed,
                score,
            );
            if gates != race.gates.splits.len() {
                sample.gate = Some(race.gates.splits[gates].0);
                gates += 1;
            }
            sample.respawn = respawn;
            sample.controls = Some(race.controls);
            samples.push(sample);
        })?;
        if race.elapsed() != expected_time {
            return Err("record time disagrees with inputs");
        }
        samples[0].controls = samples[1].controls;
        Ok(samples)
    }
}

#[derive(Debug, Serialize)]
pub struct Verified {
    pub rules: u16,
    pub map_id: String,
    #[serde(skip)]
    pub layout: String,
    pub ticks: u32,
    pub hz: u32,
    pub seconds: f32,
    pub gates: usize,
}

pub fn verify(bytes: &[u8]) -> Result<Verified, &'static str> {
    if bytes.len() > MAX_BYTES {
        return Err("submission too large");
    }
    let recording: Recording =
        serde_json::from_slice(bytes).map_err(|_| "invalid recording JSON")?;
    verify_campaign(recording)
}

pub fn verify_campaign(recording: Recording) -> Result<Verified, &'static str> {
    if recording.rules != RULES {
        return Err("unsupported replay rules");
    }
    let index = DEFAULT_MAPS
        .iter()
        .position(|spec| spec.id == recording.map_id)
        .ok_or("unknown campaign course")?;
    let map = SkateMap::default_map(index);
    verify_on(&map, recording)
}

pub fn verify_custom(map: &SkateMap, recording: Recording) -> Result<Verified, &'static str> {
    map.validate_public()?;
    verify_on(map, recording)
}

/// Public id of a published course: one leaderboard per published layout.
pub fn community_id(map: &SkateMap) -> String {
    format!("community-{}-{}", map.id, layout(map))
}

/// Splits a community id into the published course id and its layout tag.
pub fn community_source(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix("community-")?.rsplit_once('-')
}

/// Verifies a run on a published course, as played from the Community list.
pub fn verify_community(map: &SkateMap, recording: Recording) -> Result<Verified, &'static str> {
    map.validate_public()?;
    let mut map = map.clone();
    map.id = community_id(&map);
    verify_on(&map, recording)
}

fn verify_on(map: &SkateMap, recording: Recording) -> Result<Verified, &'static str> {
    if recording.rules != RULES {
        return Err("unsupported replay rules");
    }
    let race = recording.simulate(map, MAX_TICKS, |_, _| {})?;
    Ok(Verified {
        rules: RULES,
        map_id: map.id.clone(),
        layout: recording.layout,
        ticks: race.ticks,
        hz: HZ,
        seconds: race.elapsed(),
        gates: race.gates.splits.len(),
    })
}

pub fn campaign_layout(index: usize) -> String {
    layout(&SkateMap::default_map(index))
}
