use super::*;

pub(super) fn read_track_lyrics(path: &std::path::Path) -> Option<String> {
    let tagged_file = Probe::open(path).and_then(|probe| probe.read()).ok()?;

    fn lyrics_from_tag(tag: &lofty::tag::Tag) -> Option<String> {
        [ItemKey::Lyrics, ItemKey::UnsyncLyrics]
            .into_iter()
            .find_map(|key| {
                tag.get_string(key)
                    .map(str::trim)
                    .filter(|lyrics| !lyrics.is_empty())
                    .map(str::to_owned)
            })
    }

    tagged_file
        .primary_tag()
        .and_then(lyrics_from_tag)
        .or_else(|| tagged_file.tags().iter().find_map(lyrics_from_tag))
}

pub(super) fn create_lyrics_temp_path(audio_path: &Path) -> Result<PathBuf, String> {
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
            ".{stem}.quiet-player-lyrics-{}-{nonce}.{extension}",
            std::process::id()
        ),
        None => format!(".{stem}.quiet-player-lyrics-{}-{nonce}", std::process::id()),
    };
    let temp_path = parent.join(name);
    fs::copy(audio_path, &temp_path)
        .map_err(|error| format!("Не вдалося створити тимчасову копію аудіофайлу: {error}"))?;
    Ok(temp_path)
}

pub(super) fn tag_has_lyrics(tag: &lofty::tag::Tag) -> bool {
    tag.get_string(ItemKey::Lyrics).is_some() || tag.get_string(ItemKey::UnsyncLyrics).is_some()
}

