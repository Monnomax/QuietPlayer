use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::playback::RepeatMode;

const STATE_VERSION: &str = "1";

/// Ordered sort keys: (column id, ascending). The first item has highest priority.
pub type SortState = Vec<(String, bool)>;

/// Persisted application preferences and the last playback position.
/// Add new long-lived UI/application settings here as the application grows.
#[derive(Clone, Debug)]
pub struct AppState {
    pub shuffle_enabled: bool,
    pub repeat_mode: RepeatMode,
    pub right_timecode_remaining: bool,
    pub auto_column_width: bool,
    pub launch_fullscreen: bool,
    pub sort_criteria: SortState,
    // Legacy primary-key fields are kept synchronized for compatibility.
    pub sort_column: Option<String>,
    pub sort_ascending: bool,
    pub last_track: Option<PathBuf>,
    pub last_position_ms: u64,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            shuffle_enabled: false,
            repeat_mode: RepeatMode::Off,
            right_timecode_remaining: false,
            auto_column_width: false,
            launch_fullscreen: false,
            sort_criteria: Vec::new(),
            sort_column: None,
            sort_ascending: true,
            last_track: None,
            last_position_ms: 0,
        }
    }
}

impl AppState {
    pub fn load() -> Self {
        let Ok(contents) = fs::read_to_string(state_file()) else {
            return Self::default();
        };

        let values: HashMap<&str, &str> = contents
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();

        if values.get("version").copied() != Some(STATE_VERSION) {
            return Self::default();
        }

        let repeat_mode = match values.get("repeat_mode").copied() {
            Some("all") => RepeatMode::All,
            Some("one") => RepeatMode::One,
            _ => RepeatMode::Off,
        };

        let sort_criteria = match values.get("sort_criteria").copied() {
            Some(encoded) => parse_sort_criteria(encoded),
            None => values
                .get("sort_column")
                .copied()
                .filter(|column| is_valid_sort_column(column))
                .map(|column| {
                    vec![(
                        column.to_owned(),
                        values.get("sort_ascending").copied() != Some("false"),
                    )]
                })
                .unwrap_or_default(),
        };
        let primary_sort = sort_criteria.first().cloned();

        Self {
            shuffle_enabled: values.get("shuffle_enabled").copied() == Some("true"),
            repeat_mode,
            right_timecode_remaining: values.get("right_timecode_remaining").copied()
                == Some("true"),
            auto_column_width: values.get("auto_column_width").copied() == Some("true"),
            launch_fullscreen: values.get("launch_fullscreen").copied() == Some("true"),
            sort_criteria: sort_criteria.clone(),
            sort_column: primary_sort.as_ref().map(|(column, _)| column.clone()),
            sort_ascending: primary_sort
                .as_ref()
                .map(|(_, ascending)| *ascending)
                .unwrap_or(true),
            last_track: values
                .get("last_track_hex")
                .and_then(|value| decode_path(value)),
            last_position_ms: values
                .get("last_position_ms")
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0),
        }
    }

    /// Compatibility accessor for the primary sort key.
    pub fn sort_state(&self) -> Option<(String, bool)> {
        self.sort_criteria.first().cloned()
    }

    pub fn sort_criteria(&self) -> SortState {
        self.sort_criteria.clone()
    }

    pub fn set_sort_criteria(&mut self, criteria: SortState) {
        let mut normalized: SortState = Vec::new();
        for (column, ascending) in criteria {
            if is_valid_sort_column(&column)
                && !normalized.iter().any(|(existing, _)| existing == &column)
            {
                normalized.push((column, ascending));
            }
        }

        self.sort_criteria = normalized;
        self.sort_column = self.sort_criteria.first().map(|(column, _)| column.clone());
        self.sort_ascending = self
            .sort_criteria
            .first()
            .map(|(_, ascending)| *ascending)
            .unwrap_or(true);
    }

    // Compatibility setter for callers that still provide a single key.
    pub fn set_sort_state(&mut self, sort_state: Option<(String, bool)>) {
        self.set_sort_criteria(sort_state.into_iter().collect());
    }

    pub fn capture(
        &mut self,
        shuffle_enabled: bool,
        repeat_mode: RepeatMode,
        right_timecode_remaining: bool,
        sort_state: SortState,
        last_track: Option<PathBuf>,
        last_position: Duration,
    ) {
        self.shuffle_enabled = shuffle_enabled;
        self.repeat_mode = repeat_mode;
        self.right_timecode_remaining = right_timecode_remaining;
        self.set_sort_criteria(sort_state);
        self.last_track = last_track;
        self.last_position_ms = last_position.as_millis().min(u64::MAX as u128) as u64;
    }

    /// Write to a sibling temporary file and rename it over the old state file.
    /// A crash during the write therefore leaves the previous state intact.
    pub fn save(&self) -> io::Result<()> {
        let path = state_file();
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;

        let repeat_mode = match self.repeat_mode {
            RepeatMode::Off => "off",
            RepeatMode::All => "all",
            RepeatMode::One => "one",
        };
        let sort_column = self.sort_column.as_deref().unwrap_or("-");
        let sort_criteria = serialize_sort_criteria(&self.sort_criteria);
        let last_track_hex = self
            .last_track
            .as_deref()
            .map(encode_path)
            .unwrap_or_else(|| "-".to_owned());
        let contents = format!(
            "version={STATE_VERSION}\nshuffle_enabled={}\nrepeat_mode={repeat_mode}\nright_timecode_remaining={}\nauto_column_width={}\nlaunch_fullscreen={}\nsort_column={sort_column}\nsort_ascending={}\nsort_criteria={sort_criteria}\nlast_track_hex={last_track_hex}\nlast_position_ms={}\n",
            self.shuffle_enabled,
            self.right_timecode_remaining,
            self.auto_column_width,
            self.launch_fullscreen,
            self.sort_ascending,
            self.last_position_ms,
        );

        let temporary = path.with_extension("ini.tmp");
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&temporary)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, &path)
    }
}

