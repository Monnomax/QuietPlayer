use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use adw::gio;
use adw::gio::prelude::*;
use lofty::prelude::{Accessor, AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::ItemKey;

#[derive(Clone, Debug)]
pub struct TrackInfo {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    /// Normalized metadata values keyed by the track-list column identifier.
    pub metadata: HashMap<String, String>,
    pub duration: String,
}

/// Recursively scans all configured library folders and reads basic audio tags.
/// This function is intended to run on a worker thread, not on GTK's main thread.
pub fn scan_library_sources() -> Vec<TrackInfo> {
    let mut paths = Vec::new();
    let mut seen = HashSet::new();

    for source in load_sources() {
        collect_audio_files(&source, &mut paths, &mut seen);
    }

    paths.sort_by_key(|path| path.to_string_lossy().to_lowercase());

    let mut tracks: Vec<TrackInfo> = paths.into_iter().map(read_track_info).collect();
    tracks.sort_by(|left, right| {
        left.title
            .to_lowercase()
            .cmp(&right.title.to_lowercase())
            .then_with(|| left.artist.to_lowercase().cmp(&right.artist.to_lowercase()))
            .then_with(|| left.path.cmp(&right.path))
    });
    tracks
}

/// Used by the UI to notice source additions/removals made in Settings.
pub fn library_sources_modified() -> Option<SystemTime> {
    fs::metadata(sources_file())
        .and_then(|metadata| metadata.modified())
        .ok()
}

fn sources_file() -> PathBuf {
    config_dir()
        .join("quiet-player")
        .join("library-sources.txt")
}

fn config_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(path);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config");
    }
    PathBuf::from(".")
}

fn load_sources() -> Vec<PathBuf> {
    let Ok(contents) = fs::read_to_string(sources_file()) else {
        return Vec::new();
    };

    let mut paths = Vec::new();
    for uri in contents
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        let Some(path) = gio::File::for_uri(uri).path() else {
            continue;
        };
        if path.is_dir() && !paths.iter().any(|existing| existing == &path) {
            paths.push(path);
        }
    }
    paths
}

fn collect_audio_files(root: &Path, output: &mut Vec<PathBuf>, seen: &mut HashSet<PathBuf>) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };

        // Do not follow symbolic links: this prevents loops and duplicate scans.
        if file_type.is_dir() {
            collect_audio_files(&path, output, seen);
        } else if file_type.is_file() && is_supported_audio_file(&path) {
            let unique_path = fs::canonicalize(&path).unwrap_or(path);
            if seen.insert(unique_path.clone()) {
                output.push(unique_path);
            }
        }
    }
}

fn is_supported_audio_file(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|value| value.to_str()) else {
        return false;
    };

    matches!(
        extension.to_ascii_lowercase().as_str(),
        "aac"
            | "aif"
            | "aiff"
            | "ape"
            | "dff"
            | "dsf"
            | "flac"
            | "m4a"
            | "m4b"
            | "mp3"
            | "mp4"
            | "mpc"
            | "oga"
            | "ogg"
            | "opus"
            | "spx"
            | "wav"
            | "wv"
    )
}

