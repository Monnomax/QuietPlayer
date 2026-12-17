use std::path::Path;

use lofty::file::TaggedFileExt;
use lofty::tag::Accessor;

#[derive(Debug, Clone, Default)]
pub struct TrackMetadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artist_album: String,
    pub track_number: Option<u32>,
}

/// Read common tags. If the title tag is missing, use the file name.
pub fn read_track_metadata(path: &Path) -> TrackMetadata {
    let fallback_title = path
        .file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("Невідомий трек")
        .to_owned();

    let Ok(tagged_file) = lofty::read_from_path(path) else {
        return TrackMetadata {
            title: fallback_title,
            artist: String::new(),
            album: String::new(),
            artist_album: String::new(),
            track_number: None,
        };
    };

    let Some(tag) = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())
    else {
        return TrackMetadata {
            title: fallback_title,
            artist: String::new(),
            album: String::new(),
            artist_album: String::new(),
            track_number: None,
        };
    };

    let title = tag
        .title()
        .map(|value| value.into_owned())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(fallback_title);
    let artist = tag
        .artist()
        .map(|value| value.into_owned())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_default();
    let album = tag
        .album()
        .map(|value| value.into_owned())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_default();

    let track_number = tag.track();

    let artist_album = match (artist.as_str(), album.as_str()) {
        ("", "") => String::new(),
        (artist, "") => artist.to_owned(),
        ("", album) => album.to_owned(),
        (artist, album) => format!("{artist} - {album}"),
    };

    TrackMetadata {
        title,
        artist,
        album,
        artist_album,
        track_number,
    }
}
