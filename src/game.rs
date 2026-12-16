use std::path::PathBuf;

use icebound::race::{FIXED_DT, Input, Race};
use macroquad::prelude::*;

use crate::{
    editor::{EditorAction, EditorState},
    gates::{Crossing, Gates},
    map::{SkateMap, TileKind},
    menu::{MainMenu, MapChoice, MenuAction},
    mouse_capture::MouseCapture,
    physics::{CarveRating, Player},
    records::{GhostSample, RecordBook, sample_ghost},
    render::{
        FinishAction, FinishProgress, HudState, draw_centered_notice, draw_finish,
        draw_menu_background, draw_overlay_panel, draw_play_hud, draw_replay_comparison_ghost,
        draw_replay_hud, draw_replay_overview, draw_toast, draw_world, finish_click, format_time,
        replay_first_person_button_hovered, replay_timeline_time_from_mouse,
    },
    replay::{ReplayPhase, ReplayRun, ReplayState},
    settings::Settings,
    sound::{Cue, Sound},
};

const LOOK_RADIANS_PER_PIXEL: f32 = 0.0012;
const MAX_FRAME_TIME: f32 = 0.25;

enum AppMode {
    Menu,
    Play,
    Editor,
    Replay,
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn custom_event(map: &SkateMap, finished: bool) {
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn ice_custom(data: *const u8, len: usize, layout: *const u8, size: usize, finished: bool);
    }
    let layout = icebound::race::layout(map);
    let data = serde_json::to_vec(map).expect("serializable course");
    unsafe {
        ice_custom(
            data.as_ptr(),
            data.len(),
            layout.as_ptr(),
            layout.len(),
            finished,
        )
    }
}

pub struct Game {
    map: SkateMap,
    map_path: PathBuf,
    race: Race,
    mode: AppMode,
    editor: EditorState,
    menu: MainMenu,
    menu_route: Vec<Vec2>,
    current_choice: MapChoice,
    records: RecordBook,
    records_path: PathBuf,
    ghost_samples: Vec<GhostSample>,
    finished_at: f64,
    previous_best: Option<f32>,
    sound: Option<Sound>,
    pending_respawn: bool,
    pending_pitch: f32,
    step_time: f32,
    pending_yaw: f32,
    cursor_locked: bool,
    settings: Settings,
    show_leaderboard: bool,
    show_help: bool,
    player_name: String,
    status: String,
    status_ttl: f32,
    impact_cooldown: f32,
    replay: Option<ReplayState>,
    replay_drag: Option<Vec2>,
    mouse_capture: MouseCapture,
}

impl Game {
    pub fn new(map_path: Option<PathBuf>, player_name: String) -> Self {
        let (loaded, initial_status) =
            match map_path.map(|path| SkateMap::load(&path).map(|map| (map, path))) {
                Some(Ok(loaded)) => (Some(loaded), String::new()),
                Some(Err(error)) => (None, format!("Could not load map: {error}")),
                None => (None, String::new()),
            };
        let starts_at_menu = loaded.is_none();
        let (map, map_path) = loaded.unwrap_or_else(|| {
            (
                SkateMap::default_map(0),
                PathBuf::from("maps/harbor-run-custom.json"),
            )
        });

        let records_path = RecordBook::path_for(&map.id);
        let (records, record_error) = match RecordBook::load(&records_path, &map.id) {
            Ok(records) => (records, None),
            Err(error) => (
                RecordBook {
                    map_id: map.id.clone(),
                    entries: Vec::new(),
                },
                Some(format!("Records unavailable: {error}")),
            ),
        };
        let ghost_samples = records.best_ghost(&map);
        let status = if initial_status.is_empty() {
            record_error.unwrap_or_default()
        } else {
            initial_status
        };
        let status_ttl = if status.is_empty() { 0.0 } else { 5.0 };
        let mut editor = EditorState::new(map_path.clone());
        editor.focus_on_start(&map);
        let menu_route = menu_route_for(&map);
        let current_choice = if starts_at_menu {
            MapChoice::Default(0)
        } else {
            MapChoice::Saved(map_path.clone())
        };

        let mut game = Self {
            race: Race::new(&map),
            previous_best: None,
            sound: Sound::new()
                .map_err(|err| eprintln!("Audio unavailable: {err}"))
                .ok(),
            map,
            map_path: map_path.clone(),
            mode: if starts_at_menu {
                AppMode::Menu
            } else {
                AppMode::Play
            },
            editor,
            menu: MainMenu::new(),
            menu_route,
            current_choice,
            records,
            records_path,
            ghost_samples,
            finished_at: 0.,
            pending_respawn: false,
            pending_pitch: 0.,
            step_time: 0.0,
            pending_yaw: 0.0,
            cursor_locked: !starts_at_menu,
            settings: Settings::default(),
            show_leaderboard: false,
            show_help: false,
            player_name: if player_name.trim().is_empty() {
                "LOCAL".to_owned()
            } else {
                player_name.chars().take(20).collect()
            },
            status,
            status_ttl,
            impact_cooldown: 0.0,
            replay: None,
            replay_drag: None,
            mouse_capture: MouseCapture::new(),
        };
        match Settings::load() {
            Ok(settings) => {
                game.settings = settings;
                if settings.fullscreen && !cfg!(target_arch = "wasm32") {
                    set_fullscreen(true);
                }
                if let Some(sound) = &mut game.sound {
                    sound.volume(settings.volume);
                }
            }
            Err(e) => game.set_status(format!("Could not load settings: {e}")),
        }
        game.capture_cursor(!starts_at_menu);
        game
    }

