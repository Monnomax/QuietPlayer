use super::*;

pub(super) fn build_multi_cover_page(
    track_count: usize,
    preview_path: &Path,
) -> (gtk::Box, gtk::Box, gtk::Label) {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_hexpand(true);
    content.set_vexpand(true);
    content.set_halign(gtk::Align::Fill);
    content.set_valign(gtk::Align::Center);
    content.set_margin_top(20);
    content.set_margin_bottom(20);
    content.set_margin_start(20);
    content.set_margin_end(20);
    content.add_css_class("quiet-player-track-info-cover-content");

    let title = gtk::Label::new(Some(&format!(
        "Обкладинка для {track_count} вибраних треків"
    )));
    title.set_halign(gtk::Align::Center);
    title.set_wrap(true);
    title.add_css_class("quiet-player-track-info-value");
    content.append(&title);

    let preview_title = gtk::Label::new(Some("Поточна обкладинка першого вибраного треку"));
    preview_title.set_halign(gtk::Align::Center);
    preview_title.add_css_class("quiet-player-track-info-label");
    content.append(&preview_title);

    let preview = gtk::Box::new(gtk::Orientation::Vertical, 0);
    preview.set_hexpand(true);
    preview.set_vexpand(true);
    preview.set_size_request(260, 260);
    preview.add_css_class("quiet-player-track-info-cover-preview");
    preview.append(&build_cover_page_content_for_path(preview_path));
    content.append(&preview);

    let status = gtk::Label::new(Some(
        "Натисни ПКМ, щоб вибрати зображення або вставити його з буфера обміну.",
    ));
    status.set_halign(gtk::Align::Center);
    status.set_wrap(true);
    status.add_css_class("quiet-player-track-info-cover-placeholder");
    content.append(&status);

    (content, preview, status)
}

pub(super) fn has_embedded_cover(audio_path: &Path) -> Result<bool, String> {
    let tagged_file = lofty::read_from_path(audio_path).map_err(|error| {
        format!(
            "Не вдалося прочитати метадані {}: {error}",
            audio_path.display()
        )
    })?;
    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag());
    Ok(tag.and_then(selected_cover).is_some())
}

