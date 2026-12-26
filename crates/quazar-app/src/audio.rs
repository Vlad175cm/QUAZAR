//! Audio engine for QUAZAR: embedded ambient music loops + one-shot SFX.
//!
//! All WAV assets from `assets/audio/` are compiled into the binary. Playback
//! uses `rodio` (cpal backend) on the default output device. If no output
//! device is available (or opening the stream fails/panics) the engine logs a
//! warning, marks itself disabled and the application keeps running silently.
//!
//! Volumes: effective music volume = `master * music` (0 when muted);
//! effective SFX volume = `master * sfx` (per one-shot player, 0 when muted).

use std::io::Cursor;
use std::panic::AssertUnwindSafe;

use log::{info, warn};
use rodio::mixer::Mixer;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};

/// Looping ambient music tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MusicTrack {
    /// Warm Interstellar-like ambience (`ambient_gargantua.wav`).
    Gargantua,
    /// Darker event-horizon ambience (`ambient_event_horizon.wav`).
    EventHorizon,
}

impl MusicTrack {
    pub const ALL: [MusicTrack; 2] = [MusicTrack::Gargantua, MusicTrack::EventHorizon];

    pub fn label(self) -> &'static str {
        match self {
            MusicTrack::Gargantua => "Gargantua",
            MusicTrack::EventHorizon => "Event Horizon",
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            MusicTrack::Gargantua => "ambient_gargantua.wav",
            MusicTrack::EventHorizon => "ambient_event_horizon.wav",
        }
    }

    /// Embedded WAV bytes.
    pub fn bytes(self) -> &'static [u8] {
        match self {
            MusicTrack::Gargantua => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/audio/ambient_gargantua.wav"
            )),
            MusicTrack::EventHorizon => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/audio/ambient_event_horizon.wav"
            )),
        }
    }
}

/// One-shot UI / feedback sound effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sfx {
    /// Subtle click (UI press).
    Click,
    /// Star / item selected.
    Select,
    /// Window / document opened.
    Open,
    /// Document created.
    Create,
    /// Project completion supernova.
    Supernova,
    /// Universe portal activation.
    Portal,
    /// Vault unlocked.
    Unlock,
    /// Action denied / error.
    Deny,
    /// Camera fly-to / panel transition.
    Whoosh,
    /// Soft deadline pulse.
    Pulse,
}

impl Sfx {
    pub const ALL: [Sfx; 10] = [
        Sfx::Click,
        Sfx::Select,
        Sfx::Open,
        Sfx::Create,
        Sfx::Supernova,
        Sfx::Portal,
        Sfx::Unlock,
        Sfx::Deny,
        Sfx::Whoosh,
        Sfx::Pulse,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Sfx::Click => "Click",
            Sfx::Select => "Select",
            Sfx::Open => "Open",
            Sfx::Create => "Create",
            Sfx::Supernova => "Supernova",
            Sfx::Portal => "Portal",
            Sfx::Unlock => "Unlock",
            Sfx::Deny => "Deny",
            Sfx::Whoosh => "Whoosh",
            Sfx::Pulse => "Pulse",
        }
    }

    pub fn file_name(self) -> &'static str {
        match self {
            Sfx::Click => "click.wav",
            Sfx::Select => "select.wav",
            Sfx::Open => "open.wav",
            Sfx::Create => "create.wav",
            Sfx::Supernova => "supernova.wav",
            Sfx::Portal => "portal.wav",
            Sfx::Unlock => "unlock.wav",
            Sfx::Deny => "deny.wav",
            Sfx::Whoosh => "whoosh.wav",
            Sfx::Pulse => "pulse.wav",
        }
    }

    /// Embedded WAV bytes.
    pub fn bytes(self) -> &'static [u8] {
        match self {
            Sfx::Click => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/audio/click.wav"
            )),
            Sfx::Select => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/audio/select.wav"
            )),
            Sfx::Open => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/audio/open.wav"
            )),
            Sfx::Create => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/audio/create.wav"
            )),
            Sfx::Supernova => {
                include_bytes!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/../../assets/audio/supernova.wav"
                ))
            }
            Sfx::Portal => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/audio/portal.wav"
            )),
            Sfx::Unlock => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/audio/unlock.wav"
            )),
            Sfx::Deny => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/audio/deny.wav"
            )),
            Sfx::Whoosh => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/audio/whoosh.wav"
            )),
            Sfx::Pulse => include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../assets/audio/pulse.wav"
            )),
        }
    }
}

