use macroquad::prelude::{Vec2, vec2};

use crate::leaderboard::ReplayPick;
use crate::map::TILE_SIZE;
use crate::records::{GhostSample, sample_ghost};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayPhase {
    Overview,
    Playback,
}

#[derive(Clone, Debug)]
pub struct ReplayRun {
    pub label: String,
    pub samples: Vec<GhostSample>,
    /// The leaderboard row this line came from, if any.
    pub pick: Option<ReplayPick>,
}

impl ReplayRun {
    pub fn new(label: impl Into<String>, samples: Vec<GhostSample>) -> Self {
        Self {
            label: label.into(),
            samples,
            pick: None,
        }
    }

    pub fn with_pick(mut self, pick: ReplayPick) -> Self {
        self.pick = Some(pick);
        self
    }
}

#[derive(Clone, Debug)]
pub struct ReplayState {
    runs: Vec<ReplayRun>,
    phase: ReplayPhase,
    playback_elapsed: f32,
    duration: f32,
    view_center: Vec2,
    view_tile: f32,
}

impl ReplayState {
    pub fn finish_comparison(
        current: &[GhostSample],
        record: &[GhostSample],
        player: &str,
    ) -> Option<Self> {
        if current.is_empty() {
            return None;
        }
        let holds_record = current == record;
        let title = if holds_record {
            "LOCAL RECORD"
        } else {
            "YOUR RUN"
        };
        let mut runs = vec![ReplayRun::new(
            format!("{title}  |  {player}"),
            current.to_vec(),
        )];
        if !record.is_empty() && !holds_record {
            runs.push(ReplayRun::new("LOCAL RECORD", record.to_vec()));
        }
        Self::new_comparison(runs)
    }

    #[cfg(test)]
    pub fn new(samples: Vec<GhostSample>, label: impl Into<String>) -> Option<Self> {
        Self::new_comparison(vec![ReplayRun::new(label, samples)])
    }

    pub fn new_comparison(mut runs: Vec<ReplayRun>) -> Option<Self> {
        runs.retain(|run| !run.samples.is_empty());
        if runs.is_empty() {
            return None;
        }
        let duration = duration_of(&runs);
        let all_samples = runs.iter().flat_map(|run| run.samples.iter());
        let min_x = all_samples
            .clone()
            .map(|sample| sample.x)
            .fold(f32::INFINITY, f32::min);
        let max_x = all_samples
            .clone()
            .map(|sample| sample.x)
            .fold(f32::NEG_INFINITY, f32::max);
        let min_z = all_samples
            .clone()
            .map(|sample| sample.z)
            .fold(f32::INFINITY, f32::min);
        let max_z = all_samples
            .map(|sample| sample.z)
            .fold(f32::NEG_INFINITY, f32::max);
        Some(Self {
            runs,
            phase: ReplayPhase::Overview,
            playback_elapsed: 0.0,
            duration,
            view_center: vec2((min_x + max_x) * 0.5, (min_z + max_z) * 0.5),
            view_tile: 28.0,
        })
    }

    /// Adds a line without moving the view or the scrubbed time.
    pub fn add_run(&mut self, run: ReplayRun) {
        if run.samples.is_empty() {
            return;
        }
        self.runs.push(run);
        self.duration = duration_of(&self.runs);
    }

    /// Removes a line; the last remaining line always stays.
    pub fn remove_run(&mut self, index: usize) -> bool {
        if self.runs.len() < 2 || index >= self.runs.len() {
            return false;
        }
        self.runs.remove(index);
        self.duration = duration_of(&self.runs);
        self.playback_elapsed = self.playback_elapsed.min(self.duration);
        true
    }

    pub fn update(&mut self, delta: f32) {
        if self.phase == ReplayPhase::Playback {
            self.playback_elapsed = (self.playback_elapsed + delta).min(self.duration);
        }
    }

    pub fn restart(&mut self) {
        self.phase = ReplayPhase::Overview;
        self.playback_elapsed = 0.0;
        self.reset_view();
    }

    pub fn skip_overview(&mut self) {
        if self.phase == ReplayPhase::Overview {
            self.phase = ReplayPhase::Playback;
        }
    }

    pub fn phase(&self) -> ReplayPhase {
        self.phase
    }

