use std::{error::Error, path::PathBuf};

use macroquad::prelude::*;

use crate::text::{draw_text, measure_text};

use crate::{
    award::{Medal, padlock},
    leaderboard::{Leaderboard, MAX_LINES, MENU_STYLE, ReplayPick},
    map::{DEFAULT_MAPS, SkateMap},
    records::RecordBook,
    render::format_time,
    settings::Settings,
    tile_texture,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MapChoice {
    Default(usize),
    Saved(PathBuf),
    /// A published course by its community id (one board per published layout).
    Community(String),
}

/// The ranking-server course id for a choice, if it has world records.
pub fn course_of(choice: &MapChoice) -> Option<String> {
    match choice {
        MapChoice::Default(index) => DEFAULT_MAPS.get(*index).map(|spec| spec.id.to_owned()),
        MapChoice::Community(id) => Some(id.clone()),
        MapChoice::Saved(_) => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuTab {
    Maps,
    SavedMaps,
    Community,
    Leaderboard,
    Settings,
}

const TABS: [MenuTab; 5] = [
    MenuTab::Maps,
    MenuTab::SavedMaps,
    MenuTab::Community,
    MenuTab::Leaderboard,
    MenuTab::Settings,
];
const REQUIREMENTS: [usize; 5] = [0, 2, 5, 9, 14];
const TIERS: [&str; 5] = ["ROOKIE", "SPORT", "PRO", "ELITE", "MASTER"];

pub enum MenuAction {
    None,
    Preview(MapChoice),
    Play(MapChoice),
    Edit(MapChoice),
    NewMap,
    CompareReplays(Vec<ReplayPick>),
    Refresh,
}

#[derive(Clone, Debug)]
struct SavedMapEntry {
    choice: MapChoice,
    id: String,
    name: String,
    detail: String,
    best_time: Option<f32>,
    preview: MapPreview,
}

/// A published course from the ranking server.
#[derive(Clone, Debug)]
struct CommunityEntry {
    card: SavedMapEntry,
    /// The map as published, with its editable `custom-` id.
    source: SkateMap,
    mine: bool,
}

#[cfg(target_arch = "wasm32")]
#[derive(serde::Deserialize)]
struct CommunityCourse {
    id: String,
    creator: String,
    ticks: u32,
    mine: bool,
    map: SkateMap,
}

#[derive(Clone, Debug)]
struct MapPreview {
    width: usize,
    height: usize,
    cells: Vec<PreviewCell>,
    route: Vec<Vec2>,
}

#[derive(Clone, Copy, Debug)]
struct PreviewCell {
    x: usize,
    z: usize,
    kind: crate::map::TileKind,
    rotation: u8,
    mirrored: bool,
}

impl MapPreview {
    fn draw_route(&self, area: Rect, color: Color) {
        let Some(&start) = self.route.first() else {
            return;
        };
        let (min, max) = self
            .route
            .iter()
            .fold((start, start), |(min, max), &p| (min.min(p), max.max(p)));
        let size = (max - min).max(Vec2::ONE);
        let scale = (area.w / size.x).min(area.h / size.y);
        let screen = |p: Vec2| area.center() + (p - (max + min) * 0.5) * scale;
        let mut a = screen(start);
        for &point in &self.route[1..] {
            let b = screen(point);
            draw_line(a.x, a.y, b.x, b.y, 3., color);
            a = b;
        }
        let p = screen(start);
        draw_circle(p.x, p.y, 3.8, WHITE);
        draw_rectangle(a.x - 3.5, a.y - 3.5, 7., 7., color);
    }

    fn from_map(map: &SkateMap) -> Self {
        let cells = map
            .cells
            .iter()
            .enumerate()
            .filter_map(|(index, cell)| {
                cell.kind.is_track().then_some(PreviewCell {
                    x: index % map.width,
                    z: index / map.width,
                    kind: cell.kind,
                    rotation: cell.rotation,
                    mirrored: cell.mirrored,
                })
            })
            .collect();
        Self {
            width: map.width,
            height: map.height,
            cells,
            route: map.route_centers(),
        }
    }
}

pub struct MainMenu {
    tab: MenuTab,
    setting_row: usize,
    selected_default: usize,
    selected_saved: usize,
    current_choice: MapChoice,
    default_best: [Option<f32>; DEFAULT_MAPS.len()],
    default_previews: Vec<MapPreview>,
    pub just_unlocked: Option<usize>,
    saved_maps: Vec<SavedMapEntry>,
    community: Vec<CommunityEntry>,
    selected_community: usize,
    community_status: Option<String>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    community_refresh: bool,
    pub board: Leaderboard,
    selected_replays: Vec<ReplayPick>,
    status: Option<String>,
}

impl MainMenu {
    pub fn new() -> Self {
        let default_previews = (0..DEFAULT_MAPS.len())
            .map(|index| MapPreview::from_map(&SkateMap::default_map(index)))
            .collect();
        let mut menu = Self {
            tab: MenuTab::Maps,
            setting_row: 0,
            selected_default: 0,
            selected_saved: 0,
            current_choice: MapChoice::Default(0),
            default_best: [None; DEFAULT_MAPS.len()],
            default_previews,
            just_unlocked: None,
            saved_maps: Vec::new(),
            community: Vec::new(),
            selected_community: 0,
            community_status: None,
            community_refresh: true,
            board: Leaderboard::new(),
            selected_replays: Vec::new(),
            status: None,
        };
        menu.refresh();
        menu
    }

    fn medal_count(&self) -> usize {
        self.default_best
            .iter()
            .zip(DEFAULT_MAPS.iter())
            .filter(|(best, spec)| best.and_then(|t| Medal::earned(spec, t)).is_some())
            .count()
    }

    fn locked(&self, index: usize, medals: usize) -> bool {
        (index > 0 && self.default_best[index - 1].is_none()) || medals < REQUIREMENTS[index / 5]
    }

    pub fn preview_allowed(&self) -> bool {
        match self.current_choice {
            MapChoice::Default(index) => !self.locked(index, self.medal_count()),
            MapChoice::Saved(_) | MapChoice::Community(_) => true,
        }
    }

    fn lock_reason(&self, index: usize) -> Option<String> {
        if index > 0 && self.default_best[index - 1].is_none() {
            return Some(format!("Finish {:02} first", index));
        }
        let required = REQUIREMENTS[index / 5];
        if self.medal_count() < required {
            return Some(format!("Need {required} medals"));
        }
        None
    }

    pub fn record_finish(&mut self, index: usize, best: f32) {
        let before = self.medal_count();
        let first_locked = (1..DEFAULT_MAPS.len()).find(|&i| self.locked(i, before));
        self.default_best[index] = Some(best);
        self.just_unlocked = first_locked.filter(|&i| !self.locked(i, self.medal_count()));
    }

    pub fn next_course(&self, current: &MapChoice, time: f32) -> Option<usize> {
        let MapChoice::Default(index) = *current else {
            return None;
        };
        let next = index + 1;
        (next < DEFAULT_MAPS.len()
            && Medal::earned(&DEFAULT_MAPS[index], time).is_some()
            && !self.locked(next, self.medal_count()))
        .then_some(next)
    }

    fn play_action(&mut self) -> MenuAction {
        if let MapChoice::Default(i) = self.current_choice
            && let Some(reason) = self.lock_reason(i)
        {
            self.status = Some(reason);
            return MenuAction::None;
        }
        MenuAction::Play(self.current_choice.clone())
    }

    pub fn update(&mut self, records: &RecordBook, settings: &mut Settings) -> MenuAction {
        if self.tab == MenuTab::SavedMaps
            && (is_key_pressed(KeyCode::N)
                || (is_mouse_button_pressed(MouseButton::Left)
                    && point_in_rect(mouse_position(), new_map_rect())))
        {
            return MenuAction::NewMap;
        }
        let next_tab = if is_key_pressed(KeyCode::Tab) {
            Some(TABS[(self.tab as usize + 1) % TABS.len()])
        } else {
            clicked_tab()
        };
        if let Some(tab) = next_tab {
            self.status = None;
            self.tab = tab;
            match tab {
                MenuTab::Community => self.community_refresh = true,
                MenuTab::Leaderboard => self.board.open(),
                _ => {}
            }
            if let Some(choice) = self.choice_for_tab() {
                self.selected_replays.clear();
                self.current_choice = choice.clone();
                return MenuAction::Preview(choice);
            }
            return MenuAction::None;
        }
        if self.tab == MenuTab::Settings {
            settings.update(&mut self.setting_row);
            return MenuAction::None;
        }
        if is_key_pressed(KeyCode::R) || is_key_pressed(KeyCode::F5) {
            self.refresh();
            self.board.request_refresh();
            self.community_refresh |= self.tab == MenuTab::Community;
            return MenuAction::Refresh;
        }
        if is_key_pressed(KeyCode::E) {
            return self.editor_action();
        }
        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Space) {
            return self.play_action();
        }

        match self.tab {
            MenuTab::Settings => unreachable!(),
            MenuTab::Maps => {
                if let Some((index, button)) =
                    clicked_card_button(DEFAULT_MAPS.len(), default_card_buttons)
                    && self.lock_reason(index).is_none()
                {
                    self.selected_default = index;
                    self.current_choice = MapChoice::Default(index);
                    return self.card_action(button);
                }
                if self.handle_default_navigation() {
                    self.status = None;
                    self.current_choice = MapChoice::Default(self.selected_default);
                    self.selected_replays.clear();
                    return MenuAction::Preview(self.current_choice.clone());
                }
            }
            MenuTab::SavedMaps => {
                if let Some((index, button)) =
                    clicked_card_button(self.saved_maps.len(), saved_card_buttons)
                    && let Some(saved) = self.saved_maps.get(index)
                {
                    self.selected_saved = index;
                    self.current_choice = saved.choice.clone();
                    return self.card_action(button);
                }
                if navigate_cards(&mut self.selected_saved, self.saved_maps.len())
                    && let Some(saved) = self.saved_maps.get(self.selected_saved)
                {
                    self.current_choice = saved.choice.clone();
                    self.selected_replays.clear();
                    return MenuAction::Preview(self.current_choice.clone());
                }
            }
            MenuTab::Community => {
                if let Some((index, button)) =
                    clicked_card_button(self.community.len(), saved_card_buttons)
                    && let Some(entry) = self.community.get(index)
                {
                    self.selected_community = index;
                    self.current_choice = entry.card.choice.clone();
                    return self.card_action(button);
                }
                if navigate_cards(&mut self.selected_community, self.community.len())
                    && let Some(entry) = self.community.get(self.selected_community)
                {
                    self.current_choice = entry.card.choice.clone();
                    self.selected_replays.clear();
                    return MenuAction::Preview(self.current_choice.clone());
                }
            }
            MenuTab::Leaderboard => {
                if !self.preview_allowed() {
                    return MenuAction::None;
                }
                let course = self.course_id();
                if let Some(pick) =
                    self.board
                        .update(board_area(), MENU_STYLE, course.as_deref(), records)
                {
                    self.toggle_replay_selection(pick);
                }
                if compare_button_hovered()
                    && is_mouse_button_pressed(MouseButton::Left)
                    && !self.selected_replays.is_empty()
                {
                    return MenuAction::CompareReplays(self.selected_replays.clone());
                }
            }
        }

        if play_button_hovered() && is_mouse_button_pressed(MouseButton::Left) {
            return self.play_action();
        }
        if self.editable() && edit_button_hovered() && is_mouse_button_pressed(MouseButton::Left) {
            return self.editor_action();
        }
        MenuAction::None
    }

    /// A card's LEADERBOARD (0) or START (1) button, for the card just selected.
    fn card_action(&mut self, button: usize) -> MenuAction {
        if button == 1 {
            return self.play_action();
        }
        self.open_leaderboard();
        MenuAction::Preview(self.current_choice.clone())
    }

    fn open_leaderboard(&mut self) {
        self.selected_replays.clear();
        self.tab = MenuTab::Leaderboard;
        self.board.open();
    }

    /// World records for the menu's course; locked campaign courses have none yet.
    pub fn course_id(&self) -> Option<String> {
        course_of(&self.current_choice).filter(|_| self.preview_allowed())
    }

    fn editable(&self) -> bool {
        match &self.current_choice {
            MapChoice::Saved(_) => true,
            MapChoice::Community(id) => self.community_entry(id).is_some_and(|entry| entry.mine),
            MapChoice::Default(_) => false,
        }
    }

    fn community_entry(&self, id: &str) -> Option<&CommunityEntry> {
        self.community
            .iter()
            .find(|entry| entry.card.choice == MapChoice::Community(id.to_owned()))
    }

    /// The course as played from Community: its id names the published layout.
    pub fn community_map(&self, id: &str) -> Option<SkateMap> {
        let mut map = self.community_entry(id)?.source.clone();
        map.id = id.to_owned();
        Some(map)
    }

    /// The creator's editable copy of a published course.
    pub fn community_source(&self, id: &str) -> Option<SkateMap> {
        self.community_entry(id)
            .filter(|entry| entry.mine)
            .map(|entry| entry.source.clone())
    }

    #[cfg(target_arch = "wasm32")]
    pub fn take_community_refresh(&mut self) -> bool {
        std::mem::take(&mut self.community_refresh)
    }

    /// Replaces the Community list with the server's `/api/courses` response.
    #[cfg(target_arch = "wasm32")]
    pub fn set_community(&mut self, data: &[u8]) {
        #[derive(serde::Deserialize)]
        struct Listing {
            #[serde(default)]
            courses: Vec<serde_json::Value>,
            #[serde(default)]
            error: Option<String>,
            #[serde(default)]
            loading: bool,
        }
        let listing: Listing = match serde_json::from_slice(data) {
            Ok(listing) => listing,
            Err(_) => {
                self.community_status = Some("Invalid course list from the server".to_owned());
                return;
            }
        };
        if let Some(error) = listing.error {
            self.community_status = Some(format!("Community unavailable: {error}"));
            return;
        }
        if listing.loading {
            if self.community.is_empty() {
                self.community_status = Some("Loading community courses...".to_owned());
            }
            return;
        }
        self.community = listing
            .courses
            .into_iter()
            .filter_map(|course| serde_json::from_value::<CommunityCourse>(course).ok())
            .filter(|course| course.map.id == course.id && course.map.validate_public().is_ok())
            .map(|course| {
                let id = icebound::race::community_id(&course.map);
                let time = course.ticks as f32 / icebound::race::HZ as f32;
                CommunityEntry {
                    card: SavedMapEntry {
                        best_time: load_best_time(&RecordBook::path_for(&id), &id),
                        name: course.map.name.clone(),
                        id: if course.mine {
                            "YOUR COURSE".to_owned()
                        } else {
                            "PUBLISHED COURSE".to_owned()
                        },
                        detail: format!(
                            "BY {}   /   CREATOR {}",
                            course.creator.to_uppercase(),
                            format_time(time)
                        ),
                        preview: MapPreview::from_map(&course.map),
                        choice: MapChoice::Community(id),
                    },
                    source: course.map,
                    mine: course.mine,
                }
            })
            .collect();
        self.community_status = None;
        self.selected_community = self
            .selected_community
            .min(self.community.len().saturating_sub(1));
        if let MapChoice::Community(id) = &self.current_choice
            && let Some(index) = self
                .community
                .iter()
                .position(|entry| entry.card.choice == MapChoice::Community(id.clone()))
        {
            self.selected_community = index;
        }
    }

    pub fn draw(&self, current_map: &SkateMap, records: &RecordBook, settings: &Settings) {
        set_default_camera();
        draw_rectangle(
            0.0,
            0.0,
            screen_width(),
            screen_height(),
            Color::new(0.01, 0.025, 0.04, 0.14),
        );
        draw_rectangle(38., 22., 5., 60., crate::scenery::CYAN);
        draw_text_shadow(
            "ICEBOUND",
            55.0,
            55.0,
            42.0,
            Color::from_rgba(181, 242, 255, 255),
        );
        draw_text(
            "TIME TRIAL   /   COLLECT ALL GATES IN ANY ORDER",
            56.0,
            80.0,
            16.0,
            Color::from_rgba(145, 188, 205, 255),
        );
        self.draw_tabs();

        match self.tab {
            MenuTab::Maps => self.draw_default_maps(),
            MenuTab::SavedMaps => self.draw_saved_maps(),
            MenuTab::Community => self.draw_community(),
            MenuTab::Leaderboard if !self.preview_allowed() => {
                draw_centered_text(
                    "LOCKED   /   Unlock this course to view records",
                    screen_width() * 0.5,
                    screen_height() * 0.5,
                    22.,
                    LIGHTGRAY,
                );
            }
            MenuTab::Leaderboard => self.draw_leaderboard(current_map, records),
            MenuTab::Settings => {
                settings.draw(self.setting_row);
                draw_text(
                    "Arrows: adjust    R: restore defaults    Tab: campaign    Changes save automatically",
                    42.,
                    screen_height() - 20.,
                    16.,
                    WHITE,
                );
                return;
            }
        }
        self.draw_actions(current_map);

        if let Some(status) = &self.status {
            draw_text(status, 42.0, screen_height() - 20.0, 14.0, GOLD);
        } else {
            draw_text(
                "Enter: skate   Arrows: select   Tab: switch section   R: refresh   E: edit   F8: sound",
                42.0,
                screen_height() - 20.0,
                14.0,
                Color::from_rgba(151, 183, 197, 255),
            );
        }
    }

    pub fn selected_choice(&self) -> MapChoice {
        self.current_choice.clone()
    }

    #[cfg(target_arch = "wasm32")]
    pub fn viewing_board(&self) -> bool {
        self.tab == MenuTab::Leaderboard
    }

    pub fn select_choice(&mut self, choice: MapChoice) {
        self.selected_replays.clear();
        match choice {
            MapChoice::Default(index) if index < DEFAULT_MAPS.len() => {
                self.tab = MenuTab::Maps;
                self.selected_default = index;
                self.current_choice = MapChoice::Default(index);
            }

            MapChoice::Saved(path) => {
                if let Some(index) = self
                    .saved_maps
                    .iter()
                    .position(|entry| entry.choice == MapChoice::Saved(path.clone()))
                {
                    self.tab = MenuTab::SavedMaps;
                    self.selected_saved = index;
                    self.current_choice = MapChoice::Saved(path);
                } else {
                    self.tab = MenuTab::Maps;
                    self.current_choice = MapChoice::Default(self.selected_default);
                }
            }
            MapChoice::Community(id) => {
                let choice = MapChoice::Community(id);
                if let Some(index) = self
                    .community
                    .iter()
                    .position(|entry| entry.card.choice == choice)
                {
                    self.tab = MenuTab::Community;
                    self.selected_community = index;
                    self.current_choice = choice;
                } else {
                    self.tab = MenuTab::Maps;
                    self.current_choice = MapChoice::Default(self.selected_default);
                }
            }
            _ => {}
        }
    }

    fn editor_action(&mut self) -> MenuAction {
        match &self.current_choice {
            MapChoice::Saved(_) => MenuAction::Edit(self.current_choice.clone()),
            MapChoice::Community(_) if self.editable() => {
                MenuAction::Edit(self.current_choice.clone())
            }
            MapChoice::Community(_) => {
                self.status =
                    Some("Community courses are read-only. Only the creator can edit.".to_owned());
                MenuAction::None
            }
            MapChoice::Default(_) if self.tab == MenuTab::SavedMaps => MenuAction::NewMap,
            MapChoice::Default(_) => {
                self.status = Some(
                    "Default maps are read-only. Open My Maps to create a custom map.".to_owned(),
                );
                MenuAction::None
            }
        }
    }

    pub fn refresh(&mut self) {
        self.selected_replays.clear();
        for (index, spec) in DEFAULT_MAPS.iter().enumerate() {
            self.default_best[index] = load_best_time(&RecordBook::path_for(spec.id), spec.id);
        }
        self.saved_maps.clear();
        self.status = None;
        match discover_saved_maps() {
            Ok((entries, errors)) => {
                self.saved_maps = entries;
                if !errors.is_empty() {
                    self.status = Some(format!(
                        "{} saved map file(s) could not be opened",
                        errors.len()
                    ));
                }
            }
            Err(error) => self.status = Some(format!("Saved maps unavailable: {error}")),
        }
        for entry in &mut self.community {
            if let MapChoice::Community(id) = &entry.card.choice {
                entry.card.best_time = load_best_time(&RecordBook::path_for(id), id);
            }
        }
        self.selected_saved = self
            .selected_saved
            .min(self.saved_maps.len().saturating_sub(1));
        self.synchronize_choice();
    }

    fn synchronize_choice(&mut self) {
        match self.tab {
            MenuTab::Maps => {
                self.current_choice = MapChoice::Default(self.selected_default);
            }
            MenuTab::SavedMaps => {
                if let Some(saved) = self.saved_maps.get(self.selected_saved) {
                    self.current_choice = saved.choice.clone();
                }
            }
            MenuTab::Community => {
                if let Some(entry) = self.community.get(self.selected_community) {
                    self.current_choice = entry.card.choice.clone();
                }
            }
            MenuTab::Leaderboard | MenuTab::Settings => {}
        }
    }

    fn choice_for_tab(&self) -> Option<MapChoice> {
        match self.tab {
            MenuTab::Maps => Some(MapChoice::Default(self.selected_default)),
            MenuTab::SavedMaps => self
                .saved_maps
                .get(self.selected_saved)
                .map(|saved| saved.choice.clone()),
            MenuTab::Community => self
                .community
                .get(self.selected_community)
                .map(|entry| entry.card.choice.clone()),
            MenuTab::Leaderboard => Some(self.current_choice.clone()),
            MenuTab::Settings => None,
        }
    }

    fn toggle_replay_selection(&mut self, pick: ReplayPick) {
        if let Some(position) = self
            .selected_replays
            .iter()
            .position(|selected| *selected == pick)
        {
            self.selected_replays.remove(position);
        } else if self.selected_replays.len() < MAX_LINES {
            self.selected_replays.push(pick);
        } else {
            self.status = Some(format!("Select up to {MAX_LINES} replays for comparison"));
        }
    }

    fn handle_default_navigation(&mut self) -> bool {
        let old = self.selected_default;
        let clicked = clicked_default_card();
        if let Some(index) = clicked {
            self.selected_default = index;
        }
        if is_key_pressed(KeyCode::Left) {
            self.selected_default = self.selected_default.saturating_sub(1);
        }
        if is_key_pressed(KeyCode::Right) {
            self.selected_default = (self.selected_default + 1).min(DEFAULT_MAPS.len() - 1);
        }
        if is_key_pressed(KeyCode::Up) {
            self.selected_default = self.selected_default.saturating_sub(5);
        }
        if is_key_pressed(KeyCode::Down) {
            self.selected_default = (self.selected_default + 5).min(DEFAULT_MAPS.len() - 1);
        }
        old != self.selected_default
    }

    fn draw_tabs(&self) {
        for (index, tab) in TABS.into_iter().enumerate() {
            let rect = tab_rect(index);
            let selected = self.tab == tab;
            draw_menu_button(
                rect,
                match tab {
                    MenuTab::Maps => "CAMPAIGN",
                    MenuTab::SavedMaps => "MY MAPS",
                    MenuTab::Community => "COMMUNITY",
                    MenuTab::Leaderboard => "LEADERBOARD",
                    MenuTab::Settings => "SETTINGS",
                },
                selected,
                SKYBLUE,
            );
        }
    }

    fn draw_default_maps(&self) {
        let medals = self.medal_count();
        let selected_spec = DEFAULT_MAPS[self.selected_default];
        let finished = self.default_best.iter().flatten().count();
        let stats_x = screen_width() - 310.;
        draw_text(
            format!("FINISHED   {finished}/25"),
            stats_x,
            46.,
            17.,
            WHITE,
        );
        draw_text(
            format!("MEDALS   {medals}/25"),
            stats_x + 150.,
            46.,
            17.,
            GOLD,
        );
        for (i, (time, spec)) in self
            .default_best
            .iter()
            .zip(DEFAULT_MAPS.iter())
            .enumerate()
        {
            let tint = time.map_or(color_u8!(57, 83, 107, 255), |t| {
                Medal::earned(spec, t).map_or(SKYBLUE, Medal::color)
            });
            draw_rectangle(stats_x + i as f32 * 10.8, 60., 8., 8., tint);
        }
        let description = if let Some(reason) = self.lock_reason(self.selected_default) {
            format!(
                "{:02}   /   LOCKED   -   {reason}",
                self.selected_default + 1
            )
        } else {
            format!(
                "{:02}   /   {}   -   {}",
                self.selected_default + 1,
                selected_spec.name,
                selected_spec.description
            )
        };
        draw_fitted(&description, 38., 174., screen_width() - 320., 19., WHITE);
        if let Some(best) = self.default_best[self.selected_default] {
            draw_text(
                format!("LOCAL RECORD   {}", format_time(best)),
                screen_width() - 253.,
                174.,
                18.,
                GOLD,
            );
        }
        let colors = [crate::scenery::MINT, SKYBLUE, GOLD, ORANGE, PINK];
        for (index, spec) in DEFAULT_MAPS.iter().enumerate() {
            let rect = default_card_rect(index);
            let selected = self.selected_default == index;
            let tier = index / 5;
            let color = colors[tier];
            if index.is_multiple_of(5) {
                let mid = rect.1 + rect.3 * 0.5;
                draw_centered_text(TIERS[tier], 55., mid - 2., 18., color);
                let target = REQUIREMENTS[tier];
                let requirement = if tier == 0 {
                    "START".to_owned()
                } else {
                    format!("{target} medals")
                };
                draw_centered_text(&requirement, 55., mid + 17., 14., LIGHTGRAY);
            }
            let (x, y, w, h) = rect;
            let locked = self.locked(index, medals);
            let new = self.just_unlocked == Some(index);
            let hovered = point_in_rect(mouse_position(), rect);
            let muted = color_u8!(145, 173, 197, 255);
            let accent = if locked { muted } else { color };
            draw_rectangle(x, y, w, h, color_u8!(10, 25, 44, 255));
            draw_rectangle(
                x,
                y,
                w,
                h,
                color.with_alpha(if new {
                    0.25 + 0.08 * (get_time() as f32 * 4.).sin()
                } else if selected {
                    0.18
                } else if hovered {
                    0.1
                } else {
                    0.025
                }),
            );
            draw_rectangle_lines(
                x,
                y,
                w,
                h,
                if selected || new { 4. } else { 1.5 },
                if new {
                    crate::scenery::MINT
                } else if selected || hovered {
                    color
                } else {
                    color.with_alpha(0.32)
                },
            );
            draw_rectangle(x + 1., y + 1., 34., 23., accent);
            draw_centered_text(&format!("{:02}", index + 1), x + 18., y + 18., 17., BLACK);
            if locked {
                let mid = y + h * 0.5;
                let scale = (h * 0.2).clamp(10., 19.);
                let tint = if selected || hovered { WHITE } else { muted };
                let cx = x + w * 0.5;
                if h >= 74. {
                    padlock(vec2(cx, mid - 12.), scale, false, tint);
                    draw_centered_text("LOCKED", cx, mid + scale + 13., 16., tint);
                } else {
                    padlock(vec2(cx - 13., mid), scale, false, tint);
                    draw_fitted("LOCKED", cx + 5., mid + 5., w * 0.5 - 10., 15., tint);
                }
                continue;
            }
            let best = self.default_best[index];
            let medal = best.and_then(|t| Medal::earned(spec, t));
            let badge = (h * 0.17).min(18.).min((h - 29.) / 2.5);
            draw_fitted(
                spec.name,
                x + 43.,
                y + 20.,
                w - 58. - 2. * badge,
                19.,
                WHITE,
            );
            let corner = vec2(x + w - badge - 7., y + badge * 0.68 + 3.);
            if let Some(earned) = medal {
                earned.draw(corner, badge);
            } else {
                padlock(
                    corner + vec2(0., 4.),
                    badge * 0.79,
                    true,
                    crate::scenery::MINT,
                );
            }
            let compact = h < 66.;
            let preview = w * 0.48;
            let buttons = default_card_buttons(index);
            // Short cards move the status beside the buttons to the left column.
            let beside = buttons[0].1 >= y + 46.;
            let text = if new {
                "NEW UNLOCK"
            } else if let Some(m) = medal {
                m.title()
            } else if best.is_some() {
                "FINISHED"
            } else {
                "UNLOCKED"
            };
            let status = medal.map_or(crate::scenery::MINT, Medal::color);
            let time = best.map(format_time);
            if compact {
                draw_fitted(text, x + 10., y + 39., w * 0.42, 16., status);
            } else if beside {
                self.default_previews[index]
                    .draw_route(Rect::new(x + 15., y + 36., preview - 22., h - 50.), accent);
                let left = x + preview + 8.;
                let avail = corner.x - badge - 5. - left;
                draw_fitted(text, left, y + 39., avail, 16., status);
                if let Some(time) = &time {
                    if buttons[0].1 >= y + 66. {
                        draw_fitted(time, left, y + 59., x + w - left - 6., 18., WHITE);
                    } else {
                        let width = measure_text(text, None, 16, 1.).width + 8.;
                        draw_fitted(time, left + width, y + 39., avail - width, 16., WHITE);
                    }
                }
            } else {
                let width = buttons[0].0 - x - 22.;
                draw_fitted(text, x + 12., y + 41., width, 15., status);
                let mut top = y + 47.;
                if let Some(time) = &time {
                    draw_fitted(time, x + 12., y + 60., width, 15., WHITE);
                    top = y + 66.;
                }
                if y + h - 8. - top >= 10. {
                    self.default_previews[index].draw_route(
                        Rect::new(x + 15., top, width - 6., y + h - 8. - top),
                        accent,
                    );
                }
            }
            draw_card_buttons(buttons);
        }
        let slot = ((screen_width() - 398.) / 3.).min(192.);
        let y = screen_height() - 102.;
        for (i, (title, time, tint)) in [
            ("GOLD", selected_spec.gold_time, Medal::Gold.color()),
            ("SILVER", selected_spec.silver_time, Medal::Silver.color()),
            ("BRONZE", selected_spec.bronze_time, Medal::Bronze.color()),
        ]
        .into_iter()
        .enumerate()
        {
            let x = 38. + slot * i as f32;
            draw_rectangle(x, y, slot - 8., 54., color_u8!(10, 25, 44, 255));
            draw_rectangle(x, y, 4., 54., tint);
            draw_fitted(title, x + 14., y + 19., slot - 24., 14., tint);
            draw_fitted(&format_time(time), x + 14., y + 43., slot - 24., 24., WHITE);
        }
    }

    fn draw_saved_maps(&self) {
        draw_menu_button(new_map_rect(), "N   /   NEW MAP", false, SKYBLUE);
        draw_cards(
            "CREATED AND SAVED COURSES",
            self.saved_maps.iter(),
            self.selected_saved,
            "No maps in maps/ yet. Press E to open the editor, then F5 to save.",
        );
    }

    fn draw_community(&self) {
        let empty = if !self.board.online() {
            "Community courses need the ranking server."
        } else if let Some(status) = &self.community_status {
            status
        } else {
            "No courses yet. Publish one from My Maps after finishing it."
        };
        draw_cards(
            "PUBLISHED ON THIS SERVER   /   R: REFRESH",
            self.community.iter().map(|entry| &entry.card),
            self.selected_community,
            empty,
        );
    }

    fn draw_leaderboard(&self, map: &SkateMap, records: &RecordBook) {
        let course = self.course_id();
        draw_text(
            format!("{}  /  LEADERBOARD", map.name.to_uppercase()),
            42.0,
            174.0,
            22.0,
            Color::from_rgba(208, 232, 240, 255),
        );
        let shown: Vec<_> = self.selected_replays.iter().copied().map(Some).collect();
        self.board
            .draw(board_area(), MENU_STYLE, course.as_deref(), records, &shown);
        draw_menu_button(
            compare_button_rect(),
            &format!("COMPARE {} REPLAYS", self.selected_replays.len()),
            !self.selected_replays.is_empty(),
            SKYBLUE,
        );
    }

    fn draw_actions(&self, map: &SkateMap) {
        let play = play_button_rect();
        if let MapChoice::Default(i) = self.current_choice
            && let Some(reason) = self.lock_reason(i)
        {
            draw_menu_button(play, &format!("LOCKED   /   {reason}"), false, GRAY);
            return;
        }
        draw_menu_button(
            play,
            &format!("SKATE  {}", map.name.to_uppercase()),
            true,
            LIME,
        );
        if self.editable() {
            draw_menu_button(edit_button_rect(), "OPEN EDITOR", false, SKYBLUE);
        }
    }
}

/// Card selection shared by My Maps and Community. Returns true when it moved.
fn navigate_cards(selected: &mut usize, count: usize) -> bool {
    if count == 0 {
        return false;
    }
    let old = *selected;
    if let Some(index) = clicked_saved_card(count) {
        *selected = index;
    }
    if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::Up) {
        *selected = selected.saturating_sub(1);
    }
    if is_key_pressed(KeyCode::Right) || is_key_pressed(KeyCode::Down) {
        *selected = (*selected + 1).min(count - 1);
    }
    old != *selected
}

fn discover_saved_maps() -> Result<(Vec<SavedMapEntry>, Vec<String>), Box<dyn Error>> {
    let directory = PathBuf::from("maps");
    let mut maps = Vec::new();
    let mut errors = Vec::new();
    for path in icebound::storage::files(&directory)? {
        if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
            continue;
        }
        match SkateMap::load(&path) {
            Ok(map) => maps.push(SavedMapEntry {
                detail: path.display().to_string(),
                id: map.id.clone(),
                name: map.name.clone(),
                best_time: load_best_time(&RecordBook::path_for(&map.id), &map.id),
                preview: MapPreview::from_map(&map),
                choice: MapChoice::Saved(path),
            }),
            Err(error) => errors.push(format!("{}: {error}", path.display())),
        }
    }
    maps.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((maps, errors))
}

