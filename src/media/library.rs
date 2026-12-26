use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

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

/// Current phase of the background library scan.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ScanPhase {
    #[default]
    Discovering,
    Indexing,
}

/// A cheap snapshot that the GTK main thread can poll while scanning.
#[derive(Clone, Debug, Default)]
pub struct ScanProgress {
    phase: ScanPhase,
    discovered: usize,
    processed: usize,
    total: usize,
    cached: usize,
}

impl ScanProgress {
    pub fn status_text(&self) -> String {
        match self.phase {
            ScanPhase::Discovering => {
                if self.discovered == 0 {
                    "Пошук аудіофайлів…".to_owned()
                } else {
                    format!("Пошук аудіофайлів… знайдено: {}", self.discovered)
                }
            }
            ScanPhase::Indexing => {
                let percent = if self.total == 0 {
                    100
                } else {
                    self.processed.saturating_mul(100) / self.total
                };
                format!(
                    "Індексування фонотеки: {} / {} ({}%) · із кешу: {}",
                    self.processed, self.total, percent, self.cached
                )
            }
        }
    }
}

#[derive(Clone)]
struct CachedTrack {
    size: u64,
    modified_ns: u128,
    track: TrackInfo,
}

/// Compatibility entry point for callers that do not need progress updates.
#[allow(dead_code)]
pub fn scan_library_sources() -> Vec<TrackInfo> {
    scan_library_sources_with_progress(|_| {})
}

/// Recursively scans configured folders, reuses unchanged cached metadata,
/// and reports progress. This function must run on a worker thread.
pub fn scan_library_sources_with_progress<F>(mut report: F) -> Vec<TrackInfo>
where
    F: FnMut(ScanProgress),
{
    let mut paths = Vec::new();
    let mut seen = HashSet::new();

    for source in load_sources() {
        if source.is_dir() {
            collect_audio_files(&source, &mut paths, &mut seen, &mut |discovered| {
                if discovered % 32 == 0 {
                    report(ScanProgress {
                        phase: ScanPhase::Discovering,
                        discovered,
                        ..ScanProgress::default()
                    });
                }
            });
        } else if source.is_file() && is_supported_audio_file(&source) {
            let unique_path = fs::canonicalize(&source).unwrap_or(source);
            if seen.insert(unique_path.clone()) {
                paths.push(unique_path);
                if paths.len() % 32 == 0 {
                    report(ScanProgress {
                        phase: ScanPhase::Discovering,
                        discovered: paths.len(),
                        ..ScanProgress::default()
                    });
                }
            }
        }
    }

    paths.sort_by_key(|path| path.to_string_lossy().to_lowercase());
    report(ScanProgress {
        phase: ScanPhase::Indexing,
        discovered: paths.len(),
        total: paths.len(),
        ..ScanProgress::default()
    });

    let old_cache = load_library_cache();
    let mut new_cache = HashMap::with_capacity(paths.len());
    let total = paths.len();
    let mut cached_count = 0_usize;
    let mut tracks = Vec::with_capacity(total);

    for (index, path) in paths.into_iter().enumerate() {
        let fingerprint = file_fingerprint(&path);
        let cached_track = fingerprint.and_then(|(size, modified_ns)| {
            old_cache
                .get(&path)
                .filter(|entry| entry.size == size && entry.modified_ns == modified_ns)
                .map(|entry| entry.track.clone())
        });

        let track = if let Some(track) = cached_track {
            cached_count += 1;
            track
        } else {
            read_track_info(path.clone())
        };

        if let Some((size, modified_ns)) = fingerprint {
            new_cache.insert(
                path,
                CachedTrack {
                    size,
                    modified_ns,
                    track: track.clone(),
                },
            );
        }
        tracks.push(track);

        let processed = index + 1;
        if processed % 16 == 0 || processed == total {
            report(ScanProgress {
                phase: ScanPhase::Indexing,
                discovered: total,
                processed,
                total,
                cached: cached_count,
            });
        }
    }

    save_library_cache(&new_cache);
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

/// Add local audio files and/or folders to the persistent library source list.
pub fn add_library_sources(paths: &[PathBuf]) -> Result<usize, String> {
    let mut sources = load_sources();
    let mut added = 0_usize;

    for requested in paths {
        let path = fs::canonicalize(requested).map_err(|error| {
            format!(
                "Не вдалося відкрити вибраний шлях '{}': {error}",
                requested.display()
            )
        })?;
        if !(path.is_dir() || (path.is_file() && is_supported_audio_file(&path))) {
            continue;
        }
        if !sources.iter().any(|existing| existing == &path) {
            sources.push(path);
            added += 1;
        }
    }

    if added == 0 {
        return Ok(0);
    }

    save_library_sources(&sources)
        .map_err(|error| format!("Не вдалося зберегти список джерел фонотеки: {error}"))?;
    Ok(added)
}

fn save_library_sources(paths: &[PathBuf]) -> std::io::Result<()> {
    let path = sources_file();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }

    let temporary = path.with_extension(format!("txt.{}.tmp", std::process::id()));
    let contents = paths
        .iter()
        .map(|source| gio::File::for_path(source).uri().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&temporary, contents)?;
    if let Err(error) = fs::rename(&temporary, &path) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

// quiet-player-library-cache-v1
fn library_cache_file() -> PathBuf {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .unwrap_or_else(|| PathBuf::from(".cache"));
    base.join("quiet-player").join("library-cache-v1.tsv")
}

fn file_fingerprint(path: &Path) -> Option<(u64, u128)> {
    let metadata = fs::metadata(path).ok()?;
    let modified = metadata.modified().ok()?;
    let modified_ns = modified.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some((metadata.len(), modified_ns))
}

fn encode_hex(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(value.len() * 2);
    for byte in value.as_bytes() {
        encoded.push(HEX[(byte >> 4) as usize] as char);
        encoded.push(HEX[(byte & 0x0f) as usize] as char);
    }
    encoded
}

fn decode_hex(value: &str) -> Option<String> {
    fn digit(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }

    let bytes = value.as_bytes();
    if bytes.len() % 2 != 0 {
        return None;
    }
    let mut decoded = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        decoded.push((digit(pair[0])? << 4) | digit(pair[1])?);
    }
    String::from_utf8(decoded).ok()
}

