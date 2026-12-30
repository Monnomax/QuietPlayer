use super::*;

pub(super) fn install_track_info_close_guard(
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
pub(super) fn window_top_bar_interaction_target(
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