fn load_best_time(path: &PathBuf, map_id: &str) -> Option<f32> {
    RecordBook::load(path, map_id)
        .ok()
        .and_then(|book| book.best().map(|entry| entry.time))
}

fn clicked_tab() -> Option<MenuTab> {
    if !is_mouse_button_pressed(MouseButton::Left) {
        return None;
    }
    TABS.into_iter()
        .enumerate()
        .find_map(|(index, tab)| point_in_rect(mouse_position(), tab_rect(index)).then_some(tab))
}

fn clicked_default_card() -> Option<usize> {
    if !is_mouse_button_pressed(MouseButton::Left) {
        return None;
    }
    (0..DEFAULT_MAPS.len()).find(|index| point_in_rect(mouse_position(), default_card_rect(*index)))
}

fn clicked_saved_card(count: usize) -> Option<usize> {
    if !is_mouse_button_pressed(MouseButton::Left) {
        return None;
    }
    (0..count).find(|index| point_in_rect(mouse_position(), saved_card_rect(*index)))
}

/// Finds a pressed card button: (card index, 0 = LEADERBOARD / 1 = START).
fn clicked_card_button(count: usize, buttons: fn(usize) -> [Rect4; 2]) -> Option<(usize, usize)> {
    if !is_mouse_button_pressed(MouseButton::Left) {
        return None;
    }
    let mouse = mouse_position();
    (0..count).find_map(|index| {
        buttons(index)
            .iter()
            .position(|rect| point_in_rect(mouse, *rect))
            .map(|button| (index, button))
    })
}

