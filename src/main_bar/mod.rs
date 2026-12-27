pub mod art_box;
pub mod control_box;
pub mod info_box;
pub mod search_box;

use std::path::Path;
use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;

use crate::media::artwork::create_artwork_thumbnail;
use crate::playback::{PlaybackController, PlaybackSnapshot};

#[derive(Clone)]
pub struct MainBar {
    root: gtk::Box,
    controls: control_box::ControlBox,
    artwork: art_box::ArtBox,
    info: info_box::InfoBox,
    search: search_box::SearchBox,
}

impl MainBar {
    pub fn new(
        controller: Rc<PlaybackController>,
        on_previous_track: Rc<dyn Fn()>,
        on_next_track: Rc<dyn Fn()>,
        on_stop: Rc<dyn Fn()>,
    ) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("quiet-player-main-bar");
        root.set_hexpand(true);
        root.set_vexpand(false);

        let top_panel = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        top_panel.add_css_class("quiet-player-main-bar");
        top_panel.set_hexpand(true);
        top_panel.set_vexpand(false);

        let controls = control_box::ControlBox::new(
            Rc::clone(&controller),
            on_previous_track,
            on_next_track,
            on_stop,
        );
        top_panel.append(controls.widget());

        let artwork = art_box::ArtBox::new();
        top_panel.append(artwork.widget());

        let info = info_box::InfoBox::new(Rc::clone(&controller));
        top_panel.append(info.widget());

        let search = search_box::SearchBox::new();
        top_panel.append(search.widget());

        root.append(&top_panel);

        // Keep the 1 px separator under MainBar aligned with the window border.
        let separator = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        separator.add_css_class("quiet-player-panel-separator");
        root.append(&separator);

