use std::error::Error;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use adw::glib;
use rodio::Source;

use super::balance::{BalanceControl, BalanceSource};
use super::equalizer::{EqualizerControl, EqualizerSource};
use super::fade::{FadeControl, FadeSource};
use super::mono::{MonoControl, MonoSource};
use super::replaygain::{ReplayGainInfo, ReplayGainMode};
use super::state::{
    AudioPlayback, PendingFadeAction, PlaybackController, PlaybackSnapshot, PlaybackState,
    RepeatMode,
};

const TRACK_END_TOLERANCE: Duration = Duration::from_millis(500);

fn create_player(
    output: &rodio::MixerDeviceSink,
    path: &Path,
    paused: bool,
    volume: f32,
    rate: f32,
    equalizer: EqualizerControl,
    balance_control: BalanceControl,
    mono_control: MonoControl,
    fade_control: FadeControl,
    replay_gain_gain: f32,
) -> Result<(rodio::Player, Option<Duration>), Box<dyn Error>> {
    let file = File::open(path)?;
    // Symphonia needs the real file length for reliable backward/random seeking.
    let byte_len = file.metadata()?.len();
    let decoder = match path.extension().and_then(|extension| extension.to_str()) {
        Some(extension)
            if extension.eq_ignore_ascii_case("m4a") || extension.eq_ignore_ascii_case("mp4") =>
        {
            // MP4 needs an explicit container hint and seekable input.
            // Keep this branch as-is: M4A backward seeking is already working.
            let reader = BufReader::new(file);
            rodio::Decoder::builder()
                .with_data(reader)
                .with_byte_len(byte_len)
                .with_seekable(true)
                .with_mime_type("audio/mp4")
                .build()?
        }
        _ => {
            // IMPORTANT: pass File, not BufReader<File>.
            // Rodio's TryFrom<File> sets byte_len and seekable=true automatically.
            rodio::Decoder::try_from(file)?
        }
    };
    let duration = decoder.total_duration();

    let player = rodio::Player::connect_new(output.mixer());
    player.append(FadeSource::new(
        MonoSource::new(
            BalanceSource::new(EqualizerSource::new(decoder, equalizer), balance_control),
            mono_control,
        ),
        fade_control,
    ));
    player.set_volume(volume * replay_gain_gain);
    player.set_speed(rate);
    if paused {
        player.pause();
    }

    Ok((player, duration))
}

fn start_playback(
    path: &Path,
    paused: bool,
    volume: f32,
    rate: f32,
    equalizer: EqualizerControl,
    balance_control: BalanceControl,
    mono_control: MonoControl,
    fade_control: FadeControl,
    replay_gain_gain: f32,
) -> Result<AudioPlayback, Box<dyn Error>> {
    let output = rodio::DeviceSinkBuilder::open_default_sink()?;
    let (player, duration) = create_player(
        &output,
        path,
        paused,
        volume,
        rate,
        equalizer,
        balance_control,
        mono_control,
        fade_control,
        replay_gain_gain,
    )?;
    Ok(AudioPlayback {
        player,
        output,
        duration,
    })
}

fn restart_current_track(state: &mut PlaybackState, paused: bool) -> Result<(), Box<dyn Error>> {
    let Some(path) = state.current_path.clone() else {
        return Ok(());
    };
    let volume = state.volume;
    let rate = state.rate;
    let equalizer = state.equalizer.clone();
    let balance_control = state.balance_control.clone();
    let mono_control = state.mono_control.clone();
    let fade_control = state.fade_control.clone();
    let replay_gain_gain = state
        .replay_gain_info
        .gain_linear(state.replay_gain_mode, state.replay_gain_prevent_clipping);

    if let Some(playback) = state.playback.as_mut() {
        let (player, duration) = create_player(
            &playback.output,
            &path,
            paused,
            volume,
            rate,
            equalizer.clone(),
            balance_control.clone(),
            mono_control.clone(),
            fade_control.clone(),
            replay_gain_gain,
        )?;
        playback.player = player;
        playback.duration = duration;
    } else {
        state.playback = Some(start_playback(
            &path,
            paused,
            volume,
            rate,
            equalizer,
            balance_control,
            mono_control,
            fade_control,
            replay_gain_gain,
        )?);
    }

    state.paused = paused;
    state.stopped = false;
    state.finished_reported = false;
    state.finished_event_pending = false;
    Ok(())
}