fn play_button_hovered() -> bool {
    point_in_rect(mouse_position(), play_button_rect())
}

fn edit_button_hovered() -> bool {
    point_in_rect(mouse_position(), edit_button_rect())
}

fn compare_button_hovered() -> bool {
    point_in_rect(mouse_position(), compare_button_rect())
}

fn tab_rect(index: usize) -> (f32, f32, f32, f32) {
    let step = ((screen_width() - 250.) / 5.).clamp(104., 190.);
    (38.0 + index as f32 * step, 104.0, step - 12., 42.0)
}

fn new_map_rect() -> (f32, f32, f32, f32) {
    (screen_width() - 216., 104., 174., 42.)
}

fn default_card_rect(index: usize) -> (f32, f32, f32, f32) {
    let columns = 5;
    let gap = 9.0;
    let left = 104.0;
    let width = (screen_width() - left - 28. - gap * 4.0) / columns as f32;
    let x = left + (index % columns) as f32 * (width + gap);
    let height = ((screen_height() - 342.) / 5.).max(47.);
    let y = 188.0 + (index / columns) as f32 * (height + gap);
    (x, y, width, height)
}

fn saved_card_rect(index: usize) -> (f32, f32, f32, f32) {
    let columns = 2;
    let gap = 18.0;
    let left = 42.0;
    let width = (screen_width() - left * 2.0 - gap) / columns as f32;
    let x = left + (index % columns) as f32 * (width + gap);
    let y = 196.0 + (index / columns) as f32 * 122.0;
    (x, y, width, 106.0)
}

