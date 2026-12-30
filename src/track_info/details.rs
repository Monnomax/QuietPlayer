use super::*;

pub(super) fn append_field(
    grid: &gtk::Grid,
    row: &mut i32,
    title: &str,
    value: Option<&str>,
    field_class: &str,
) {
    let value = value.unwrap_or_default().trim();

    let label = gtk::Label::new(Some(title));
    label.set_xalign(1.0);
    label.set_halign(gtk::Align::Fill);
    label.set_valign(gtk::Align::Center);
    label.set_size_request(130, -1);
    label.set_width_chars(17);
    label.set_max_width_chars(17);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_tooltip_text(Some(title));
    label.add_css_class("quiet-player-track-info-label");
    grid.attach(&label, 0, *row, 1, 1);

    let value_entry = gtk::Entry::new();
    value_entry.set_text(value);
    value_entry.set_editable(true);
    value_entry.set_hexpand(true);
    value_entry.set_valign(gtk::Align::Center);
    value_entry.add_css_class("quiet-player-track-info-value-entry");
    value_entry.add_css_class(field_class);
    grid.attach(&value_entry, 1, *row, 1, 1);

    *row += 1;
}

pub(super) fn append_number_field(
    grid: &gtk::Grid,
    row: &mut i32,
    title: &str,
    field_prefix: &str,
    current: Option<u32>,
    total: Option<u32>,
) {
    let label = gtk::Label::new(Some(title));
    label.set_xalign(1.0);
    label.set_halign(gtk::Align::Fill);
    label.set_valign(gtk::Align::Center);
    label.set_size_request(130, -1);
    label.set_width_chars(17);
    label.set_max_width_chars(17);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_tooltip_text(Some(title));
    label.add_css_class("quiet-player-track-info-label");
    grid.attach(&label, 0, *row, 1, 1);

    let values = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    values.set_halign(gtk::Align::Start);
    values.set_valign(gtk::Align::Center);

    let current_entry = create_number_entry(current);
    current_entry.add_css_class(&format!(
        "quiet-player-track-info-details-{field_prefix}-current"
    ));
    values.append(&current_entry);

    let separator = gtk::Label::new(Some("/"));
    separator.set_xalign(0.5);
    separator.set_valign(gtk::Align::Center);
    values.append(&separator);

    let total_entry = create_number_entry(total);
    total_entry.add_css_class(&format!(
        "quiet-player-track-info-details-{field_prefix}-total"
    ));
    values.append(&total_entry);

    grid.attach(&values, 1, *row, 1, 1);
    *row += 1;
}

pub(super) fn read_number_totals(path: &std::path::Path) -> (Option<u32>, Option<u32>) {
    let Ok(tagged_file) = Probe::open(path).and_then(|probe| probe.read()) else {
        return (None, None);
    };

    let track_total = tagged_file
        .primary_tag()
        .and_then(|tag| tag.track_total())
        .or_else(|| tagged_file.tags().iter().find_map(|tag| tag.track_total()));
    let disc_total = tagged_file
        .primary_tag()
        .and_then(|tag| tag.disk_total())
        .or_else(|| tagged_file.tags().iter().find_map(|tag| tag.disk_total()));

    (track_total, disc_total)
}

pub(super) fn append_readonly_field(
    grid: &gtk::Grid,
    row: &mut i32,
    title: &str,
    value: Option<&str>,
) {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return;
    };

    let label = gtk::Label::new(Some(title));
    label.set_xalign(1.0);
    label.set_halign(gtk::Align::Fill);
    label.set_valign(gtk::Align::Start);
    label.set_size_request(130, -1);
    label.set_width_chars(17);
    label.set_max_width_chars(17);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_tooltip_text(Some(title));
    label.add_css_class("quiet-player-track-info-label");
    grid.attach(&label, 0, *row, 1, 1);

    let value_label = gtk::Label::new(Some(value));
    value_label.set_xalign(0.0);
    value_label.set_halign(gtk::Align::Fill);
    value_label.set_hexpand(true);
    value_label.set_valign(gtk::Align::Start);
    value_label.set_selectable(true);
    value_label.set_wrap(true);
    value_label.add_css_class("quiet-player-track-info-value");
    grid.attach(&value_label, 1, *row, 1, 1);

    *row += 1;
}

