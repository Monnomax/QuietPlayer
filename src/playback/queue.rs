use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;

use crate::media::library::TrackInfo;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::state::RepeatMode;

#[derive(Clone, Debug)]
pub(crate) struct QueuedTrack {
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
}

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
    manual_queue: VecDeque<QueuedTrack>,
    next_queue_id: u64,
    resume_after_queue: Option<PathBuf>,
    resume_after_queue_set: bool,
    queue_history: Vec<PathBuf>,
    queue_history_index: Option<usize>,
    queue_history_active: bool,
}

impl PlaybackQueue {
    pub fn enqueue_tracks(&mut self, tracks: &[TrackInfo]) -> usize {
        for track in tracks {
            let id = self.next_queue_id;
            self.next_queue_id = self.next_queue_id.wrapping_add(1);
            self.manual_queue.push_back(QueuedTrack {
                id,
                path: track.path.clone(),
                title: track.title.clone(),
                artist: track.artist.clone(),
                album: track.album.clone(),
            });
        }
        tracks.len()
    }

    pub fn queued_tracks(&self) -> Vec<QueuedTrack> {
        self.manual_queue.iter().cloned().collect()
    }

    pub fn remove_queued(&mut self, id: u64) -> bool {
        let previous_len = self.manual_queue.len();
        self.manual_queue.retain(|track| track.id != id);
        self.manual_queue.len() != previous_len
    }

    pub fn clear_manual_queue(&mut self) {
        self.manual_queue.clear();
        // Keep the reserved library successor: clearing the remaining queue
        // must resume the sequence that was active before the first queued item.
    }

    pub fn update_queued_tracks(&mut self, tracks: &[TrackInfo]) {
        let available: HashMap<PathBuf, &TrackInfo> = tracks
            .iter()
            .map(|track| (track.path.clone(), track))
            .collect();
        self.manual_queue.retain_mut(|queued| {
            let Some(track) = available.get(&queued.path) else {
                return false;
            };
            queued.title.clone_from(&track.title);
            queued.artist.clone_from(&track.artist);
            queued.album.clone_from(&track.album);
            true
        });
    }

    /// Clear navigation state after the current file disappears, preserving
    /// any other tracks that the user has explicitly queued.
    pub fn reset_navigation(&mut self) {
        self.history.clear();
        self.history_index = None;
        self.shuffle_remaining.clear();
        self.shuffle_played.clear();
        self.resume_after_queue = None;
        self.resume_after_queue_set = false;
        self.queue_history.clear();
        self.queue_history_index = None;
        self.queue_history_active = false;
    }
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
        if self
            .resume_after_queue
            .as_ref()
            .is_some_and(|path| !available.contains(path))
        {
            self.resume_after_queue = None;
        }
        if self
            .queue_history
            .iter()
            .any(|path| !available.contains(path) && current != Some(path.as_path()))
        {
            self.queue_history.clear();
            self.queue_history_index = None;
            self.queue_history_active = false;
        }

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
        self.queue_history.clear();
        self.queue_history_index = None;
        self.queue_history_active = false;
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
        self.resume_after_queue = None;
        self.resume_after_queue_set = false;
        self.queue_history.clear();
        self.queue_history_index = None;
        self.queue_history_active = false;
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

        // In shuffle mode, replay the forward navigation history before
        // consuming another manually queued item.
        if self.shuffle_enabled {
            if let Some(index) = self.history_index {
                if index + 1 < self.history.len() {
                    let next_index = index + 1;
                    self.history_index = Some(next_index);
                    return self.history.get(next_index).cloned();
                }
            }
        }

        // In sequential mode, preserve the short playback history created by
        // a manual-queue session so Previous/Next can traverse queued entries.
        if !self.shuffle_enabled && self.queue_history_active {
            if let Some(index) = self.queue_history_index {
                if index + 1 < self.queue_history.len() {
                    let next_index = index + 1;
                    self.queue_history_index = Some(next_index);
                    return self.queue_history.get(next_index).cloned();
                }
            }
        }

        if !self.manual_queue.is_empty() {
            if !self.resume_after_queue_set {
                self.resume_after_queue_set = true;
                self.resume_after_queue =
                    current.and_then(|path| self.reserve_next_after_current(path, repeat_mode));
                if !self.shuffle_enabled {
                    self.queue_history.clear();
                    if let Some(current) = current {
                        self.queue_history.push(current.to_path_buf());
                        self.queue_history_index = Some(0);
                        self.queue_history_active = true;
                    } else {
                        self.queue_history_index = None;
                        self.queue_history_active = false;
                    }
                }
            }

            if let Some(queued) = self.manual_queue.pop_front() {
                if !self.shuffle_enabled {
                    self.record_queue_history(&queued.path);
                }
                self.record_track(&queued.path);
                return Some(queued.path);
            }
        }

        if self.resume_after_queue_set {
            self.resume_after_queue_set = false;
            let next_path = self.resume_after_queue.take();
            if let Some(path) = next_path.as_deref() {
                if !self.shuffle_enabled && self.queue_history_active {
                    self.record_queue_history(path);
                }
                self.record_track(path);
            } else {
                self.queue_history.clear();
                self.queue_history_index = None;
                self.queue_history_active = false;
            }
            return next_path;
        }

        let current = current?;
        if !self.shuffle_enabled && self.queue_history_active {
            // The first ordinary step after the reserved successor returns to
            // the original library navigation behavior.
            self.queue_history.clear();
            self.queue_history_index = None;
            self.queue_history_active = false;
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

        if self.queue_history_active {
            if let Some(index) = self.queue_history_index {
                if index > 0 {
                    let previous_index = index - 1;
                    self.queue_history_index = Some(previous_index);
                    return self.queue_history.get(previous_index).cloned();
                }
            }
            self.queue_history.clear();
            self.queue_history_index = None;
            self.queue_history_active = false;
        }

        self.previous_in_library_order(current, repeat_mode)
    }

