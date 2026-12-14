use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use adw::gio;
use adw::gio::prelude::*;
use lofty::prelude::{Accessor, AudioFile, TaggedFileExt};
use lofty::probe::Probe;

#[derive(Clone, Debug)]
pub struct TrackInfo {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    pub album: String,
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
    let mut duration_seconds = 0_u64;

    if let Ok(tagged_file) = Probe::open(&path).and_then(|probe| probe.read()) {
        duration_seconds = tagged_file.properties().duration().as_secs();

        if let Some(tag) = tagged_file
            .primary_tag()
            .or_else(|| tagged_file.first_tag())
        {
            if let Some(value) = tag.title() {
                let value = value.trim();
                if !value.is_empty() {
                    title = value.to_owned();
                }
            }
            artist = tag
                .artist()
                .map(|value| value.trim().to_owned())
                .unwrap_or_default();
            album = tag
                .album()
                .map(|value| value.trim().to_owned())
                .unwrap_or_default();
        }
    }

    TrackInfo {
        path,
        title,
        artist,
        album,
        duration: format_duration(duration_seconds),
    }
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