    pub fn update(&mut self) {
        #[cfg(target_arch = "wasm32")]
        {
            #[link(wasm_import_module = "env")]
            unsafe extern "C" {
                fn ice_paused() -> bool;
                fn ice_fullscreen() -> bool;
            }
            self.settings.fullscreen = unsafe { ice_fullscreen() };
            if unsafe { ice_paused() } && self.cursor_locked {
                self.capture_cursor(false);
            }
            if self.online_update() {
                return;
            }
        }
        let delta = get_frame_time().clamp(0.0, MAX_FRAME_TIME);
        self.status_ttl = (self.status_ttl - delta).max(0.0);
        self.impact_cooldown = (self.impact_cooldown - delta).max(0.0);
        if is_key_pressed(KeyCode::F8) {
            let status = match &mut self.sound {
                Some(sound) => {
                    if sound.toggle() {
                        "Sound off"
                    } else {
                        "Sound on"
                    }
                }
                None => "Audio unavailable",
            };
            self.set_status(status);
        }
        if let Some(sound) = &self.sound {
            if matches!(self.mode, AppMode::Play) && self.cursor_locked && !self.race.finished() {
                sound.skate(self.race.player.speed(), self.race.player.carve.score);
            } else {
                sound.skate(0., 0.);
            }
        }

        if !matches!(self.mode, AppMode::Menu)
            && (is_key_pressed(KeyCode::Escape) || is_key_pressed(KeyCode::F10))
        {
            if matches!(self.mode, AppMode::Editor) && self.editor.close_picker() {
                return;
            }
            self.return_to_menu();
            return;
        }
        if matches!(self.mode, AppMode::Play) && is_key_pressed(KeyCode::Tab) {
            if self.map.id.starts_with("community-") {
                self.set_status("Community courses are read-only");
            } else if matches!(self.current_choice, MapChoice::Saved(_)) {
                self.mode = AppMode::Editor;
                self.capture_cursor(false);
                self.show_help = false;
                self.show_leaderboard = false;
            } else {
                self.set_status("Default maps are read-only; create a custom map from My Maps");
            }
            return;
        }

        match self.mode {
            AppMode::Menu => self.update_menu(),
            AppMode::Play => self.update_play(delta),
            AppMode::Editor => {
                if matches!(self.editor.update(&mut self.map, delta), EditorAction::Play) {
                    self.leave_editor();
                }
            }
            AppMode::Replay => self.update_replay(delta),
        }
    }

    pub fn start_in_editor(&mut self) {
        self.start_new_editor_map();
    }

    #[cfg(target_arch = "wasm32")]
    fn online_update(&mut self) -> bool {
        #[derive(serde::Deserialize)]
        struct Watch {
            ticks: u32,
            name: String,
            recording: icebound::race::Recording,
        }
        #[link(wasm_import_module = "env")]
        unsafe extern "C" {
            fn ice_online(screen: i32, course: i32) -> i32;
            fn ice_copy(dest: *mut u8, len: usize);
        }
        let course = match self.current_choice {
            MapChoice::Default(i)
                if !matches!(self.mode, AppMode::Menu) || self.menu.preview_allowed() =>
            {
                i as i32
            }
            _ => -1,
        };
        let screen = match self.mode {
            AppMode::Menu if self.menu.viewing_board() => 2,
            AppMode::Menu => 1,
            AppMode::Play if self.show_leaderboard => 4,
            AppMode::Play
                if self.race.finished()
                    && self.map.id.starts_with("custom-")
                    && !self.show_help =>
            {
                5
            }
            AppMode::Play if self.race.finished() && !self.show_help => 3,
            _ => 0,
        };
        let len = unsafe { ice_online(screen, course) };
        if len <= 0 {
            return len < 0;
        }
        if screen == 0 || len as usize > icebound::race::MAX_BYTES + 1024 {
            self.set_status("Cannot open this online replay");
            return true;
        }
        let mut bytes = vec![0; len as usize];
        unsafe { ice_copy(bytes.as_mut_ptr(), bytes.len()) }
        if screen == 1 {
            #[derive(serde::Deserialize)]
            struct OpenCourse {
                map: SkateMap,
                edit: bool,
            }
            let Ok(OpenCourse { mut map, edit }) = serde_json::from_slice(&bytes) else {
                self.set_status("Invalid course response");
                return true;
            };
            if let Err(reason) = map.validate_public() {
                self.set_status(reason);
                return true;
            }
            if !edit {
                map.id = format!("community-{}-{}", map.id, icebound::race::layout(&map));
            }
            let path = PathBuf::from(format!("maps/{}.json", map.id));
            self.install_map(map, path.clone(), MapChoice::Saved(path));
            self.menu.just_unlocked = None;
            self.mode = if edit { AppMode::Editor } else { AppMode::Play };
            self.capture_cursor(!edit);
            return true;
        }
        if course < 0 {
            return true;
        }
        let result = serde_json::from_slice::<Watch>(&bytes)
            .map_err(|_| "Invalid replay response")
            .and_then(|watch| {
                let time = watch.ticks as f32 / icebound::race::HZ as f32;
                let samples = watch.recording.playback(&self.map, time)?;
                let mut runs = vec![ReplayRun::new(
                    format!("VERIFIED  |  {}  |  {}", watch.name, format_time(time)),
                    samples,
                )];
                if !self.ghost_samples.is_empty() && runs[0].samples != self.ghost_samples {
                    runs.push(ReplayRun::new("LOCAL RECORD", self.ghost_samples.clone()));
                }
                ReplayState::new_comparison(runs).ok_or("No replay data")
            });
        match result {
            Ok(replay) => {
                self.enter_replay(replay);
            }
            Err(error) => self.set_status(error),
        }
        true
    }

