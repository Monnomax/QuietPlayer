use std::cell::RefCell;

use lofty::file::TaggedFileExt;
use lofty::tag::Accessor;
use rodio::Source;
use std::error::Error;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use adw::gio;
use adw::gio::prelude::{ApplicationExtManual, FileExt};
use adw::glib;
use adw::prelude::*;
use adw::{gtk, Application, ApplicationWindow};

const WINDOW_WIDTH: i32 = 1100;
const WINDOW_HEIGHT: i32 = 260;
const PANEL_HEIGHT: i32 = 60;
const CONTROL_BOX_WIDTH: i32 = 330;
const SEARCH_BOX_WIDTH: i32 = 330;

const ICON_SHUFFLE: &str = "media-playlist-shuffle-symbolic";
const ICON_PREVIOUS: &str = "media-skip-backward-symbolic";
const ICON_PLAY: &str = "media-playback-start-symbolic";
const ICON_PAUSE: &str = "media-playback-pause-symbolic";
const ICON_NEXT: &str = "media-skip-forward-symbolic";
const ICON_REPEAT_OFF: &str = "media-playlist-no-repeat-symbolic";
const ICON_REPEAT_ALL: &str = "media-playlist-repeat-symbolic";
const ICON_REPEAT_ONE: &str = "media-playlist-repeat-one-symbolic";

/// The three repeat modes shown by the repeat button.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }

    fn icon_name(self) -> &'static str {
        match self {
            Self::Off => ICON_REPEAT_OFF,
            Self::All => ICON_REPEAT_ALL,
            Self::One => ICON_REPEAT_ONE,
        }
    }

    fn tooltip(self) -> &'static str {
        match self {
            Self::Off => "Повтор вимкнено",
            Self::All => "Повтор плейлиста",
            Self::One => "Повтор одного треку",
        }
    }
}

/// Keeps both the output device and player alive for as long as audio plays.
/// `player` is declared first so it is dropped before `output`.
struct AudioPlayback {
    player: rodio::Player,
    output: rodio::MixerDeviceSink,
    duration: Option<Duration>,
}

struct PlaybackState {
    playback: Option<AudioPlayback>,
    current_path: Option<PathBuf>,
    paused: bool,
    shuffle_enabled: bool,
    repeat_mode: RepeatMode,
}

impl Default for PlaybackState {
    fn default() -> Self {
        Self {
            playback: None,
            current_path: None,
            paused: false,
            shuffle_enabled: false,
            repeat_mode: RepeatMode::Off,
        }
    }
}

#[derive(Clone)]
struct PlayerControls {
    shuffle: gtk::Button,
    previous: gtk::Button,
    play_pause: gtk::Button,
    next: gtk::Button,
    repeat: gtk::Button,
}

#[derive(Clone)]
struct TrackInfoWidgets {
    title: gtk::Label,
    artist_album: gtk::Label,
}

/// Read common track metadata. If the title tag is missing, use the file name.
fn read_track_metadata(path: &Path) -> (String, String) {
    let fallback_title = path
        .file_stem()
        .and_then(|name| name.to_str())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or("Невідомий трек")
        .to_owned();

    let Ok(tagged_file) = lofty::read_from_path(path) else {
        return (fallback_title, String::new());
    };

    let Some(tag) = tagged_file
        .primary_tag()
        .or_else(|| tagged_file.first_tag())
    else {
        return (fallback_title, String::new());
    };

    let title = tag
        .title()
        .map(|value| value.into_owned())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(fallback_title);
    let artist = tag
        .artist()
        .map(|value| value.into_owned())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_default();
    let album = tag
        .album()
        .map(|value| value.into_owned())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_default();

    let artist_album = match (artist.as_str(), album.as_str()) {
        ("", "") => String::new(),
        (artist, "") => artist.to_owned(),
        ("", album) => album.to_owned(),
        (artist, album) => format!("{artist} - {album}"),
    };

    (title, artist_album)
}

