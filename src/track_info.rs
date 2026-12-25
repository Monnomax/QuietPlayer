use std::fs;
use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;
use lofty::prelude::TaggedFileExt;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey};

use crate::media::library::TrackInfo;

pub type TrackInfoNavigator = Rc<dyn Fn(i8) -> Option<(TrackInfo, bool, bool)>>;

pub fn present(
    application: &adw::Application,
    track: &TrackInfo,
    navigator: TrackInfoNavigator,
    can_previous: bool,
    can_next: bool,
) {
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

    // TopBar: centered tabs and the only area that controls window movement
    // and maximize/unmaximize gestures.
    let top_bar = gtk::CenterBox::new();
    top_bar.set_hexpand(true);
    top_bar.add_css_class("quiet-player-track-info-top-bar");
    top_bar.add_css_class("quiet-player-track-info-tabs");

    // ContentBar: the stack expands to consume all space between the bars.
    let content_bar = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content_bar.set_hexpand(true);
    content_bar.set_vexpand(true);
    content_bar.add_css_class("quiet-player-track-info-content-bar");

    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.add_css_class("quiet-player-track-info-stack");

    let details_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    details_page.set_hexpand(true);
    details_page.set_vexpand(true);
    details_page.add_css_class("quiet-player-track-info-page");
    replace_track_info_page(&details_page, build_details_page(track));

    // Cover page stays between Details and File in the StackSwitcher order.
    let cover_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    cover_page.set_hexpand(true);
    cover_page.set_vexpand(true);
    cover_page.add_css_class("quiet-player-track-info-page");
    replace_track_info_box(&cover_page, build_cover_page_content(track));

    // Lyrics is the third tab: Details, Cover, Lyrics, File.
    let lyrics_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    lyrics_page.set_hexpand(true);
    lyrics_page.set_vexpand(true);
    lyrics_page.add_css_class("quiet-player-track-info-page");
    replace_track_info_box(&lyrics_page, build_lyrics_page_content(track));

    let file_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    file_page.set_hexpand(true);
    file_page.set_vexpand(true);
    file_page.add_css_class("quiet-player-track-info-page");
    replace_track_info_page(&file_page, build_file_page(track));

    stack.add_titled(&details_page, Some("details"), "Деталі");
    stack.add_titled(&cover_page, Some("cover"), "Обкладинка");
    stack.add_titled(&lyrics_page, Some("lyrics"), "Текст");
    stack.add_titled(&file_page, Some("file"), "Файл");

    // Use GTK's native tab buttons instead of custom, text-only ToggleButtons.
    let switcher = gtk::StackSwitcher::new();
    switcher.set_stack(Some(&stack));
    switcher.add_css_class("quiet-player-track-info-switcher");
    switcher.set_halign(gtk::Align::Center);
    top_bar.set_center_widget(Some(&switcher));

    content_bar.append(&stack);
    root.append(&top_bar);
    root.append(&content_bar);

    // Bottom controls: navigation on the left, dialog actions on the right.
    let bottom_bar = gtk::CenterBox::new();
    bottom_bar.set_hexpand(true);
    bottom_bar.add_css_class("quiet-player-track-info-bottom-bar");
    bottom_bar.add_css_class("quiet-player-track-info-footer");

    let navigation = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    navigation.add_css_class("quiet-player-track-info-footer-navigation");

    let previous_button = gtk::Button::new();
    previous_button.add_css_class("flat");
    previous_button.add_css_class("quiet-player-track-info-navigation-button");
    previous_button.set_tooltip_text(Some("Попередній трек"));
    let previous_icon_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/data/icons/hicolor/scalable/actions/go-previous-symbolic.svg"
    );
    let previous_image = if std::path::Path::new(previous_icon_path).is_file() {
        gtk::Image::from_file(previous_icon_path)
    } else {
        gtk::Image::from_icon_name("go-previous-symbolic")
    };
    previous_image.set_pixel_size(18);
    previous_button.set_child(Some(&previous_image));
    // Track navigation will be connected when the TrackInfo window receives
    // the current selection context.
    previous_button.set_sensitive(can_previous);

    let next_button = gtk::Button::new();
    next_button.add_css_class("flat");
    next_button.add_css_class("quiet-player-track-info-navigation-button");
    next_button.set_tooltip_text(Some("Наступний трек"));
    let next_icon_path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/data/icons/hicolor/scalable/actions/go-next-symbolic.svg"
    );
    let next_image = if std::path::Path::new(next_icon_path).is_file() {
        gtk::Image::from_file(next_icon_path)
    } else {
        gtk::Image::from_icon_name("go-next-symbolic")
    };
    next_image.set_pixel_size(18);
    next_button.set_child(Some(&next_image));
    next_button.set_sensitive(can_next);

    navigation.append(&previous_button);
    navigation.append(&next_button);

    let navigator_for_previous = Rc::clone(&navigator);
    let details_page_for_previous = details_page.clone();
    let cover_page_for_previous = cover_page.clone();
    let lyrics_page_for_previous = lyrics_page.clone();
    let file_page_for_previous = file_page.clone();
    let previous_button_for_previous = previous_button.downgrade();
    let next_button_for_previous = next_button.downgrade();
    previous_button.connect_clicked(move |_| {
        let Some((target_track, can_previous, can_next)) = navigator_for_previous(-1) else {
            return;
        };
        replace_track_info_page(
            &details_page_for_previous,
            build_details_page(&target_track),
        );
        replace_track_info_box(
            &cover_page_for_previous,
            build_cover_page_content(&target_track),
        );
        replace_track_info_box(
            &lyrics_page_for_previous,
            build_lyrics_page_content(&target_track),
        );
        replace_track_info_page(&file_page_for_previous, build_file_page(&target_track));
        if let Some(button) = previous_button_for_previous.upgrade() {
            button.set_sensitive(can_previous);
        }
        if let Some(button) = next_button_for_previous.upgrade() {
            button.set_sensitive(can_next);
        }
    });

    let navigator_for_next = Rc::clone(&navigator);
    let details_page_for_next = details_page.clone();
    let cover_page_for_next = cover_page.clone();
    let lyrics_page_for_next = lyrics_page.clone();
    let file_page_for_next = file_page.clone();
    let previous_button_for_next = previous_button.downgrade();
    let next_button_for_next = next_button.downgrade();
    next_button.connect_clicked(move |_| {
        let Some((target_track, can_previous, can_next)) = navigator_for_next(1) else {
            return;
        };
        replace_track_info_page(&details_page_for_next, build_details_page(&target_track));
        replace_track_info_box(
            &cover_page_for_next,
            build_cover_page_content(&target_track),
        );
        replace_track_info_box(
            &lyrics_page_for_next,
            build_lyrics_page_content(&target_track),
        );
        replace_track_info_page(&file_page_for_next, build_file_page(&target_track));
        if let Some(button) = previous_button_for_next.upgrade() {
            button.set_sensitive(can_previous);
        }
        if let Some(button) = next_button_for_next.upgrade() {
            button.set_sensitive(can_next);
        }
    });

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.add_css_class("quiet-player-track-info-footer-actions");

    let cancel_button = gtk::Button::with_label("Скасувати");
    let cancel_window = window.clone();
    cancel_button.connect_clicked(move |_| {
        cancel_window.close();
    });

    let save_button = gtk::Button::with_label("Зберегти");
    save_button.add_css_class("suggested-action");
    save_button.set_sensitive(false);
    save_button.set_tooltip_text(Some(
        "Збереження стане доступним після реалізації редагування метаданих",
    ));

    actions.append(&cancel_button);
    actions.append(&save_button);

    // BottomBar has only functional controls: navigation on the left and
    // dialog actions on the right. It has no window-dragging area.
    bottom_bar.set_start_widget(Some(&navigation));
    bottom_bar.set_end_widget(Some(&actions));
    root.append(&bottom_bar);

    install_track_info_window_interactions(&window, &top_bar);

    window.set_content(Some(&root));
    window.present();
}