fn parse_optional_u32(value: &str) -> Option<Option<u32>> {
    if value == "-" {
        Some(None)
    } else {
        value.parse::<u32>().ok().map(Some)
    }
}

fn parse_cache_entry(line: &str) -> Option<(PathBuf, CachedTrack)> {
    let fields: Vec<&str> = line.split('\t').collect();
    if fields.len() < 10 {
        return None;
    }

    let path = PathBuf::from(decode_hex(fields[0])?);
    let size = fields[1].parse::<u64>().ok()?;
    let modified_ns = fields[2].parse::<u128>().ok()?;
    let track_number = parse_optional_u32(fields[3])?;
    let disc_number = parse_optional_u32(fields[4])?;
    let title = decode_hex(fields[5])?;
    let artist = decode_hex(fields[6])?;
    let album = decode_hex(fields[7])?;
    let duration = decode_hex(fields[8])?;
    let metadata_count = fields[9].parse::<usize>().ok()?;
    if fields.len() != 10 + metadata_count * 2 {
        return None;
    }

    let mut metadata = HashMap::with_capacity(metadata_count);
    for pair in fields[10..].chunks_exact(2) {
        metadata.insert(decode_hex(pair[0])?, decode_hex(pair[1])?);
    }

    let track = TrackInfo {
        path: path.clone(),
        title,
        artist,
        album,
        track_number,
        disc_number,
        metadata,
        duration,
    };
    Some((
        path,
        CachedTrack {
            size,
            modified_ns,
            track,
        },
    ))
}

fn load_library_cache() -> HashMap<PathBuf, CachedTrack> {
    let Ok(contents) = fs::read_to_string(library_cache_file()) else {
        return HashMap::new();
    };
    contents
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(parse_cache_entry)
        .collect()
}

fn serialize_cache_entry(entry: &CachedTrack) -> String {
    let mut fields = vec![
        encode_hex(&entry.track.path.to_string_lossy()),
        entry.size.to_string(),
        entry.modified_ns.to_string(),
        entry
            .track
            .track_number
            .map_or_else(|| "-".to_owned(), |value| value.to_string()),
        entry
            .track
            .disc_number
            .map_or_else(|| "-".to_owned(), |value| value.to_string()),
        encode_hex(&entry.track.title),
        encode_hex(&entry.track.artist),
        encode_hex(&entry.track.album),
        encode_hex(&entry.track.duration),
        entry.track.metadata.len().to_string(),
    ];

    let mut metadata: Vec<_> = entry.track.metadata.iter().collect();
    metadata.sort_unstable_by(|left, right| left.0.cmp(right.0));
    for (key, value) in metadata {
        fields.push(encode_hex(key));
        fields.push(encode_hex(value));
    }
    fields.join("\t")
}

fn save_library_cache(cache: &HashMap<PathBuf, CachedTrack>) {
    let path = library_cache_file();
    let Some(parent) = path.parent() else {
        return;
    };
    if fs::create_dir_all(parent).is_err() {
        return;
    }

    let temporary = path.with_extension(format!("tsv.{}.tmp", std::process::id()));
    let Ok(file) = fs::File::create(&temporary) else {
        return;
    };
    let mut writer = BufWriter::new(file);
    if writeln!(writer, "# Quiet Player library cache v1").is_err() {
        let _ = fs::remove_file(&temporary);
        return;
    }

    let mut entries: Vec<_> = cache.values().collect();
    entries.sort_unstable_by(|left, right| left.track.path.cmp(&right.track.path));
    for entry in entries {
        if writeln!(writer, "{}", serialize_cache_entry(entry)).is_err() {
            let _ = fs::remove_file(&temporary);
            return;
        }
    }
    if writer.flush().is_err() {
        let _ = fs::remove_file(&temporary);
        return;
    }
    drop(writer);

    if fs::rename(&temporary, &path).is_err() {
        let _ = fs::remove_file(&temporary);
    }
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
        let valid_source = path.is_dir() || (path.is_file() && is_supported_audio_file(&path));
        if valid_source && !paths.iter().any(|existing| existing == &path) {
            paths.push(path);
        }
    }
    paths
}

fn collect_audio_files<F>(
    root: &Path,
    output: &mut Vec<PathBuf>,
    seen: &mut HashSet<PathBuf>,
    on_discovered: &mut F,
) where
    F: FnMut(usize),
{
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
            collect_audio_files(&path, output, seen, on_discovered);
        } else if file_type.is_file() && is_supported_audio_file(&path) {
            let unique_path = fs::canonicalize(&path).unwrap_or(path);
            if seen.insert(unique_path.clone()) {
                output.push(unique_path);
                on_discovered(output.len());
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

pub(crate) fn read_track_info(path: PathBuf) -> TrackInfo {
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
            &[ItemKey::ReleaseDate, ItemKey::Year, ItemKey::RecordingDate],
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