fn is_valid_sort_column(column: &str) -> bool {
    !column.is_empty()
        && column
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn parse_sort_criteria(encoded: &str) -> SortState {
    let mut criteria: SortState = Vec::new();
    if encoded == "-" || encoded.is_empty() {
        return criteria;
    }

    for entry in encoded.split(',') {
        let Some((column, direction)) = entry.split_once(':') else {
            continue;
        };
        if !is_valid_sort_column(column) || criteria.iter().any(|(existing, _)| existing == column)
        {
            continue;
        }
        let ascending = match direction {
            "asc" => true,
            "desc" => false,
            _ => continue,
        };
        criteria.push((column.to_owned(), ascending));
    }
    criteria
}

fn serialize_sort_criteria(criteria: &SortState) -> String {
    if criteria.is_empty() {
        return "-".to_owned();
    }

    criteria
        .iter()
        .map(|(column, ascending)| format!("{column}:{}", if *ascending { "asc" } else { "desc" }))
        .collect::<Vec<_>>()
        .join(",")
}

fn encode_path(path: &Path) -> String {
    path.as_os_str()
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn decode_path(encoded: &str) -> Option<PathBuf> {
    if encoded == "-"
        || encoded.is_empty()
        || encoded.len() % 2 != 0
        || !encoded.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return None;
    }

    let bytes = encoded
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let pair = std::str::from_utf8(pair).ok()?;
            u8::from_str_radix(pair, 16).ok()
        })
        .collect::<Option<Vec<_>>>()?;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

fn state_file() -> PathBuf {
    let config_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    config_dir.join("quiet-player").join("app-state.ini")
}

#[cfg(test)]
mod sort_state_tests {
    use super::AppState;

    #[test]
    fn sort_state_keeps_column_and_direction() {
        let mut state = AppState::default();
        state.set_sort_state(Some(("album".to_owned(), false)));
        assert_eq!(state.sort_state(), Some(("album".to_owned(), false)));

        state.set_sort_state(Some(("title".to_owned(), true)));
        assert_eq!(state.sort_state(), Some(("title".to_owned(), true)));
    }

    #[test]
    fn clearing_sort_state_restores_the_default_direction() {
        let mut state = AppState::default();
        state.set_sort_state(Some(("album".to_owned(), false)));
        state.set_sort_state(None);
        assert_eq!(state.sort_state(), None);
        assert!(state.sort_ascending);
    }
}

#[cfg(test)]
mod multi_sort_state_tests {
    use super::{parse_sort_criteria, serialize_sort_criteria, AppState};

    #[test]
    fn sort_criteria_round_trip_preserves_order_and_direction() {
        let criteria = vec![
            ("artist".to_owned(), true),
            ("album".to_owned(), false),
            ("title".to_owned(), true),
        ];
        let encoded = serialize_sort_criteria(&criteria);
        assert_eq!(encoded, "artist:asc,album:desc,title:asc");
        assert_eq!(parse_sort_criteria(&encoded), criteria);
    }

    #[test]
    fn empty_sort_criteria_are_persisted_as_empty_not_as_legacy_sort() {
        assert_eq!(serialize_sort_criteria(&Vec::new()), "-");
        assert!(parse_sort_criteria("-").is_empty());
    }

    #[test]
    fn invalid_and_duplicate_sort_criteria_are_ignored() {
        assert_eq!(
            parse_sort_criteria("artist:asc,artist:desc,bad-id:asc,album:desc,unknown"),
            vec![("artist".to_owned(), true), ("album".to_owned(), false)]
        );
    }

    #[test]
    fn app_state_keeps_primary_key_mirror_in_sync() {
        let mut state = AppState::default();
        state.set_sort_criteria(vec![
            ("artist".to_owned(), true),
            ("album".to_owned(), false),
        ]);
        assert_eq!(state.sort_state(), Some(("artist".to_owned(), true)));
        assert_eq!(state.sort_criteria().len(), 2);
        assert_eq!(state.sort_column.as_deref(), Some("artist"));
        assert!(state.sort_ascending);
    }
}
