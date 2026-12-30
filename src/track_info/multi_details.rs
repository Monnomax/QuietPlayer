use super::*;

pub(super) fn show_multi_details_error(message: &str) {
    let dialog = gtk::MessageDialog::new(
        None::<&gtk::Window>,
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Error,
        gtk::ButtonsType::Close,
        message,
    );
    dialog.connect_response(|dialog, _| dialog.close());
    dialog.present();
}

pub(super) fn read_track_details_edit_values(
    audio_path: &Path,
) -> Result<TrackDetailsEditValues, String> {
    let tagged_file = lofty::read_from_path(audio_path).map_err(|error| {
        format!(
            "Не вдалося прочитати метадані {}: {error}",
            audio_path.display()
        )
    })?;

    let read_text = |keys: &[ItemKey]| {
        first_details_tag_text(&tagged_file, keys)
            .map(str::trim)
            .unwrap_or_default()
            .to_owned()
    };
    let track_number = tagged_file
        .primary_tag()
        .and_then(|tag| tag.track())
        .or_else(|| tagged_file.tags().iter().find_map(|tag| tag.track()));
    let track_total = tagged_file
        .primary_tag()
        .and_then(|tag| tag.track_total())
        .or_else(|| tagged_file.tags().iter().find_map(|tag| tag.track_total()));
    let disc_number = tagged_file
        .primary_tag()
        .and_then(|tag| tag.disk())
        .or_else(|| tagged_file.tags().iter().find_map(|tag| tag.disk()));
    let disc_total = tagged_file
        .primary_tag()
        .and_then(|tag| tag.disk_total())
        .or_else(|| tagged_file.tags().iter().find_map(|tag| tag.disk_total()));

    Ok(TrackDetailsEditValues {
        title: read_text(&[ItemKey::TrackTitle]),
        artist: read_text(&[ItemKey::TrackArtist]),
        album: read_text(&[ItemKey::AlbumTitle]),
        album_artist: read_text(&[ItemKey::AlbumArtist]),
        composer: read_text(&[ItemKey::Composer]),
        genre: read_text(&[ItemKey::Genre]),
        year: read_text(&[ItemKey::ReleaseDate, ItemKey::Year, ItemKey::RecordingDate]),
        track_number: track_number
            .map(|value| value.to_string())
            .unwrap_or_default(),
        track_total: track_total
            .map(|value| value.to_string())
            .unwrap_or_default(),
        disc_number: disc_number
            .map(|value| value.to_string())
            .unwrap_or_default(),
        disc_total: disc_total
            .map(|value| value.to_string())
            .unwrap_or_default(),
        comment: read_text(&[ItemKey::Comment]),
    })
}

pub(super) fn common_multi_detail_text(values: Vec<String>) -> (String, bool) {
    let Some(first) = values.first().cloned() else {
        return (String::new(), false);
    };
    let mixed = values.iter().any(|value| value != &first);
    (if mixed { String::new() } else { first }, mixed)
}

pub(super) fn append_multi_detail_field(
    grid: &gtk::Grid,
    row: &mut i32,
    title: &str,
    value: &str,
    mixed: bool,
    field_class: &str,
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

    let entry = gtk::Entry::new();
    if !mixed {
        entry.set_text(value);
    } else {
        entry.set_placeholder_text(Some("Різні значення"));
        entry.set_tooltip_text(Some(
            "Значення відрізняються. Поле не зміниться, доки не введеш нове значення.",
        ));
    }
    entry.set_editable(true);
    entry.set_hexpand(true);
    entry.set_valign(gtk::Align::Center);
    entry.add_css_class("quiet-player-track-info-value-entry");
    entry.add_css_class(field_class);

    // Track title is per-file identity; it must not be mass-overwritten.
    if field_class == "quiet-player-track-info-details-title" {
        entry.set_sensitive(false);
        entry.set_tooltip_text(Some("Назва пісні не редагується в множинному режимі."));
    }

    grid.attach(&entry, 1, *row, 1, 1);
    *row += 1;
}

