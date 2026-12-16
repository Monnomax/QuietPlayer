use adw::gtk;
use adw::prelude::*;

#[derive(Clone)]
pub struct ToolBar {
    root: gtk::Box,
    panel: gtk::Box,
}

impl ToolBar {
    pub fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(false);
        root.add_css_class("quiet-player-tool-bar");

        // The top separator reuses the exact same CSS class as MainBar's separator.
        let separator = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        separator.set_size_request(-1, 1);
        separator.set_hexpand(true);
        separator.add_css_class("quiet-player-panel-separator");
        root.append(&separator);

        // The toolbar's usable panel area is 40 px high and spans the full window width.
        let panel = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        panel.set_size_request(-1, 40);
        panel.set_hexpand(true);
        panel.set_vexpand(false);
        panel.add_css_class("quiet-player-tool-bar-panel");
        root.append(&panel);

        Self { root, panel }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    /// Returns the horizontal area where toolbar controls can be added.
    pub fn panel(&self) -> &gtk::Box {
        &self.panel
    }
}
