//! World and local standings for one course, shared by the main menu and the
//! replay overview. Rows toggle replay lines; the caller owns the selection.

use macroquad::prelude::*;

use crate::text::{draw_text, measure_text};

use crate::{
    menu::{draw_centered_text, draw_fitted, draw_menu_button},
    records::RecordBook,
    render::{comparison_color, format_time},
};

/// Most runs drawn together in one replay.
pub const MAX_LINES: usize = 8;

/// A run that can be drawn as a replay line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplayPick {
    /// Index into the course's local record book.
    Local(usize),
    /// Verified best on the ranking server.
    World(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    World,
    Local,
}

/// Server standings for one course, as delivered by the web page.
#[derive(Clone, Debug, serde::Deserialize)]
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub struct WorldBoard {
    pub course: String,
    #[serde(default)]
    pub loading: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default = "default_hz")]
    pub hz: u32,
    #[serde(default)]
    pub rows: Vec<WorldRow>,
}

fn default_hz() -> u32 {
    icebound::race::HZ
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct WorldRow {
    pub id: i64,
    pub name: String,
    pub ticks: u32,
    #[serde(default)]
    pub mine: bool,
}

pub struct Line {
    pub pick: ReplayPick,
    pub rank: usize,
    pub name: String,
    pub time: f32,
    pub mine: bool,
}

impl Line {
    pub fn label(&self) -> String {
        let source = match self.pick {
            ReplayPick::Local(_) => "LOCAL",
            ReplayPick::World(_) => "WORLD",
        };
        format!(
            "{source} #{}  {}  |  {}",
            self.rank,
            self.name,
            format_time(self.time)
        )
    }
}

#[derive(Clone, Copy)]
pub struct Style {
    side_tabs: bool,
    row: f32,
    font: f32,
    keys: bool,
}

pub const MENU_STYLE: Style = Style {
    side_tabs: true,
    row: 48.,
    font: 21.,
    keys: true,
};

pub const REPLAY_STYLE: Style = Style {
    side_tabs: false,
    row: 32.,
    font: 15.,
    keys: false,
};

struct Layout {
    tabs: Option<[Rect; 2]>,
    list: Rect,
    rows: usize,
}

const FOOTER: f32 = 26.;

impl Layout {
    fn new(area: Rect, style: Style, world_tabs: bool) -> Self {
        let (tabs, list) = match (world_tabs, style.side_tabs) {
            (false, _) => (None, area),
            (true, true) => (
                Some([0., 1.].map(|i| Rect::new(area.x, area.y + i * 62., 150., 52.))),
                Rect::new(area.x + 162., area.y, area.w - 162., area.h),
            ),
            (true, false) => {
                let w = area.w * 0.5;
                (
                    Some([0., 1.].map(|i| Rect::new(area.x + i * w, area.y, w - 4., 32.))),
                    Rect::new(area.x, area.y + 40., area.w, area.h - 40.),
                )
            }
        };
        let rows = (((list.h - 12. - FOOTER) / style.row).floor() as usize).max(1);
        Self { tabs, list, rows }
    }

    fn row(&self, style: Style, slot: usize) -> Rect {
        Rect::new(
            self.list.x + 10.,
            self.list.y + 10. + slot as f32 * style.row,
            self.list.w - 20.,
            style.row - 6.,
        )
    }
}

fn tuple(rect: Rect) -> (f32, f32, f32, f32) {
    (rect.x, rect.y, rect.w, rect.h)
}

pub struct Leaderboard {
    online: bool,
    view: View,
    scroll: usize,
    world: Option<WorldBoard>,
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    refresh: bool,
}

impl Leaderboard {
    pub fn new() -> Self {
        Self {
            online: false,
            view: View::World,
            scroll: 0,
            world: None,
            refresh: false,
        }
    }

    /// Opens on world records whenever the course has them.
    pub fn open(&mut self) {
        self.view = View::World;
        self.scroll = 0;
    }

    pub fn online(&self) -> bool {
        self.online
    }

    pub fn request_refresh(&mut self) {
        self.refresh = true;
    }

    #[cfg(target_arch = "wasm32")]
    pub fn take_refresh(&mut self) -> bool {
        std::mem::take(&mut self.refresh)
    }

    #[cfg(target_arch = "wasm32")]
    pub fn set_online(&mut self, online: bool) {
        self.online = online;
    }

    #[cfg(target_arch = "wasm32")]
    pub fn set_world(&mut self, board: WorldBoard) {
        if self
            .world
            .as_ref()
            .is_none_or(|old| old.course != board.course)
        {
            self.scroll = 0;
        }
        self.world = Some(board);
    }

    fn has_world(&self, course: Option<&str>) -> bool {
        self.online && course.is_some()
    }

    fn showing_world(&self, course: Option<&str>) -> bool {
        self.view == View::World && self.has_world(course)
    }

    fn world(&self, course: Option<&str>) -> Option<&WorldBoard> {
        self.world
            .as_ref()
            .filter(|board| Some(board.course.as_str()) == course)
    }

    pub fn line(
        &self,
        pick: ReplayPick,
        course: Option<&str>,
        records: &RecordBook,
    ) -> Option<Line> {
        match pick {
            ReplayPick::Local(index) => records.entries.get(index).map(|entry| Line {
                pick,
                rank: index + 1,
                name: entry.player.clone(),
                time: entry.time,
                mine: false,
            }),
            ReplayPick::World(id) => {
                let board = self.world(course)?;
                let (index, row) = board
                    .rows
                    .iter()
                    .enumerate()
                    .find(|(_, row)| row.id == id)?;
                Some(Line {
                    pick,
                    rank: index + 1,
                    name: row.name.clone(),
                    time: row.ticks as f32 / board.hz.max(1) as f32,
                    mine: row.mine,
                })
            }
        }
    }

    fn lines(&self, course: Option<&str>, records: &RecordBook) -> Vec<Line> {
        let picks: Vec<ReplayPick> = if self.showing_world(course) {
            self.world(course)
                .map(|board| {
                    board
                        .rows
                        .iter()
                        .map(|row| ReplayPick::World(row.id))
                        .collect()
                })
                .unwrap_or_default()
        } else {
            (0..records.entries.len()).map(ReplayPick::Local).collect()
        };
        picks
            .into_iter()
            .filter_map(|pick| self.line(pick, course, records))
            .collect()
    }

    /// Handles tabs, scrolling and row clicks. Returns the run whose line was toggled.
    pub fn update(
        &mut self,
        area: Rect,
        style: Style,
        course: Option<&str>,
        records: &RecordBook,
    ) -> Option<ReplayPick> {
        let layout = Layout::new(area, style, self.has_world(course));
        let mouse = Vec2::from(mouse_position());
        let clicked = is_mouse_button_pressed(MouseButton::Left);
        if let Some(tabs) = layout.tabs {
            let mut view = None;
            if clicked {
                view = tabs
                    .iter()
                    .position(|tab| tab.contains(mouse))
                    .map(|i| if i == 0 { View::World } else { View::Local });
            }
            if style.keys && is_key_pressed(KeyCode::Left) {
                view = Some(View::World);
            }
            if style.keys && is_key_pressed(KeyCode::Right) {
                view = Some(View::Local);
            }
            if let Some(view) = view {
                if view != self.view {
                    self.view = view;
                    self.scroll = 0;
                }
                return None;
            }
        }
        let lines = self.lines(course, records);
        let last = lines.len().saturating_sub(layout.rows);
        let mut scroll = self.scroll as isize;
        if layout.list.contains(mouse) {
            let wheel = mouse_wheel().1;
            if wheel != 0. {
                scroll -= wheel.signum() as isize;
            }
        }
        if style.keys {
            let page = layout.rows as isize;
            for (key, step) in [
                (KeyCode::Up, -1),
                (KeyCode::Down, 1),
                (KeyCode::PageUp, -page),
                (KeyCode::PageDown, page),
            ] {
                if is_key_pressed(key) {
                    scroll += step;
                }
            }
        }
        self.scroll = scroll.clamp(0, last as isize) as usize;
        if !clicked {
            return None;
        }
        (0..layout.rows)
            .find(|&slot| layout.row(style, slot).contains(mouse))
            .and_then(|slot| lines.get(self.scroll + slot))
            .map(|line| line.pick)
    }

    /// `lines` lists the runs on screen in color order; `None` marks runs not on this board.
    pub fn draw(
        &self,
        area: Rect,
        style: Style,
        course: Option<&str>,
        records: &RecordBook,
        lines_shown: &[Option<ReplayPick>],
    ) {
        let world = self.showing_world(course);
        let layout = Layout::new(area, style, self.has_world(course));
        if let Some([world_tab, local_tab]) = layout.tabs {
            draw_menu_button(tuple(world_tab), "WORLD", world, SKYBLUE);
            draw_menu_button(tuple(local_tab), "LOCAL", !world, SKYBLUE);
        }
        let list = layout.list;
        draw_rectangle(
            list.x,
            list.y,
            list.w,
            list.h,
            Color::new(0.02, 0.07, 0.10, 0.9),
        );
        draw_rectangle_lines(
            list.x,
            list.y,
            list.w,
            list.h,
            2.,
            Color::from_rgba(82, 155, 178, 255),
        );

        let lines = self.lines(course, records);
        let empty = if world {
            match self.world(course) {
                None => Some("Loading world records...".to_owned()),
                Some(board) if board.rows.is_empty() => Some(match &board.error {
                    Some(error) => format!("World records unavailable: {error}"),
                    None if board.loading => "Loading world records...".to_owned(),
                    None => "No verified runs yet. Finish online to set the first time.".to_owned(),
                }),
                Some(_) => None,
            }
        } else if lines.is_empty() {
            Some("No local runs yet. Finish this course to set one.".to_owned())
        } else {
            None
        };
        if let Some(message) = empty {
            let size = (style.font * 0.9).min(20.);
            let width = measure_text(&message, None, size as u16, 1.).width;
            let scale = ((list.w - 24.) / width.max(1.)).min(1.);
            draw_centered_text(
                &message,
                list.center().x,
                list.y + list.h * 0.4,
                size * scale,
                Color::from_rgba(184, 214, 224, 255),
            );
            return;
        }

        let mouse = Vec2::from(mouse_position());
        for (slot, line) in lines.iter().skip(self.scroll).take(layout.rows).enumerate() {
            let row = layout.row(style, slot);
            let shown = lines_shown.iter().position(|pick| *pick == Some(line.pick));
            if shown.is_some() {
                draw_rectangle(
                    row.x,
                    row.y,
                    row.w,
                    row.h,
                    Color::new(0.08, 0.24, 0.31, 0.82),
                );
            } else if row.contains(mouse) {
                draw_rectangle(row.x, row.y, row.w, row.h, Color::new(0.06, 0.15, 0.2, 0.7));
            }
            let size = (row.h - 10.).min(22.);
            let swatch = Rect::new(row.x + 8., row.center().y - size * 0.5, size, size);
            match shown {
                Some(index) => {
                    draw_rectangle(
                        swatch.x,
                        swatch.y,
                        swatch.w,
                        swatch.h,
                        comparison_color(index),
                    );
                    draw_centered_text(
                        &(index + 1).to_string(),
                        swatch.center().x,
                        swatch.center().y + size * 0.28,
                        size * 0.8,
                        BLACK,
                    );
                }
                None => {
                    draw_rectangle_lines(swatch.x, swatch.y, swatch.w, swatch.h, 1.5, LIGHTGRAY)
                }
            }
            let baseline = row.center().y + style.font * 0.32;
            let time = format_time(line.time);
            let time_width = measure_text(&time, None, style.font as u16, 1.).width;
            let color = if line.mine {
                LIME
            } else if line.rank == 1 {
                GOLD
            } else {
                WHITE
            };
            let text_x = swatch.x + swatch.w + 12.;
            draw_fitted(
                &format!(
                    "{:>3}.  {}{}",
                    line.rank,
                    line.name,
                    if line.mine { "  (YOU)" } else { "" }
                ),
                text_x,
                baseline,
                row.x + row.w - time_width - 20. - text_x,
                style.font,
                color,
            );
            draw_text(
                &time,
                row.x + row.w - time_width - 10.,
                baseline,
                style.font,
                color,
            );
        }

        let footer = list.y + list.h - 9.;
        let hint = if world {
            "TOP 100  /  VERIFIED ON THIS SERVER"
        } else {
            "LOCAL TOP 8"
        };
        let muted = Color::from_rgba(130, 170, 186, 255);
        draw_fitted(hint, list.x + 12., footer, list.w * 0.55, 13., muted);
        if lines.len() > layout.rows {
            let range = format!(
                "{}-{} OF {}",
                self.scroll + 1,
                (self.scroll + layout.rows).min(lines.len()),
                lines.len()
            );
            let width = measure_text(&range, None, 13, 1.).width;
            draw_text(&range, list.x + list.w - width - 12., footer, 13., muted);
        }
    }
}
