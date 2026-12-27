use std::collections::HashSet;
use std::fs;

use adw::prelude::*;
use adw::{gio, gtk};

use crate::media::library::TrackInfo;

#[derive(Clone, Debug, Default)]
pub struct LibrarySummary {
    artists: usize,
    albums: usize,
    tracks: usize,
    total_size: u64,
    total_duration: u64,
}

impl LibrarySummary {
    pub fn from_tracks(tracks: &[TrackInfo]) -> Self {
        let mut artists = HashSet::new();
        let mut albums = HashSet::new();
        let mut total_size = 0_u64;
        let mut total_duration = 0_u64;

        for track in tracks {
            let artist = track.artist.trim();
            if !artist.is_empty() {
                artists.insert(artist.to_lowercase());
            }

            let album = track.album.trim();
            if !album.is_empty() {
                let album_artist = track
                    .metadata
                    .get("album_artist")
                    .map(String::as_str)
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .unwrap_or(artist);
                albums.insert((album_artist.to_lowercase(), album.to_lowercase()));
            }

            if let Ok(metadata) = fs::metadata(&track.path) {
                total_size = total_size.saturating_add(metadata.len());
            }
            total_duration = total_duration.saturating_add(parse_duration(&track.duration));
        }

        Self {
            artists: artists.len(),
            albums: albums.len(),
            tracks: tracks.len(),
            total_size,
            total_duration,
        }
    }
}

#[derive(Clone)]
pub struct LibraryInfoPopover {
    button: gtk::MenuButton,
    artists_value: gtk::Label,
    albums_value: gtk::Label,
    tracks_value: gtk::Label,
    size_value: gtk::Label,
    duration_value: gtk::Label,
}

impl LibraryInfoPopover {
    pub fn new() -> Self {
        let icon_file = gio::File::for_path(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("data/icons/hicolor/scalable/actions/info-symbolic.svg"),
        );
        let icon = gtk::IconPaintable::for_file(&icon_file, 16, 1);
        let image = gtk::Image::from_paintable(Some(&icon));
        image.set_pixel_size(16);
        image.add_css_class("quiet-player-settings-icon");

        let button = gtk::MenuButton::new();
        button.set_child(Some(&image));
        button.set_has_frame(false);
        button.set_focusable(false);
        button.set_valign(gtk::Align::Center);
        button.add_css_class("flat");
        button.add_css_class("quiet-player-settings-button");
        button.add_css_class("quiet-player-library-info-button");
        crate::tooltips::set_tooltip_text(&button, Some("Відомості про фонотеку"));

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.add_css_class("quiet-player-popup-content");
        content.add_css_class("quiet-player-popup-content-wide");
        content.add_css_class("quiet-player-library-info-content");

        let (artists_row, artists_value) = Self::create_row("Виконавців:");
        let (albums_row, albums_value) = Self::create_row("Альбомів:");
        let (tracks_row, tracks_value) = Self::create_row("Треків:");
        content.append(&artists_row);
        content.append(&albums_row);
        content.append(&tracks_row);

        let separator = gtk::Separator::new(gtk::Orientation::Horizontal);
        separator.add_css_class("quiet-player-popup-separator");
        content.append(&separator);

        let (size_row, size_value) = Self::create_row("Загальний розмір:");
        let (duration_row, duration_value) = Self::create_row("Загальна тривалість:");
        content.append(&size_row);
        content.append(&duration_row);

        let popover = gtk::Popover::new();
        popover.add_css_class("quiet-player-popup");
        popover.set_position(gtk::PositionType::Top);
        popover.set_has_arrow(true);
        popover.set_autohide(true);
        popover.set_child(Some(&content));
        button.set_popover(Some(&popover));

        let result = Self {
            button,
            artists_value,
            albums_value,
            tracks_value,
            size_value,
            duration_value,
        };
        result.set_summary(&LibrarySummary::default());
        result
    }

    fn create_row(title: &str) -> (gtk::Box, gtk::Label) {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.add_css_class("quiet-player-library-info-row");
        row.set_hexpand(true);

        let label = gtk::Label::new(Some(title));
        label.set_xalign(0.0);
        label.set_hexpand(true);
        label.add_css_class("quiet-player-library-info-label");
        row.append(&label);

        let value = gtk::Label::new(Some("0"));
        value.set_xalign(1.0);
        value.set_halign(gtk::Align::End);
        value.add_css_class("quiet-player-library-info-value");
        row.append(&value);

        (row, value)
    }

    pub fn widget(&self) -> &gtk::MenuButton {
        &self.button
    }

    pub fn set_summary(&self, summary: &LibrarySummary) {
        self.artists_value.set_text(&format_count(summary.artists));
        self.albums_value.set_text(&format_count(summary.albums));
        self.tracks_value.set_text(&format_count(summary.tracks));
        self.size_value.set_text(&format_size(summary.total_size));
        self.duration_value
            .set_text(&format_total_duration(summary.total_duration));
    }
}

fn parse_duration(value: &str) -> u64 {
    let parts: Vec<_> = value.split(':').collect();
    match parts.as_slice() {
        [minutes, seconds] => match (minutes.parse::<u64>(), seconds.parse::<u64>()) {
            (Ok(minutes), Ok(seconds)) => minutes.saturating_mul(60).saturating_add(seconds),
            _ => 0,
        },
        [hours, minutes, seconds] => match (
            hours.parse::<u64>(),
            minutes.parse::<u64>(),
            seconds.parse::<u64>(),
        ) {
            (Ok(hours), Ok(minutes), Ok(seconds)) => hours
                .saturating_mul(3_600)
                .saturating_add(minutes.saturating_mul(60))
                .saturating_add(seconds),
            _ => 0,
        },
        _ => 0,
    }
}

fn format_count(value: usize) -> String {
    let digits = value.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, character) in digits.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            grouped.push('\u{202f}');
        }
        grouped.push(character);
    }
    grouped.chars().rev().collect()
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["Б", "КіБ", "МіБ", "ГіБ", "ТіБ", "ПіБ"];
    if bytes < 1_024 {
        return format!("{bytes} {}", UNITS[0]);
    }

    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1_024.0 && unit + 1 < UNITS.len() {
        value /= 1_024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit]).replace('.', ",")
}

fn format_total_duration(seconds: u64) -> String {
    let hours = seconds / 3_600;
    let minutes = (seconds % 3_600) / 60;
    let seconds = seconds % 60;
    format!("{hours}:{minutes:02}:{seconds:02}")
}
