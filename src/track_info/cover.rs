use super::*;

pub(super) fn build_cover_page_content(track: &TrackInfo) -> gtk::Box {
    build_cover_page_content_for_path(&track.path)
}

pub(super) fn build_cover_page_content_for_path(path: &Path) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_hexpand(true);
    content.set_vexpand(true);

    if let Some(cover_path) = crate::media::artwork::extract_album_art(path) {
        let picture = gtk::Picture::for_filename(cover_path);
        picture.set_can_shrink(true);
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_hexpand(true);
        picture.set_vexpand(true);
        picture.add_css_class("quiet-player-track-info-cover-image");

        let frame = gtk::Frame::new(None);
        frame.set_hexpand(true);
        frame.set_vexpand(true);
        frame.add_css_class("quiet-player-track-info-cover-frame");
        frame.set_child(Some(&picture));
        content.append(&frame);
    } else {
        let placeholder = gtk::Label::new(Some("Обкладинка відсутня"));
        placeholder.set_hexpand(true);
        placeholder.set_vexpand(true);
        placeholder.set_halign(gtk::Align::Center);
        placeholder.set_valign(gtk::Align::Center);
        placeholder.add_css_class("quiet-player-track-info-cover-placeholder");
        content.append(&placeholder);
    }

    content
}

pub(super) fn create_cover_temp_path(audio_path: &Path) -> Result<PathBuf, String> {
    let parent = audio_path.parent().unwrap_or_else(|| Path::new("."));
    let file_name = audio_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("audio");
    let stem = audio_path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("audio");
    let extension = audio_path
        .extension()
        .and_then(|extension| extension.to_str());
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| format!("Не вдалося отримати час для тимчасового файлу: {error}"))?
        .as_nanos();
    let name = match extension {
        Some(extension) => format!(
            ".{stem}.quiet-player-cover-{}-{nonce}.{extension}",
            std::process::id()
        ),
        None => format!(
            ".{file_name}.quiet-player-cover-{}-{nonce}",
            std::process::id()
        ),
    };
    let temp_path = parent.join(name);
    fs::copy(audio_path, &temp_path)
        .map_err(|error| format!("Не вдалося створити тимчасову копію аудіофайлу: {error}"))?;
    Ok(temp_path)
}

pub(super) fn selected_cover(tag: &lofty::tag::Tag) -> Option<&Picture> {
    tag.get_picture_type(PictureType::CoverFront)
        .or_else(|| tag.pictures().first())
}

pub(super) fn read_embedded_cover(audio_path: &Path) -> Result<Picture, String> {
    let tagged_file = lofty::read_from_path(audio_path)
        .map_err(|error| format!("Не вдалося прочитати метадані аудіофайлу: {error}"))?;
    let tag = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())
        .ok_or_else(|| "У файлі немає тегу з обкладинкою.".to_owned())?;
    selected_cover(tag)
        .cloned()
        .ok_or_else(|| "Вбудована обкладинка відсутня.".to_owned())
}

