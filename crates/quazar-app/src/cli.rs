//! Command-line parsing for the QUAZAR pixel client.
//!
//! Parsing is pure so it can be unit-tested without opening a window.

use std::path::PathBuf;

/// Default delay before an automatic screenshot is captured (seconds).
pub const DEFAULT_SCREENSHOT_DELAY: f32 = 2.6;

/// Development scenario shown on startup (never bypasses the lock screen).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    Radial,
    NewMenu,
    Search,
    Calendar,
    Day,
    Tasks,
    Missions,
    Projects,
    Universes,
    Settings,
    SettingsSecurity,
    SettingsAbout,
    Editor,
    EditorPreview,
    EditorTask,
    Help,
}

impl Scenario {
    pub fn parse(s: &str) -> Option<Scenario> {
        Some(match s {
            "radial" => Scenario::Radial,
            "new_menu" => Scenario::NewMenu,
            "search" => Scenario::Search,
            "calendar" => Scenario::Calendar,
            "day" => Scenario::Day,
            "tasks" => Scenario::Tasks,
            "missions" => Scenario::Missions,
            "projects" => Scenario::Projects,
            "universes" => Scenario::Universes,
            "settings" => Scenario::Settings,
            "settings_security" => Scenario::SettingsSecurity,
            "settings_about" => Scenario::SettingsAbout,
            "editor" => Scenario::Editor,
            "editor_preview" => Scenario::EditorPreview,
            "editor_task" => Scenario::EditorTask,
            "help" => Scenario::Help,
            _ => return None,
        })
    }

    pub const ALL: &'static [&'static str] = &[
        "radial",
        "new_menu",
        "search",
        "calendar",
        "day",
        "tasks",
        "missions",
        "projects",
        "universes",
        "settings",
        "settings_security",
        "settings_about",
        "editor",
        "editor_preview",
        "editor_task",
        "help",
    ];
}

/// Parsed command-line options.
#[derive(Clone, Debug, PartialEq)]
pub struct Cli {
    pub fullscreen: bool,
    pub no_audio: bool,
    pub demo: bool,
    pub scenario: Option<Scenario>,
    pub screenshot: Option<PathBuf>,
    pub screenshot_delay: f32,
    pub help: bool,
    pub version: bool,
}

impl Default for Cli {
    fn default() -> Self {
        Cli {
            fullscreen: false,
            no_audio: false,
            demo: false,
            scenario: None,
            screenshot: None,
            screenshot_delay: DEFAULT_SCREENSHOT_DELAY,
            help: false,
            version: false,
        }
    }
}

/// Parse arguments (without argv[0]).
pub fn parse_args(args: &[String]) -> Result<Cli, String> {
    let mut cli = Cli::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--fullscreen" => cli.fullscreen = true,
            "--windowed" => cli.fullscreen = false,
            "--no-audio" => cli.no_audio = true,
            "--demo" => cli.demo = true,
            "--help" | "-h" => cli.help = true,
            "--version" | "-V" => cli.version = true,
            "--scenario" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "missing value for --scenario".to_string())?;
                let sc =
                    Scenario::parse(value).ok_or_else(|| format!("unknown scenario: {value}"))?;
                cli.scenario = Some(sc);
            }
            "--screenshot" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "missing value for --screenshot".to_string())?;
                if value.is_empty() {
                    return Err("empty path for --screenshot".to_string());
                }
                cli.screenshot = Some(PathBuf::from(value));
            }
            "--screenshot-delay" => {
                i += 1;
                let value = args
                    .get(i)
                    .ok_or_else(|| "missing value for --screenshot-delay".to_string())?;
                let secs: f32 = value
                    .parse()
                    .map_err(|_| format!("invalid --screenshot-delay value: {value}"))?;
                if !secs.is_finite() || !(0.0..=120.0).contains(&secs) {
                    return Err("--screenshot-delay must be between 0 and 120 seconds".to_string());
                }
                cli.screenshot_delay = secs;
            }
            other => return Err(format!("unknown argument: {other}")),
        }
        i += 1;
    }
    Ok(cli)
}

pub fn version_string() -> String {
    format!("quazar {}", env!("CARGO_PKG_VERSION"))
}