fn seek_to_position(state: &mut PlaybackState, position: Duration) {
    let Some(duration) = state
        .playback
        .as_ref()
        .and_then(|playback| playback.duration)
    else {
        return;
    };
    let target = position.min(duration);

    // For an exact seek to 00:00, recreate the current source instead of
    // relying on the decoder's exact-zero seek behavior. Keep the selected
    // track and preserve Playing/Paused/Stopped state.
    if target.is_zero() {
        let already_at_start = state.playback.as_ref().is_some_and(|playback| {
            !playback.player.empty() && playback.player.get_pos().is_zero()
        });

        if !already_at_start {
            let was_stopped = state.stopped;
            let was_paused = state.paused || was_stopped;
            if let Err(error) = restart_current_track(state, was_paused) {
                eprintln!(
                    "Quiet Player: could not restart track at beginning after seeking: {error}"
                );
                return;
            }
            state.stopped = was_stopped;
        }

        return;
    }

    let player_is_empty = state
        .playback
        .as_ref()
        .map(|playback| playback.player.empty())
        .unwrap_or(true);

    if player_is_empty {
        let was_paused = state.paused;
        if let Err(error) = restart_current_track(state, was_paused) {
            eprintln!("Quiet Player: could not restart track before seeking: {error}");
            return;
        }
    }

    if let Some(playback) = state.playback.as_ref() {
        if let Err(error) = playback.player.try_seek(target) {
            eprintln!("Quiet Player: seeking failed: {error}");
        }
    }
}

fn update_replay_gain_volume(state: &PlaybackState) {
    let replay_gain_gain = state
        .replay_gain_info
        .gain_linear(state.replay_gain_mode, state.replay_gain_prevent_clipping);
    if let Some(playback) = state.playback.as_ref() {
        playback.player.set_volume(state.volume * replay_gain_gain);
    }
}

impl PlaybackController {
    /// Replace the current track using the ReplayGain metadata read from the file.
    pub fn open_track_with_replay_gain(
        &self,
        path: &Path,
        replay_gain_info: ReplayGainInfo,
    ) -> Result<(), Box<dyn Error>> {
        self.open_track_with_paused(path, false, replay_gain_info)
    }

    /// Restore a saved track at its previous position, always paused.
    pub fn restore_track_with_replay_gain(
        &self,
        path: &Path,
        position: Duration,
        replay_gain_info: ReplayGainInfo,
    ) -> Result<(), Box<dyn Error>> {
        self.open_track_with_paused(path, true, replay_gain_info)?;
        let mut state = self.state.borrow_mut();
        seek_to_position(&mut state, position);
        state.paused = true;
        Ok(())
    }

    /// Restore persisted playback modes without triggering UI callbacks.
    pub fn restore_modes(&self, shuffle_enabled: bool, repeat_mode: RepeatMode) {
        let mut state = self.state.borrow_mut();
        state.shuffle_enabled = shuffle_enabled;
        state.repeat_mode = repeat_mode;
    }

    /// Restore the persisted EQ curve and preamp before the first source is opened.
    pub fn restore_equalizer(&self, enabled: bool, gains_db: [f32; 10], preamp_db: f32) {
        self.state
            .borrow()
            .equalizer
            .set_settings(enabled, gains_db, preamp_db);
    }

    pub fn set_mono_enabled(&self, enabled: bool) {
        self.state.borrow().mono_control.set_enabled(enabled);
    }

    pub fn set_balance_percent(&self, percent: i32) {
        self.state.borrow().balance_control.set_percent(percent);
    }

    pub fn restore_replay_gain(&self, mode: ReplayGainMode, prevent_clipping: bool) {
        let mut state = self.state.borrow_mut();
        state.replay_gain_mode = mode;
        state.replay_gain_prevent_clipping = prevent_clipping;
        update_replay_gain_volume(&state);
    }

    pub fn set_replay_gain_mode(&self, mode: ReplayGainMode) {
        let mut state = self.state.borrow_mut();
        state.replay_gain_mode = mode;
        update_replay_gain_volume(&state);
    }

    pub fn set_replay_gain_prevent_clipping(&self, enabled: bool) {
        let mut state = self.state.borrow_mut();
        state.replay_gain_prevent_clipping = enabled;
        update_replay_gain_volume(&state);
    }

    pub fn set_equalizer_enabled(&self, enabled: bool) {
        self.state.borrow().equalizer.set_enabled(enabled);
    }

    pub fn set_equalizer_gains_db(&self, gains_db: [f32; 10]) {
        self.state.borrow().equalizer.set_gains_db(gains_db);
    }