/// Handle to the audio system. Never fails to construct: on error it is
/// disabled (`is_enabled() == false`) and all methods become no-ops.
pub struct AudioEngine {
    /// Mixer feeding the output stream (cloned so `&self` methods can add SFX).
    mixer: Option<Mixer>,
    /// Active music player (dropping it stops the track).
    music_player: Option<Player>,
    current_track: Option<MusicTrack>,
    // Field order matters for drop safety: the output stream handle is
    // declared last, so players/mixer are torn down before the device closes.
    // (Kept alive for the lifetime of the engine.)
    _stream: Option<MixerDeviceSink>,
    master: f32,
    music: f32,
    sfx: f32,
    muted: bool,
}

impl AudioEngine {
    /// Open the default output device and build an engine.
    ///
    /// Volumes are linear gains in `0..=1`. Never panics: on failure it logs a
    /// warning and returns a disabled engine.
    pub fn new(master: f32, music: f32, sfx: f32, muted: bool) -> Self {
        let mut engine = Self::disabled();
        engine.master = master.clamp(0.0, 1.0);
        engine.music = music.clamp(0.0, 1.0);
        engine.sfx = sfx.clamp(0.0, 1.0);
        engine.muted = muted;

        // cpal can panic on exotic/broken audio setups; treat that as "no audio".
        let opened =
            std::panic::catch_unwind(AssertUnwindSafe(DeviceSinkBuilder::open_default_sink));
        match opened {
            Ok(Ok(stream)) => {
                let mixer = stream.mixer().clone();
                info!("audio output opened (default device)");
                engine.mixer = Some(mixer);
                engine._stream = Some(stream);
            }
            Ok(Err(err)) => {
                warn!("audio disabled: could not open default output device ({err})");
            }
            Err(_) => {
                warn!("audio disabled: audio backend panicked while opening the default output device");
            }
        }
        engine
    }

    /// An engine with no output device (all calls are no-ops).
    pub fn disabled() -> Self {
        Self {
            mixer: None,
            music_player: None,
            current_track: None,
            _stream: None,
            master: 1.0,
            music: 1.0,
            sfx: 1.0,
            muted: false,
        }
    }

    /// True when an output device is open and sounds can play.
    pub fn is_enabled(&self) -> bool {
        self.mixer.is_some()
    }

    /// Linear volume gains (each clamped to `0..=1`).
    pub fn set_volumes(&mut self, master: f32, music: f32, sfx: f32) {
        self.master = master.clamp(0.0, 1.0);
        self.music = music.clamp(0.0, 1.0);
        self.sfx = sfx.clamp(0.0, 1.0);
        self.apply_music_volume();
    }

    /// Mute / unmute everything. The current music track keeps its position.
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.apply_music_volume();
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn master_volume(&self) -> f32 {
        self.master
    }

    pub fn music_volume(&self) -> f32 {
        self.music
    }

    pub fn sfx_volume(&self) -> f32 {
        self.sfx
    }

    /// Currently playing (or requested) music track.
    pub fn current_track(&self) -> Option<MusicTrack> {
        self.current_track
    }

