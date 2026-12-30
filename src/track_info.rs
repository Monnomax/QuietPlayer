use std::cell::{Cell, RefCell};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{self, TryRecvError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::media::library::TrackInfo;
use adw::gtk;
use adw::prelude::*;
use lofty::config::WriteOptions;
use lofty::file::AudioFile;
use lofty::picture::{Picture, PictureType};
use lofty::prelude::TaggedFileExt;
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag};

pub type TrackInfoNavigator = Rc<dyn Fn(i8) -> Option<(TrackInfo, bool, bool)>>;
pub type TrackInfoUpdateCallback = Rc<dyn Fn(PathBuf)>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct TrackDetailsEditValues {
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    composer: String,
    genre: String,
    year: String,
    track_number: String,
    track_total: String,
    disc_number: String,
    disc_total: String,
    comment: String,
}

#[derive(Clone, Copy)]
enum MultiTrackDetailsField {
    Artist,
    Album,
    AlbumArtist,
    Composer,
    Genre,
    Year,
    TrackTotal,
    DiscNumber,
    DiscTotal,
    Comment,
}

#[derive(Clone, Debug, Default)]
struct MultiTrackDetailsPatch {
    title: Option<Option<String>>,
    artist: Option<Option<String>>,
    album: Option<Option<String>>,
    album_artist: Option<Option<String>>,
    composer: Option<Option<String>>,
    genre: Option<Option<String>>,
    year: Option<Option<String>>,
    track_number: Option<Option<String>>,
    track_total: Option<Option<String>>,
    disc_number: Option<Option<String>>,
    disc_total: Option<Option<String>>,
    comment: Option<Option<String>>,
}

impl MultiTrackDetailsPatch {
    fn set(&mut self, field: MultiTrackDetailsField, value: Option<String>) {
        let value = Some(value);
        match field {
            MultiTrackDetailsField::Artist => self.artist = value,
            MultiTrackDetailsField::Album => self.album = value,
            MultiTrackDetailsField::AlbumArtist => self.album_artist = value,
            MultiTrackDetailsField::Composer => self.composer = value,
            MultiTrackDetailsField::Genre => self.genre = value,
            MultiTrackDetailsField::Year => self.year = value,
            MultiTrackDetailsField::TrackTotal => self.track_total = value,
            MultiTrackDetailsField::DiscNumber => self.disc_number = value,
            MultiTrackDetailsField::DiscTotal => self.disc_total = value,
            MultiTrackDetailsField::Comment => self.comment = value,
        }
    }

    fn has_changes(&self) -> bool {
        self.title.is_some()
            || self.artist.is_some()
            || self.album.is_some()
            || self.album_artist.is_some()
            || self.composer.is_some()
            || self.genre.is_some()
            || self.year.is_some()
            || self.track_number.is_some()
            || self.track_total.is_some()
            || self.disc_number.is_some()
            || self.disc_total.is_some()
            || self.comment.is_some()
    }
}