    pub fn set_equalizer_preamp_db(&self, preamp_db: f32) {
        self.state.borrow().equalizer.set_preamp_db(preamp_db);
    }

    fn open_track_with_paused(
        &self,
        path: &Path,
        paused: bool,
        replay_gain_info: ReplayGainInfo,
    ) -> Result<(), Box<dyn Error>> {
        let (
            volume,
            rate,
            equalizer,
            balance_control,
            mono_control,
            fade_control,
            replay_gain_gain,
        ) = {
            let mut state = self.state.borrow_mut();
            state.pending_fade_action = None;
            state.fade_transition_id = state.fade_transition_id.wrapping_add(1);
            let initial_fade_gain = if paused && state.fade_pause_resume_enabled {
                0.0
            } else {
                1.0
            };
            state.fade_control.set_immediate(initial_fade_gain);
            state.replay_gain_info = replay_gain_info;
            let replay_gain_gain = state
                .replay_gain_info
                .gain_linear(state.replay_gain_mode, state.replay_gain_prevent_clipping);
            (
                state.volume,
                state.rate,
                state.equalizer.clone(),
                state.balance_control.clone(),
                state.mono_control.clone(),
                state.fade_control.clone(),
                replay_gain_gain,
            )
        };
        {
            let mut state = self.state.borrow_mut();
            state.playback = None;
            state.current_path = Some(path.to_path_buf());
            state.paused = paused;
            state.stopped = false;
            state.finished_reported = false;
            state.finished_event_pending = false;
        }

        match start_playback(
            path,
            paused,
            volume,
            rate,
            equalizer,
            balance_control,
            mono_control,
            fade_control,
            replay_gain_gain,
        ) {
            Ok(playback) => {
                self.state.borrow_mut().playback = Some(playback);
                Ok(())
            }
            Err(error) => {
                let mut state = self.state.borrow_mut();
                state.current_path = None;
                state.paused = false;
                state.stopped = false;
                Err(error)
            }
        }
    }

    /// Start or resume the current track. Rewinds a completed track before playing.

    /// Pause the current track without toggling an already paused player.
    pub fn pause(&self) {
        let mut state = self.state.borrow_mut();
        if state.current_path.is_none() || state.paused || state.stopped {
            return;
        }
        let should_pause = state
            .playback
            .as_ref()
            .is_some_and(|playback| !playback.player.empty());
        if should_pause {
            state
                .fade_control
                .set_immediate(if state.fade_pause_resume_enabled {
                    0.0
                } else {
                    1.0
                });
            if let Some(playback) = state.playback.as_ref() {
                playback.player.pause();
            }
            state.paused = true;
        }
    }

    /// Stop playback but retain the selected track so a later Play starts it again.
    pub fn stop_for_mpris(&self) {
        let mut state = self.state.borrow_mut();
        state.pending_fade_action = None;
        state.fade_transition_id = state.fade_transition_id.wrapping_add(1);
        state.fade_control.set_immediate(1.0);
        if state.current_path.is_none() {
            return;
        }
        if let Err(error) = restart_current_track(&mut state, true) {
            eprintln!("Quiet Player: could not stop playback cleanly: {error}");
            if let Some(playback) = state.playback.as_ref() {
                playback.player.pause();
            }
        }
        state.paused = true;
        state.stopped = true;
    }

    pub fn set_fade_pause_resume_enabled(&self, enabled: bool) {
        let mut state = self.state.borrow_mut();
        state.fade_pause_resume_enabled = enabled;
        if state.paused {
            state
                .fade_control
                .set_immediate(if enabled { 0.0 } else { 1.0 });
        }
    }

    pub fn set_fade_seek_enabled(&self, enabled: bool) {
        let mut state = self.state.borrow_mut();
        state.fade_seek_enabled = enabled;
        if !enabled {
            if let Some(PendingFadeAction::Seek(target)) = state.pending_fade_action {
                state.pending_fade_action = None;
                state.fade_transition_id = state.fade_transition_id.wrapping_add(1);
                seek_to_position(&mut state, target);
                state.fade_control.set_immediate(1.0);
            }
        }
    }

    fn schedule_fade_completion(controller: &Rc<Self>, token: u64, delay: Duration) {
        let weak = Rc::downgrade(controller);
        glib::timeout_add_local_once(delay, move || {
            if let Some(controller) = weak.upgrade() {
                controller.complete_fade_transition(token);
            }
        });
    }

