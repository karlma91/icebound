use std::path::PathBuf;

use macroquad::prelude::*;

use crate::text::{draw_text, measure_text};
mod pieces;
use pieces::{Group, Piece, STRAIGHTS};

use crate::{
    map::{Edge, SkateMap, TileKind, WallKind},
    tile_texture,
};

const TILE_KEYS: [(KeyCode, TileKind); 10] = [
    (KeyCode::Key1, TileKind::Snow),
    (KeyCode::Key2, TileKind::Road),
    (KeyCode::Key3, TileKind::Turn90),
    (KeyCode::Key7, TileKind::Boost),
    (KeyCode::Key8, TileKind::Start),
    (KeyCode::Key9, TileKind::Checkpoint),
    (KeyCode::Key0, TileKind::Finish),
    (KeyCode::T, TileKind::Ramp),
    (KeyCode::Y, TileKind::Bridge),
    (KeyCode::U, TileKind::Jump),
];

const PALETTE: [TileKind; 6] = [
    TileKind::Snow,
    TileKind::Road,
    TileKind::Turn90,
    TileKind::Start,
    TileKind::Checkpoint,
    TileKind::Finish,
];

fn palette_rect(index: usize) -> Rect {
    let stride = ((screen_width() - 32.) / 6.).min(120.);
    Rect::new(
        screen_width() * 0.5 + (index as f32 - 3.) * stride + 4.,
        screen_height() - 73.,
        stride - 8.,
        61.,
    )
}

fn choice_rect(index: usize) -> Rect {
    let w = ((screen_width() - 68.) / 4.).min(144.);
    let h = ((screen_height() - 132.) / 2.).clamp(62., 120.);
    Rect::new(
        screen_width() * 0.5 + (index % 4) as f32 * w - 2. * w + 4.,
        screen_height() * 0.5 + 20. + (index / 4) as f32 * h - h + 4.,
        w - 8.,
        h - 8.,
    )
}

struct TurnPicker {
    panel: Rect,
    unit: f32,
}

impl TurnPicker {
    fn new(width: f32, height: f32) -> Self {
        let unit = ((width - 112.) / 16.)
            .min((height - 160.) / 5.)
            .clamp(12., 58.)
            .floor();
        let w = unit * 16. + 80.;
        let h = unit * 5. + 134.;
        Self {
            panel: Rect::new((width - w) * 0.5, (height - h) * 0.5, w, h),
            unit,
        }
    }

    fn choices(&self, mut visit: impl FnMut(Rect, Piece)) {
        let mut left = self.panel.x + 16.;
        let center = self.panel.y + 70. + self.unit * 2.5;
        for span in 1..=5 {
            let size = self.unit * span.max(2) as f32;
            let top = center - size * 0.5;
            if span == 1 {
                visit(
                    Rect::new(left, top, size, size),
                    Piece::Tile(TileKind::Turn90),
                );
            } else {
                let sweep = Piece::Sweep(span);
                sweep.cells(0, false, |x, z, kind| {
                    visit(
                        Rect::new(
                            left + x as f32 * self.unit,
                            top + z as f32 * self.unit,
                            self.unit,
                            self.unit,
                        ),
                        Piece::Tile(kind),
                    );
                });
                visit(
                    Rect::new(left, self.panel.y + self.panel.h - 46., size, 30.),
                    sweep,
                );
            }
            left += size + 12.;
        }
    }

    fn at(&self, mouse: Vec2) -> Option<Piece> {
        let mut hit = None;
        self.choices(|rect, piece| {
            if rect.contains(mouse) {
                hit = Some(piece)
            }
        });
        hit
    }
}

const VIEW_LEFT: f32 = 24.0;
const VIEW_TOP: f32 = 72.0;
const VIEW_BOTTOM_PADDING: f32 = 150.0;

#[test]
fn turn_picker_exposes_every_occupied_square_once_and_no_legacy_bends() {
    for (w, h) in [(640., 480.), (1080., 684.), (1920., 1080.)] {
        let picker = TurnPicker::new(w, h);
        let mut tiles = std::collections::HashSet::new();
        let mut stamps = Vec::new();
        picker.choices(|rect, piece| {
            assert_eq!(picker.at(rect.center()), Some(piece));
            assert!(picker.panel.contains(rect.center()));
            match piece {
                Piece::Tile(kind) => assert!(tiles.insert(kind)),
                Piece::Sweep(n) => stamps.push(n),
                _ => panic!("unexpected straight"),
            }
        });
        assert_eq!(stamps, [2, 3, 4, 5]);
        assert!(tiles.remove(&TileKind::Turn90));
        for span in 2..=5 {
            for col in 0..span {
                for row in 0..span {
                    let kind = TileKind::Arc { span, col, row };
                    let intersects =
                        kind.lane_offset(0., 1.) < 0.25 && kind.lane_offset(1., 0.) > -0.25;
                    assert_eq!(tiles.remove(&kind), intersects);
                }
            }
        }
        assert!(tiles.is_empty());
    }
}
pub enum EditorAction {
    None,
    Play,
}

