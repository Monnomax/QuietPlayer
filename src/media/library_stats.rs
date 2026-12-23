use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::media::library::TrackInfo;

const INITIAL_LIBRARY_AGE_DAYS: u64 = 101;
const MAX_NATURAL_POSITION_DELTA: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TrackStats {
    pub play_count: u64,
    pub added_at_unix: u64,
}

struct StoreState {
    records: HashMap<PathBuf, TrackStats>,
    initialized: bool,
}

/// Persistent statistics are deliberately separate from audio metadata tags.
pub struct LibraryStatsStore {
    state: Mutex<StoreState>,
    file: PathBuf,
}

impl LibraryStatsStore {
    pub fn load() -> Self {
        let file = stats_file();
        let exists = file.is_file();
        let records = fs::read_to_string(&file)
            .ok()
            .map(|contents| {
                contents
                    .lines()
                    .filter(|line| !line.is_empty() && !line.starts_with('#'))
                    .filter_map(parse_record)
                    .collect()
            })
            .unwrap_or_default();
        Self {
            state: Mutex::new(StoreState {
                records,
                initialized: exists,
            }),
            file,
        }
    }

    /// Assign a first-seen date to new library paths and persist it.
    /// Existing libraries on their first run receive a baseline older than the
    /// largest built-in window because their historical import date is unknown.
    pub fn ensure_tracks(&self, tracks: &[TrackInfo]) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if tracks.is_empty() {
            if !state.initialized {
                state.initialized = true;
                if let Err(error) = save_records(&self.file, &state.records) {
                    eprintln!(
                        "Quiet Player: не вдалося ініціалізувати статистику фонотеки: {error}"
                    );
                }
            }
            return;
        }
        let now = now_unix();
        let first_index = !state.initialized;
        let added_at = if first_index {
            now.saturating_sub(INITIAL_LIBRARY_AGE_DAYS * 86_400)
        } else {
            now
        };
        let mut changed = first_index;
        for track in tracks {
            if !state.records.contains_key(&track.path) {
                state.records.insert(
                    track.path.clone(),
                    TrackStats {
                        play_count: 0,
                        added_at_unix: added_at,
                    },
                );
                changed = true;
            }
        }
        state.initialized = true;
        if changed {
            if let Err(error) = save_records(&self.file, &state.records) {
                eprintln!("Quiet Player: не вдалося зберегти статистику фонотеки: {error}");
            }
        }
    }

    pub fn snapshot(&self) -> HashMap<PathBuf, TrackStats> {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .records
            .clone()
    }

    pub fn record_play(&self, path: &Path) -> io::Result<TrackStats> {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let record = state
            .records
            .entry(path.to_path_buf())
            .or_insert(TrackStats {
                play_count: 0,
                added_at_unix: now_unix(),
            });
        record.play_count = record.play_count.saturating_add(1);
        let updated = *record;
        state.initialized = true;
        save_records(&self.file, &state.records)?;
        Ok(updated)
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn stats_file() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from(".local/share"));
    base.join("quiet-player").join("library-stats-v1.tsv")
}

fn encode_path(path: &Path) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut output = String::with_capacity(path.as_os_str().as_bytes().len() * 2);
    for byte in path.as_os_str().as_bytes() {
        output.push(HEX[(byte >> 4) as usize] as char);
        output.push(HEX[(byte & 0x0f) as usize] as char);
    }
    output
}