    fn reserve_next_after_current(
        &mut self,
        current: &Path,
        repeat_mode: RepeatMode,
    ) -> Option<PathBuf> {
        if self.shuffle_enabled {
            if let Some(index) = self.history_index {
                if let Some(next) = self.history.get(index + 1) {
                    return Some(next.clone());
                }
            }
            self.next_shuffled(current, repeat_mode)
        } else {
            self.next_in_library_order(current, repeat_mode)
        }
    }

    fn record_queue_history(&mut self, path: &Path) {
        if let Some(index) = self.queue_history_index {
            self.queue_history.truncate(index + 1);
        } else {
            self.queue_history.clear();
        }
        self.queue_history.push(path.to_path_buf());
        self.queue_history_index = Some(self.queue_history.len() - 1);
        self.queue_history_active = true;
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
    use std::collections::{HashMap, HashSet};
    use std::path::{Path, PathBuf};

    use crate::media::library::TrackInfo;

    fn path(name: &str) -> PathBuf {
        PathBuf::from(format!("/music/{name}.flac"))
    }

    fn library(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|name| path(name)).collect()
    }

    fn track(name: &str) -> TrackInfo {
        TrackInfo {
            path: path(name),
            title: name.to_owned(),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
            track_number: None,
            disc_number: None,
            metadata: HashMap::new(),
            duration: "0:00".to_owned(),
        }
    }

    #[test]
    fn manual_queue_plays_before_the_original_library_successor() {
        let mut queue = PlaybackQueue::default();
        queue.set_library_order(library(&["alpha", "beta", "gamma"]), None);
        queue.select_track(&path("alpha"));
        queue.enqueue_tracks(&[track("x"), track("y")]);

        assert_eq!(
            queue.next(Some(&path("alpha")), RepeatMode::Off, false),
            Some(path("x"))
        );
        assert_eq!(
            queue.next(Some(&path("x")), RepeatMode::Off, false),
            Some(path("y"))
        );
        assert_eq!(
            queue.next(Some(&path("y")), RepeatMode::Off, false),
            Some(path("beta"))
        );
    }

    #[test]
    fn repeated_queue_entries_have_distinct_ids_and_are_removed_individually() {
        let mut queue = PlaybackQueue::default();
        queue.enqueue_tracks(&[track("x"), track("x")]);
        let entries = queue.queued_tracks();
        assert_eq!(entries.len(), 2);
        assert_ne!(entries[0].id, entries[1].id);
        assert!(queue.remove_queued(entries[0].id));
        let remaining = queue.queued_tracks();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, entries[1].id);
    }

    #[test]
    fn clearing_remaining_queue_keeps_the_reserved_library_successor() {
        let mut queue = PlaybackQueue::default();
        queue.set_library_order(library(&["alpha", "beta", "gamma"]), None);
        queue.select_track(&path("alpha"));
        queue.enqueue_tracks(&[track("x"), track("y")]);

        assert_eq!(
            queue.next(Some(&path("alpha")), RepeatMode::Off, false),
            Some(path("x"))
        );
        queue.clear_manual_queue();
        assert_eq!(
            queue.next(Some(&path("x")), RepeatMode::Off, false),
            Some(path("beta"))
        );
    }

    #[test]
    fn shuffle_next_replays_forward_history_before_consuming_pending_manual_queue() {
        let mut queue = PlaybackQueue::default();
        queue.set_library_order(library(&["alpha", "beta", "gamma", "delta"]), None);
        queue.set_shuffle_enabled(true, None);
        queue.select_track(&path("alpha"));
        queue.enqueue_tracks(&[track("x"), track("y")]);

        let first = queue
            .next(Some(&path("alpha")), RepeatMode::Off, true)
            .unwrap();
        let second = queue.next(Some(&first), RepeatMode::Off, true).unwrap();
        let resumed = queue.next(Some(&second), RepeatMode::Off, true).unwrap();

        assert_eq!(
            queue.previous(Some(&resumed), RepeatMode::Off, true),
            Some(second.clone())
        );
        queue.enqueue_tracks(&[track("z")]);
        assert_eq!(
            queue.next(Some(&second), RepeatMode::Off, true),
            Some(resumed.clone())
        );
        assert_eq!(
            queue.next(Some(&resumed), RepeatMode::Off, true),
            Some(path("z"))
        );
    }

    #[test]
    fn previous_and_next_navigate_through_a_manual_queue_session() {
        let mut queue = PlaybackQueue::default();
        queue.set_library_order(library(&["alpha", "beta", "gamma"]), None);
        queue.select_track(&path("alpha"));
        queue.enqueue_tracks(&[track("x"), track("y")]);

        assert_eq!(
            queue.next(Some(&path("alpha")), RepeatMode::Off, false),
            Some(path("x"))
        );
        assert_eq!(
            queue.next(Some(&path("x")), RepeatMode::Off, false),
            Some(path("y"))
        );
        assert_eq!(
            queue.next(Some(&path("y")), RepeatMode::Off, false),
            Some(path("beta"))
        );
        assert_eq!(
            queue.previous(Some(&path("beta")), RepeatMode::Off, false),
            Some(path("y"))
        );
        assert_eq!(
            queue.next(Some(&path("y")), RepeatMode::Off, false),
            Some(path("beta"))
        );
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