/// Install the InfoBox styling for this GTK display.
fn install_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_data(
        r#".quiet-player-info-box { background-color: #313135; border-radius: 10px; }
.quiet-player-info-box label { color: #f2f2f3; }
.quiet-player-info-box label.quiet-player-info-details { color: #c3c3c8; font-size: 0.9em; }

         .quiet-player-info-box label.quiet-player-info-title { color: #f2f2f3; font-size: 0.95em; font-weight: 600; }

         progressbar.quiet-player-progress { min-height: 5px; padding: 0; margin: 0; border: none; background: transparent; }

         progressbar.quiet-player-progress > trough { min-height: 5px; border: none; border-radius: 0; background-color: rgba(174, 168, 176, 0.5); }

         progressbar.quiet-player-progress > trough > progress { min-height: 5px; border: none; border-radius: 0; background-color: rgba(174, 168, 176, 1); }"#,
    );

    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    } else {
        eprintln!("Quiet Player: could not load InfoBox CSS because no display is available.");
    }
}

/// Format a playback position as m:ss or h:mm:ss for long recordings.
fn format_time(position: Duration) -> String {
    let total_seconds = position.as_secs();
    let seconds = total_seconds % 60;
    let total_minutes = total_seconds / 60;

    if total_minutes >= 60 {
        let hours = total_minutes / 60;
        let minutes = total_minutes % 60;
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{total_minutes}:{seconds:02}")
    }
}

fn create_player(
    output: &rodio::MixerDeviceSink,
    path: &Path,
    paused: bool,
) -> Result<(rodio::Player, Option<Duration>), Box<dyn Error>> {
    let file = File::open(path)?;
    let decoder = rodio::Decoder::try_from(file)?;
    let duration = decoder.total_duration();

    let player = rodio::Player::connect_new(output.mixer());
    player.append(decoder);

    if paused {
        player.pause();
    }

    Ok((player, duration))
}

fn start_playback(path: &Path) -> Result<AudioPlayback, Box<dyn Error>> {
    let output = rodio::DeviceSinkBuilder::open_default_sink()?;
    let (player, duration) = create_player(&output, path, false)?;

    Ok(AudioPlayback {
        player,
        output,
        duration,
    })
}

/// Restart the currently selected track, preserving the requested pause state.
fn restart_current_track(state: &mut PlaybackState, paused: bool) -> Result<(), Box<dyn Error>> {
    let Some(path) = state.current_path.clone() else {
        return Ok(());
    };

    if let Some(playback) = state.playback.as_mut() {
        let (player, duration) = create_player(&playback.output, &path, paused)?;
        playback.player = player;
        playback.duration = duration;
    } else {
        state.playback = Some(start_playback(&path)?);
        if paused {
            if let Some(playback) = state.playback.as_ref() {
                playback.player.pause();
            }
        }
    }

    state.paused = paused;
    Ok(())
}

fn icon_button(icon_name: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name(icon_name)
        .tooltip_text(tooltip)
        .has_frame(false)
        .focusable(false)
        .hexpand(true)
        .vexpand(true)
        .build();

    // Flat buttons keep the ControlBox visually transparent.
    button.add_css_class("flat");
    button
}

fn update_controls(state: &PlaybackState, controls: &PlayerControls) {
    let has_track = state.current_path.is_some() && state.playback.is_some();
    let is_playing = !state.paused
        && state
            .playback
            .as_ref()
            .map(|playback| !playback.player.empty())
            .unwrap_or(false);

    controls
        .play_pause
        .set_icon_name(if is_playing { ICON_PAUSE } else { ICON_PLAY });
    controls.play_pause.set_sensitive(has_track);
    controls.previous.set_sensitive(has_track);

    // There is no queue yet, so a next-track action is not available.
    controls.next.set_sensitive(false);
    controls.next.set_tooltip_text(Some(
        "Наступний трек буде доступний після додавання плейлиста",
    ));

    controls.repeat.set_icon_name(state.repeat_mode.icon_name());
    controls
        .repeat
        .set_tooltip_text(Some(state.repeat_mode.tooltip()));
    if state.repeat_mode == RepeatMode::Off {
        controls.repeat.remove_css_class("suggested-action");
    } else {
        controls.repeat.add_css_class("suggested-action");
    }

    if state.shuffle_enabled {
        controls.shuffle.add_css_class("suggested-action");
        controls
            .shuffle
            .set_tooltip_text(Some("Випадкове відтворення увімкнено"));
    } else {
        controls.shuffle.remove_css_class("suggested-action");
        controls
            .shuffle
            .set_tooltip_text(Some("Увімкнути випадкове відтворення"));
    }
}

/// Creates the Adwaita window and its 60 px top panel.
fn show_window(
    app: &Application,
    state: Rc<RefCell<PlaybackState>>,
    controls_slot: Rc<RefCell<Option<PlayerControls>>>,
    info_slot: Rc<RefCell<Option<TrackInfoWidgets>>>,
) {
    if let Some(window) = app.windows().into_iter().next() {
        window.present();
        return;
    }

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Quiet Player")
        .default_width(WINDOW_WIDTH)
        .default_height(WINDOW_HEIGHT)
        .build();

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.set_hexpand(true);
    root.set_vexpand(true);

    // Full-width top panel. InfoBox and SearchBox can be added to this row later.
    let top_panel = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    top_panel.set_hexpand(true);
    top_panel.set_vexpand(false);
    top_panel.set_size_request(-1, PANEL_HEIGHT);

    // Transparent 330 × 60 px ControlBox with five equally sized buttons.
    let control_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    control_box.set_size_request(CONTROL_BOX_WIDTH, PANEL_HEIGHT);
    control_box.set_hexpand(false);
    control_box.set_vexpand(false);
    control_box.set_homogeneous(true);

    let controls = PlayerControls {
        shuffle: icon_button(ICON_SHUFFLE, "Увімкнути випадкове відтворення"),
        previous: icon_button(ICON_PREVIOUS, "Перезапустити поточний трек"),
        play_pause: icon_button(ICON_PLAY, "Відтворити"),
        next: icon_button(ICON_NEXT, "Наступний трек"),
        repeat: icon_button(ICON_REPEAT_OFF, "Повтор вимкнено"),
    };

    control_box.append(&controls.shuffle);
    control_box.append(&controls.previous);
    control_box.append(&controls.play_pause);
    control_box.append(&controls.next);
    control_box.append(&controls.repeat);
    top_panel.append(&control_box);
    // Flexible InfoBox between the fixed ControlBox and SearchBox.
    // Its width is the remaining panel width after the two 330 px boxes and margins.
    let info_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    info_box.set_hexpand(true);
    info_box.set_vexpand(false);
    info_box.set_size_request(0, -1);
    info_box.set_margin_top(5);
    info_box.set_margin_bottom(5);
    info_box.set_margin_start(55);
    info_box.set_margin_end(55);
    info_box.set_overflow(gtk::Overflow::Hidden);
    info_box.add_css_class("quiet-player-info-box");

    let info_text = gtk::Box::new(gtk::Orientation::Vertical, 1);
    info_text.set_hexpand(true);
    info_text.set_vexpand(true);
    info_text.set_valign(gtk::Align::Center);
    info_text.set_margin_start(10);
    info_text.set_margin_end(10);

    let track_title_label = gtk::Label::new(None);
    track_title_label.set_halign(gtk::Align::Fill);
    track_title_label.set_xalign(0.5);
    track_title_label.set_hexpand(true);
    track_title_label.set_single_line_mode(true);
    track_title_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    track_title_label.add_css_class("quiet-player-info-title");

    let artist_album_label = gtk::Label::new(None);
    artist_album_label.set_halign(gtk::Align::Fill);
    artist_album_label.set_xalign(0.5);
    artist_album_label.set_hexpand(true);
    artist_album_label.set_single_line_mode(true);
    artist_album_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    artist_album_label.add_css_class("quiet-player-info-details");

    let current_position_label = gtk::Label::new(Some("0:00"));
    current_position_label.set_halign(gtk::Align::Start);
    current_position_label.set_xalign(0.0);
    current_position_label.add_css_class("quiet-player-info-details");

    // The metadata stays centered between the two timecodes.
    artist_album_label.set_halign(gtk::Align::Fill);
    artist_album_label.set_hexpand(true);
    artist_album_label.set_xalign(0.5);

    let total_duration_label = gtk::Label::new(Some("--:--"));
    total_duration_label.set_halign(gtk::Align::End);
    total_duration_label.set_xalign(1.0);
    total_duration_label.add_css_class("quiet-player-info-details");

    let info_details_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    info_details_row.set_hexpand(true);
    info_details_row.append(&current_position_label);
    info_details_row.append(&artist_album_label);
    info_details_row.append(&total_duration_label);

    info_text.append(&track_title_label);
    info_text.append(&info_details_row);
    info_box.append(&info_text);

    let progress_bar = gtk::ProgressBar::new();
    progress_bar.set_fraction(0.0);
    progress_bar.set_show_text(false);
    progress_bar.set_hexpand(true);
    progress_bar.set_vexpand(false);
    progress_bar.set_size_request(-1, 5);
    progress_bar.add_css_class("quiet-player-progress");
    info_box.append(&progress_bar);
    top_panel.append(&info_box);

    *info_slot.borrow_mut() = Some(TrackInfoWidgets {
        title: track_title_label,
        artist_album: artist_album_label,
    });

    // Transparent 330 × 60 px SearchBox with a centered standard GTK search entry.
    let search_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    search_box.set_size_request(SEARCH_BOX_WIDTH, PANEL_HEIGHT);
    search_box.set_hexpand(false);
    search_box.set_vexpand(false);

    let search_entry = gtk::SearchEntry::new();
    search_entry.set_focus_on_click(true);
    search_entry.set_placeholder_text(Some("Пошук"));
    search_entry.set_size_request(260, -1);
    search_entry.set_halign(gtk::Align::Center);
    search_entry.set_valign(gtk::Align::Center);
    search_box.append(&search_entry);
    top_panel.append(&search_box);

    root.append(&top_panel);

    // Empty area below the panel. It remains available for window dragging.
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_hexpand(true);
    content.set_vexpand(true);
    content.set_can_target(true);
    root.append(&content);

    // Preserve Wayland-compatible window dragging in the empty content area.
    let move_gesture = gtk::GestureClick::new();
    move_gesture.set_button(adw::gdk::BUTTON_PRIMARY);

    let drag_window = window.clone();
    move_gesture.connect_pressed(move |gesture, _n_press, x, y| {
        let Some(device) = gesture.device() else {
            return;
        };

        let timestamp = gesture
            .last_event(None)
            .map(|event| event.time())
            .unwrap_or(adw::gdk::CURRENT_TIME);

        let Some(surface) = drag_window.surface() else {
            return;
        };

        if let Some(toplevel) = surface.downcast_ref::<adw::gdk::Toplevel>() {
            toplevel.begin_move(&device, adw::gdk::BUTTON_PRIMARY as i32, x, y, timestamp);
        }
    });
    content.add_controller(move_gesture);

    // Play / pause.
    {
        let state = Rc::clone(&state);
        let controls_for_callback = controls.clone();
        controls.play_pause.connect_clicked(move |_| {
            let mut state = state.borrow_mut();
            let needs_restart = state
                .playback
                .as_ref()
                .map(|playback| playback.player.empty())
                .unwrap_or(true);

            if state.current_path.is_some() {
                if needs_restart {
                    if let Err(error) = restart_current_track(&mut state, false) {
                        eprintln!("Quiet Player: could not restart track: {error}");
                    }
                } else if let Some(playback) = state.playback.as_ref() {
                    if state.paused {
                        playback.player.play();
                    } else {
                        playback.player.pause();
                    }
                    state.paused = !state.paused;
                }
            }

            update_controls(&state, &controls_for_callback);
        });
    }

    // Previous: restart the current track and preserve its pause state.
    {
        let state = Rc::clone(&state);
        let controls_for_callback = controls.clone();
        controls.previous.connect_clicked(move |_| {
            let mut state = state.borrow_mut();
            if state.current_path.is_some() {
                let was_paused = state.paused;
                if let Err(error) = restart_current_track(&mut state, was_paused) {
                    eprintln!("Quiet Player: could not restart track: {error}");
                }
            }
            update_controls(&state, &controls_for_callback);
        });
    }

    // Shuffle can be selected now; random ordering becomes meaningful with a playlist.
    {
        let state = Rc::clone(&state);
        let controls_for_callback = controls.clone();
        controls.shuffle.connect_clicked(move |_| {
            let mut state = state.borrow_mut();
            state.shuffle_enabled = !state.shuffle_enabled;
            update_controls(&state, &controls_for_callback);
        });
    }

    // Repeat cycles through Off → All → One → Off.
    {
        let state = Rc::clone(&state);
        let controls_for_callback = controls.clone();
        controls.repeat.connect_clicked(move |_| {
            let mut state = state.borrow_mut();
            state.repeat_mode = state.repeat_mode.next();
            update_controls(&state, &controls_for_callback);
        });
    }

    update_controls(&state.borrow(), &controls);
    *controls_slot.borrow_mut() = Some(controls.clone());

    // Poll playback state so the play/pause icon also updates when a track ends.
    // Repeat All and Repeat One both repeat the only loaded track until playlists exist.
    let state_for_timer = Rc::clone(&state);
    let play_button_weak = controls.play_pause.downgrade();
    let previous_button_weak = controls.previous.downgrade();
    let next_button_weak = controls.next.downgrade();
    let progress_bar_weak = progress_bar.downgrade();
    let current_position_weak = current_position_label.downgrade();
    let total_duration_weak = total_duration_label.downgrade();

    glib::timeout_add_local(Duration::from_millis(150), move || {
        let Some(play_button) = play_button_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let Some(progress_bar) = progress_bar_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let Some(current_position_label) = current_position_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let Some(total_duration_label) = total_duration_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };

        let mut state = state_for_timer.borrow_mut();
        let current_position = state
            .playback
            .as_ref()
            .map(|playback| {
                if playback.player.empty() {
                    playback
                        .duration
                        .unwrap_or_else(|| playback.player.get_pos())
                } else {
                    playback.player.get_pos()
                }
            })
            .unwrap_or(Duration::ZERO);
        let total_duration = state
            .playback
            .as_ref()
            .and_then(|playback| playback.duration);

        current_position_label.set_text(&format_time(current_position));
        total_duration_label.set_text(
            &total_duration
                .map(format_time)
                .unwrap_or_else(|| "--:--".to_owned()),
        );

        let progress_fraction = state
            .playback
            .as_ref()
            .and_then(|playback| {
                playback.duration.map(|duration| {
                    if duration.is_zero() {
                        0.0
                    } else if playback.player.empty() {
                        1.0
                    } else {
                        (playback.player.get_pos().as_secs_f64() / duration.as_secs_f64())
                            .clamp(0.0, 1.0)
                    }
                })
            })
            .unwrap_or(0.0);
        progress_bar.set_fraction(progress_fraction);

        let should_repeat = state.repeat_mode != RepeatMode::Off
            && !state.paused
            && state
                .playback
                .as_ref()
                .map(|playback| playback.player.empty())
                .unwrap_or(false);

        if should_repeat {
            if let Err(error) = restart_current_track(&mut state, false) {
                eprintln!("Quiet Player: repeat failed: {error}");
                state.repeat_mode = RepeatMode::Off;
                state.paused = true;
            }
        }

        let is_playing = !state.paused
            && state
                .playback
                .as_ref()
                .map(|playback| !playback.player.empty())
                .unwrap_or(false);
        play_button.set_icon_name(if is_playing { ICON_PAUSE } else { ICON_PLAY });
        play_button.set_sensitive(state.current_path.is_some() && state.playback.is_some());

        if let Some(previous_button) = previous_button_weak.upgrade() {
            previous_button.set_sensitive(state.current_path.is_some() && state.playback.is_some());
        }
        if let Some(next_button) = next_button_weak.upgrade() {
            next_button.set_sensitive(false);
        }

        glib::ControlFlow::Continue
    });

    window.set_content(Some(&root));
    window.present();

    // GTK may automatically focus the first focusable widget when the window opens.
    // Clear that initial focus; GtkSearchEntry still receives focus on mouse click.
    let focus_window = window.clone();
    glib::idle_add_local_once(move || {
        gtk::prelude::GtkWindowExt::set_focus(&focus_window, None::<&gtk::Widget>);
    });
}