pub(super) fn metadata_value<'a>(track: &'a TrackInfo, key: &str) -> Option<&'a str> {
    track.metadata.get(key).map(String::as_str)
}

pub(super) fn find_details_entry(widget: &gtk::Widget, field_class: &str) -> Option<gtk::Entry> {
    if let Some(entry) = widget.downcast_ref::<gtk::Entry>() {
        if entry.has_css_class(field_class) {
            return Some(entry.clone());
        }
    }

    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(entry) = find_details_entry(&current, field_class) {
            return Some(entry);
        }
        child = current.next_sibling();
    }
    None
}

pub(super) fn read_details_entry(details_page: &gtk::Box, field_class: &str) -> Option<String> {
    let page_widget: gtk::Widget = details_page.clone().upcast();
    find_details_entry(&page_widget, field_class).map(|entry| entry.text().to_string())
}

pub(super) fn collect_details_edit_values(
    details_page: &gtk::Box,
) -> Option<TrackDetailsEditValues> {
    Some(TrackDetailsEditValues {
        title: read_details_entry(details_page, "quiet-player-track-info-details-title")?,
        artist: read_details_entry(details_page, "quiet-player-track-info-details-artist")?,
        album: read_details_entry(details_page, "quiet-player-track-info-details-album")?,
        album_artist: read_details_entry(
            details_page,
            "quiet-player-track-info-details-album-artist",
        )?,
        composer: read_details_entry(details_page, "quiet-player-track-info-details-composer")?,
        genre: read_details_entry(details_page, "quiet-player-track-info-details-genre")?,
        year: read_details_entry(details_page, "quiet-player-track-info-details-year")?,
        track_number: read_details_entry(
            details_page,
            "quiet-player-track-info-details-track-number-current",
        )?,
        track_total: read_details_entry(
            details_page,
            "quiet-player-track-info-details-track-number-total",
        )?,
        disc_number: read_details_entry(
            details_page,
            "quiet-player-track-info-details-disc-number-current",
        )?,
        disc_total: read_details_entry(
            details_page,
            "quiet-player-track-info-details-disc-number-total",
        )?,
        comment: read_details_entry(details_page, "quiet-player-track-info-details-comment")?,
    })
}

pub(super) fn update_track_info_save_button(
    lyrics_edit_state: &Rc<RefCell<Option<(PathBuf, String)>>>,
    details_edit_state: &Rc<RefCell<Option<(PathBuf, TrackDetailsEditValues)>>>,
    save_button_slot: &Rc<RefCell<Option<gtk::Button>>>,
) {
    let has_pending_changes =
        lyrics_edit_state.borrow().is_some() || details_edit_state.borrow().is_some();
    if let Some(button) = save_button_slot.borrow().as_ref() {
        button.set_sensitive(has_pending_changes);
    }
}

