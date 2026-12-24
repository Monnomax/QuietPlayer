use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use adw::glib;
use adw::gtk;
use adw::prelude::*;

use crate::playback::{
    PlaybackController, PlaybackSnapshot, ICON_NEXT, ICON_PAUSE, ICON_PLAY, ICON_PREVIOUS,
    ICON_REPEAT_OFF, ICON_SHUFFLE,
};

const ICON_SHUFFLE_OFF: &str = "media-playlist-no-shuffle-symbolic";

#[derive(Clone)]
pub struct ControlBox {
    root: gtk::Box,
    shuffle: gtk::Button,
    shuffle_icon: gtk::Image,
    previous: gtk::Button,
    play_pause: gtk::Button,
    play_pause_icon: gtk::Image,
    next: gtk::Button,
    repeat: gtk::Button,
    repeat_icon: gtk::Image,
}

fn icon_path(icon_name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("data/icons/hicolor/scalable/actions")
        .join(format!("{icon_name}.svg"))
}

fn icon_button(icon_name: &str, tooltip: &str, css_class: &str) -> (gtk::Button, gtk::Image) {
    let image = gtk::Image::from_file(icon_path(icon_name));
    image.set_pixel_size(16);
    let button = gtk::Button::builder()
        .child(&image)
        .has_frame(false)
        .focusable(false)
        .build();
    crate::tooltips::set_tooltip_text(&button, Some(tooltip));
    button.add_css_class("flat");
    button.add_css_class("quiet-player-control-button");
    button.add_css_class(css_class);
    (button, image)
}

impl ControlBox {
    pub fn new(
        controller: Rc<PlaybackController>,
        on_previous_track: Rc<dyn Fn()>,
        on_next_track: Rc<dyn Fn()>,
        on_stop: Rc<dyn Fn()>,
    ) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("quiet-player-control-box");
        root.set_hexpand(false);
        root.set_vexpand(false);
        root.set_homogeneous(false);

        let (shuffle, shuffle_icon) = icon_button(
            ICON_SHUFFLE_OFF,
            "Увімкнути випадкове відтворення",
            "quiet-player-control-button-shuffle",
        );
        let (previous, _) = icon_button(
            ICON_PREVIOUS,
            "Клік: початок треку; подвійний клік: попередній трек; утримання: назад на 5 с",
            "quiet-player-control-button-previous",
        );
        let (play_pause, play_pause_icon) = icon_button(
            ICON_PLAY,
            "Клік: відтворення / пауза; утримання: зупинити й очистити метадані",
            "quiet-player-control-button-play-pause",
        );
        let (next, _) = icon_button(
            ICON_NEXT,
            "Клік: наступний трек; утримання: вперед на 5 с",
            "quiet-player-control-button-next",
        );
        let (repeat, repeat_icon) = icon_button(
            ICON_REPEAT_OFF,
            "Повтор вимкнено",
            "quiet-player-control-button-repeat",
        );

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.set_hexpand(false);
        row.set_vexpand(false);
        row.set_halign(gtk::Align::Center);
        row.set_valign(gtk::Align::Center);
        row.set_homogeneous(false);
        row.append(&shuffle);
        row.append(&previous);
        row.append(&play_pause);
        row.append(&next);
        row.append(&repeat);
        root.append(&row);

        {
            let controller_for_single = Rc::clone(&controller);
            let single = Rc::new(move || controller_for_single.previous());
            let controller_for_long = Rc::clone(&controller);
            let long = Rc::new(move || controller_for_long.seek_relative_with_fade(-5));
            install_button_gestures(&previous, single, Some(on_previous_track), long, true, true);
        }
        {
            let controller_for_single = Rc::clone(&controller);
            let single = Rc::new(move || controller_for_single.toggle_play_pause_with_fade());
            install_button_gestures(&play_pause, single, None, on_stop, false, false);
        }
        {
            let controller_for_long = Rc::clone(&controller);
            let long = Rc::new(move || controller_for_long.seek_relative_with_fade(5));
            install_button_gestures(&next, on_next_track, None, long, false, true);
        }
        {
            let controller = Rc::clone(&controller);
            shuffle.connect_clicked(move |_| controller.toggle_shuffle());
        }
        {
            let controller = Rc::clone(&controller);
            repeat.connect_clicked(move |_| controller.toggle_repeat());
        }