    fn complete_fade_transition(self: &Rc<Self>, token: u64) {
        let retry = {
            let mut state = self.state.borrow_mut();
            if state.fade_transition_id != token || state.pending_fade_action.is_none() {
                return;
            }
            let source_empty = state
                .playback
                .as_ref()
                .map(|playback| playback.player.empty())
                .unwrap_or(true);
            if state.fade_control.is_fading() && !source_empty {
                true
            } else {
                if source_empty {
                    state.fade_control.set_immediate(0.0);
                }
                match state.pending_fade_action.take() {
                    Some(PendingFadeAction::Pause) => {
                        if let Some(playback) = state.playback.as_ref() {
                            playback.player.pause();
                        }
                        state.paused = true;
                    }
                    Some(PendingFadeAction::Seek(target)) => {
                        seek_to_position(&mut state, target);
                        if !state.paused && !state.stopped {
                            state.fade_control.fade_to(1.0, Duration::from_millis(120));
                        } else {
                            state.fade_control.set_immediate(1.0);
                        }
                    }
                    None => {}
                }
                false
            }
        };
        if retry {
            Self::schedule_fade_completion(self, token, Duration::from_millis(10));
        }
    }

    pub fn toggle_play_pause_with_fade(self: &Rc<Self>) {
        let pending_pause = matches!(
            self.state.borrow().pending_fade_action,
            Some(PendingFadeAction::Pause)
        );
        if pending_pause {
            let mut state = self.state.borrow_mut();
            state.pending_fade_action = None;
            state.fade_transition_id = state.fade_transition_id.wrapping_add(1);
            state.fade_control.fade_to(1.0, Duration::from_millis(200));
            return;
        }
        if self.snapshot().is_playing {
            self.pause_with_fade();
        } else {
            self.play_with_fade();
        }
    }

    pub fn play_with_fade(self: &Rc<Self>) {
        let mut state = self.state.borrow_mut();
        if state.current_path.is_none() {
            return;
        }
        if matches!(state.pending_fade_action, Some(PendingFadeAction::Pause)) {
            state.pending_fade_action = None;
            state.fade_transition_id = state.fade_transition_id.wrapping_add(1);
            state.fade_control.fade_to(1.0, Duration::from_millis(200));
            return;
        }
        if matches!(state.pending_fade_action, Some(PendingFadeAction::Seek(_))) {
            return;
        }

        let needs_restart = state.stopped
            || state
                .playback
                .as_ref()
                .map(|playback| playback.player.empty())
                .unwrap_or(true);
        let fade_enabled = state.fade_pause_resume_enabled;
        if needs_restart {
            state
                .fade_control
                .set_immediate(if fade_enabled { 0.0 } else { 1.0 });
            if let Err(error) = restart_current_track(&mut state, false) {
                eprintln!("Quiet Player: could not restart track for smooth resume: {error}");
                state.fade_control.set_immediate(1.0);
                return;
            }
            if fade_enabled {
                state.fade_control.fade_to(1.0, Duration::from_millis(200));
            }
            return;
        }

        if state.paused {
            if let Some(playback) = state.playback.as_ref() {
                playback.player.play();
            }
            state.paused = false;
            state.stopped = false;
            if fade_enabled {
                state.fade_control.fade_to(1.0, Duration::from_millis(200));
            } else {
                state.fade_control.set_immediate(1.0);
            }
        }
    }

    pub fn pause_with_fade(self: &Rc<Self>) {
        let token = {
            let mut state = self.state.borrow_mut();
            if state.current_path.is_none() || state.paused || state.stopped {
                return;
            }
            if !state.fade_pause_resume_enabled {
                state.pending_fade_action = None;
                state.fade_transition_id = state.fade_transition_id.wrapping_add(1);
                state.fade_control.set_immediate(1.0);
                if let Some(playback) = state.playback.as_ref() {
                    playback.player.pause();
                }
                state.paused = true;
                return;
            }
            state.fade_transition_id = state.fade_transition_id.wrapping_add(1);
            state.pending_fade_action = Some(PendingFadeAction::Pause);
            state.fade_control.fade_to(0.0, Duration::from_millis(200));
            state.fade_transition_id
        };
        Self::schedule_fade_completion(self, token, Duration::from_millis(215));
    }

    pub fn seek_fraction_with_fade(self: &Rc<Self>, fraction: f64) {
        let duration = self
            .state
            .borrow()
            .playback
            .as_ref()
            .and_then(|playback| playback.duration);
        let Some(duration) = duration else {
            return;
        };
        let fraction = fraction.clamp(0.0, 1.0);
        self.seek_to_with_fade(Duration::from_secs_f64(duration.as_secs_f64() * fraction));
    }