    pub fn runs(&self) -> &[ReplayRun] {
        &self.runs
    }

    pub fn label(&self) -> &str {
        &self.runs[0].label
    }

    pub fn sample(&self) -> GhostSample {
        sample_ghost(&self.runs[0].samples, self.playback_elapsed)
            .unwrap_or_else(|| self.runs[0].samples[0])
    }

    pub fn comparison_samples(&self) -> Vec<(usize, GhostSample)> {
        self.runs
            .iter()
            .enumerate()
            .filter_map(|(index, run)| {
                sample_ghost(&run.samples, self.playback_elapsed).map(|sample| (index, sample))
            })
            .collect()
    }

    pub fn elapsed(&self) -> f32 {
        self.playback_elapsed
    }

    pub fn duration(&self) -> f32 {
        self.duration
    }

    pub fn seek(&mut self, time: f32) {
        self.playback_elapsed = time.clamp(0.0, self.duration);
    }

    pub fn complete(&self) -> bool {
        self.phase == ReplayPhase::Playback && self.playback_elapsed >= self.duration
    }

    pub fn view_center(&self) -> Vec2 {
        self.view_center
    }

    pub fn view_tile(&self) -> f32 {
        self.view_tile
    }

    pub fn pan_pixels(&mut self, delta_x: f32, delta_y: f32) {
        self.view_center.x -= delta_x / self.view_tile * TILE_SIZE;
        self.view_center.y -= delta_y / self.view_tile * TILE_SIZE;
    }

    pub fn zoom(&mut self, factor: f32) {
        self.view_tile = (self.view_tile * factor).clamp(7.0, 120.0);
    }

    pub fn reset_view(&mut self) {
        let min_x = self
            .runs
            .iter()
            .flat_map(|run| run.samples.iter())
            .map(|sample| sample.x)
            .fold(f32::INFINITY, f32::min);
        let max_x = self
            .runs
            .iter()
            .flat_map(|run| run.samples.iter())
            .map(|sample| sample.x)
            .fold(f32::NEG_INFINITY, f32::max);
        let min_z = self
            .runs
            .iter()
            .flat_map(|run| run.samples.iter())
            .map(|sample| sample.z)
            .fold(f32::INFINITY, f32::min);
        let max_z = self
            .runs
            .iter()
            .flat_map(|run| run.samples.iter())
            .map(|sample| sample.z)
            .fold(f32::NEG_INFINITY, f32::max);
        self.view_center = vec2((min_x + max_x) * 0.5, (min_z + max_z) * 0.5);
        self.view_tile = 28.0;
    }
}

fn duration_of(runs: &[ReplayRun]) -> f32 {
    runs.iter()
        .filter_map(|run| run.samples.last())
        .map(|sample| sample.time)
        .filter(|time| time.is_finite() && *time > 0.0)
        .fold(0.01_f32, f32::max)
}

#[cfg(test)]
mod tests {
    use macroquad::prelude::Vec3;

    use super::*;

    #[test]
    fn results_compare_with_the_local_record_once() {
        let sample = GhostSample::new(0., Vec3::ZERO, 0., 0., 0., 0.);
        let run = [
            sample,
            GhostSample {
                time: 14.,
                ..sample
            },
        ];
        let best = [
            sample,
            GhostSample {
                time: 12.,
                ..sample
            },
        ];
        let replay = ReplayState::finish_comparison(&run, &best, "TEST").unwrap();
        assert_eq!(replay.runs().len(), 2);
        assert_eq!(replay.runs()[0].samples, run);
        assert_eq!(replay.runs()[1].samples, best);
        assert_eq!(replay.runs()[1].label, "LOCAL RECORD");
        let solo = ReplayState::finish_comparison(&run, &run, "TEST").unwrap();
        assert_eq!(solo.runs().len(), 1);
        assert!(solo.label().starts_with("LOCAL RECORD"));
        assert_eq!(
            ReplayState::finish_comparison(&run, &[], "TEST")
                .unwrap()
                .runs()
                .len(),
            1
        );
    }