pub(super) fn install_details_editor_tracking(
    details_page: &gtk::Box,
    current_track_path: Rc<RefCell<PathBuf>>,
    lyrics_edit_state: Rc<RefCell<Option<(PathBuf, String)>>>,
    details_edit_state: Rc<RefCell<Option<(PathBuf, TrackDetailsEditValues)>>>,
    save_button_slot: Rc<RefCell<Option<gtk::Button>>>,
) {
    *details_edit_state.borrow_mut() = None;
    update_track_info_save_button(&lyrics_edit_state, &details_edit_state, &save_button_slot);

    let field_classes = [
        "quiet-player-track-info-details-title",
        "quiet-player-track-info-details-artist",
        "quiet-player-track-info-details-album",
        "quiet-player-track-info-details-album-artist",
        "quiet-player-track-info-details-composer",
        "quiet-player-track-info-details-genre",
        "quiet-player-track-info-details-year",
        "quiet-player-track-info-details-track-number-current",
        "quiet-player-track-info-details-track-number-total",
        "quiet-player-track-info-details-disc-number-current",
        "quiet-player-track-info-details-disc-number-total",
        "quiet-player-track-info-details-comment",
    ];

    let page_widget: gtk::Widget = details_page.clone().upcast();
    let audio_path = current_track_path.borrow().clone();

    for field_class in field_classes {
        let Some(entry) = find_details_entry(&page_widget, field_class) else {
            return;
        };
        let details_page_weak = details_page.downgrade();
        let audio_path = audio_path.clone();
        let lyrics_edit_state = Rc::clone(&lyrics_edit_state);
        let details_edit_state = Rc::clone(&details_edit_state);
        let save_button_slot = Rc::clone(&save_button_slot);

        entry.connect_changed(move |_| {
            let Some(details_page) = details_page_weak.upgrade() else {
                return;
            };
            if let Some(values) = collect_details_edit_values(&details_page) {
                *details_edit_state.borrow_mut() = Some((audio_path.clone(), values));
                update_track_info_save_button(
                    &lyrics_edit_state,
                    &details_edit_state,
                    &save_button_slot,
                );
            }
        });
    }
}

pub(super) fn build_details_page(track: &TrackInfo) -> gtk::ScrolledWindow {
    let (scrolled, grid) = create_info_grid();
    let mut row = 0;
    let (track_number_total, disc_number_total) = read_number_totals(&track.path);

    append_field(
        &grid,
        &mut row,
        "Пісня",
        Some(&track.title),
        "quiet-player-track-info-details-title",
    );
    append_field(
        &grid,
        &mut row,
        "Виконавець",
        Some(&track.artist),
        "quiet-player-track-info-details-artist",
    );
    append_field(
        &grid,
        &mut row,
        "Альбом",
        Some(&track.album),
        "quiet-player-track-info-details-album",
    );
    append_field(
        &grid,
        &mut row,
        "Виконавець альбому",
        metadata_value(track, "album_artist"),
        "quiet-player-track-info-details-album-artist",
    );
    append_field(
        &grid,
        &mut row,
        "Композитор",
        metadata_value(track, "composer"),
        "quiet-player-track-info-details-composer",
    );
    append_field(
        &grid,
        &mut row,
        "Жанр",
        metadata_value(track, "genre"),
        "quiet-player-track-info-details-genre",
    );
    append_field(
        &grid,
        &mut row,
        "Рік",
        metadata_value(track, "year_date"),
        "quiet-player-track-info-details-year",
    );
    append_number_field(
        &grid,
        &mut row,
        "Номер треку",
        "track-number",
        track.track_number,
        track_number_total,
    );
    append_number_field(
        &grid,
        &mut row,
        "Номер диску",
        "disc-number",
        track.disc_number,
        disc_number_total,
    );
    append_field(
        &grid,
        &mut row,
        "Коментар",
        metadata_value(track, "comment"),
        "quiet-player-track-info-details-comment",
    );

    scrolled
}

pub(super) fn build_file_page(track: &TrackInfo) -> gtk::ScrolledWindow {
    let (scrolled, grid) = create_info_grid();
    let mut row = 0;
    let filename = track
        .path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| track.path.to_string_lossy().into_owned());
    let location = track.path.to_string_lossy().into_owned();
    let format = track
        .path
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_uppercase())
        .unwrap_or_else(|| "Невідомий".to_owned());
    let size = fs::metadata(&track.path)
        .ok()
        .map(|metadata| format_size(metadata.len()))
        .unwrap_or_else(|| "Недоступно".to_owned());

    append_readonly_field(&grid, &mut row, "Назва файлу", Some(&filename));
    append_readonly_field(&grid, &mut row, "Формат", Some(&format));
    append_readonly_field(&grid, &mut row, "Розташування", Some(&location));
    append_readonly_field(&grid, &mut row, "Розмір", Some(&size));
    append_readonly_field(&grid, &mut row, "Тривалість", Some(&track.duration));
    append_readonly_field(&grid, &mut row, "Бітрейт", metadata_value(track, "bitrate"));
    append_readonly_field(
        &grid,
        &mut row,
        "Частота дискретизації",
        metadata_value(track, "sample_rate"),
    );
    append_readonly_field(
        &grid,
        &mut row,
        "Розрядність",
        metadata_value(track, "bit_depth"),
    );
    append_readonly_field(&grid, &mut row, "Канали", metadata_value(track, "channels"));
    append_readonly_field(
        &grid,
        &mut row,
        "Текст пісні",
        metadata_value(track, "lyrics"),
    );
    append_readonly_field(
        &grid,
        &mut row,
        "Обкладинка",
        metadata_value(track, "cover_art"),
    );

    scrolled
}

