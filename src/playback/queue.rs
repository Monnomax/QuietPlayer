use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::state::RepeatMode;

/// Tracks the visible library order, the shuffle bag and navigation history.
/// The history makes Previous/Next reversible without consuming another random item.
#[derive(Default)]
pub(crate) struct PlaybackQueue {
    library_order: Vec<PathBuf>,
    shuffle_enabled: bool,
    shuffle_remaining: Vec<PathBuf>,
    shuffle_played: HashSet<PathBuf>,
    history: Vec<PathBuf>,
    history_index: Option<usize>,
}

impl PlaybackQueue {
    pub fn set_library_order(&mut self, order: Vec<PathBuf>, current: Option<&Path>) {
        let available: HashSet<PathBuf> = order.iter().cloned().collect();
        let previous_index = self.history_index;
        let mut retained_history = Vec::with_capacity(self.history.len());
        let mut retained_index = None;
        for (index, path) in self.history.iter().enumerate() {
            let is_current = current.is_some_and(|current| current == path.as_path());
            if available.contains(path) || is_current {
                if previous_index == Some(index) {
                    retained_index = Some(retained_history.len());
                }
                retained_history.push(path.clone());
            }
        }
        self.history = retained_history;
        self.history_index = retained_index;
        self.shuffle_played.retain(|path| available.contains(path));

        if self.library_order != order {
            self.library_order = order;
            if self.shuffle_enabled {
                self.reconcile_shuffle_bag();
            } else {
                self.truncate_future();
            }
        }
        self.sync_current(current);
    }

    pub fn set_shuffle_enabled(&mut self, enabled: bool, current: Option<&Path>) {
        self.sync_current(current);
        if self.shuffle_enabled == enabled {
            return;
        }

        self.shuffle_enabled = enabled;
        self.history.clear();
        if let Some(current) = current {
            self.history.push(current.to_path_buf());
            self.history_index = Some(0);
        } else {
            self.history_index = None;
        }
        if enabled {
            self.begin_shuffle_cycle(current);
        } else {
            self.shuffle_remaining.clear();
            self.shuffle_played.clear();
        }
    }

    /// Record an explicit track selection, starting a new navigation branch.
    pub fn select_track(&mut self, path: &Path) {
        self.record_track(path);
    }

    pub fn next(
        &mut self,
        current: Option<&Path>,
        repeat_mode: RepeatMode,
        shuffle_enabled: bool,
    ) -> Option<PathBuf> {
        self.set_shuffle_enabled(shuffle_enabled, current);
        self.sync_current(current);
        let current = current?;

        if self.shuffle_enabled {
            if let Some(index) = self.history_index {
                if index + 1 < self.history.len() {
                    let next_index = index + 1;
                    self.history_index = Some(next_index);
                    return self.history.get(next_index).cloned();
                }
            }
        }

        let next_path = if self.shuffle_enabled {
            self.next_shuffled(current, repeat_mode)
        } else {
            self.next_in_library_order(current, repeat_mode)
        };

        if let Some(path) = next_path.as_deref() {
            self.record_track(path);
        }
        next_path
    }

    pub fn previous(
        &mut self,
        current: Option<&Path>,
        repeat_mode: RepeatMode,
        shuffle_enabled: bool,
    ) -> Option<PathBuf> {
        self.set_shuffle_enabled(shuffle_enabled, current);
        self.sync_current(current);
        let current = current?;

        if self.shuffle_enabled {
            if let Some(index) = self.history_index {
                if index > 0 {
                    let previous_index = index - 1;
                    self.history_index = Some(previous_index);
                    return self.history.get(previous_index).cloned();
                }
            }
            return None;
        }

        self.previous_in_library_order(current, repeat_mode)
    }

    fn current_path(&self) -> Option<&Path> {
        self.history_index
            .and_then(|index| self.history.get(index))
            .map(PathBuf::as_path)
    }

    fn sync_current(&mut self, current: Option<&Path>) {
        let Some(current) = current else {
            return;
        };
        if self.current_path() != Some(current) {
            self.record_track(current);
        }
    }

    fn truncate_future(&mut self) {
        if let Some(index) = self.history_index {
            self.history.truncate(index + 1);
        } else {
            self.history.clear();
        }
    }

    fn record_track(&mut self, path: &Path) {
        if self.current_path() == Some(path) {
            return;
        }

        self.truncate_future();
        self.history.push(path.to_path_buf());
        self.history_index = Some(self.history.len() - 1);

        if self.shuffle_enabled {
            self.shuffle_played.insert(path.to_path_buf());
            self.shuffle_remaining.retain(|candidate| candidate != path);
        }
    }

