use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::playback::RepeatMode;

const STATE_VERSION: &str = "1";

/// Persisted application preferences and the last playback position.
/// Add new long-lived UI/application settings here as the application grows.
#[derive(Clone, Debug)]
pub struct AppState {
    pub shuffle_enabled: bool,
    pub repeat_mode: RepeatMode,
    pub right_timecode_remaining: bool,
    pub auto_column_width: bool,
    pub launch_fullscreen: bool,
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

        let sort_column = values
            .get("sort_column")
            .copied()
            .filter(|value| {
                !value.is_empty()
                    && value.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
                    })
            })
            .map(str::to_owned);

        Self {
            shuffle_enabled: values.get("shuffle_enabled").copied() == Some("true"),
            repeat_mode,
            right_timecode_remaining: values.get("right_timecode_remaining").copied()
                == Some("true"),
            auto_column_width: values.get("auto_column_width").copied() == Some("true"),
            launch_fullscreen: values.get("launch_fullscreen").copied() == Some("true"),
            sort_column,
            sort_ascending: values.get("sort_ascending").copied() != Some("false"),
            last_track: values
                .get("last_track_hex")
                .and_then(|value| decode_path(value)),
            last_position_ms: values
                .get("last_position_ms")
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0),
        }
    }

    pub fn sort_state(&self) -> Option<(String, bool)> {
        self.sort_column
            .as_ref()
            .map(|column| (column.clone(), self.sort_ascending))
    }

    pub fn capture(
        &mut self,
        shuffle_enabled: bool,
        repeat_mode: RepeatMode,
        right_timecode_remaining: bool,
        sort_state: Option<(String, bool)>,
        last_track: Option<PathBuf>,
        last_position: Duration,
    ) {
        self.shuffle_enabled = shuffle_enabled;
        self.repeat_mode = repeat_mode;
        self.right_timecode_remaining = right_timecode_remaining;
        self.sort_column = sort_state.as_ref().map(|(column, _)| column.to_owned());
        self.sort_ascending = sort_state.map(|(_, ascending)| ascending).unwrap_or(true);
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
        let last_track_hex = self
            .last_track
            .as_deref()
            .map(encode_path)
            .unwrap_or_else(|| "-".to_owned());
        let contents = format!(
            "version={STATE_VERSION}\nshuffle_enabled={}\nrepeat_mode={repeat_mode}\nright_timecode_remaining={}\nauto_column_width={}\nlaunch_fullscreen={}\nsort_column={sort_column}\nsort_ascending={}\nlast_track_hex={last_track_hex}\nlast_position_ms={}\n",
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