fn main() -> glib::ExitCode {
    let app = Application::builder()
        .application_id("org.example.QuietPlayer")
        // Allows GNOME Files to pass the clicked file to this application.
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    let state = Rc::new(RefCell::new(PlaybackState::default()));
    let controls_slot: Rc<RefCell<Option<PlayerControls>>> = Rc::new(RefCell::new(None));
    let info_slot: Rc<RefCell<Option<TrackInfoWidgets>>> = Rc::new(RefCell::new(None));

    {
        let state = Rc::clone(&state);
        let controls_slot = Rc::clone(&controls_slot);
        let info_slot = Rc::clone(&info_slot);
        app.connect_startup(|_| install_css());

        app.connect_activate(move |app| {
            show_window(
                app,
                Rc::clone(&state),
                Rc::clone(&controls_slot),
                Rc::clone(&info_slot),
            );
        });
    }

    {
        let state = Rc::clone(&state);
        let controls_slot = Rc::clone(&controls_slot);
        let info_slot = Rc::clone(&info_slot);
        app.connect_open(move |app, files, _hint| {
            show_window(
                app,
                Rc::clone(&state),
                Rc::clone(&controls_slot),
                Rc::clone(&info_slot),
            );

            let Some(file) = files.first() else {
                return;
            };

            let Some(path) = file.path() else {
                eprintln!("Quiet Player: only local audio files are supported.");
                return;
            };

            let metadata = read_track_metadata(&path);
            let mut state = state.borrow_mut();
            state.playback = None;
            state.current_path = Some(path.clone());
            state.paused = false;

            match start_playback(&path) {
                Ok(playback) => {
                    state.playback = Some(playback);
                }
                Err(error) => {
                    state.current_path = None;
                    eprintln!("Quiet Player: could not play '{}': {error}", path.display());
                }
            }

            if let Some(info) = info_slot.borrow().as_ref() {
                if state.current_path.is_some() {
                    info.title.set_text(&metadata.0);
                    info.artist_album.set_text(&metadata.1);
                } else {
                    info.title.set_text("");
                    info.artist_album.set_text("");
                }
            }

            if let Some(controls) = controls_slot.borrow().as_ref() {
                update_controls(&state, controls);
            }
        });
    }

    app.run()
}