pub struct EditorState {
    pub save_path: PathBuf,
    piece: Piece,
    picker: Option<Group>,
    naming: Option<String>,
    rotation: u8,
    mirror: bool,
    wait_release: bool,
    selected_wall: usize,
    checkpoint_order: u8,
    wall_mode: bool,
    view_x: f32,
    view_z: f32,
    view_tile: f32,
    last_middle_mouse: Option<Vec2>,
    last_hovered_cell: Option<(usize, usize)>,
    status: String,
    status_ttl: f32,
}

impl EditorState {
    pub fn new(save_path: PathBuf) -> Self {
        Self {
            save_path,
            piece: Piece::Tile(TileKind::Snow),
            picker: None,
            naming: None,
            rotation: 0,
            mirror: false,
            wait_release: false,
            selected_wall: 1,
            checkpoint_order: 0,
            wall_mode: false,
            view_x: 0.0,
            view_z: 0.0,
            view_tile: 32.0,
            last_middle_mouse: None,
            last_hovered_cell: None,
            status: "Paint track tiles, then press V to paint barriers along grid edges."
                .to_owned(),
            status_ttl: 6.0,
        }
    }

    pub fn focus_on_start(&mut self, map: &SkateMap) {
        self.picker = None;
        self.naming = None;
        self.view_tile = 32.0;
        if let Some(start) = map.start_position() {
            let (x, z) = SkateMap::world_to_cell(start);
            self.view_x = x as f32 - self.visible_cell_width() * 0.42;
            self.view_z = z as f32 - self.visible_cell_height() * 0.5;
        }
        self.clamp_view(map);
    }

    pub fn update(&mut self, map: &mut SkateMap, delta: f32) -> EditorAction {
        self.status_ttl = (self.status_ttl - delta).max(0.0);
        if self.naming.is_some() {
            self.update_name(map);
            return EditorAction::None;
        }
        if let Some(group) = self.picker {
            if is_mouse_button_pressed(MouseButton::Left) {
                let mouse = mouse_position().into();
                let selection = match group {
                    Group::Turns => {
                        let picker = TurnPicker::new(screen_width(), screen_height());
                        let hit = picker.at(mouse);
                        if hit.is_none() && picker.panel.contains(mouse) {
                            return EditorAction::None;
                        }
                        hit
                    }
                    Group::Straights => STRAIGHTS
                        .into_iter()
                        .enumerate()
                        .find(|(i, _)| choice_rect(*i).contains(mouse))
                        .map(|(_, piece)| piece),
                };
                if let Some(piece) = selection {
                    self.choose(piece);
                }
                self.close_picker();
            } else if is_mouse_button_pressed(MouseButton::Right) {
                self.close_picker();
            }
            return EditorAction::None;
        }
        if self.wait_release {
            self.wait_release =
                is_mouse_button_down(MouseButton::Left) || is_mouse_button_down(MouseButton::Right);
            if self.wait_release {
                return EditorAction::None;
            }
        }

        if is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::Tab) {
            return EditorAction::Play;
        }
        if is_key_pressed(KeyCode::V) {
            self.wall_mode = !self.wall_mode;
            self.set_status(if self.wall_mode {
                "Wall mode: click a grid edge; right click erases"
            } else {
                "Tile mode: paint road, turns, snow, and race markers"
            });
        }

        self.update_viewport(map, delta);
        if self.wall_mode {
            self.update_wall_selection();
        } else {
            self.update_tile_selection();
        }
        self.remember_hovered_cell(map);
        self.select_palette_from_mouse();
        if self.picker.is_some() {
            return EditorAction::None;
        }
        self.handle_toolbar(map);
        self.update_checkpoint_order();
        self.paint(map);
        self.rotate_hovered(map);
        self.save_and_load(map);

        if is_key_pressed(KeyCode::R) {
            self.checkpoint_order = map.next_checkpoint_order();
            self.set_status(format!(
                "Next gate label: {}  /  Collect in any order",
                u16::from(self.checkpoint_order) + 1
            ));
        }

