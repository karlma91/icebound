use std::{
    error::Error,
    path::{Path, PathBuf},
};

use crate::{
    map::{DEFAULT_MAPS, SkateMap},
    race::{Race, Recording},
    storage as fs,
};
use glam::Vec3;
use serde::{Deserialize, Serialize};

const MAX_ENTRIES: usize = 8;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    pub up: bool,
    pub down: bool,
    pub degrees_per_second: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GhostSample {
    pub time: f32,
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    pub z: f32,
    pub yaw: f32,
    #[serde(default)]
    pub pitch: f32,
    #[serde(default)]
    pub speed: f32,
    #[serde(default)]
    pub speed_creation: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<usize>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub respawn: bool,
    #[serde(skip)]
    pub controls: Option<Controls>,
}

impl GhostSample {
    pub fn new(
        time: f32,
        position: Vec3,
        yaw: f32,
        pitch: f32,
        speed: f32,
        speed_creation: f32,
    ) -> Self {
        Self {
            time,
            x: position.x,
            y: position.y,
            z: position.z,
            yaw,
            pitch,
            speed,
            speed_creation: speed_creation.clamp(0.0, 1.0),
            gate: None,
            respawn: false,
            controls: None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecordEntry {
    pub player: String,
    pub time: f32,
    pub timestamp: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    ghost: Vec<GhostSample>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recording: Option<Recording>,
}

impl RecordEntry {
    pub fn playback(&self, map: &SkateMap) -> Result<Vec<GhostSample>, &'static str> {
        match &self.recording {
            Some(recording) => recording.playback(map, self.time),
            None if !self.ghost.is_empty() => Ok(self.ghost.clone()),
            None => Err("record has no replay data"),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RecordBook {
    pub map_id: String,
    #[serde(default)]
    pub entries: Vec<RecordEntry>,
}

impl RecordBook {
    pub fn load(path: impl AsRef<Path>, map_id: &str) -> Result<Self, Box<dyn Error>> {
        let path = path.as_ref();
        let contents = match fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self {
                    map_id: map_id.to_owned(),
                    entries: Vec::new(),
                });
            }
            Err(e) => return Err(e.into()),
        };
        let book: Self = serde_json::from_str(&contents)?;
        if book.map_id != map_id {
            return Err(format!(
                "record file belongs to map '{}', not '{map_id}'",
                book.map_id
            )
            .into());
        }
        Ok(book)
    }

    pub fn path_for(map_id: &str) -> PathBuf {
        if DEFAULT_MAPS.iter().any(|course| course.id == map_id) {
            // Keep stadium campaign progress across compatible local playback upgrades.
            return PathBuf::from(format!("records/campaign-v2/{map_id}.json"));
        }
        PathBuf::from("records/gates").join(format!("{}.json", safe_name(map_id)))
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), Box<dyn Error>> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, serde_json::to_vec(self)?)?;
        Ok(())
    }

    pub fn submit(&mut self, player: &str, race: &Race) {
        assert!(race.finished());
        self.insert(RecordEntry {
            player: safe_player_name(player),
            time: race.elapsed(),
            timestamp: (fs::now_ms() / 1000) as u64,
            ghost: Vec::new(),
            recording: Some(race.recording().clone()),
        });
    }

    fn insert(&mut self, entry: RecordEntry) {
        self.entries.push(entry);
        self.entries.sort_by(|a, b| {
            a.time
                .total_cmp(&b.time)
                .then_with(|| a.timestamp.cmp(&b.timestamp))
        });
        self.entries.truncate(MAX_ENTRIES);
    }

    pub fn best(&self) -> Option<&RecordEntry> {
        self.entries.first()
    }