fn read_track_info(path: PathBuf) -> TrackInfo {
    let fallback_title = path
        .file_stem()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());

    let mut title = fallback_title;
    let mut artist = String::new();
    let mut album = String::new();
    let mut track_number = None;
    let mut disc_number = None;
    let mut duration_seconds = 0_u64;
    let mut metadata = HashMap::new();

    if let Ok(tagged_file) = Probe::open(&path).and_then(|probe| probe.read()) {
        let properties = tagged_file.properties();
        duration_seconds = properties.duration().as_secs();

        // Preserve the numeric fields used by the dedicated columns and sorting.
        track_number = tagged_file
            .primary_tag()
            .and_then(|tag| tag.track())
            .or_else(|| tagged_file.tags().iter().find_map(|tag| tag.track()));
        disc_number = tagged_file
            .primary_tag()
            .and_then(|tag| tag.disk())
            .or_else(|| tagged_file.tags().iter().find_map(|tag| tag.disk()));

        // Read the three common text fields with the same primary/secondary
        // fallback as the extended metadata fields.
        title = first_tag_value(&tagged_file, ItemKey::TrackTitle).unwrap_or(title);
        artist = first_tag_value(&tagged_file, ItemKey::TrackArtist).unwrap_or_default();
        album = first_tag_value(&tagged_file, ItemKey::AlbumTitle).unwrap_or_default();

        // One metadata collector for all tag-backed columns. Each field prefers
        // the primary tag and falls back to secondary tags when necessary.
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "album_artist",
            &[ItemKey::AlbumArtist],
        );
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "year_date",
            &[ItemKey::RecordingDate, ItemKey::ReleaseDate, ItemKey::Year],
        );
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "original_year",
            &[ItemKey::OriginalReleaseDate],
        );
        insert_tag_value(&mut metadata, &tagged_file, "genre", &[ItemKey::Genre]);
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "composer",
            &[ItemKey::Composer],
        );
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "lyricist",
            &[ItemKey::Lyricist],
        );
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "conductor",
            &[ItemKey::Conductor],
        );
        insert_tag_value(&mut metadata, &tagged_file, "remixer", &[ItemKey::Remixer]);
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "producer",
            &[ItemKey::Producer],
        );
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "label",
            &[ItemKey::Label, ItemKey::Publisher],
        );
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "catalog_number",
            &[ItemKey::CatalogNumber],
        );
        insert_tag_value(&mut metadata, &tagged_file, "isrc", &[ItemKey::Isrc]);
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "language",
            &[ItemKey::Language],
        );
        insert_tag_value(&mut metadata, &tagged_file, "mood", &[ItemKey::Mood]);
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "compilation",
            &[ItemKey::FlagCompilation],
        );
        insert_tag_value(&mut metadata, &tagged_file, "comment", &[ItemKey::Comment]);
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "bpm",
            &[ItemKey::Bpm, ItemKey::IntegerBpm],
        );
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "initial_key",
            &[ItemKey::InitialKey],
        );
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "replaygain_track",
            &[ItemKey::ReplayGainTrackGain],
        );
        insert_tag_value(
            &mut metadata,
            &tagged_file,
            "replaygain_album",
            &[ItemKey::ReplayGainAlbumGain],
        );

        // Existence columns are deliberately represented as Yes/No, not by
        // exposing the potentially very large lyrics or image payloads.
        let has_lyrics = has_tag_item(&tagged_file, ItemKey::Lyrics)
            || has_tag_item(&tagged_file, ItemKey::UnsyncLyrics);
        metadata.insert(
            "lyrics".to_owned(),
            if has_lyrics { "Так" } else { "Ні" }.to_owned(),
        );
        let has_cover_art = tagged_file.tags().iter().any(|tag| tag.picture_count() > 0);
        metadata.insert(
            "cover_art".to_owned(),
            if has_cover_art { "Так" } else { "Ні" }.to_owned(),
        );

        // Technical properties are supplied by Lofty separately from text tags.
        if let Some(value) = properties
            .audio_bitrate()
            .or_else(|| properties.overall_bitrate())
        {
            metadata.insert("bitrate".to_owned(), format!("{value} kb/s"));
        }
        if let Some(value) = properties.sample_rate() {
            metadata.insert("sample_rate".to_owned(), format!("{value} Hz"));
        }
        if let Some(value) = properties.bit_depth() {
            metadata.insert("bit_depth".to_owned(), format!("{value} bit"));
        }
        if let Some(value) = properties.channels() {
            metadata.insert("channels".to_owned(), value.to_string());
        }
    }

    TrackInfo {
        path,
        title,
        artist,
        album,
        track_number,
        disc_number,
        metadata,
        duration: format_duration(duration_seconds),
    }
}

fn insert_tag_value(
    output: &mut HashMap<String, String>,
    tagged_file: &lofty::file::TaggedFile,
    column_id: &str,
    keys: &[ItemKey],
) {
    if let Some(value) = keys
        .iter()
        .find_map(|key| first_tag_value(tagged_file, *key))
    {
        output.insert(column_id.to_owned(), value);
    }
}

fn has_tag_item(tagged_file: &lofty::file::TaggedFile, key: ItemKey) -> bool {
    tagged_file
        .primary_tag()
        .is_some_and(|tag| tag.get(key).is_some())
        || tagged_file.tags().iter().any(|tag| tag.get(key).is_some())
}

fn first_tag_value(tagged_file: &lofty::file::TaggedFile, key: ItemKey) -> Option<String> {
    let from_primary = tagged_file
        .primary_tag()
        .and_then(|tag| tag.get_string(key))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    from_primary.or_else(|| {
        tagged_file.tags().iter().find_map(|tag| {
            tag.get_string(key)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        })
    })
}

fn format_duration(seconds: u64) -> String {
    let hours = seconds / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let seconds = seconds % 60;

    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{}:{seconds:02}", minutes)
    }
}