        EditorAction::None
    }

    pub fn close_picker(&mut self) -> bool {
        if self.naming.take().is_some() {
            return true;
        }
        if self.picker.take().is_none() {
            return false;
        }
        self.wait_release = true;
        true
    }

    fn choose(&mut self, piece: Piece) {
        self.piece = piece;
        self.rotation = 0;
        self.mirror = false;
        self.set_status(format!("{}  /  Click to place", piece.label()));
    }

    fn update_tile_selection(&mut self) {
        if is_key_pressed(KeyCode::Key4) {
            self.picker = Some(Group::Turns);
        } else if is_key_pressed(KeyCode::Key5) {
            self.picker = Some(Group::Straights);
        }
        for (key, kind) in TILE_KEYS {
            if is_key_pressed(key) {
                self.choose(Piece::Tile(kind));
            }
        }
        if is_key_pressed(KeyCode::Delete) || is_key_pressed(KeyCode::Backspace) {
            self.choose(Piece::Tile(TileKind::Snow));
        }
    }

    fn update_wall_selection(&mut self) {
        for (index, key) in [KeyCode::F1, KeyCode::F2, KeyCode::F3, KeyCode::F4]
            .into_iter()
            .enumerate()
        {
            if is_key_pressed(key) {
                self.selected_wall = index;
            }
        }

        if is_key_pressed(KeyCode::Z) {
            self.selected_wall = (self.selected_wall + 1) % WallKind::ALL.len();
        }
    }

    fn update_viewport(&mut self, map: &SkateMap, delta: f32) {
        let mouse = vec2(mouse_position().0, mouse_position().1);
        let wheel = mouse_wheel().1;
        if wheel.abs() > 0.0 {
            let world_x = self.view_x + (mouse.x - VIEW_LEFT) / self.view_tile;
            let world_z = self.view_z + (mouse.y - VIEW_TOP) / self.view_tile;
            let factor = if wheel > 0.0 { 1.12 } else { 1.0 / 1.12 };
            self.view_tile = (self.view_tile * factor).clamp(16.0, 64.0);
            self.view_x = world_x - (mouse.x - VIEW_LEFT) / self.view_tile;
            self.view_z = world_z - (mouse.y - VIEW_TOP) / self.view_tile;
        }

        if is_mouse_button_down(MouseButton::Middle) {
            if let Some(previous) = self.last_middle_mouse {
                self.view_x -= (mouse.x - previous.x) / self.view_tile;
                self.view_z -= (mouse.y - previous.y) / self.view_tile;
            }
            self.last_middle_mouse = Some(mouse);
        } else {
            self.last_middle_mouse = None;
        }

        let horizontal = f32::from(is_key_down(KeyCode::Right) || is_key_down(KeyCode::L))
            - f32::from(is_key_down(KeyCode::Left) || is_key_down(KeyCode::J));
        let vertical = f32::from(is_key_down(KeyCode::Down) || is_key_down(KeyCode::K))
            - f32::from(is_key_down(KeyCode::Up) || is_key_down(KeyCode::I));
        self.view_x += horizontal * 18.0 * delta;
        self.view_z += vertical * 18.0 * delta;
        self.clamp_view(map);
    }

    fn clamp_view(&mut self, map: &SkateMap) {
        let max_x = (map.width as f32 - self.visible_cell_width()).max(0.0);
        let max_z = (map.height as f32 - self.visible_cell_height()).max(0.0);
        self.view_x = self.view_x.clamp(0.0, max_x);
        self.view_z = self.view_z.clamp(0.0, max_z);
    }

    fn visible_cell_width(&self) -> f32 {
        (screen_width() - VIEW_LEFT * 2.0) / self.view_tile
    }

    fn visible_cell_height(&self) -> f32 {
        (screen_height() - VIEW_TOP - VIEW_BOTTOM_PADDING) / self.view_tile
    }

    fn update_checkpoint_order(&mut self) {
        if is_key_pressed(KeyCode::LeftBracket) {
            self.checkpoint_order = self.checkpoint_order.saturating_sub(1);
            self.set_status(format!(
                "Gate label: {}",
                u16::from(self.checkpoint_order) + 1
            ));
        } else if is_key_pressed(KeyCode::RightBracket) {
            self.checkpoint_order = self.checkpoint_order.saturating_add(1);
            self.set_status(format!(
                "Gate label: {}",
                u16::from(self.checkpoint_order) + 1
            ));
        }
    }

    fn remember_hovered_cell(&mut self, map: &SkateMap) {
        let (x, y) = mouse_position();
        if let Some(cell) = self.layout(map).cell_at(x, y) {
            self.last_hovered_cell = Some(cell);
        }
    }

    fn target_cell(&self, map: &SkateMap) -> Option<(usize, usize)> {
        let (x, y) = mouse_position();
        self.layout(map).cell_at(x, y).or(self.last_hovered_cell)
    }

    fn handle_toolbar(&mut self, map: &mut SkateMap) {
        if !is_mouse_button_pressed(MouseButton::Left) {
            return;
        }
        let mouse = mouse_position();
        for index in 0..toolbar_labels(self.wall_mode).len() {
            let rect = toolbar_button_rect(index);
            if !point_in_rect(mouse, rect.0, rect.1, rect.2, rect.3) {
                continue;
            }
            match index {
                0 => {
                    self.wall_mode = !self.wall_mode;
                    self.set_status(if self.wall_mode {
                        "Wall mode: click a grid edge; RMB erases"
                    } else {
                        "Tile mode: click a tile to paint"
                    });
                }
                1 => self.transform(map, -1),
                2 => self.transform(map, 1),
                3 => self.transform(map, 0),
                4 => self.save_map(map),
                5 => self.load_map(map),
                _ => {}
            }
            return;
        }
    }

    fn paint(&mut self, map: &mut SkateMap) {
        let painting = is_mouse_button_down(MouseButton::Left)
            || is_mouse_button_down(MouseButton::Right)
            || is_key_pressed(KeyCode::Space);
        if !painting {
            return;
        }
        let (mouse_x, mouse_y) = mouse_position();
        let layout = self.layout(map);
        if self.wall_mode {
            if let Some((x, z, edge)) = layout.edge_at(mouse_x, mouse_y) {
                let kind = if is_mouse_button_down(MouseButton::Right) {
                    WallKind::None
                } else {
                    WallKind::ALL[self.selected_wall]
                };
                map.set_wall(x, z, edge, kind);
            }
        } else if let Some((x, z)) = layout.cell_at(mouse_x, mouse_y) {
            let piece = if is_mouse_button_down(MouseButton::Right) {
                Piece::Tile(TileKind::Snow)
            } else {
                self.piece
            };
            if (piece.has_preview() || piece == Piece::Tile(TileKind::Start))
                && !is_mouse_button_pressed(MouseButton::Left)
                && !is_key_pressed(KeyCode::Space)
            {
                return;
            }
            if let Err(error) =
                piece.place(map, x, z, self.rotation, self.mirror, self.checkpoint_order)
            {
                self.set_status(error);
            }
        }
    }

    fn rotate_hovered(&mut self, map: &mut SkateMap) {
        if is_key_pressed(KeyCode::M) {
            self.transform(map, 0);
            return;
        }
        let amount = if is_key_pressed(KeyCode::Q) {
            -1
        } else if is_key_pressed(KeyCode::E) {
            1
        } else {
            return;
        };
        self.transform(map, amount);
    }

    fn transform(&mut self, map: &mut SkateMap, amount: i8) {
        if !self.wall_mode && self.piece.has_preview() {
            if amount == 0 {
                self.mirror = !self.mirror;
            } else {
                self.rotation = (self.rotation as i8 + amount).rem_euclid(4) as u8;
            }
        } else if let Some((x, z)) = self.target_cell(map) {
            if amount == 0 {
                map.mirror(x, z);
            } else {
                map.rotate(x, z, amount);
                if let Some(cell) = map.cell(x, z)
                    && cell.kind == TileKind::Start
                {
                    map.spawn_yaw = cell.rotation as f32 * std::f32::consts::FRAC_PI_2;
                }
            }
        }
    }

    fn save_and_load(&mut self, map: &mut SkateMap) {
        let control_down = is_key_down(KeyCode::LeftControl)
            || is_key_down(KeyCode::RightControl)
            || is_key_down(KeyCode::LeftSuper)
            || is_key_down(KeyCode::RightSuper);
        if is_key_pressed(KeyCode::F5) || (control_down && is_key_pressed(KeyCode::S)) {
            self.save_map(map);
        }
        if is_key_pressed(KeyCode::F9) {
            self.load_map(map);
        }
    }

    fn save_map(&mut self, map: &SkateMap) {
        if let Err(error) = map.validate() {
            self.set_status(format!("Save failed: {error}"));
            return;
        }
        while get_char_pressed().is_some() {}
        self.naming = Some(if SkateMap::valid_name(&map.name) {
            map.name.clone()
        } else {
            String::new()
        });
    }

    fn name_button() -> Rect {
        Rect::new(
            screen_width() * 0.5 - 80.,
            screen_height() * 0.5 + 44.,
            160.,
            36.,
        )
    }

    fn update_name(&mut self, map: &mut SkateMap) {
        let name = self.naming.as_mut().unwrap();
        if is_key_pressed(KeyCode::Backspace) {
            name.pop();
        }
        if is_key_pressed(KeyCode::A)
            && (is_key_down(KeyCode::LeftControl) || is_key_down(KeyCode::RightControl))
        {
            name.clear();
        }
        while let Some(c) = get_char_pressed() {
            if name.len() < 32 && (c.is_ascii_graphic() || c == ' ') {
                name.push(c);
            }
        }
        if !SkateMap::valid_name(name)
            || !(is_key_pressed(KeyCode::Enter)
                || (is_mouse_button_pressed(MouseButton::Left)
                    && Self::name_button().contains(mouse_position().into())))
        {
            return;
        }
        let old = std::mem::replace(&mut map.name, name.trim().to_owned());
        self.naming = None;
        self.wait_release = true;
        match map.save(&self.save_path) {
            Ok(()) => {
                self.set_status(format!("Saved locally: {}", map.name));
                #[cfg(target_arch = "wasm32")]
                crate::game::custom_event(map, false);
            }
            Err(error) => {
                map.name = old;
                self.set_status(format!("Save failed: {error}"));
            }
        }
    }

    fn draw_name(name: &str) {
        let x = screen_width() * 0.5;
        let y = screen_height() * 0.5;
        let w = (screen_width() - 24.).min(510.);
        let valid = SkateMap::valid_name(name);
        draw_rectangle(
            0.,
            0.,
            screen_width(),
            screen_height(),
            Color::new(0., 0.03, 0.09, 0.8),
        );
        draw_rectangle(x - w / 2., y - 106., w, 212., color_u8!(7, 20, 36, 255));
        draw_centered_text(
            "SAVE COURSE   /   ESC TO CANCEL",
            x,
            y - 73.,
            20.,
            crate::scenery::CYAN,
        );
        draw_rectangle(
            x - w / 2. + 20.,
            y - 52.,
            w - 40.,
            43.,
            color_u8!(22, 50, 72, 255),
        );
        draw_centered_text(&format!("{name}_"), x, y - 22., 21., WHITE);
        draw_centered_text(
            if name.is_empty() {
                "Enter a course name (1-32 characters)"
            } else if valid {
                "Enter to save locally"
            } else {
                "Use letters, numbers, spaces or . _ - ' !"
            },
            x,
            y + 19.,
            16.,
            if valid { LIGHTGRAY } else { GOLD },
        );
        let r = Self::name_button();
        draw_rectangle(
            r.x,
            r.y,
            r.w,
            r.h,
            if valid {
                crate::scenery::CYAN
            } else {
                DARKGRAY
            },
        );
        draw_centered_text(
            "SAVE",
            x,
            r.y + 24.,
            20.,
            if valid { BLACK } else { LIGHTGRAY },
        );
    }

    fn load_map(&mut self, map: &mut SkateMap) {
        match SkateMap::load(&self.save_path) {
            Ok(loaded) => {
                *map = loaded;
                self.focus_on_start(map);
                self.set_status(format!("Loaded {}", self.save_path.display()));
            }
            Err(error) => self.set_status(format!("Load failed: {error}")),
        }
    }

    pub fn draw(&self, map: &SkateMap) {
        clear_background(Color::from_rgba(9, 16, 24, 255));
        let layout = self.layout(map);
        self.draw_header();
        self.draw_grid(map, &layout);
        if self.picker.is_none() {
            self.draw_hover(map, &layout);
        }
        self.draw_toolbar();
        if self.wall_mode {
            self.draw_wall_palette();
        } else {
            self.draw_tile_palette(map);
        }
        self.draw_status();
        if let Some(group) = self.picker {
            self.draw_picker(group);
        }
        if let Some(name) = &self.naming {
            Self::draw_name(name);
        }
    }

    fn draw_header(&self) {
        draw_rectangle(
            0.0,
            0.0,
            screen_width(),
            58.0,
            Color::from_rgba(14, 26, 38, 255),
        );
        let title = draw_text("ICEBOUND  /  TRACK EDITOR", 24.0, 34.0, 25.0, WHITE);
        draw_text(
            if self.wall_mode {
                "WALL MODE  |  click grid edge   F1-F4: material   wheel: zoom   MMB/arrows: pan"
            } else if self.piece.has_preview() {
                "Q/E rotate preview   M flip bend   Click to place   RMB erase cell"
            } else if self.piece == Piece::Tile(TileKind::Checkpoint) {
                "GATES  |  All required, any order   Q/E: rotate line   [ ]: label   R: auto label"
            } else if matches!(
                self.piece,
                Piece::Tile(TileKind::Ramp | TileKind::Bridge | TileKind::Jump)
            ) {
                "T ramp / Y bridge / U jump   Q/E rotate   Point both ramps toward the deck"
            } else {
                "TILE MODE  |  click tiles: select/paint   wheel: zoom   Q/E: rotate   M: flip"
            },
            24.0 + title.width + 28.0,
            32.0,
            17.0,
            Color::from_rgba(174, 199, 212, 255),
        );
    }

    fn draw_grid(&self, map: &SkateMap, layout: &EditorLayout) {
        let (min_x, max_x, min_z, max_z) = layout.visible_cells(map);
        for z in min_z..=max_z {
            for x in min_x..=max_x {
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
                draw_rectangle_lines(
                    px,
                    py,
                    layout.tile,
                    layout.tile,
                    1.,
                    Color::new(0.1, 0.27, 0.39, 0.35),
                );
                if cell.kind == TileKind::Checkpoint && layout.tile >= 18.0 {
                    draw_circle(
                        px + layout.tile * 0.5,
                        py + layout.tile * 0.5,
                        layout.tile * 0.32,
                        crate::scenery::STEEL,
                    );
                    draw_centered_text(
                        &(u16::from(cell.checkpoint) + 1).to_string(),
                        px + layout.tile * 0.5,
                        py + layout.tile * 0.61,
                        (layout.tile * 0.36).min(20.0),
                        WHITE,
                    );
                }
            }
        }

        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let cell = map.cell(x, z).expect("editor iterates within map bounds");
                let px = layout.x + x as f32 * layout.tile;
                let py = layout.y + z as f32 * layout.tile;
                for edge in Edge::ALL {
                    let wall = cell.walls[edge.index()];
                    if wall == WallKind::None {
                        continue;
                    }
                    draw_wall_line(px, py, layout.tile, edge, wall);
                }
            }
        }

        draw_rectangle_lines(
            VIEW_LEFT - 1.0,
            VIEW_TOP - 1.0,
            screen_width() - VIEW_LEFT * 2.0 + 1.0,
            screen_height() - VIEW_TOP - VIEW_BOTTOM_PADDING + 1.0,
            2.0,
            Color::from_rgba(102, 136, 156, 255),
        );
    }

    fn draw_hover(&self, map: &SkateMap, layout: &EditorLayout) {
        let (mouse_x, mouse_y) = mouse_position();
        if self.wall_mode {
            if let Some((x, z, edge)) = layout.edge_at(mouse_x, mouse_y) {
                let px = layout.x + x as f32 * layout.tile;
                let py = layout.y + z as f32 * layout.tile;
                draw_wall_line(px, py, layout.tile, edge, WallKind::ALL[self.selected_wall]);
                draw_wall_line(px, py, layout.tile, edge, WallKind::Neon);
            }
        } else if let Some((x, z)) = layout.cell_at(mouse_x, mouse_y) {
            if self.piece.has_preview() && !is_mouse_button_down(MouseButton::Right) {
                let fits = self.piece.fits(map, x, z, self.rotation);
                self.piece
                    .cells(self.rotation, self.mirror, |dx, dz, kind| {
                        let px = layout.x + (x + dx) as f32 * layout.tile;
                        let py = layout.y + (z + dz) as f32 * layout.tile;
                        if py >= screen_height() - VIEW_BOTTOM_PADDING
                            || px >= screen_width() - VIEW_LEFT
                        {
                            return;
                        }
                        tile_texture::draw_tile_2d(
                            kind,
                            self.rotation,
                            self.mirror,
                            px,
                            py,
                            layout.tile,
                        );
                        draw_rectangle_lines(
                            px,
                            py,
                            layout.tile,
                            layout.tile,
                            3.,
                            if fits { GREEN } else { RED },
                        );
                    });
                return;
            }
            draw_rectangle_lines(
                layout.x + x as f32 * layout.tile,
                layout.y + z as f32 * layout.tile,
                layout.tile - 1.0,
                layout.tile - 1.0,
                3.0,
                WHITE,
            );
            draw_text(
                format!("GRID {}, {}", x, z),
                layout.x,
                screen_height() - 22.0,
                16.0,
                Color::from_rgba(151, 183, 201, 255),
            );
        }
    }

    fn draw_tile_palette(&self, map: &SkateMap) {
        let mut starts = 0;
        let mut finish = false;
        for c in &map.cells {
            starts += usize::from(c.kind == TileKind::Start);
            finish |= c.kind == TileKind::Finish;
        }
        for (i, k) in PALETTE.into_iter().enumerate() {
            let (active, label) = match k {
                TileKind::Road => (STRAIGHTS.contains(&self.piece), "STRAIGHTS +"),
                TileKind::Turn90 => (
                    matches!(
                        self.piece,
                        Piece::Sweep(_) | Piece::Tile(TileKind::Turn90 | TileKind::Arc { .. })
                    ),
                    "TURNS +",
                ),
                _ => (self.piece == Piece::Tile(k), k.short_label()),
            };
            let rect = palette_rect(i);
            let icon = if active { self.piece } else { Piece::Tile(k) };
            let missing =
                (k == TileKind::Start && starts != 1) || (k == TileKind::Finish && !finish);
            let gate = format!("GATE {}", self.checkpoint_order as u16 + 1);
            let label = if k == TileKind::Checkpoint {
                &gate
            } else {
                label
            };
            self.card(rect, icon, label, active, missing);
        }
    }

    fn card(&self, rect: Rect, piece: Piece, label: &str, active: bool, missing: bool) {
        let hovered = rect.contains(mouse_position().into());
        let border = if missing {
            ORANGE
        } else if active {
            crate::scenery::CYAN
        } else if hovered {
            WHITE
        } else {
            color_u8!(54, 94, 122, 255)
        };
        draw_rectangle(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            if hovered || active {
                color_u8!(24, 78, 108, 255)
            } else {
                color_u8!(16, 37, 56, 255)
            },
        );
        draw_rectangle_lines(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            if active || missing { 4. } else { 2. },
            border,
        );
        piece.icon(
            rect.center() - vec2(0., 8.),
            (rect.h - 25.).min(rect.w - 12.),
        );
        draw_centered_text(
            label,
            rect.center().x,
            rect.y + rect.h - 6.,
            14.,
            if missing { ORANGE } else { WHITE },
        );
        if missing {
            draw_text("!", rect.x + 7., rect.y + 20., 23., ORANGE);
        }
    }

    fn draw_picker(&self, group: Group) {
        draw_rectangle(
            0.,
            0.,
            screen_width(),
            screen_height(),
            Color::new(0., 0.03, 0.09, 0.7),
        );
        if group == Group::Turns {
            self.draw_turn_picker();
            return;
        }
        let a = choice_rect(0);
        let b = choice_rect(7);
        draw_rectangle(
            a.x - 16.,
            a.y - 48.,
            b.x + b.w - a.x + 32.,
            b.y + b.h - a.y + 64.,
            color_u8!(7, 20, 36, 255),
        );
        draw_text(
            "STRAIGHTS  /  ROAD + SPECIAL",
            a.x,
            a.y - 18.,
            21.,
            crate::scenery::CYAN,
        );
        draw_text("ESC  /  CLOSE", b.x + b.w - 103., a.y - 19., 15., LIGHTGRAY);
        for (i, piece) in STRAIGHTS.into_iter().enumerate() {
            self.card(
                choice_rect(i),
                piece,
                &piece.label(),
                self.piece == piece,
                false,
            );
        }
    }

    fn draw_turn_picker(&self) {
        let picker = TurnPicker::new(screen_width(), screen_height());
        let p = picker.panel;
        let hovered = picker.at(mouse_position().into());
        draw_rectangle(p.x, p.y, p.w, p.h, color_u8!(7, 20, 36, 255));
        draw_text("TURNS", p.x + 16., p.y + 26., 22., crate::scenery::CYAN);
        draw_text("ESC  /  CLOSE", p.x + p.w - 120., p.y + 26., 15., LIGHTGRAY);
        draw_text(
            "Pick a square or a full turn.",
            p.x + 16.,
            p.y + 50.,
            16.,
            WHITE,
        );
        picker.choices(|r, piece| {
            let hot = hovered == Some(piece);
            let active = piece == self.piece;
            let border = if hot {
                GOLD
            } else if active {
                crate::scenery::CYAN
            } else {
                color_u8!(46, 89, 122, 255)
            };
            match piece {
                Piece::Sweep(span) => {
                    draw_rectangle(r.x, r.y, r.w, r.h, color_u8!(19, 57, 81, 255));
                    draw_centered_text(
                        &format!("FULL {span}x{span}"),
                        r.center().x,
                        r.center().y + 5.,
                        (r.w / 5.).min(15.),
                        WHITE,
                    );
                }
                Piece::Tile(kind) => {
                    tile_texture::draw_turn_thumbnail(kind, r);
                    if kind == TileKind::Turn90 {
                        draw_centered_text("90 L/R", r.center().x, p.y + p.h - 26., 15., WHITE);
                    }
                    if hot || active {
                        draw_rectangle(
                            r.x,
                            r.y,
                            r.w,
                            r.h,
                            Color::new(border.r, border.g, border.b, 0.25),
                        );
                    }
                }
                Piece::Straight(_) => unreachable!(),
            }
            draw_rectangle_lines(
                r.x,
                r.y,
                r.w,
                r.h,
                if hot || active { 4. } else { 2. },
                border,
            );
        });
    }

    fn draw_wall_palette(&self) {
        let width = 126.0;
        let gap = 12.0;
        let total_width =
            width * WallKind::ALL.len() as f32 + gap * (WallKind::ALL.len() as f32 - 1.0);
        let start_x = (screen_width() - total_width) * 0.5;
        let y = screen_height() - 68.0;
        for (index, kind) in WallKind::ALL.into_iter().enumerate() {
            let x = start_x + index as f32 * (width + gap);
            let color = if kind == WallKind::None {
                Color::from_rgba(45, 55, 66, 255)
            } else {
                kind.color()
            };
            draw_rectangle(
                x + 3.0,
                y + 4.0,
                width,
                46.0,
                Color::new(0.0, 0.0, 0.0, 0.55),
            );
            draw_rectangle(x, y, width, 46.0, color);
            let hovered = point_in_rect(mouse_position(), x - 2.0, y - 2.0, width + 4.0, 50.0);
            if self.selected_wall == index || hovered {
                draw_rectangle_lines(
                    x - 3.0,
                    y - 3.0,
                    width + 6.0,
                    52.0,
                    if self.selected_wall == index {
                        3.0
                    } else {
                        2.0
                    },
                    if self.selected_wall == index {
                        WHITE
                    } else {
                        SKYBLUE
                    },
                );
            }
            draw_centered_text(
                &format!("F{}  {}", index + 1, kind.short_label()),
                x + width * 0.5,
                y + 29.0,
                14.0,
                WHITE,
            );
        }
    }

    fn draw_status(&self) {
        if self.status_ttl > 0.0 {
            let alpha = self.status_ttl.min(1.0);
            draw_rectangle(
                screen_width() * 0.24,
                66.0,
                screen_width() * 0.52,
                34.0,
                Color::new(0.02, 0.06, 0.08, 0.9 * alpha),
            );
            draw_centered_text(
                &self.status,
                screen_width() * 0.5,
                89.0,
                17.0,
                Color::new(0.78, 0.92, 0.98, alpha),
            );
        }
    }

    fn draw_toolbar(&self) {
        for (index, label) in toolbar_labels(self.wall_mode).into_iter().enumerate() {
            let rect = toolbar_button_rect(index);
            let hovered = point_in_rect(mouse_position(), rect.0, rect.1, rect.2, rect.3);
            let active = index == 0 && self.wall_mode;
            draw_rectangle(
                rect.0 + 3.0,
                rect.1 + 4.0,
                rect.2,
                rect.3,
                Color::new(0.0, 0.0, 0.0, 0.55),
            );
            draw_rectangle(
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                if active {
                    Color::from_rgba(36, 92, 112, 255)
                } else {
                    Color::from_rgba(23, 45, 58, 255)
                },
            );
            draw_rectangle_lines(
                rect.0,
                rect.1,
                rect.2,
                rect.3,
                if active || hovered { 2.5 } else { 1.0 },
                if active || hovered {
                    SKYBLUE
                } else {
                    Color::from_rgba(79, 132, 151, 255)
                },
            );
            draw_centered_text(
                label,
                rect.0 + rect.2 * 0.5,
                rect.1 + 26.0,
                13.0,
                if hovered || active { WHITE } else { LIGHTGRAY },
            );
        }
    }

    fn layout(&self, map: &SkateMap) -> EditorLayout {
        EditorLayout {
            x: VIEW_LEFT - self.view_x * self.view_tile,
            y: VIEW_TOP - self.view_z * self.view_tile,
            tile: self.view_tile,
            width: map.width,
            height: map.height,
        }
    }

    fn select_palette_from_mouse(&mut self) {
        if !is_mouse_button_pressed(MouseButton::Left) {
            return;
        }
        let (mouse_x, mouse_y) = mouse_position();
        let y = screen_height() - 68.0;
        if self.wall_mode {
            let width = 126.0;
            let gap = 12.0;
            let total_width =
                width * WallKind::ALL.len() as f32 + gap * (WallKind::ALL.len() as f32 - 1.0);
            let start_x = (screen_width() - total_width) * 0.5;
            for index in 0..WallKind::ALL.len() {
                let x = start_x + index as f32 * (width + gap);
                if point_in_rect((mouse_x, mouse_y), x, y, width, 46.0) {
                    self.selected_wall = index;
                    self.set_status(format!(
                        "Wall button selected: {}",
                        WallKind::ALL[index].short_label()
                    ));
                    return;
                }
            }
        } else {
            for (index, kind) in PALETTE.into_iter().enumerate() {
                if palette_rect(index).contains(vec2(mouse_x, mouse_y)) {
                    match kind {
                        TileKind::Road => self.picker = Some(Group::Straights),
                        TileKind::Turn90 => self.picker = Some(Group::Turns),
                        _ => self.choose(Piece::Tile(kind)),
                    }
                    break;
                }
            }
        }
    }

    fn set_status(&mut self, status: impl Into<String>) {
        self.status = status.into();
        self.status_ttl = 4.0;
    }
}