pub(super) fn append_multi_detail_number_field(
    grid: &gtk::Grid,
    row: &mut i32,
    title: &str,
    field_prefix: &str,
    current: &str,
    current_mixed: bool,
    total: &str,
    total_mixed: bool,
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

    let track_number_locked = field_prefix == "track-number";
    let current_entry = create_number_entry(current.parse::<u32>().ok());
    if current_mixed {
        current_entry.set_placeholder_text(Some("Різні значення"));
        current_entry.set_size_request(120, 34);
        current_entry.set_width_chars(14);
        current_entry.set_max_width_chars(14);
        current_entry.set_tooltip_text(Some("Значення відрізняються."));
    }
    current_entry.add_css_class(&format!(
        "quiet-player-track-info-details-{field_prefix}-current"
    ));
    if track_number_locked {
        current_entry.set_sensitive(false);
        current_entry.set_tooltip_text(Some("Номер треку не редагується в множинному режимі."));
    }
    values.append(&current_entry);

    let separator = gtk::Label::new(Some("/"));
    separator.set_xalign(0.5);
    separator.set_valign(gtk::Align::Center);
    values.append(&separator);

    let total_entry = create_number_entry(total.parse::<u32>().ok());
    if total_mixed {
        total_entry.set_placeholder_text(Some("Різні значення"));
        total_entry.set_size_request(120, 34);
        total_entry.set_width_chars(14);
        total_entry.set_max_width_chars(14);
        total_entry.set_tooltip_text(Some("Значення відрізняються."));
    }
    total_entry.add_css_class(&format!(
        "quiet-player-track-info-details-{field_prefix}-total"
    ));
    values.append(&total_entry);

    grid.attach(&values, 1, *row, 1, 1);
    *row += 1;
}

pub(super) fn build_multi_details_page(values: &[TrackDetailsEditValues]) -> gtk::ScrolledWindow {
    let (scrolled, grid) = create_info_grid();
    let mut row = 0;

    macro_rules! append_text_field {
        ($label:literal, $field:ident, $class:literal) => {{
            let (value, mixed) =
                common_multi_detail_text(values.iter().map(|entry| entry.$field.clone()).collect());
            append_multi_detail_field(&grid, &mut row, $label, &value, mixed, $class);
        }};
    }

    append_text_field!("Пісня", title, "quiet-player-track-info-details-title");
    append_text_field!(
        "Виконавець",
        artist,
        "quiet-player-track-info-details-artist"
    );
    append_text_field!("Альбом", album, "quiet-player-track-info-details-album");
    append_text_field!(
        "Виконавець альбому",
        album_artist,
        "quiet-player-track-info-details-album-artist"
    );
    append_text_field!(
        "Композитор",
        composer,
        "quiet-player-track-info-details-composer"
    );
    append_text_field!("Жанр", genre, "quiet-player-track-info-details-genre");
    append_text_field!("Рік", year, "quiet-player-track-info-details-year");

    let (track_number, track_number_mixed) = common_multi_detail_text(
        values
            .iter()
            .map(|entry| entry.track_number.clone())
            .collect(),
    );
    let (track_total, track_total_mixed) = common_multi_detail_text(
        values
            .iter()
            .map(|entry| entry.track_total.clone())
            .collect(),
    );
    append_multi_detail_number_field(
        &grid,
        &mut row,
        "Номер треку",
        "track-number",
        &track_number,
        track_number_mixed,
        &track_total,
        track_total_mixed,
    );

    let (disc_number, disc_number_mixed) = common_multi_detail_text(
        values
            .iter()
            .map(|entry| entry.disc_number.clone())
            .collect(),
    );
    let (disc_total, disc_total_mixed) = common_multi_detail_text(
        values
            .iter()
            .map(|entry| entry.disc_total.clone())
            .collect(),
    );
    append_multi_detail_number_field(
        &grid,
        &mut row,
        "Номер диску",
        "disc-number",
        &disc_number,
        disc_number_mixed,
        &disc_total,
        disc_total_mixed,
    );

    append_text_field!(
        "Коментар",
        comment,
        "quiet-player-track-info-details-comment"
    );
    scrolled
}