    #[test]
    fn replay_always_starts_with_overview_then_can_restart_it() {
        let replay = ReplayState::new(
            vec![
                GhostSample::new(0.0, Vec3::ZERO, 0.0, 0.0, 0.0, 0.0),
                GhostSample::new(2.0, Vec3::ONE, 1.0, 0.2, 8.0, 0.8),
            ],
            "test",
        )
        .unwrap();
        assert_eq!(replay.phase(), ReplayPhase::Overview);

        let mut replay = replay;
        replay.update(10.0);
        assert_eq!(
            replay.phase(),
            ReplayPhase::Overview,
            "heatmap stays open until the player chooses first-person"
        );
        replay.skip_overview();
        replay.update(2.5);
        assert!(replay.complete());

        replay.restart();
        assert_eq!(replay.phase(), ReplayPhase::Overview);
        assert_eq!(replay.elapsed(), 0.0);
    }

    #[test]
    fn empty_runs_are_not_replayable() {
        assert!(ReplayState::new(Vec::new(), "empty").is_none());
    }

    #[test]
    fn heatmap_view_can_pan_and_zoom_without_advancing_playback() {
        let mut replay = ReplayState::new(
            vec![
                GhostSample::new(0.0, Vec3::ZERO, 0.0, 0.0, 0.0, 0.0),
                GhostSample::new(2.0, Vec3::ONE, 1.0, 0.2, 8.0, 0.8),
            ],
            "view",
        )
        .unwrap();
        let center = replay.view_center();
        let tile = replay.view_tile();
        replay.pan_pixels(40.0, -20.0);
        replay.zoom(1.5);
        assert_ne!(replay.view_center(), center);
        assert!(replay.view_tile() > tile);
        assert_eq!(replay.elapsed(), 0.0);
        assert_eq!(replay.phase(), ReplayPhase::Overview);
    }

    #[test]
    fn first_person_replay_starts_from_scrubbed_time() {
        let mut replay = ReplayState::new(
            vec![
                GhostSample::new(0.0, Vec3::ZERO, 0.0, 0.0, 0.0, 0.0),
                GhostSample::new(2.0, Vec3::ONE, 1.0, 0.2, 8.0, 0.8),
            ],
            "seek",
        )
        .unwrap();
        replay.seek(1.25);
        replay.skip_overview();
        assert!((replay.elapsed() - 1.25).abs() < 0.001);
        assert_eq!(replay.phase(), ReplayPhase::Playback);
    }

    #[test]
    fn comparison_timeline_contains_every_selected_run() {
        let replay = ReplayState::new_comparison(vec![
            ReplayRun::new(
                "one",
                vec![
                    GhostSample::new(0.0, Vec3::ZERO, 0.0, 0.0, 0.0, 0.0),
                    GhostSample::new(1.0, Vec3::ONE, 0.0, 0.0, 1.0, 0.5),
                ],
            ),
            ReplayRun::new(
                "two",
                vec![
                    GhostSample::new(0.0, Vec3::ONE, 0.0, 0.0, 0.0, 0.0),
                    GhostSample::new(2.0, Vec3::ZERO, 0.0, 0.0, 2.0, 1.0),
                ],
            ),
        ])
        .unwrap();
        assert_eq!(replay.runs().len(), 2);
        assert_eq!(replay.duration(), 2.0);
        assert_eq!(replay.comparison_samples().len(), 2);
    }

    #[test]
    fn lines_can_be_added_and_removed_but_one_always_stays() {
        let run = |end: f32| {
            vec![
                GhostSample::new(0.0, Vec3::ZERO, 0.0, 0.0, 0.0, 0.0),
                GhostSample::new(end, Vec3::ONE, 0.0, 0.0, 1.0, 0.5),
            ]
        };
        let mut replay = ReplayState::new(run(1.0), "one").unwrap();
        replay.seek(0.8);
        replay.add_run(ReplayRun::new("two", run(3.0)).with_pick(ReplayPick::World(7)));
        assert_eq!(replay.duration(), 3.0);
        assert_eq!(replay.runs()[1].pick, Some(ReplayPick::World(7)));
        assert!((replay.elapsed() - 0.8).abs() < 0.001);
        assert!(replay.remove_run(1));
        assert_eq!(replay.duration(), 1.0);
        assert!(!replay.remove_run(0));
        assert_eq!(replay.runs().len(), 1);
    }
}
