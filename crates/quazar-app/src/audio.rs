//! Audio: embedded ambient loops and 8-bit sound effects played through
//! macroquad's `audio` feature.
//!
//! Sounds are validated (RIFF/WAVE + PCM header) before decoding so a broken
//! or missing audio asset can never panic the app. When audio is disabled
//! (`--no-audio`) or a sound fails to load, the game simply stays silent.

use std::collections::HashMap;

use macroquad::audio::{
    load_sound_from_bytes, play_sound, set_sound_volume, stop_sound, PlaySoundParams, Sound,
};

macro_rules! audio_bytes {
    ($file:literal) => {
        include_bytes!(concat!("../../../assets/audio/", $file)) as &[u8]
    };
}

pub const AMBIENT_SINGULARITY: &[u8] = audio_bytes!("ambient_singularity.wav");
pub const AMBIENT_NEBULA: &[u8] = audio_bytes!("ambient_nebula.wav");

/// Identifier of every sound effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sfx {
    Click,
    Hover,
    Select,
    Open,
    Create,
    Supernova,
    Portal,
    Unlock,
    Deny,
    Whoosh,
    Pulse,
    Error,
    Save,
}

impl Sfx {
    pub const ALL: [Sfx; 13] = [
        Sfx::Click,
        Sfx::Hover,
        Sfx::Select,
        Sfx::Open,
        Sfx::Create,
        Sfx::Supernova,
        Sfx::Portal,
        Sfx::Unlock,
        Sfx::Deny,
        Sfx::Whoosh,
        Sfx::Pulse,
        Sfx::Error,
        Sfx::Save,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Sfx::Click => "click",
            Sfx::Hover => "hover",
            Sfx::Select => "select",
            Sfx::Open => "open",
            Sfx::Create => "create",
            Sfx::Supernova => "supernova",
            Sfx::Portal => "portal",
            Sfx::Unlock => "unlock",
            Sfx::Deny => "deny",
            Sfx::Whoosh => "whoosh",
            Sfx::Pulse => "pulse",
            Sfx::Error => "error",
            Sfx::Save => "save",
        }
    }

    pub fn bytes(self) -> &'static [u8] {
        match self {
            Sfx::Click => audio_bytes!("click.wav"),
            Sfx::Hover => audio_bytes!("hover.wav"),
            Sfx::Select => audio_bytes!("select.wav"),
            Sfx::Open => audio_bytes!("open.wav"),
            Sfx::Create => audio_bytes!("create.wav"),
            Sfx::Supernova => audio_bytes!("supernova.wav"),
            Sfx::Portal => audio_bytes!("portal.wav"),
            Sfx::Unlock => audio_bytes!("unlock.wav"),
            Sfx::Deny => audio_bytes!("deny.wav"),
            Sfx::Whoosh => audio_bytes!("whoosh.wav"),
            Sfx::Pulse => audio_bytes!("pulse.wav"),
            Sfx::Error => audio_bytes!("error.wav"),
            Sfx::Save => audio_bytes!("save.wav"),
        }
    }

    /// Relative loudness trim per effect.
    pub fn gain(self) -> f32 {
        match self {
            Sfx::Click => 0.55,
            Sfx::Hover => 0.25,
            Sfx::Select => 0.6,
            Sfx::Open => 0.65,
            Sfx::Create => 0.8,
            Sfx::Supernova => 0.95,
            Sfx::Portal => 0.85,
            Sfx::Unlock => 0.8,
            Sfx::Deny => 0.8,
            Sfx::Whoosh => 0.5,
            Sfx::Pulse => 0.6,
            Sfx::Error => 0.65,
            Sfx::Save => 0.6,
        }
    }
}

/// Ambient track for a universe palette.
pub fn ambient_for_palette(palette: &str) -> &'static str {
    match palette {
        "crimson" | "monochrome" => "ambient_nebula",
        _ => "ambient_singularity",
    }
}

/// Cheap RIFF/WAVE PCM header check so obviously invalid bytes are skipped
/// instead of reaching the decoder.
pub fn looks_like_pcm_wav(bytes: &[u8]) -> bool {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return false;
    }
    // Locate the "fmt " chunk.
    let mut i = 12usize;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let size =
            u32::from_le_bytes([bytes[i + 4], bytes[i + 5], bytes[i + 6], bytes[i + 7]]) as usize;
        if id == b"fmt " && i + 8 + 16 <= bytes.len() {
            let format = u16::from_le_bytes([bytes[i + 8], bytes[i + 9]]);
            let channels = u16::from_le_bytes([bytes[i + 10], bytes[i + 11]]);
            let rate =
                u32::from_le_bytes([bytes[i + 12], bytes[i + 13], bytes[i + 14], bytes[i + 15]]);
            // 1 = PCM, 3 = IEEE float, 0xFFFE = extensible.
            return matches!(format, 1 | 3 | 0xFFFE)
                && (1..=2).contains(&channels)
                && (8_000..=192_000).contains(&rate)
                && bytes.windows(4).any(|w| w == b"data");
        }
        i = match i
            .checked_add(8)
            .and_then(|v| v.checked_add(size + (size & 1)))
        {
            Some(v) => v,
            None => break,
        };
    }
    false
}