        Self {
            root,
            controls,
            artwork,
            info,
            search,
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn connect_search_changed<F>(&self, callback: F)
    where
        F: Fn(String) + 'static,
    {
        self.search.connect_search_changed(callback);
    }

    pub fn set_search_query(&self, query: &str) {
        self.search.set_text(query);
    }

    pub fn connect_title_clicked<F>(&self, callback: F)
    where
        F: Fn() -> String + 'static,
    {
        let search_entry = self.search.downgrade_entry();
        self.info.connect_title_clicked(move || {
            let query = callback();
            if let Some(entry) = search_entry.upgrade() {
                entry.set_text(&query);
            }
        });
    }

    /// Adds native maximize-on-double-click and Wayland window dragging to MainBar.
    /// Child controls keep their click behavior; dragging begins only after GTK
    /// recognizes an actual pointer drag.
    /// Adds native maximize-on-double-click and Wayland window dragging to MainBar.
    /// The click and drag gestures share a group so claiming the first press does
    /// not prevent the drag recognizer from seeing the same pointer sequence.
    pub fn install_window_interactions(&self, window: &adw::ApplicationWindow) {
        use std::cell::{Cell, RefCell};

        self.search.install_clear_button_focus(window);

        let debug = std::env::var_os("QUIET_PLAYER_GESTURE_DEBUG").is_some();

        // quiet-player-clear-search-focus
        // Clicking elsewhere in the window should dismiss the SearchEntry focus ring.
        // A click on a non-focusable widget does not necessarily move GTK keyboard focus,
        // so observe pointer presses at the window level and clear only SearchEntry focus.
        let focus_click = gtk::GestureClick::new();
        focus_click.set_propagation_phase(gtk::PropagationPhase::Capture);

        let window_for_focus = window.downgrade();
        focus_click.connect_pressed(move |gesture, _press_count, x, y| {
            if let Some(window) = window_for_focus.upgrade() {
                let target_is_search_entry = window
                    .pick(x, y, gtk::PickFlags::DEFAULT)
                    .map(|target| widget_is_inside_search_entry(&target))
                    .unwrap_or(false);

                if !target_is_search_entry {
                    let focus_is_search_entry = gtk::prelude::GtkWindowExt::focus(&window)
                        .map(|focused| widget_is_inside_search_entry(&focused))
                        .unwrap_or(false);

                    if focus_is_search_entry {
                        gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
                    }
                }
            }

            // Do not claim the click; normal buttons, rows, and MainBar gestures
            // must continue to receive their original pointer events.
            let _ = gesture.set_state(gtk::EventSequenceState::Denied);
        });
        window.add_controller(focus_click);

        if debug {
            window.connect_maximized_notify(|window| {
                eprintln!(
                    "[MAINBAR_GESTURE] maximized_notify={}",
                    window.is_maximized()
                );
            });
        }

        // Click recognition is intentionally independent from the drag action.
        // Claim the first background press so child widgets cannot consume the
        // first half of a double-click, then use GTK's native press_count.
        let click = gtk::GestureClick::new();
        click.set_button(gtk::gdk::BUTTON_PRIMARY);
        click.set_propagation_phase(gtk::PropagationPhase::Capture);

        let window_for_click = window.downgrade();
        let root_for_click = self.root.downgrade();
        click.connect_pressed(move |gesture, press_count, x, y| {
            let (Some(window), Some(main_bar)) =
                (window_for_click.upgrade(), root_for_click.upgrade())
            else {
                let _ = gesture.set_state(gtk::EventSequenceState::Denied);
                return;
            };

            let target = main_bar_target_is_interactive(&window, &main_bar, x, y);
            if debug {
                eprintln!("[MAINBAR_GESTURE] press_count={press_count}, target={target:?}");
            }

            match target {
                Some(true) | None => {
                    let _ = gesture.set_state(gtk::EventSequenceState::Denied);
                }
                Some(false) => {
                    let _ = gesture.set_state(gtk::EventSequenceState::Claimed);
                    if press_count == 2 {
                        let was_maximized = window.is_maximized();
                        if debug {
                            eprintln!(
                                "[MAINBAR_GESTURE] double_click_toggle before={was_maximized}"
                            );
                        }
                        if was_maximized {
                            window.unmaximize();
                        } else {
                            window.maximize();
                        }
                    }
                }
            }
        });

        // GtkGestureDrag::drag-begin can be emitted as soon as the button
        // sequence is recognized. It is NOT proof that the pointer has moved.
        // Record the press there, but begin the compositor move only after a
        // real pointer displacement in drag-update.
        let drag = gtk::GestureDrag::new();
        drag.set_button(gtk::gdk::BUTTON_PRIMARY);
        drag.set_propagation_phase(gtk::PropagationPhase::Capture);

        let drag_candidate = std::rc::Rc::new(Cell::new(false));
        let drag_started = std::rc::Rc::new(Cell::new(false));
        let drag_origin = std::rc::Rc::new(Cell::new((0.0_f64, 0.0_f64)));
        let drag_device = std::rc::Rc::new(RefCell::new(None::<gtk::gdk::Device>));
        let drag_timestamp = std::rc::Rc::new(Cell::new(gtk::gdk::CURRENT_TIME));

        {
            let candidate = std::rc::Rc::clone(&drag_candidate);
            let started = std::rc::Rc::clone(&drag_started);
            let origin = std::rc::Rc::clone(&drag_origin);
            let device_slot = std::rc::Rc::clone(&drag_device);
            let timestamp_slot = std::rc::Rc::clone(&drag_timestamp);
            let window_for_drag = window.downgrade();
            let root_for_drag = self.root.downgrade();

            drag.connect_drag_begin(move |gesture, start_x, start_y| {
                let (Some(window), Some(main_bar)) =
                    (window_for_drag.upgrade(), root_for_drag.upgrade())
                else {
                    candidate.set(false);
                    let _ = gesture.set_state(gtk::EventSequenceState::Denied);
                    return;
                };

                let target =
                    main_bar_target_is_interactive(&window, &main_bar, start_x, start_y);
                candidate.set(target == Some(false));
                started.set(false);
                origin.set((start_x, start_y));
                *device_slot.borrow_mut() = gesture.device();
                timestamp_slot.set(
                    gesture
                        .last_event(None)
                        .map(|event| event.time())
                        .unwrap_or(gtk::gdk::CURRENT_TIME),
                );

                if debug {
                    eprintln!(
                        "[MAINBAR_GESTURE] drag_begin target={target:?}; waiting for pointer movement"
                    );
                }
            });
        }

        {
            let candidate = std::rc::Rc::clone(&drag_candidate);
            let started = std::rc::Rc::clone(&drag_started);
            let origin = std::rc::Rc::clone(&drag_origin);
            let device_slot = std::rc::Rc::clone(&drag_device);
            let timestamp_slot = std::rc::Rc::clone(&drag_timestamp);
            let window_for_update = window.downgrade();
            let root_for_update = self.root.downgrade();

            drag.connect_drag_update(move |gesture, offset_x, offset_y| {
                const DRAG_THRESHOLD: f64 = 8.0;
                if !candidate.get() || started.get() || offset_x.hypot(offset_y) < DRAG_THRESHOLD {
                    return;
                }

                let Some(window) = window_for_update.upgrade() else {
                    candidate.set(false);
                    return;
                };
                if root_for_update.upgrade().is_none() {
                    candidate.set(false);
                    return;
                }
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

                let (start_x, start_y) = origin.get();
                let timestamp = timestamp_slot.get();
                toplevel.begin_move(
                    &device,
                    gtk::gdk::BUTTON_PRIMARY as i32,
                    start_x,
                    start_y,
                    timestamp,
                );
                started.set(true);

                if debug {
                    eprintln!(
                        "[MAINBAR_GESTURE] move_started offset=({offset_x:.1}, {offset_y:.1})"
                    );
                }
            });
        }

        let reset_drag = {
            let candidate = std::rc::Rc::clone(&drag_candidate);
            let started = std::rc::Rc::clone(&drag_started);
            let device_slot = std::rc::Rc::clone(&drag_device);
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

        // Grouping lets both recognizers observe a background press. The click
        // gesture handles double-click; the drag gesture acts only past 8 px.
        click.group_with(&drag);
        window.add_controller(click);
        window.add_controller(drag);
    }

    pub fn set_remaining_mode(&self, show_remaining: bool) {
        self.info.set_remaining_mode(show_remaining);
    }

    pub fn remaining_mode(&self) -> bool {
        self.info.remaining_mode()
    }

    pub fn update(&self, snapshot: &PlaybackSnapshot) {
        self.controls.update(snapshot);
        self.info.update(snapshot);
    }

    pub fn set_track_info(&self, title: &str, artist_album: &str, artwork_path: Option<&Path>) {
        self.info.set_metadata(title, artist_album);
        let thumbnail = artwork_path.and_then(create_artwork_thumbnail);
        self.artwork.set_artwork(artwork_path, thumbnail.as_deref());
    }

    /// Clear SearchEntry focus after a TrackList model refresh destroys a focused row widget.
    pub fn clear_search_focus(&self, window: &adw::ApplicationWindow) {
        let focus_is_search_entry = gtk::prelude::GtkWindowExt::focus(window)
            .map(|focused| widget_is_inside_search_entry(&focused))
            .unwrap_or(false);

        if focus_is_search_entry {
            gtk::prelude::GtkWindowExt::set_focus(window, None::<&gtk::Widget>);
        }
    }

    /// Clear SearchEntry focus only when queue UI changes moved focus there,
    /// preserving SearchEntry focus that existed before the update.
    pub fn clear_search_focus_after_queue_refresh(
        &self,
        window: &adw::ApplicationWindow,
        focus_before_refresh: Option<&gtk::Widget>,
    ) {
        let focus_was_search_entry = focus_before_refresh
            .map(widget_is_inside_search_entry)
            .unwrap_or(false);
        let focus_is_search_entry = gtk::prelude::GtkWindowExt::focus(window)
            .map(|focused| widget_is_inside_search_entry(&focused))
            .unwrap_or(false);

        if focus_is_search_entry && !focus_was_search_entry {
            gtk::prelude::GtkWindowExt::set_focus(window, None::<&gtk::Widget>);
        }
    }

    pub fn clear_track_info(&self) {
        self.info.set_metadata("", "");
        self.artwork.set_artwork(None, None);
    }
}

fn widget_is_inside_search_entry(widget: &gtk::Widget) -> bool {
    let mut current = widget.clone();
    loop {
        if current.is::<gtk::SearchEntry>() {
            return true;
        }
        let Some(parent) = current.parent() else {
            return false;
        };
        current = parent;
    }
}

fn main_bar_target_is_interactive(
    window: &adw::ApplicationWindow,
    main_bar: &gtk::Box,
    x: f64,
    y: f64,
) -> Option<bool> {
    let mut target = window.pick(x, y, gtk::PickFlags::DEFAULT)?;
    let main_bar_widget: gtk::Widget = main_bar.clone().upcast();
    let mut interactive = false;

    loop {
        if target.is::<gtk::Button>()
            || target.is::<gtk::SearchEntry>()
            || target.is::<gtk::ProgressBar>()
            || target.is::<gtk::Picture>()
            || target.has_css_class("quiet-player-clickable-timecode")
            || target.has_css_class("quiet-player-info-title-clickable")
        {
            interactive = true;
        }

        if target == main_bar_widget {
            return Some(interactive);
        }

        target = target.parent()?;
    }
}
