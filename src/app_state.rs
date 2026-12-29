use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::playback::{RepeatMode, ReplayGainMode};

const STATE_VERSION: &str = "1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DeleteAction {
    #[default]
    Trash,
    Permanent,
}

impl DeleteAction {
    pub const fn as_key(self) -> &'static str {
        match self {
            Self::Trash => "trash",
            Self::Permanent => "permanent",
        }
    }

    pub fn from_key(value: Option<&str>) -> Self {
        match value {
            Some("permanent") => Self::Permanent,
            _ => Self::Trash,
        }
    }

    pub const fn index(self) -> u32 {
        match self {
            Self::Trash => 0,
            Self::Permanent => 1,
        }
    }

    pub const fn from_index(index: u32) -> Self {
        match index {
            1 => Self::Permanent,
            _ => Self::Trash,
        }
    }
}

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
    pub equalizer_preamp_db: f32,
    pub replay_gain_mode: ReplayGainMode,
    pub replay_gain_prevent_clipping: bool,
    pub balance_percent: i32,
    pub mono_enabled: bool,
    pub wheel_scroll_rows: u32,
    pub delete_action: DeleteAction,
    pub delete_confirmation_required: bool,
    pub fade_pause_resume_enabled: bool,
    pub fade_seek_enabled: bool,
    pub sort_criteria: SortState,
    // Legacy primary-key fields are kept synchronized for compatibility.
    pub sort_column: Option<String>,
    pub sort_ascending: bool,
    pub last_track: Option<PathBuf>,
    pub last_position_ms: u64,
    // quiet-player-persist-library-view-v1
    pub sidebar_visible: bool,
    pub library_view_saved: bool,
    pub sidebar_selected_artist: Option<String>,
    pub sidebar_selected_album: Option<String>,
    pub sidebar_selected_initial: Option<String>,
    pub sidebar_expanded_artists: HashSet<String>,
    pub sidebar_scroll_value: f64,
    pub sidebar_special_selection: Option<usize>,
    pub track_search_query: String,
    pub track_filter_artist: Option<String>,
    pub track_filter_album: Option<String>,
    pub track_vertical_scroll: f64,
    pub track_horizontal_scroll: f64,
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
            equalizer_preamp_db: 0.0,
            replay_gain_mode: ReplayGainMode::Off,
            replay_gain_prevent_clipping: true,
            balance_percent: 0,
            mono_enabled: false,
            wheel_scroll_rows: crate::list_scrolling::DEFAULT_WHEEL_SCROLL_ROWS,
            delete_action: DeleteAction::Trash,
            delete_confirmation_required: true,
            fade_pause_resume_enabled: true,
            fade_seek_enabled: true,
            sort_criteria: Vec::new(),
            sort_column: None,
            sort_ascending: true,
            last_track: None,
            last_position_ms: 0,
            sidebar_visible: true,
            library_view_saved: false,
            sidebar_selected_artist: None,
            sidebar_selected_album: None,
            sidebar_selected_initial: None,
            sidebar_expanded_artists: HashSet::new(),
            sidebar_scroll_value: 0.0,
            sidebar_special_selection: None,
            track_search_query: String::new(),
            track_filter_artist: None,
            track_filter_album: None,
            track_vertical_scroll: 0.0,
            track_horizontal_scroll: 0.0,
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
            equalizer_preamp_db: parse_equalizer_preamp(values.get("equalizer_preamp_db").copied()),
            replay_gain_mode: ReplayGainMode::from_key(values.get("replay_gain_mode").copied()),
            replay_gain_prevent_clipping: values
                .get("replay_gain_prevent_clipping")
                .copied()
                .map(|value| value == "true")
                .unwrap_or(true),
            balance_percent: parse_balance_percent(values.get("balance_percent").copied()),
            mono_enabled: values.get("mono_enabled").copied() == Some("true"),
            wheel_scroll_rows: crate::list_scrolling::parse_wheel_scroll_rows(
                values.get("wheel_scroll_rows").copied(),
            ),
            delete_action: DeleteAction::from_key(values.get("delete_action").copied()),
            delete_confirmation_required: values
                .get("delete_confirmation_required")
                .copied()
                .map(|value| value == "true")
                .unwrap_or(true),
            fade_pause_resume_enabled: values
                .get("fade_pause_resume_enabled")
                .map(|value| *value == "true")
                .unwrap_or(true),
            fade_seek_enabled: values
                .get("fade_seek_enabled")
                .map(|value| *value == "true")
                .unwrap_or(true),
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
            sidebar_visible: values
                .get("sidebar_visible")
                .map(|value| *value == "true")
                .unwrap_or(true),
            library_view_saved: values.get("library_view_saved").copied() == Some("true"),
            sidebar_selected_artist: decode_optional_text(
                values.get("sidebar_selected_artist_hex").copied(),
            ),
            sidebar_selected_album: decode_optional_text(
                values.get("sidebar_selected_album_hex").copied(),
            ),
            sidebar_selected_initial: decode_optional_text(
                values.get("sidebar_selected_initial_hex").copied(),
            ),
            sidebar_expanded_artists: decode_string_set(
                values.get("sidebar_expanded_artists_hex").copied(),
            ),
            sidebar_scroll_value: parse_nonnegative_f64(
                values.get("sidebar_scroll_value").copied(),
            ),
            sidebar_special_selection: values
                .get("sidebar_special_selection")
                .and_then(|value| value.parse::<usize>().ok())
                .filter(|index| *index < 4),
            track_search_query: values
                .get("track_search_query_hex")
                .and_then(|value| decode_text(value))
                .unwrap_or_default(),
            track_filter_artist: decode_optional_text(
                values.get("track_filter_artist_hex").copied(),
            ),
            track_filter_album: decode_optional_text(values.get("track_filter_album_hex").copied()),
            track_vertical_scroll: parse_nonnegative_f64(
                values.get("track_vertical_scroll").copied(),
            ),
            track_horizontal_scroll: parse_nonnegative_f64(
                values.get("track_horizontal_scroll").copied(),
            ),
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
        let sidebar_selected_artist_hex =
            encode_optional_text(self.sidebar_selected_artist.as_deref());
        let sidebar_selected_album_hex =
            encode_optional_text(self.sidebar_selected_album.as_deref());
        let sidebar_selected_initial_hex =
            encode_optional_text(self.sidebar_selected_initial.as_deref());
        let sidebar_expanded_artists_hex = encode_string_set(&self.sidebar_expanded_artists);
        let track_search_query_hex = encode_text(&self.track_search_query);
        let track_filter_artist_hex = encode_optional_text(self.track_filter_artist.as_deref());
        let track_filter_album_hex = encode_optional_text(self.track_filter_album.as_deref());
        let sidebar_scroll_value =
            format!("{:.2}", sanitize_scroll_value(self.sidebar_scroll_value));
        let sidebar_special_selection = self
            .sidebar_special_selection
            .map_or_else(|| "-".to_owned(), |index| index.to_string());
        let track_vertical_scroll =
            format!("{:.2}", sanitize_scroll_value(self.track_vertical_scroll));
        let track_horizontal_scroll =
            format!("{:.2}", sanitize_scroll_value(self.track_horizontal_scroll));
        let equalizer_gains_db = self
            .equalizer_gains_db
            .iter()
            .map(|gain| format!("{gain:.1}"))
            .collect::<Vec<_>>()
            .join(",");
        let equalizer_preamp_db = if self.equalizer_preamp_db.is_finite() {
            self.equalizer_preamp_db.clamp(-12.0, 12.0)
        } else {
            0.0
        };
        let replay_gain_mode = self.replay_gain_mode.as_key();
        let wheel_scroll_rows =
            crate::list_scrolling::clamp_wheel_scroll_rows(self.wheel_scroll_rows);
        let delete_action = self.delete_action.as_key();
        let delete_confirmation_required = self.delete_confirmation_required;
        let contents = format!(
            "version={STATE_VERSION}\nshuffle_enabled={}\nrepeat_mode={repeat_mode}\nright_timecode_remaining={}\nauto_column_width={}\nlaunch_fullscreen={}\nalphabet_search_enabled={}\nequalizer_enabled={}\nequalizer_gains_db={}\nequalizer_preamp_db={equalizer_preamp_db:.1}\nreplay_gain_mode={replay_gain_mode}\nreplay_gain_prevent_clipping={}\nbalance_percent={}\nmono_enabled={}\nwheel_scroll_rows={wheel_scroll_rows}\ndelete_action={delete_action}\ndelete_confirmation_required={delete_confirmation_required}\nfade_pause_resume_enabled={}\nfade_seek_enabled={}\nignore_articles_in_artist_sorting={}\nsort_column={sort_column}\nsort_ascending={}\nsort_criteria={sort_criteria}\nlast_track_hex={last_track_hex}\nlast_position_ms={}\nsidebar_visible={}\nsidebar_selected_artist_hex={sidebar_selected_artist_hex}\nsidebar_selected_album_hex={sidebar_selected_album_hex}\nsidebar_selected_initial_hex={sidebar_selected_initial_hex}\nsidebar_expanded_artists_hex={sidebar_expanded_artists_hex}\nsidebar_scroll_value={sidebar_scroll_value}\nsidebar_special_selection={sidebar_special_selection}\ntrack_search_query_hex={track_search_query_hex}\ntrack_filter_artist_hex={track_filter_artist_hex}\ntrack_filter_album_hex={track_filter_album_hex}\ntrack_vertical_scroll={track_vertical_scroll}\ntrack_horizontal_scroll={track_horizontal_scroll}\nlibrary_view_saved={}\n",
            self.shuffle_enabled,
            self.right_timecode_remaining,
            self.auto_column_width,
            self.launch_fullscreen,
            self.alphabet_search_enabled,
            self.equalizer_enabled,
            equalizer_gains_db,
            self.replay_gain_prevent_clipping,
            self.balance_percent.clamp(-100, 100),
            self.mono_enabled,
            self.fade_pause_resume_enabled,
            self.fade_seek_enabled,
            self.ignore_articles_in_artist_sorting,
            self.sort_ascending,
            self.last_position_ms,
            self.sidebar_visible,
            self.library_view_saved,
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

fn parse_balance_percent(value: Option<&str>) -> i32 {
    value
        .and_then(|value| value.parse::<i32>().ok())
        .unwrap_or(0)
        .clamp(-100, 100)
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

fn parse_equalizer_preamp(value: Option<&str>) -> f32 {
    value
        .and_then(|value| value.parse::<f32>().ok())
        .filter(|gain| gain.is_finite())
        .unwrap_or(0.0)
        .clamp(-12.0, 12.0)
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

fn encode_text(value: &str) -> String {
    value
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn decode_text(encoded: &str) -> Option<String> {
    if encoded.len() % 2 != 0 || !encoded.bytes().all(|byte| byte.is_ascii_hexdigit()) {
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
    String::from_utf8(bytes).ok()
}

fn encode_optional_text(value: Option<&str>) -> String {
    value.map(encode_text).unwrap_or_else(|| "-".to_owned())
}

fn decode_optional_text(value: Option<&str>) -> Option<String> {
    let value = value?;
    if value == "-" {
        None
    } else {
        decode_text(value)
    }
}

fn encode_string_set(values: &HashSet<String>) -> String {
    if values.is_empty() {
        return "-".to_owned();
    }

    let mut values: Vec<_> = values.iter().collect();
    values.sort();
    values
        .into_iter()
        .map(|value| {
            if value.is_empty() {
                "~".to_owned()
            } else {
                encode_text(value)
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn decode_string_set(value: Option<&str>) -> HashSet<String> {
    let Some(value) = value.filter(|value| *value != "-") else {
        return HashSet::new();
    };

    value
        .split(',')
        .filter_map(|item| {
            if item == "~" {
                Some(String::new())
            } else {
                decode_text(item)
            }
        })
        .collect()
}

fn parse_nonnegative_f64(value: Option<&str>) -> f64 {
    value
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite())
        .unwrap_or(0.0)
        .max(0.0)
}

fn sanitize_scroll_value(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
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
    fn library_view_text_encoding_round_trips_unicode_and_empty_strings() {
        let value = "Пошук — The Beatles";
        assert_eq!(
            super::decode_text(&super::encode_text(value)),
            Some(value.to_owned())
        );
        assert_eq!(super::decode_text(""), Some(String::new()));
        assert_eq!(super::decode_optional_text(Some("-")), None);
        assert_eq!(super::decode_optional_text(Some("")), Some(String::new()));
    }

    #[test]
    fn expanded_artist_set_round_trips_and_preserves_unknown_artist_key() {
        use std::collections::HashSet;
        let values = HashSet::from([
            String::new(),
            "Metallica".to_owned(),
            "The Beatles".to_owned(),
        ]);
        let encoded = super::encode_string_set(&values);
        assert_eq!(super::decode_string_set(Some(&encoded)), values);
        assert!(super::decode_string_set(Some("-")).is_empty());
    }

    #[test]
    fn scroll_parser_rejects_invalid_and_negative_values() {
        assert_eq!(super::parse_nonnegative_f64(Some("123.5")), 123.5);
        assert_eq!(super::parse_nonnegative_f64(Some("-2")), 0.0);
        assert_eq!(super::parse_nonnegative_f64(Some("NaN")), 0.0);
        assert_eq!(super::parse_nonnegative_f64(None), 0.0);
    }

    #[test]
    fn balance_parser_defaults_to_center_and_clamps_extremes() {
        assert_eq!(super::parse_balance_percent(None), 0);
        assert_eq!(super::parse_balance_percent(Some("bad")), 0);
        assert_eq!(super::parse_balance_percent(Some("35")), 35);
        assert_eq!(super::parse_balance_percent(Some("-150")), -100);
        assert_eq!(super::parse_balance_percent(Some("150")), 100);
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

    #[test]
    fn equalizer_preamp_parser_defaults_and_clamps_values() {
        assert_eq!(super::parse_equalizer_preamp(None), 0.0);
        assert_eq!(super::parse_equalizer_preamp(Some("bad")), 0.0);
        assert_eq!(super::parse_equalizer_preamp(Some("NaN")), 0.0);
        assert_eq!(super::parse_equalizer_preamp(Some("3.5")), 3.5);
        assert_eq!(super::parse_equalizer_preamp(Some("-30")), -12.0);
        assert_eq!(super::parse_equalizer_preamp(Some("30")), 12.0);
    }
}