    pub fn best_ghost(&self, map: &SkateMap) -> Vec<GhostSample> {
        match self.best().map(|entry| entry.playback(map)) {
            Some(Ok(samples)) => samples,
            Some(Err(error)) => {
                eprintln!("Local ghost unavailable for {}: {error}", map.id);
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    pub fn export_latest(&self, race: &Race) -> Result<(), Box<dyn Error>> {
        fs::create_dir_all("replays")?;
        let path =
            PathBuf::from("replays").join(format!("{}-latest.json", safe_name(&self.map_id)));
        fs::write(path, serde_json::to_vec(race.recording())?)?;
        Ok(())
    }
}

fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(40)
        .collect();
    if cleaned.is_empty() {
        "map".to_owned()
    } else {
        cleaned
    }
}

fn safe_player_name(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        "LOCAL".to_owned()
    } else {
        name.chars().take(20).collect()
    }
}

pub fn sample_ghost(samples: &[GhostSample], time: f32) -> Option<GhostSample> {
    if samples.is_empty() || !time.is_finite() {
        return None;
    }
    if time <= samples[0].time {
        return samples.first().copied();
    }
    let mut low = 0;
    let mut high = samples.len();
    while low + 1 < high {
        let middle = (low + high) / 2;
        if samples[middle].time <= time {
            low = middle;
        } else {
            high = middle;
        }
    }
    if high == samples.len() {
        return samples.last().copied();
    }
    let start = samples[low];
    let end = samples[high];
    if end.respawn {
        return Some(start);
    }
    let duration = end.time - start.time;
    let amount = if duration > 0.0 {
        ((time - start.time) / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    Some(GhostSample {
        time,
        x: start.x + (end.x - start.x) * amount,
        y: start.y + (end.y - start.y) * amount,
        z: start.z + (end.z - start.z) * amount,
        yaw: lerp_angle(start.yaw, end.yaw, amount),
        pitch: start.pitch + (end.pitch - start.pitch) * amount,
        speed: start.speed + (end.speed - start.speed) * amount,
        speed_creation: start.speed_creation + (end.speed_creation - start.speed_creation) * amount,
        gate: None,
        respawn: false,
        controls: start.controls,
    })
}

fn lerp_angle(start: f32, end: f32, amount: f32) -> f32 {
    let difference = (end - start + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
        - std::f32::consts::PI;
    start + difference * amount
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ghost_sampling_interpolates_position_and_wraps_angles() {
        let samples = [
            GhostSample {
                time: 0.0,
                x: 0.0,
                y: 0.0,
                z: 0.0,
                yaw: 3.1,
                pitch: -0.2,
                speed: 5.0,
                speed_creation: 0.2,
                gate: None,
                respawn: false,
                controls: None,
            },
            GhostSample {
                time: 1.0,
                x: 10.0,
                y: 8.0,
                z: 4.0,
                yaw: -3.1,
                pitch: 0.4,
                speed: 25.0,
                speed_creation: 1.0,
                gate: None,
                respawn: false,
                controls: None,
            },
        ];
        let sample = sample_ghost(&samples, 0.5).unwrap();
        assert!((sample.x - 5.0).abs() < 0.001);
        assert!((sample.y - 4.0).abs() < 0.001);
        assert!((sample.z - 2.0).abs() < 0.001);
        assert!(sample.yaw.abs() > 3.0);
        assert!((sample.pitch - 0.1).abs() < 0.001);
        assert!((sample.speed - 15.0).abs() < 0.001);
        assert!((sample.speed_creation - 0.6).abs() < 0.001);
    }

    #[test]
    fn records_are_sorted_and_bounded() {
        let mut book = RecordBook {
            map_id: "test".to_owned(),
            entries: Vec::new(),
        };
        for index in 0..12 {
            book.insert(RecordEntry {
                player: "LOCAL".into(),
                time: 20.0 - index as f32,
                timestamp: 0,
                ghost: Vec::new(),
                recording: None,
            });
        }
        assert_eq!(book.entries.len(), MAX_ENTRIES);
        assert!((book.entries[0].time - 9.0).abs() < 0.001);
    }

    #[test]
    fn record_paths_are_stable_and_legacy_ghosts_play_locally() {
        assert_eq!(
            RecordBook::path_for("summit-01"),
            PathBuf::from("records/campaign-v2/summit-01.json")
        );
        assert_eq!(
            RecordBook::path_for("neon-slalom-v3"),
            PathBuf::from("records/gates/neon-slalom-v3.json")
        );
        let entry: RecordEntry = serde_json::from_str(
            r#"{"player":"LOCAL","timestamp":0,"time":1,"ghost":[{"time":0,"x":2,"z":3,"yaw":0}]}"#,
        )
        .unwrap();
        assert_eq!(entry.playback(&SkateMap::default_map(0)).unwrap()[0].x, 2.);
    }

    #[test]
    fn older_ghost_samples_load_with_replay_defaults() {
        let sample: GhostSample =
            serde_json::from_str(r#"{"time":1.0,"x":2.0,"z":3.0,"yaw":4.0}"#).unwrap();
        assert_eq!(sample.pitch, 0.0);
        assert_eq!(sample.speed, 0.0);
        assert_eq!(sample.speed_creation, 0.0);
    }
}
