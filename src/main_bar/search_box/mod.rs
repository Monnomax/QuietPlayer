use adw::gtk;
use adw::prelude::*;

#[derive(Clone)]
pub struct SearchBox {
    root: gtk::Box,
}

impl SearchBox {
    pub fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.set_size_request(330, 60);
        root.set_hexpand(false);
        root.set_vexpand(false);

        let entry = gtk::SearchEntry::new();
        entry.add_css_class("quiet-player-search-entry");
        entry.set_focus_on_click(true);
        entry.set_placeholder_text(Some("Пошук"));
        entry.set_size_request(260, -1);
        entry.set_halign(gtk::Align::Center);
        entry.set_valign(gtk::Align::Center);
        root.append(&entry);

        Self { root }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }
}
