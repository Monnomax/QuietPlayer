use std::cell::RefCell;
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

const WINDOW_WIDTH: i32 = 400;
const WINDOW_HEIGHT: i32 = 260;
const PANEL_HEIGHT: i32 = 60;
const CONTROL_BOX_WIDTH: i32 = 330;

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

fn create_player(
    output: &rodio::MixerDeviceSink,
    path: &Path,
    paused: bool,
) -> Result<rodio::Player, Box<dyn Error>> {
    let file = File::open(path)?;
    let decoder = rodio::Decoder::try_from(file)?;

    let player = rodio::Player::connect_new(output.mixer());
    player.append(decoder);

    if paused {
        player.pause();
    }

    Ok(player)
}

fn start_playback(path: &Path) -> Result<AudioPlayback, Box<dyn Error>> {
    let output = rodio::DeviceSinkBuilder::open_default_sink()?;
    let player = create_player(&output, path, false)?;

    Ok(AudioPlayback { player, output })
}

/// Restart the currently selected track, preserving the requested pause state.
fn restart_current_track(
    state: &mut PlaybackState,
    paused: bool,
) -> Result<(), Box<dyn Error>> {
    let Some(path) = state.current_path.clone() else {
        return Ok(());
    };

    if let Some(playback) = state.playback.as_mut() {
        playback.player = create_player(&playback.output, &path, paused)?;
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
    controls.next.set_tooltip_text(Some("Наступний трек буде доступний після додавання плейлиста"));

    controls.repeat.set_icon_name(state.repeat_mode.icon_name());
    controls.repeat.set_tooltip_text(Some(state.repeat_mode.tooltip()));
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
            toplevel.begin_move(
                &device,
                adw::gdk::BUTTON_PRIMARY as i32,
                x,
                y,
                timestamp,
            );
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

    glib::timeout_add_local(Duration::from_millis(150), move || {
        let Some(play_button) = play_button_weak.upgrade() else {
            return glib::ControlFlow::Break;
        };

        let mut state = state_for_timer.borrow_mut();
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
            previous_button
                .set_sensitive(state.current_path.is_some() && state.playback.is_some());
        }
        if let Some(next_button) = next_button_weak.upgrade() {
            next_button.set_sensitive(false);
        }

        glib::ControlFlow::Continue
    });

    window.set_content(Some(&root));
    window.present();
}

fn main() -> glib::ExitCode {
    let app = Application::builder()
        .application_id("org.example.QuietPlayer")
        // Allows GNOME Files to pass the clicked file to this application.
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    let state = Rc::new(RefCell::new(PlaybackState::default()));
    let controls_slot: Rc<RefCell<Option<PlayerControls>>> = Rc::new(RefCell::new(None));

    {
        let state = Rc::clone(&state);
        let controls_slot = Rc::clone(&controls_slot);
        app.connect_activate(move |app| {
            show_window(app, Rc::clone(&state), Rc::clone(&controls_slot));
        });
    }

    {
        let state = Rc::clone(&state);
        let controls_slot = Rc::clone(&controls_slot);
        app.connect_open(move |app, files, _hint| {
            show_window(app, Rc::clone(&state), Rc::clone(&controls_slot));

            let Some(file) = files.first() else {
                return;
            };

            let Some(path) = file.path() else {
                eprintln!("Quiet Player: only local audio files are supported.");
                return;
            };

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
                    eprintln!(
                        "Quiet Player: could not play '{}': {error}",
                        path.display()
                    );
                }
            }

            if let Some(controls) = controls_slot.borrow().as_ref() {
                update_controls(&state, controls);
            }
        });
    }

    app.run()
}
