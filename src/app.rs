use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use adw::gio;
use adw::gio::prelude::{ApplicationExtManual, FileExt};
use adw::glib;
use adw::prelude::*;
use adw::{gtk, Application, ApplicationWindow};

use crate::main_bar::MainBar;
use crate::media::artwork::extract_album_art;
use crate::media::metadata::read_track_metadata;
use crate::playback::PlaybackController;

const WINDOW_WIDTH: i32 = 1100;
const WINDOW_HEIGHT: i32 = 260;

pub fn run() -> glib::ExitCode {
    let app = Application::builder()
        .application_id("org.example.QuietPlayer")
        .flags(gio::ApplicationFlags::HANDLES_OPEN)
        .build();

    let controller = Rc::new(PlaybackController::default());
    let main_bar_slot: Rc<RefCell<Option<MainBar>>> = Rc::new(RefCell::new(None));

    app.connect_startup(|_| MainBar::install_css());

    {
        let controller = Rc::clone(&controller);
        let main_bar_slot = Rc::clone(&main_bar_slot);
        app.connect_activate(move |app| {
            show_window(app, Rc::clone(&controller), Rc::clone(&main_bar_slot));
        });
    }

    {
        let controller = Rc::clone(&controller);
        let main_bar_slot = Rc::clone(&main_bar_slot);
        app.connect_open(move |app, files, _hint| {
            show_window(app, Rc::clone(&controller), Rc::clone(&main_bar_slot));

            let Some(file) = files.first() else {
                return;
            };
            let Some(path) = file.path() else {
                eprintln!("Quiet Player: only local audio files are supported.");
                return;
            };

            open_track(&controller, &main_bar_slot, &path);
        });
    }

    app.run()
}

fn open_track(
    controller: &PlaybackController,
    main_bar_slot: &Rc<RefCell<Option<MainBar>>>,
    path: &Path,
) {
    let metadata = read_track_metadata(path);
    let artwork_path = extract_album_art(path);

    match controller.open_track(path) {
        Ok(()) => {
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

fn show_window(
    app: &Application,
    controller: Rc<PlaybackController>,
    main_bar_slot: Rc<RefCell<Option<MainBar>>>,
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

    let main_bar = MainBar::new(Rc::clone(&controller));
    root.append(main_bar.widget());
    *main_bar_slot.borrow_mut() = Some(main_bar.clone());

    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.set_hexpand(true);
    content.set_vexpand(true);
    content.set_can_target(true);
    root.append(&content);

    // Preserve native, Wayland-compatible window dragging in the empty area.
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
    content.add_controller(move_gesture);

    window.set_content(Some(&root));
    window.present();

    // One timer updates ControlBox, InfoBox and progress from the same snapshot.
    let weak_window = window.downgrade();
    let bar_for_timer = main_bar.clone();
    let controller_for_timer = Rc::clone(&controller);
    glib::timeout_add_local(Duration::from_millis(150), move || {
        if weak_window.upgrade().is_none() {
            return glib::ControlFlow::Break;
        }
        let snapshot = controller_for_timer.tick();
        bar_for_timer.update(&snapshot);
        glib::ControlFlow::Continue
    });

    let bar_slot_for_close = Rc::clone(&main_bar_slot);
    window.connect_close_request(move |_| {
        bar_slot_for_close.borrow_mut().take();
        glib::Propagation::Proceed
    });

    // Do not autofocus SearchBox when the window first appears.
    let focus_window = window.clone();
    glib::idle_add_local_once(move || {
        gtk::prelude::GtkWindowExt::set_focus(&focus_window, None::<&gtk::Widget>);
    });
}