pub(super) fn create_details_temp_path(audio_path: &Path) -> Result<PathBuf, String> {
    let parent = audio_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = audio_path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("audio");
    let extension = audio_path.extension().and_then(|value| value.to_str());
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("Не вдалося отримати час для тимчасового файлу: {error}"))?
        .as_nanos();
    let name = match extension {
        Some(extension) => format!(
            ".{stem}.quiet-player-details-{}-{nonce}.{extension}",
            std::process::id()
        ),
        None => format!(
            ".{stem}.quiet-player-details-{}-{nonce}",
            std::process::id()
        ),
    };
    let temp_path = parent.join(name);
    fs::copy(audio_path, &temp_path)
        .map_err(|error| format!("Не вдалося створити тимчасову копію аудіофайлу: {error}"))?;
    Ok(temp_path)
}

pub(super) fn normalized_detail_text(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

pub(super) fn parse_detail_number(value: &str, field_name: &str) -> Result<Option<u32>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    let number = value.parse::<u32>().map_err(|_| {
        format!("Поле «{field_name}» має містити додатне ціле число або бути порожнім.")
    })?;
    if number == 0 {
        return Err(format!("Поле «{field_name}» має бути більшим за нуль."));
    }
    Ok(Some(number))
}

pub(super) fn insert_optional_detail_text(
    tag: &mut Tag,
    key: ItemKey,
    value: Option<String>,
    field_name: &str,
) -> Result<(), String> {
    if let Some(value) = value {
        if !tag.insert_text(key, value) {
            return Err(format!(
                "Формат цього аудіофайлу не підтримує запис поля «{field_name}»."
            ));
        }
    }
    Ok(())
}

pub(super) fn insert_optional_detail_number(
    tag: &mut Tag,
    key: ItemKey,
    value: Option<u32>,
    field_name: &str,
) -> Result<(), String> {
    if let Some(value) = value {
        if !tag.insert_text(key, value.to_string()) {
            return Err(format!(
                "Формат цього аудіофайлу не підтримує запис поля «{field_name}»."
            ));
        }
    }
    Ok(())
}

pub(super) fn first_details_tag_text<'a>(
    tagged_file: &'a lofty::file::TaggedFile,
    keys: &[ItemKey],
) -> Option<&'a str> {
    keys.iter().find_map(|key| {
        tagged_file
            .primary_tag()
            .and_then(|tag| tag.get_string(*key))
            .or_else(|| {
                tagged_file
                    .tags()
                    .iter()
                    .find_map(|tag| tag.get_string(*key))
            })
    })
}