/// Replace or remove lyrics without disturbing any other metadata fields.
/// Changes are written to a temporary copy, verified, and only then committed.
pub(super) fn update_track_lyrics(audio_path: &Path, lyrics: Option<&str>) -> Result<(), String> {
    let audio_path = fs::canonicalize(audio_path)
        .map_err(|error| format!("Не вдалося визначити шлях до аудіофайлу: {error}"))?;
    let temp_path = create_lyrics_temp_path(&audio_path)?;
    let expected_lyrics = lyrics.map(str::to_owned);

    let result = (|| {
        let mut tagged_file = lofty::read_from_path(&temp_path)
            .map_err(|error| format!("Не вдалося прочитати аудіофайл: {error}"))?;

        // Remove old lyric values from every tag that contains them, so that
        // a secondary tag cannot resurrect deleted lyrics on the next read.
        let lyric_tag_types: Vec<_> = tagged_file
            .tags()
            .iter()
            .filter(|tag| tag_has_lyrics(tag))
            .map(|tag| tag.tag_type())
            .collect();

        if expected_lyrics.is_none() && lyric_tag_types.is_empty() {
            return Err(
                "У метаданих цього аудіофайлу немає тексту пісні для видалення.".to_owned(),
            );
        }

        for tag_type in &lyric_tag_types {
            if !tagged_file.tag_support(*tag_type).is_writable() {
                return Err("Один із тегів із текстом пісні не підтримує запис змін.".to_owned());
            }
        }

        for tag_type in &lyric_tag_types {
            if let Some(tag) = tagged_file.tag_mut(*tag_type) {
                tag.remove_key(ItemKey::Lyrics);
                tag.remove_key(ItemKey::UnsyncLyrics);
            }
        }

        if let Some(text) = expected_lyrics.as_deref() {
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
                        "Формат цього аудіофайлу не підтримує запис тексту пісні.".to_owned()
                    })?
            };

            if tagged_file.tag(write_tag_type).is_none() {
                tagged_file.insert_tag(Tag::new(write_tag_type));
            }

            let tag = tagged_file
                .tag_mut(write_tag_type)
                .ok_or_else(|| "Не вдалося підготувати тег для запису тексту пісні.".to_owned())?;
            let inserted = tag.insert_text(ItemKey::Lyrics, text.to_owned())
                || tag.insert_text(ItemKey::UnsyncLyrics, text.to_owned());
            if !inserted {
                return Err("Цей формат аудіофайлу не підтримує поле тексту пісні.".to_owned());
            }
        }

        tagged_file
            .save_to_path(&temp_path, WriteOptions::default())
            .map_err(|error| format!("Не вдалося записати текст пісні в аудіофайл: {error}"))?;

        // Re-read the copy and verify the requested state before replacing the source.
        let verification = lofty::read_from_path(&temp_path)
            .map_err(|error| format!("Не вдалося перевірити оновлений аудіофайл: {error}"))?;
        let actual_lyrics = verification.tags().iter().find_map(|tag| {
            tag.get_string(ItemKey::Lyrics)
                .or_else(|| tag.get_string(ItemKey::UnsyncLyrics))
        });

        match expected_lyrics.as_deref() {
            Some(expected) if actual_lyrics == Some(expected) => {}
            Some(_) => return Err("Перевірка не підтвердила запис тексту пісні.".to_owned()),
            None if verification.tags().iter().any(tag_has_lyrics) => {
                return Err("Перевірка показала, що текст пісні залишився в метаданих.".to_owned());
            }
            None => {}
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

pub(super) fn refresh_lyrics_page(
    lyrics_page: &gtk::Box,
    audio_path: &Path,
    current_track_path: Rc<RefCell<PathBuf>>,
    lyrics_edit_state: Rc<RefCell<Option<(PathBuf, String)>>>,
    details_edit_state: Rc<RefCell<Option<(PathBuf, TrackDetailsEditValues)>>>,
    lyrics_save_button_slot: Rc<RefCell<Option<gtk::Button>>>,
) {
    replace_track_info_box(lyrics_page, build_lyrics_page_content_for_path(audio_path));
    install_lyrics_editor_tracking(
        lyrics_page,
        current_track_path,
        lyrics_edit_state,
        details_edit_state,
        lyrics_save_button_slot,
    );
}

pub(super) fn confirm_delete_track_lyrics(
    window: &adw::Window,
    lyrics_page: &gtk::Box,
    current_track_path: Rc<RefCell<PathBuf>>,
    lyrics_edit_state: Rc<RefCell<Option<(PathBuf, String)>>>,
    details_edit_state: Rc<RefCell<Option<(PathBuf, TrackDetailsEditValues)>>>,
    lyrics_save_button_slot: Rc<RefCell<Option<gtk::Button>>>,
    on_track_updated: TrackInfoUpdateCallback,
) {
    let audio_path = current_track_path.borrow().clone();
    let path_for_refresh = Rc::clone(&current_track_path);
    let dialog = gtk::MessageDialog::new(
        Some(window),
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Warning,
        gtk::ButtonsType::YesNo,
        "Текст пісні буде видалено з метаданих аудіофайлу.",
    );
    dialog.set_title(Some("Видалити текст пісні?"));

    let window_weak = window.downgrade();
    let page_weak = lyrics_page.downgrade();
    dialog.connect_response(move |dialog, response| {
        dialog.close();
        if response != gtk::ResponseType::Yes {
            return;
        }

        let delete_result = if read_track_lyrics(&audio_path).is_some() {
            update_track_lyrics(&audio_path, None)
        } else {
            Ok(())
        };
        match delete_result {
            Ok(()) => {
                on_track_updated(audio_path.clone());
                if path_for_refresh.borrow().as_path() == audio_path.as_path() {
                    if let Some(page) = page_weak.upgrade() {
                        refresh_lyrics_page(
                            &page,
                            &audio_path,
                            Rc::clone(&path_for_refresh),
                            Rc::clone(&lyrics_edit_state),
                            Rc::clone(&details_edit_state),
                            Rc::clone(&lyrics_save_button_slot),
                        );
                    }
                }
            }
            Err(error) => {
                if let Some(window) = window_weak.upgrade() {
                    show_cover_error(&window, &error);
                }
            }
        }
    });
    dialog.present();
}

pub(super) fn install_lyrics_context_menu(
    window: &adw::Window,
    lyrics_page: &gtk::Box,
    current_track_path: Rc<RefCell<PathBuf>>,
    lyrics_edit_state: Rc<RefCell<Option<(PathBuf, String)>>>,
    details_edit_state: Rc<RefCell<Option<(PathBuf, TrackDetailsEditValues)>>>,
    lyrics_save_button_slot: Rc<RefCell<Option<gtk::Button>>>,
    on_track_updated: TrackInfoUpdateCallback,
) {
    let popover = gtk::Popover::new();
    popover.set_has_arrow(false);
    popover.add_css_class("quiet-player-popup");

    let menu = gtk::Box::new(gtk::Orientation::Vertical, 2);
    menu.set_hexpand(true);
    menu.set_halign(gtk::Align::Fill);
    menu.add_css_class("quiet-player-popup-content");
    menu.add_css_class("quiet-player-popup-content-compact");

    let copy_button = gtk::Button::new();
    let paste_button = gtk::Button::new();
    let delete_button = gtk::Button::new();
    delete_button.add_css_class("destructive-action");
    for (button, title) in [
        (&copy_button, "Копіювати"),
        (&paste_button, "Вставити"),
        (&delete_button, "Видалити"),
    ] {
        let label = gtk::Label::new(Some(title));
        label.set_xalign(0.0);
        label.set_halign(gtk::Align::Fill);
        label.set_hexpand(true);
        button.set_child(Some(&label));
        button.set_hexpand(true);
        button.set_halign(gtk::Align::Fill);
        button.add_css_class("flat");
        button.add_css_class("quiet-player-popup-item");
        menu.append(button);
    }
    popover.set_child(Some(&menu));
    // Keep the popup alive when the Lyrics page is rebuilt after editing.
    popover.set_parent(window);

    let popover_weak = popover.downgrade();
    let window_weak_for_copy = window.downgrade();
    let path_for_copy = Rc::clone(&current_track_path);
    let edit_state_for_copy = Rc::clone(&lyrics_edit_state);
    let details_state_for_copy = Rc::clone(&details_edit_state);
    let save_slot_for_copy = Rc::clone(&lyrics_save_button_slot);
    let on_track_updated_for_copy = Rc::clone(&on_track_updated);
    copy_button.connect_clicked(move |_| {
        if let Some(popover) = popover_weak.upgrade() {
            popover.popdown();
        }
        let Some(window) = window_weak_for_copy.upgrade() else {
            return;
        };
        if let Err(error) = save_pending_track_changes(
            &edit_state_for_copy,
            &details_state_for_copy,
            &save_slot_for_copy,
            &on_track_updated_for_copy,
        ) {
            show_cover_error(&window, &error);
            return;
        }
        let audio_path = path_for_copy.borrow().clone();
        match read_track_lyrics(&audio_path) {
            Some(lyrics) => {
                gtk::prelude::WidgetExt::display(&window)
                    .clipboard()
                    .set_text(&lyrics);
            }
            None => show_cover_error(
                &window,
                "У цього аудіофайлу немає тексту пісні для копіювання.",
            ),
        }
    });

    let popover_weak = popover.downgrade();
    let window_weak_for_paste = window.downgrade();
    let page_weak_for_paste = lyrics_page.downgrade();
    let path_for_paste = Rc::clone(&current_track_path);
    let edit_state_for_paste = Rc::clone(&lyrics_edit_state);
    let details_state_for_paste = Rc::clone(&details_edit_state);
    let save_slot_for_paste = Rc::clone(&lyrics_save_button_slot);
    let on_track_updated_for_paste = Rc::clone(&on_track_updated);
    paste_button.connect_clicked(move |_| {
        if let Some(popover) = popover_weak.upgrade() {
            popover.popdown();
        }
        let (Some(window), Some(page)) = (
            window_weak_for_paste.upgrade(),
            page_weak_for_paste.upgrade(),
        ) else {
            return;
        };

        if let Err(error) = save_pending_track_changes(
            &edit_state_for_paste,
            &details_state_for_paste,
            &save_slot_for_paste,
            &on_track_updated_for_paste,
        ) {
            show_cover_error(&window, &error);
            return;
        }
        // Pin the destination to the track selected when Paste was activated.
        let audio_path = path_for_paste.borrow().clone();
        let path_for_refresh = Rc::clone(&path_for_paste);
        let edit_state_for_refresh = Rc::clone(&edit_state_for_paste);
        let details_state_for_refresh = Rc::clone(&details_state_for_paste);
        let save_slot_for_refresh = Rc::clone(&save_slot_for_paste);
        let clipboard = gtk::prelude::WidgetExt::display(&window).clipboard();
        let window_weak = window.downgrade();
        let page_weak = page.downgrade();
        // The GTK clicked handler is Fn and may run repeatedly. Give its
        // nested asynchronous callback its own Rc clone instead of moving
        // the outer handler's captured value.
        let on_track_updated_for_paste_async = Rc::clone(&on_track_updated_for_paste);
        clipboard.read_text_async(None::<&gtk::gio::Cancellable>, move |clipboard_result| {
            let (Some(window), Some(page)) = (window_weak.upgrade(), page_weak.upgrade()) else {
                return;
            };

            let result: Result<(), String> = clipboard_result
                .map_err(|error| format!("Не вдалося прочитати текст із буфера обміну: {error}"))
                .and_then(|text| text.ok_or_else(|| "У буфері обміну немає тексту.".to_owned()))
                .and_then(|text| {
                    if text.trim().is_empty() {
                        return Err("Буфер обміну містить порожній текст.".to_owned());
                    }
                    update_track_lyrics(&audio_path, Some(text.as_str()))
                });

            match result {
                Ok(()) => {
                    on_track_updated_for_paste_async(audio_path.clone());
                    if path_for_refresh.borrow().as_path() == audio_path.as_path() {
                        refresh_lyrics_page(
                            &page,
                            &audio_path,
                            Rc::clone(&path_for_refresh),
                            Rc::clone(&edit_state_for_refresh),
                            Rc::clone(&details_state_for_refresh),
                            Rc::clone(&save_slot_for_refresh),
                        );
                    }
                }
                Err(error) => show_cover_error(&window, &error),
            }
        });
    });

    let popover_weak = popover.downgrade();
    let window_weak_for_delete = window.downgrade();
    let page_weak_for_delete = lyrics_page.downgrade();
    let path_for_delete = Rc::clone(&current_track_path);
    let edit_state_for_delete = Rc::clone(&lyrics_edit_state);
    let details_state_for_delete = Rc::clone(&details_edit_state);
    let save_slot_for_delete = Rc::clone(&lyrics_save_button_slot);
    let on_track_updated_for_delete = Rc::clone(&on_track_updated);
    delete_button.connect_clicked(move |_| {
        if let Some(popover) = popover_weak.upgrade() {
            popover.popdown();
        }
        let (Some(window), Some(page)) = (
            window_weak_for_delete.upgrade(),
            page_weak_for_delete.upgrade(),
        ) else {
            return;
        };
        if let Err(error) = save_pending_track_changes(
            &edit_state_for_delete,
            &details_state_for_delete,
            &save_slot_for_delete,
            &on_track_updated_for_delete,
        ) {
            show_cover_error(&window, &error);
            return;
        }
        confirm_delete_track_lyrics(
            &window,
            &page,
            Rc::clone(&path_for_delete),
            Rc::clone(&edit_state_for_delete),
            Rc::clone(&details_state_for_delete),
            Rc::clone(&save_slot_for_delete),
            Rc::clone(&on_track_updated_for_delete),
        );
    });

    // Capture right-clicks at the toplevel and show the popup only for points
    // inside the Lyrics page, including its empty-state placeholder.
    let gesture = gtk::GestureClick::new();
    gesture.set_button(gtk::gdk::BUTTON_SECONDARY);
    gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
    let window_weak = window.downgrade();
    let page_weak = lyrics_page.downgrade();
    let popover_weak = popover.downgrade();
    let copy_button_for_menu = copy_button.clone();
    let delete_button_for_menu = delete_button.clone();
    let path_for_menu = Rc::clone(&current_track_path);
    let edit_state_for_menu = Rc::clone(&lyrics_edit_state);
    gesture.connect_pressed(move |gesture, _press_count, x, y| {
        let (Some(window), Some(page), Some(popover)) = (
            window_weak.upgrade(),
            page_weak.upgrade(),
            popover_weak.upgrade(),
        ) else {
            return;
        };

        let Some(mut target) = window.pick(x, y, gtk::PickFlags::DEFAULT) else {
            return;
        };
        let page_widget: gtk::Widget = page.clone().upcast();
        let mut inside_page = false;
        loop {
            if target == page_widget {
                inside_page = true;
                break;
            }
            let Some(parent) = target.parent() else {
                break;
            };
            target = parent;
        }
        if !inside_page {
            return;
        }

        let has_unsaved_lyrics = edit_state_for_menu
            .borrow()
            .as_ref()
            .map(|(_, text)| !text.trim().is_empty())
            .unwrap_or(false);
        let has_lyrics =
            has_unsaved_lyrics || read_track_lyrics(path_for_menu.borrow().as_path()).is_some();
        copy_button_for_menu.set_sensitive(has_lyrics);
        delete_button_for_menu.set_sensitive(has_lyrics);

        let _ = gesture.set_state(gtk::EventSequenceState::Claimed);
        popover.set_pointing_to(Some(&gtk::gdk::Rectangle::new(
            x.round() as i32,
            y.round() as i32,
            1,
            1,
        )));
        popover.popup();
    });
    window.add_controller(gesture);
}

pub(super) fn find_lyrics_text_view(widget: &gtk::Widget) -> Option<gtk::TextView> {
    if let Some(text_view) = widget.downcast_ref::<gtk::TextView>() {
        return Some(text_view.clone());
    }

    let mut child = widget.first_child();
    while let Some(current) = child {
        if let Some(text_view) = find_lyrics_text_view(&current) {
            return Some(text_view);
        }
        child = current.next_sibling();
    }
    None
}

pub(super) fn install_lyrics_editor_tracking(
    lyrics_page: &gtk::Box,
    current_track_path: Rc<RefCell<PathBuf>>,
    lyrics_edit_state: Rc<RefCell<Option<(PathBuf, String)>>>,
    details_edit_state: Rc<RefCell<Option<(PathBuf, TrackDetailsEditValues)>>>,
    lyrics_save_button_slot: Rc<RefCell<Option<gtk::Button>>>,
) {
    *lyrics_edit_state.borrow_mut() = None;
    update_track_info_save_button(
        &lyrics_edit_state,
        &details_edit_state,
        &lyrics_save_button_slot,
    );

    let page_widget: gtk::Widget = lyrics_page.clone().upcast();
    let Some(text_view) = find_lyrics_text_view(&page_widget) else {
        return;
    };
    let audio_path = current_track_path.borrow().clone();
    let buffer = text_view.buffer();

    buffer.connect_changed(move |buffer| {
        let (start, end) = buffer.bounds();
        let text = buffer.text(&start, &end, true).to_string();
        *lyrics_edit_state.borrow_mut() = Some((audio_path.clone(), text));
        update_track_info_save_button(
            &lyrics_edit_state,
            &details_edit_state,
            &lyrics_save_button_slot,
        );
    });
}

pub(super) fn save_pending_track_lyrics(
    lyrics_edit_state: &Rc<RefCell<Option<(PathBuf, String)>>>,
    details_edit_state: &Rc<RefCell<Option<(PathBuf, TrackDetailsEditValues)>>>,
    save_button_slot: &Rc<RefCell<Option<gtk::Button>>>,
    on_track_updated: &TrackInfoUpdateCallback,
) -> Result<(), String> {
    let Some((audio_path, text)) = lyrics_edit_state.borrow().clone() else {
        update_track_info_save_button(lyrics_edit_state, details_edit_state, save_button_slot);
        return Ok(());
    };

    if text.trim().is_empty() {
        if read_track_lyrics(&audio_path).is_some() {
            update_track_lyrics(&audio_path, None)?;
        }
    } else {
        update_track_lyrics(&audio_path, Some(text.as_str()))?;
    }
    on_track_updated(audio_path.clone());
    *lyrics_edit_state.borrow_mut() = None;
    update_track_info_save_button(lyrics_edit_state, details_edit_state, save_button_slot);
    Ok(())
}

pub(super) fn save_pending_track_details(
    details_edit_state: &Rc<RefCell<Option<(PathBuf, TrackDetailsEditValues)>>>,
    lyrics_edit_state: &Rc<RefCell<Option<(PathBuf, String)>>>,
    save_button_slot: &Rc<RefCell<Option<gtk::Button>>>,
    on_track_updated: &TrackInfoUpdateCallback,
) -> Result<(), String> {
    let Some((audio_path, values)) = details_edit_state.borrow().clone() else {
        update_track_info_save_button(lyrics_edit_state, details_edit_state, save_button_slot);
        return Ok(());
    };

    update_track_details(&audio_path, &values)?;
    on_track_updated(audio_path.clone());
    *details_edit_state.borrow_mut() = None;
    update_track_info_save_button(lyrics_edit_state, details_edit_state, save_button_slot);
    Ok(())
}

pub(super) fn save_pending_track_changes(
    lyrics_edit_state: &Rc<RefCell<Option<(PathBuf, String)>>>,
    details_edit_state: &Rc<RefCell<Option<(PathBuf, TrackDetailsEditValues)>>>,
    save_button_slot: &Rc<RefCell<Option<gtk::Button>>>,
    on_track_updated: &TrackInfoUpdateCallback,
) -> Result<(), String> {
    save_pending_track_details(
        details_edit_state,
        lyrics_edit_state,
        save_button_slot,
        on_track_updated,
    )?;
    save_pending_track_lyrics(
        lyrics_edit_state,
        details_edit_state,
        save_button_slot,
        on_track_updated,
    )
}

pub(super) fn build_lyrics_page_content(track: &TrackInfo) -> gtk::Box {
    build_lyrics_page_content_for_path(&track.path)
}

pub(super) fn build_lyrics_page_content_for_path(path: &Path) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_hexpand(true);
    content.set_vexpand(true);

    let lyrics = read_track_lyrics(path);
    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scrolled.add_css_class("quiet-player-track-info-lyrics-scroll");

    let text = gtk::TextView::new();
    text.set_editable(true);
    text.set_cursor_visible(true);
    text.set_wrap_mode(gtk::WrapMode::WordChar);
    text.set_hexpand(true);
    text.set_vexpand(true);
    text.add_css_class("quiet-player-track-info-lyrics-text");
    text.buffer().set_text(lyrics.as_deref().unwrap_or(""));
    let buffer = text.buffer();
    scrolled.set_child(Some(&text));

    // Keep the empty-state hint above the editor; it disappears as soon as
    // the user enters the first character and returns when the buffer is empty.
    let overlay = gtk::Overlay::new();
    overlay.set_hexpand(true);
    overlay.set_vexpand(true);
    overlay.set_child(Some(&scrolled));

    let placeholder = gtk::Label::new(Some("Текст пісні відсутній"));
    placeholder.set_halign(gtk::Align::Center);
    placeholder.set_valign(gtk::Align::Center);
    placeholder.set_can_target(false);
    placeholder.add_css_class("quiet-player-track-info-lyrics-placeholder");
    placeholder.set_visible(lyrics.is_none());
    overlay.add_overlay(&placeholder);

    let placeholder_weak = placeholder.downgrade();
    buffer.connect_changed(move |buffer| {
        if let Some(placeholder) = placeholder_weak.upgrade() {
            placeholder.set_visible(buffer.char_count() == 0);
        }
    });

    content.append(&overlay);
    content
}