type Rect4 = (f32, f32, f32, f32);

/// LEADERBOARD stacked over START in a card's bottom-right corner,
/// side by side when the card is too short to stack them.
fn card_buttons(card: Rect4, width: f32) -> [Rect4; 2] {
    let (x, y, w, h) = card;
    let height = ((h - 40.) / 2. - 3.).clamp(20., 32.);
    let left = x + w - width - 8.;
    let bottom = y + h - height - 7.;
    if h < 84. {
        let half = (width - 4.) * 0.5;
        return [
            (left, bottom, half, height),
            (left + half + 4., bottom, half, height),
        ];
    }
    [
        (left, bottom - height - 4., width, height),
        (left, bottom, width, height),
    ]
}

fn default_card_buttons(index: usize) -> [Rect4; 2] {
    let card = default_card_rect(index);
    card_buttons(card, (card.2 * 0.52 - 12.).min(190.))
}

fn saved_card_buttons(index: usize) -> [Rect4; 2] {
    let card = saved_card_rect(index);
    card_buttons(card, (card.2 * 0.25 - 16.).clamp(96., 180.))
}

fn board_area() -> Rect {
    Rect::new(
        42.,
        200.,
        screen_width() - 84.,
        (screen_height() - 320.).clamp(140., 460.),
    )
}