        Self {
            root,
            shuffle,
            shuffle_icon,
            previous,
            play_pause,
            play_pause_icon,
            next,
            repeat,
            repeat_icon,
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn update(&self, snapshot: &PlaybackSnapshot) {
        self.play_pause_icon
            .set_from_file(Some(icon_path(if snapshot.is_playing {
                ICON_PAUSE
            } else {
                ICON_PLAY
            })));
        self.play_pause.set_sensitive(snapshot.has_track);
        self.previous.set_sensitive(snapshot.has_track);
        self.next.set_sensitive(snapshot.has_track);

        self.repeat_icon
            .set_from_file(Some(icon_path(snapshot.repeat_mode.icon_name())));
        crate::tooltips::set_tooltip_text(&self.repeat, Some(snapshot.repeat_mode.tooltip()));
        if snapshot.repeat_mode == crate::playback::RepeatMode::Off {
            self.repeat.remove_css_class("suggested-action");
        } else {
            self.repeat.add_css_class("suggested-action");
        }

        if snapshot.shuffle_enabled {
            self.shuffle_icon
                .set_from_file(Some(icon_path(ICON_SHUFFLE)));
            self.shuffle.add_css_class("suggested-action");
            crate::tooltips::set_tooltip_text(
                &self.shuffle,
                Some("Випадкове відтворення увімкнено"),
            );
        } else {
            self.shuffle_icon
                .set_from_file(Some(icon_path(ICON_SHUFFLE_OFF)));
            self.shuffle.remove_css_class("suggested-action");
            crate::tooltips::set_tooltip_text(
                &self.shuffle,
                Some("Увімкнути випадкове відтворення"),
            );
        }
    }
}

/// Handles click, double-click and hold without letting GtkButton's internal
/// gesture consume the first press. Long press is fired once after 500 ms.
fn install_button_gestures(
    button: &gtk::Button,
    on_click: Rc<dyn Fn()>,
    on_double_click: Option<Rc<dyn Fn()>>,
    on_long_press: Rc<dyn Fn()>,
    defer_single_click: bool,
    repeat_long_press: bool,
) {
    const LONG_PRESS_MS: u64 = 500;
    const LONG_PRESS_REPEAT_MS: u64 = 300;

    let double_click_ms = gtk::Settings::default()
        .map(|settings| settings.gtk_double_click_time().max(1) as u64)
        .unwrap_or(400);

    let press_generation = Rc::new(Cell::new(0_u64));
    let pressed = Rc::new(Cell::new(false));
    let long_press_fired = Rc::new(Cell::new(false));
    let pending_single_generation = Rc::new(Cell::new(0_u64));
    let double_click_handled = Rc::new(Cell::new(false));

    let gesture = gtk::GestureClick::new();
    gesture.set_button(gtk::gdk::BUTTON_PRIMARY);
    gesture.set_propagation_phase(gtk::PropagationPhase::Capture);

    {
        let press_generation = Rc::clone(&press_generation);
        let pressed = Rc::clone(&pressed);
        let long_press_fired = Rc::clone(&long_press_fired);
        let pending_single_generation = Rc::clone(&pending_single_generation);
        let double_click_handled = Rc::clone(&double_click_handled);
        let on_double_click = on_double_click.clone();
        let on_long_press = Rc::clone(&on_long_press);

        gesture.connect_pressed(move |gesture, press_count, _x, _y| {
            // Claim the sequence on the first press so the button's built-in
            // gesture cannot split a double-click or long-press sequence.
            let _ = gesture.set_state(gtk::EventSequenceState::Claimed);

            let generation = press_generation.get().wrapping_add(1);
            press_generation.set(generation);
            pressed.set(true);
            long_press_fired.set(false);

            if press_count == 2 {
                if let Some(callback) = on_double_click.as_ref() {
                    pending_single_generation.set(pending_single_generation.get().wrapping_add(1));
                    double_click_handled.set(true);
                    pressed.set(false);
                    callback();
                    return;
                }
            }

            let press_generation = Rc::clone(&press_generation);
            let pressed = Rc::clone(&pressed);
            let long_press_fired = Rc::clone(&long_press_fired);
            let on_long_press = Rc::clone(&on_long_press);
            glib::timeout_add_local_once(Duration::from_millis(LONG_PRESS_MS), move || {
                if press_generation.get() == generation && pressed.get() && !long_press_fired.get()
                {
                    long_press_fired.set(true);
                    on_long_press();

                    // For Previous/Next, keep seeking while the pointer remains
                    // pressed. Play/Pause uses a one-shot Stop callback instead.
                    if repeat_long_press {
                        let repeat_generation = Rc::clone(&press_generation);
                        let repeat_pressed = Rc::clone(&pressed);
                        let repeat_callback = Rc::clone(&on_long_press);
                        glib::timeout_add_local(
                            Duration::from_millis(LONG_PRESS_REPEAT_MS),
                            move || {
                                if repeat_generation.get() == generation && repeat_pressed.get() {
                                    repeat_callback();
                                    glib::ControlFlow::Continue
                                } else {
                                    glib::ControlFlow::Break
                                }
                            },
                        );
                    }
                }
            });
        });
    }

    {
        let press_generation = Rc::clone(&press_generation);
        let pressed = Rc::clone(&pressed);
        let long_press_fired = Rc::clone(&long_press_fired);
        let pending_single_generation = Rc::clone(&pending_single_generation);
        let double_click_handled = Rc::clone(&double_click_handled);
        let on_click = Rc::clone(&on_click);

        gesture.connect_released(move |_gesture, press_count, _x, _y| {
            pressed.set(false);
            press_generation.set(press_generation.get().wrapping_add(1));

            if double_click_handled.replace(false) {
                return;
            }
            if long_press_fired.replace(false) {
                return;
            }

            if defer_single_click && press_count == 1 {
                // Delay Previous's single-click restart until the double-click
                // window expires. A second press cancels this pending action.
                let generation = pending_single_generation.get().wrapping_add(1);
                pending_single_generation.set(generation);
                let pending_single_generation = Rc::clone(&pending_single_generation);
                let on_click = Rc::clone(&on_click);
                glib::timeout_add_local_once(Duration::from_millis(double_click_ms), move || {
                    if pending_single_generation.get() == generation {
                        on_click();
                    }
                });
            } else {
                on_click();
            }
        });
    }

    button.add_controller(gesture);
}