/// Runtime audio state.
pub struct AudioState {
    /// False when `--no-audio` was passed or nothing loaded.
    pub enabled: bool,
    /// True when all embedded assets decoded successfully.
    pub loaded: bool,
    pub master: f32,
    pub music: f32,
    pub sfx: f32,
    pub muted: bool,
    sounds: HashMap<Sfx, Sound>,
    ambient_singularity: Option<Sound>,
    ambient_nebula: Option<Sound>,
    pub current_ambient: Option<&'static str>,
    ambient_playing: bool,
    last_hover: f32,
}

impl AudioState {
    pub fn disabled(master: f32, music: f32, sfx: f32, muted: bool) -> Self {
        AudioState {
            enabled: false,
            loaded: false,
            master,
            music,
            sfx,
            muted,
            sounds: HashMap::new(),
            ambient_singularity: None,
            ambient_nebula: None,
            current_ambient: None,
            ambient_playing: false,
            last_hover: -10.0,
        }
    }

    /// Load all embedded sounds. Never panics: failures are logged and the
    /// affected sound is skipped.
    pub async fn load(master: f32, music: f32, sfx: f32, muted: bool) -> Self {
        let mut state = AudioState {
            enabled: true,
            loaded: false,
            master: master.clamp(0.0, 1.0),
            music: music.clamp(0.0, 1.0),
            sfx: sfx.clamp(0.0, 1.0),
            muted,
            sounds: HashMap::new(),
            ambient_singularity: None,
            ambient_nebula: None,
            current_ambient: None,
            ambient_playing: false,
            last_hover: -10.0,
        };
        let mut ok = true;
        for effect in Sfx::ALL {
            let bytes = effect.bytes();
            if !looks_like_pcm_wav(bytes) {
                log::warn!("audio asset {} is not a PCM WAV; skipping", effect.name());
                ok = false;
                continue;
            }
            match load_sound_from_bytes(bytes).await {
                Ok(sound) => {
                    state.sounds.insert(effect, sound);
                }
                Err(err) => {
                    log::warn!("could not load sfx {}: {err:?}", effect.name());
                    ok = false;
                }
            }
        }
        for (name, bytes) in [
            ("ambient_singularity", AMBIENT_SINGULARITY),
            ("ambient_nebula", AMBIENT_NEBULA),
        ] {
            if !looks_like_pcm_wav(bytes) {
                log::warn!("audio asset {name} is not a PCM WAV; skipping");
                ok = false;
                continue;
            }
            match load_sound_from_bytes(bytes).await {
                Ok(sound) => {
                    if name == "ambient_singularity" {
                        state.ambient_singularity = Some(sound);
                    } else {
                        state.ambient_nebula = Some(sound);
                    }
                }
                Err(err) => {
                    log::warn!("could not load ambient {name}: {err:?}");
                    ok = false;
                }
            }
        }
        state.loaded = ok && state.ambient_singularity.is_some();
        state.enabled = !state.sounds.is_empty() || state.ambient_singularity.is_some();
        log::info!(
            "audio ready: {} sfx, ambient={} (enabled={})",
            state.sounds.len(),
            state.loaded,
            state.enabled
        );
        state
    }

    pub fn sounds_len(&self) -> usize {
        self.sounds.len()
    }

