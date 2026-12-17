use std::error::Error;
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rodio::Source;

use super::state::{
    AudioPlayback, PlaybackController, PlaybackSnapshot, PlaybackState, RepeatMode,
};

fn create_player(
    output: &rodio::MixerDeviceSink,
    path: &Path,
    paused: bool,
    volume: f32,
    rate: f32,
) -> Result<(rodio::Player, Option<Duration>), Box<dyn Error>> {
    let file = File::open(path)?;
    // Both branches use BufReader<File>, so their Decoder types match.
    // M4A/MP4 gets an explicit container hint; other formats keep auto-detection.
    let reader = BufReader::new(file);
    let decoder = match path.extension().and_then(|extension| extension.to_str()) {
        Some(extension)
            if extension.eq_ignore_ascii_case("m4a") || extension.eq_ignore_ascii_case("mp4") =>
        {
            rodio::Decoder::new_mp4(reader)?
        }
        _ => rodio::Decoder::try_from(reader)?,
    };
    let duration = decoder.total_duration();

    let player = rodio::Player::connect_new(output.mixer());
    player.append(decoder);
    player.set_volume(volume);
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
) -> Result<AudioPlayback, Box<dyn Error>> {
    let output = rodio::DeviceSinkBuilder::open_default_sink()?;
    let (player, duration) = create_player(&output, path, paused, volume, rate)?;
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

    if let Some(playback) = state.playback.as_mut() {
        let (player, duration) = create_player(&playback.output, &path, paused, volume, rate)?;
        playback.player = player;
        playback.duration = duration;
    } else {
        state.playback = Some(start_playback(&path, paused, volume, rate)?);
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

impl PlaybackController {
    /// Replace the current track. A failed open leaves the controller without a track.
    pub fn open_track(&self, path: &Path) -> Result<(), Box<dyn Error>> {
        self.open_track_with_paused(path, false)
    }

    /// Restore a saved track at its previous position, always paused.
    pub fn restore_track(&self, path: &Path, position: Duration) -> Result<(), Box<dyn Error>> {
        self.open_track_with_paused(path, true)?;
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

    fn open_track_with_paused(&self, path: &Path, paused: bool) -> Result<(), Box<dyn Error>> {
        let (volume, rate) = {
            let state = self.state.borrow();
            (state.volume, state.rate)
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

        match start_playback(path, paused, volume, rate) {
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

    pub fn toggle_play_pause(&self) {
        let mut state = self.state.borrow_mut();
        if state.current_path.is_none() {
            return;
        }

        if state.stopped {
            let needs_restart = state
                .playback
                .as_ref()
                .map(|playback| playback.player.empty())
                .unwrap_or(true);
            if needs_restart {
                if let Err(error) = restart_current_track(&mut state, false) {
                    eprintln!("Quiet Player: could not resume stopped track: {error}");
                }
            } else {
                if let Some(playback) = state.playback.as_ref() {
                    playback.player.play();
                }
                state.paused = false;
                state.stopped = false;
            }
            return;
        }

        let needs_restart = state
            .playback
            .as_ref()
            .map(|playback| playback.player.empty())
            .unwrap_or(true);

        if needs_restart {
            if let Err(error) = restart_current_track(&mut state, false) {
                eprintln!("Quiet Player: could not restart track: {error}");
            }
            return;
        }

        if let Some(playback) = state.playback.as_ref() {
            if state.paused {
                playback.player.play();
            } else {
                playback.player.pause();
            }
            state.paused = !state.paused;
        }
    }

    /// Start or resume the current track. Rewinds a completed track before playing.
    pub fn play(&self) {
        let mut state = self.state.borrow_mut();
        if state.current_path.is_none() {
            return;
        }

        if state.stopped {
            let needs_restart = state
                .playback
                .as_ref()
                .map(|playback| playback.player.empty())
                .unwrap_or(true);
            if needs_restart {
                if let Err(error) = restart_current_track(&mut state, false) {
                    eprintln!("Quiet Player: could not resume stopped track: {error}");
                }
            } else {
                if let Some(playback) = state.playback.as_ref() {
                    playback.player.play();
                }
                state.paused = false;
                state.stopped = false;
            }
            return;
        }

        let needs_restart = state
            .playback
            .as_ref()
            .map(|playback| playback.player.empty())
            .unwrap_or(true);
        if needs_restart {
            if let Err(error) = restart_current_track(&mut state, false) {
                eprintln!("Quiet Player: could not start playback: {error}");
            }
            return;
        }

        if state.paused {
            if let Some(playback) = state.playback.as_ref() {
                playback.player.play();
            }
            state.paused = false;
            state.stopped = false;
        }
    }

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
            if let Some(playback) = state.playback.as_ref() {
                playback.player.pause();
            }
            state.paused = true;
        }
    }

    /// Stop playback but retain the selected track so a later Play starts it again.
    pub fn stop_for_mpris(&self) {
        let mut state = self.state.borrow_mut();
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

    pub fn set_shuffle_enabled(&self, enabled: bool) {
        self.state.borrow_mut().shuffle_enabled = enabled;
    }

    pub fn set_repeat_mode(&self, mode: RepeatMode) {
        self.state.borrow_mut().repeat_mode = mode;
    }

    pub fn set_volume(&self, volume: f32) {
        let volume = volume.clamp(0.0, 1.0);
        let mut state = self.state.borrow_mut();
        state.volume = volume;
        if let Some(playback) = state.playback.as_ref() {
            playback.player.set_volume(volume);
        }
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
        let current = if playback.player.empty() {
            duration
        } else {
            playback.player.get_pos()
        };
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

    pub fn seek_fraction(&self, fraction: f64) {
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
        let target = Duration::from_secs_f64(duration.as_secs_f64() * fraction);
        seek_to_position(&mut self.state.borrow_mut(), target);
    }

    /// Positive seconds seek forward; negative seconds seek backward.
    pub fn seek_relative(&self, seconds: i64) {
        let mut state = self.state.borrow_mut();
        let Some(playback) = state.playback.as_ref() else {
            return;
        };
        let Some(duration) = playback.duration else {
            return;
        };
        let current = if playback.player.empty() {
            duration
        } else {
            playback.player.get_pos()
        };
        let target = if seconds >= 0 {
            current
                .saturating_add(Duration::from_secs(seconds as u64))
                .min(duration)
        } else {
            current.saturating_sub(Duration::from_secs(seconds.unsigned_abs()))
        };
        seek_to_position(&mut state, target);
    }

    /// Called by the UI timer. Detects a completed track and handles Repeat One.
    /// Repeat All is advanced by the application using the current library order.
    pub fn tick(&self) -> PlaybackSnapshot {
        {
            let mut state = self.state.borrow_mut();
            let track_finished = !state.paused
                && state
                    .playback
                    .as_ref()
                    .map(|playback| playback.player.empty())
                    .unwrap_or(false);

            if track_finished && !state.finished_reported {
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
            let position = if empty {
                playback
                    .duration
                    .unwrap_or_else(|| playback.player.get_pos())
            } else {
                playback.player.get_pos()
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
