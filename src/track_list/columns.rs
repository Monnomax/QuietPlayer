use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::media::library::TrackInfo;

#[derive(Clone, Copy, Debug)]
pub struct ColumnSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub width: i32,
    pub right_align: bool,
}

pub const GROUPS: &[&str] = &[
    "Основні музичні теги",
    "Розширені теги та авторство",
    "Аудіо-характеристики",
    "Файлова система",
    "Бібліотека та статистика плеєра",
];

pub const COLUMNS: &[ColumnSpec] = &[
    // Основні музичні теги
    ColumnSpec {
        id: "title",
        label: "Назва",
        group: "Основні музичні теги",
        width: 340,
        right_align: false,
    },
    ColumnSpec {
        id: "artist",
        label: "Виконавець",
        group: "Основні музичні теги",
        width: 220,
        right_align: false,
    },
    ColumnSpec {
        id: "album_artist",
        label: "Виконавець альбому",
        group: "Основні музичні теги",
        width: 220,
        right_align: false,
    },
    ColumnSpec {
        id: "album",
        label: "Альбом",
        group: "Основні музичні теги",
        width: 200,
        right_align: false,
    },
    ColumnSpec {
        id: "track_number",
        label: "Номер треку",
        group: "Основні музичні теги",
        width: 110,
        right_align: true,
    },
    ColumnSpec {
        id: "disc_number",
        label: "Номер диска",
        group: "Основні музичні теги",
        width: 110,
        right_align: true,
    },
    ColumnSpec {
        id: "year_date",
        label: "Рік / дата виходу",
        group: "Основні музичні теги",
        width: 180,
        right_align: false,
    },
    ColumnSpec {
        id: "original_year",
        label: "Оригінальний рік",
        group: "Основні музичні теги",
        width: 180,
        right_align: false,
    },
    ColumnSpec {
        id: "genre",
        label: "Жанр",
        group: "Основні музичні теги",
        width: 160,
        right_align: false,
    },
    ColumnSpec {
        id: "duration",
        label: "Тривалість",
        group: "Основні музичні теги",
        width: 110,
        right_align: true,
    },
    // Розширені теги та авторство
    ColumnSpec {
        id: "composer",
        label: "Композитор",
        group: "Розширені теги та авторство",
        width: 200,
        right_align: false,
    },
    ColumnSpec {
        id: "lyricist",
        label: "Автор тексту",
        group: "Розширені теги та авторство",
        width: 200,
        right_align: false,
    },
    ColumnSpec {
        id: "conductor",
        label: "Диригент / оркестр",
        group: "Розширені теги та авторство",
        width: 240,
        right_align: false,
    },
    ColumnSpec {
        id: "remixer",
        label: "Реміксер",
        group: "Розширені теги та авторство",
        width: 180,
        right_align: false,
    },
    ColumnSpec {
        id: "producer",
        label: "Продюсер",
        group: "Розширені теги та авторство",
        width: 180,
        right_align: false,
    },
    ColumnSpec {
        id: "label",
        label: "Лейбл / видавець",
        group: "Розширені теги та авторство",
        width: 220,
        right_align: false,
    },
    ColumnSpec {
        id: "catalog_number",
        label: "Каталожний номер",
        group: "Розширені теги та авторство",
        width: 180,
        right_align: false,
    },
    ColumnSpec {
        id: "isrc",
        label: "ISRC",
        group: "Розширені теги та авторство",
        width: 150,
        right_align: false,
    },
    ColumnSpec {
        id: "language",
        label: "Мова",
        group: "Розширені теги та авторство",
        width: 140,
        right_align: false,
    },
    ColumnSpec {
        id: "mood",
        label: "Настрій / теги",
        group: "Розширені теги та авторство",
        width: 220,
        right_align: false,
    },
    ColumnSpec {
        id: "compilation",
        label: "Збірка",
        group: "Розширені теги та авторство",
        width: 150,
        right_align: false,
    },
    ColumnSpec {
        id: "comment",
        label: "Коментар",
        group: "Розширені теги та авторство",
        width: 240,
        right_align: false,
    },
    ColumnSpec {
        id: "lyrics",
        label: "Наявність тексту",
        group: "Розширені теги та авторство",
        width: 150,
        right_align: false,
    },
    ColumnSpec {
        id: "cover_art",
        label: "Наявність обкладинки",
        group: "Розширені теги та авторство",
        width: 180,
        right_align: false,
    },
    // Аудіо-характеристики
    ColumnSpec {
        id: "format",
        label: "Формат / кодек",
        group: "Аудіо-характеристики",
        width: 180,
        right_align: false,
    },
    ColumnSpec {
        id: "bitrate",
        label: "Бітрейт",
        group: "Аудіо-характеристики",
        width: 130,
        right_align: true,
    },
    ColumnSpec {
        id: "bitrate_mode",
        label: "Режим бітрейту",
        group: "Аудіо-характеристики",
        width: 170,
        right_align: false,
    },
    ColumnSpec {
        id: "sample_rate",
        label: "Частота дискретизації",
        group: "Аудіо-характеристики",
        width: 210,
        right_align: true,
    },
    ColumnSpec {
        id: "bit_depth",
        label: "Бітова глибина",
        group: "Аудіо-характеристики",
        width: 170,
        right_align: true,
    },
    ColumnSpec {
        id: "channels",
        label: "Канали",
        group: "Аудіо-характеристики",
        width: 130,
        right_align: false,
    },
    ColumnSpec {
        id: "bpm",
        label: "Темп",
        group: "Аудіо-характеристики",
        width: 110,
        right_align: true,
    },
    ColumnSpec {
        id: "initial_key",
        label: "Тональність",
        group: "Аудіо-характеристики",
        width: 150,
        right_align: false,
    },
    ColumnSpec {
        id: "replaygain_track",
        label: "ReplayGain (Track)",
        group: "Аудіо-характеристики",
        width: 160,
        right_align: true,
    },
    ColumnSpec {
        id: "replaygain_album",
        label: "ReplayGain (Album)",
        group: "Аудіо-характеристики",
        width: 160,
        right_align: true,
    },
    ColumnSpec {
        id: "dynamic_range",
        label: "Динамічний діапазон",
        group: "Аудіо-характеристики",
        width: 180,
        right_align: true,
    },
    // Файлова система
    ColumnSpec {
        id: "file_name",
        label: "Ім'я файлу",
        group: "Файлова система",
        width: 240,
        right_align: false,
    },
    ColumnSpec {
        id: "extension",
        label: "Розширення",
        group: "Файлова система",
        width: 120,
        right_align: false,
    },
    ColumnSpec {
        id: "file_path",
        label: "Шлях до файлу",
        group: "Файлова система",
        width: 360,
        right_align: false,
    },
    ColumnSpec {
        id: "folder_name",
        label: "Папка",
        group: "Файлова система",
        width: 220,
        right_align: false,
    },
    ColumnSpec {
        id: "file_size",
        label: "Розмір файлу",
        group: "Файлова система",
        width: 140,
        right_align: true,
    },
    ColumnSpec {
        id: "date_created",
        label: "Дата створення",
        group: "Файлова система",
        width: 190,
        right_align: false,
    },
    ColumnSpec {
        id: "date_modified",
        label: "Дата зміни",
        group: "Файлова система",
        width: 190,
        right_align: false,
    },
    // Бібліотека та статистика плеєра
    ColumnSpec {
        id: "playback_status",
        label: "Статус відтворення",
        group: "Бібліотека та статистика плеєра",
        width: 220,
        right_align: false,
    },
    ColumnSpec {
        id: "rating",
        label: "Рейтинг",
        group: "Бібліотека та статистика плеєра",
        width: 120,
        right_align: false,
    },
    ColumnSpec {
        id: "favorite",
        label: "Улюблене",
        group: "Бібліотека та статистика плеєра",
        width: 170,
        right_align: false,
    },
    ColumnSpec {
        id: "play_count",
        label: "Кількість відтворень",
        group: "Бібліотека та статистика плеєра",
        width: 200,
        right_align: true,
    },
    ColumnSpec {
        id: "skip_count",
        label: "Кількість пропусків",
        group: "Бібліотека та статистика плеєра",
        width: 200,
        right_align: true,
    },
    ColumnSpec {
        id: "last_played",
        label: "Останнє відтворення",
        group: "Бібліотека та статистика плеєра",
        width: 220,
        right_align: false,
    },
    ColumnSpec {
        id: "date_added",
        label: "Дата додавання",
        group: "Бібліотека та статистика плеєра",
        width: 190,
        right_align: false,
    },
    ColumnSpec {
        id: "playlist_index",
        label: "Номер у плейлисті",
        group: "Бібліотека та статистика плеєра",
        width: 170,
        right_align: true,
    },
];

