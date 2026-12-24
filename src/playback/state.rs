use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use super::balance::BalanceControl;
use super::equalizer::EqualizerControl;
use super::fade::FadeControl;
use super::mono::MonoControl;
use super::replaygain::{ReplayGainInfo, ReplayGainMode};

pub const ICON_SHUFFLE: &str = "media-playlist-shuffle-symbolic";
pub const ICON_PREVIOUS: &str = "media-skip-backward-symbolic";
pub const ICON_PLAY: &str = "media-playback-start-symbolic";
pub const ICON_PAUSE: &str = "media-playback-pause-symbolic";
pub const ICON_NEXT: &str = "media-skip-forward-symbolic";
pub const ICON_REPEAT_OFF: &str = "media-playlist-no-repeat-symbolic";
pub const ICON_REPEAT_ALL: &str = "media-playlist-repeat-symbolic";
pub const ICON_REPEAT_ONE: &str = "media-playlist-repeat-one-symbolic";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    pub fn icon_name(self) -> &'static str {
        match self {
            Self::Off => ICON_REPEAT_OFF,
            Self::All => ICON_REPEAT_ALL,
            Self::One => ICON_REPEAT_ONE,
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            Self::Off => "Повтор вимкнено",
            Self::All => "Повтор плейлиста",
            Self::One => "Повтор одного треку",
        }
    }
}

pub(crate) struct AudioPlayback {
    pub(crate) player: rodio::Player,
    pub(crate) output: rodio::MixerDeviceSink,
    pub(crate) duration: Option<Duration>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum PendingFadeAction {
    Pause,
    Seek(Duration),
}

pub(crate) struct PlaybackState {
    pub(crate) playback: Option<AudioPlayback>,
    pub(crate) current_path: Option<PathBuf>,
    pub(crate) paused: bool,
    pub(crate) stopped: bool,
    pub(crate) shuffle_enabled: bool,
    pub(crate) repeat_mode: RepeatMode,
    pub(crate) volume: f32,
    pub(crate) rate: f32,
    pub(crate) equalizer: EqualizerControl,
    pub(crate) balance_control: BalanceControl,
    pub(crate) mono_control: MonoControl,
    pub(crate) replay_gain_mode: ReplayGainMode,
    pub(crate) replay_gain_prevent_clipping: bool,
    pub(crate) replay_gain_info: ReplayGainInfo,
    pub(crate) fade_control: FadeControl,
    pub(crate) fade_pause_resume_enabled: bool,
    pub(crate) fade_seek_enabled: bool,
    pub(crate) pending_fade_action: Option<PendingFadeAction>,
    pub(crate) fade_transition_id: u64,
    pub(crate) finished_reported: bool,
    pub(crate) finished_event_pending: bool,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            playback: None,
            current_path: None,
            paused: false,
            stopped: false,
            shuffle_enabled: false,
            repeat_mode: RepeatMode::Off,
            volume: 1.0,
            rate: 1.0,
            equalizer: EqualizerControl::default(),
            balance_control: BalanceControl::default(),
            mono_control: MonoControl::default(),
            replay_gain_mode: ReplayGainMode::Off,
            replay_gain_prevent_clipping: true,
            replay_gain_info: ReplayGainInfo::default(),
            fade_control: FadeControl::default(),
            fade_pause_resume_enabled: true,
            fade_seek_enabled: true,
            pending_fade_action: None,
            fade_transition_id: 0,
            finished_reported: false,
            finished_event_pending: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaybackSnapshot {
    pub has_track: bool,
    pub is_playing: bool,
    pub is_paused: bool,
    pub is_stopped: bool,
    pub shuffle_enabled: bool,
    pub repeat_mode: RepeatMode,
    pub volume: f32,
    pub rate: f32,
    pub position: Duration,
    pub duration: Option<Duration>,
    pub progress_fraction: f64,
}

pub struct PlaybackController {
    pub(crate) state: RefCell<PlaybackState>,
}

impl Default for PlaybackController {
    fn default() -> Self {
        Self {
            state: RefCell::new(PlaybackState::default()),
        }
    }
}