fn compare_button_rect() -> (f32, f32, f32, f32) {
    (42.0, screen_height() - 106.0, 260.0, 52.0)
}

fn play_button_rect() -> (f32, f32, f32, f32) {
    (screen_width() - 330.0, screen_height() - 106.0, 286.0, 62.0)
}

fn edit_button_rect() -> (f32, f32, f32, f32) {
    (screen_width() - 525.0, screen_height() - 100.0, 174.0, 50.0)
}

fn draw_cards<'a>(
    title: &str,
    entries: impl Iterator<Item = &'a SavedMapEntry>,
    selected: usize,
    empty: &str,
) {
    draw_text(
        title,
        42.0,
        174.0,
        20.0,
        Color::from_rgba(208, 232, 240, 255),
    );
    let mut any = false;
    for (index, saved) in entries.enumerate() {
        any = true;
        let rect = saved_card_rect(index);
        draw_card_background(rect, selected == index);
        draw_map_preview(
            &saved.preview,
            (
                rect.0 + rect.2 * 0.51,
                rect.1 + 8.0,
                rect.2 * 0.24,
                rect.3 - 16.0,
            ),
        );
        draw_fitted(
            &saved.name.to_uppercase(),
            rect.0 + 18.0,
            rect.1 + 26.0,
            rect.2 * 0.5 - 18.,
            22.0,
            WHITE,
        );
        draw_text(
            &saved.id,
            rect.0 + 18.0,
            rect.1 + 78.0,
            13.0,
            Color::from_rgba(153, 187, 201, 255),
        );
        draw_fitted(
            &saved.detail,
            rect.0 + 18.0,
            rect.1 + 56.0,
            rect.2 * 0.5 - 18.,
            13.0,
            Color::from_rgba(123, 157, 172, 255),
        );
        draw_text(
            saved
                .best_time
                .map(format_time)
                .unwrap_or_else(|| "NO TIME".to_owned()),
            rect.0 + rect.2 - 92.0,
            rect.1 + 27.0,
            16.0,
            SKYBLUE,
        );
        draw_card_buttons(saved_card_buttons(index));
    }
    if !any {
        draw_centered_text(
            empty,
            screen_width() * 0.5,
            screen_height() * 0.42,
            22.0,
            Color::from_rgba(190, 216, 226, 255),
        );
    }
}

