mod award;
mod editor;
mod game;
use icebound::{gates, map, physics, records};
mod leaderboard;
mod menu;
mod mouse_capture;
mod render;
mod replay;
mod scenery;
mod settings;
mod sound;
mod text;
mod tile_texture;

use macroquad::prelude::*;

#[cfg(target_arch = "wasm32")]
use text::measure_text;

use game::{Game, command_line_settings, print_help};

fn window_config() -> Conf {
    Conf {
        window_title: "Icebound".to_owned(),
        window_width: 1440,
        window_height: 900,
        window_resizable: true,
        sample_count: 4,
        ..Default::default()
    }
}

#[macroquad::main(window_config)]
async fn main() {
    // Grow the default font atlas before WebGL queues draws against its old texture.
    #[cfg(target_arch = "wasm32")]
    for size in (14..=24).chain([28, 30, 32, 36]) {
        measure_text(
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789:./-",
            None,
            size,
            1.,
        );
    }
    let (map_path, player_name, start_editor, help) = command_line_settings();
    if help {
        print_help();
        return;
    }

    let mut game = Game::new(map_path, player_name);
    if start_editor {
        game.start_in_editor();
    }
    loop {
        game.update();
        game.draw();
        next_frame().await;
    }
}