/// Open a focused Details editor for a multi-selection. Other TrackInfo tabs
/// intentionally remain available only in the single-track editor.
pub fn present_multiple_details(
    application: &adw::Application,
    tracks: &[TrackInfo],
    on_track_updated: TrackInfoUpdateCallback,
) {
    if tracks.len() < 2 {
        return;
    }

    let initial_values = match tracks
        .iter()
        .map(|track| read_track_details_edit_values(&track.path))
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(values) => values,
        Err(error) => {
            show_multi_details_error(&error);
            return;
        }
    };

    let window = adw::Window::new();
    window.set_application(Some(application));
    window.set_title(Some("Інформація про вибрані треки"));
    window.set_modal(false);
    window.set_size_request(500, 650);
    window.set_default_size(500, 650);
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

    let top_bar = gtk::CenterBox::new();
    top_bar.add_css_class("quiet-player-track-info-top-bar");
    top_bar.add_css_class("quiet-player-window-tab-bar");
    crate::window_bars::configure_top_bar(&top_bar);

    let content_bar = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content_bar.set_hexpand(true);
    content_bar.set_vexpand(true);
    content_bar.add_css_class("quiet-player-track-info-content-bar");

    let save_button = gtk::Button::with_label("Зберегти");
    save_button.add_css_class("suggested-action");
    save_button.set_sensitive(false);
    save_button.set_tooltip_text(Some(
        "Застосувати змінені властивості до всіх вибраних треків",
    ));
    let patch_state = Rc::new(RefCell::new(MultiTrackDetailsPatch::default()));
    let close_without_confirmation = Rc::new(Cell::new(false));
    let patch_state_for_close_guard = Rc::clone(&patch_state);
    install_track_info_close_guard(
        &window,
        move || patch_state_for_close_guard.borrow().has_changes(),
        Rc::clone(&close_without_confirmation),
    );

    let details_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    details_page.set_hexpand(true);
    details_page.set_vexpand(true);
    details_page.add_css_class("quiet-player-track-info-page");
    replace_track_info_page(&details_page, build_multi_details_page(&initial_values));
    install_multi_details_editor_tracking(
        &details_page,
        Rc::clone(&patch_state),
        save_button.clone(),
    );

    let stack = gtk::Stack::new();
    stack.set_hexpand(true);
    stack.set_vexpand(true);
    stack.add_css_class("quiet-player-track-info-stack");
    stack.add_titled(&details_page, Some("details"), "Деталі");

    let cover_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    cover_page.set_hexpand(true);
    cover_page.set_vexpand(true);
    cover_page.add_css_class("quiet-player-track-info-page");
    let (cover_content, cover_preview, cover_status) =
        build_multi_cover_page(tracks.len(), &tracks[0].path);
    cover_page.append(&cover_content);
    stack.add_titled(&cover_page, Some("cover"), "Обкладинка");

    let switcher = gtk::StackSwitcher::new();
    switcher.set_stack(Some(&stack));
    switcher.add_css_class("quiet-player-window-tab-switcher");
    crate::window_bars::configure_stack_switcher(&switcher);
    top_bar.set_center_widget(Some(&switcher));
    content_bar.append(&stack);

    install_multi_cover_context_menu(
        &window,
        &cover_page,
        cover_preview,
        tracks.to_vec(),
        cover_status,
        Rc::clone(&on_track_updated),
    );

    let bottom_bar = gtk::CenterBox::new();
    bottom_bar.add_css_class("quiet-player-track-info-bottom-bar");
    bottom_bar.add_css_class("quiet-player-track-info-footer");
    crate::window_bars::configure_bottom_bar(&bottom_bar);

    let selection_label = gtk::Label::new(Some(&format!("Вибрано: {}", tracks.len())));
    selection_label.add_css_class("quiet-player-track-info-label");
    selection_label.set_valign(gtk::Align::Center);
    selection_label.set_margin_start(crate::window_bars::BAR_SIDE_INSET);

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.add_css_class("quiet-player-track-info-footer-actions");
    actions.set_valign(gtk::Align::Center);
    actions.set_margin_top(crate::window_bars::BAR_VERTICAL_INSET);
    actions.set_margin_bottom(crate::window_bars::BAR_VERTICAL_INSET);
    actions.set_margin_end(crate::window_bars::BAR_SIDE_INSET);
    let cancel_button = gtk::Button::with_label("Скасувати");
    let cancel_window = window.clone();
    let close_without_confirmation_for_cancel = Rc::clone(&close_without_confirmation);
    cancel_button.connect_clicked(move |_| {
        close_without_confirmation_for_cancel.set(true);
        cancel_window.close();
    });

    let selected_tracks = tracks.to_vec();
    let patch_for_save = Rc::clone(&patch_state);
    let save_button_for_save = save_button.clone();
    let on_track_updated_for_save = Rc::clone(&on_track_updated);
    let window_for_save = window.downgrade();
    save_button.connect_clicked(move |_| {
        let patch = patch_for_save.borrow().clone();
        if !patch.has_changes() {
            return;
        }
        match save_multiple_track_details(&selected_tracks, &patch) {
            Ok(updated_paths) => {
                for path in updated_paths {
                    on_track_updated_for_save(path);
                }
                *patch_for_save.borrow_mut() = MultiTrackDetailsPatch::default();
                save_button_for_save.set_sensitive(false);
            }
            Err(error) => {
                if let Some(window) = window_for_save.upgrade() {
                    show_cover_error(&window, &error);
                }
            }
        }
    });

    actions.append(&cancel_button);
    actions.append(&save_button);
    bottom_bar.set_start_widget(Some(&selection_label));
    bottom_bar.set_end_widget(Some(&actions));

    root.append(&top_bar);
    root.append(&content_bar);
    root.append(&bottom_bar);
    install_window_top_bar_interactions(&window, &top_bar);
    window.set_content(Some(&root));
    window.present();
}