    fn update_menu(&mut self) {
        let before = self.settings;
        let action = self
            .menu
            .update(self.records.entries.len(), &mut self.settings);
        if self.settings != before {
            if before.fullscreen != self.settings.fullscreen {
                set_fullscreen(self.settings.fullscreen);
            }
            if before.volume != self.settings.volume
                && let Some(sound) = &mut self.sound
            {
                sound.volume(self.settings.volume);
                self.cue(Cue::Select);
            }
            if let Err(e) = self.settings.save() {
                self.set_status(format!("Could not save settings: {e}"));
            }
        }
        if !matches!(action, MenuAction::None) {
            self.cue(Cue::Select);
        }
        match action {
            MenuAction::None => {}
            MenuAction::Preview(choice) => {
                if let Err(error) = self.prepare_choice(choice) {
                    self.set_status(error);
                }
            }
            MenuAction::Play(choice) => self.play_course(choice),
            MenuAction::Edit(choice) => match self.prepare_choice(choice) {
                Ok(()) => {
                    if matches!(self.current_choice, MapChoice::Saved(_)) {
                        self.mode = AppMode::Editor;
                        self.capture_cursor(false);
                    } else {
                        self.set_status("Default maps are read-only");
                    }
                }
                Err(error) => self.set_status(error),
            },
            MenuAction::NewMap => self.start_new_editor_map(),
            MenuAction::CompareReplays(indices) => {
                self.start_replay_comparison(&indices);
            }
            MenuAction::Refresh => {
                let choice = self.menu.selected_choice();
                if let Err(error) = self.prepare_choice(choice) {
                    self.set_status(error);
                }
            }
        }
    }

    fn play_course(&mut self, choice: MapChoice) {
        self.status_ttl = 0.;
        match self.prepare_choice(choice) {
            Ok(()) => {
                self.menu.just_unlocked = None;
                self.mode = AppMode::Play;
                self.capture_cursor(true);
            }
            Err(error) => self.set_status(error),
        }
    }

    fn prepare_choice(&mut self, choice: MapChoice) -> Result<(), String> {
        let (map, map_path) = match &choice {
            MapChoice::Default(index) => {
                let map = SkateMap::default_map(*index);
                let path = PathBuf::from("maps").join(format!("{}-custom.json", map.id));
                (map, path)
            }
            MapChoice::Saved(path) => {
                let map = SkateMap::load(path).map_err(|error| error.to_string())?;
                (map, path.clone())
            }
        };
        self.install_map(map, map_path, choice);
        Ok(())
    }

    fn start_new_editor_map(&mut self) {
        let stamp = icebound::storage::now_ms();
        let map_id = format!("custom-{stamp}");
        let mut map = SkateMap::blank(90, 64, &map_id);
        map.name = "Untitled Custom Map".to_owned();
        map.set(2, 40, TileKind::Start);
        map.set(12, 40, TileKind::Finish);
        let path = PathBuf::from("maps").join(format!("{map_id}.json"));
        let choice = MapChoice::Saved(path.clone());
        self.install_map(map, path, choice);
        self.mode = AppMode::Editor;
        self.capture_cursor(false);
        self.set_status("New map ready. Hover a tile, paint it, then save.");
    }

    fn install_map(&mut self, map: SkateMap, map_path: PathBuf, choice: MapChoice) {
        let records_path = RecordBook::path_for(&map.id);
        let records = match RecordBook::load(&records_path, &map.id) {
            Ok(records) => records,
            Err(error) => {
                self.set_status(format!("Records unavailable: {error}"));
                RecordBook {
                    map_id: map.id.clone(),
                    entries: Vec::new(),
                }
            }
        };
        self.ghost_samples = records.best_ghost(&map);
        self.records = records;
        self.records_path = records_path;
        self.menu_route = menu_route_for(&map);
        self.map_path = map_path.clone();
        self.map = map;
        self.current_choice = choice;
        self.editor.save_path = map_path;
        self.editor.focus_on_start(&self.map);
        self.reset_race();
        self.show_leaderboard = false;
        self.show_help = false;
        self.replay = None;
        self.replay_drag = None;
    }