pub const MIN_COLUMN_WIDTH: i32 = 60;
pub const MAX_COLUMN_WIDTH: i32 = 900;

/// Loads custom column widths. Missing or invalid entries use ColumnSpec defaults.
pub fn load_column_widths() -> HashMap<String, i32> {
    let Ok(contents) = fs::read_to_string(column_widths_file()) else {
        return HashMap::new();
    };

    let mut widths = HashMap::new();
    for line in contents.lines() {
        let Some((id, value)) = line.split_once('=') else {
            continue;
        };
        let id = id.trim();
        let Ok(width) = value.trim().parse::<i32>() else {
            continue;
        };
        if COLUMNS.iter().any(|column| column.id == id) {
            widths.insert(
                id.to_owned(),
                width.clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH),
            );
        }
    }
    widths
}

pub fn column_width(column: &ColumnSpec, widths: &HashMap<String, i32>) -> i32 {
    widths
        .get(column.id)
        .copied()
        .unwrap_or(column.width)
        .max(MIN_COLUMN_WIDTH)
}

/// Saves widths in column-definition order using an atomic replacement.
pub fn save_column_widths(widths: &HashMap<String, i32>) -> io::Result<()> {
    let file = column_widths_file();
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut contents = String::new();
    for column in COLUMNS {
        if let Some(width) = widths.get(column.id) {
            contents.push_str(&format!(
                "{}={}\n",
                column.id,
                (*width).clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH)
            ));
        }
    }

    let temporary = file.with_extension("txt.tmp");
    fs::write(&temporary, contents)?;
    if let Err(error) = fs::rename(&temporary, &file) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    Ok(())
}

fn column_widths_file() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("quiet-player").join("column-widths.txt")
}

pub fn default_visible_columns() -> Vec<String> {
    ["title", "artist", "album", "duration"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

pub fn load_visible_columns() -> Vec<String> {
    let Ok(contents) = fs::read_to_string(columns_file()) else {
        return default_visible_columns();
    };

    // The file contains borrowed &str values; keep the destination type explicit
    // so Rust can infer the collection before the first push.
    let mut visible: Vec<String> = Vec::new();
    for id in contents
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        if COLUMNS.iter().any(|column| column.id == id)
            && !visible.iter().any(|existing| existing.as_str() == id)
        {
            visible.push(id.to_owned());
        }
    }

    if visible.is_empty() {
        default_visible_columns()
    } else {
        // The saved file is ordered exactly as the user arranged the columns.
        visible
    }
}

pub fn save_visible_columns(visible: &[String]) -> io::Result<()> {
    let file = columns_file();
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(file, visible.join("\n"))
}

/// Move a visible column to an insertion slot in the original list.
/// `insertion_index` ranges from 0 (before the first column) to `len` (after
/// the last column). The order of all other columns is preserved.
pub fn move_visible_column(
    visible: &mut Vec<String>,
    column_id: &str,
    insertion_index: usize,
) -> bool {
    let Some(source_index) = visible.iter().position(|id| id.as_str() == column_id) else {
        return false;
    };

    let mut reordered = visible.clone();
    let column = reordered.remove(source_index);
    let target_index = insertion_index.min(visible.len());
    let destination_index = (if target_index > source_index {
        target_index - 1
    } else {
        target_index
    })
    .min(reordered.len());

    if destination_index == source_index {
        return false;
    }

    reordered.insert(destination_index, column);
    *visible = reordered;
    true
}

/// Resolve visible column specifications in the persisted user-defined order.
pub fn visible_specs(visible: &[String]) -> Vec<&'static ColumnSpec> {
    visible
        .iter()
        .filter_map(|id| COLUMNS.iter().find(|column| column.id == id.as_str()))
        .collect()
}

