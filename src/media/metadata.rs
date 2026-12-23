use std::path::Path;

use lofty::file::TaggedFileExt;
use lofty::tag::{Accessor, ItemKey};

use crate::playback::ReplayGainInfo;

#[derive(Debug, Clone, Default)]
pub struct TrackMetadata {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artist_album: String,
    pub track_number: Option<u32>,
    pub replay_gain: ReplayGainInfo,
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
            replay_gain: ReplayGainInfo::default(),
        };
    };

    let replay_gain = ReplayGainInfo::from_tag_values(
        first_tag_value(&tagged_file, ItemKey::ReplayGainTrackGain),
        first_tag_value(&tagged_file, ItemKey::ReplayGainAlbumGain),
        first_tag_value(&tagged_file, ItemKey::ReplayGainTrackPeak),
        first_tag_value(&tagged_file, ItemKey::ReplayGainAlbumPeak),
    );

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
            replay_gain,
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
        replay_gain,
    }
}

fn first_tag_value(tagged_file: &lofty::file::TaggedFile, key: ItemKey) -> Option<&str> {
    tagged_file
        .primary_tag()
        .and_then(|tag| tag.get_string(key))
        .or_else(|| {
            tagged_file
                .tags()
                .iter()
                .find_map(|tag| tag.get_string(key))
        })
}
