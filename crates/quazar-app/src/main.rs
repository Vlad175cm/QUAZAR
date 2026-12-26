//! QUAZAR binary entry point.
//!
//! Usage:
//!   quazar                       fullscreen borderless (default)
//!   quazar --windowed            1440×900 window (development / screenshots)
//!   quazar --no-audio            do not open an audio output device
//!   quazar --demo                seed the current universe with demo data if empty
//!   quazar --scenario <name>     open a specific UI state right after startup
//!   quazar --screenshot <path>   save a PNG screenshot after a delay and exit
//!   quazar --screenshot-delay N  seconds before the screenshot (default 3.5)
//!   quazar --help | --version
//!
//! Run with `RUST_LOG=debug` for verbose logs (default level: info, which logs
//! one FPS/scale line per second).

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use quazar::{AppOptions, QuazarApp};

/// Default delay before requesting the `--screenshot` capture.
pub const DEFAULT_SCREENSHOT_DELAY: f32 = 3.5;

#[derive(Debug, Clone, PartialEq)]
struct Cli {
    windowed: bool,
    no_audio: bool,
    demo: bool,
    scenario: Option<String>,
    screenshot: Option<PathBuf>,
    screenshot_delay: f32,
}

impl Default for Cli {
    fn default() -> Self {
        Self {
            windowed: false,
            no_audio: false,
            demo: false,
            scenario: None,
            screenshot: None,
            screenshot_delay: DEFAULT_SCREENSHOT_DELAY,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum CliAction {
    Run(Cli),
    Help,
    Version,
}

const HELP: &str = "\
QUAZAR — a living universe for your knowledge

USAGE:
    quazar [OPTIONS]

OPTIONS:
    --windowed              Open a 1440x900 window instead of borderless fullscreen
    --no-audio              Do not open the audio output device
    --demo                  Seed the current universe with demo documents if it is empty
    --scenario <name>       Open a UI state right after startup (development aid):
                            radial, search, calendar, day, missions, projects,
                            universes, settings, settings_security, editor,
                            editor_preview, editor_task, help
    --screenshot <path>     After --screenshot-delay, save a PNG of the window and exit
    --screenshot-delay <s>  Seconds before the screenshot (default 3.5)
    -h, --help              Print this help and exit
    -V, --version           Print the version and exit

CONTROLS:
    Drag / Shift+drag / Middle-drag / Wheel   Orbit / pan / zoom
    WASD, Q/E, Shift, Space, Home             Move target, faster, brake, fly home
    Left-click the black hole                 Open the radial menu
    Left-click a star                         Fly to the star and open its document
    Ctrl+F or /                               Open search (when not typing)
    Ctrl+E / Ctrl+S                           Toggle preview / save in the editor
    Ctrl+L                                    Lock the interface (if a password is set)
    Esc                                       Close the topmost layer, or fly back
    F1 / F3 / F11                             Help card / diagnostics / fullscreen

ENVIRONMENT:
    RUST_LOG       Log filter (default: info; FPS + dynamic scale logged once/s)
    WGPU_BACKEND   Force a wgpu backend (e.g. vulkan, gl)
    XDG_CONFIG_HOME / XDG_DATA_HOME / XDG_STATE_HOME / XDG_CACHE_HOME
                   Isolate config, vaults, UI state and cache";

fn parse_args<I: Iterator<Item = String>>(args: I) -> CliAction {
    let mut cli = Cli::default();
    let mut iter = args.peekable();
    while let Some(arg) = iter.next() {
        let (flag, inline_value) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (arg.clone(), None),
        };
        let mut take_value = |name: &str| -> String {
            if let Some(v) = inline_value.clone() {
                return v;
            }
            match iter.next() {
                Some(v) => v,
                None => {
                    eprintln!("quazar: option '{name}' requires a value (try --help)");
                    std::process::exit(2);
                }
            }
        };
        match flag.as_str() {
            "--windowed" => cli.windowed = true,
            "--no-audio" => cli.no_audio = true,
            "--demo" => cli.demo = true,
            "-h" | "--help" => return CliAction::Help,
            "-V" | "--version" => return CliAction::Version,
            "--scenario" => {
                let v = take_value("--scenario");
                cli.scenario = Some(v);
            }
            "--screenshot" => {
                let v = take_value("--screenshot");
                if v.trim().is_empty() {
                    eprintln!("quazar: --screenshot needs a non-empty path");
                    std::process::exit(2);
                }
                cli.screenshot = Some(PathBuf::from(v));
            }
            "--screenshot-delay" => {
                let v = take_value("--screenshot-delay");
                match v.trim().parse::<f32>() {
                    Ok(secs) if secs.is_finite() && secs > 0.0 && secs <= 600.0 => {
                        cli.screenshot_delay = secs;
                    }
                    _ => {
                        eprintln!(
                            "quazar: invalid --screenshot-delay '{v}' (expected seconds, e.g. 3.5)"
                        );
                        std::process::exit(2);
                    }
                }
            }
            other => {
                eprintln!("quazar: unknown argument '{other}' (try --help)");
                std::process::exit(2);
            }
        }
    }
    CliAction::Run(cli)
}

/// Decode the embedded window icon (`assets/icons/quazar-256.png`).
fn load_icon() -> Option<egui::IconData> {
    const ICON_PNG: &[u8] = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/icons/quazar-256.png"
    ));
    let image = image::load_from_memory(ICON_PNG).ok()?.to_rgba8();
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return None;
    }
    Some(egui::IconData {
        rgba: image.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    let action = parse_args(std::env::args().skip(1));
    let cli = match action {
        CliAction::Help => {
            println!("{HELP}");
            return Ok(());
        }
        CliAction::Version => {
            println!("quazar {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        CliAction::Run(cli) => cli,
    };

    // Respect RUST_LOG; default to info so FPS/dynamic-scale lines are logged.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .format_timestamp_millis()
        .init();

    log::info!(
        "QUAZAR {} starting (mode={}, audio={}, demo={}, scenario={})",
        env!("CARGO_PKG_VERSION"),
        if cli.windowed {
            "windowed 1440x900"
        } else {
            "fullscreen borderless"
        },
        if cli.no_audio { "off" } else { "on" },
        cli.demo,
        cli.scenario.as_deref().unwrap_or("none")
    );

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("QUAZAR")
        .with_app_id("quazar")
        .with_inner_size([1440.0, 900.0])
        .with_min_inner_size([640.0, 400.0])
        .with_fullscreen(!cli.windowed);
    match load_icon() {
        Some(icon) => viewport = viewport.with_icon(Arc::new(icon)),
        None => log::warn!("could not decode embedded window icon"),
    }

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        vsync: true,
        viewport,
        ..Default::default()
    };

    let app_options = AppOptions {
        no_audio: cli.no_audio,
        start_fullscreen: !cli.windowed,
        demo: cli.demo,
        scenario: cli.scenario.clone(),
        screenshot: cli.screenshot.clone(),
        screenshot_delay: cli.screenshot_delay,
    };

    eframe::run_native(
        "QUAZAR",
        options,
        Box::new(
            move |cc| -> Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>> {
                let app = QuazarApp::new(cc, app_options.clone())?;
                Ok(Box::new(app))
            },
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> CliAction {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn cli_defaults_to_fullscreen_with_audio() {
        assert_eq!(parse(&[]), CliAction::Run(Cli::default()));
        let CliAction::Run(cli) = parse(&[]) else {
            unreachable!()
        };
        assert!(!cli.windowed);
        assert!(!cli.no_audio);
        assert!(!cli.demo);
        assert_eq!(cli.scenario, None);
        assert_eq!(cli.screenshot, None);
        assert_eq!(cli.screenshot_delay, DEFAULT_SCREENSHOT_DELAY);
    }

    #[test]
    fn cli_flags_parse() {
        let CliAction::Run(cli) = parse(&["--windowed"]) else {
            panic!()
        };
        assert!(cli.windowed && !cli.no_audio);
        let CliAction::Run(cli) = parse(&["--windowed", "--no-audio", "--demo"]) else {
            panic!()
        };
        assert!(cli.windowed && cli.no_audio && cli.demo);
        assert_eq!(parse(&["--help"]), CliAction::Help);
        assert_eq!(parse(&["-h"]), CliAction::Help);
        assert_eq!(parse(&["--version"]), CliAction::Version);
        assert_eq!(parse(&["-V"]), CliAction::Version);
    }

    #[test]
    fn cli_scenario_and_screenshot_flags() {
        let CliAction::Run(cli) = parse(&["--scenario", "search", "--no-audio"]) else {
            panic!()
        };
        assert_eq!(cli.scenario.as_deref(), Some("search"));
        let CliAction::Run(cli) = parse(&["--scenario=day", "--screenshot=/tmp/x.png"]) else {
            panic!()
        };
        assert_eq!(cli.scenario.as_deref(), Some("day"));
        assert_eq!(cli.screenshot, Some(PathBuf::from("/tmp/x.png")));
        let CliAction::Run(cli) =
            parse(&["--screenshot", "/tmp/y.png", "--screenshot-delay", "4.5"])
        else {
            panic!()
        };
        assert_eq!(cli.screenshot, Some(PathBuf::from("/tmp/y.png")));
        assert!((cli.screenshot_delay - 4.5).abs() < 1e-6);
    }

    #[test]
    fn embedded_icon_decodes() {
        let icon = load_icon().expect("icon must decode");
        assert_eq!(icon.width, 256);
        assert_eq!(icon.height, 256);
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
    }
}