    fn return_to_menu(&mut self) {
        self.status_ttl = 0.;
        self.capture_cursor(false);
        self.mode = AppMode::Menu;
        self.menu.refresh();
        self.menu.select_choice(self.current_choice.clone());
        let selected = self.menu.selected_choice();
        if selected != self.current_choice
            && let Err(error) = self.prepare_choice(selected)
        {
            self.set_status(error);
        }
    }

    fn update_play(&mut self, delta: f32) {
        if !self.race.finished()
            && !self.cursor_locked
            && is_mouse_button_pressed(MouseButton::Left)
            && !self.show_help
            && !self.show_leaderboard
        {
            self.capture_cursor(true);
        }

        if is_key_pressed(KeyCode::G) {
            self.settings.ghost = !self.settings.ghost;
            self.set_status(if self.settings.ghost {
                "Best-run ghost enabled"
            } else {
                "Ghost hidden"
            });
            if let Err(e) = self.settings.save() {
                self.set_status(format!("Could not save settings: {e}"));
            }
        }
        if is_key_pressed(KeyCode::L) {
            self.show_leaderboard = !self.show_leaderboard;
            self.show_help = false;
            if self.show_leaderboard {
                self.capture_cursor(false);
            }
        }
        if is_key_pressed(KeyCode::H) {
            self.show_help = !self.show_help;
            self.show_leaderboard = false;
            if self.show_help {
                self.capture_cursor(false);
            }
        }
        let click = if self.race.finished() && !self.show_help && !self.show_leaderboard {
            let next = self
                .menu
                .next_course(&self.current_choice, self.race.elapsed());
            let action = finish_click(next.is_some());
            if let Some(index) = next
                && (action == Some(FinishAction::Next) || is_key_pressed(KeyCode::Enter))
            {
                self.cue(Cue::Select);
                self.play_course(MapChoice::Default(index));
                return;
            }
            action
        } else {
            None
        };
        if (is_key_pressed(KeyCode::V) || click == Some(FinishAction::Replay))
            && !self.show_help
            && !self.show_leaderboard
        {
            if self.start_preferred_replay() {
                return;
            }
            self.set_status("Complete a run before opening a replay");
        }
        if self.show_leaderboard
            && let Some(index) = pressed_record_number()
            && self.start_leaderboard_replay(index)
        {
            return;
        }
        if (is_key_pressed(KeyCode::R) || click == Some(FinishAction::Retry))
            && !self.show_help
            && !self.show_leaderboard
        {
            self.restart_run();
        }
        if is_key_pressed(KeyCode::B)
            && !self.race.finished()
            && !self.show_help
            && !self.show_leaderboard
        {
            self.pending_respawn = true;
        }

        if self.race.finished() || self.show_leaderboard || self.show_help || !self.cursor_locked {
            return;
        }

        let (mouse_yaw_delta, pitch_delta) =
            if let Some((delta_x, delta_y)) = self.mouse_capture.poll_pixel_motion() {
                pixel_mouse_view_delta(delta_x, delta_y)
            } else {
                mouse_view_delta(mouse_delta_position(), screen_width(), screen_height())
            };
        let (mouse_yaw_delta, pitch_delta) = self.settings.look((mouse_yaw_delta, pitch_delta));
        self.pending_yaw += mouse_yaw_delta;
        self.pending_pitch += pitch_delta;

        self.step_time += delta;
        let steps = (self.step_time / FIXED_DT) as u32;
        if steps == 0 {
            return;
        }
        self.step_time -= steps as f32 * FIXED_DT;
        let look = [
            std::mem::take(&mut self.pending_yaw) / steps as f32,
            std::mem::take(&mut self.pending_pitch) / steps as f32,
        ];
        let keys = race_keys(is_key_down);
        for _ in 0..steps {
            let respawn = std::mem::take(&mut self.pending_respawn);
            let was_started = self.race.started();
            let (step, crossing) = self.race.tick(&self.map, Input::new(keys, look, respawn));
            if !was_started && self.race.started() {
                self.cue(Cue::Select);
                self.status_ttl = 0.;
            }
            if respawn {
                self.set_status(if self.race.gates.splits.is_empty() {
                    "Back at start"
                } else {
                    "Back at last gate"
                });
            }
            if step.boosted {
                self.cue(Cue::Boost);
                self.set_status("BOOST PAD");
                self.status_ttl = 0.8;
            }
            if step.wall_impact > 20.0 && self.impact_cooldown <= 0.0 {
                self.cue(Cue::Impact);
                self.set_status("WALL TAP - keep the tangent moving");
                self.status_ttl = 0.8;
                self.impact_cooldown = 0.8;
            }
            self.process_gates(crossing);
            if self.race.finished() {
                break;
            }
        }
    }