    pub fn seek_relative_with_fade(self: &Rc<Self>, seconds: i64) {
        let target = {
            let state = self.state.borrow();
            let Some(playback) = state.playback.as_ref() else {
                return;
            };
            let Some(duration) = playback.duration else {
                return;
            };
            let current = match state.pending_fade_action {
                Some(PendingFadeAction::Seek(target)) => target,
                _ => playback.player.get_pos(),
            };
            if seconds >= 0 {
                current
                    .saturating_add(Duration::from_secs(seconds as u64))
                    .min(duration)
            } else {
                current.saturating_sub(Duration::from_secs(seconds.unsigned_abs()))
            }
        };
        self.seek_to_with_fade(target);
    }

    pub fn seek_to_with_fade(self: &Rc<Self>, position: Duration) {
        let token = {
            let mut state = self.state.borrow_mut();
            let Some(duration) = state
                .playback
                .as_ref()
                .and_then(|playback| playback.duration)
            else {
                return;
            };
            let target = position.min(duration);
            if !state.fade_seek_enabled || state.paused || state.stopped {
                let preserve_paused_envelope =
                    (state.paused || state.stopped) && state.fade_pause_resume_enabled;
                state.pending_fade_action = None;
                state.fade_transition_id = state.fade_transition_id.wrapping_add(1);
                seek_to_position(&mut state, target);
                if !preserve_paused_envelope {
                    state.fade_control.set_immediate(1.0);
                }
                return;
            }
            state.fade_transition_id = state.fade_transition_id.wrapping_add(1);
            state.pending_fade_action = Some(PendingFadeAction::Seek(target));
            state.fade_control.fade_to(0.0, Duration::from_millis(120));
            state.fade_transition_id
        };
        // Repeated wheel/keyboard steps replace the target and restart this one-shot
        // deadline. Playback stays muted during the burst and fades back in once.
        Self::schedule_fade_completion(self, token, Duration::from_millis(135));
    }

    pub fn set_shuffle_enabled(&self, enabled: bool) {
        self.state.borrow_mut().shuffle_enabled = enabled;
    }

    pub fn set_repeat_mode(&self, mode: RepeatMode) {
        self.state.borrow_mut().repeat_mode = mode;
    }

    pub fn set_volume(&self, volume: f32) {
        let mut state = self.state.borrow_mut();
        state.volume = volume.clamp(0.0, 1.0);
        update_replay_gain_volume(&state);
    }

    pub fn set_rate(&self, rate: f32) {
        let rate = rate.clamp(0.5, 2.0);
        let mut state = self.state.borrow_mut();
        state.rate = rate;
        if let Some(playback) = state.playback.as_ref() {
            playback.player.set_speed(rate);
        }
    }

    /// Seek to an absolute position supplied by an MPRIS client.
    pub fn seek_to(&self, position: Duration) {
        seek_to_position(&mut self.state.borrow_mut(), position);
    }

    /// Positive microseconds seek forward; negative values seek backward.
    pub fn seek_relative_micros(&self, offset_micros: i64) {
        let mut state = self.state.borrow_mut();
        let Some(playback) = state.playback.as_ref() else {
            return;
        };
        let Some(duration) = playback.duration else {
            return;
        };
        let current = playback.player.get_pos();
        let target = if offset_micros >= 0 {
            current
                .saturating_add(Duration::from_micros(offset_micros as u64))
                .min(duration)
        } else {
            current.saturating_sub(Duration::from_micros(offset_micros.unsigned_abs()))
        };
        seek_to_position(&mut state, target);
    }

    pub fn previous(&self) {
        let mut state = self.state.borrow_mut();
        state.pending_fade_action = None;
        state.fade_transition_id = state.fade_transition_id.wrapping_add(1);
        if !state.paused && !state.stopped {
            state.fade_control.set_immediate(1.0);
        }
        if state.current_path.is_none() {
            return;
        }
        let was_paused = state.paused;
        if let Err(error) = restart_current_track(&mut state, was_paused) {
            eprintln!("Quiet Player: could not restart track: {error}");
        }
    }

    pub fn toggle_shuffle(&self) {
        let mut state = self.state.borrow_mut();
        state.shuffle_enabled = !state.shuffle_enabled;
    }