struct EditorLayout {
    x: f32,
    y: f32,
    tile: f32,
    width: usize,
    height: usize,
}

impl EditorLayout {
    fn visible_cells(&self, map: &SkateMap) -> (usize, usize, usize, usize) {
        let min_x = ((VIEW_LEFT - self.x) / self.tile).floor().max(0.0) as usize;
        let max_x = ((screen_width() - VIEW_LEFT - self.x) / self.tile)
            .ceil()
            .min((map.width - 1) as f32)
            .max(min_x as f32) as usize;
        let min_z = ((VIEW_TOP - self.y) / self.tile).floor().max(0.0) as usize;
        let max_z = ((screen_height() - VIEW_BOTTOM_PADDING - self.y) / self.tile)
            .ceil()
            .min((map.height - 1) as f32)
            .max(min_z as f32) as usize;
        (min_x, max_x, min_z, max_z)
    }

    fn cell_at(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        if x < VIEW_LEFT
            || y < VIEW_TOP
            || x > screen_width() - VIEW_LEFT
            || y > screen_height() - VIEW_BOTTOM_PADDING
        {
            return None;
        }
        let cell_x = ((x - self.x) / self.tile).floor() as isize;
        let cell_z = ((y - self.y) / self.tile).floor() as isize;
        if cell_x >= 0
            && cell_z >= 0
            && (cell_x as usize) < self.width
            && (cell_z as usize) < self.height
        {
            Some((cell_x as usize, cell_z as usize))
        } else {
            None
        }
    }