    fn cue(&self, cue: Cue) {
        if let Some(sound) = &self.sound {
            sound.play(cue);
        }
    }

    fn process_gates(&mut self, crossing: Option<Crossing>) {
        match crossing {
            Some(Crossing::Checkpoint(index)) => {
                self.cue(Cue::Gate);
                let label = if self.race.gates.open(self.race.elapsed()) {
                    "FINISH OPEN"
                } else {
                    "GATE CLEAR"
                };
                let gap = self
                    .ghost_samples
                    .iter()
                    .find(|sample| self.settings.ghost && sample.gate == Some(index))
                    .map(|sample| format!("    Ghost {:+.2}s", self.race.elapsed() - sample.time))
                    .unwrap_or_default();
                self.set_status(format!(
                    "{label}    {} / {}    {}{gap}",
                    self.race.gates.splits.len(),
                    self.race.gates.total,
                    format_time(self.race.elapsed())
                ));
                self.status_ttl = 1.65;
            }
            Some(Crossing::Locked(left)) => {
                self.cue(Cue::Locked);
                self.set_status(format!("FINISH LOCKED    |    Gates left: {left}"));
            }
            Some(Crossing::Finish) => self.finish_run(),
            None => {}
        }
    }

    fn finish_run(&mut self) {
        self.finished_at = get_time();
        self.menu.just_unlocked = None;
        self.cue(Cue::Finish);
        self.previous_best = self.records.best().map(|entry| entry.time);
        self.records.submit(&self.player_name, &self.race);
        match self.records.save(&self.records_path) {
            Ok(()) => {
                if let MapChoice::Default(index) = self.current_choice
                    && let Some(entry) = self.records.best()
                {
                    self.menu.record_finish(index, entry.time);
                }
                self.ghost_samples = self.records.best_ghost(&self.map);
                self.status_ttl = 0.;
            }
            Err(error) => self.set_status(format!("Run complete, but save failed: {error}")),
        }
        if let Err(error) = self.records.export_latest(&self.race) {
            self.set_status(format!("Replay export failed: {error}"));
        } else {
            #[cfg(target_arch = "wasm32")]
            if matches!(self.current_choice, MapChoice::Default(_)) {
                #[link(wasm_import_module = "env")]
                unsafe extern "C" {
                    fn ice_submit();
                }
                unsafe { ice_submit() }
            } else if self.map.id.starts_with("custom-") {
                custom_event(&self.map, true);
            }
        }
        self.capture_cursor(false);
    }

    fn reset_race(&mut self) {
        self.race = Race::new(&self.map);
        self.step_time = 0.0;
        self.pending_yaw = 0.0;
        self.pending_pitch = 0.;
        self.pending_respawn = false;
        self.impact_cooldown = 0.;
    }

    fn restart_run(&mut self) {
        self.reset_race();
        self.capture_cursor(true);
        self.set_status("Run reset");
    }

    fn start_preferred_replay(&mut self) -> bool {
        if self.race.finished() {
            let samples = match self
                .race
                .recording()
                .playback(&self.map, self.race.elapsed())
            {
                Ok(samples) => samples,
                Err(error) => {
                    self.set_status(error);
                    return true;
                }
            };
            return ReplayState::finish_comparison(
                &samples,
                &self.ghost_samples,
                &self.player_name,
            )
            .is_some_and(|replay| self.enter_replay(replay));
        }
        let Some(entry) = self.records.best() else {
            return false;
        };
        let samples = self.ghost_samples.clone();
        let label = format!(
            "LOCAL RECORD  |  {}  |  {}",
            entry.player,
            format_time(entry.time)
        );
        self.start_replay(samples, label)
    }

    fn start_leaderboard_replay(&mut self, index: usize) -> bool {
        let Some(entry) = self.records.entries.get(index) else {
            return false;
        };
        let samples = match entry.playback(&self.map) {
            Ok(samples) => samples,
            Err(error) => {
                self.set_status(error);
                return true;
            }
        };
        let label = format!(
            "#{}  {}  |  {}",
            index + 1,
            entry.player,
            format_time(entry.time)
        );
        self.start_replay(samples, label)
    }

    fn start_replay_comparison(&mut self, indices: &[usize]) -> bool {
        let mut runs = Vec::with_capacity(indices.len());
        for index in indices {
            let Some(entry) = self.records.entries.get(*index) else {
                continue;
            };
            let samples = match entry.playback(&self.map) {
                Ok(samples) => samples,
                Err(error) => {
                    self.set_status(error);
                    return false;
                }
            };
            runs.push(ReplayRun::new(
                format!(
                    "#{}  {}  |  {}",
                    index + 1,
                    entry.player,
                    format_time(entry.time)
                ),
                samples,
            ));
        }
        let Some(replay) = ReplayState::new_comparison(runs) else {
            self.set_status("The selected records do not contain replay data");
            return false;
        };
        self.enter_replay(replay)
    }

    fn start_replay(&mut self, samples: Vec<GhostSample>, label: String) -> bool {
        let Some(replay) = ReplayState::new(samples, label) else {
            return false;
        };
        self.enter_replay(replay)
    }