pub fn column_value(track: &TrackInfo, id: &str) -> String {
    match id {
        "title" => track.title.clone(),
        "artist" => track.artist.clone(),
        "album" => track.album.clone(),
        "track_number" => track
            .track_number
            .map(|number| number.to_string())
            .unwrap_or_else(|| "—".to_owned()),
        "disc_number" => track
            .disc_number
            .map(|number| number.to_string())
            .unwrap_or_else(|| "—".to_owned()),
        "duration" => track.duration.clone(),
        "file_name" => track
            .path
            .file_name()
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default(),
        "extension" => track
            .path
            .extension()
            .map(|value| format!(".{}", value.to_string_lossy()))
            .unwrap_or_default(),
        "file_path" => display_path(&track.path),
        "folder_name" => track
            .path
            .parent()
            .and_then(Path::file_name)
            .map(|value| value.to_string_lossy().into_owned())
            .unwrap_or_default(),
        "file_size" => fs::metadata(&track.path)
            .map(|metadata| format_file_size(metadata.len()))
            .unwrap_or_else(|_| "—".to_owned()),
        "format" => track
            .path
            .extension()
            .map(|value| value.to_string_lossy().to_ascii_uppercase())
            .unwrap_or_else(|| "—".to_owned()),
        "compilation" => track
            .metadata
            .get(id)
            .map(|value| match value.trim() {
                "1" | "true" | "TRUE" => "Так".to_owned(),
                "0" | "false" | "FALSE" => "Ні".to_owned(),
                other => other.to_owned(),
            })
            .unwrap_or_else(|| "—".to_owned()),
        _ => track
            .metadata
            .get(id)
            .cloned()
            .unwrap_or_else(|| "—".to_owned()),
    }
}

pub fn compare_tracks(left: &TrackInfo, right: &TrackInfo, id: &str) -> Ordering {
    match id {
        "track_number" => left.track_number.cmp(&right.track_number),
        "disc_number" => left.disc_number.cmp(&right.disc_number),
        "duration" => match (
            parse_duration(&left.duration),
            parse_duration(&right.duration),
        ) {
            (Some(left), Some(right)) => left.cmp(&right),
            _ => natural_cmp(&column_value(left, id), &column_value(right, id)),
        },
        "file_size" => match (
            fs::metadata(&left.path).map(|metadata| metadata.len()),
            fs::metadata(&right.path).map(|metadata| metadata.len()),
        ) {
            (Ok(left), Ok(right)) => left.cmp(&right),
            _ => natural_cmp(&column_value(left, id), &column_value(right, id)),
        },
        _ => natural_cmp(&column_value(left, id), &column_value(right, id)),
    }
}

// quiet-player-album-disc-track-sort
/// Sort a single selected column. Album sorting keeps tracks within each album
/// in natural playback order (disc, track, title, path).
// quiet-player-title-track-number-sort
/// Apply the selected direction to an ordinary comparison result.
fn apply_sort_direction(ordering: Ordering, ascending: bool) -> Ordering {
    if ascending {
        ordering
    } else {
        ordering.reverse()
    }
}

/// The Title column represents playback order, not the text of the title:
/// disc number first, then numeric track number. Unnumbered tracks stay last
/// in either direction. The text title is only a deterministic tie-breaker.
fn compare_track_number_key(left: &TrackInfo, right: &TrackInfo, ascending: bool) -> Ordering {
    let disc_order = left
        .disc_number
        .unwrap_or(1)
        .cmp(&right.disc_number.unwrap_or(1));
    let disc_order = apply_sort_direction(disc_order, ascending);

    let track_order = compare_optional_track_numbers_for_direction(
        left.track_number,
        right.track_number,
        ascending,
    );

    let title_order = apply_sort_direction(natural_cmp(&left.title, &right.title), ascending);

    disc_order
        .then(track_order)
        .then(title_order)
        .then_with(|| left.path.cmp(&right.path))
}

fn compare_optional_track_numbers_for_direction(
    left: Option<u32>,
    right: Option<u32>,
    ascending: bool,
) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => apply_sort_direction(left.cmp(&right), ascending),
        // Keep unnumbered tracks at the end for both directions.
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Sort one selected column. Album sorts by release year and keeps tracks
/// inside an album in ascending playback order. Title sorts by disc/track no.
#[cfg(test)]
pub fn compare_tracks_for_sort(
    left: &TrackInfo,
    right: &TrackInfo,
    id: &str,
    ascending: bool,
) -> Ordering {
    compare_tracks_for_sort_with_options(left, right, id, ascending, false)
}