pub(super) fn install_multi_details_editor_tracking(
    details_page: &gtk::Box,
    patch_state: Rc<RefCell<MultiTrackDetailsPatch>>,
    save_button: gtk::Button,
) {
    let fields = [
        (
            "quiet-player-track-info-details-artist",
            MultiTrackDetailsField::Artist,
        ),
        (
            "quiet-player-track-info-details-album",
            MultiTrackDetailsField::Album,
        ),
        (
            "quiet-player-track-info-details-album-artist",
            MultiTrackDetailsField::AlbumArtist,
        ),
        (
            "quiet-player-track-info-details-composer",
            MultiTrackDetailsField::Composer,
        ),
        (
            "quiet-player-track-info-details-genre",
            MultiTrackDetailsField::Genre,
        ),
        (
            "quiet-player-track-info-details-year",
            MultiTrackDetailsField::Year,
        ),
        (
            "quiet-player-track-info-details-track-number-total",
            MultiTrackDetailsField::TrackTotal,
        ),
        (
            "quiet-player-track-info-details-disc-number-current",
            MultiTrackDetailsField::DiscNumber,
        ),
        (
            "quiet-player-track-info-details-disc-number-total",
            MultiTrackDetailsField::DiscTotal,
        ),
        (
            "quiet-player-track-info-details-comment",
            MultiTrackDetailsField::Comment,
        ),
    ];

    let page_widget: gtk::Widget = details_page.clone().upcast();
    for (field_class, field) in fields {
        let Some(entry) = find_details_entry(&page_widget, field_class) else {
            continue;
        };
        let patch_for_entry = Rc::clone(&patch_state);
        let save_for_entry = save_button.clone();
        entry.connect_changed(move |entry| {
            let value = normalized_detail_text(entry.text().as_str());
            patch_for_entry.borrow_mut().set(field, value);
            save_for_entry.set_sensitive(patch_for_entry.borrow().has_changes());
        });
    }
}