    pub fn music_volume(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            (self.master * self.music).clamp(0.0, 1.0)
        }
    }

    pub fn sfx_volume(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            (self.master * self.sfx).clamp(0.0, 1.0)
        }
    }

    pub fn update_levels(&mut self, master: f32, music: f32, sfx: f32, muted: bool) {
        self.master = master.clamp(0.0, 1.0);
        self.music = music.clamp(0.0, 1.0);
        self.sfx = sfx.clamp(0.0, 1.0);
        self.muted = muted;
        self.apply_volumes();
    }

    /// Push the current music volume onto the playing ambient sound.
    pub fn apply_volumes(&mut self) {
        if !self.enabled {
            return;
        }
        let vol = self.music_volume();
        if let Some(sound) = self.ambient_sound() {
            if self.ambient_playing {
                set_sound_volume(sound, vol);
            }
        }
    }

    fn ambient_sound(&self) -> Option<&Sound> {
        match self.current_ambient {
            Some("ambient_nebula") => self.ambient_nebula.as_ref(),
            Some("ambient_singularity") => self.ambient_singularity.as_ref(),
            _ => None,
        }
    }

    /// Start (or switch to) a looping ambient track.
    pub fn set_ambient(&mut self, name: &'static str) {
        if !self.enabled {
            return;
        }
        let have = match name {
            "ambient_nebula" => self.ambient_nebula.is_some(),
            _ => self.ambient_singularity.is_some(),
        };
        if !have {
            return;
        }
        if self.current_ambient == Some(name) && self.ambient_playing {
            return;
        }
        self.stop_ambient();
        self.current_ambient = Some(name);
        let vol = self.music_volume();
        if let Some(sound) = self.ambient_sound() {
            if vol > 0.0 {
                play_sound(
                    sound,
                    PlaySoundParams {
                        looped: true,
                        volume: vol,
                    },
                );
                self.ambient_playing = true;
            }
        }
    }

    /// Stop the ambient loop (lock screen / exit).
    pub fn stop_ambient(&mut self) {
        if let Some(sound) = self.ambient_sound() {
            if self.ambient_playing {
                stop_sound(sound);
            }
        }
        self.ambient_playing = false;
    }

    /// Re-evaluate the ambient loop after the mute state changed.
    pub fn sync_ambient(&mut self) {
        let name = match self.current_ambient {
            Some(n) => n,
            None => return,
        };
        if !self.enabled {
            return;
        }
        if self.music_volume() <= 0.0 {
            self.stop_ambient();
        } else if !self.ambient_playing {
            self.current_ambient = None;
            self.set_ambient(name);
        } else {
            self.apply_volumes();
        }
    }

    /// Play a sound effect. Hover sounds are throttled.
    pub fn play(&mut self, effect: Sfx, now: f32) {
        if !self.enabled {
            return;
        }
        let vol = self.sfx_volume();
        if vol <= 0.0 {
            return;
        }
        if effect == Sfx::Hover {
            if now - self.last_hover < 0.07 {
                return;
            }
            self.last_hover = now;
        }
        if let Some(sound) = self.sounds.get(&effect) {
            play_sound(
                sound,
                PlaySoundParams {
                    looped: false,
                    volume: (vol * effect.gain()).clamp(0.0, 1.0),
                },
            );
        }
    }

    /// Stop everything (called before process exit).
    pub fn shutdown(&mut self) {
        self.stop_ambient();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(format: u16, channels: u16, rate: u32, with_data: bool) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&0u32.to_le_bytes());
        v.extend_from_slice(b"WAVE");
        v.extend_from_slice(b"fmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&format.to_le_bytes());
        v.extend_from_slice(&channels.to_le_bytes());
        v.extend_from_slice(&rate.to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
        v.extend_from_slice(&0u32.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        if with_data {
            v.extend_from_slice(b"data");
            v.extend_from_slice(&4u32.to_le_bytes());
            v.extend_from_slice(&[0u8; 4]);
        }
        v
    }

    #[test]
    fn wav_header_validation() {
        assert!(looks_like_pcm_wav(&wav(1, 2, 44_100, true)));
        assert!(looks_like_pcm_wav(&wav(1, 1, 44_100, true)));
        assert!(looks_like_pcm_wav(&wav(3, 2, 48_000, true)));
        assert!(
            !looks_like_pcm_wav(&wav(1, 2, 44_100, false)),
            "no data chunk"
        );
        assert!(!looks_like_pcm_wav(&wav(7, 2, 44_100, true)), "bad format");
        assert!(
            !looks_like_pcm_wav(&wav(1, 0, 44_100, true)),
            "bad channels"
        );
        assert!(!looks_like_pcm_wav(&wav(1, 2, 1, true)), "bad rate");
        assert!(!looks_like_pcm_wav(b"not a wav"));
        assert!(!looks_like_pcm_wav(&[]));
        // Truncated header never panics.
        assert!(!looks_like_pcm_wav(&wav(1, 2, 44_100, true)[..20]));
    }

    #[test]
    fn volume_mixing_respects_mute_and_master() {
        let mut a = AudioState::disabled(0.5, 0.8, 0.6, false);
        assert!(!a.enabled);
        assert!((a.music_volume() - 0.4).abs() < 1e-6);
        assert!((a.sfx_volume() - 0.3).abs() < 1e-6);
        a.muted = true;
        assert_eq!(a.music_volume(), 0.0);
        assert_eq!(a.sfx_volume(), 0.0);
        // Disabled audio ignores every call.
        a.play(Sfx::Click, 1.0);
        a.set_ambient("ambient_singularity");
        a.stop_ambient();
        a.shutdown();
        assert_eq!(ambient_for_palette("gargantua"), "ambient_singularity");
        assert_eq!(ambient_for_palette("quasar"), "ambient_singularity");
        assert_eq!(ambient_for_palette("crimson"), "ambient_nebula");
        assert_eq!(ambient_for_palette("monochrome"), "ambient_nebula");
        assert_eq!(Sfx::ALL.len(), 13);
        let names: std::collections::HashSet<&str> = Sfx::ALL.iter().map(|s| s.name()).collect();
        assert_eq!(names.len(), 13);
    }
}
