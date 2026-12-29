use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use adw::gio;
use adw::gio::prelude::{ApplicationExtManual, FileExt};
use adw::glib;
use adw::prelude::*;
use adw::{gtk, Application, ApplicationWindow};

use crate::app_state::{AppState, DeleteAction, SortState};
use crate::equalizer::{EqGenreSettings, EqPresetStore, EqualizerWindow};
use crate::main_bar::MainBar;
use crate::media::artwork::extract_album_art;
use crate::media::library::{
    library_sources_modified, scan_library_sources_with_progress, ScanProgress, TrackInfo,
};
use crate::media::library_stats::{LibraryStatsStore, PlaybackCountTracker};
use crate::media::metadata::read_track_metadata;
use crate::mpris::MprisServer;
use crate::playback::{PlaybackController, PlaybackQueue, ReplayGainMode};
use crate::settings::SettingsWindow;
use crate::side_bar::{
    NavigationState as SideBarNavigationState, SideBar, SidebarMode, SidebarSelection,
};
use crate::sidebar_template::{AudioTag, SidebarTemplateCollection, TagFilter};
use crate::tool_bar::library_info::{LibraryInfoPopover, LibrarySummary};
use crate::tool_bar::queue::QueuePopover;
use crate::tool_bar::ToolBar;
use crate::track_list::{TrackList, ViewState as TrackListViewState};

#[derive(Clone)]
struct PlaybackLibraryContext {
    side_bar: SideBarNavigationState,
    track_list: TrackListViewState,
}

type TrackGenreCallback = Rc<dyn Fn(Option<&str>)>;
type TrackGenreCallbackSlot = Rc<RefCell<Option<TrackGenreCallback>>>;

const WINDOW_WIDTH: i32 = 1200;
const WINDOW_HEIGHT: i32 = 600;

pub fn run() -> glib::ExitCode {
    let app = Application::builder()
        .application_id("org.example.QuietPlayer")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    let app_state = Rc::new(RefCell::new(AppState::load()));
    let controller = Rc::new(PlaybackController::default());
    {
        let state = app_state.borrow();
        controller.restore_modes(state.shuffle_enabled, state.repeat_mode);
        controller.restore_equalizer(
            state.equalizer_enabled,
            state.equalizer_gains_db,
            state.equalizer_preamp_db,
        );
        controller.set_balance_percent(state.balance_percent);
        controller.set_mono_enabled(state.mono_enabled);
        controller.restore_replay_gain(state.replay_gain_mode, state.replay_gain_prevent_clipping);
    }
    let main_bar_slot: Rc<RefCell<Option<MainBar>>> = Rc::new(RefCell::new(None));
    let track_genre_callback_slot: TrackGenreCallbackSlot = Rc::new(RefCell::new(None));
    let library_stats = Arc::new(LibraryStatsStore::load());

    app.connect_startup(|_| {
        crate::style::install_css();
    });

    {
        let controller = Rc::clone(&controller);
        let main_bar_slot = Rc::clone(&main_bar_slot);
        let app_state = Rc::clone(&app_state);
        let track_genre_callback_slot = Rc::clone(&track_genre_callback_slot);
        let library_stats_for_activate = Arc::clone(&library_stats);
        app.connect_activate(move |app| {
            show_window(
                app,
                Rc::clone(&controller),
                Rc::clone(&main_bar_slot),
                Rc::clone(&app_state),
                Rc::clone(&track_genre_callback_slot),
                Arc::clone(&library_stats_for_activate),
            );
        });
    }

    {
        let controller = Rc::clone(&controller);
        let main_bar_slot = Rc::clone(&main_bar_slot);
        let app_state = Rc::clone(&app_state);
        let track_genre_callback_slot = Rc::clone(&track_genre_callback_slot);
        let library_stats_for_open = Arc::clone(&library_stats);
        app.connect_open(move |app, files, _hint| {
            show_window(
                app,
                Rc::clone(&controller),
                Rc::clone(&main_bar_slot),
                Rc::clone(&app_state),
                Rc::clone(&track_genre_callback_slot),
                Arc::clone(&library_stats_for_open),
            );

            let Some(file) = files.first() else {
                return;
            };
            let Some(path) = file.path() else {
                eprintln!("Quiet Player: only local audio files are supported.");
                return;
            };

            open_track(
                &controller,
                &main_bar_slot,
                &path,
                &track_genre_callback_slot,
            );
        });
    }

    app.run()
}

fn open_track(
    controller: &PlaybackController,
    main_bar_slot: &Rc<RefCell<Option<MainBar>>>,
    path: &Path,
    genre_callback_slot: &TrackGenreCallbackSlot,
) {
    let metadata = read_track_metadata(path);
    let artwork_path = extract_album_art(path);

    match controller.open_track_with_replay_gain(path, metadata.replay_gain) {
        Ok(()) => {
            notify_track_genre(genre_callback_slot, metadata.genre.as_deref());
            if let Some(main_bar) = main_bar_slot.borrow().as_ref() {
                main_bar.set_track_info(
                    &metadata.title,
                    &metadata.artist_album,
                    artwork_path.as_deref(),
                );
                main_bar.update(&controller.snapshot());
            }
        }
        Err(error) => {
            eprintln!("Quiet Player: could not play '{}': {error}", path.display());
            if let Some(main_bar) = main_bar_slot.borrow().as_ref() {
                main_bar.clear_track_info();
                main_bar.update(&controller.snapshot());
            }
        }
    }
}

fn restore_track(
    controller: &PlaybackController,
    main_bar_slot: &Rc<RefCell<Option<MainBar>>>,
    path: &Path,
    position_ms: u64,
    genre_callback_slot: &TrackGenreCallbackSlot,
) {
    let metadata = read_track_metadata(path);
    let artwork_path = extract_album_art(path);

    match controller.restore_track_with_replay_gain(
        path,
        Duration::from_millis(position_ms),
        metadata.replay_gain,
    ) {
        Ok(()) => {
            notify_track_genre(genre_callback_slot, metadata.genre.as_deref());
            if let Some(main_bar) = main_bar_slot.borrow().as_ref() {
                main_bar.set_track_info(
                    &metadata.title,
                    &metadata.artist_album,
                    artwork_path.as_deref(),
                );
                main_bar.update(&controller.snapshot());
            }
        }
        Err(error) => {
            eprintln!(
                "Quiet Player: could not restore '{}': {error}",
                path.display()
            );
            if let Some(main_bar) = main_bar_slot.borrow().as_ref() {
                main_bar.clear_track_info();
                main_bar.update(&controller.snapshot());
            }
        }
    }
}

// quiet-player-persist-sort-state
fn notify_track_genre(slot: &TrackGenreCallbackSlot, genre: Option<&str>) {
    let callback = slot.borrow().clone();
    if let Some(callback) = callback {
        callback(genre);
    }
}

fn persist_sort_state(app_state: &Rc<RefCell<AppState>>, sort_state: SortState) {
    let result = {
        let mut state = app_state.borrow_mut();
        state.set_sort_criteria(sort_state);
        state.save()
    };
    if let Err(error) = result {
        eprintln!("Quiet Player: не вдалося негайно зберегти сортування: {error}");
    }
}

fn persist_app_state(
    app_state: &Rc<RefCell<AppState>>,
    controller: &PlaybackController,
    main_bar: &MainBar,
    track_list: &TrackList,
    side_bar: &SideBar,
    side_bar_revealer: &gtk::Revealer,
) {
    let snapshot = controller.snapshot();
    let mut state = app_state.borrow_mut();
    state.capture(
        snapshot.shuffle_enabled,
        snapshot.repeat_mode,
        main_bar.remaining_mode(),
        track_list.sort_state(),
        controller.current_path(),
        snapshot.position,
    );
    state.sidebar_visible = side_bar_revealer.reveals_child();

    // Do not overwrite the previously saved library context with empty widgets
    // while the initial scan or a requested rescan is still in progress.
    if !track_list.is_scanning() {
        let navigation = side_bar.capture_navigation_state();
        let view = track_list.capture_view_state();
        state.sidebar_selected_artist = navigation.selected_artist;
        state.sidebar_selected_album = navigation.selected_album;
        state.sidebar_selected_initial = navigation.selected_initial;
        state.sidebar_expanded_artists = navigation.expanded_artists;
        state.sidebar_scroll_value = navigation.scroll_value;
        state.sidebar_special_selection = navigation.selected_special;
        state.track_search_query = view.search_query;
        let tag_filters = match &view.library_filter {
            SidebarSelection::Tags(filters) => filters.as_slice(),
            SidebarSelection::All
            | SidebarSelection::Initial { .. }
            | SidebarSelection::OrderedPaths(_) => &[],
        };
        state.track_filter_artist = tag_filters
            .iter()
            .find(|filter| filter.tag == AudioTag::AlbumArtist || filter.tag == AudioTag::Artist)
            .map(|filter| filter.value.clone());
        state.track_filter_album = tag_filters
            .iter()
            .find(|filter| filter.tag == AudioTag::Album)
            .map(|filter| filter.value.clone());
        state.track_vertical_scroll = view.vertical_scroll;
        state.track_horizontal_scroll = view.horizontal_scroll;
        state.library_view_saved = true;
    }
    drop(state);

    if let Err(error) = app_state.borrow().save() {
        eprintln!("Quiet Player: не вдалося зберегти стан програми: {error}");
    }
}