/// Installs window interactions that are active only over the TopBar.
/// The click gesture handles double-click; dragging starts only after the
/// pointer has moved at least 8 px, matching MainBar's interaction model.
fn install_track_info_window_interactions(window: &adw::Window, top_bar: &gtk::CenterBox) {
    use std::cell::{Cell, RefCell};

    let click = gtk::GestureClick::new();
    click.set_button(gtk::gdk::BUTTON_PRIMARY);
    click.set_propagation_phase(gtk::PropagationPhase::Capture);

    let window_for_click = window.downgrade();
    let top_bar_for_click = top_bar.downgrade();
    click.connect_pressed(move |gesture, press_count, x, y| {
        let (Some(window), Some(top_bar)) =
            (window_for_click.upgrade(), top_bar_for_click.upgrade())
        else {
            let _ = gesture.set_state(gtk::EventSequenceState::Denied);
            return;
        };

        match track_info_top_bar_target(&window, &top_bar, x, y) {
            Some(true) | None => {
                let _ = gesture.set_state(gtk::EventSequenceState::Denied);
            }
            Some(false) => {
                let _ = gesture.set_state(gtk::EventSequenceState::Claimed);
                if press_count == 2 {
                    if window.is_maximized() {
                        window.unmaximize();
                    } else {
                        window.maximize();
                    }
                }
            }
        }
    });

    let drag = gtk::GestureDrag::new();
    drag.set_button(gtk::gdk::BUTTON_PRIMARY);
    drag.set_propagation_phase(gtk::PropagationPhase::Capture);

    let drag_candidate = Rc::new(Cell::new(false));
    let drag_started = Rc::new(Cell::new(false));
    let drag_origin = Rc::new(Cell::new((0.0_f64, 0.0_f64)));
    let drag_device = Rc::new(RefCell::new(None::<gtk::gdk::Device>));
    let drag_timestamp = Rc::new(Cell::new(gtk::gdk::CURRENT_TIME));

    {
        let candidate = Rc::clone(&drag_candidate);
        let started = Rc::clone(&drag_started);
        let origin = Rc::clone(&drag_origin);
        let device_slot = Rc::clone(&drag_device);
        let timestamp_slot = Rc::clone(&drag_timestamp);
        let window_for_drag = window.downgrade();
        let top_bar_for_drag = top_bar.downgrade();

        drag.connect_drag_begin(move |gesture, start_x, start_y| {
            let (Some(window), Some(top_bar)) =
                (window_for_drag.upgrade(), top_bar_for_drag.upgrade())
            else {
                candidate.set(false);
                let _ = gesture.set_state(gtk::EventSequenceState::Denied);
                return;
            };

            candidate
                .set(track_info_top_bar_target(&window, &top_bar, start_x, start_y) == Some(false));
            started.set(false);
            origin.set((start_x, start_y));
            *device_slot.borrow_mut() = gesture.device();
            timestamp_slot.set(
                gesture
                    .last_event(None)
                    .map(|event| event.time())
                    .unwrap_or(gtk::gdk::CURRENT_TIME),
            );
        });
    }

    {
        let candidate = Rc::clone(&drag_candidate);
        let started = Rc::clone(&drag_started);
        let origin = Rc::clone(&drag_origin);
        let device_slot = Rc::clone(&drag_device);
        let timestamp_slot = Rc::clone(&drag_timestamp);
        let window_for_update = window.downgrade();

        drag.connect_drag_update(move |gesture, offset_x, offset_y| {
            const DRAG_THRESHOLD: f64 = 8.0;
            if !candidate.get() || started.get() || offset_x.hypot(offset_y) < DRAG_THRESHOLD {
                return;
            }

            let Some(window) = window_for_update.upgrade() else {
                candidate.set(false);
                return;
            };
            let device = device_slot.borrow().clone().or_else(|| gesture.device());
            let Some(device) = device else {
                candidate.set(false);
                return;
            };
            let Some(surface) = window.surface() else {
                candidate.set(false);
                return;
            };
            let Some(toplevel) = surface.downcast_ref::<gtk::gdk::Toplevel>() else {
                candidate.set(false);
                return;
            };

            // Gesture coordinates are relative to GtkWindow, which shares the
            // toplevel surface coordinate space used by GDK's begin_move().
            let (start_x, start_y) = origin.get();
            toplevel.begin_move(
                &device,
                gtk::gdk::BUTTON_PRIMARY as i32,
                start_x,
                start_y,
                timestamp_slot.get(),
            );
            started.set(true);
        });
    }

    let reset_drag = {
        let candidate = Rc::clone(&drag_candidate);
        let started = Rc::clone(&drag_started);
        let device_slot = Rc::clone(&drag_device);
        move || {
            candidate.set(false);
            started.set(false);
            *device_slot.borrow_mut() = None;
        }
    };

    {
        let reset = reset_drag.clone();
        drag.connect_drag_end(move |_gesture, _offset_x, _offset_y| reset());
    }
    drag.connect_cancel(move |_gesture, _sequence| reset_drag());

    // Both recognizers must observe the same press: click toggles maximization,
    // while drag requests a move only after real pointer displacement.
    click.group_with(&drag);
    window.add_controller(click);
    window.add_controller(drag);
}