    pub fn toggle_repeat(&self) {
        let mut state = self.state.borrow_mut();
        state.repeat_mode = state.repeat_mode.next();
    }

    /// Positive seconds seek forward; negative seconds seek backward.

    /// Called by the UI timer. Distinguishes a real end from a source that
    /// became empty before its last reported playback position reached the end.
    pub fn tick(&self) -> PlaybackSnapshot {
        {
            let mut state = self.state.borrow_mut();
            let playback_status = state.playback.as_ref().map(|playback| {
                (
                    playback.player.empty(),
                    playback.player.get_pos(),
                    playback.duration,
                )
            });

            if state.pending_fade_action.is_none() {
                if let Some((true, position, duration)) = playback_status {
                    if !state.paused && !state.stopped {
                        let reached_end = duration
                            .map(|duration| {
                                position >= duration.saturating_sub(TRACK_END_TOLERANCE)
                            })
                            .unwrap_or(true);

                        if reached_end {
                            if !state.finished_reported {
                                if state.repeat_mode == RepeatMode::One {
                                    if let Err(error) = restart_current_track(&mut state, false) {
                                        eprintln!("Quiet Player: repeat failed: {error}");
                                        state.repeat_mode = RepeatMode::Off;
                                        state.paused = true;
                                        state.finished_reported = true;
                                    }
                                } else {
                                    // Report completion once. Keep it pending until the UI has a scanned queue.
                                    state.finished_reported = true;
                                    state.finished_event_pending = true;
                                }
                            }
                        } else {
                            // A seek can leave the source queue empty on some decoder paths.
                            // Restore the same track at its last known position instead of
                            // interpreting that state as natural completion and advancing the queue.
                            let target = duration
                                .map(|duration| position.min(duration))
                                .unwrap_or(position);
                            if let Err(error) = restart_current_track(&mut state, false) {
                                eprintln!(
                                "Quiet Player: recovery after premature source exhaustion failed: {error}"
                            );
                                state.paused = true;
                            } else if !target.is_zero() {
                                if let Some(playback) = state.playback.as_ref() {
                                    if let Err(error) = playback.player.try_seek(target) {
                                        eprintln!(
                                        "Quiet Player: could not restore position after recovery: {error}"
                                    );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        self.snapshot()
    }

    /// Consume the completed track path once. The completion latch stays set until
    /// another track is opened, preventing repeated advances while the player is empty.
    pub fn take_finished_track(&self) -> Option<PathBuf> {
        let mut state = self.state.borrow_mut();
        if !state.finished_event_pending {
            return None;
        }
        state.finished_event_pending = false;
        state.current_path.clone()
    }

    pub fn current_path(&self) -> Option<PathBuf> {
        self.state.borrow().current_path.clone()
    }

    pub fn stop(&self) {
        let mut state = self.state.borrow_mut();
        state.pending_fade_action = None;
        state.fade_transition_id = state.fade_transition_id.wrapping_add(1);
        state.fade_control.set_immediate(1.0);
        state.playback = None;
        state.current_path = None;
        state.paused = false;
        state.stopped = false;
        state.finished_reported = false;
        state.finished_event_pending = false;
    }

    pub fn snapshot(&self) -> PlaybackSnapshot {
        let state = self.state.borrow();
        let has_track = state.current_path.is_some() && state.playback.is_some();
        let (position, duration, playing) = if let Some(playback) = state.playback.as_ref() {
            let empty = playback.player.empty();
            let reported_position = playback.player.get_pos();
            let position = match playback.duration {
                Some(duration)
                    if empty
                        && reported_position >= duration.saturating_sub(TRACK_END_TOLERANCE) =>
                {
                    duration
                }
                Some(duration) => reported_position.min(duration),
                None => reported_position,
            };
            (position, playback.duration, !state.paused && !empty)
        } else {
            (Duration::ZERO, None, false)
        };
        let progress_fraction = duration
            .map(|duration| {
                if duration.is_zero() {
                    0.0
                } else {
                    (position.as_secs_f64() / duration.as_secs_f64()).clamp(0.0, 1.0)
                }
            })
            .unwrap_or(0.0);

        PlaybackSnapshot {
            has_track,
            is_playing: playing,
            is_paused: has_track && state.paused && !state.stopped,
            is_stopped: has_track && state.stopped,
            shuffle_enabled: state.shuffle_enabled,
            repeat_mode: state.repeat_mode,
            position,
            duration,
            progress_fraction,
            volume: state.volume,
            rate: state.rate,
        }
    }
}