pub fn present(
    application: &adw::Application,
    track: &TrackInfo,
    navigator: TrackInfoNavigator,
    on_track_updated: TrackInfoUpdateCallback,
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
    window.set_size_request(500, 650);
    window.set_default_size(500, 650);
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
    top_bar.add_css_class("quiet-player-track-info-top-bar");
    top_bar.add_css_class("quiet-player-window-tab-bar");
    crate::window_bars::configure_top_bar(&top_bar);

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
    let current_track_path = Rc::new(RefCell::new(track.path.clone()));
    let lyrics_edit_state = Rc::new(RefCell::new(None::<(PathBuf, String)>));
    let details_edit_state = Rc::new(RefCell::new(None::<(PathBuf, TrackDetailsEditValues)>));
    let close_without_confirmation = Rc::new(Cell::new(false));
    let lyrics_edit_state_for_close_guard = Rc::clone(&lyrics_edit_state);
    let details_edit_state_for_close_guard = Rc::clone(&details_edit_state);
    install_track_info_close_guard(
        &window,
        move || {
            lyrics_edit_state_for_close_guard.borrow().is_some()
                || details_edit_state_for_close_guard.borrow().is_some()
        },
        Rc::clone(&close_without_confirmation),
    );
    let lyrics_save_button_slot = Rc::new(RefCell::new(None::<gtk::Button>));
    install_details_editor_tracking(
        &details_page,
        Rc::clone(&current_track_path),
        Rc::clone(&lyrics_edit_state),
        Rc::clone(&details_edit_state),
        Rc::clone(&lyrics_save_button_slot),
    );
    install_cover_context_menu(
        &window,
        &cover_page,
        Rc::clone(&current_track_path),
        Rc::clone(&on_track_updated),
    );

    // Lyrics is the third tab: Details, Cover, Lyrics, File.
    let lyrics_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    lyrics_page.set_hexpand(true);
    lyrics_page.set_vexpand(true);
    lyrics_page.add_css_class("quiet-player-track-info-page");
    replace_track_info_box(&lyrics_page, build_lyrics_page_content(track));
    install_lyrics_editor_tracking(
        &lyrics_page,
        Rc::clone(&current_track_path),
        Rc::clone(&lyrics_edit_state),
        Rc::clone(&details_edit_state),
        Rc::clone(&lyrics_save_button_slot),
    );
    install_lyrics_context_menu(
        &window,
        &lyrics_page,
        Rc::clone(&current_track_path),
        Rc::clone(&lyrics_edit_state),
        Rc::clone(&details_edit_state),
        Rc::clone(&lyrics_save_button_slot),
        Rc::clone(&on_track_updated),
    );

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
    switcher.add_css_class("quiet-player-window-tab-switcher");
    crate::window_bars::configure_stack_switcher(&switcher);
    top_bar.set_center_widget(Some(&switcher));

    content_bar.append(&stack);
    root.append(&top_bar);
    root.append(&content_bar);

    // Bottom controls: navigation on the left, dialog actions on the right.
    let bottom_bar = gtk::CenterBox::new();
    bottom_bar.add_css_class("quiet-player-track-info-bottom-bar");
    bottom_bar.add_css_class("quiet-player-track-info-footer");
    crate::window_bars::configure_bottom_bar(&bottom_bar);

    let navigation = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    navigation.add_css_class("quiet-player-track-info-footer-navigation");
    navigation.set_valign(gtk::Align::Center);
    navigation.set_margin_start(crate::window_bars::BAR_SIDE_INSET);
    navigation.set_margin_top(crate::window_bars::BAR_VERTICAL_INSET);
    navigation.set_margin_bottom(crate::window_bars::BAR_VERTICAL_INSET);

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
    let current_track_path_for_previous = Rc::clone(&current_track_path);
    let lyrics_page_for_previous = lyrics_page.clone();
    let lyrics_edit_state_for_previous = Rc::clone(&lyrics_edit_state);
    let details_edit_state_for_previous = Rc::clone(&details_edit_state);
    let lyrics_save_button_slot_for_previous = Rc::clone(&lyrics_save_button_slot);
    let on_track_updated_for_previous = Rc::clone(&on_track_updated);
    let window_for_previous = window.downgrade();
    let file_page_for_previous = file_page.clone();
    let previous_button_for_previous = previous_button.downgrade();
    let next_button_for_previous = next_button.downgrade();
    previous_button.connect_clicked(move |_| {
        if let Err(error) = save_pending_track_changes(
            &lyrics_edit_state_for_previous,
            &details_edit_state_for_previous,
            &lyrics_save_button_slot_for_previous,
            &on_track_updated_for_previous,
        ) {
            if let Some(window) = window_for_previous.upgrade() {
                show_cover_error(&window, &error);
            }
            return;
        }
        let Some((target_track, can_previous, can_next)) = navigator_for_previous(-1) else {
            return;
        };
        *current_track_path_for_previous.borrow_mut() = target_track.path.clone();
        replace_track_info_page(
            &details_page_for_previous,
            build_details_page(&target_track),
        );
        install_details_editor_tracking(
            &details_page_for_previous,
            Rc::clone(&current_track_path_for_previous),
            Rc::clone(&lyrics_edit_state_for_previous),
            Rc::clone(&details_edit_state_for_previous),
            Rc::clone(&lyrics_save_button_slot_for_previous),
        );
        replace_track_info_box(
            &cover_page_for_previous,
            build_cover_page_content(&target_track),
        );
        replace_track_info_box(
            &lyrics_page_for_previous,
            build_lyrics_page_content(&target_track),
        );
        install_lyrics_editor_tracking(
            &lyrics_page_for_previous,
            Rc::clone(&current_track_path_for_previous),
            Rc::clone(&lyrics_edit_state_for_previous),
            Rc::clone(&details_edit_state_for_previous),
            Rc::clone(&lyrics_save_button_slot_for_previous),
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
    let current_track_path_for_next = Rc::clone(&current_track_path);
    let lyrics_page_for_next = lyrics_page.clone();
    let lyrics_edit_state_for_next = Rc::clone(&lyrics_edit_state);
    let details_edit_state_for_next = Rc::clone(&details_edit_state);
    let lyrics_save_button_slot_for_next = Rc::clone(&lyrics_save_button_slot);
    let on_track_updated_for_next = Rc::clone(&on_track_updated);
    let window_for_next = window.downgrade();
    let file_page_for_next = file_page.clone();
    let previous_button_for_next = previous_button.downgrade();
    let next_button_for_next = next_button.downgrade();
    next_button.connect_clicked(move |_| {
        if let Err(error) = save_pending_track_changes(
            &lyrics_edit_state_for_next,
            &details_edit_state_for_next,
            &lyrics_save_button_slot_for_next,
            &on_track_updated_for_next,
        ) {
            if let Some(window) = window_for_next.upgrade() {
                show_cover_error(&window, &error);
            }
            return;
        }
        let Some((target_track, can_previous, can_next)) = navigator_for_next(1) else {
            return;
        };
        *current_track_path_for_next.borrow_mut() = target_track.path.clone();
        replace_track_info_page(&details_page_for_next, build_details_page(&target_track));
        install_details_editor_tracking(
            &details_page_for_next,
            Rc::clone(&current_track_path_for_next),
            Rc::clone(&lyrics_edit_state_for_next),
            Rc::clone(&details_edit_state_for_next),
            Rc::clone(&lyrics_save_button_slot_for_next),
        );
        replace_track_info_box(
            &cover_page_for_next,
            build_cover_page_content(&target_track),
        );
        replace_track_info_box(
            &lyrics_page_for_next,
            build_lyrics_page_content(&target_track),
        );
        install_lyrics_editor_tracking(
            &lyrics_page_for_next,
            Rc::clone(&current_track_path_for_next),
            Rc::clone(&lyrics_edit_state_for_next),
            Rc::clone(&details_edit_state_for_next),
            Rc::clone(&lyrics_save_button_slot_for_next),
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
    actions.set_valign(gtk::Align::Center);
    actions.set_margin_top(crate::window_bars::BAR_VERTICAL_INSET);
    actions.set_margin_bottom(crate::window_bars::BAR_VERTICAL_INSET);
    actions.set_margin_end(crate::window_bars::BAR_SIDE_INSET);

    let cancel_button = gtk::Button::with_label("Скасувати");
    let cancel_window = window.clone();
    let close_without_confirmation_for_cancel = Rc::clone(&close_without_confirmation);
    cancel_button.connect_clicked(move |_| {
        close_without_confirmation_for_cancel.set(true);
        cancel_window.close();
    });

    let save_button = gtk::Button::with_label("Зберегти");
    save_button.add_css_class("suggested-action");
    save_button.set_sensitive(false);
    save_button.set_tooltip_text(Some("Зберегти зміни у вкладках «Деталі» та «Текст»"));
    *lyrics_save_button_slot.borrow_mut() = Some(save_button.clone());

    let lyrics_edit_state_for_save = Rc::clone(&lyrics_edit_state);
    let details_edit_state_for_save = Rc::clone(&details_edit_state);
    let lyrics_save_button_slot_for_save = Rc::clone(&lyrics_save_button_slot);
    let on_track_updated_for_save = Rc::clone(&on_track_updated);
    let window_for_save = window.downgrade();
    save_button.connect_clicked(move |_| {
        if let Err(error) = save_pending_track_changes(
            &lyrics_edit_state_for_save,
            &details_edit_state_for_save,
            &lyrics_save_button_slot_for_save,
            &on_track_updated_for_save,
        ) {
            if let Some(window) = window_for_save.upgrade() {
                show_cover_error(&window, &error);
            }
        }
    });

    actions.append(&cancel_button);
    actions.append(&save_button);

    // BottomBar has only functional controls: navigation on the left and
    // dialog actions on the right. It has no window-dragging area.
    bottom_bar.set_start_widget(Some(&navigation));
    bottom_bar.set_end_widget(Some(&actions));
    root.append(&bottom_bar);

    install_window_top_bar_interactions(&window, &top_bar);

    window.set_content(Some(&root));
    window.present();
}

fn install_track_info_close_guard(
    window: &adw::Window,
    has_pending_changes: impl Fn() -> bool + 'static,
    close_without_confirmation: Rc<Cell<bool>>,
) {
    window.connect_close_request(move |window| {
        if close_without_confirmation.get() || !has_pending_changes() {
            return gtk::glib::Propagation::Proceed;
        }

        let parent: &gtk::Window = window.upcast_ref();
        let dialog = adw::MessageDialog::new(
            Some(parent),
            Some("Незбережені зміни"),
            Some("Є незбережені зміни. Закрити вікно без їх збереження?"),
        );
        dialog.add_response("keep-editing", "Продовжити редагування");
        dialog.add_response("discard", "Відкинути зміни");
        dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("keep-editing"));
        dialog.set_close_response("keep-editing");

        let window = window.downgrade();
        let close_without_confirmation = Rc::clone(&close_without_confirmation);
        dialog.choose(None::<&adw::gio::Cancellable>, move |response| {
            if response.as_str() == "discard" {
                close_without_confirmation.set(true);
                if let Some(window) = window.upgrade() {
                    window.close();
                }
            }
        });

        gtk::glib::Propagation::Stop
    });
}

/// Installs shared top-bar interactions: drag to move and double-click to
/// maximize or restore. Interactive controls retain their own behavior.
pub(crate) fn install_window_top_bar_interactions(window: &adw::Window, top_bar: &gtk::CenterBox) {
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

        match window_top_bar_interaction_target(&window, &top_bar, x, y) {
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

            candidate.set(
                window_top_bar_interaction_target(&window, &top_bar, start_x, start_y)
                    == Some(false),
            );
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
/// are rejected so the rest of the window never moves or maximizes.
fn window_top_bar_interaction_target(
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

fn append_field(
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

fn append_number_field(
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

fn create_number_entry(value: Option<u32>) -> gtk::Entry {
    let entry = gtk::Entry::new();
    if let Some(value) = value {
        entry.set_text(&value.to_string());
    }
    entry.set_editable(true);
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

fn find_details_entry(widget: &gtk::Widget, field_class: &str) -> Option<gtk::Entry> {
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

fn read_details_entry(details_page: &gtk::Box, field_class: &str) -> Option<String> {
    let page_widget: gtk::Widget = details_page.clone().upcast();
    find_details_entry(&page_widget, field_class).map(|entry| entry.text().to_string())
}

fn collect_details_edit_values(details_page: &gtk::Box) -> Option<TrackDetailsEditValues> {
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

fn update_track_info_save_button(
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

fn install_details_editor_tracking(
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

fn build_details_page(track: &TrackInfo) -> gtk::ScrolledWindow {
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
    build_cover_page_content_for_path(&track.path)
}

fn build_cover_page_content_for_path(path: &Path) -> gtk::Box {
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

fn create_cover_temp_path(audio_path: &Path) -> Result<PathBuf, String> {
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

fn selected_cover(tag: &lofty::tag::Tag) -> Option<&Picture> {
    tag.get_picture_type(PictureType::CoverFront)
        .or_else(|| tag.pictures().first())
}

fn read_embedded_cover(audio_path: &Path) -> Result<Picture, String> {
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

fn update_embedded_cover(audio_path: &Path, picture: Option<Picture>) -> Result<(), String> {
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

fn read_picture_file(path: &Path) -> Result<Picture, String> {
    let data =
        fs::read(path).map_err(|error| format!("Не вдалося прочитати зображення: {error}"))?;
    let mut cursor = Cursor::new(data);
    let mut picture = Picture::from_reader(&mut cursor)
        .map_err(|error| format!("Формат зображення не підтримується: {error}"))?;
    picture.set_pic_type(PictureType::CoverFront);
    Ok(picture)
}

fn build_multi_cover_page(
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

fn has_embedded_cover(audio_path: &Path) -> Result<bool, String> {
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

fn cleanup_multi_cover_temps(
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
fn save_multiple_track_covers(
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

fn report_multi_cover_success(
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

fn start_multi_cover_save_job<F>(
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

fn install_multi_cover_context_menu(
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

fn show_cover_error(window: &adw::Window, message: &str) {
    let dialog = gtk::MessageDialog::new(
        Some(window),
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Error,
        gtk::ButtonsType::Close,
        message,
    );
    dialog.connect_response(|dialog, _| dialog.close());
    dialog.present();
}

fn refresh_cover_page(cover_page: &gtk::Box, audio_path: &Path) {
    replace_track_info_box(cover_page, build_cover_page_content_for_path(audio_path));
}

fn add_cover_image_filter(dialog: &gtk::FileChooserNative) {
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

fn open_cover_image_dialog(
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

fn save_cover_as_dialog(window: &adw::Window, current_track_path: Rc<RefCell<PathBuf>>) {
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

fn confirm_delete_cover(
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

fn copy_cover_to_clipboard(window: &adw::Window, audio_path: &Path) -> Result<(), String> {
    let picture = read_embedded_cover(audio_path)?;
    let pixbuf = gdk_pixbuf::Pixbuf::from_read(Cursor::new(picture.data().to_vec()))
        .map_err(|error| format!("Не вдалося декодувати обкладинку для копіювання: {error}"))?;
    let texture = gtk::gdk::Texture::for_pixbuf(&pixbuf);
    gtk::prelude::WidgetExt::display(window)
        .clipboard()
        .set_texture(&texture);
    Ok(())
}

fn paste_cover_from_clipboard(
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

fn install_cover_context_menu(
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

fn create_lyrics_temp_path(audio_path: &Path) -> Result<PathBuf, String> {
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

fn tag_has_lyrics(tag: &lofty::tag::Tag) -> bool {
    tag.get_string(ItemKey::Lyrics).is_some() || tag.get_string(ItemKey::UnsyncLyrics).is_some()
}

/// Replace or remove lyrics without disturbing any other metadata fields.
/// Changes are written to a temporary copy, verified, and only then committed.
fn update_track_lyrics(audio_path: &Path, lyrics: Option<&str>) -> Result<(), String> {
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

fn create_details_temp_path(audio_path: &Path) -> Result<PathBuf, String> {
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

fn normalized_detail_text(value: &str) -> Option<String> {
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

fn parse_detail_number(value: &str, field_name: &str) -> Result<Option<u32>, String> {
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

fn insert_optional_detail_text(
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

fn insert_optional_detail_number(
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

fn first_details_tag_text<'a>(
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
fn update_track_details(audio_path: &Path, values: &TrackDetailsEditValues) -> Result<(), String> {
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

fn show_multi_details_error(message: &str) {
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

fn read_track_details_edit_values(audio_path: &Path) -> Result<TrackDetailsEditValues, String> {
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

fn common_multi_detail_text(values: Vec<String>) -> (String, bool) {
    let Some(first) = values.first().cloned() else {
        return (String::new(), false);
    };
    let mixed = values.iter().any(|value| value != &first);
    (if mixed { String::new() } else { first }, mixed)
}

fn append_multi_detail_field(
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

fn append_multi_detail_number_field(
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

fn build_multi_details_page(values: &[TrackDetailsEditValues]) -> gtk::ScrolledWindow {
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

fn install_multi_details_editor_tracking(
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

fn update_track_details_patch_file(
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

fn cleanup_multi_details_temps(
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
fn save_multiple_track_details(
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

fn refresh_lyrics_page(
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
fn confirm_delete_track_lyrics(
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

fn install_lyrics_context_menu(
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

fn find_lyrics_text_view(widget: &gtk::Widget) -> Option<gtk::TextView> {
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

fn install_lyrics_editor_tracking(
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

fn save_pending_track_lyrics(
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

fn save_pending_track_details(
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

fn save_pending_track_changes(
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

fn build_lyrics_page_content(track: &TrackInfo) -> gtk::Box {
    build_lyrics_page_content_for_path(&track.path)
}

fn build_lyrics_page_content_for_path(path: &Path) -> gtk::Box {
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