    fn enter_replay(&mut self, replay: ReplayState) -> bool {
        self.race.gates = Gates::new(&self.map);
        self.race.gates.splits.extend(
            replay.runs()[0]
                .samples
                .iter()
                .filter_map(|s| s.gate.map(|index| (index, s.time))),
        );
        self.status_ttl = 0.;
        self.replay = Some(replay);
        self.replay_drag = None;
        self.mode = AppMode::Replay;
        self.show_help = false;
        self.show_leaderboard = false;
        self.capture_cursor(false);
        true
    }

    fn update_replay(&mut self, delta: f32) {
        let Some(replay) = &mut self.replay else {
            return;
        };
        if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::Right) {
            replay.seek(
                replay.elapsed()
                    + if is_key_pressed(KeyCode::Left) {
                        -1.
                    } else {
                        1.
                    },
            );
            return;
        }
        if replay.phase() == ReplayPhase::Overview {
            let (mouse_x, mouse_y) = mouse_position();
            let mouse = vec2(mouse_x, mouse_y);
            let button_hovered = replay_first_person_button_hovered();
            if (button_hovered && is_mouse_button_pressed(MouseButton::Left))
                || is_key_pressed(KeyCode::Space)
                || is_key_pressed(KeyCode::Enter)
                || is_key_pressed(KeyCode::F)
            {
                replay.skip_overview();
                self.replay_drag = None;
                return;
            }
            if is_key_pressed(KeyCode::R) {
                replay.reset_view();
                self.replay_drag = None;
                return;
            }
            if is_mouse_button_down(MouseButton::Left)
                && let Some(time) = replay_timeline_time_from_mouse(replay.duration())
            {
                replay.seek(time);
                self.replay_drag = None;
                return;
            }

            let wheel = mouse_wheel().1;
            if wheel.abs() > 0.0 {
                replay.zoom(if wheel > 0.0 { 1.12 } else { 1.0 / 1.12 });
            }
            let dragging = !button_hovered
                && (is_mouse_button_down(MouseButton::Left)
                    || is_mouse_button_down(MouseButton::Middle));
            if dragging {
                if let Some(previous) = self.replay_drag {
                    replay.pan_pixels(mouse.x - previous.x, mouse.y - previous.y);
                }
                self.replay_drag = Some(mouse);
            } else {
                self.replay_drag = None;
            }
            return;
        }