    fn previous_in_library_order(
        &self,
        current: &Path,
        repeat_mode: RepeatMode,
    ) -> Option<PathBuf> {
        let index = self.library_order.iter().position(|path| path == current)?;
        if index > 0 {
            return self.library_order.get(index - 1).cloned();
        }
        if repeat_mode == RepeatMode::All {
            return self.library_order.last().cloned();
        }
        None
    }

    fn next_in_library_order(&self, current: &Path, repeat_mode: RepeatMode) -> Option<PathBuf> {
        let Some(index) = self.library_order.iter().position(|path| path == current) else {
            // A file opened outside the library remains a standalone item.
            return (repeat_mode == RepeatMode::All).then(|| current.to_path_buf());
        };

        if let Some(next) = self.library_order.get(index + 1) {
            return Some(next.clone());
        }
        if repeat_mode == RepeatMode::All {
            return self.library_order.first().cloned();
        }
        None
    }

    fn next_shuffled(&mut self, current: &Path, repeat_mode: RepeatMode) -> Option<PathBuf> {
        if self.shuffle_remaining.is_empty() {
            if repeat_mode != RepeatMode::All {
                return None;
            }
            self.begin_shuffle_cycle(Some(current));
            if self.shuffle_remaining.is_empty() {
                // A one-track library (or a standalone file) repeats itself.
                return Some(current.to_path_buf());
            }
        }
        self.shuffle_remaining.pop()
    }

    fn begin_shuffle_cycle(&mut self, current: Option<&Path>) {
        self.shuffle_played.clear();
        if let Some(current) = current.filter(|path| {
            self.library_order
                .iter()
                .any(|item| item.as_path() == *path)
        }) {
            self.shuffle_played.insert(current.to_path_buf());
        }

        self.shuffle_remaining = self
            .library_order
            .iter()
            .filter(|path| !self.shuffle_played.contains(*path))
            .cloned()
            .collect();
        shuffle_paths(&mut self.shuffle_remaining);
    }

    fn reconcile_shuffle_bag(&mut self) {
        let available: HashSet<PathBuf> = self.library_order.iter().cloned().collect();
        self.shuffle_remaining
            .retain(|path| available.contains(path) && !self.shuffle_played.contains(path));

        let remaining: HashSet<PathBuf> = self.shuffle_remaining.iter().cloned().collect();
        let mut added: Vec<PathBuf> = self
            .library_order
            .iter()
            .filter(|path| !self.shuffle_played.contains(*path) && !remaining.contains(*path))
            .cloned()
            .collect();
        shuffle_paths(&mut added);
        self.shuffle_remaining.extend(added);
    }
}

fn shuffle_paths(paths: &mut [PathBuf]) {
    if paths.len() < 2 {
        return;
    }

    let mut seed_bytes = [0_u8; 8];
    let seed = if File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut seed_bytes))
        .is_ok()
    {
        u64::from_ne_bytes(seed_bytes)
    } else {
        static FALLBACK_COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as u64;
        nanos
            ^ (std::process::id() as u64).rotate_left(19)
            ^ FALLBACK_COUNTER
                .fetch_add(1, Ordering::Relaxed)
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
    };
    let mut state = seed.max(1);

    for index in (1..paths.len()).rev() {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        let random = state.wrapping_mul(0x2545_F491_4F6C_DD1D);
        let other = (random % (index as u64 + 1)) as usize;
        paths.swap(index, other);
    }
}