fn compare_tracks_for_sort_with_options(
    left: &TrackInfo,
    right: &TrackInfo,
    id: &str,
    ascending: bool,
    ignore_articles: bool,
) -> Ordering {
    match id {
        "title" => compare_track_number_key(left, right, ascending),
        "album" => compare_album_group_key(left, right, ascending, ignore_articles)
            .then_with(|| {
                left.disc_number
                    .unwrap_or(1)
                    .cmp(&right.disc_number.unwrap_or(1))
            })
            .then_with(|| compare_optional_track_numbers(left.track_number, right.track_number))
            .then_with(|| natural_cmp(&left.title, &right.title))
            .then_with(|| left.path.cmp(&right.path)),
        "artist" | "album_artist" => apply_sort_direction(
            compare_artist_columns(left, right, id, ignore_articles),
            ascending,
        ),
        _ => apply_sort_direction(compare_tracks(left, right, id), ascending),
    }
}

/// Compare ordered criteria one at a time. Each key resolves only its own
/// field; this lets Title refine an already-matched Artist and Album group.
#[cfg(test)]
pub fn compare_tracks_for_sort_criteria(
    left: &TrackInfo,
    right: &TrackInfo,
    criteria: &[(String, bool)],
) -> Ordering {
    compare_tracks_for_sort_criteria_with_options(left, right, criteria, false)
}

pub fn compare_tracks_for_sort_criteria_with_options(
    left: &TrackInfo,
    right: &TrackInfo,
    criteria: &[(String, bool)],
    ignore_articles: bool,
) -> Ordering {
    if criteria.len() == 1 {
        let (column, ascending) = &criteria[0];
        return compare_tracks_for_sort_with_options(
            left,
            right,
            column,
            *ascending,
            ignore_articles,
        );
    }

    for (column, ascending) in criteria {
        let ordering = match column.as_str() {
            "album" => compare_album_group_key(left, right, *ascending, ignore_articles),
            "title" => compare_track_number_key(left, right, *ascending),
            "artist" | "album_artist" => apply_sort_direction(
                compare_artist_columns(left, right, column, ignore_articles),
                *ascending,
            ),
            _ => apply_sort_direction(compare_tracks(left, right, column), *ascending),
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }

    Ordering::Equal
}

fn compare_artist_columns(
    left: &TrackInfo,
    right: &TrackInfo,
    column: &str,
    ignore_articles: bool,
) -> Ordering {
    compare_artist_names_for_sort(
        &column_value(left, column),
        &column_value(right, column),
        ignore_articles,
    )
}

/// Shared artist-name comparator used by both the track table and SideBar.
pub fn compare_artist_names_for_sort(left: &str, right: &str, ignore_articles: bool) -> Ordering {
    natural_cmp(
        artist_sort_value(left, ignore_articles),
        artist_sort_value(right, ignore_articles),
    )
}

pub(crate) fn artist_sort_value(value: &str, ignore_articles: bool) -> &str {
    if !ignore_articles {
        return value;
    }

    let trimmed = value.trim_start();
    if trimmed
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("the "))
    {
        trimmed[4..].trim_start()
    } else if trimmed
        .get(..2)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("a "))
    {
        trimmed[2..].trim_start()
    } else {
        value
    }
}

/// Return the initial used by artist sorting, including optional article removal.
pub(crate) fn artist_initial_for_sort(value: &str, ignore_articles: bool) -> Option<String> {
    artist_sort_value(value, ignore_articles)
        .trim()
        .chars()
        .find(|character| character.is_alphanumeric())
        .map(|character| character.to_uppercase().collect())
}

/// Album groups use release year first; undated albums stay last in either
/// direction. Equal years are resolved alphabetically by Album Artist and title.
fn compare_album_group_key(
    left: &TrackInfo,
    right: &TrackInfo,
    ascending: bool,
    ignore_articles: bool,
) -> Ordering {
    let year_order = match (release_year_for_sort(left), release_year_for_sort(right)) {
        (Some(left_year), Some(right_year)) => {
            let ordering = left_year.cmp(&right_year);
            if ascending {
                ordering
            } else {
                ordering.reverse()
            }
        }
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    };

    year_order
        .then_with(|| {
            compare_artist_names_for_sort(
                album_artist_for_sort(left),
                album_artist_for_sort(right),
                ignore_articles,
            )
        })
        .then_with(|| natural_cmp(&left.album, &right.album))
}

fn album_artist_for_sort(track: &TrackInfo) -> &str {
    track
        .metadata
        .get("album_artist")
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(track.artist.as_str())
}

// Extract the first plausible four-digit year from values such as 1998 or 1998-10-05.
// Delimiters are ignored, so common ISO dates and locale-specific date strings work too.
fn release_year_for_sort(track: &TrackInfo) -> Option<u32> {
    let value = track.metadata.get("year_date")?;

    value
        .split(|character: char| !character.is_ascii_digit())
        .find_map(|part| {
            if part.len() != 4 {
                return None;
            }

            let year = part.parse::<u32>().ok()?;
            (1000..=2999).contains(&year).then_some(year)
        })
}