        if is_key_pressed(KeyCode::R) || is_key_pressed(KeyCode::Space) {
            replay.restart();
            self.replay_drag = None;
            return;
        }
        replay.update(delta);
    }

    fn leave_editor(&mut self) {
        if let Err(error) = self.map.validate() {
            self.set_status(format!("Cannot play this map: {error}"));
            return;
        }
        self.records_path = RecordBook::path_for(&self.map.id);
        match RecordBook::load(&self.records_path, &self.map.id) {
            Ok(records) => self.records = records,
            Err(error) => self.set_status(format!("Records unavailable: {error}")),
        }
        self.ghost_samples = self.records.best_ghost(&self.map);
        self.mode = AppMode::Play;
        self.editor.save_path = self.map_path.clone();
        self.restart_run();
        self.set_status("Course ready");
    }

    pub fn draw(&self) {
        match self.mode {
            AppMode::Menu => self.draw_menu(),
            AppMode::Play => self.draw_play(),
            AppMode::Editor => {
                self.editor.draw(&self.map);
                draw_toast(&self.status, self.status_ttl);
            }
            AppMode::Replay => {
                self.draw_replay();
                draw_toast(&self.status, self.status_ttl);
            }
        }
    }

    fn draw_menu(&self) {
        if self.menu.preview_allowed() {
            draw_menu_background(
                &self.map,
                &self.menu_route,
                &self.ghost_samples,
                get_time() as f32,
            );
        } else {
            set_default_camera();
            clear_background(color_u8!(5, 13, 26, 255));
        }
        self.menu.draw(&self.map, &self.records, &self.settings);
        draw_toast(&self.status, self.status_ttl);
    }

    fn draw_play(&self) {
        let ghost = sample_ghost(&self.ghost_samples, self.race.elapsed());
        let mut view = self.race.player;
        view.yaw += self.pending_yaw;
        view.pitch += self.pending_pitch;
        view.position -= vec3(view.velocity.x, 0.0, view.velocity.y) * (FIXED_DT - self.step_time);
        draw_world(
            &self.map,
            &view,
            &self.race.gates,
            ghost.filter(|_| self.settings.ghost && !self.race.finished()),
            self.race.elapsed(),
            self.settings.fov,
        );

        if self.race.finished() {
            let campaign = match self.current_choice {
                MapChoice::Default(index) => Some(&crate::map::DEFAULT_MAPS[index]),
                MapChoice::Saved(_) => None,
            };
            draw_finish(
                &self.map.name,
                self.race.elapsed(),
                self.previous_best,
                self.race.gates.total,
                self.race.player.speed(),
                FinishProgress {
                    campaign,
                    next: self
                        .menu
                        .next_course(&self.current_choice, self.race.elapsed()),
                    unlocked: self.menu.just_unlocked,
                    age: (get_time() - self.finished_at) as f32,
                },
            );
        } else {
            draw_play_hud(
                &view,
                HudState {
                    elapsed: self.race.elapsed(),
                    gates: &self.race.gates,
                    map: &self.map,
                    run_started: self.race.started(),
                    ghost: ghost.filter(|_| self.settings.ghost),
                    carve: self.settings.carve,
                },
            );
        }
        if !self.race.finished() && !self.cursor_locked && !self.show_help && !self.show_leaderboard
        {
            draw_centered_notice("PAUSED", "Click anywhere to lock the mouse", SKYBLUE);
        }
        if self.show_leaderboard {
            let mut lines = Vec::new();
            if self.records.entries.is_empty() {
                lines.push(
                    "No saved runs yet. Complete the course to set the first time.".to_owned(),
                );
            } else {
                for (index, entry) in self.records.entries.iter().enumerate() {
                    lines.push(format!(
                        "{:>2}.  {:<20}  {}",
                        index + 1,
                        entry.player,
                        format_time(entry.time)
                    ));
                }
            }
            draw_overlay_panel(
                &format!("{}  /  LOCAL TIMES", self.map.name.to_uppercase()),
                &lines,
                "Press 1-8 to replay a row   |   L closes",
            );
        }
        if self.show_help {
            let help = vec![
                "W gets you to 50 km/h. Carve the ideal radius to build more speed.".to_owned(),
                "A/Q: perfect left turn. D/E: perfect right turn. S: brake.".to_owned(),
                "Mouse: look and set the carve. Higher speed needs a slower, wider turn."
                    .to_owned(),
                "Match the PERFECT CARVE target to gain speed during smooth steering.".to_owned(),
                "Cross every amber gate in any order, then cross the finish line.".to_owned(),
                "V: replay the best or current run, starting with a top-down speed heat path."
                    .to_owned(),
                "R: restart timer and run. B: respawn without resetting time.".to_owned(),
                "Tab: custom map editor. F5/F9: save/load. F8: sound on/off.".to_owned(),
                "Esc or F10: return to the map-selection menu.".to_owned(),
            ];
            draw_overlay_panel("HOW TO SKATE", &help, "H closes this panel");
        }
        draw_toast(&self.status, self.status_ttl);
    }

    fn capture_cursor(&mut self, locked: bool) {
        self.cursor_locked = locked;
        set_cursor_grab(locked);
        show_mouse(!locked);
        if locked {
            self.mouse_capture.recenter();
        }
    }

    fn draw_replay(&self) {
        let Some(replay) = &self.replay else {
            return;
        };
        if replay.phase() == ReplayPhase::Overview {
            draw_replay_overview(
                &self.map,
                replay.runs(),
                replay.view_center(),
                replay.view_tile(),
                replay.elapsed(),
                replay.duration(),
            );
            return;
        }

        let sample = replay.sample();
        let player = Player {
            position: vec3(sample.x, sample.y, sample.z),
            vertical_speed: 0.,
            velocity: vec2(sample.yaw.cos(), sample.yaw.sin()) * sample.speed,
            yaw: sample.yaw,
            pitch: sample.pitch,
            carve: CarveRating {
                score: sample.speed_creation,
                actual_rate: 0.0,
                ideal_rate: 0.0,
                turn_ratio: 0.0,
                speed_gain: 0.0,
                turn_direction: 0.0,
                sharp_exposure: 0.0,
                active: true,
            },
            last_boost_cell: None,
        };
        draw_world(
            &self.map,
            &player,
            &self.race.gates,
            None,
            replay.elapsed(),
            self.settings.fov,
        );
        for (index, ghost) in replay.comparison_samples() {
            if index > 0 {
                draw_replay_comparison_ghost(ghost, index);
            }
        }
        draw_replay_hud(sample, replay.label(), replay.duration(), replay.complete());
        if replay.complete() {
            draw_centered_notice(
                "REPLAY COMPLETE",
                "R or Space restarts with the route heatmap  |  Esc opens menu",
                SKYBLUE,
            );
        }
    }

    fn set_status(&mut self, status: impl Into<String>) {
        self.status = status.into();
        self.status_ttl = 4.0;
    }
}

fn race_keys(down: impl Fn(KeyCode) -> bool) -> [bool; 4] {
    [
        down(KeyCode::W),
        down(KeyCode::S),
        down(KeyCode::A) || down(KeyCode::Q),
        down(KeyCode::D) || down(KeyCode::E),
    ]
}

fn menu_route_for(map: &SkateMap) -> Vec<Vec2> {
    let route = map.route_centers();
    if route.len() >= 2 {
        return route;
    }
    match (
        map.start_position(),
        map.cells
            .iter()
            .position(|cell| cell.kind == TileKind::Finish),
    ) {
        (Some(start), Some(finish_index)) => {
            let finish = SkateMap::tile_center(finish_index % map.width, finish_index / map.width);
            vec![vec2(start.x, start.z), vec2(finish.x, finish.z)]
        }
        _ => route,
    }
}