pub(super) fn update_embedded_cover(
    audio_path: &Path,
    picture: Option<Picture>,
) -> Result<(), String> {
    // Resolve symlinks first so replacing the audio data never replaces a
    // library symlink itself with a regular file.
    let audio_path = fs::canonicalize(audio_path)
        .map_err(|error| format!("Не вдалося визначити шлях до аудіофайлу: {error}"))?;
    let temp_path = create_cover_temp_path(&audio_path)?;
    let expected_data = picture.as_ref().map(|picture| picture.data().to_vec());

    let result = (|| {
        let mut tagged_file = lofty::read_from_path(&temp_path)
            .map_err(|error| format!("Не вдалося прочитати аудіофайл: {error}"))?;

        let primary_tag_type = tagged_file.primary_tag_type();
        let tag_type = if tagged_file.tag(primary_tag_type).is_some() {
            primary_tag_type
        } else if let Some(tag) = tagged_file
            .first_tag()
            .filter(|tag| !tag.pictures().is_empty())
        {
            // Keep editing the same non-primary tag from which the Cover tab
            // currently reads its image. Otherwise create the writable primary tag.
            tag.tag_type()
        } else {
            primary_tag_type
        };

        if !tagged_file.tag_support(tag_type).is_writable() {
            return Err("Формат цього аудіофайлу не підтримує запис обкладинки.".to_owned());
        }

        if tagged_file.tag(tag_type).is_none() {
            tagged_file.insert_tag(Tag::new(tag_type));
        }

        let tag = tagged_file
            .tag_mut(tag_type)
            .ok_or_else(|| "Не вдалося підготувати тег для запису обкладинки.".to_owned())?;

        if picture.is_none() && tag.pictures().is_empty() {
            return Err("У метаданих цього аудіофайлу немає зображення для видалення.".to_owned());
        }

        // The Cover tab displays one embedded image. Replacing/deleting it
        // removes all pictures from the selected tag, then adds one front cover.
        while !tag.pictures().is_empty() {
            let last = tag.pictures().len() - 1;
            tag.remove_picture(last);
        }
        if let Some(picture) = picture {
            tag.push_picture(picture);
        }

        tagged_file
            .save_to_path(&temp_path, WriteOptions::default())
            .map_err(|error| format!("Не вдалося записати обкладинку в аудіофайл: {error}"))?;

        // Re-read the temporary file before replacing the original.
        let verification = lofty::read_from_path(&temp_path)
            .map_err(|error| format!("Не вдалося перевірити оновлений аудіофайл: {error}"))?;
        let verified_tag = verification
            .tag(tag_type)
            .or_else(|| verification.primary_tag());
        match expected_data.as_deref() {
            Some(expected) => {
                let actual = verified_tag.and_then(selected_cover).map(Picture::data);
                if actual != Some(expected) {
                    return Err("Перевірка не підтвердила запис нової обкладинки.".to_owned());
                }
            }
            None => {
                if verified_tag.is_some_and(|tag| !tag.pictures().is_empty()) {
                    return Err(
                        "Перевірка показала, що зображення залишилося в метаданих.".to_owned()
                    );
                }
            }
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

pub(super) fn read_picture_file(path: &Path) -> Result<Picture, String> {
    let data =
        fs::read(path).map_err(|error| format!("Не вдалося прочитати зображення: {error}"))?;
    let mut cursor = Cursor::new(data);
    let mut picture = Picture::from_reader(&mut cursor)
        .map_err(|error| format!("Формат зображення не підтримується: {error}"))?;
    picture.set_pic_type(PictureType::CoverFront);
    Ok(picture)
}

pub(super) fn refresh_cover_page(cover_page: &gtk::Box, audio_path: &Path) {
    replace_track_info_box(cover_page, build_cover_page_content_for_path(audio_path));
}

pub(super) fn add_cover_image_filter(dialog: &gtk::FileChooserNative) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Зображення"));
    for mime in [
        "image/jpeg",
        "image/png",
        "image/gif",
        "image/bmp",
        "image/tiff",
    ] {
        filter.add_mime_type(mime);
    }
    for pattern in [
        "*.jpg", "*.jpeg", "*.png", "*.gif", "*.bmp", "*.tif", "*.tiff",
    ] {
        filter.add_pattern(pattern);
    }
    dialog.add_filter(&filter);
}

pub(super) fn open_cover_image_dialog(
    window: &adw::Window,
    cover_page: &gtk::Box,
    current_track_path: Rc<RefCell<PathBuf>>,
    on_track_updated: TrackInfoUpdateCallback,
) {
    let chooser = gtk::FileChooserNative::new(
        Some("Відкрити зображення"),
        Some(window),
        gtk::FileChooserAction::Open,
        Some("Відкрити"),
        Some("Скасувати"),
    );
    add_cover_image_filter(&chooser);

    let window_weak = window.downgrade();
    let cover_page_weak = cover_page.downgrade();
    let keep_alive = Rc::new(RefCell::new(Some(chooser.clone())));
    let keep_alive_for_response = Rc::clone(&keep_alive);
    chooser.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            if let Some(image_path) = dialog.file().and_then(|file| file.path()) {
                let audio_path = current_track_path.borrow().clone();
                let result = read_picture_file(&image_path)
                    .and_then(|picture| update_embedded_cover(&audio_path, Some(picture)));
                match result {
                    Ok(()) => {
                        on_track_updated(audio_path.clone());
                        if let Some(page) = cover_page_weak.upgrade() {
                            refresh_cover_page(&page, &audio_path);
                        }
                    }
                    Err(error) => {
                        if let Some(window) = window_weak.upgrade() {
                            show_cover_error(&window, &error);
                        }
                    }
                }
            }
        }
        dialog.destroy();
        keep_alive_for_response.borrow_mut().take();
    });
    chooser.show();
}

pub(super) fn save_cover_as_dialog(window: &adw::Window, current_track_path: Rc<RefCell<PathBuf>>) {
    let audio_path = current_track_path.borrow().clone();
    let picture = match read_embedded_cover(&audio_path) {
        Ok(picture) => picture,
        Err(error) => {
            show_cover_error(window, &error);
            return;
        }
    };
    let extension = picture
        .mime_type()
        .and_then(|mime| mime.ext())
        .unwrap_or("img");

    let chooser = gtk::FileChooserNative::new(
        Some("Зберегти обкладинку як"),
        Some(window),
        gtk::FileChooserAction::Save,
        Some("Зберегти"),
        Some("Скасувати"),
    );
    chooser.set_current_name(&format!("Обкладинка.{extension}"));

    let window_weak = window.downgrade();
    let keep_alive = Rc::new(RefCell::new(Some(chooser.clone())));
    let keep_alive_for_response = Rc::clone(&keep_alive);
    chooser.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            if let Some(destination) = dialog.file().and_then(|file| file.path()) {
                if let Err(error) = fs::write(&destination, picture.data()) {
                    if let Some(window) = window_weak.upgrade() {
                        show_cover_error(
                            &window,
                            &format!("Не вдалося зберегти зображення: {error}"),
                        );
                    }
                }
            }
        }
        dialog.destroy();
        keep_alive_for_response.borrow_mut().take();
    });
    chooser.show();
}