    fn edge_at(&self, x: f32, y: f32) -> Option<(usize, usize, Edge)> {
        let (cell_x, cell_z) = self.cell_at(x, y)?;
        let local_x = (x - self.x - cell_x as f32 * self.tile) / self.tile;
        let local_z = (y - self.y - cell_z as f32 * self.tile) / self.tile;
        let edge = if local_z <= 0.24 {
            Edge::North
        } else if local_x >= 0.76 {
            Edge::East
        } else if local_z >= 0.76 {
            Edge::South
        } else if local_x <= 0.24 {
            Edge::West
        } else {
            return None;
        };
        Some((cell_x, cell_z, edge))
    }
}

fn draw_wall_line(x: f32, y: f32, size: f32, edge: Edge, kind: WallKind) {
    if kind == WallKind::None {
        return;
    }
    let (start, end) = match edge {
        Edge::North => (vec2(x, y), vec2(x + size, y)),
        Edge::East => (vec2(x + size, y), vec2(x + size, y + size)),
        Edge::South => (vec2(x, y + size), vec2(x + size, y + size)),
        Edge::West => (vec2(x, y), vec2(x, y + size)),
    };
    draw_line(
        start.x,
        start.y,
        end.x,
        end.y,
        if kind == WallKind::Neon { 4.0 } else { 3.0 },
        kind.color(),
    );
}

fn draw_centered_text(text: &str, x: f32, y: f32, size: f32, color: Color) {
    let width = measure_text(text, None, size as u16, 1.0).width;
    draw_text(text, x - width * 0.5, y, size, color);
}

fn point_in_rect(point: (f32, f32), x: f32, y: f32, width: f32, height: f32) -> bool {
    point.0 >= x && point.0 <= x + width && point.1 >= y && point.1 <= y + height
}

fn toolbar_labels(wall_mode: bool) -> [&'static str; 6] {
    [
        if wall_mode { "TILE MODE" } else { "WALL MODE" },
        "ROTATE LEFT  Q",
        "ROTATE RIGHT  E",
        "FLIP  M",
        "SAVE  F5",
        "LOAD  F9",
    ]
}

fn toolbar_button_rect(index: usize) -> (f32, f32, f32, f32) {
    let width = 112.0;
    let gap = 8.0;
    let count = 6.0;
    let total = width * count + gap * (count - 1.0);
    (
        (screen_width() - total) * 0.5 + index as f32 * (width + gap),
        screen_height() - 128.0,
        width,
        40.0,
    )
}
