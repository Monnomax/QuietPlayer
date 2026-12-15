use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::gio;
use adw::gio::prelude::*;
use adw::gtk;
use adw::prelude::*;

#[derive(Clone)]
pub struct ArtBox {
    root: gtk::Box,
    picture: gtk::Picture,
    original_path: Rc<RefCell<Option<PathBuf>>>,
}

impl ArtBox {
    pub fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.set_size_request(50, 50);
        root.set_hexpand(false);
        root.set_vexpand(false);
        root.set_margin_start(0);
        root.set_margin_end(0);
        root.set_margin_top(5);
        root.set_margin_bottom(5);
        root.set_overflow(gtk::Overflow::Hidden);
        root.add_css_class("quiet-player-art-box");

        let picture = gtk::Picture::new();
        picture.set_size_request(50, 50);
        picture.set_hexpand(false);
        picture.set_vexpand(false);
        picture.set_can_shrink(true);
        picture.set_content_fit(gtk::ContentFit::Cover);
        picture.set_cursor_from_name(Some("pointer"));
        crate::tooltips::set_tooltip_text(&picture, Some("Відкрити оригінальну обкладинку"));
        root.append(&picture);

        let original_path: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(None));
        let click = gtk::GestureClick::new();
        click.set_button(gtk::gdk::BUTTON_PRIMARY);
        let path_for_click = Rc::clone(&original_path);
        click.connect_released(move |_, _, _, _| {
            let Some(path) = path_for_click.borrow().clone() else {
                return;
            };
            let uri = gio::File::for_path(&path).uri();
            if let Err(error) =
                gio::AppInfo::launch_default_for_uri(uri.as_str(), None::<&gio::AppLaunchContext>)
            {
                eprintln!("Quiet Player: could not open album artwork: {error}");
            }
        });
        picture.add_controller(click);

        Self {
            root,
            picture,
            original_path,
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn set_artwork(&self, original: Option<&Path>, thumbnail: Option<&Path>) {
        if let (Some(original), Some(thumbnail)) = (original, thumbnail) {
            self.picture.set_filename(Some(thumbnail));
            *self.original_path.borrow_mut() = Some(original.to_path_buf());
        } else {
            self.picture.set_filename(None::<&Path>);
            *self.original_path.borrow_mut() = None;
        }
    }
}
