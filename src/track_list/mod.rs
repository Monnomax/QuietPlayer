mod column_header;
mod columns;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;

use crate::media::library::TrackInfo;
use column_header::ColumnHeader;
use columns::{column_value, load_visible_columns, visible_specs};

#[derive(Clone)]
pub struct TrackList {
    root: gtk::Box,
    list_box: gtk::ListBox,
    empty_hint: gtk::Label,
    tracks: Rc<RefCell<Vec<TrackInfo>>>,
    visible_columns: Rc<RefCell<Vec<String>>>,
    sort_state: Rc<RefCell<Option<(String, bool)>>>,
    on_track_activated: Rc<dyn Fn(PathBuf)>,
}

impl TrackList {
    pub fn new<F>(on_track_activated: F, initial_sort_state: Option<(String, bool)>) -> Self
    where
        F: Fn(PathBuf) + 'static,
    {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(true);

        let list_box = gtk::ListBox::new();
        list_box.set_hexpand(true);
        list_box.set_vexpand(true);
        list_box.set_selection_mode(gtk::SelectionMode::Single);
        list_box.set_activate_on_single_click(false);
        list_box.add_css_class("quiet-player-track-list");

        let on_track_activated: Rc<dyn Fn(PathBuf)> = Rc::new(on_track_activated);
        let tracks = Rc::new(RefCell::new(Vec::<TrackInfo>::new()));
        let visible_columns = Rc::new(RefCell::new(load_visible_columns()));
        let initial_sort_state = initial_sort_state.filter(|(id, _)| {
            columns::COLUMNS
                .iter()
                .any(|column| column.id == id.as_str())
        });
        let sort_state = Rc::new(RefCell::new(initial_sort_state));

        // A shared horizontal adjustment keeps the header aligned with the rows
        // when users enable more columns than fit in the window.
        let horizontal_adjustment = gtk::Adjustment::new(0.0, 0.0, 0.0, 1.0, 24.0, 0.0);

        let list_box_for_refresh = list_box.downgrade();
        let tracks_for_refresh = Rc::clone(&tracks);
        let columns_for_refresh = Rc::clone(&visible_columns);
        let activate_for_refresh = Rc::clone(&on_track_activated);
        let on_columns_changed: Rc<dyn Fn()> = Rc::new(move || {
            if let Some(list_box) = list_box_for_refresh.upgrade() {
                let current_tracks = tracks_for_refresh.borrow().clone();
                let current_columns = columns_for_refresh.borrow().clone();
                render_track_rows(
                    &list_box,
                    &current_tracks,
                    &current_columns,
                    &activate_for_refresh,
                );
            }
        });

        let tracks_for_sort = Rc::clone(&tracks);
        let sort_state_for_sort = Rc::clone(&sort_state);
        let columns_for_sort = Rc::clone(&visible_columns);
        let list_box_for_sort = list_box.downgrade();
        let activate_for_sort = Rc::clone(&on_track_activated);
        let on_sort_changed: Rc<dyn Fn()> = Rc::new(move || {
            let Some((sort_column, ascending)) = sort_state_for_sort.borrow().clone() else {
                return;
            };

            let mut current_tracks = tracks_for_sort.borrow_mut();
            current_tracks.sort_by(|left, right| {
                let ordering = columns::compare_tracks(left, right, &sort_column);
                if ascending {
                    ordering
                } else {
                    ordering.reverse()
                }
            });
            let tracks_snapshot = current_tracks.clone();
            drop(current_tracks);

            if let Some(list_box) = list_box_for_sort.upgrade() {
                let current_columns = columns_for_sort.borrow().clone();
                render_track_rows(
                    &list_box,
                    &tracks_snapshot,
                    &current_columns,
                    &activate_for_sort,
                );
            }
        });

        let header = ColumnHeader::new(
            Rc::clone(&visible_columns),
            Rc::clone(&sort_state),
            on_columns_changed,
            on_sort_changed,
        );
        let header_scroll = gtk::ScrolledWindow::new();
        header_scroll.set_hexpand(true);
        header_scroll.set_vexpand(false);
        header_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Never);
        header_scroll.set_hadjustment(Some(&horizontal_adjustment));
        header_scroll.set_child(Some(header.widget()));
        root.append(&header_scroll);

