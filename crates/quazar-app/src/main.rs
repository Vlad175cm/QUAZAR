//! QUAZAR Pixel Edition — binary entry point: CLI parsing, single-instance
//! lock and the macroquad window bootstrap.

use macroquad::conf::Conf;
use macroquad::miniquad;
use macroquad::prelude::FilterMode;

use quazar::cli::{help_text, parse_args, version_string};

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match parse_args(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("quazar: {e}\n\nTry 'quazar --help' for usage.");
            std::process::exit(2);
        }
    };
    if cli.help {
        print!("{}", help_text());
        return;
    }
    if cli.version {
        println!("{}", version_string());
        return;
    }

    // Single instance: an exclusive lock in $XDG_RUNTIME_DIR.
    if let Err(msg) = quazar::acquire_instance_lock() {
        eprintln!("quazar: {msg}");
        // Exit 0: a second launch is not an error for desktop launchers.
        std::process::exit(0);
    }

    let mut conf = Conf::default();
    conf.miniquad_conf.window_title = "QUAZAR".to_string();
    conf.miniquad_conf.window_width = 1440;
    conf.miniquad_conf.window_height = 900;
    conf.miniquad_conf.high_dpi = false;
    conf.miniquad_conf.window_resizable = true;
    conf.miniquad_conf.fullscreen = cli.fullscreen;
    conf.miniquad_conf.sample_count = 1;
    conf.default_filter_mode = FilterMode::Nearest;
    conf.draw_call_vertex_capacity = 30_000;
    conf.draw_call_index_capacity = 15_000;

    macroquad::Window::from_config(conf, quazar::run_app(cli));
    // The event loop only returns on platforms where exit() was not called.
    quazar::release_instance_lock();
    let _ = miniquad::window::dpi_scale();
}
