use std::fs;

use adw::gtk;
use adw::prelude::*;

use crate::media::artwork::extract_album_art;
use crate::media::library::TrackInfo;

pub fn present(application: &adw::Application, track: &TrackInfo) {
    let window = adw::Window::new();
    // Associate with GtkApplication for lifecycle management only.
    // No transient parent: Track Info remains an independent top-level window.
    window.set_application(Some(application));
    window.set_title(Some("Інформація про трек"));
    window.set_modal(false);
    // Keep the window at or above the requested dimensions while allowing it to grow.
    window.set_size_request(550, 600);
    window.set_default_size(550, 600);
    window.set_resizable(true);
    window.add_css_class("quiet-player-track-info-window");

    let style_manager = adw::StyleManager::default();
    if style_manager.is_dark() {
        window.add_css_class("dark");
    } else {
        window.add_css_class("light");
    }
    let weak_window = window.downgrade();
    style_manager.connect_notify_local(Some("dark"), move |manager, _| {
        if let Some(window) = weak_window.upgrade() {
            if manager.is_dark() {
                window.remove_css_class("light");
                window.add_css_class("dark");
            } else {
                window.remove_css_class("dark");
                window.add_css_class("light");
            }
        }
    });

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.add_css_class("quiet-player-track-info-root");

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    header.set_valign(gtk::Align::Center);
    header.add_css_class("quiet-player-track-info-header");

    const ARTWORK_SIZE: i32 = 100;
    let artwork = gtk::Picture::new();
    artwork.set_size_request(ARTWORK_SIZE, ARTWORK_SIZE);
    artwork.set_can_shrink(true);
    artwork.set_content_fit(gtk::ContentFit::Cover);
    artwork.add_css_class("quiet-player-track-info-artwork");
    if let Some(path) = extract_album_art(&track.path) {
        match gdk_pixbuf::Pixbuf::from_file_at_scale(&path, ARTWORK_SIZE, ARTWORK_SIZE, true) {
            Ok(pixbuf) => {
                // Give GtkPicture a genuinely small paintable. size_request is
                // only a minimum; an original 424x424 image otherwise keeps
                // contributing its full natural size to the header layout.
                let texture = gtk::gdk::Texture::for_pixbuf(&pixbuf);
                artwork.set_paintable(Some(&texture));
            }
            Err(error) => {
                eprintln!(
                    "Quiet Player: не вдалося створити мініатюру обкладинки '{}': {error}",
                    path.display()
                );
            }
        }
    }
    header.append(&artwork);

    let heading = gtk::Box::new(gtk::Orientation::Vertical, 6);
    heading.set_hexpand(true);
    heading.set_valign(gtk::Align::Center);

    let title = gtk::Label::new(Some(&track.title));
    title.set_xalign(0.0);
    title.set_halign(gtk::Align::Fill);
    title.set_wrap(true);
    title.add_css_class("quiet-player-track-info-title");
    heading.append(&title);

    let artist = gtk::Label::new(Some(&track.artist));
    artist.set_xalign(0.0);
    artist.set_halign(gtk::Align::Fill);
    artist.set_wrap(true);
    artist.add_css_class("quiet-player-track-info-subtitle");
    heading.append(&artist);

    let album = gtk::Label::new(Some(&track.album));
    album.set_xalign(0.0);
    album.set_halign(gtk::Align::Fill);
    album.set_wrap(true);
    album.add_css_class("quiet-player-track-info-subtitle");
    heading.append(&album);

    header.append(&heading);
    root.append(&header);

    // Use the native GDK move request instead of manually moving the window.
    // This is supported by both Wayland and X11 window managers.
    let move_gesture = gtk::GestureClick::new();
    move_gesture.set_button(gtk::gdk::BUTTON_PRIMARY);
    let drag_window = window.downgrade();
    move_gesture.connect_pressed(move |gesture, _n_press, x, y| {
        let Some(drag_window) = drag_window.upgrade() else {
            return;
        };
        let Some(device) = gesture.device() else {
            return;
        };
        let timestamp = gesture
            .last_event(None)
            .map(|event| event.time())
            .unwrap_or(gtk::gdk::CURRENT_TIME);
        let Some(surface) = drag_window.surface() else {
            return;
        };
        if let Some(toplevel) = surface.downcast_ref::<gtk::gdk::Toplevel>() {
            toplevel.begin_move(&device, gtk::gdk::BUTTON_PRIMARY as i32, x, y, timestamp);
        }
    });
    header.add_controller(move_gesture);

    // The tab buttons live in the center of the window; GtkStack keeps the
    // pages visually seamless without Notebook's built-in separator lines.
    let tabs_bar = gtk::CenterBox::new();
    tabs_bar.set_hexpand(true);
    tabs_bar.add_css_class("quiet-player-track-info-tabs");

    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.add_css_class("quiet-player-track-info-stack");

    let details_page = build_details_page(track);
    details_page.add_css_class("quiet-player-track-info-page");
    let file_page = build_file_page(track);
    file_page.add_css_class("quiet-player-track-info-page");
    stack.add_titled(&details_page, Some("details"), "Деталі");
    stack.add_titled(&file_page, Some("file"), "Файл");

    // Use GTK's native tab buttons instead of custom, text-only ToggleButtons.
    let switcher = gtk::StackSwitcher::new();
    switcher.set_stack(Some(&stack));
    switcher.set_halign(gtk::Align::Center);
    tabs_bar.set_center_widget(Some(&switcher));

    root.append(&tabs_bar);
    root.append(&stack);

    window.set_content(Some(&root));
    window.present();
}