        let separator = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        separator.set_size_request(-1, 1);
        separator.set_hexpand(true);
        separator.add_css_class("quiet-player-panel-separator");
        root.append(&separator);

        let scrolled = gtk::ScrolledWindow::new();
        scrolled.set_hexpand(true);
        scrolled.set_vexpand(true);
        scrolled.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        scrolled.set_hadjustment(Some(&horizontal_adjustment));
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
            tracks,
            visible_columns,
            sort_state,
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

    pub fn sort_state(&self) -> Option<(String, bool)> {
        self.sort_state.borrow().clone()
    }

    pub fn set_scanning(&self) {
        self.tracks.borrow_mut().clear();
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }
        self.empty_hint.set_text("Сканування фонотеки…");
        self.empty_hint.set_visible(true);
    }

    pub fn set_tracks(&self, tracks: &[TrackInfo]) {
        let mut sorted_tracks = tracks.to_vec();
        if let Some((sort_column, ascending)) = self.sort_state.borrow().clone() {
            sorted_tracks.sort_by(|left, right| {
                let ordering = columns::compare_tracks(left, right, &sort_column);
                if ascending {
                    ordering
                } else {
                    ordering.reverse()
                }
            });
        }

        *self.tracks.borrow_mut() = sorted_tracks.clone();
        let visible_columns = self.visible_columns.borrow().clone();
        render_track_rows(
            &self.list_box,
            &sorted_tracks,
            &visible_columns,
            &self.on_track_activated,
        );

        if sorted_tracks.is_empty() {
            self.empty_hint
                .set_text("У доданих теках не знайдено аудіофайлів");
            self.empty_hint.set_visible(true);
        } else {
            self.empty_hint.set_visible(false);
        }
    }
}

fn render_track_rows(
    list_box: &gtk::ListBox,
    tracks: &[TrackInfo],
    visible_columns: &[String],
    on_track_activated: &Rc<dyn Fn(PathBuf)>,
) {
    while let Some(child) = list_box.first_child() {
        list_box.remove(&child);
    }

    for track in tracks {
        let row = gtk::ListBoxRow::new();
        row.set_activatable(false);
        let row_for_click = row.downgrade();
        let list_box_for_click = list_box.downgrade();
        let row_path = track.path.clone();
        let activate_track = Rc::clone(on_track_activated);

        let click = gtk::GestureClick::new();
        click.set_button(gtk::gdk::BUTTON_PRIMARY);
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        click.connect_pressed(move |gesture, press_count, _x, _y| {
            let _ = gesture.set_state(gtk::EventSequenceState::Claimed);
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
        crate::tooltips::set_tooltip_text(&row, Some(file_path.as_ref()));

        let grid = gtk::Grid::new();
        grid.set_hexpand(true);
        grid.set_vexpand(false);
        grid.set_column_spacing(18);
        grid.set_margin_start(18);
        grid.set_margin_end(18);
        grid.set_size_request(-1, 30);

        for (index, column) in visible_specs(visible_columns).into_iter().enumerate() {
            let value = column_value(track, column.id);
            let label = gtk::Label::new(Some(&value));
            // Make the label fill its grid cell, while keeping the cell width
            // bounded by the column specification. Long text is ellipsized.
            label.set_halign(gtk::Align::Fill);
            label.set_valign(gtk::Align::Center);
            label.set_xalign(if column.right_align { 1.0 } else { 0.0 });
            label.set_hexpand(index == 0);
            label.set_single_line_mode(true);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            label.set_max_width_chars((column.width / 8).max(1));
            label.set_overflow(gtk::Overflow::Hidden);
            label.set_size_request(column.width, 30);
            crate::tooltips::set_tooltip_text(&label, Some(&value));
            grid.attach(&label, index as i32, 0, 1, 1);
        }

        row.set_child(Some(&grid));
        list_box.append(&row);
    }
}