#[cfg(test)]
mod tests {
    use super::PlaybackQueue;
    use crate::playback::RepeatMode;
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};

    fn path(name: &str) -> PathBuf {
        PathBuf::from(format!("/music/{name}.flac"))
    }

    fn library(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|name| path(name)).collect()
    }

    #[test]
    fn removed_tracks_are_pruned_from_shuffle_history() {
        let mut queue = PlaybackQueue::default();
        queue.set_library_order(library(&["alpha", "beta", "gamma"]), None);
        queue.set_shuffle_enabled(true, None);
        queue.select_track(&path("alpha"));

        let second = queue
            .next(Some(&path("alpha")), RepeatMode::Off, true)
            .unwrap();
        let third = queue.next(Some(&second), RepeatMode::Off, true).unwrap();
        queue.set_library_order(vec![path("alpha"), third.clone()], Some(&third));

        assert_eq!(
            queue.previous(Some(&third), RepeatMode::Off, true),
            Some(path("alpha"))
        );
    }

    #[test]
    fn sequential_playback_uses_the_current_table_order() {
        let mut queue = PlaybackQueue::default();
        queue.set_library_order(library(&["alpha", "beta", "gamma"]), None);
        queue.select_track(Path::new("/music/alpha.flac"));

        assert_eq!(
            queue.next(Some(Path::new("/music/alpha.flac")), RepeatMode::Off, false),
            Some(path("beta"))
        );

        queue.set_library_order(
            library(&["gamma", "alpha", "beta"]),
            Some(Path::new("/music/beta.flac")),
        );
        queue.select_track(Path::new("/music/alpha.flac"));
        assert_eq!(
            queue.next(Some(Path::new("/music/alpha.flac")), RepeatMode::Off, false),
            Some(path("beta"))
        );
    }

    #[test]
    fn sequential_previous_uses_table_order_and_repeat_all_wraps() {
        let tracks = library(&["alpha", "beta", "gamma"]);
        let mut queue = PlaybackQueue::default();
        queue.set_library_order(tracks.clone(), None);

        assert_eq!(
            queue.previous(Some(&tracks[2]), RepeatMode::Off, false),
            Some(tracks[1].clone())
        );
        assert_eq!(
            queue.previous(Some(&tracks[0]), RepeatMode::Off, false),
            None
        );
        assert_eq!(
            queue.previous(Some(&tracks[0]), RepeatMode::All, false),
            Some(tracks[2].clone())
        );
    }

    #[test]
    fn shuffle_visits_each_library_track_once_before_stopping() {
        let tracks = library(&["alpha", "beta", "gamma", "delta", "epsilon"]);
        let mut queue = PlaybackQueue::default();
        queue.set_library_order(tracks.clone(), None);
        queue.set_shuffle_enabled(true, None);
        queue.select_track(&tracks[0]);

        let mut played = vec![tracks[0].clone()];
        while let Some(current) = played.last().cloned() {
            match queue.next(Some(&current), RepeatMode::Off, true) {
                Some(next) => played.push(next),
                None => break,
            }
        }

        let unique: HashSet<PathBuf> = played.iter().cloned().collect();
        assert_eq!(played.len(), tracks.len());
        assert_eq!(unique.len(), tracks.len());
        assert!(tracks.iter().all(|track| unique.contains(track)));
    }

    #[test]
    fn disabling_shuffle_resumes_in_table_order() {
        let tracks = library(&["alpha", "beta", "gamma", "delta"]);
        let mut queue = PlaybackQueue::default();
        queue.set_library_order(tracks.clone(), None);
        queue.select_track(&tracks[0]);
        queue.set_shuffle_enabled(true, Some(&tracks[0]));

        let current = queue.next(Some(&tracks[0]), RepeatMode::Off, true).unwrap();
        let expected = tracks
            .iter()
            .position(|track| track == &current)
            .and_then(|index| tracks.get(index + 1))
            .cloned();

        queue.set_shuffle_enabled(false, Some(&current));
        assert_eq!(queue.next(Some(&current), RepeatMode::Off, false), expected);
    }

    #[test]
    fn previous_and_next_revisit_the_same_shuffle_history_entry() {
        let tracks = library(&["alpha", "beta", "gamma"]);
        let mut queue = PlaybackQueue::default();
        queue.set_library_order(tracks.clone(), None);
        queue.set_shuffle_enabled(true, None);
        queue.select_track(&tracks[0]);

        let second = queue.next(Some(&tracks[0]), RepeatMode::Off, true).unwrap();
        let third = queue.next(Some(&second), RepeatMode::Off, true).unwrap();
        assert_ne!(second, third);
        assert_eq!(
            queue.previous(Some(&third), RepeatMode::Off, true),
            Some(second.clone())
        );
        assert_eq!(
            queue.next(Some(&second), RepeatMode::Off, true),
            Some(third)
        );
    }

    #[test]
    fn repeat_all_starts_a_new_shuffle_cycle_without_immediate_repeat() {
        let tracks = library(&["alpha", "beta", "gamma", "delta"]);
        let mut queue = PlaybackQueue::default();
        queue.set_library_order(tracks.clone(), None);
        queue.set_shuffle_enabled(true, None);
        queue.select_track(&tracks[0]);

        let mut current = tracks[0].clone();
        for _ in 0..tracks.len() - 1 {
            current = queue.next(Some(&current), RepeatMode::All, true).unwrap();
        }

        let next = queue.next(Some(&current), RepeatMode::All, true).unwrap();
        assert_ne!(next, current);
        let mut cycle = vec![current, next];
        for _ in 0..tracks.len() - 2 {
            let last = cycle.last().unwrap().clone();
            cycle.push(queue.next(Some(&last), RepeatMode::All, true).unwrap());
        }
        let unique: HashSet<PathBuf> = cycle.iter().cloned().collect();
        assert_eq!(cycle.len(), tracks.len());
        assert_eq!(unique.len(), tracks.len());
    }
}