fn legacy_track_filters(artist: Option<String>, album: Option<String>) -> Vec<TagFilter> {
    let mut filters = Vec::new();
    if let Some(artist) = artist {
        filters.push(TagFilter::new(AudioTag::AlbumArtist, artist));
    }
    if let Some(album) = album {
        filters.push(TagFilter::new(AudioTag::Album, album));
    }
    filters
}

fn start_library_scan(
    result: Arc<Mutex<Option<(Vec<TrackInfo>, LibrarySummary)>>>,
    progress: Arc<Mutex<ScanProgress>>,
    library_stats: Arc<LibraryStatsStore>,
) {
    {
        let mut snapshot = progress
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *snapshot = ScanProgress::default();
    }

    std::thread::spawn(move || {
        let tracks = scan_library_sources_with_progress(|snapshot| {
            let mut progress = progress
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *progress = snapshot;
        });
        let summary = LibrarySummary::from_tracks(&tracks);
        library_stats.ensure_tracks(&tracks);
        let mut slot = result
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *slot = Some((tracks, summary));
    });
}

fn sync_window_theme_class(window: &ApplicationWindow, is_dark: bool) {
    let (active_class, inactive_class) = if is_dark {
        ("dark", "light")
    } else {
        ("light", "dark")
    };

    window.remove_css_class(inactive_class);
    window.add_css_class(active_class);
}

