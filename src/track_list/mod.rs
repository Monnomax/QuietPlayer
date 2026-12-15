mod column_header;

use std::path::PathBuf;
use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;

use crate::media::library::TrackInfo;
use column_header::ColumnHeader;

#[derive(Clone)]
pub struct TrackList {
    root: gtk::Box,
    list_box: gtk::ListBox,
    empty_hint: gtk::Label,
    on_track_activated: Rc<dyn Fn(PathBuf)>,
}

impl TrackList {
    pub fn new<F>(on_track_activated: F) -> Self
    where
        F: Fn(PathBuf) + 'static,
    {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(true);

        let header = ColumnHeader::new();
        root.append(header.widget());

        let separator = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        separator.set_size_request(-1, 1);
        separator.set_hexpand(true);
        separator.add_css_class("quiet-player-panel-separator");
        root.append(&separator);

        let list_box = gtk::ListBox::new();
        list_box.set_hexpand(true);
        list_box.set_vexpand(true);
        list_box.set_selection_mode(gtk::SelectionMode::Single);
        // With single-click activation disabled, GTK emits row-activated on double-click.
        list_box.set_activate_on_single_click(false);
        list_box.add_css_class("quiet-player-track-list");

        let on_track_activated = Rc::new(on_track_activated);

        let scrolled = gtk::ScrolledWindow::new();
        scrolled.set_hexpand(true);
        scrolled.set_vexpand(true);
        scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        scrolled.set_child(Some(&list_box));

        let body = gtk::Overlay::new();
        body.set_hexpand(true);
        body.set_vexpand(true);
        body.set_child(Some(&scrolled));

        let empty_hint = gtk::Label::new(Some("Сканування фонотеки…"));
        empty_hint.set_halign(gtk::Align::Center);
        empty_hint.set_valign(gtk::Align::Center);
        empty_hint.set_can_target(false);
        empty_hint.add_css_class("quiet-player-empty-hint");
        body.add_overlay(&empty_hint);

        root.append(&body);

        Self {
            root,
            list_box,
            empty_hint,
            on_track_activated,
        }
    }

    pub fn install_css() {
        let provider = gtk::CssProvider::new();
        provider.load_from_data(
            r#".quiet-player-column-header label {
    color: rgba(160, 160, 160, 1);
    font-size: 0.85em;
    font-weight: 600;
}
.quiet-player-track-list {
    background-color: transparent;
}
.quiet-player-track-row {
    min-height: 30px;
    border-bottom: 1px solid rgba(174, 168, 176, 0.12);
}
.quiet-player-track-row:hover {
    background-color: rgba(174, 168, 176, 0.08);
}
.quiet-player-empty-hint {
    color: rgba(133, 133, 141, 1);
    font-size: 0.95em;
}"#,
        );

        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        } else {
            eprintln!(
                "Quiet Player: could not load TrackList CSS because no display is available."
            );
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn set_scanning(&self) {
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }
        self.empty_hint.set_text("Сканування фонотеки…");
        self.empty_hint.set_visible(true);
    }

    pub fn set_tracks(&self, tracks: &[TrackInfo]) {
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }

        if tracks.is_empty() {
            self.empty_hint
                .set_text("У доданих теках не знайдено аудіофайлів");
            self.empty_hint.set_visible(true);
            return;
        }

        self.empty_hint.set_visible(false);

        for track in tracks {
            let row = gtk::ListBoxRow::new();
            // GtkListBox has its own click gesture. Claim the first press here so
            // that its gesture cannot cancel this double-click sequence.
            row.set_activatable(false);
            let row_for_click = row.downgrade();
            let list_box_for_click = self.list_box.downgrade();

            let row_path = track.path.clone();
            let activate_track = Rc::clone(&self.on_track_activated);

            let click = gtk::GestureClick::new();
            click.set_button(gtk::gdk::BUTTON_PRIMARY);
            click.set_propagation_phase(gtk::PropagationPhase::Capture);
            click.connect_pressed(move |gesture, press_count, _x, _y| {
                // Keep the complete click sequence in this controller.
                let _ = gesture.set_state(gtk::EventSequenceState::Claimed);

                // Claiming the gesture bypasses GtkListBox's internal selection handler,
                // so preserve normal single-click selection explicitly.
                if let (Some(row), Some(list_box)) =
                    (row_for_click.upgrade(), list_box_for_click.upgrade())
                {
                    list_box.select_row(Some(&row));
                }

                if press_count == 2 {
                    activate_track(row_path.clone());
                }
            });
            row.add_controller(click);
            row.add_css_class("quiet-player-track-row");
            let file_path = track.path.to_string_lossy();
            row.set_tooltip_text(Some(file_path.as_ref()));

            let grid = gtk::Grid::new();
            grid.set_hexpand(true);
            grid.set_vexpand(false);
            grid.set_column_spacing(18);
            grid.set_margin_start(18);
            grid.set_margin_end(18);
            grid.set_size_request(-1, 30);

            let title = cell_label(&track.title, 340, true, false);
            let artist = cell_label(&track.artist, 220, true, false);
            let album = cell_label(&track.album, 200, true, false);
            let duration = cell_label(&track.duration, 100, false, true);

            grid.attach(&title, 0, 0, 1, 1);
            grid.attach(&artist, 1, 0, 1, 1);
            grid.attach(&album, 2, 0, 1, 1);
            grid.attach(&duration, 3, 0, 1, 1);
            row.set_child(Some(&grid));
            self.list_box.append(&row);
        }
    }
}

fn cell_label(text: &str, minimum_width: i32, expand: bool, right_align: bool) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.set_halign(if right_align {
        gtk::Align::End
    } else {
        gtk::Align::Fill
    });
    label.set_valign(gtk::Align::Center);
    label.set_xalign(if right_align { 1.0 } else { 0.0 });
    label.set_hexpand(expand);
    label.set_single_line_mode(true);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_size_request(minimum_width, 30);
    label
}