    fn music_gain(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.master * self.music
        }
    }

    fn sfx_gain(&self) -> f32 {
        if self.muted {
            0.0
        } else {
            self.master * self.sfx
        }
    }

    fn apply_music_volume(&self) {
        if let Some(player) = &self.music_player {
            player.set_volume(self.music_gain());
        }
    }

    /// Start looping `track` indefinitely. Calling it with the track that is
    /// already playing just refreshes the volume. No-op when audio is disabled
    /// (the requested track is still remembered).
    pub fn play_music(&mut self, track: MusicTrack) {
        if self.current_track == Some(track) && self.music_player.is_some() {
            self.apply_music_volume();
            return;
        }
        self.current_track = Some(track);
        let Some(mixer) = self.mixer.as_ref() else {
            return;
        };
        let decoder = match Decoder::new_wav(Cursor::new(track.bytes())) {
            Ok(d) => d,
            Err(err) => {
                warn!("audio: failed to decode {} ({err})", track.file_name());
                return;
            }
        };
        let player = Player::connect_new(mixer);
        player.set_volume(self.music_gain());
        player.append(decoder.repeat_infinite());
        // Assigning drops the previous player, stopping the previous track.
        self.music_player = Some(player);
        info!("music: playing '{}' ({})", track.label(), track.file_name());
    }

    /// Stop the music (the next `play_music` starts the track from the beginning).
    pub fn stop_music(&mut self) {
        self.current_track = None;
        if let Some(player) = self.music_player.take() {
            player.stop();
        }
    }

    /// Play a one-shot sound effect at `master * sfx` volume.
    pub fn sfx(&self, sfx: Sfx) {
        let gain = self.sfx_gain();
        if gain <= 1e-4 {
            return;
        }
        let Some(mixer) = self.mixer.as_ref() else {
            return;
        };
        let decoder = match Decoder::new_wav(Cursor::new(sfx.bytes())) {
            Ok(d) => d,
            Err(err) => {
                warn!("audio: failed to decode {} ({err})", sfx.file_name());
                return;
            }
        };
        let player = Player::connect_new(mixer);
        player.set_volume(gain);
        player.append(decoder);
        // Detach so the sound plays to completion and then cleans itself up.
        player.detach();
    }
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::disabled()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_audio_is_present_and_is_riff_wav() {
        for t in MusicTrack::ALL {
            let b = t.bytes();
            assert!(b.len() > 1_000_000, "{} too small", t.file_name());
            assert_eq!(&b[0..4], b"RIFF", "{} is not RIFF", t.file_name());
            assert_eq!(&b[8..12], b"WAVE", "{} is not WAVE", t.file_name());
        }
        for s in Sfx::ALL {
            let b = s.bytes();
            assert!(b.len() > 1_000, "{} too small", s.file_name());
            assert_eq!(&b[0..4], b"RIFF", "{} is not RIFF", s.file_name());
            assert_eq!(&b[8..12], b"WAVE", "{} is not WAVE", s.file_name());
        }
    }

    #[test]
    fn wav_decoders_accept_embedded_assets() {
        for t in MusicTrack::ALL {
            let dec = Decoder::new_wav(Cursor::new(t.bytes()))
                .unwrap_or_else(|e| panic!("{} failed to decode: {e}", t.file_name()));
            let src = dec.repeat_infinite();
            assert!(src.sample_rate().get() > 0);
            assert!(src.channels().get() > 0);
        }
        for s in Sfx::ALL {
            let dec = Decoder::new_wav(Cursor::new(s.bytes()))
                .unwrap_or_else(|e| panic!("{} failed to decode: {e}", s.file_name()));
            assert!(dec.sample_rate().get() > 0);
        }
    }

    #[test]
    fn disabled_engine_is_safe() {
        let mut e = AudioEngine::disabled();
        assert!(!e.is_enabled());
        e.set_volumes(0.35, 0.8, 0.9);
        e.set_muted(false);
        e.play_music(MusicTrack::Gargantua);
        assert_eq!(e.current_track(), Some(MusicTrack::Gargantua));
        e.sfx(Sfx::Click);
        e.stop_music();
        assert_eq!(e.current_track(), None);
    }
}