fn compare_optional_track_numbers(left: Option<u32>, right: Option<u32>) -> Ordering {
    match (left, right) {
        (Some(left), Some(right)) => left.cmp(&right),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn parse_duration(value: &str) -> Option<u64> {
    let mut total = 0_u64;
    let mut parts = value.split(':').peekable();
    while let Some(part) = parts.next() {
        total = total
            .checked_mul(60)?
            .checked_add(part.parse::<u64>().ok()?)?;
    }
    Some(total)
}

fn natural_cmp(left: &str, right: &str) -> Ordering {
    let left = left.to_lowercase();
    let right = right.to_lowercase();
    let left_bytes = left.as_bytes();
    let right_bytes = right.as_bytes();
    let (mut left_index, mut right_index) = (0, 0);

    while left_index < left_bytes.len() && right_index < right_bytes.len() {
        if left_bytes[left_index].is_ascii_digit() && right_bytes[right_index].is_ascii_digit() {
            let left_start = left_index;
            let right_start = right_index;
            while left_index < left_bytes.len() && left_bytes[left_index].is_ascii_digit() {
                left_index += 1;
            }
            while right_index < right_bytes.len() && right_bytes[right_index].is_ascii_digit() {
                right_index += 1;
            }

            let left_digits = &left[left_start..left_index];
            let right_digits = &right[right_start..right_index];
            let left_significant = left_digits.trim_start_matches('0');
            let right_significant = right_digits.trim_start_matches('0');

            let numeric_order = left_significant
                .len()
                .cmp(&right_significant.len())
                .then_with(|| left_significant.cmp(right_significant));
            if numeric_order != Ordering::Equal {
                return numeric_order;
            }

            let leading_zero_order = left_digits.len().cmp(&right_digits.len());
            if leading_zero_order != Ordering::Equal {
                return leading_zero_order;
            }
            continue;
        }

        let left_char = left[left_index..]
            .chars()
            .next()
            .expect("valid UTF-8 boundary");
        let right_char = right[right_index..]
            .chars()
            .next()
            .expect("valid UTF-8 boundary");
        let character_order = left_char.cmp(&right_char);
        if character_order != Ordering::Equal {
            return character_order;
        }
        left_index += left_char.len_utf8();
        right_index += right_char.len_utf8();
    }

    match (
        left_index < left_bytes.len(),
        right_index < right_bytes.len(),
    ) {
        (false, false) => Ordering::Equal,
        (false, true) => Ordering::Less,
        (true, false) => Ordering::Greater,
        (true, true) => Ordering::Equal,
    }
}

fn display_path(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        if let Ok(relative) = path.strip_prefix(&home) {
            return format!("~/{}", relative.display());
        }
    }
    path.to_string_lossy().into_owned()
}

fn format_file_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.2} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.0} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

fn columns_file() -> PathBuf {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("quiet-player").join("visible-columns.txt")
}

#[cfg(test)]
mod track_disc_number_tests {
    use super::{
        column_value, compare_tracks, compare_tracks_for_sort, move_visible_column, visible_specs,
    };
    use crate::media::library::TrackInfo;
    use std::cmp::Ordering;
    use std::path::PathBuf;

    fn track(track_number: Option<u32>, disc_number: Option<u32>) -> TrackInfo {
        TrackInfo {
            path: PathBuf::from("/tmp/quiet-player-test.flac"),
            title: "Test".to_owned(),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
            track_number,
            disc_number,
            metadata: std::collections::HashMap::new(),
            duration: "1:00".to_owned(),
        }
    }

    #[test]
    fn track_and_disc_number_columns_display_values() {
        let item = track(Some(12), Some(2));
        assert_eq!(column_value(&item, "track_number"), "12");
        assert_eq!(column_value(&item, "disc_number"), "2");
    }

    #[test]
    fn missing_track_and_disc_numbers_display_a_dash() {
        let item = track(None, None);
        assert_eq!(column_value(&item, "track_number"), "—");
        assert_eq!(column_value(&item, "disc_number"), "—");
    }

    #[test]
    fn generic_metadata_columns_display_collected_values() {
        let mut item = track(Some(12), Some(2));
        item.metadata
            .insert("album_artist".to_owned(), "Album Artist".to_owned());
        item.metadata.insert("genre".to_owned(), "Rock".to_owned());
        item.metadata
            .insert("bitrate".to_owned(), "320 kb/s".to_owned());
        item.metadata.insert("lyrics".to_owned(), "Так".to_owned());
        assert_eq!(column_value(&item, "album_artist"), "Album Artist");
        assert_eq!(column_value(&item, "genre"), "Rock");
        assert_eq!(column_value(&item, "bitrate"), "320 kb/s");
        assert_eq!(column_value(&item, "lyrics"), "Так");
    }

    #[test]
    fn compilation_flag_is_localized() {
        let mut item = track(None, None);
        item.metadata
            .insert("compilation".to_owned(), "1".to_owned());
        assert_eq!(column_value(&item, "compilation"), "Так");
        item.metadata
            .insert("compilation".to_owned(), "0".to_owned());
        assert_eq!(column_value(&item, "compilation"), "Ні");
    }

    #[test]
    fn track_and_disc_numbers_sort_numerically() {
        let two = track(Some(2), Some(2));
        let ten = track(Some(10), Some(10));
        assert_eq!(compare_tracks(&two, &ten, "track_number"), Ordering::Less);
        assert_eq!(compare_tracks(&two, &ten, "disc_number"), Ordering::Less);
    }

    fn album_track(
        album_artist: &str,
        album: &str,
        disc_number: Option<u32>,
        track_number: Option<u32>,
        title: &str,
    ) -> TrackInfo {
        let mut item = track(track_number, disc_number);
        item.title = title.to_owned();
        item.artist = album_artist.to_owned();
        item.album = album.to_owned();
        item.metadata
            .insert("album_artist".to_owned(), album_artist.to_owned());
        item
    }