fn create_info_grid() -> (gtk::ScrolledWindow, gtk::Grid) {
    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let grid = gtk::Grid::new();
    grid.set_hexpand(true);
    grid.set_column_spacing(10);
    grid.set_row_spacing(10);
    grid.add_css_class("quiet-player-track-info-grid");
    scrolled.set_child(Some(&grid));
    (scrolled, grid)
}

fn append_field(grid: &gtk::Grid, row: &mut i32, title: &str, value: Option<&str>) {
    let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) else {
        return;
    };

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
    value_entry.set_editable(false);
    value_entry.set_hexpand(true);
    value_entry.set_valign(gtk::Align::Center);
    value_entry.add_css_class("quiet-player-track-info-value-entry");
    grid.attach(&value_entry, 1, *row, 1, 1);

    *row += 1;
}

fn append_readonly_field(grid: &gtk::Grid, row: &mut i32, title: &str, value: Option<&str>) {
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

fn metadata_value<'a>(track: &'a TrackInfo, key: &str) -> Option<&'a str> {
    track.metadata.get(key).map(String::as_str)
}

fn build_details_page(track: &TrackInfo) -> gtk::ScrolledWindow {
    let (scrolled, grid) = create_info_grid();
    let mut row = 0;
    let track_number = track.track_number.map(|value| value.to_string());
    let disc_number = track.disc_number.map(|value| value.to_string());

    append_field(&grid, &mut row, "Пісня", Some(&track.title));
    append_field(&grid, &mut row, "Виконавець", Some(&track.artist));
    append_field(&grid, &mut row, "Альбом", Some(&track.album));
    append_field(
        &grid,
        &mut row,
        "Виконавець альбому",
        metadata_value(track, "album_artist"),
    );
    append_field(
        &grid,
        &mut row,
        "Композитор",
        metadata_value(track, "composer"),
    );
    append_field(&grid, &mut row, "Жанр", metadata_value(track, "genre"));
    append_field(&grid, &mut row, "Рік", metadata_value(track, "year_date"));
    append_field(
        &grid,
        &mut row,
        "Оригінальний рік",
        metadata_value(track, "original_year"),
    );
    append_field(&grid, &mut row, "Номер треку", track_number.as_deref());
    append_field(&grid, &mut row, "Номер диска", disc_number.as_deref());
    append_field(&grid, &mut row, "BPM", metadata_value(track, "bpm"));
    append_field(
        &grid,
        &mut row,
        "Музичний ключ",
        metadata_value(track, "initial_key"),
    );
    append_field(&grid, &mut row, "Лірик", metadata_value(track, "lyricist"));
    append_field(
        &grid,
        &mut row,
        "Диригент",
        metadata_value(track, "conductor"),
    );
    append_field(
        &grid,
        &mut row,
        "Реміксер",
        metadata_value(track, "remixer"),
    );
    append_field(
        &grid,
        &mut row,
        "Продюсер",
        metadata_value(track, "producer"),
    );
    append_field(&grid, &mut row, "Видавець", metadata_value(track, "label"));
    append_field(
        &grid,
        &mut row,
        "Каталожний номер",
        metadata_value(track, "catalog_number"),
    );
    append_field(&grid, &mut row, "ISRC", metadata_value(track, "isrc"));
    append_field(&grid, &mut row, "Мова", metadata_value(track, "language"));
    append_field(&grid, &mut row, "Настрій", metadata_value(track, "mood"));
    append_field(
        &grid,
        &mut row,
        "Збірка",
        metadata_value(track, "compilation"),
    );
    append_field(
        &grid,
        &mut row,
        "Коментар",
        metadata_value(track, "comment"),
    );
    append_field(
        &grid,
        &mut row,
        "ReplayGain (трек)",
        metadata_value(track, "replaygain_track"),
    );
    append_field(
        &grid,
        &mut row,
        "ReplayGain (альбом)",
        metadata_value(track, "replaygain_album"),
    );

    scrolled
}

fn build_file_page(track: &TrackInfo) -> gtk::ScrolledWindow {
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