pub(super) fn update_track_details_patch_file(
    audio_path: &Path,
    patch: &MultiTrackDetailsPatch,
) -> Result<(), String> {
    let audio_path = fs::canonicalize(audio_path)
        .map_err(|error| format!("Не вдалося визначити шлях до аудіофайлу: {error}"))?;
    let temp_path = create_details_temp_path(&audio_path)?;

    let result = (|| {
        let mut tagged_file = lofty::read_from_path(&temp_path)
            .map_err(|error| format!("Не вдалося прочитати метадані аудіофайлу: {error}"))?;
        let mut detail_keys = Vec::new();
        if patch.title.is_some() {
            detail_keys.push(ItemKey::TrackTitle);
        }
        if patch.artist.is_some() {
            detail_keys.push(ItemKey::TrackArtist);
        }
        if patch.album.is_some() {
            detail_keys.push(ItemKey::AlbumTitle);
        }
        if patch.album_artist.is_some() {
            detail_keys.push(ItemKey::AlbumArtist);
        }
        if patch.composer.is_some() {
            detail_keys.push(ItemKey::Composer);
        }
        if patch.genre.is_some() {
            detail_keys.push(ItemKey::Genre);
        }
        if patch.year.is_some() {
            detail_keys.extend([ItemKey::ReleaseDate, ItemKey::Year, ItemKey::RecordingDate]);
        }
        if patch.track_number.is_some() {
            detail_keys.push(ItemKey::TrackNumber);
        }
        if patch.track_total.is_some() {
            detail_keys.push(ItemKey::TrackTotal);
        }
        if patch.disc_number.is_some() {
            detail_keys.push(ItemKey::DiscNumber);
        }
        if patch.disc_total.is_some() {
            detail_keys.push(ItemKey::DiscTotal);
        }
        if patch.comment.is_some() {
            detail_keys.push(ItemKey::Comment);
        }
        if detail_keys.is_empty() {
            return Ok(());
        }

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
                    "Один із тегів зі зміненими властивостями не підтримує запис змін.".to_owned(),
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

        if let Some(value) = &patch.title {
            insert_optional_detail_text(tag, ItemKey::TrackTitle, value.clone(), "Пісня")?;
        }
        if let Some(value) = &patch.artist {
            insert_optional_detail_text(tag, ItemKey::TrackArtist, value.clone(), "Виконавець")?;
        }
        if let Some(value) = &patch.album {
            insert_optional_detail_text(tag, ItemKey::AlbumTitle, value.clone(), "Альбом")?;
        }
        if let Some(value) = &patch.album_artist {
            insert_optional_detail_text(
                tag,
                ItemKey::AlbumArtist,
                value.clone(),
                "Виконавець альбому",
            )?;
        }
        if let Some(value) = &patch.composer {
            insert_optional_detail_text(tag, ItemKey::Composer, value.clone(), "Композитор")?;
        }
        if let Some(value) = &patch.genre {
            insert_optional_detail_text(tag, ItemKey::Genre, value.clone(), "Жанр")?;
        }
        if let Some(value) = &patch.year {
            if let Some(year) = value.clone() {
                let inserted = tag.insert_text(ItemKey::RecordingDate, year.clone())
                    || tag.insert_text(ItemKey::Year, year.clone())
                    || tag.insert_text(ItemKey::ReleaseDate, year);
                if !inserted {
                    return Err("Формат цього аудіофайлу не підтримує запис поля «Рік».".to_owned());
                }
            }
        }
        if let Some(value) = &patch.track_number {
            let number = parse_detail_number(value.as_deref().unwrap_or_default(), "Номер треку")?;
            insert_optional_detail_number(tag, ItemKey::TrackNumber, number, "Номер треку")?;
        }
        if let Some(value) = &patch.track_total {
            let number = parse_detail_number(
                value.as_deref().unwrap_or_default(),
                "Загальна кількість треків",
            )?;
            insert_optional_detail_number(
                tag,
                ItemKey::TrackTotal,
                number,
                "Загальна кількість треків",
            )?;
        }
        if let Some(value) = &patch.disc_number {
            let number = parse_detail_number(value.as_deref().unwrap_or_default(), "Номер диску")?;
            insert_optional_detail_number(tag, ItemKey::DiscNumber, number, "Номер диску")?;
        }
        if let Some(value) = &patch.disc_total {
            let number = parse_detail_number(
                value.as_deref().unwrap_or_default(),
                "Загальна кількість дисків",
            )?;
            insert_optional_detail_number(
                tag,
                ItemKey::DiscTotal,
                number,
                "Загальна кількість дисків",
            )?;
        }
        if let Some(value) = &patch.comment {
            insert_optional_detail_text(tag, ItemKey::Comment, value.clone(), "Коментар")?;
        }

        tagged_file
            .save_to_path(&temp_path, WriteOptions::default())
            .map_err(|error| format!("Не вдалося записати метадані аудіофайлу: {error}"))?;
        let verification = lofty::read_from_path(&temp_path)
            .map_err(|error| format!("Не вдалося перевірити оновлені метадані: {error}"))?;

        macro_rules! verify_text {
            ($patch_field:ident, $keys:expr, $label:literal) => {
                if let Some(expected) = &patch.$patch_field {
                    if first_details_tag_text(&verification, $keys) != expected.as_deref() {
                        return Err(format!(
                            "Перевірка не підтвердила збереження поля «{}».",
                            $label
                        ));
                    }
                }
            };
        }
        verify_text!(title, &[ItemKey::TrackTitle], "Пісня");
        verify_text!(artist, &[ItemKey::TrackArtist], "Виконавець");
        verify_text!(album, &[ItemKey::AlbumTitle], "Альбом");
        verify_text!(album_artist, &[ItemKey::AlbumArtist], "Виконавець альбому");
        verify_text!(composer, &[ItemKey::Composer], "Композитор");
        verify_text!(genre, &[ItemKey::Genre], "Жанр");
        verify_text!(
            year,
            &[ItemKey::ReleaseDate, ItemKey::Year, ItemKey::RecordingDate],
            "Рік"
        );
        verify_text!(comment, &[ItemKey::Comment], "Коментар");

        if let Some(expected) = &patch.track_number {
            let expected =
                parse_detail_number(expected.as_deref().unwrap_or_default(), "Номер треку")?;
            let actual = verification
                .primary_tag()
                .and_then(|tag| tag.track())
                .or_else(|| verification.tags().iter().find_map(|tag| tag.track()));
            if actual != expected {
                return Err("Перевірка не підтвердила збереження номера треку.".to_owned());
            }
        }
        if let Some(expected) = &patch.track_total {
            let expected = parse_detail_number(
                expected.as_deref().unwrap_or_default(),
                "Загальна кількість треків",
            )?;
            let actual = verification
                .primary_tag()
                .and_then(|tag| tag.track_total())
                .or_else(|| verification.tags().iter().find_map(|tag| tag.track_total()));
            if actual != expected {
                return Err(
                    "Перевірка не підтвердила збереження загальної кількості треків.".to_owned(),
                );
            }
        }
        if let Some(expected) = &patch.disc_number {
            let expected =
                parse_detail_number(expected.as_deref().unwrap_or_default(), "Номер диску")?;
            let actual = verification
                .primary_tag()
                .and_then(|tag| tag.disk())
                .or_else(|| verification.tags().iter().find_map(|tag| tag.disk()));
            if actual != expected {
                return Err("Перевірка не підтвердила збереження номера диску.".to_owned());
            }
        }
        if let Some(expected) = &patch.disc_total {
            let expected = parse_detail_number(
                expected.as_deref().unwrap_or_default(),
                "Загальна кількість дисків",
            )?;
            let actual = verification
                .primary_tag()
                .and_then(|tag| tag.disk_total())
                .or_else(|| verification.tags().iter().find_map(|tag| tag.disk_total()));
            if actual != expected {
                return Err(
                    "Перевірка не підтвердила збереження загальної кількості дисків.".to_owned(),
                );
            }
        }

        fs::rename(&temp_path, &audio_path)
            .map_err(|error| format!("Не вдалося замінити тимчасовий аудіофайл: {error}"))?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temp_path);
    }
    result
}