fn show_window(
    app: &Application,
    controller: Rc<PlaybackController>,
    main_bar_slot: Rc<RefCell<Option<MainBar>>>,
    app_state: Rc<RefCell<AppState>>,
    track_genre_callback_slot: TrackGenreCallbackSlot,
    library_stats: Arc<LibraryStatsStore>,
) {
    if let Some(window) = app
        .windows()
        .into_iter()
        .find_map(|window| window.downcast::<ApplicationWindow>().ok())
    {
        window.present();
        return;
    }

    let (fade_pause_resume_enabled, fade_seek_enabled) = {
        let state = app_state.borrow();
        (state.fade_pause_resume_enabled, state.fade_seek_enabled)
    };
    controller.set_fade_pause_resume_enabled(fade_pause_resume_enabled);
    controller.set_fade_seek_enabled(fade_seek_enabled);

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Quiet Player")
        .default_width(WINDOW_WIDTH)
        .default_height(WINDOW_HEIGHT)
        .build();

    crate::style::watch_system_theme(&window);

    let eq_preset_store = EqPresetStore::load();
    let eq_genre_settings = Rc::new(RefCell::new(EqGenreSettings::load(&eq_preset_store)));
    let initial_gains_for_preset_match = app_state.borrow().equalizer_gains_db;
    let initial_preamp_for_preset_match = app_state.borrow().equalizer_preamp_db;
    let active_eq_preset = Rc::new(RefCell::new(eq_preset_store.matching_id(
        initial_gains_for_preset_match,
        initial_preamp_for_preset_match,
    )));
    let equalizer_window_slot: Rc<RefCell<Option<EqualizerWindow>>> = Rc::new(RefCell::new(None));

    let presets_for_genre = eq_preset_store.clone();
    let settings_for_genre = Rc::clone(&eq_genre_settings);
    let controller_for_genre = Rc::clone(&controller);
    let app_state_for_genre = Rc::clone(&app_state);
    let active_preset_for_genre = Rc::clone(&active_eq_preset);
    let equalizer_window_for_genre = Rc::clone(&equalizer_window_slot);
    let on_track_genre_changed: TrackGenreCallback = Rc::new(move |genre| {
        let preset_id = settings_for_genre.borrow().preset_for_genre(genre);
        let Some(preset_id) = preset_id else {
            return;
        };
        let Some(preset) = presets_for_genre.get_by_id(&preset_id) else {
            eprintln!(
                "Quiet Player: для жанру '{genre:?}' вибрано відсутній пресет '{preset_id}'."
            );
            return;
        };

        controller_for_genre.set_equalizer_enabled(true);
        controller_for_genre.set_equalizer_gains_db(preset.gains_db);
        controller_for_genre.set_equalizer_preamp_db(preset.preamp_db);
        *active_preset_for_genre.borrow_mut() = Some(preset_id.clone());
        let save_result = {
            let mut state = app_state_for_genre.borrow_mut();
            state.equalizer_enabled = true;
            state.equalizer_gains_db = preset.gains_db;
            state.equalizer_preamp_db = preset.preamp_db;
            state.save()
        };
        if let Err(error) = save_result {
            eprintln!("Quiet Player: не вдалося зберегти автоматично вибраний пресет: {error}");
        }
        if let Some(equalizer_window) = equalizer_window_for_genre.borrow().as_ref() {
            equalizer_window.apply_preset(&preset_id, preset.gains_db, preset.preamp_db);
        }
    });
    *track_genre_callback_slot.borrow_mut() = Some(on_track_genre_changed);

    // Mirror the system color scheme on the application window. GTK CSS
    // can then use `window.dark` and `window.light` selectors.
    let style_manager = adw::StyleManager::default();
    sync_window_theme_class(&window, style_manager.is_dark());
    let weak_window = window.downgrade();
    style_manager.connect_notify_local(Some("dark"), move |manager, _| {
        if let Some(window) = weak_window.upgrade() {
            sync_window_theme_class(&window, manager.is_dark());
        }
    });

    if app_state.borrow().launch_fullscreen {
        window.fullscreen();
    }

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.set_hexpand(true);
    root.set_vexpand(true);

    let playback_queue = Rc::new(RefCell::new(PlaybackQueue::default()));
    let playback_queue_ready = Rc::new(Cell::new(false));
    let queue_order_revision = Rc::new(Cell::new(u64::MAX));
    let queue_popover_slot: Rc<RefCell<Option<QueuePopover>>> = Rc::new(RefCell::new(None));

    let on_previous_track: Rc<dyn Fn()> = {
        let controller = Rc::clone(&controller);
        let queue = Rc::clone(&playback_queue);
        let queue_ready = Rc::clone(&playback_queue_ready);
        let main_bar_slot = Rc::clone(&main_bar_slot);
        let genre_slot_for_previous = Rc::clone(&track_genre_callback_slot);
        Rc::new(move || {
            if !queue_ready.get() {
                return;
            }
            let current_path = controller.current_path();
            let snapshot = controller.snapshot();
            let path = queue.borrow_mut().previous(
                current_path.as_deref(),
                snapshot.repeat_mode,
                snapshot.shuffle_enabled,
            );
            if let Some(path) = path {
                open_track(&controller, &main_bar_slot, &path, &genre_slot_for_previous);
            }
        })
    };

    let on_next_track: Rc<dyn Fn()> = {
        let controller = Rc::clone(&controller);
        let queue = Rc::clone(&playback_queue);
        let queue_ready = Rc::clone(&playback_queue_ready);
        let main_bar_slot = Rc::clone(&main_bar_slot);
        let genre_slot_for_next = Rc::clone(&track_genre_callback_slot);
        let queue_popover_slot = Rc::clone(&queue_popover_slot);
        Rc::new(move || {
            if !queue_ready.get() {
                return;
            }
            let current_path = controller.current_path();
            let snapshot = controller.snapshot();
            let path = queue.borrow_mut().next(
                current_path.as_deref(),
                snapshot.repeat_mode,
                snapshot.shuffle_enabled,
            );
            if let Some(path) = path {
                open_track(&controller, &main_bar_slot, &path, &genre_slot_for_next);
            }
            if let Some(popover) = queue_popover_slot.borrow().as_ref() {
                popover.refresh();
            }
        })
    };

    let on_stop: Rc<dyn Fn()> = {
        let controller = Rc::clone(&controller);
        let main_bar_slot = Rc::clone(&main_bar_slot);
        Rc::new(move || {
            controller.stop();
            if let Some(main_bar) = main_bar_slot.borrow().as_ref() {
                main_bar.clear_track_info();
                main_bar.update(&controller.snapshot());
            }
        })
    };

    let on_open_uri: Rc<dyn Fn(&str)> = {
        let controller = Rc::clone(&controller);
        let queue = Rc::clone(&playback_queue);
        let main_bar_slot = Rc::clone(&main_bar_slot);
        let genre_slot_for_uri = Rc::clone(&track_genre_callback_slot);
        Rc::new(move |uri| {
            let file = gio::File::for_uri(uri);
            let Some(path) = file.path().filter(|path| path.is_file()) else {
                eprintln!("Quiet Player: MPRIS requested an unavailable local file: {uri}");
                return;
            };
            let snapshot = controller.snapshot();
            let current_path = controller.current_path();
            let mut queue = queue.borrow_mut();
            queue.set_shuffle_enabled(snapshot.shuffle_enabled, current_path.as_deref());
            queue.select_track(&path);
            drop(queue);
            open_track(&controller, &main_bar_slot, &path, &genre_slot_for_uri);
        })
    };
    let weak_window_for_mpris = window.downgrade();
    let on_raise: Rc<dyn Fn()> = Rc::new(move || {
        if let Some(window) = weak_window_for_mpris.upgrade() {
            window.present();
        }
    });
    let mpris_server = match MprisServer::new(
        Rc::clone(&controller),
        Rc::clone(&on_previous_track),
        Rc::clone(&on_next_track),
        on_open_uri,
        on_raise,
    ) {
        Ok(server) => Some(Rc::new(server)),
        Err(error) => {
            eprintln!("Quiet Player: MPRIS initialization failed: {error}");
            None
        }
    };

    let main_bar = MainBar::new(
        Rc::clone(&controller),
        Rc::clone(&on_previous_track),
        Rc::clone(&on_next_track),
        on_stop,
    );
    main_bar.set_remaining_mode(app_state.borrow().right_timecode_remaining);
    main_bar.install_window_interactions(&window);
    root.append(main_bar.widget());
    *main_bar_slot.borrow_mut() = Some(main_bar.clone());

    // Restore the previous track after the UI exists. It is deliberately paused.
    if controller.current_path().is_none() {
        let (last_track, last_position_ms) = {
            let state = app_state.borrow();
            (state.last_track.clone(), state.last_position_ms)
        };
        if let Some(path) = last_track.filter(|path| path.is_file()) {
            restore_track(
                &controller,
                &main_bar_slot,
                &path,
                last_position_ms,
                &track_genre_callback_slot,
            );
        }
    }

    // The track list occupies all space between MainBar and ToolBar.
    let controller_for_track_list = Rc::clone(&controller);
    let queue_for_track_list = Rc::clone(&playback_queue);
    let main_bar_slot_for_track_list = Rc::clone(&main_bar_slot);
    let genre_slot_for_track_list = Rc::clone(&track_genre_callback_slot);
    let initial_sort_state = app_state.borrow().sort_criteria();
    let initial_auto_column_width = app_state.borrow().auto_column_width;
    let initial_ignore_articles_in_artist_sorting =
        app_state.borrow().ignore_articles_in_artist_sorting;
    let initial_alphabet_search_enabled = app_state.borrow().alphabet_search_enabled;
    let initial_sidebar_visible = app_state.borrow().sidebar_visible;
    let wheel_scroll_rows = Rc::new(Cell::new(app_state.borrow().wheel_scroll_rows));
    let delete_action = Rc::new(Cell::new(app_state.borrow().delete_action));
    let delete_confirmation_required =
        Rc::new(Cell::new(app_state.borrow().delete_confirmation_required));
    let app_state_for_sort = Rc::clone(&app_state);
    let on_sort_state_changed: Rc<dyn Fn(SortState)> = Rc::new(move |sort_state| {
        persist_sort_state(&app_state_for_sort, sort_state);
    });

    let side_bar_slot: Rc<RefCell<Option<SideBar>>> = Rc::new(RefCell::new(None));
    let library_info_slot: Rc<RefCell<Option<LibraryInfoPopover>>> = Rc::new(RefCell::new(None));
    let playback_library_context: Rc<RefCell<Option<PlaybackLibraryContext>>> =
        Rc::new(RefCell::new(None));
    let side_bar_for_track_activation = Rc::clone(&side_bar_slot);
    let context_for_track_activation = Rc::clone(&playback_library_context);
    // Track Info is an independent top-level application window.
    let track_info_application = app.clone();
    let on_track_info: Rc<
        dyn Fn(
            Vec<TrackInfo>,
            crate::track_info::TrackInfoNavigator,
            crate::track_info::TrackInfoUpdateCallback,
            bool,
            bool,
        ),
    > = Rc::new(
        move |selected_tracks, navigator, on_track_updated, can_previous, can_next| {
            if selected_tracks.len() > 1 {
                crate::track_info::present_multiple_details(
                    &track_info_application,
                    &selected_tracks,
                    on_track_updated,
                );
            } else if let Some(track) = selected_tracks.first() {
                crate::track_info::present(
                    &track_info_application,
                    track,
                    navigator,
                    on_track_updated,
                    can_previous,
                    can_next,
                );
            }
        },
    );
    let side_bar_for_track_update = Rc::clone(&side_bar_slot);
    let library_info_for_track_update = Rc::clone(&library_info_slot);
    let main_bar_for_track_update = Rc::clone(&main_bar_slot);
    let controller_for_track_update = Rc::clone(&controller);
    let queue_for_track_update = Rc::clone(&playback_queue);
    let queue_popover_for_track_update = Rc::clone(&queue_popover_slot);
    let window_for_track_update = window.downgrade();
    let on_tracks_updated: Rc<dyn Fn(Vec<TrackInfo>)> = Rc::new(move |tracks| {
        queue_for_track_update
            .borrow_mut()
            .update_queued_tracks(&tracks);
        if let Some(popover) = queue_popover_for_track_update.borrow().as_ref() {
            popover.refresh();
        }
        if let Some(side_bar) = side_bar_for_track_update.borrow().as_ref() {
            side_bar.set_tracks(&tracks);
        }
        if let Some(library_info) = library_info_for_track_update.borrow().as_ref() {
            library_info.set_summary(&LibrarySummary::from_tracks(&tracks));
        }

        // If the edited file is currently playing, refresh MainBar metadata and artwork too.
        if let Some(current_path) = controller_for_track_update.current_path() {
            if tracks
                .iter()
                .any(|track| track.path.as_path() == current_path.as_path())
            {
                let metadata = read_track_metadata(&current_path);
                let artwork_path = extract_album_art(&current_path);
                if let Some(main_bar) = main_bar_for_track_update.borrow().as_ref() {
                    main_bar.set_track_info(
                        &metadata.title,
                        &metadata.artist_album,
                        artwork_path.as_deref(),
                    );
                }
            } else if !current_path.is_file() {
                // Deleting the currently playing file must not leave stale playback
                // metadata or a history entry pointing to a file that no longer exists.
                controller_for_track_update.stop();
                queue_for_track_update.borrow_mut().reset_navigation();
                if let Some(main_bar) = main_bar_for_track_update.borrow().as_ref() {
                    main_bar.clear_track_info();
                    main_bar.update(&controller_for_track_update.snapshot());
                }
            }
        }

        // Rebuilding GtkListView rows can destroy the focused context-menu button.
        // Clear SearchEntry focus after GTK has completed the model/focus transition.
        let main_bar_for_focus = Rc::clone(&main_bar_for_track_update);
        let window_for_focus = window_for_track_update.clone();
        glib::idle_add_local_once(move || {
            let Some(window) = window_for_focus.upgrade() else {
                return;
            };
            if let Some(main_bar) = main_bar_for_focus.borrow().as_ref() {
                main_bar.clear_search_focus(&window);
            }
        });
    });
    let queue_for_add_to_queue = Rc::clone(&playback_queue);
    let queue_popover_for_add = Rc::clone(&queue_popover_slot);
    let on_add_to_queue: Rc<dyn Fn(Vec<TrackInfo>)> = Rc::new(move |tracks| {
        let added = queue_for_add_to_queue.borrow_mut().enqueue_tracks(&tracks);
        if added > 0 {
            if let Some(popover) = queue_popover_for_add.borrow().as_ref() {
                popover.refresh();
            }
        }
    });

    let track_list = TrackList::new(
        move |path, track_list_view_state| {
            let side_bar_state = side_bar_for_track_activation
                .borrow()
                .as_ref()
                .map(SideBar::capture_navigation_state);
            if let Some(side_bar_state) = side_bar_state {
                *context_for_track_activation.borrow_mut() = Some(PlaybackLibraryContext {
                    side_bar: side_bar_state,
                    track_list: track_list_view_state,
                });
            }
            let snapshot = controller_for_track_list.snapshot();
            let current_path = controller_for_track_list.current_path();
            let mut queue = queue_for_track_list.borrow_mut();
            queue.set_shuffle_enabled(snapshot.shuffle_enabled, current_path.as_deref());
            queue.select_track(&path);
            drop(queue);
            open_track(
                &controller_for_track_list,
                &main_bar_slot_for_track_list,
                &path,
                &genre_slot_for_track_list,
            );
        },
        Rc::clone(&on_track_info),
        Rc::clone(&on_tracks_updated),
        Rc::clone(&on_add_to_queue),
        initial_sort_state,
        initial_auto_column_width,
        initial_ignore_articles_in_artist_sorting,
        on_sort_state_changed,
        Rc::clone(&wheel_scroll_rows),
        Rc::clone(&delete_action),
        Rc::clone(&delete_confirmation_required),
    );
    let track_list_for_search = track_list.clone();
    main_bar.connect_search_changed(move |query| {
        track_list_for_search.set_search_query(&query);
    });

    let sidebar_template_collection = Rc::new(RefCell::new(SidebarTemplateCollection::load()));
    let initial_sidebar_view_id = sidebar_template_collection
        .borrow()
        .active_template_id()
        .to_owned();
    let initial_sidebar_template = sidebar_template_collection
        .borrow()
        .active_template()
        .clone();

    let side_bar = SideBar::new(
        {
            let track_list = track_list.clone();
            move |selection| {
                track_list.set_library_filter(selection);
            }
        },
        initial_ignore_articles_in_artist_sorting,
        initial_alphabet_search_enabled,
        Arc::clone(&library_stats),
        Rc::clone(&wheel_scroll_rows),
    );
    match initial_sidebar_view_id.as_str() {
        "builtin-best" => {
            side_bar.set_builtin_mode(SidebarMode::Best);
        }
        "builtin-new" => {
            side_bar.set_builtin_mode(SidebarMode::New);
        }
        _ if !side_bar.set_template(initial_sidebar_template) => {
            eprintln!("Quiet Player: не вдалося застосувати збережений шаблон SideBar.");
        }
        _ => {}
    }

    // quiet-player-alphabet-search-initial-title-visibility
    side_bar.set_alphabet_search_enabled(initial_alphabet_search_enabled);
    *side_bar_slot.borrow_mut() = Some(side_bar.clone());

    track_list.set_current_track(controller.current_path().as_deref());

    // quiet-player-info-title-return-context-v2
    let controller_for_info_title = Rc::clone(&controller);
    let track_list_for_info_title = track_list.clone();
    let side_bar_for_info_title = side_bar.clone();
    let collection_for_info_title = Rc::clone(&sidebar_template_collection);
    let context_for_info_title = Rc::clone(&playback_library_context);
    main_bar.connect_title_clicked(move || {
        if controller_for_info_title.current_path().is_none() {
            return String::new();
        }
        if let Some(context) = context_for_info_title.borrow().clone() {
            side_bar_for_info_title.restore_navigation_state(&context.side_bar);
            let restored_view_id = side_bar_for_info_title.active_view_id();
            let save_result = {
                let mut collection = collection_for_info_title.borrow_mut();
                if collection.set_active_template(&restored_view_id) {
                    collection.save()
                } else {
                    Ok(())
                }
            };
            if let Err(error) = save_result {
                eprintln!("Quiet Player: не вдалося зберегти відновлений режим SideBar: {error}");
            }
            track_list_for_info_title.restore_view_state(&context.track_list);
            context.track_list.search_query
        } else {
            if let Some(path) = controller_for_info_title.current_path() {
                side_bar_for_info_title.clear_all_selections();
                track_list_for_info_title.reveal_track(&path);
            }
            String::new()
        }
    });

    let library_content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    library_content.set_hexpand(true);
    library_content.set_vexpand(true);
    side_bar.widget().set_hexpand(false);
    side_bar.widget().set_vexpand(true);

    // GtkRevealer animates the sidebar's horizontal allocation. The TrackList
    // remains the expanding sibling, so it receives the released width.
    let side_bar_revealer = gtk::Revealer::new();
    side_bar_revealer.set_transition_type(gtk::RevealerTransitionType::SlideRight);
    side_bar_revealer.set_transition_duration(300);
    side_bar_revealer.set_hexpand(false);
    side_bar_revealer.set_vexpand(true);
    // quiet-player-sidebar-vertical-separator-v1
    // Keep the separator inside the revealer so it hides together with SideBar.
    let sidebar_panel = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    sidebar_panel.set_hexpand(false);
    sidebar_panel.set_vexpand(true);
    sidebar_panel.append(side_bar.widget());

    let sidebar_separator = gtk::Box::new(gtk::Orientation::Vertical, 0);
    sidebar_separator.set_vexpand(true);
    sidebar_separator.add_css_class("quiet-player-panel-separator");
    sidebar_panel.append(&sidebar_separator);

    side_bar_revealer.set_child(Some(&sidebar_panel));
    side_bar_revealer.set_reveal_child(initial_sidebar_visible);
    library_content.append(&side_bar_revealer);

    track_list.widget().set_hexpand(true);
    track_list.widget().set_vexpand(true);
    library_content.append(track_list.widget());
    root.append(&library_content);
    track_list.set_scanning();
    // quiet-player-persist-library-view-v1
    // Restore the saved navigation only after the initial library scan has populated both views.
    let pending_library_view_restore = Rc::new(RefCell::new({
        let state = app_state.borrow();
        let active_view_id = sidebar_template_collection
            .borrow()
            .active_template_id()
            .to_owned();
        state.library_view_saved.then(|| {
            let mut navigation = SideBarNavigationState::from_legacy(
                state.sidebar_selected_artist.clone(),
                state.sidebar_selected_album.clone(),
                state.sidebar_selected_initial.clone(),
                state.sidebar_expanded_artists.clone(),
                state.sidebar_scroll_value,
            );
            navigation.mode = match active_view_id.as_str() {
                "builtin-best" => SidebarMode::Best,
                "builtin-new" => SidebarMode::New,
                _ => SidebarMode::Template,
            };
            navigation.selected_special =
                state.sidebar_special_selection.filter(|index| *index < 4);
            PlaybackLibraryContext {
                side_bar: navigation,
                track_list: TrackListViewState {
                    search_query: state.track_search_query.clone(),
                    library_filter: if matches!(
                        active_view_id.as_str(),
                        "builtin-best" | "builtin-new"
                    ) {
                        SidebarSelection::All
                    } else {
                        SidebarSelection::Tags(legacy_track_filters(
                            state.track_filter_artist.clone(),
                            state.track_filter_album.clone(),
                        ))
                    },
                    vertical_scroll: state.track_vertical_scroll,
                    horizontal_scroll: state.track_horizontal_scroll,
                },
            }
        })
    }));

    let pending_tracks = Arc::new(Mutex::new(None::<(Vec<TrackInfo>, LibrarySummary)>));
    let scan_progress = Arc::new(Mutex::new(ScanProgress::default()));
    // None means the initial scan or a requested rescan has not finished yet.
    start_library_scan(
        Arc::clone(&pending_tracks),
        Arc::clone(&scan_progress),
        Arc::clone(&library_stats),
    );

    let track_list_for_settings = track_list.clone();
    let app_state_for_settings = Rc::clone(&app_state);
    let track_list_for_article_sorting = track_list.clone();
    let side_bar_for_article_sorting = side_bar.clone();
    let app_state_for_article_sorting = Rc::clone(&app_state);
    let side_bar_for_alphabet_search = side_bar.clone();
    let app_state_for_alphabet_search = Rc::clone(&app_state);
    let initial_launch_fullscreen = app_state.borrow().launch_fullscreen;
    let app_state_for_launch_setting = Rc::clone(&app_state);
    let side_bar_for_template_changes = side_bar.clone();
    let collection_for_template_changes = Rc::clone(&sidebar_template_collection);
    let on_sidebar_templates_changed: Rc<dyn Fn()> = Rc::new(move || {
        let (active_id, active_template) = {
            let collection = collection_for_template_changes.borrow();
            (
                collection.active_template_id().to_owned(),
                collection.active_template().clone(),
            )
        };
        let applied = match active_id.as_str() {
            "builtin-best" => side_bar_for_template_changes.set_builtin_mode(SidebarMode::Best),
            "builtin-new" => side_bar_for_template_changes.set_builtin_mode(SidebarMode::New),
            _ => side_bar_for_template_changes.set_template(active_template),
        };
        if !applied {
            eprintln!("Quiet Player: не вдалося застосувати активний режим SideBar.");
        }
    });
    let initial_fade_pause_resume_enabled = app_state.borrow().fade_pause_resume_enabled;
    let initial_fade_seek_enabled = app_state.borrow().fade_seek_enabled;
    let controller_for_fade_pause_resume = Rc::clone(&controller);
    let app_state_for_fade_pause_resume = Rc::clone(&app_state);
    let on_fade_pause_resume_changed: Rc<dyn Fn(bool)> = Rc::new(move |enabled| {
        controller_for_fade_pause_resume.set_fade_pause_resume_enabled(enabled);
        let mut state = app_state_for_fade_pause_resume.borrow_mut();
        state.fade_pause_resume_enabled = enabled;
        if let Err(error) = state.save() {
            eprintln!("Quiet Player: не вдалося зберегти плавну паузу: {error}");
        }
    });
    let controller_for_fade_seek = Rc::clone(&controller);
    let app_state_for_fade_seek = Rc::clone(&app_state);
    let on_fade_seek_changed: Rc<dyn Fn(bool)> = Rc::new(move |enabled| {
        controller_for_fade_seek.set_fade_seek_enabled(enabled);
        let mut state = app_state_for_fade_seek.borrow_mut();
        state.fade_seek_enabled = enabled;
        if let Err(error) = state.save() {
            eprintln!("Quiet Player: не вдалося зберегти плавну навігацію: {error}");
        }
    });

    let initial_replay_gain_mode = app_state.borrow().replay_gain_mode;
    let initial_replay_gain_prevent_clipping = app_state.borrow().replay_gain_prevent_clipping;
    let controller_for_replay_gain_mode = Rc::clone(&controller);
    let app_state_for_replay_gain_mode = Rc::clone(&app_state);
    let on_replay_gain_mode_changed: Rc<dyn Fn(ReplayGainMode)> = Rc::new(move |mode| {
        controller_for_replay_gain_mode.set_replay_gain_mode(mode);
        let result = {
            let mut state = app_state_for_replay_gain_mode.borrow_mut();
            state.replay_gain_mode = mode;
            state.save()
        };
        if let Err(error) = result {
            eprintln!("Quiet Player: не вдалося зберегти режим ReplayGain: {error}");
        }
    });
    let controller_for_replay_gain_clipping = Rc::clone(&controller);
    let app_state_for_replay_gain_clipping = Rc::clone(&app_state);
    let on_replay_gain_prevent_clipping_changed: Rc<dyn Fn(bool)> = Rc::new(move |enabled| {
        controller_for_replay_gain_clipping.set_replay_gain_prevent_clipping(enabled);
        let result = {
            let mut state = app_state_for_replay_gain_clipping.borrow_mut();
            state.replay_gain_prevent_clipping = enabled;
            state.save()
        };
        if let Err(error) = result {
            eprintln!("Quiet Player: не вдалося зберегти захист від кліпінгу: {error}");
        }
    });

    let initial_balance_percent = app_state.borrow().balance_percent;
    let controller_for_balance = Rc::clone(&controller);
    let app_state_for_balance = Rc::clone(&app_state);
    let on_balance_changed: Rc<dyn Fn(i32)> = Rc::new(move |percent| {
        let percent = percent.clamp(-100, 100);
        controller_for_balance.set_balance_percent(percent);
        let result = {
            let mut state = app_state_for_balance.borrow_mut();
            state.balance_percent = percent;
            state.save()
        };
        if let Err(error) = result {
            eprintln!("Quiet Player: не вдалося зберегти баланс каналів: {error}");
        }
    });

    let initial_mono_enabled = app_state.borrow().mono_enabled;
    let controller_for_mono = Rc::clone(&controller);
    let app_state_for_mono = Rc::clone(&app_state);
    let on_mono_changed: Rc<dyn Fn(bool)> = Rc::new(move |enabled| {
        controller_for_mono.set_mono_enabled(enabled);
        let result = {
            let mut state = app_state_for_mono.borrow_mut();
            state.mono_enabled = enabled;
            state.save()
        };
        if let Err(error) = result {
            eprintln!("Quiet Player: не вдалося зберегти режим Моно: {error}");
        }
    });

    let initial_wheel_scroll_rows = wheel_scroll_rows.get();
    let wheel_scroll_rows_for_settings = Rc::clone(&wheel_scroll_rows);
    let app_state_for_wheel_scroll_rows = Rc::clone(&app_state);
    let on_wheel_scroll_rows_changed: Rc<dyn Fn(u32)> = Rc::new(move |rows| {
        let rows = crate::list_scrolling::clamp_wheel_scroll_rows(rows);
        wheel_scroll_rows_for_settings.set(rows);
        let result = {
            let mut state = app_state_for_wheel_scroll_rows.borrow_mut();
            state.wheel_scroll_rows = rows;
            state.save()
        };
        if let Err(error) = result {
            eprintln!("Quiet Player: не вдалося зберегти крок прокручування: {error}");
        }
    });

    let delete_action_for_settings = Rc::clone(&delete_action);
    let app_state_for_delete_action = Rc::clone(&app_state);
    let on_delete_action_changed: Rc<dyn Fn(DeleteAction)> = Rc::new(move |action| {
        delete_action_for_settings.set(action);
        let result = {
            let mut state = app_state_for_delete_action.borrow_mut();
            state.delete_action = action;
            state.save()
        };
        if let Err(error) = result {
            eprintln!("Quiet Player: не вдалося зберегти дію під час видалення: {error}");
        }
    });

    let delete_confirmation_required_for_settings = Rc::clone(&delete_confirmation_required);
    let app_state_for_delete_confirmation = Rc::clone(&app_state);
    let on_delete_confirmation_required_changed: Rc<dyn Fn(bool)> = Rc::new(move |enabled| {
        delete_confirmation_required_for_settings.set(enabled);
        let result = {
            let mut state = app_state_for_delete_confirmation.borrow_mut();
            state.delete_confirmation_required = enabled;
            state.save()
        };
        if let Err(error) = result {
            eprintln!("Quiet Player: не вдалося зберегти підтвердження видалення: {error}");
        }
    });

    let initial_equalizer_enabled = app_state.borrow().equalizer_enabled;
    let initial_equalizer_gains_db = app_state.borrow().equalizer_gains_db;
    let initial_equalizer_preamp_db = app_state.borrow().equalizer_preamp_db;

    let controller_for_equalizer_enabled = Rc::clone(&controller);
    let app_state_for_equalizer_enabled = Rc::clone(&app_state);
    let on_equalizer_enabled_changed: Rc<dyn Fn(bool)> = Rc::new(move |enabled| {
        controller_for_equalizer_enabled.set_equalizer_enabled(enabled);
        let result = {
            let mut state = app_state_for_equalizer_enabled.borrow_mut();
            state.equalizer_enabled = enabled;
            state.save()
        };
        if let Err(error) = result {
            eprintln!("Quiet Player: не вдалося зберегти стан еквалайзера: {error}");
        }
    });

    let equalizer_save_pending = Rc::new(Cell::new(false));

    let controller_for_equalizer_gains = Rc::clone(&controller);
    let app_state_for_equalizer_gains = Rc::clone(&app_state);
    let save_pending_for_gains = Rc::clone(&equalizer_save_pending);
    let on_equalizer_gains_changed: Rc<dyn Fn([f32; 10])> = Rc::new(move |gains_db| {
        controller_for_equalizer_gains.set_equalizer_gains_db(gains_db);
        app_state_for_equalizer_gains
            .borrow_mut()
            .equalizer_gains_db = gains_db;
        // Share one debounce timer between the ten bands and the preamp.
        if !save_pending_for_gains.replace(true) {
            let pending = Rc::clone(&save_pending_for_gains);
            let state = Rc::clone(&app_state_for_equalizer_gains);
            glib::timeout_add_local(Duration::from_millis(300), move || {
                pending.set(false);
                if let Err(error) = state.borrow().save() {
                    eprintln!("Quiet Player: не вдалося зберегти криву еквалайзера: {error}");
                }
                glib::ControlFlow::Break
            });
        }
    });

    let controller_for_equalizer_preamp = Rc::clone(&controller);
    let app_state_for_equalizer_preamp = Rc::clone(&app_state);
    let save_pending_for_preamp = Rc::clone(&equalizer_save_pending);
    let on_equalizer_preamp_changed: Rc<dyn Fn(f32)> = Rc::new(move |preamp_db| {
        controller_for_equalizer_preamp.set_equalizer_preamp_db(preamp_db);
        app_state_for_equalizer_preamp
            .borrow_mut()
            .equalizer_preamp_db = preamp_db;
        if !save_pending_for_preamp.replace(true) {
            let pending = Rc::clone(&save_pending_for_preamp);
            let state = Rc::clone(&app_state_for_equalizer_preamp);
            glib::timeout_add_local(Duration::from_millis(300), move || {
                pending.set(false);
                if let Err(error) = state.borrow().save() {
                    eprintln!("Quiet Player: не вдалося зберегти Preamp: {error}");
                }
                glib::ControlFlow::Break
            });
        }
    });

    let active_preset_for_selection = Rc::clone(&active_eq_preset);
    let on_equalizer_preset_selected: Rc<dyn Fn(Option<String>)> = Rc::new(move |preset_id| {
        *active_preset_for_selection.borrow_mut() = preset_id;
    });

    let active_preset_for_edit = Rc::clone(&active_eq_preset);
    let gains_callback_for_edit = Rc::clone(&on_equalizer_gains_changed);
    let preamp_callback_for_edit = Rc::clone(&on_equalizer_preamp_changed);
    let equalizer_window_for_edit = Rc::clone(&equalizer_window_slot);
    let on_preset_edited: Rc<dyn Fn(String, [f32; 10], f32)> =
        Rc::new(move |preset_id, gains_db, preamp_db| {
            if active_preset_for_edit.borrow().as_deref() == Some(preset_id.as_str()) {
                gains_callback_for_edit(gains_db);
                preamp_callback_for_edit(preamp_db);
                if let Some(equalizer_window) = equalizer_window_for_edit.borrow().as_ref() {
                    equalizer_window.set_gains_db(gains_db);
                    equalizer_window.set_preamp_db(preamp_db);
                }
            }
        });

    let settings_window = SettingsWindow::new(
        app,
        eq_preset_store.clone(),
        Rc::clone(&eq_genre_settings),
        Rc::clone(&on_preset_edited),
        track_list.auto_column_width_enabled(),
        Rc::new(move |enabled| {
            track_list_for_settings.set_auto_column_width_enabled(enabled);
            let mut state = app_state_for_settings.borrow_mut();
            state.auto_column_width = enabled;
            if let Err(error) = state.save() {
                eprintln!("Quiet Player: не вдалося зберегти режим автоматичної ширини: {error}");
            }
        }),
        initial_ignore_articles_in_artist_sorting,
        Rc::new(move |enabled| {
            track_list_for_article_sorting.set_ignore_articles_in_artist_sorting(enabled);
            side_bar_for_article_sorting.set_ignore_articles_in_artist_sorting(enabled);
            let mut state = app_state_for_article_sorting.borrow_mut();
            state.ignore_articles_in_artist_sorting = enabled;
            if let Err(error) = state.save() {
                eprintln!("Quiet Player: не вдалося зберегти режим ігнорування артиклів: {error}");
            }
        }),
        initial_alphabet_search_enabled,
        Rc::new(move |enabled| {
            side_bar_for_alphabet_search.set_alphabet_search_enabled(enabled);
            let mut state = app_state_for_alphabet_search.borrow_mut();
            state.alphabet_search_enabled = enabled;
            if let Err(error) = state.save() {
                eprintln!("Quiet Player: не вдалося зберегти видимість AlphabetSearch: {error}");
            }
        }),
        initial_launch_fullscreen,
        Rc::new(move |enabled| {
            let mut state = app_state_for_launch_setting.borrow_mut();
            state.launch_fullscreen = enabled;
            if let Err(error) = state.save() {
                eprintln!(
                    "Quiet Player: не вдалося зберегти режим повноекранного запуску: {error}"
                );
            }
        }),
        initial_wheel_scroll_rows,
        Rc::clone(&on_wheel_scroll_rows_changed),
        delete_action.get(),
        on_delete_action_changed,
        delete_confirmation_required.get(),
        on_delete_confirmation_required_changed,
        initial_fade_pause_resume_enabled,
        Rc::clone(&on_fade_pause_resume_changed),
        initial_fade_seek_enabled,
        Rc::clone(&on_fade_seek_changed),
        initial_replay_gain_mode,
        on_replay_gain_mode_changed,
        initial_replay_gain_prevent_clipping,
        on_replay_gain_prevent_clipping_changed,
        initial_balance_percent,
        on_balance_changed,
        initial_mono_enabled,
        on_mono_changed,
        Rc::clone(&sidebar_template_collection),
        Rc::clone(&on_sidebar_templates_changed),
    );

    let equalizer_window = EqualizerWindow::new(
        &window,
        initial_equalizer_enabled,
        initial_equalizer_gains_db,
        initial_equalizer_preamp_db,
        on_equalizer_enabled_changed,
        Rc::clone(&on_equalizer_gains_changed),
        Rc::clone(&on_equalizer_preamp_changed),
        eq_preset_store,
        on_equalizer_preset_selected,
    );
    *equalizer_window_slot.borrow_mut() = Some(equalizer_window.clone());

    let tool_bar = ToolBar::new();

    // Sidebar control sits at the far left; the spacer keeps the other
    // toolbar controls grouped at the right edge.
    let sidebar_hide_icon_file = gio::File::for_path(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("data/icons/hicolor/scalable/actions/sidebar-hide-symbolic.svg"),
    );
    let sidebar_show_icon_file = gio::File::for_path(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("data/icons/hicolor/scalable/actions/sidebar-show-symbolic.svg"),
    );
    let sidebar_hide_icon = gtk::IconPaintable::for_file(&sidebar_hide_icon_file, 16, 1);
    let sidebar_show_icon = gtk::IconPaintable::for_file(&sidebar_show_icon_file, 16, 1);
    let initial_sidebar_icon = if initial_sidebar_visible {
        &sidebar_hide_icon
    } else {
        &sidebar_show_icon
    };
    let sidebar_toggle_image = gtk::Image::from_paintable(Some(initial_sidebar_icon));
    sidebar_toggle_image.set_pixel_size(16);
    sidebar_toggle_image.add_css_class("quiet-player-settings-icon");

    let sidebar_toggle_button = gtk::Button::builder()
        .child(&sidebar_toggle_image)
        .has_frame(false)
        .focusable(false)
        .build();
    crate::tooltips::set_tooltip_text(
        &sidebar_toggle_button,
        Some(if initial_sidebar_visible {
            "Приховати бічну панель"
        } else {
            "Показати бічну панель"
        }),
    );
    sidebar_toggle_button.add_css_class("flat");
    sidebar_toggle_button.add_css_class("quiet-player-settings-button");
    sidebar_toggle_button.add_css_class("quiet-player-sidebar-toggle-button");
    sidebar_toggle_button.set_valign(gtk::Align::Center);

    let side_bar_revealer_for_button = side_bar_revealer.clone();
    let sidebar_toggle_image_for_button = sidebar_toggle_image.clone();
    let sidebar_hide_icon_for_button = sidebar_hide_icon.clone();
    let sidebar_show_icon_for_button = sidebar_show_icon.clone();
    // quiet-player-sidebar-hide-preserves-library-filter-v1
    // Hiding the sidebar changes only its visibility; keep the active library filter.
    sidebar_toggle_button.connect_clicked(move |button| {
        let show_sidebar = !side_bar_revealer_for_button.reveals_child();
        side_bar_revealer_for_button.set_reveal_child(show_sidebar);
        if show_sidebar {
            sidebar_toggle_image_for_button.set_paintable(Some(&sidebar_hide_icon_for_button));
            crate::tooltips::set_tooltip_text(button, Some("Приховати бічну панель"));
        } else {
            sidebar_toggle_image_for_button.set_paintable(Some(&sidebar_show_icon_for_button));
            crate::tooltips::set_tooltip_text(button, Some("Показати бічну панель"));
        }
    });
    tool_bar.panel().append(&sidebar_toggle_button);

    let window_for_add_sources = window.downgrade();
    let on_sources_selected: Rc<dyn Fn(Vec<PathBuf>)> =
        Rc::new(
            move |paths| match crate::media::library::add_library_sources(&paths) {
                Ok(added) => {
                    if added > 0 {
                        eprintln!(
                        "Quiet Player: додано джерел до фонотеки: {added}; запускається оновлення."
                    );
                    }
                }
                Err(error) => {
                    eprintln!("Quiet Player: не вдалося додати джерела до фонотеки: {error}");
                    if let Some(window) = window_for_add_sources.upgrade() {
                        let dialog = gtk::MessageDialog::new(
                            Some(&window),
                            gtk::DialogFlags::MODAL,
                            gtk::MessageType::Error,
                            gtk::ButtonsType::Close,
                            &error,
                        );
                        dialog.set_title(Some("Не вдалося додати до фонотеки"));
                        dialog.connect_response(|dialog, _| dialog.close());
                        dialog.present();
                    }
                }
            },
        );
    let add_files_button = crate::tool_bar::add_files::build_button(&window, on_sources_selected);
    tool_bar.panel().append(&add_files_button);

    let sidebar_template_icon_file = gio::File::for_path(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("data/icons/hicolor/scalable/actions/sidebar-tree-symbolic.svg"),
    );
    let sidebar_template_icon = gtk::IconPaintable::for_file(&sidebar_template_icon_file, 16, 1);
    let sidebar_template_image = gtk::Image::from_paintable(Some(&sidebar_template_icon));
    sidebar_template_image.set_pixel_size(16);
    sidebar_template_image.add_css_class("quiet-player-settings-icon");

    let sidebar_template_menu_button = gtk::MenuButton::new();
    sidebar_template_menu_button.set_child(Some(&sidebar_template_image));
    sidebar_template_menu_button.set_has_frame(false);
    sidebar_template_menu_button.set_focusable(false);
    sidebar_template_menu_button.add_css_class("flat");
    sidebar_template_menu_button.add_css_class("quiet-player-settings-button");
    sidebar_template_menu_button.add_css_class("quiet-player-sidebar-template-button");
    sidebar_template_menu_button.set_valign(gtk::Align::Center);
    crate::tooltips::set_tooltip_text(&sidebar_template_menu_button, Some("Вибрати режим SideBar"));

    let template_popover = gtk::Popover::new();
    template_popover.add_css_class("quiet-player-popup");
    template_popover.set_has_arrow(true);
    template_popover.set_autohide(true);
    let template_menu_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    template_menu_box.add_css_class("quiet-player-popup-content");
    template_menu_box.add_css_class("quiet-player-popup-content-compact");
    template_menu_box.add_css_class("quiet-player-template-popover-box");
    template_popover.set_child(Some(&template_menu_box));
    sidebar_template_menu_button.set_popover(Some(&template_popover));

    let collection_for_menu = Rc::clone(&sidebar_template_collection);
    let changed_for_menu = Rc::clone(&on_sidebar_templates_changed);
    let template_menu_box_for_show = template_menu_box.clone();
    let template_popover_for_show = template_popover.downgrade();
    template_popover.connect_show(move |_| {
        while let Some(child) = template_menu_box_for_show.first_child() {
            template_menu_box_for_show.remove(&child);
        }

        let (templates, active_id) = {
            let collection = collection_for_menu.borrow();
            (
                collection.templates().to_vec(),
                collection.active_template_id().to_owned(),
            )
        };
        let mut options = Vec::<(String, String)>::new();
        if let Some(default_template) = templates
            .iter()
            .find(|item| item.id == "builtin-artist-album")
        {
            options.push((default_template.id.clone(), default_template.name.clone()));
        }
        options.push(("builtin-best".to_owned(), "Найкраще".to_owned()));
        options.push(("builtin-new".to_owned(), "Нове".to_owned()));
        options.extend(
            templates
                .into_iter()
                .filter(|template| template.id != "builtin-artist-album")
                .map(|template| (template.id, template.name)),
        );
        let mut first_radio: Option<gtk::CheckButton> = None;
        for (index, (template_id, template_name)) in options.into_iter().enumerate() {
            if index == 3 {
                template_menu_box_for_show
                    .append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            }
            let radio = gtk::CheckButton::with_label(&template_name);
            if let Some(first) = first_radio.as_ref() {
                radio.set_group(Some(first));
            } else {
                first_radio = Some(radio.clone());
            }
            radio.set_active(template_id == active_id);
            let template_id = template_id.clone();
            let collection_for_select = Rc::clone(&collection_for_menu);
            let changed_for_select = Rc::clone(&changed_for_menu);
            let popover_for_select = template_popover_for_show.clone();
            radio.connect_toggled(move |button| {
                if !button.is_active() {
                    return;
                }
                let save_result = {
                    let mut collection = collection_for_select.borrow_mut();
                    if !collection.set_active_template(&template_id) {
                        return;
                    }
                    collection.save()
                };
                if let Err(error) = save_result {
                    eprintln!("Quiet Player: не вдалося зберегти активний шаблон: {error}");
                    return;
                }
                changed_for_select();
                if let Some(popover) = popover_for_select.upgrade() {
                    popover.popdown();
                }
            });
            template_menu_box_for_show.append(&radio);
        }
    });

    tool_bar.panel().append(&sidebar_template_menu_button);

    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    tool_bar.panel().append(&spacer);

    let library_info = LibraryInfoPopover::new();
    *library_info_slot.borrow_mut() = Some(library_info.clone());
    tool_bar.panel().append(library_info.widget());

    let equalizer_icon_file = gio::File::for_path(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("data/icons/hicolor/scalable/actions/multimedia-equalizer-symbolic.svg"),
    );
    let equalizer_icon = gtk::IconPaintable::for_file(&equalizer_icon_file, 16, 1);
    let equalizer_image = gtk::Image::from_paintable(Some(&equalizer_icon));
    equalizer_image.add_css_class("quiet-player-settings-icon");
    let equalizer_button = gtk::Button::builder()
        .child(&equalizer_image)
        .has_frame(false)
        .focusable(false)
        .build();
    crate::tooltips::set_tooltip_text(&equalizer_button, Some("Еквалайзер"));
    equalizer_button.add_css_class("flat");
    equalizer_button.add_css_class("quiet-player-settings-button");
    equalizer_button.add_css_class("quiet-player-equalizer-button");
    equalizer_button.set_valign(gtk::Align::Center);
    let equalizer_window_for_button = equalizer_window.clone();
    equalizer_button.connect_clicked(move |_| equalizer_window_for_button.present());
    tool_bar.panel().append(&equalizer_button);

    let main_bar_for_queue_hidden = main_bar.clone();
    let window_for_queue_hidden = window.downgrade();
    let on_queue_refresh: Rc<dyn Fn(Option<gtk::Widget>, bool)> =
        Rc::new(move |focus_before_refresh, clear_search_focus_now| {
            let main_bar = main_bar_for_queue_hidden.clone();
            let window = window_for_queue_hidden.clone();
            if clear_search_focus_now {
                if let Some(window) = window.upgrade() {
                    gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
                }
            } else {
                glib::idle_add_local_once(move || {
                    if let Some(window) = window.upgrade() {
                        main_bar.clear_search_focus_after_queue_refresh(
                            &window,
                            focus_before_refresh.as_ref(),
                        );
                    }
                });
            }
        });
    let queue_popover = QueuePopover::new(Rc::clone(&playback_queue), on_queue_refresh);
    *queue_popover_slot.borrow_mut() = Some(queue_popover.clone());
    tool_bar.panel().append(queue_popover.widget());

    let settings_icon_file = gio::File::for_path(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("data/icons/hicolor/scalable/actions/preferences-system-symbolic.svg"),
    );
    let settings_icon = gtk::IconPaintable::for_file(&settings_icon_file, 16, 1);
    let settings_image = gtk::Image::from_paintable(Some(&settings_icon));
    settings_image.add_css_class("quiet-player-settings-icon");
    let settings_button = gtk::Button::builder()
        .child(&settings_image)
        .has_frame(false)
        .focusable(false)
        .build();
    crate::tooltips::set_tooltip_text(&settings_button, Some("Налаштування"));
    settings_button.add_css_class("flat");
    settings_button.add_css_class("quiet-player-settings-button");
    settings_button.add_css_class("quiet-player-settings-button-last");
    settings_button.set_valign(gtk::Align::Center);

    let settings_window_for_button = settings_window.clone();
    settings_button.connect_clicked(move |_| settings_window_for_button.present());
    tool_bar.panel().append(&settings_button);

    root.append(tool_bar.widget());

    // Preserve native, Wayland-compatible window dragging in the empty area.
    let move_gesture = gtk::GestureClick::new();
    move_gesture.set_button(gtk::gdk::BUTTON_PRIMARY);
    let drag_window = window.downgrade();
    let track_list_widget_for_drag = track_list.widget().clone();
    move_gesture.connect_pressed(move |gesture, _n_press, x, y| {
        // A click on a virtualized track row belongs to GtkListView's
        // GtkMultiSelection. Do not turn it into a window-move gesture.
        // The old GtkListBox implementation claimed row clicks itself;
        // GtkListView handles selection natively, so the parent drag gesture
        // must stay out of the row's event sequence.
        let mut target = track_list_widget_for_drag.pick(x, y, gtk::PickFlags::DEFAULT);
        while let Some(widget) = target {
            if widget.has_css_class("quiet-player-track-row") {
                return;
            }
            target = widget.parent();
        }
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
    track_list.widget().add_controller(move_gesture);

    window.set_content(Some(&root));
    window.present();

    // Apply scan results on GTK's main thread and notice source-list changes.
    let weak_window_for_scan = window.downgrade();
    let track_list_for_scan = track_list.clone();
    let side_bar_for_scan = side_bar.clone();
    let library_info_for_scan = library_info.clone();
    let main_bar_for_scan = main_bar.clone();
    let pending_library_view_restore_for_scan = Rc::clone(&pending_library_view_restore);
    let app_state_for_scan = Rc::clone(&app_state);
    let pending_tracks_for_scan = Arc::clone(&pending_tracks);
    let scan_progress_for_scan = Arc::clone(&scan_progress);
    let playback_queue_for_scan = Rc::clone(&playback_queue);
    let queue_popover_for_scan = Rc::clone(&queue_popover_slot);
    let playback_queue_ready_for_scan = Rc::clone(&playback_queue_ready);
    let queue_order_revision_for_scan = Rc::clone(&queue_order_revision);
    let controller_for_scan = Rc::clone(&controller);
    let library_stats_for_scan = Arc::clone(&library_stats);
    let mut last_sources_modified = library_sources_modified();
    let mut scan_in_progress = true;
    let mut rescan_requested = false;
    glib::timeout_add_local(Duration::from_millis(300), move || {
        if weak_window_for_scan.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }

        let progress_snapshot = scan_progress_for_scan
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        track_list_for_scan.set_scan_progress(&progress_snapshot.status_text());

        let completed_tracks = pending_tracks_for_scan
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some((tracks, summary)) = completed_tracks {
            library_info_for_scan.set_summary(&summary);
            side_bar_for_scan.set_tracks(&tracks);
            track_list_for_scan.set_tracks(&tracks);
            playback_queue_for_scan
                .borrow_mut()
                .update_queued_tracks(&tracks);
            if let Some(popover) = queue_popover_for_scan.borrow().as_ref() {
                popover.refresh();
            }
            // set_tracks() retains TrackList.sort_state and sorts the newly scanned
            // library with it; persist it as part of this refresh boundary too.
            persist_sort_state(&app_state_for_scan, track_list_for_scan.sort_state());
            scan_in_progress = false;

            if rescan_requested {
                rescan_requested = false;
                playback_queue_ready_for_scan.set(false);
                track_list_for_scan.set_scanning();
                scan_in_progress = true;
                start_library_scan(
                    Arc::clone(&pending_tracks_for_scan),
                    Arc::clone(&scan_progress_for_scan),
                    Arc::clone(&library_stats_for_scan),
                );
            } else {
                if let Some(context) = pending_library_view_restore_for_scan.borrow_mut().take() {
                    side_bar_for_scan.restore_navigation_state(&context.side_bar);
                    track_list_for_scan.restore_view_state(&context.track_list);
                    main_bar_for_scan.set_search_query(&context.track_list.search_query);
                }

                let current_path = controller_for_scan.current_path();
                let snapshot = controller_for_scan.snapshot();
                let mut queue = playback_queue_for_scan.borrow_mut();
                queue.set_library_order(
                    track_list_for_scan.ordered_paths(),
                    current_path.as_deref(),
                );
                queue.set_shuffle_enabled(snapshot.shuffle_enabled, current_path.as_deref());
                queue_order_revision_for_scan.set(track_list_for_scan.order_revision());
                playback_queue_ready_for_scan.set(true);
            }
        }

        let current_sources_modified = library_sources_modified();
        if current_sources_modified != last_sources_modified {
            last_sources_modified = current_sources_modified;
            playback_queue_ready_for_scan.set(false);
            if scan_in_progress {
                rescan_requested = true;
            } else {
                track_list_for_scan.set_scanning();
                scan_in_progress = true;
                start_library_scan(
                    Arc::clone(&pending_tracks_for_scan),
                    Arc::clone(&scan_progress_for_scan),
                    Arc::clone(&library_stats_for_scan),
                );
            }
        }

        glib::ControlFlow::Continue
    });

    // One timer updates ControlBox, InfoBox and progress from the same snapshot.
    let weak_window = window.downgrade();
    let bar_for_timer = main_bar.clone();
    let controller_for_timer = Rc::clone(&controller);
    let track_list_for_timer = track_list.clone();
    let playback_queue_for_timer = Rc::clone(&playback_queue);
    let queue_popover_for_timer = Rc::clone(&queue_popover_slot);
    let playback_queue_ready_for_timer = Rc::clone(&playback_queue_ready);
    let queue_order_revision_for_timer = Rc::clone(&queue_order_revision);
    let main_bar_slot_for_timer = Rc::clone(&main_bar_slot);
    let genre_slot_for_timer = Rc::clone(&track_genre_callback_slot);
    let mpris_for_timer = mpris_server.clone();
    let library_stats_for_timer = Arc::clone(&library_stats);
    let side_bar_for_stats_timer = side_bar.clone();
    let mut playback_count_tracker = PlaybackCountTracker::default();
    glib::timeout_add_local(Duration::from_millis(150), move || {
        if weak_window.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        let snapshot = controller_for_timer.tick();
        bar_for_timer.update(&snapshot);
        let current_path = controller_for_timer.current_path();
        track_list_for_timer.set_current_track(current_path.as_deref());
        if playback_count_tracker.should_record(
            current_path.as_deref(),
            snapshot.is_playing,
            snapshot.position,
            snapshot.duration,
        ) {
            if let Some(path) = current_path.as_deref() {
                match library_stats_for_timer.record_play(path) {
                    Ok(_) => side_bar_for_stats_timer.refresh_library_stats(),
                    Err(error) => {
                        eprintln!("Quiet Player: не вдалося оновити кількість відтворень: {error}")
                    }
                }
            }
        }

        {
            let current_revision = track_list_for_timer.order_revision();
            let mut queue = playback_queue_for_timer.borrow_mut();
            if queue_order_revision_for_timer.replace(current_revision) != current_revision {
                queue.set_library_order(
                    track_list_for_timer.ordered_paths(),
                    current_path.as_deref(),
                );
            }
            queue.set_shuffle_enabled(snapshot.shuffle_enabled, current_path.as_deref());
        }

        // Keep completion pending while the library is being scanned or rescanned.
        if playback_queue_ready_for_timer.get() {
            if let Some(finished_path) = controller_for_timer.take_finished_track() {
                let next_path = playback_queue_for_timer.borrow_mut().next(
                    Some(&finished_path),
                    snapshot.repeat_mode,
                    snapshot.shuffle_enabled,
                );
                if let Some(next_path) = next_path {
                    open_track(
                        &controller_for_timer,
                        &main_bar_slot_for_timer,
                        &next_path,
                        &genre_slot_for_timer,
                    );
                }
                if let Some(popover) = queue_popover_for_timer.borrow().as_ref() {
                    popover.refresh();
                }
            }
        }

        if let Some(server) = mpris_for_timer.as_ref() {
            let latest_snapshot = controller_for_timer.snapshot();
            let latest_path = controller_for_timer.current_path();
            server.update(
                latest_snapshot,
                latest_path.as_deref(),
                playback_queue_ready_for_timer.get(),
            );
        }

        glib::ControlFlow::Continue
    });

    // Persist the complete application state periodically, including playback position.
    let weak_window_for_state = window.downgrade();
    let app_state_for_timer = Rc::clone(&app_state);
    let controller_for_state_timer = Rc::clone(&controller);
    let main_bar_for_state_timer = main_bar.clone();
    let track_list_for_state_timer = track_list.clone();
    let side_bar_for_state_timer = side_bar.clone();
    let side_bar_revealer_for_state_timer = side_bar_revealer.clone();
    glib::timeout_add_local(Duration::from_secs(1), move || {
        if weak_window_for_state.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        persist_app_state(
            &app_state_for_timer,
            &controller_for_state_timer,
            &main_bar_for_state_timer,
            &track_list_for_state_timer,
            &side_bar_for_state_timer,
            &side_bar_revealer_for_state_timer,
        );
        glib::ControlFlow::Continue
    });

    let bar_slot_for_close = Rc::clone(&main_bar_slot);
    let app_state_for_close = Rc::clone(&app_state);
    let controller_for_close = Rc::clone(&controller);
    let main_bar_for_close = main_bar.clone();
    let track_list_for_close = track_list.clone();
    let side_bar_for_close = side_bar.clone();
    let side_bar_revealer_for_close = side_bar_revealer.clone();
    let settings_window_for_close = settings_window.clone();
    let equalizer_window_for_close = equalizer_window.clone();
    window.connect_close_request(move |_| {
        settings_window_for_close.destroy();
        equalizer_window_for_close.destroy();
        persist_app_state(
            &app_state_for_close,
            &controller_for_close,
            &main_bar_for_close,
            &track_list_for_close,
            &side_bar_for_close,
            &side_bar_revealer_for_close,
        );
        bar_slot_for_close.borrow_mut().take();
        glib::Propagation::Proceed
    });

    // Do not autofocus SearchBox when the window first appears.
    let focus_window = window.clone();
    glib::idle_add_local_once(move || {
        gtk::prelude::GtkWindowExt::set_focus(&focus_window, None::<&gtk::Widget>);
    });
}