pub fn help_text() -> String {
    let ver = version_string();
    format!(
        "{ver}\n\
QUAZAR Pixel Edition — a 2D pixel universe for your personal knowledge.\n\
\n\
USAGE:\n\
    quazar [OPTIONS]\n\
\n\
OPTIONS:\n\
    --windowed              Start in a normal 1440x900 window (default)\n\
    --fullscreen            Start fullscreen (F11 toggles at runtime)\n\
    --no-audio              Disable music and sound effects\n\
    --demo                  Seed the demo universe when the current one is empty\n\
    --scenario <name>       Dev aid: open a specific UI state on startup\n\
                            [{}]\n\
    --screenshot <path>     Save a PNG screenshot and exit\n\
    --screenshot-delay <s>  Seconds to wait before the screenshot (default {DEFAULT_SCREENSHOT_DELAY})\n\
    -h, --help              Print this help\n\
    -V, --version           Print version\n\
\n\
CONTROLS:\n\
    Click the singularity   Open the radial menu\n\
    WASD / arrows           Move the camera (Shift = faster)\n\
    Drag on space           Pan the camera\n\
    Mouse wheel             Zoom in / out (quantized steps)\n\
    Home                    Fly back to the black hole\n\
    F1 / Ctrl+H             Toggle the Hotkeys / Help panel\n\
    Alt+H                   Hide / show the HUD\n\
    F3 / F11                Diagnostics overlay / fullscreen\n\
    Ctrl+F or /              Search     Ctrl+L  Lock (with password)\n\
    Ctrl+E                  Toggle source / preview in the editor\n\
    Ctrl+S                  Save now   Esc     Close the topmost window\n",
        Scenario::ALL.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn defaults_are_windowed_with_audio() {
        let cli = parse_args(&[]).unwrap();
        assert!(!cli.fullscreen);
        assert!(!cli.no_audio);
        assert!(!cli.demo);
        assert!(cli.scenario.is_none());
        assert!(cli.screenshot.is_none());
        assert!((cli.screenshot_delay - DEFAULT_SCREENSHOT_DELAY).abs() < 1e-6);
        assert!(!cli.help && !cli.version);
    }

    #[test]
    fn parses_all_flags() {
        let cli = parse_args(&args(&[
            "--fullscreen",
            "--no-audio",
            "--demo",
            "--scenario",
            "editor_preview",
            "--screenshot",
            "/tmp/a.png",
            "--screenshot-delay",
            "1.25",
        ]))
        .unwrap();
        assert!(cli.fullscreen && cli.no_audio && cli.demo);
        assert_eq!(cli.scenario, Some(Scenario::EditorPreview));
        assert_eq!(cli.screenshot, Some(PathBuf::from("/tmp/a.png")));
        assert!((cli.screenshot_delay - 1.25).abs() < 1e-6);

        let cli = parse_args(&args(&["--windowed"])).unwrap();
        assert!(!cli.fullscreen);
        assert!(parse_args(&args(&["--help"])).unwrap().help);
        assert!(parse_args(&args(&["--version"])).unwrap().version);
    }

    #[test]
    fn every_scenario_roundtrips() {
        for name in Scenario::ALL {
            let sc = Scenario::parse(name).unwrap_or_else(|| panic!("missing scenario {name}"));
            let cli = parse_args(&args(&["--scenario", name])).unwrap();
            assert_eq!(cli.scenario, Some(sc));
        }
    }

    #[test]
    fn rejects_unknown_and_malformed_arguments() {
        assert!(parse_args(&args(&["--bogus"])).is_err());
        assert!(parse_args(&args(&["--scenario"])).is_err());
        assert!(parse_args(&args(&["--scenario", "nope"])).is_err());
        assert!(parse_args(&args(&["--screenshot"])).is_err());
        assert!(parse_args(&args(&["--screenshot", ""])).is_err());
        assert!(parse_args(&args(&["--screenshot-delay", "abc"])).is_err());
        assert!(parse_args(&args(&["--screenshot-delay", "-1"])).is_err());
        assert!(parse_args(&args(&["--screenshot-delay", "nan"])).is_err());
        assert!(parse_args(&args(&["positional"])).is_err());
    }

    #[test]
    fn help_text_lists_scenarios_and_version() {
        let help = help_text();
        assert!(help.contains("--fullscreen"));
        assert!(help.contains("--screenshot"));
        assert!(help.contains("settings_security"));
        assert!(version_string().starts_with("quazar "));
    }
}