pub(super) fn cleanup_multi_details_temps(
    prepared: &[(PathBuf, PathBuf, Option<PathBuf>)],
    keep_backups: &[PathBuf],
) {
    for (_, staging_path, backup_path) in prepared {
        let _ = fs::remove_file(staging_path);
        if let Some(backup_path) = backup_path {
            if !keep_backups.iter().any(|path| path == backup_path) {
                let _ = fs::remove_file(backup_path);
            }
        }
    }
}

/// Prepare and verify every selected file before replacing any original.
/// Backups allow already-replaced files to be restored if a later rename fails.
pub(super) fn save_multiple_track_details(
    tracks: &[TrackInfo],
    patch: &MultiTrackDetailsPatch,
) -> Result<Vec<PathBuf>, String> {
    if !patch.has_changes() {
        return Ok(Vec::new());
    }

    let mut prepared = Vec::<(PathBuf, PathBuf, Option<PathBuf>)>::new();
    for track in tracks {
        let original_path = fs::canonicalize(&track.path).map_err(|error| {
            cleanup_multi_details_temps(&prepared, &[]);
            format!(
                "Не вдалося визначити шлях до {}: {error}",
                track.path.display()
            )
        })?;
        if prepared.iter().any(|(path, _, _)| path == &original_path) {
            continue;
        }

        let staging_path = match create_details_temp_path(&original_path) {
            Ok(path) => path,
            Err(error) => {
                cleanup_multi_details_temps(&prepared, &[]);
                return Err(error);
            }
        };

        let prepare_result = update_track_details_patch_file(&staging_path, patch);
        if let Err(error) = prepare_result {
            let _ = fs::remove_file(&staging_path);
            cleanup_multi_details_temps(&prepared, &[]);
            return Err(format!(
                "Не вдалося підготувати {}: {error}",
                original_path.display()
            ));
        }
        prepared.push((original_path, staging_path, None));
    }

    if prepared.is_empty() {
        return Ok(Vec::new());
    }

    for index in 0..prepared.len() {
        let original_path = prepared[index].0.clone();
        match create_details_temp_path(&original_path) {
            Ok(backup_path) => prepared[index].2 = Some(backup_path),
            Err(error) => {
                cleanup_multi_details_temps(&prepared, &[]);
                return Err(error);
            }
        }
    }

    let mut replaced_count = 0_usize;
    for index in 0..prepared.len() {
        let (original_path, staging_path, _) = &prepared[index];
        if let Err(rename_error) = fs::rename(staging_path, original_path) {
            let mut retained_backups = Vec::new();
            let mut rollback_errors = Vec::new();
            for (rollback_original, _, backup_path) in prepared[..replaced_count].iter().rev() {
                if let Some(backup_path) = backup_path {
                    if let Err(error) = fs::copy(backup_path, rollback_original) {
                        retained_backups.push(backup_path.clone());
                        rollback_errors.push(format!(
                            "{} ({error}; резервна копія: {})",
                            rollback_original.display(),
                            backup_path.display()
                        ));
                    }
                }
            }
            let failed_path = original_path.display().to_string();
            cleanup_multi_details_temps(&prepared, &retained_backups);
            let mut message = format!("Не вдалося замінити файл {failed_path}: {rename_error}.");
            if rollback_errors.is_empty() {
                message.push_str(" Попередні файли відновлено з резервних копій.");
            } else {
                message.push_str(&format!(
                    " Не вдалося автоматично відновити: {}.",
                    rollback_errors.join("; ")
                ));
            }
            return Err(message);
        }
        replaced_count += 1;
    }

    let updated_paths = prepared
        .iter()
        .map(|(original_path, _, _)| original_path.clone())
        .collect::<Vec<_>>();
    cleanup_multi_details_temps(&prepared, &[]);
    Ok(updated_paths)
}
