use super::*;

pub(super) fn create_info_grid() -> (gtk::ScrolledWindow, gtk::Grid) {
    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_hexpand(true);
    scrolled.set_vexpand(true);
    scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let grid = gtk::Grid::new();
    grid.set_hexpand(true);
    grid.set_column_spacing(10);
    grid.set_row_spacing(10);
    grid.add_css_class("quiet-player-track-info-grid");
    scrolled.set_child(Some(&grid));
    (scrolled, grid)
}

pub(super) fn create_number_entry(value: Option<u32>) -> gtk::Entry {
    let entry = gtk::Entry::new();
    if let Some(value) = value {
        entry.set_text(&value.to_string());
    }
    entry.set_editable(true);
    entry.set_hexpand(false);
    entry.set_halign(gtk::Align::Start);
    entry.set_valign(gtk::Align::Center);
    entry.set_size_request(40, 34);
    entry.set_width_chars(2);
    entry.set_max_width_chars(2);
    gtk::prelude::EntryExt::set_alignment(&entry, 0.5);
    entry.add_css_class("quiet-player-track-info-value-entry");
    entry.add_css_class("quiet-player-track-info-number-entry");
    entry
}

pub(super) fn replace_track_info_page(container: &gtk::Box, content: gtk::ScrolledWindow) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
    content.add_css_class("quiet-player-track-info-page");
    container.append(&content);
}

pub(super) fn replace_track_info_box(container: &gtk::Box, content: gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
    content.add_css_class("quiet-player-track-info-cover-content");
    container.append(&content);
}

pub(super) fn show_cover_error(window: &adw::Window, message: &str) {
    let dialog = gtk::MessageDialog::new(
        Some(window),
        gtk::DialogFlags::MODAL,
        gtk::MessageType::Error,
        gtk::ButtonsType::Close,
        message,
    );
    dialog.connect_response(|dialog, _| dialog.close());
    dialog.present();
}

pub(super) fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["Б", "КіБ", "МіБ", "ГіБ", "ТіБ", "ПіБ"];
    if bytes < 1_024 {
        return format!("{bytes} {}", UNITS[0]);
    }

    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1_024.0 && unit + 1 < UNITS.len() {
        value /= 1_024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit]).replace('.', ",")
}