    #[test]
    fn album_sort_uses_disc_and_track_numbers_instead_of_title_order() {
        let mut tracks = vec![
            album_track("The Band", "A Great Album", Some(2), Some(1), "Second Disc"),
            album_track("The Band", "A Great Album", Some(1), Some(10), "Track Ten"),
            album_track("The Band", "A Great Album", Some(1), Some(2), "Track Two"),
        ];

        tracks.sort_by(|left, right| compare_tracks_for_sort(left, right, "album", true));

        let titles: Vec<&str> = tracks.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, vec!["Track Two", "Track Ten", "Second Disc"]);
    }

    #[test]
    fn descending_album_sort_does_not_reverse_track_order_inside_an_album() {
        let mut tracks = vec![
            album_track("The Band", "Alpha", Some(1), Some(1), "Alpha Track"),
            album_track("The Band", "Zulu", Some(2), Some(1), "Disc Two Track One"),
            album_track("The Band", "Zulu", Some(1), Some(10), "Track Ten"),
            album_track("The Band", "Zulu", Some(1), Some(2), "Track Two"),
        ];

        for item in &mut tracks {
            let year = if item.album == "Zulu" { "1990" } else { "1980" };
            item.metadata
                .insert("year_date".to_owned(), year.to_owned());
        }

        tracks.sort_by(|left, right| compare_tracks_for_sort(left, right, "album", false));

        let ordered: Vec<(&str, &str)> = tracks
            .iter()
            .map(|item| (item.album.as_str(), item.title.as_str()))
            .collect();
        assert_eq!(
            ordered,
            vec![
                ("Zulu", "Track Two"),
                ("Zulu", "Track Ten"),
                ("Zulu", "Disc Two Track One"),
                ("Alpha", "Alpha Track"),
            ]
        );
    }

    #[test]
    fn album_sort_uses_album_artist_as_a_tie_breaker_and_missing_disc_defaults_to_one() {
        let mut tracks = vec![
            album_track("B Artist", "Same Album", Some(1), Some(1), "B Artist Track"),
            album_track(
                "A Artist",
                "Same Album",
                Some(2),
                Some(1),
                "A Artist Disc Two",
            ),
            album_track("A Artist", "Same Album", None, Some(2), "A Artist Disc One"),
        ];

        tracks.sort_by(|left, right| compare_tracks_for_sort(left, right, "album", true));

        let ordered: Vec<(&str, &str)> = tracks
            .iter()
            .map(|item| (item.artist.as_str(), item.title.as_str()))
            .collect();
        assert_eq!(
            ordered,
            vec![
                ("A Artist", "A Artist Disc One"),
                ("A Artist", "A Artist Disc Two"),
                ("B Artist", "B Artist Track"),
            ]
        );
    }

    #[test]
    fn album_sort_places_tracks_without_track_numbers_after_numbered_tracks() {
        let mut tracks = vec![
            album_track("The Band", "Album", Some(1), None, "Unnumbered"),
            album_track("The Band", "Album", Some(1), Some(2), "Number Two"),
        ];

        tracks.sort_by(|left, right| compare_tracks_for_sort(left, right, "album", true));

        let titles: Vec<&str> = tracks.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(titles, vec!["Number Two", "Unnumbered"]);
    }

    #[test]
    fn visible_columns_keep_the_user_defined_order() {
        let visible = vec!["album".to_owned(), "title".to_owned(), "artist".to_owned()];
        let ids: Vec<&str> = visible_specs(&visible)
            .into_iter()
            .map(|column| column.id)
            .collect();
        assert_eq!(ids, vec!["album", "title", "artist"]);
    }

    #[test]
    fn visible_column_can_be_moved_to_another_position() {
        let mut visible = vec![
            "title".to_owned(),
            "artist".to_owned(),
            "album".to_owned(),
            "duration".to_owned(),
        ];

        assert!(move_visible_column(&mut visible, "duration", 1));
        assert_eq!(
            visible,
            vec![
                "title".to_owned(),
                "duration".to_owned(),
                "artist".to_owned(),
                "album".to_owned(),
            ],
        );

        let append_index = visible.len();
        assert!(move_visible_column(&mut visible, "title", append_index));
        assert_eq!(
            visible,
            vec![
                "duration".to_owned(),
                "artist".to_owned(),
                "album".to_owned(),
                "title".to_owned(),
            ],
        );
        assert!(!move_visible_column(&mut visible, "missing", 0));
    }
}

#[cfg(test)]
mod album_year_sort_tests {
    use super::{compare_tracks_for_sort, release_year_for_sort};
    use crate::media::library::TrackInfo;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn album_track(
        artist: &str,
        album: &str,
        year_date: Option<&str>,
        disc_number: Option<u32>,
        track_number: Option<u32>,
        title: &str,
    ) -> TrackInfo {
        let mut metadata = HashMap::new();
        metadata.insert("album_artist".to_owned(), artist.to_owned());
        if let Some(year) = year_date {
            metadata.insert("year_date".to_owned(), year.to_owned());
        }

        TrackInfo {
            path: PathBuf::from(format!("/tmp/{artist}-{album}-{title}.flac")),
            title: title.to_owned(),
            artist: artist.to_owned(),
            album: album.to_owned(),
            track_number,
            disc_number,
            metadata,
            duration: "1:00".to_owned(),
        }
    }

    #[test]
    fn ascending_album_sort_uses_year_artist_and_album_name() {
        let mut tracks = vec![
            album_track(
                "Artist B",
                "Beta",
                Some("1990-01-02"),
                Some(1),
                Some(1),
                "B",
            ),
            album_track("Artist A", "Zulu", Some("1990"), Some(1), Some(1), "Z"),
            album_track(
                "Artist A",
                "Alpha",
                Some("1990-12-30"),
                Some(1),
                Some(1),
                "A",
            ),
            album_track("Artist A", "Older", Some("1988"), Some(1), Some(1), "O"),
        ];

        tracks.sort_by(|left, right| compare_tracks_for_sort(left, right, "album", true));

        let ordered: Vec<(&str, &str)> = tracks
            .iter()
            .map(|item| (item.artist.as_str(), item.album.as_str()))
            .collect();
        assert_eq!(
            ordered,
            vec![
                ("Artist A", "Older"),
                ("Artist A", "Alpha"),
                ("Artist A", "Zulu"),
                ("Artist B", "Beta"),
            ]
        );
    }

