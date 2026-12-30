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

mod common;
mod cover;
mod details;
mod lyrics;
mod multi_cover;
mod multi_details;
mod window;

use common::*;
use cover::*;
use details::*;
use lyrics::*;
use multi_cover::*;
use multi_details::*;
use window::install_track_info_close_guard;
pub(crate) use window::install_window_top_bar_interactions;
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