pub(super) fn cleanup_multi_cover_temps(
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

/// Prepare every cover-updated file first; only then replace originals.
/// Backups make it possible to restore files if a later replacement fails.
pub(super) fn save_multiple_track_covers(
    tracks: &[PathBuf],
    picture: Option<Picture>,
) -> Result<Vec<PathBuf>, String> {
    let mut prepared = Vec::<(PathBuf, PathBuf, Option<PathBuf>)>::new();

    for track_path in tracks {
        let original_path = fs::canonicalize(track_path).map_err(|error| {
            cleanup_multi_cover_temps(&prepared, &[]);
            format!(
                "Не вдалося визначити шлях до {}: {error}",
                track_path.display()
            )
        })?;
        if prepared.iter().any(|(path, _, _)| path == &original_path) {
            continue;
        }

        // During deletion, skip files that do not currently contain a visible cover.
        if picture.is_none() {
            match has_embedded_cover(&original_path) {
                Ok(true) => {}
                Ok(false) => continue,
                Err(error) => {
                    cleanup_multi_cover_temps(&prepared, &[]);
                    return Err(error);
                }
            }
        }

        let staging_path = match create_cover_temp_path(&original_path) {
            Ok(path) => path,
            Err(error) => {
                cleanup_multi_cover_temps(&prepared, &[]);
                return Err(error);
            }
        };

        // update_embedded_cover performs the same write-and-verify sequence as
        // single-track editing, but targets this staging copy rather than the original.
        if let Err(error) = update_embedded_cover(&staging_path, picture.clone()) {
            let _ = fs::remove_file(&staging_path);
            cleanup_multi_cover_temps(&prepared, &[]);
            return Err(format!(
                "Не вдалося підготувати обкладинку для {}: {error}",
                original_path.display()
            ));
        }
        prepared.push((original_path, staging_path, None));
    }

    if prepared.is_empty() {
        let message = if picture.is_none() {
            "У вибраних файлах немає вбудованих обкладинок для видалення."
        } else {
            "Немає доступних файлів для зміни обкладинки."
        };
        return Err(message.to_owned());
    }

    for index in 0..prepared.len() {
        let original_path = prepared[index].0.clone();
        match create_cover_temp_path(&original_path) {
            Ok(backup_path) => prepared[index].2 = Some(backup_path),
            Err(error) => {
                cleanup_multi_cover_temps(&prepared, &[]);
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
            cleanup_multi_cover_temps(&prepared, &retained_backups);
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
    cleanup_multi_cover_temps(&prepared, &[]);
    Ok(updated_paths)
}

pub(super) fn report_multi_cover_success(
    updated_paths: Vec<PathBuf>,
    on_track_updated: &TrackInfoUpdateCallback,
    status_label: Option<&gtk::Label>,
    preview_box: Option<&gtk::Box>,
    preview_path: &Path,
    success_message: &'static str,
) {
    let count = updated_paths.len();

    if let Some(preview_box) = preview_box {
        replace_track_info_box(preview_box, build_cover_page_content_for_path(preview_path));
    }
    if let Some(status_label) = status_label {
        status_label.set_text(&format!("{success_message} {count} треків."));
    }

    let remaining = Rc::new(RefCell::new(updated_paths.into_iter()));
    let callback = Rc::clone(on_track_updated);
    gtk::glib::idle_add_local(move || {
        let next_path = { remaining.borrow_mut().next() };
        if let Some(path) = next_path {
            callback(path);
            gtk::glib::ControlFlow::Continue
        } else {
            gtk::glib::ControlFlow::Break
        }
    });
}

pub(super) fn start_multi_cover_save_job<F>(
    window: &adw::Window,
    preview_box: &gtk::Box,
    status_label: &gtk::Label,
    preview_path: PathBuf,
    on_track_updated: TrackInfoUpdateCallback,
    busy: Rc<Cell<bool>>,
    success_message: &'static str,
    job: F,
) where
    F: FnOnce() -> Result<Vec<PathBuf>, String> + Send + 'static,
{
    if busy.get() {
        status_label.set_text("Застосування обкладинки вже виконується.");
        return;
    }
    busy.set(true);
    status_label.set_text("Обробляю обкладинки вибраних треків…");

    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(job());
    });

    let window_weak = window.downgrade();
    let preview_weak = preview_box.downgrade();
    let status_weak = status_label.downgrade();
    gtk::glib::timeout_add_local(Duration::from_millis(100), move || {
        match receiver.try_recv() {
            Ok(Ok(updated_paths)) => {
                busy.set(false);
                let preview = preview_weak.upgrade();
                let status = status_weak.upgrade();
                report_multi_cover_success(
                    updated_paths,
                    &on_track_updated,
                    status.as_ref(),
                    preview.as_ref(),
                    &preview_path,
                    success_message,
                );
                gtk::glib::ControlFlow::Break
            }
            Ok(Err(error)) => {
                busy.set(false);
                if let Some(status) = status_weak.upgrade() {
                    status.set_text("Не вдалося застосувати обкладинку.");
                }
                if let Some(window) = window_weak.upgrade() {
                    show_cover_error(&window, &error);
                }
                gtk::glib::ControlFlow::Break
            }
            Err(TryRecvError::Empty) => gtk::glib::ControlFlow::Continue,
            Err(TryRecvError::Disconnected) => {
                busy.set(false);
                if let Some(status) = status_weak.upgrade() {
                    status.set_text("Фонове збереження обкладинки перервалося.");
                }
                if let Some(window) = window_weak.upgrade() {
                    show_cover_error(&window, "Фонове завдання завершилося без результату.");
                }
                gtk::glib::ControlFlow::Break
            }
        }
    });
}

pub(super) fn install_multi_cover_context_menu(
    window: &adw::Window,
    cover_page: &gtk::Box,
    preview_box: gtk::Box,
    selected_tracks: Vec<TrackInfo>,
    status_label: gtk::Label,
    on_track_updated: TrackInfoUpdateCallback,
) {
    let popover = gtk::Popover::new();
    popover.set_has_arrow(false);
    popover.add_css_class("quiet-player-popup");

    let menu = gtk::Box::new(gtk::Orientation::Vertical, 2);
    menu.add_css_class("quiet-player-popup-content");
    menu.add_css_class("quiet-player-popup-content-compact");
    let open_button = gtk::Button::new();
    let paste_button = gtk::Button::new();
    let delete_button = gtk::Button::new();
    delete_button.add_css_class("destructive-action");
    for (button, title) in [
        (&open_button, "Відкрити"),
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
    popover.set_parent(window);

    let busy = Rc::new(Cell::new(false));

    let popover_weak = popover.downgrade();
    let window_weak_for_open = window.downgrade();
    let selected_tracks_for_open = selected_tracks.clone();
    let on_track_updated_for_open = Rc::clone(&on_track_updated);
    let status_for_open = status_label.downgrade();
    let preview_for_open = preview_box.downgrade();
    let busy_for_open = Rc::clone(&busy);
    open_button.connect_clicked(move |_| {
        if let Some(popover) = popover_weak.upgrade() {
            popover.popdown();
        }
        let Some(window) = window_weak_for_open.upgrade() else {
            return;
        };
        let chooser = gtk::FileChooserNative::new(
            Some("Вибрати обкладинку для вибраних треків"),
            Some(&window),
            gtk::FileChooserAction::Open,
            Some("Відкрити"),
            Some("Скасувати"),
        );
        chooser.set_modal(true);
        add_cover_image_filter(&chooser);

        let window_weak = window.downgrade();
        let tracks = selected_tracks_for_open
            .iter()
            .map(|track| track.path.clone())
            .collect::<Vec<_>>();
        let preview_path = tracks.first().cloned();
        let callback = Rc::clone(&on_track_updated_for_open);
        let status = status_for_open.clone();
        let preview = preview_for_open.clone();
        let busy = Rc::clone(&busy_for_open);
        let keep_alive = Rc::new(RefCell::new(Some(chooser.clone())));
        let keep_alive_for_response = Rc::clone(&keep_alive);
        chooser.connect_response(move |dialog, response| {
            if response == gtk::ResponseType::Accept {
                if let (Some(image_path), Some(preview_path)) = (
                    dialog.file().and_then(|file| file.path()),
                    preview_path.clone(),
                ) {
                    if let (Some(window), Some(status), Some(preview_box)) =
                        (window_weak.upgrade(), status.upgrade(), preview.upgrade())
                    {
                        let tracks = tracks.clone();
                        start_multi_cover_save_job(
                            &window,
                            &preview_box,
                            &status,
                            preview_path,
                            Rc::clone(&callback),
                            Rc::clone(&busy),
                            "Обкладинку застосовано до",
                            move || {
                                read_picture_file(&image_path).and_then(|picture| {
                                    save_multiple_track_covers(&tracks, Some(picture))
                                })
                            },
                        );
                    }
                }
            }
            dialog.destroy();
            keep_alive_for_response.borrow_mut().take();
        });
        chooser.show();
    });

    let popover_weak = popover.downgrade();
    let window_weak_for_paste = window.downgrade();
    let selected_tracks_for_paste = selected_tracks.clone();
    let on_track_updated_for_paste = Rc::clone(&on_track_updated);
    let status_for_paste = status_label.downgrade();
    let preview_for_paste = preview_box.downgrade();
    let busy_for_paste = Rc::clone(&busy);
    paste_button.connect_clicked(move |_| {
        if let Some(popover) = popover_weak.upgrade() {
            popover.popdown();
        }
        let Some(window) = window_weak_for_paste.upgrade() else {
            return;
        };
        let clipboard = gtk::prelude::WidgetExt::display(&window).clipboard();
        let window_weak = window.downgrade();
        let tracks = selected_tracks_for_paste
            .iter()
            .map(|track| track.path.clone())
            .collect::<Vec<_>>();
        let preview_path = tracks.first().cloned();
        let callback = Rc::clone(&on_track_updated_for_paste);
        let status = status_for_paste.clone();
        let preview = preview_for_paste.clone();
        let busy = Rc::clone(&busy_for_paste);
        clipboard.read_texture_async(None::<&gtk::gio::Cancellable>, move |clipboard_result| {
            let Some(window) = window_weak.upgrade() else {
                return;
            };
            let texture = match clipboard_result {
                Ok(Some(texture)) => texture,
                Ok(None) => {
                    show_cover_error(&window, "У буфері обміну немає зображення.");
                    return;
                }
                Err(error) => {
                    show_cover_error(
                        &window,
                        &format!("Не вдалося прочитати зображення з буфера обміну: {error}"),
                    );
                    return;
                }
            };

            let Some(preview_path) = preview_path.clone() else {
                show_cover_error(&window, "Не знайдено вибраних аудіофайлів.");
                return;
            };
            let Some(status) = status.upgrade() else {
                return;
            };
            let Some(preview_box) = preview.upgrade() else {
                return;
            };

            let png_bytes = texture.save_to_png_bytes().as_ref().to_vec();
            let tracks = tracks.clone();
            start_multi_cover_save_job(
                &window,
                &preview_box,
                &status,
                preview_path,
                Rc::clone(&callback),
                Rc::clone(&busy),
                "Обкладинку застосовано до",
                move || {
                    let mut cursor = Cursor::new(png_bytes);
                    let mut picture = Picture::from_reader(&mut cursor)
                        .map_err(|error| format!("Не вдалося підготувати зображення: {error}"))?;
                    picture.set_pic_type(PictureType::CoverFront);
                    save_multiple_track_covers(&tracks, Some(picture))
                },
            );
        });
    });

    let popover_weak = popover.downgrade();
    let window_weak_for_delete = window.downgrade();
    let selected_tracks_for_delete = selected_tracks;
    let on_track_updated_for_delete = Rc::clone(&on_track_updated);
    let status_for_delete = status_label.downgrade();
    let preview_for_delete = preview_box.downgrade();
    let busy_for_delete = Rc::clone(&busy);
    delete_button.connect_clicked(move |_| {
        if let Some(popover) = popover_weak.upgrade() {
            popover.popdown();
        }
        let Some(window) = window_weak_for_delete.upgrade() else {
            return;
        };

        let tracks = selected_tracks_for_delete
            .iter()
            .map(|track| track.path.clone())
            .collect::<Vec<_>>();
        let Some(preview_path) = tracks.first().cloned() else {
            show_cover_error(&window, "Не знайдено вибраних аудіофайлів.");
            return;
        };

        let prompt = format!(
            "Вбудовані обкладинки буде видалено з усіх {} вибраних треків. Продовжити?",
            tracks.len()
        );
        let dialog = gtk::MessageDialog::new(
            Some(&window),
            gtk::DialogFlags::MODAL,
            gtk::MessageType::Warning,
            gtk::ButtonsType::YesNo,
            &prompt,
        );
        dialog.set_title(Some("Видалити обкладинки?"));

        let window_weak = window.downgrade();
        let status_weak = status_for_delete.clone();
        let preview_weak = preview_for_delete.clone();
        let callback = Rc::clone(&on_track_updated_for_delete);
        let busy = Rc::clone(&busy_for_delete);
        dialog.connect_response(move |dialog, response| {
            dialog.close();
            if response != gtk::ResponseType::Yes {
                return;
            }

            let (Some(window), Some(status), Some(preview_box)) = (
                window_weak.upgrade(),
                status_weak.upgrade(),
                preview_weak.upgrade(),
            ) else {
                return;
            };

            let tracks = tracks.clone();
            start_multi_cover_save_job(
                &window,
                &preview_box,
                &status,
                preview_path.clone(),
                Rc::clone(&callback),
                Rc::clone(&busy),
                "Обкладинку видалено з",
                move || save_multiple_track_covers(&tracks, None),
            );
        });
        dialog.present();
    });

    // The popup belongs to the Cover page, including its empty-state area.
    let gesture = gtk::GestureClick::new();
    gesture.set_button(gtk::gdk::BUTTON_SECONDARY);
    gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
    let window_weak = window.downgrade();
    let page_weak = cover_page.downgrade();
    let popover_weak = popover.downgrade();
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