fn draw_card_background(rect: (f32, f32, f32, f32), selected: bool) {
    draw_rectangle(
        rect.0 + 4.0,
        rect.1 + 5.0,
        rect.2,
        rect.3,
        Color::new(0.0, 0.0, 0.0, 0.45),
    );
    draw_rectangle(
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        if selected {
            Color::new(0.04, 0.18, 0.26, 0.98)
        } else {
            Color::new(0.025, 0.08, 0.14, 0.97)
        },
    );
    draw_rectangle_lines(
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        if selected { 3.0 } else { 1.0 },
        if selected {
            SKYBLUE
        } else {
            Color::from_rgba(69, 117, 137, 255)
        },
    );
}

fn draw_card_buttons([leaderboard, start]: [Rect4; 2]) {
    draw_card_button(leaderboard, "LEADERBOARD", SKYBLUE);
    draw_card_button(start, "START", LIME);
}

fn draw_card_button(rect: Rect4, label: &str, color: Color) {
    let hovered = point_in_rect(mouse_position(), rect);
    draw_rectangle(
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        if hovered {
            Color::from_rgba(28, 83, 105, 255)
        } else {
            Color::from_rgba(20, 48, 64, 255)
        },
    );
    draw_rectangle_lines(
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        if hovered { 2.0 } else { 1.0 },
        if hovered { WHITE } else { color },
    );
    let size = (rect.3 * 0.6).clamp(11., 18.);
    let width = measure_text(label, None, size as u16, 1.).width;
    let fitted = size * ((rect.2 - 8.) / width.max(1.)).min(1.);
    draw_centered_text(
        label,
        rect.0 + rect.2 * 0.5,
        rect.1 + rect.3 * 0.5 + fitted * 0.36 * crate::text::FONT_SCALE,
        fitted,
        if hovered { WHITE } else { color },
    );
}