/// Returns Some(false) only for a non-interactive point inside TopBar.
/// Interactive children keep their own click behavior; points outside TopBar
/// are rejected so the rest of TrackInfo never moves or maximizes the window.
fn track_info_top_bar_target(
    window: &adw::Window,
    top_bar: &gtk::CenterBox,
    x: f64,
    y: f64,
) -> Option<bool> {
    let mut target = window.pick(x, y, gtk::PickFlags::DEFAULT)?;
    let top_bar_widget: gtk::Widget = top_bar.clone().upcast();
    let mut interactive = false;

    loop {
        if target.is::<gtk::Button>()
            || target.is::<gtk::Editable>()
            || target.is::<gtk::TextView>()
            || target.is::<gtk::Range>()
            || target.is::<gtk::Scrollbar>()
            || target.is::<gtk::DropDown>()
            || target.is::<gtk::Switch>()
            || target.is::<gtk::CheckButton>()
            || target.is::<gtk::MenuButton>()
            || target.is_focusable()
        {
            interactive = true;
        }

        if target == top_bar_widget {
            return Some(interactive);
        }

        target = target.parent()?;
    }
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

fn append_number_field(
    grid: &gtk::Grid,
    row: &mut i32,
    title: &str,
    current: Option<u32>,
    total: Option<u32>,
) {
    if current.is_none() && total.is_none() {
        return;
    }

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
    values.append(&current_entry);

    let separator = gtk::Label::new(Some("/"));
    separator.set_xalign(0.5);
    separator.set_valign(gtk::Align::Center);
    values.append(&separator);

    let total_entry = create_number_entry(total);
    values.append(&total_entry);

    grid.attach(&values, 1, *row, 1, 1);
    *row += 1;
}

fn create_number_entry(value: Option<u32>) -> gtk::Entry {
    let entry = gtk::Entry::new();
    if let Some(value) = value {
        entry.set_text(&value.to_string());
    }
    entry.set_editable(false);
    entry.set_hexpand(false);
    entry.set_halign(gtk::Align::Start);
    entry.set_valign(gtk::Align::Center);
    entry.set_size_request(40, 34);
    entry.set_width_chars(2);
    entry.set_max_width_chars(2);
    gtk::prelude::EntryExt::set_alignment(&entry, 0.5);
    entry.add_css_class("quiet-player-track-info-value-entry");
    entry.add_css_class("quiet-player-track-info-number-entry");
    entry
}

fn read_number_totals(path: &std::path::Path) -> (Option<u32>, Option<u32>) {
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
    let (track_number_total, disc_number_total) = read_number_totals(&track.path);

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
    append_number_field(
        &grid,
        &mut row,
        "Номер треку",
        track.track_number,
        track_number_total,
    );
    append_number_field(
        &grid,
        &mut row,
        "Номер диска",
        track.disc_number,
        disc_number_total,
    );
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

fn replace_track_info_page(container: &gtk::Box, content: gtk::ScrolledWindow) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
    content.add_css_class("quiet-player-track-info-page");
    container.append(&content);
}

fn replace_track_info_box(container: &gtk::Box, content: gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
    content.add_css_class("quiet-player-track-info-cover-content");
    container.append(&content);
}

fn build_cover_page_content(track: &TrackInfo) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_hexpand(true);
    content.set_vexpand(true);

    if let Some(cover_path) = crate::media::artwork::extract_album_art(&track.path) {
        let picture = gtk::Picture::for_filename(cover_path);
        picture.set_can_shrink(true);
        picture.set_content_fit(gtk::ContentFit::Contain);
        picture.set_hexpand(true);
        picture.set_vexpand(true);
        picture.add_css_class("quiet-player-track-info-cover-image");
        content.append(&picture);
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

fn read_track_lyrics(path: &std::path::Path) -> Option<String> {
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

fn build_lyrics_page_content(track: &TrackInfo) -> gtk::Box {
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_hexpand(true);
    content.set_vexpand(true);

    if let Some(lyrics) = read_track_lyrics(&track.path) {
        let scrolled = gtk::ScrolledWindow::new();
        scrolled.set_hexpand(true);
        scrolled.set_vexpand(true);
        scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scrolled.add_css_class("quiet-player-track-info-lyrics-scroll");

        let text = gtk::TextView::new();
        text.set_editable(false);
        text.set_cursor_visible(false);
        text.set_wrap_mode(gtk::WrapMode::WordChar);
        text.set_hexpand(true);
        text.set_vexpand(true);
        text.add_css_class("quiet-player-track-info-lyrics-text");
        text.buffer().set_text(&lyrics);
        scrolled.set_child(Some(&text));
        content.append(&scrolled);
    } else {
        let placeholder = gtk::Label::new(Some("Текст пісні відсутній"));
        placeholder.set_hexpand(true);
        placeholder.set_vexpand(true);
        placeholder.set_halign(gtk::Align::Center);
        placeholder.set_valign(gtk::Align::Center);
        placeholder.add_css_class("quiet-player-track-info-lyrics-placeholder");
        content.append(&placeholder);
    }

    content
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