pub(super) fn confirm_delete_cover(
    window: &adw::Window,
    cover_page: &gtk::Box,
    current_track_path: Rc<RefCell<PathBuf>>,
    on_track_updated: TrackInfoUpdateCallback,
) {
    let dialog = gtk::MessageDialog::new(
        Some(window),
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Warning,
        gtk::ButtonsType::YesNo,
        "Вбудоване зображення буде видалено з метаданих аудіофайлу.",
    );
    dialog.set_title(Some("Видалити обкладинку?"));
    let window_weak = window.downgrade();
    let cover_page_weak = cover_page.downgrade();
    dialog.connect_response(move |dialog, response| {
        dialog.close();
        if response != gtk::ResponseType::Yes {
            return;
        }

        let audio_path = current_track_path.borrow().clone();
        match update_embedded_cover(&audio_path, None) {
            Ok(()) => {
                on_track_updated(audio_path.clone());
                if let Some(page) = cover_page_weak.upgrade() {
                    refresh_cover_page(&page, &audio_path);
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

pub(super) fn copy_cover_to_clipboard(
    window: &adw::Window,
    audio_path: &Path,
) -> Result<(), String> {
    let picture = read_embedded_cover(audio_path)?;
    let pixbuf = gdk_pixbuf::Pixbuf::from_read(Cursor::new(picture.data().to_vec()))
        .map_err(|error| format!("Не вдалося декодувати обкладинку для копіювання: {error}"))?;
    let texture = gtk::gdk::Texture::for_pixbuf(&pixbuf);
    gtk::prelude::WidgetExt::display(window)
        .clipboard()
        .set_texture(&texture);
    Ok(())
}

pub(super) fn paste_cover_from_clipboard(
    window: &adw::Window,
    cover_page: &gtk::Box,
    current_track_path: Rc<RefCell<PathBuf>>,
    on_track_updated: TrackInfoUpdateCallback,
) {
    let clipboard = gtk::prelude::WidgetExt::display(window).clipboard();
    let window_weak = window.downgrade();
    let cover_page_weak = cover_page.downgrade();
    // Lock the destination to the track selected when the user chose Paste.
    let audio_path = current_track_path.borrow().clone();
    let path_for_refresh = Rc::clone(&current_track_path);

    clipboard.read_texture_async(None::<&gtk::gio::Cancellable>, move |clipboard_result| {
        let (Some(window), Some(cover_page)) = (window_weak.upgrade(), cover_page_weak.upgrade())
        else {
            return;
        };

        let result: Result<(), String> = clipboard_result
            .map_err(|error| format!("Не вдалося прочитати зображення з буфера обміну: {error}"))
            .and_then(|texture| {
                texture.ok_or_else(|| "У буфері обміну немає зображення.".to_owned())
            })
            .and_then(|texture| {
                // GDK normalizes clipboard image data to PNG. The embedded
                // source artwork itself is never resized by this conversion.
                let png_bytes = texture.save_to_png_bytes();
                let mut cursor = Cursor::new(png_bytes.as_ref().to_vec());
                let mut picture = Picture::from_reader(&mut cursor)
                    .map_err(|error| format!("Не вдалося підготувати зображення: {error}"))?;
                picture.set_pic_type(PictureType::CoverFront);
                update_embedded_cover(&audio_path, Some(picture))
            });

        match result {
            Ok(()) => {
                on_track_updated(audio_path.clone());
                // Do not replace the visible page with a stale image when the
                // user navigated to another track during the async clipboard read.
                if path_for_refresh.borrow().as_path() == audio_path.as_path() {
                    refresh_cover_page(&cover_page, &audio_path);
                }
            }
            Err(error) => show_cover_error(&window, &error),
        }
    });
}

pub(super) fn install_cover_context_menu(
    window: &adw::Window,
    cover_page: &gtk::Box,
    current_track_path: Rc<RefCell<PathBuf>>,
    on_track_updated: TrackInfoUpdateCallback,
) {
    let popover = gtk::Popover::new();
    popover.set_has_arrow(false);
    popover.add_css_class("quiet-player-popup");

    let menu = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let open_button = gtk::Button::new();
    let save_button = gtk::Button::new();
    let copy_button = gtk::Button::new();
    let paste_button = gtk::Button::new();
    let delete_button = gtk::Button::new();
    delete_button.add_css_class("destructive-action");
    menu.set_hexpand(true);
    menu.set_halign(gtk::Align::Fill);
    menu.add_css_class("quiet-player-popup-content");
    menu.add_css_class("quiet-player-popup-content-compact");

    for (button, title) in [
        (&open_button, "Відкрити"),
        (&save_button, "Зберегти як"),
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

    // Parent the popover to the window, not the replaceable contents of the
    // Cover tab. It therefore survives track navigation and empty-cover states.
    popover.set_parent(window);

    let popover_weak = popover.downgrade();
    let window_weak_for_open = window.downgrade();
    let page_weak_for_open = cover_page.downgrade();
    let path_for_open = Rc::clone(&current_track_path);
    let on_track_updated_for_open = Rc::clone(&on_track_updated);
    open_button.connect_clicked(move |_| {
        if let Some(popover) = popover_weak.upgrade() {
            popover.popdown();
        }
        let (Some(window), Some(page)) =
            (window_weak_for_open.upgrade(), page_weak_for_open.upgrade())
        else {
            return;
        };
        open_cover_image_dialog(
            &window,
            &page,
            Rc::clone(&path_for_open),
            Rc::clone(&on_track_updated_for_open),
        );
    });

    let popover_weak = popover.downgrade();
    let window_weak_for_save = window.downgrade();
    let path_for_save = Rc::clone(&current_track_path);
    save_button.connect_clicked(move |_| {
        if let Some(popover) = popover_weak.upgrade() {
            popover.popdown();
        }
        if let Some(window) = window_weak_for_save.upgrade() {
            save_cover_as_dialog(&window, Rc::clone(&path_for_save));
        }
    });

    let popover_weak = popover.downgrade();
    let window_weak_for_copy = window.downgrade();
    let path_for_copy = Rc::clone(&current_track_path);
    copy_button.connect_clicked(move |_| {
        if let Some(popover) = popover_weak.upgrade() {
            popover.popdown();
        }
        if let Some(window) = window_weak_for_copy.upgrade() {
            let audio_path = path_for_copy.borrow().clone();
            if let Err(error) = copy_cover_to_clipboard(&window, &audio_path) {
                show_cover_error(&window, &error);
            }
        }
    });

    let popover_weak = popover.downgrade();
    let window_weak_for_paste = window.downgrade();
    let page_weak_for_paste = cover_page.downgrade();
    let path_for_paste = Rc::clone(&current_track_path);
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
        paste_cover_from_clipboard(
            &window,
            &page,
            Rc::clone(&path_for_paste),
            Rc::clone(&on_track_updated_for_paste),
        );
    });

    let popover_weak = popover.downgrade();
    let window_weak_for_delete = window.downgrade();
    let page_weak_for_delete = cover_page.downgrade();
    let path_for_delete = Rc::clone(&current_track_path);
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
        confirm_delete_cover(
            &window,
            &page,
            Rc::clone(&path_for_delete),
            Rc::clone(&on_track_updated_for_delete),
        );
    });

    // Capture secondary clicks at the toplevel and check the widget ancestry.
    // This works both when the cover exists and when the empty-state label is shown.
    let gesture = gtk::GestureClick::new();
    gesture.set_button(gtk::gdk::BUTTON_SECONDARY);
    gesture.set_propagation_phase(gtk::PropagationPhase::Capture);
    let window_weak = window.downgrade();
    let cover_page_weak = cover_page.downgrade();
    let popover_weak = popover.downgrade();
    let copy_button_for_menu = copy_button.clone();
    let path_for_menu = Rc::clone(&current_track_path);
    gesture.connect_pressed(move |gesture, _press_count, x, y| {
        let (Some(window), Some(cover_page), Some(popover)) = (
            window_weak.upgrade(),
            cover_page_weak.upgrade(),
            popover_weak.upgrade(),
        ) else {
            return;
        };

        let Some(mut target) = window.pick(x, y, gtk::PickFlags::DEFAULT) else {
            return;
        };
        let cover_page_widget: gtk::Widget = cover_page.clone().upcast();
        let mut inside_cover_page = false;
        loop {
            if target == cover_page_widget {
                inside_cover_page = true;
                break;
            }
            let Some(parent) = target.parent() else {
                break;
            };
            target = parent;
        }
        if !inside_cover_page {
            return;
        }

        // Copy is available only when the current audio file actually has art.
        copy_button_for_menu
            .set_sensitive(read_embedded_cover(path_for_menu.borrow().as_path()).is_ok());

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