    #[test]
    fn descending_year_sort_keeps_disc_and_track_order_ascending() {
        let mut tracks = vec![
            album_track("The Band", "Older", Some("1987"), Some(1), Some(1), "Old"),
            album_track(
                "The Band",
                "Newer",
                Some("2020"),
                Some(2),
                Some(1),
                "Disc Two",
            ),
            album_track(
                "The Band",
                "Newer",
                Some("2020"),
                Some(1),
                Some(10),
                "Track Ten",
            ),
            album_track(
                "The Band",
                "Newer",
                Some("2020"),
                Some(1),
                Some(2),
                "Track Two",
            ),
        ];

        tracks.sort_by(|left, right| compare_tracks_for_sort(left, right, "album", false));

        let ordered: Vec<(&str, &str)> = tracks
            .iter()
            .map(|item| (item.album.as_str(), item.title.as_str()))
            .collect();
        assert_eq!(
            ordered,
            vec![
                ("Newer", "Track Two"),
                ("Newer", "Track Ten"),
                ("Newer", "Disc Two"),
                ("Older", "Old"),
            ]
        );
    }

    #[test]
    fn albums_without_a_year_stay_at_the_end_in_both_directions() {
        let mut tracks = vec![
            album_track("Artist", "No year", None, Some(1), Some(1), "Missing"),
            album_track("Artist", "New", Some("2020"), Some(1), Some(1), "New"),
            album_track("Artist", "Old", Some("1990"), Some(1), Some(1), "Old"),
        ];
        // An Original Year value alone must not be used as the album's release year.
        tracks[0]
            .metadata
            .insert("original_year".to_owned(), "1965".to_owned());

        tracks.sort_by(|left, right| compare_tracks_for_sort(left, right, "album", true));
        assert_eq!(
            tracks.last().map(|item| item.album.as_str()),
            Some("No year")
        );

        tracks.sort_by(|left, right| compare_tracks_for_sort(left, right, "album", false));
        assert_eq!(
            tracks.last().map(|item| item.album.as_str()),
            Some("No year")
        );
    }

    #[test]
    fn year_parser_accepts_years_and_full_dates_but_rejects_unusable_values() {
        let full_date = album_track("Artist", "Album", Some("1998-10-05"), None, None, "Track");
        let plain_year = album_track("Artist", "Album", Some("2004"), None, None, "Track");
        let invalid = album_track("Artist", "Album", Some("unknown"), None, None, "Track");

        assert_eq!(release_year_for_sort(&full_date), Some(1998));
        assert_eq!(release_year_for_sort(&plain_year), Some(2004));
        assert_eq!(release_year_for_sort(&invalid), None);
    }
}

#[cfg(test)]
mod multi_sort_tests {
    use super::compare_tracks_for_sort_criteria;
    use crate::media::library::TrackInfo;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn track(artist: &str, album: &str, year: &str, title: &str) -> TrackInfo {
        let mut metadata = HashMap::new();
        metadata.insert("album_artist".to_owned(), artist.to_owned());
        metadata.insert("year_date".to_owned(), year.to_owned());
        TrackInfo {
            path: PathBuf::from(format!("/tmp/{artist}-{album}-{title}.flac")),
            title: title.to_owned(),
            artist: artist.to_owned(),
            album: album.to_owned(),
            track_number: None,
            disc_number: None,
            metadata,
            duration: "1:00".to_owned(),
        }
    }

    #[test]
    fn artist_album_title_criteria_are_applied_in_priority_order() {
        let criteria = vec![
            ("artist".to_owned(), true),
            ("album".to_owned(), true),
            ("title".to_owned(), true),
        ];
        let mut tracks = vec![
            track("Artist B", "Later", "2015", "Second"),
            track("Artist A", "Newest", "2020", "Newest song"),
            track("Artist A", "Older", "1990", "Zulu"),
            track("Artist A", "Older", "1990", "Alpha"),
        ];

        tracks.sort_by(|left, right| compare_tracks_for_sort_criteria(left, right, &criteria));

        let actual: Vec<(&str, &str, &str)> = tracks
            .iter()
            .map(|item| {
                (
                    item.artist.as_str(),
                    item.album.as_str(),
                    item.title.as_str(),
                )
            })
            .collect();
        assert_eq!(
            actual,
            vec![
                ("Artist A", "Older", "Alpha"),
                ("Artist A", "Older", "Zulu"),
                ("Artist A", "Newest", "Newest song"),
                ("Artist B", "Later", "Second"),
            ]
        );
    }

    #[test]
    fn secondary_album_direction_does_not_reverse_primary_artist_order() {
        let criteria = vec![("artist".to_owned(), true), ("album".to_owned(), false)];
        let mut tracks = vec![
            track("Artist B", "Old", "1990", "B old"),
            track("Artist A", "Old", "1990", "A old"),
            track("Artist B", "New", "2020", "B new"),
            track("Artist A", "New", "2020", "A new"),
        ];

        tracks.sort_by(|left, right| compare_tracks_for_sort_criteria(left, right, &criteria));

        let actual: Vec<(&str, &str)> = tracks
            .iter()
            .map(|item| (item.artist.as_str(), item.album.as_str()))
            .collect();
        assert_eq!(
            actual,
            vec![
                ("Artist A", "New"),
                ("Artist A", "Old"),
                ("Artist B", "New"),
                ("Artist B", "Old"),
            ]
        );
    }
}

#[cfg(test)]
mod title_track_number_sort_tests {
    use super::{compare_tracks_for_sort, compare_tracks_for_sort_criteria};
    use crate::media::library::TrackInfo;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn track(title: &str, disc_number: Option<u32>, track_number: Option<u32>) -> TrackInfo {
        let mut metadata = HashMap::new();
        metadata.insert("album_artist".to_owned(), "Artist".to_owned());
        metadata.insert("year_date".to_owned(), "2000".to_owned());
        TrackInfo {
            path: PathBuf::from(format!("/tmp/{title}.flac")),
            title: title.to_owned(),
            artist: "Artist".to_owned(),
            album: "Parachutes".to_owned(),
            track_number,
            disc_number,
            metadata,
            duration: "1:00".to_owned(),
        }
    }