fn decode_path(encoded: &str) -> Option<PathBuf> {
    fn digit(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let bytes = encoded.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let decoded = bytes
        .chunks_exact(2)
        .map(|pair| Some((digit(pair[0])? << 4) | digit(pair[1])?))
        .collect::<Option<Vec<_>>>()?;
    Some(PathBuf::from(std::ffi::OsString::from_vec(decoded)))
}

fn parse_record(line: &str) -> Option<(PathBuf, TrackStats)> {
    let mut fields = line.split('\t');
    let path = decode_path(fields.next()?)?;
    let play_count = fields.next()?.parse().ok()?;
    let added_at_unix = fields.next()?.parse().ok()?;
    if fields.next().is_some() {
        return None;
    }
    Some((
        path,
        TrackStats {
            play_count,
            added_at_unix,
        },
    ))
}

fn save_records(path: &Path, records: &HashMap<PathBuf, TrackStats>) -> io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension(format!("tsv.{}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(&temporary)?;
    writeln!(file, "# Quiet Player library statistics v1")?;
    let mut entries: Vec<_> = records.iter().collect();
    entries.sort_unstable_by(|left, right| left.0.cmp(right.0));
    for (track_path, stats) in entries {
        writeln!(
            file,
            "{}\t{}\t{}",
            encode_path(track_path),
            stats.play_count,
            stats.added_at_unix
        )?;
    }
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, path)
}

/// Counts audible forward progress, not the current seek position. Pauses and
/// large seeks do not add listened time; natural repeat-one restarts a new cycle.
#[derive(Default)]
pub struct PlaybackCountTracker {
    path: Option<PathBuf>,
    last_position: Option<Duration>,
    listened: Duration,
    counted: bool,
}

impl PlaybackCountTracker {
    pub fn should_record(
        &mut self,
        path: Option<&Path>,
        is_playing: bool,
        position: Duration,
        duration: Option<Duration>,
    ) -> bool {
        let Some(path) = path else {
            *self = Self::default();
            return false;
        };
        if self.path.as_deref() != Some(path) {
            self.path = Some(path.to_path_buf());
            self.last_position = None;
            self.listened = Duration::ZERO;
            self.counted = false;
        }
        let Some(duration) = duration.filter(|duration| !duration.is_zero()) else {
            self.last_position = None;
            return false;
        };
        if !is_playing {
            self.last_position = None;
            return false;
        }

        if let Some(last) = self.last_position {
            let repeated_from_end =
                last >= duration.mul_f64(0.75) && position <= duration.mul_f64(0.25);
            let restarted_from_beginning = position <= duration.mul_f64(0.10)
                && last >= duration.mul_f64(0.10)
                && position.saturating_add(MAX_NATURAL_POSITION_DELTA) < last;
            if repeated_from_end || restarted_from_beginning {
                self.listened = Duration::ZERO;
                self.counted = false;
            } else if position >= last {
                let delta = position - last;
                if delta <= MAX_NATURAL_POSITION_DELTA {
                    self.listened = self.listened.saturating_add(delta);
                }
            }
        }
        self.last_position = Some(position);

        if !self.counted && self.listened >= duration / 2 {
            self.counted = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::PlaybackCountTracker;
    use std::path::Path;
    use std::time::Duration;

    #[test]
    fn counts_half_of_audible_progress() {
        let path = Path::new("/music/test.flac");
        let duration = Duration::from_secs(10);
        let mut tracker = PlaybackCountTracker::default();
        assert!(!tracker.should_record(Some(path), true, Duration::ZERO, Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(2), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(4), Some(duration)));
        assert!(tracker.should_record(Some(path), true, Duration::from_secs(6), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(8), Some(duration)));
    }

    #[test]
    fn pauses_do_not_add_time_and_seeks_are_ignored() {
        let path = Path::new("/music/test.flac");
        let duration = Duration::from_secs(10);
        let mut tracker = PlaybackCountTracker::default();
        assert!(!tracker.should_record(Some(path), true, Duration::ZERO, Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(2), Some(duration)));
        assert!(!tracker.should_record(Some(path), false, Duration::from_secs(2), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(8), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(9), Some(duration)));
    }

    #[test]
    fn a_new_track_starts_a_fresh_counting_session() {
        let mut tracker = PlaybackCountTracker::default();
        let duration = Duration::from_secs(2);
        let first = Path::new("/music/first.flac");
        let second = Path::new("/music/second.flac");
        assert!(!tracker.should_record(Some(first), true, Duration::ZERO, Some(duration)));
        assert!(tracker.should_record(Some(first), true, Duration::from_secs(1), Some(duration)));
        assert!(!tracker.should_record(Some(second), true, Duration::ZERO, Some(duration)));
        assert!(tracker.should_record(Some(second), true, Duration::from_secs(1), Some(duration)));
    }

    #[test]
    fn restarting_the_same_track_from_beginning_allows_a_new_count() {
        let path = Path::new("/music/restart.flac");
        let duration = Duration::from_secs(10);
        let mut tracker = PlaybackCountTracker::default();
        assert!(!tracker.should_record(Some(path), true, Duration::ZERO, Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(2), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(4), Some(duration)));
        assert!(tracker.should_record(Some(path), true, Duration::from_secs(5), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(6), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::ZERO, Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(2), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(4), Some(duration)));
        assert!(tracker.should_record(Some(path), true, Duration::from_secs(5), Some(duration)));
    }

    #[test]
    fn repeat_one_restart_allows_the_next_completed_cycle_to_count() {
        let path = Path::new("/music/repeat.flac");
        let duration = Duration::from_secs(10);
        let mut tracker = PlaybackCountTracker::default();
        assert!(!tracker.should_record(Some(path), true, Duration::ZERO, Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(2), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(4), Some(duration)));
        assert!(tracker.should_record(Some(path), true, Duration::from_secs(5), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(7), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(9), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::ZERO, Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(2), Some(duration)));
        assert!(!tracker.should_record(Some(path), true, Duration::from_secs(4), Some(duration)));
        assert!(tracker.should_record(Some(path), true, Duration::from_secs(5), Some(duration)));
    }
}