fn mouse_view_delta(raw_delta: Vec2, width: f32, height: f32) -> (f32, f32) {
    let pixel_delta = vec2(raw_delta.x * width * 0.5, raw_delta.y * height * 0.5);
    (
        -pixel_delta.x * LOOK_RADIANS_PER_PIXEL,
        pixel_delta.y * LOOK_RADIANS_PER_PIXEL,
    )
}

fn pixel_mouse_view_delta(delta_x: i32, delta_y: i32) -> (f32, f32) {
    (
        delta_x as f32 * LOOK_RADIANS_PER_PIXEL,
        -delta_y as f32 * LOOK_RADIANS_PER_PIXEL,
    )
}

fn pressed_record_number() -> Option<usize> {
    const KEYS: [KeyCode; 8] = [
        KeyCode::Key1,
        KeyCode::Key2,
        KeyCode::Key3,
        KeyCode::Key4,
        KeyCode::Key5,
        KeyCode::Key6,
        KeyCode::Key7,
        KeyCode::Key8,
    ];
    KEYS.into_iter().position(is_key_pressed)
}

#[cfg(target_arch = "wasm32")]
pub fn command_line_settings() -> (Option<PathBuf>, String, bool, bool) {
    (None, "LOCAL".into(), false, false)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn command_line_settings() -> (Option<PathBuf>, String, bool, bool) {
    let mut args = std::env::args().skip(1);
    let mut map_path = None;
    let mut player_name = std::env::var("ICEBOUND_NAME")
        .ok()
        .unwrap_or_else(|| "LOCAL".to_owned());
    let mut start_editor = false;
    let mut help = false;
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--map" => {
                if let Some(path) = args.next() {
                    map_path = Some(PathBuf::from(path));
                } else {
                    eprintln!("--map requires a path");
                    help = true;
                }
            }
            "--name" => {
                if let Some(name) = args.next() {
                    player_name = name;
                } else {
                    eprintln!("--name requires a value");
                    help = true;
                }
            }
            "--editor" => start_editor = true,
            "--help" | "-h" => help = true,
            _ => {
                eprintln!("unknown argument: {argument}");
                help = true;
            }
        }
    }
    (map_path, player_name, start_editor, help)
}

pub fn print_help() {
    println!("Icebound");
    println!("  cargo run --release -- [--map maps/course.json] [--name SKATER] [--editor]");
    println!();
    println!("Controls:");
    println!("  W skate, S brake, A/Q and D/E turn, mouse adds steering");
    println!("  Cross every gate in any order, then cross the finish line.");
    println!("  F8             toggle sound");
    println!("  R / B          restart / checkpoint respawn");
    println!("  Tab            top-down map editor");
    println!("  V / G / L / H  replay / ghost / leaderboard / help");
    println!("  Esc / F10      return to the map-selection menu");
    println!();
    println!(
        "Editor: 3 selects a 90-degree turn, 4 opens turns, 5 opens straights, Q/E rotates, M flips, V paints walls."
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_mouse_delta_is_converted_to_normal_fps_directions() {
        let raw_right = -20.0 / 1440.0 * 2.0;
        let raw_up = 20.0 / 900.0 * 2.0;
        let (yaw, pitch) = mouse_view_delta(vec2(raw_right, raw_up), 1440.0, 900.0);
        assert!(yaw > 0.0, "moving right should look right");
        assert!(pitch > 0.0, "moving up should look up");
        assert!((yaw - 20.0 * LOOK_RADIANS_PER_PIXEL).abs() < 0.0001);
        assert!((pitch - 20.0 * LOOK_RADIANS_PER_PIXEL).abs() < 0.0001);

        let (wide_yaw, wide_pitch) =
            mouse_view_delta(vec2(raw_right * 0.5, raw_up * 0.5), 2880.0, 1800.0);
        assert!((wide_yaw - yaw).abs() < 0.0001);
        assert!((wide_pitch - pitch).abs() < 0.0001);
    }

    #[test]
    fn direct_pixel_mouse_motion_keeps_every_frame() {
        let (yaw, pitch) = pixel_mouse_view_delta(20, -20);
        assert!((yaw - 20.0 * LOOK_RADIANS_PER_PIXEL).abs() < 0.0001);
        assert!((pitch - 20.0 * LOOK_RADIANS_PER_PIXEL).abs() < 0.0001);
        assert_eq!(pixel_mouse_view_delta(0, 0), (0.0, 0.0));
    }

    #[test]
    fn turn_aliases_do_not_stack() {
        use KeyCode::*;
        for (key, alias) in [(A, Q), (D, E)] {
            let single = race_keys(|k| k == key);
            assert_eq!(single, race_keys(|k| k == alias));
            assert_eq!(single, race_keys(|k| k == key || k == alias));
        }
        assert_eq!(race_keys(|k| k == W || k == A), [true, false, true, false]);
        assert_eq!(race_keys(|k| k == S || k == D), [false, true, false, true]);
    }
}