/// Write all fields shown in the Details tab to a temporary copy. Every old
/// value for those fields is removed from all tags before the new values are
/// inserted into one writable tag, preventing a secondary tag from restoring
/// a value that the user cleared.
pub(super) fn update_track_details(
    audio_path: &Path,
    values: &TrackDetailsEditValues,
) -> Result<(), String> {
    let track_number = parse_detail_number(&values.track_number, "Номер треку")?;
    let track_total = parse_detail_number(&values.track_total, "Загальна кількість треків")?;
    let disc_number = parse_detail_number(&values.disc_number, "Номер диску")?;
    let disc_total = parse_detail_number(&values.disc_total, "Загальна кількість дисків")?;

    let expected_title = normalized_detail_text(&values.title);
    let expected_artist = normalized_detail_text(&values.artist);
    let expected_album = normalized_detail_text(&values.album);
    let expected_album_artist = normalized_detail_text(&values.album_artist);
    let expected_composer = normalized_detail_text(&values.composer);
    let expected_genre = normalized_detail_text(&values.genre);
    let expected_year = normalized_detail_text(&values.year);
    let expected_comment = normalized_detail_text(&values.comment);

    let audio_path = fs::canonicalize(audio_path)
        .map_err(|error| format!("Не вдалося визначити шлях до аудіофайлу: {error}"))?;
    let temp_path = create_details_temp_path(&audio_path)?;

    let result = (|| {
        let mut tagged_file = lofty::read_from_path(&temp_path)
            .map_err(|error| format!("Не вдалося прочитати метадані аудіофайлу: {error}"))?;

        let detail_keys = [
            ItemKey::TrackTitle,
            ItemKey::TrackArtist,
            ItemKey::AlbumTitle,
            ItemKey::AlbumArtist,
            ItemKey::Composer,
            ItemKey::Genre,
            ItemKey::ReleaseDate,
            ItemKey::Year,
            ItemKey::RecordingDate,
            ItemKey::TrackNumber,
            ItemKey::TrackTotal,
            ItemKey::DiscNumber,
            ItemKey::DiscTotal,
            ItemKey::Comment,
        ];

        let mut tag_types_to_update: Vec<_> = tagged_file
            .tags()
            .iter()
            .filter(|tag| detail_keys.iter().any(|key| tag.get(*key).is_some()))
            .map(|tag| tag.tag_type())
            .collect();

        let primary_tag_type = tagged_file.primary_tag_type();
        let write_tag_type = if tagged_file.tag_support(primary_tag_type).is_writable() {
            primary_tag_type
        } else {
            tagged_file
                .tags()
                .iter()
                .map(|tag| tag.tag_type())
                .find(|tag_type| tagged_file.tag_support(*tag_type).is_writable())
                .ok_or_else(|| {
                    "Формат цього аудіофайлу не має доступного для запису тегу.".to_owned()
                })?
        };

        if !tag_types_to_update.contains(&write_tag_type) {
            tag_types_to_update.push(write_tag_type);
        }

        for tag_type in &tag_types_to_update {
            if !tagged_file.tag_support(*tag_type).is_writable() {
                return Err(
                    "Один із тегів із властивостями вкладки «Деталі» не підтримує запис змін."
                        .to_owned(),
                );
            }
        }

        if tagged_file.tag(write_tag_type).is_none() {
            tagged_file.insert_tag(Tag::new(write_tag_type));
        }

        for tag_type in &tag_types_to_update {
            if let Some(tag) = tagged_file.tag_mut(*tag_type) {
                for key in &detail_keys {
                    tag.remove_key(*key);
                }
            }
        }

        let tag = tagged_file
            .tag_mut(write_tag_type)
            .ok_or_else(|| "Не вдалося підготувати тег для запису метаданих.".to_owned())?;

        insert_optional_detail_text(tag, ItemKey::TrackTitle, expected_title.clone(), "Пісня")?;
        insert_optional_detail_text(
            tag,
            ItemKey::TrackArtist,
            expected_artist.clone(),
            "Виконавець",
        )?;
        insert_optional_detail_text(tag, ItemKey::AlbumTitle, expected_album.clone(), "Альбом")?;
        insert_optional_detail_text(
            tag,
            ItemKey::AlbumArtist,
            expected_album_artist.clone(),
            "Виконавець альбому",
        )?;
        insert_optional_detail_text(
            tag,
            ItemKey::Composer,
            expected_composer.clone(),
            "Композитор",
        )?;
        insert_optional_detail_text(tag, ItemKey::Genre, expected_genre.clone(), "Жанр")?;
        if let Some(year) = expected_year.clone() {
            let inserted = tag.insert_text(ItemKey::RecordingDate, year.clone())
                || tag.insert_text(ItemKey::Year, year.clone())
                || tag.insert_text(ItemKey::ReleaseDate, year);
            if !inserted {
                return Err("Формат цього аудіофайлу не підтримує запис поля «Рік».".to_owned());
            }
        }
        insert_optional_detail_number(tag, ItemKey::TrackNumber, track_number, "Номер треку")?;
        insert_optional_detail_number(
            tag,
            ItemKey::TrackTotal,
            track_total,
            "Загальна кількість треків",
        )?;
        insert_optional_detail_number(tag, ItemKey::DiscNumber, disc_number, "Номер диску")?;
        insert_optional_detail_number(
            tag,
            ItemKey::DiscTotal,
            disc_total,
            "Загальна кількість дисків",
        )?;
        insert_optional_detail_text(tag, ItemKey::Comment, expected_comment.clone(), "Коментар")?;

        tagged_file
            .save_to_path(&temp_path, WriteOptions::default())
            .map_err(|error| format!("Не вдалося записати метадані аудіофайлу: {error}"))?;

        let verification = lofty::read_from_path(&temp_path)
            .map_err(|error| format!("Не вдалося перевірити оновлені метадані: {error}"))?;

        let text_checks = [
            (
                "Пісня",
                first_details_tag_text(&verification, &[ItemKey::TrackTitle]),
                expected_title.as_deref(),
            ),
            (
                "Виконавець",
                first_details_tag_text(&verification, &[ItemKey::TrackArtist]),
                expected_artist.as_deref(),
            ),
            (
                "Альбом",
                first_details_tag_text(&verification, &[ItemKey::AlbumTitle]),
                expected_album.as_deref(),
            ),
            (
                "Виконавець альбому",
                first_details_tag_text(&verification, &[ItemKey::AlbumArtist]),
                expected_album_artist.as_deref(),
            ),
            (
                "Композитор",
                first_details_tag_text(&verification, &[ItemKey::Composer]),
                expected_composer.as_deref(),
            ),
            (
                "Жанр",
                first_details_tag_text(&verification, &[ItemKey::Genre]),
                expected_genre.as_deref(),
            ),
            (
                "Рік",
                first_details_tag_text(
                    &verification,
                    &[ItemKey::ReleaseDate, ItemKey::Year, ItemKey::RecordingDate],
                ),
                expected_year.as_deref(),
            ),
            (
                "Коментар",
                first_details_tag_text(&verification, &[ItemKey::Comment]),
                expected_comment.as_deref(),
            ),
        ];
        for (field_name, actual, expected) in text_checks {
            if actual != expected {
                return Err(format!(
                    "Перевірка не підтвердила збереження поля «{field_name}»."
                ));
            }
        }

        let actual_track_number = verification
            .primary_tag()
            .and_then(|tag| tag.track())
            .or_else(|| verification.tags().iter().find_map(|tag| tag.track()));
        let actual_track_total = verification
            .primary_tag()
            .and_then(|tag| tag.track_total())
            .or_else(|| verification.tags().iter().find_map(|tag| tag.track_total()));
        let actual_disc_number = verification
            .primary_tag()
            .and_then(|tag| tag.disk())
            .or_else(|| verification.tags().iter().find_map(|tag| tag.disk()));
        let actual_disc_total = verification
            .primary_tag()
            .and_then(|tag| tag.disk_total())
            .or_else(|| verification.tags().iter().find_map(|tag| tag.disk_total()));

        if actual_track_number != track_number
            || actual_track_total != track_total
            || actual_disc_number != disc_number
            || actual_disc_total != disc_total
        {
            return Err("Перевірка не підтвердила збереження номерів треку або диску.".to_owned());
        }

        fs::rename(&temp_path, &audio_path)
            .map_err(|error| format!("Не вдалося замінити оригінальний аудіофайл: {error}"))?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}
