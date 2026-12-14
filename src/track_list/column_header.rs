use adw::gtk;
use adw::prelude::*;

#[derive(Clone)]
pub struct ColumnHeader {
    root: gtk::Grid,
}

impl ColumnHeader {
    pub fn new() -> Self {
        let root = gtk::Grid::new();
        root.set_hexpand(true);
        root.set_vexpand(false);
        root.set_size_request(-1, 40);
        root.set_column_spacing(18);
        root.set_margin_start(18);
        root.set_margin_end(18);
        root.set_column_homogeneous(false);
        root.add_css_class("quiet-player-column-header");

        let title = column_label("Назва", 340, true);
        let artist = column_label("Виконавець", 220, true);
        let album = column_label("Альбом", 200, true);
        let duration = column_label("Тривалість", 100, false);
        duration.set_xalign(1.0);
        duration.set_halign(gtk::Align::End);

        root.attach(&title, 0, 0, 1, 1);
        root.attach(&artist, 1, 0, 1, 1);
        root.attach(&album, 2, 0, 1, 1);
        root.attach(&duration, 3, 0, 1, 1);

        Self { root }
    }

    pub fn widget(&self) -> &gtk::Grid {
        &self.root
    }
}

fn column_label(text: &str, minimum_width: i32, expand: bool) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_halign(gtk::Align::Fill);
    label.set_valign(gtk::Align::Center);
    label.set_xalign(0.0);
    label.set_hexpand(expand);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_size_request(minimum_width, 40);
    label
}
