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
    pub ignore_articles_in_artist_sorting: bool,
    pub alphabet_search_enabled: bool,
    pub equalizer_enabled: bool,
    pub equalizer_gains_db: [f32; 10],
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
            ignore_articles_in_artist_sorting: false,
            alphabet_search_enabled: true,
            equalizer_enabled: false,
            equalizer_gains_db: [0.0; 10],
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
            ignore_articles_in_artist_sorting: values
                .get("ignore_articles_in_artist_sorting")
                .copied()
                == Some("true"),
            alphabet_search_enabled: values
                .get("alphabet_search_enabled")
                .copied()
                .map(|value| value == "true")
                .unwrap_or(true),
            equalizer_enabled: values.get("equalizer_enabled").copied() == Some("true"),
            equalizer_gains_db: parse_equalizer_gains(values.get("equalizer_gains_db").copied()),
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
        let equalizer_gains_db = self
            .equalizer_gains_db
            .iter()
            .map(|gain| format!("{gain:.1}"))
            .collect::<Vec<_>>()
            .join(",");
        let contents = format!(
            "version={STATE_VERSION}\nshuffle_enabled={}\nrepeat_mode={repeat_mode}\nright_timecode_remaining={}\nauto_column_width={}\nlaunch_fullscreen={}\nalphabet_search_enabled={}\nequalizer_enabled={}\nequalizer_gains_db={}\nignore_articles_in_artist_sorting={}\nsort_column={sort_column}\nsort_ascending={}\nsort_criteria={sort_criteria}\nlast_track_hex={last_track_hex}\nlast_position_ms={}\n",
            self.shuffle_enabled,
            self.right_timecode_remaining,
            self.auto_column_width,
            self.launch_fullscreen,
            self.alphabet_search_enabled,
            self.equalizer_enabled,
            equalizer_gains_db,
            self.ignore_articles_in_artist_sorting,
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

fn parse_equalizer_gains(value: Option<&str>) -> [f32; 10] {
    let Some(value) = value else {
        return [0.0; 10];
    };
    let Ok(parsed) = value
        .split(',')
        .map(str::parse::<f32>)
        .collect::<Result<Vec<_>, _>>()
    else {
        return [0.0; 10];
    };
    if parsed.len() != 10 || parsed.iter().any(|gain| !gain.is_finite()) {
        return [0.0; 10];
    }
    std::array::from_fn(|index| parsed[index].clamp(-12.0, 12.0))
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
        assert_eq!(state.sort_criteria()[0], ("artist".to_owned(), true));
        assert_eq!(state.sort_criteria().len(), 2);
        assert_eq!(state.sort_column.as_deref(), Some("artist"));
        assert!(state.sort_ascending);
    }

    #[test]
    fn equalizer_gains_parser_accepts_ten_bands_and_clamps_values() {
        assert_eq!(
            super::parse_equalizer_gains(Some("-12,-6,-3,0,1,2,3,6,9,12")),
            [-12.0, -6.0, -3.0, 0.0, 1.0, 2.0, 3.0, 6.0, 9.0, 12.0]
        );
        assert_eq!(
            super::parse_equalizer_gains(Some("-20,0,0,0,0,0,0,0,0,20")),
            [-12.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 12.0]
        );
    }

    #[test]
    fn equalizer_gains_parser_falls_back_to_flat_for_invalid_data() {
        assert_eq!(super::parse_equalizer_gains(None), [0.0; 10]);
        assert_eq!(super::parse_equalizer_gains(Some("1,2,3")), [0.0; 10]);
        assert_eq!(
            super::parse_equalizer_gains(Some("1,2,no,4,5,6,7,8,9,10")),
            [0.0; 10]
        );
    }
}