    #[test]
    fn title_column_sorts_numerically_by_track_number_not_alphabetically() {
        let mut tracks = vec![
            track("Track 10", Some(1), Some(10)),
            track("Track 2", Some(1), Some(2)),
            track("Track 1", Some(1), Some(1)),
        ];

        tracks.sort_by(|left, right| compare_tracks_for_sort(left, right, "title", true));

        let actual: Vec<&str> = tracks.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(actual, vec!["Track 1", "Track 2", "Track 10"]);
    }

    #[test]
    fn title_criterion_orders_tracks_inside_artist_and_album_groups() {
        let criteria = vec![
            ("artist".to_owned(), true),
            ("album".to_owned(), true),
            ("title".to_owned(), true),
        ];
        let mut tracks = vec![
            track("Track 10", Some(1), Some(10)),
            track("Track 2", Some(1), Some(2)),
            track("Disc Two Track 1", Some(2), Some(1)),
            track("Track 1", Some(1), Some(1)),
        ];

        tracks.sort_by(|left, right| compare_tracks_for_sort_criteria(left, right, &criteria));

        let actual: Vec<&str> = tracks.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(
            actual,
            vec!["Track 1", "Track 2", "Track 10", "Disc Two Track 1"]
        );
    }

    #[test]
    fn descending_title_sort_reverses_numbers_but_keeps_missing_numbers_last() {
        let criteria = vec![
            ("artist".to_owned(), true),
            ("album".to_owned(), true),
            ("title".to_owned(), false),
        ];
        let mut tracks = vec![
            track("Unnumbered", Some(1), None),
            track("Track 2", Some(1), Some(2)),
            track("Track 10", Some(1), Some(10)),
        ];

        tracks.sort_by(|left, right| compare_tracks_for_sort_criteria(left, right, &criteria));

        let actual: Vec<&str> = tracks.iter().map(|item| item.title.as_str()).collect();
        assert_eq!(actual, vec!["Track 10", "Track 2", "Unnumbered"]);
    }
}

#[cfg(test)]
mod artist_article_sort_tests {
    use super::{compare_artist_names_for_sort, compare_tracks_for_sort_criteria_with_options};
    use crate::media::library::TrackInfo;
    use std::cmp::Ordering;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn track(artist: &str, album_artist: &str, album: &str, genre: &str) -> TrackInfo {
        let mut metadata = HashMap::new();
        metadata.insert("album_artist".to_owned(), album_artist.to_owned());
        metadata.insert("year_date".to_owned(), "1990".to_owned());
        metadata.insert("genre".to_owned(), genre.to_owned());
        TrackInfo {
            path: PathBuf::from(format!("/tmp/{artist}-{album}.flac")),
            title: "Track".to_owned(),
            artist: artist.to_owned(),
            album: album.to_owned(),
            track_number: Some(1),
            disc_number: Some(1),
            metadata,
            duration: "1:00".to_owned(),
        }
    }

    #[test]
    fn track_artist_sort_ignores_only_leading_a_and_the_when_enabled() {
        let beatles = track("The Beatles", "The Beatles", "Shared", "Rock");
        let tribe = track(
            "A Tribe Called Quest",
            "A Tribe Called Quest",
            "Shared",
            "Rock",
        );
        let criteria = vec![("artist".to_owned(), true)];

        assert_eq!(
            compare_tracks_for_sort_criteria_with_options(&beatles, &tribe, &criteria, false),
            Ordering::Greater
        );
        assert_eq!(
            compare_tracks_for_sort_criteria_with_options(&beatles, &tribe, &criteria, true),
            Ordering::Less
        );
    }

    #[test]
    fn album_artist_column_uses_the_same_article_rule() {
        let beatles = track("Various", "The Beatles", "Shared", "Rock");
        let tribe = track("Various", "A Tribe Called Quest", "Shared", "Rock");
        let criteria = vec![("album_artist".to_owned(), true)];

        assert_eq!(
            compare_tracks_for_sort_criteria_with_options(&beatles, &tribe, &criteria, true),
            Ordering::Less
        );
    }

    #[test]
    fn album_sort_applies_article_rule_to_album_artist_tie_breaker() {
        let beatles = track("Various", "The Beatles", "Same Album", "Rock");
        let tribe = track("Various", "A Tribe Called Quest", "Same Album", "Rock");
        let criteria = vec![("album".to_owned(), true)];

        assert_eq!(
            compare_tracks_for_sort_criteria_with_options(&beatles, &tribe, &criteria, false),
            Ordering::Greater
        );
        assert_eq!(
            compare_tracks_for_sort_criteria_with_options(&beatles, &tribe, &criteria, true),
            Ordering::Less
        );
    }

    #[test]
    fn album_and_other_metadata_columns_are_not_article_normalized() {
        let left = track("Same Artist", "Same Artist", "The Album", "The Rock");
        let right = track("Same Artist", "Same Artist", "A Album", "A Rock");

        assert_eq!(
            compare_tracks_for_sort_criteria_with_options(
                &left,
                &right,
                &[("album".to_owned(), true)],
                true,
            ),
            Ordering::Greater
        );
        assert_eq!(
            compare_tracks_for_sort_criteria_with_options(
                &left,
                &right,
                &[("genre".to_owned(), true)],
                true,
            ),
            Ordering::Greater
        );
    }

    #[test]
    fn sidebar_artist_comparator_is_case_insensitive_and_requires_a_word_boundary() {
        assert_eq!(
            compare_artist_names_for_sort("the Beatles", "A Tribe Called Quest", true),
            Ordering::Less
        );
        assert_eq!(
            compare_artist_names_for_sort("Thelonious Monk", "Beatles", true),
            Ordering::Greater
        );
    }
}