fn draw_map_preview(preview: &MapPreview, rect: (f32, f32, f32, f32)) {
    draw_rectangle(
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        Color::from_rgba(151, 200, 221, 255),
    );
    let track_min_x = preview.cells.iter().map(|cell| cell.x).min().unwrap_or(0);
    let track_max_x = preview
        .cells
        .iter()
        .map(|cell| cell.x)
        .max()
        .unwrap_or(preview.width - 1);
    let track_min_z = preview.cells.iter().map(|cell| cell.z).min().unwrap_or(0);
    let track_max_z = preview
        .cells
        .iter()
        .map(|cell| cell.z)
        .max()
        .unwrap_or(preview.height - 1);
    let columns = (track_max_x - track_min_x + 3) as f32;
    let rows = (track_max_z - track_min_z + 3) as f32;
    let tile = (rect.2 / columns).min(rect.3 / rows);
    let origin_x = rect.0 + (rect.2 - (columns - 2.0) * tile) * 0.5 - track_min_x as f32 * tile;
    let origin_z = rect.1 + (rect.3 - (rows - 2.0) * tile) * 0.5 - track_min_z as f32 * tile;

    for route_pair in preview.route.windows(2) {
        let start = vec2(
            origin_x + route_pair[0].x / crate::map::TILE_SIZE * tile,
            origin_z + route_pair[0].y / crate::map::TILE_SIZE * tile,
        );
        let end = vec2(
            origin_x + route_pair[1].x / crate::map::TILE_SIZE * tile,
            origin_z + route_pair[1].y / crate::map::TILE_SIZE * tile,
        );
        draw_line(
            start.x,
            start.y,
            end.x,
            end.y,
            2.2,
            Color::from_rgba(40, 97, 116, 255),
        );
    }
    for cell in &preview.cells {
        let x = origin_x + cell.x as f32 * tile;
        let z = origin_z + cell.z as f32 * tile;
        tile_texture::draw_tile_2d(cell.kind, cell.rotation, cell.mirrored, x, z, tile);
    }
    draw_rectangle_lines(
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        1.0,
        Color::from_rgba(83, 140, 161, 255),
    );
}

pub(crate) fn draw_menu_button(
    rect: (f32, f32, f32, f32),
    label: &str,
    selected: bool,
    color: Color,
) {
    let hovered = point_in_rect(mouse_position(), rect);
    draw_rectangle(
        rect.0 + 3.0,
        rect.1 + 4.0,
        rect.2,
        rect.3,
        Color::new(0.0, 0.0, 0.0, 0.45),
    );
    draw_rectangle(
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        if selected {
            Color::new(0.10, 0.20, 0.25, 0.98)
        } else {
            Color::new(0.03, 0.09, 0.12, 0.96)
        },
    );
    draw_rectangle_lines(
        rect.0,
        rect.1,
        rect.2,
        rect.3,
        if selected || hovered { 3.0 } else { 1.0 },
        if selected || hovered {
            color
        } else {
            Color::from_rgba(74, 119, 139, 255)
        },
    );
    draw_centered_text(
        label,
        rect.0 + rect.2 * 0.5,
        rect.1 + rect.3 * 0.64,
        16.0,
        if selected { color } else { WHITE },
    );
}

pub(crate) fn point_in_rect(point: (f32, f32), rect: (f32, f32, f32, f32)) -> bool {
    point.0 >= rect.0
        && point.0 <= rect.0 + rect.2
        && point.1 >= rect.1
        && point.1 <= rect.1 + rect.3
}

pub(crate) fn draw_centered_text(text: &str, x: f32, y: f32, size: f32, color: Color) {
    let width = measure_text(text, None, size as u16, 1.0).width;
    draw_text(text, x - width * 0.5, y, size, color);
}

pub(crate) fn draw_fitted(text: &str, x: f32, y: f32, width: f32, size: f32, color: Color) {
    let measured = measure_text(text, None, size as u16, 1.).width;
    if width > 0. {
        draw_text(
            text,
            x,
            y,
            (size * (width / measured.max(1.)).min(1.)).max(1.),
            color,
        );
    }
}

fn draw_text_shadow(text: &str, x: f32, y: f32, size: f32, color: Color) {
    draw_text(text, x + 2.0, y + 3.0, size, BLACK);
    draw_text(text, x, y, size, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_maps_cannot_open_the_editor_from_the_menu() {
        let mut menu = MainMenu::new();
        assert!(matches!(menu.editor_action(), MenuAction::None));
        menu.tab = MenuTab::SavedMaps;
        assert!(matches!(menu.editor_action(), MenuAction::NewMap));
    }

    #[test]
    fn unlocking_reveals_routes_once_even_when_improving_an_older_course() {
        let mut menu = MainMenu::new();
        menu.default_best = [None; 25];
        menu.current_choice = MapChoice::Default(1);
        assert!(!menu.preview_allowed());
        menu.record_finish(0, 999.);
        assert!(menu.preview_allowed());
        assert_eq!(menu.just_unlocked, Some(1));
        menu.record_finish(0, 998.);
        assert_eq!(menu.just_unlocked, None);
        menu.default_best[..5].fill(Some(999.));
        menu.current_choice = MapChoice::Default(5);
        menu.record_finish(1, DEFAULT_MAPS[1].bronze_time);
        assert!(!menu.preview_allowed());
        menu.record_finish(0, DEFAULT_MAPS[0].gold_time);
        assert!(menu.preview_allowed());
        assert_eq!(menu.just_unlocked, Some(5));
    }

    #[test]
    fn next_course_requires_this_medal_and_an_open_row() {
        let mut menu = MainMenu::new();
        menu.default_best = [None; 25];
        let first = MapChoice::Default(0);
        let bronze = DEFAULT_MAPS[0].bronze_time;
        menu.record_finish(0, DEFAULT_MAPS[0].gold_time);
        assert_eq!(menu.next_course(&first, bronze), Some(1));
        assert_eq!(menu.next_course(&first, bronze + 0.01), None);
        menu.default_best[0] = Some(bronze + 1.);
        menu.record_finish(4, DEFAULT_MAPS[4].silver_time);
        assert_eq!(
            menu.next_course(&MapChoice::Default(4), DEFAULT_MAPS[4].silver_time),
            None
        );
        menu.record_finish(0, bronze);
        assert_eq!(
            menu.next_course(&MapChoice::Default(4), DEFAULT_MAPS[4].silver_time),
            Some(5)
        );
        assert_eq!(menu.next_course(&MapChoice::Default(24), 1.), None);
        assert_eq!(
            menu.next_course(&MapChoice::Saved(PathBuf::from("custom.json")), 1.),
            None
        );
    }

    #[test]
    fn campaign_requires_previous_finish_and_distinct_medals() {
        let mut menu = MainMenu::new();
        menu.default_best = [None; 25];
        assert!(menu.lock_reason(0).is_none());
        for i in 1..25 {
            menu.current_choice = MapChoice::Default(i);
            assert!(matches!(menu.play_action(), MenuAction::None));
            menu.default_best[i - 1] = Some(999.);
            let required = [0, 2, 5, 9, 14][i / 5];
            while menu.medal_count() < required {
                assert!(matches!(menu.play_action(), MenuAction::None));
                let n = menu.medal_count();
                menu.default_best[n] = Some(DEFAULT_MAPS[n].bronze_time);
                assert_eq!(menu.medal_count(), n + 1);
                menu.default_best[n] = Some(DEFAULT_MAPS[n].gold_time);
                assert_eq!(menu.medal_count(), n + 1);
            }
            assert!(matches!(menu.play_action(),MenuAction::Play(MapChoice::Default(j)) if i==j));
        }
    }
}
