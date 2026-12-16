mod column_header;
mod columns;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::glib;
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
    current_track_path: Rc<RefCell<Option<PathBuf>>>,
    visible_columns: Rc<RefCell<Vec<String>>>,
    column_widths: Rc<RefCell<HashMap<String, i32>>>,
    header: ColumnHeader,
    header_scroll: gtk::ScrolledWindow,
    auto_column_width_enabled: Rc<Cell<bool>>,
    sort_state: Rc<RefCell<Option<(String, bool)>>>,
    order_revision: Rc<Cell<u64>>,
    on_track_activated: Rc<dyn Fn(PathBuf)>,
}

impl TrackList {
    pub fn new<F>(
        on_track_activated: F,
        initial_sort_state: Option<(String, bool)>,
        initial_auto_column_width: bool,
    ) -> Self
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
        let current_track_path = Rc::new(RefCell::new(None::<PathBuf>));
        let visible_columns = Rc::new(RefCell::new(load_visible_columns()));
        let column_widths = Rc::new(RefCell::new(columns::load_column_widths()));
        let auto_column_width_enabled = Rc::new(Cell::new(initial_auto_column_width));
        let initial_sort_state = initial_sort_state.filter(|(id, _)| {
            columns::COLUMNS
                .iter()
                .any(|column| column.id == id.as_str())
        });
        let sort_state = Rc::new(RefCell::new(initial_sort_state));
        let order_revision = Rc::new(Cell::new(0_u64));

        // A shared horizontal adjustment keeps the header aligned with the rows
        // when users enable more columns than fit in the window.
        let horizontal_adjustment = gtk::Adjustment::new(0.0, 0.0, 0.0, 1.0, 24.0, 0.0);

        let header_grid_slot: Rc<RefCell<Option<glib::WeakRef<gtk::Grid>>>> =
            Rc::new(RefCell::new(None));
        let header_scroll_slot: Rc<RefCell<Option<glib::WeakRef<gtk::ScrolledWindow>>>> =
            Rc::new(RefCell::new(None));

        let list_box_for_refresh = list_box.downgrade();
        let tracks_for_refresh = Rc::clone(&tracks);
        let columns_for_refresh = Rc::clone(&visible_columns);
        let widths_for_refresh = Rc::clone(&column_widths);
        let activate_for_refresh = Rc::clone(&on_track_activated);
        let current_track_for_refresh = Rc::clone(&current_track_path);
        let header_grid_for_refresh = Rc::clone(&header_grid_slot);
        let header_scroll_for_refresh = Rc::clone(&header_scroll_slot);
        let auto_width_for_refresh = Rc::clone(&auto_column_width_enabled);
        let on_columns_changed: Rc<dyn Fn()> = Rc::new(move || {
            let Some(list_box) = list_box_for_refresh.upgrade() else {
                return;
            };
            let current_columns = columns_for_refresh.borrow().clone();
            if auto_width_for_refresh.get() {
                let header_grid = header_grid_for_refresh
                    .borrow()
                    .as_ref()
                    .and_then(|weak| weak.upgrade());
                let header_scroll = header_scroll_for_refresh
                    .borrow()
                    .as_ref()
                    .and_then(|weak| weak.upgrade());
                if let (Some(header_grid), Some(header_scroll)) = (header_grid, header_scroll) {
                    apply_equal_column_widths(
                        header_scroll.width(),
                        &current_columns,
                        &widths_for_refresh,
                        &header_grid,
                        &list_box,
                    );
                }
            }
            let current_tracks = tracks_for_refresh.borrow().clone();
            let current_widths = widths_for_refresh.borrow().clone();
            let current_track_path = current_track_for_refresh.borrow().clone();
            render_track_rows(
                &list_box,
                &current_tracks,
                &current_columns,
                &current_widths,
                &activate_for_refresh,
                current_track_path.as_deref(),
            );
        });

        let list_box_for_width = list_box.downgrade();
        let columns_for_width = Rc::clone(&visible_columns);
        let on_column_width_changed: Rc<dyn Fn(&str, i32)> = Rc::new(move |column_id, width| {
            let index = columns_for_width
                .borrow()
                .iter()
                .position(|id| id.as_str() == column_id);
            let Some(index) = index else {
                return;
            };
            if let Some(list_box) = list_box_for_width.upgrade() {
                update_rendered_column_width(&list_box, index, width);
            }
        });

        let tracks_for_sort = Rc::clone(&tracks);
        let sort_state_for_sort = Rc::clone(&sort_state);
        let columns_for_sort = Rc::clone(&visible_columns);
        let widths_for_sort = Rc::clone(&column_widths);
        let list_box_for_sort = list_box.downgrade();
        let activate_for_sort = Rc::clone(&on_track_activated);
        let current_track_for_sort = Rc::clone(&current_track_path);
        let order_revision_for_sort = Rc::clone(&order_revision);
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
            order_revision_for_sort.set(order_revision_for_sort.get().wrapping_add(1));

            if let Some(list_box) = list_box_for_sort.upgrade() {
                let current_columns = columns_for_sort.borrow().clone();
                let current_widths = widths_for_sort.borrow().clone();
                let current_track_path = current_track_for_sort.borrow().clone();
                render_track_rows(
                    &list_box,
                    &tracks_snapshot,
                    &current_columns,
                    &current_widths,
                    &activate_for_sort,
                    current_track_path.as_deref(),
                );
            }
        });

        let header = ColumnHeader::new(
            Rc::clone(&visible_columns),
            Rc::clone(&sort_state),
            Rc::clone(&column_widths),
            Rc::clone(&auto_column_width_enabled),
            on_columns_changed,
            on_column_width_changed,
            on_sort_changed,
        );
        *header_grid_slot.borrow_mut() = Some(header.grid().downgrade());
        let header_scroll = gtk::ScrolledWindow::new();
        header_scroll.set_hexpand(true);
        header_scroll.set_vexpand(false);
        header_scroll.set_policy(gtk::PolicyType::External, gtk::PolicyType::Never);
        header_scroll.set_hadjustment(Some(&horizontal_adjustment));
        header_scroll.set_child(Some(header.widget()));
        *header_scroll_slot.borrow_mut() = Some(header_scroll.downgrade());

        let header_grid_for_viewport = header.grid().downgrade();
        let list_box_for_viewport = list_box.downgrade();
        let columns_for_viewport = Rc::clone(&visible_columns);
        let widths_for_viewport = Rc::clone(&column_widths);
        let auto_width_for_viewport = Rc::clone(&auto_column_width_enabled);
        let previous_viewport_width = Rc::new(Cell::new(-1));
        let previous_viewport_width_for_tick = Rc::clone(&previous_viewport_width);
        header_scroll.add_tick_callback(move |scroll, _frame_clock| {
            if !auto_width_for_viewport.get() {
                return glib::ControlFlow::Continue;
            }
            let viewport_width = scroll.width();
            if viewport_width <= 0
                || previous_viewport_width_for_tick.replace(viewport_width) == viewport_width
            {
                return glib::ControlFlow::Continue;
            }
            if let (Some(list_box), Some(header_grid)) = (
                list_box_for_viewport.upgrade(),
                header_grid_for_viewport.upgrade(),
            ) {
                let current_columns = columns_for_viewport.borrow().clone();
                apply_equal_column_widths(
                    viewport_width,
                    &current_columns,
                    &widths_for_viewport,
                    &header_grid,
                    &list_box,
                );
            }
            glib::ControlFlow::Continue
        });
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
            current_track_path,
            visible_columns,
            column_widths,
            header,
            header_scroll,
            auto_column_width_enabled,
            sort_state,
            order_revision,
            on_track_activated,
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn auto_column_width_enabled(&self) -> bool {
        self.auto_column_width_enabled.get()
    }

    pub fn set_auto_column_width_enabled(&self, enabled: bool) {
        self.auto_column_width_enabled.set(enabled);
        self.header.set_auto_width_enabled(enabled);

        if enabled {
            let visible = self.visible_columns.borrow().clone();
            apply_equal_column_widths(
                self.header_scroll.width(),
                &visible,
                &self.column_widths,
                self.header.grid(),
                &self.list_box,
            );
        } else {
            // Manual widths remain in the persistent file; automatic widths
            // are temporary runtime overrides only.
            *self.column_widths.borrow_mut() = columns::load_column_widths();
            self.apply_current_column_widths();
        }
    }

    fn apply_current_column_widths(&self) {
        let visible = self.visible_columns.borrow().clone();
        let widths = self.column_widths.borrow().clone();
        self.header.apply_widths(&visible, &widths);
        for (index, column) in columns::visible_specs(&visible).into_iter().enumerate() {
            update_rendered_column_width(
                &self.list_box,
                index,
                columns::column_width(column, &widths),
            );
        }
    }

    pub fn sort_state(&self) -> Option<(String, bool)> {
        self.sort_state.borrow().clone()
    }

    /// Revision of the currently displayed playback order.
    pub fn order_revision(&self) -> u64 {
        self.order_revision.get()
    }

    /// Return tracks in exactly the order currently displayed by the table.
    pub fn ordered_paths(&self) -> Vec<PathBuf> {
        self.tracks
            .borrow()
            .iter()
            .map(|track| track.path.clone())
            .collect()
    }

    pub fn set_scanning(&self) {
        self.order_revision
            .set(self.order_revision.get().wrapping_add(1));
        self.tracks.borrow_mut().clear();
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }
        self.empty_hint.set_text("Сканування фонотеки…");
        self.empty_hint.set_visible(true);
    }

    pub fn set_current_track(&self, path: Option<&Path>) {
        let path = path.map(Path::to_path_buf);
        let mut current_track_path = self.current_track_path.borrow_mut();
        if *current_track_path == path {
            return;
        }
        *current_track_path = path.clone();
        drop(current_track_path);

        for (index, track) in self.tracks.borrow().iter().enumerate() {
            let Some(row) = self.list_box.row_at_index(index as i32) else {
                continue;
            };
            if path.as_deref() == Some(track.path.as_path()) {
                row.add_css_class("quiet-player-track-row-playing");
            } else {
                row.remove_css_class("quiet-player-track-row-playing");
            }
        }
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
        self.order_revision
            .set(self.order_revision.get().wrapping_add(1));
        let visible_columns = self.visible_columns.borrow().clone();
        let column_widths = self.column_widths.borrow().clone();
        let current_track_path = self.current_track_path.borrow().clone();
        render_track_rows(
            &self.list_box,
            &sorted_tracks,
            &visible_columns,
            &column_widths,
            &self.on_track_activated,
            current_track_path.as_deref(),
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

fn apply_header_grid_widths(
    header_grid: &gtk::Grid,
    visible_columns: &[String],
    widths: &HashMap<String, i32>,
) {
    for (index, column) in columns::visible_specs(visible_columns)
        .into_iter()
        .enumerate()
    {
        let width = columns::column_width(column, widths);
        let Some(cell) = header_grid.child_at(index as i32, 0) else {
            continue;
        };
        cell.set_size_request(width, 40);

        if let Ok(overlay) = cell.downcast::<gtk::Overlay>() {
            if let Some(content) = overlay.child() {
                let mut child = content.first_child();
                while let Some(widget) = child {
                    child = widget.next_sibling();
                    if let Ok(label) = widget.downcast::<gtk::Label>() {
                        label.set_max_width_chars((width / 8).max(1));
                    }
                }
            }
        }
    }
}

fn apply_equal_column_widths(
    viewport_width: i32,
    visible_columns: &[String],
    column_widths: &Rc<RefCell<HashMap<String, i32>>>,
    header_grid: &gtk::Grid,
    list_box: &gtk::ListBox,
) {
    let count = visible_columns.len() as i32;
    if count == 0 || viewport_width <= 0 {
        return;
    }

    // Match the header grid's 18 px side margins and 18 px inter-column gaps.
    const HORIZONTAL_MARGINS: i32 = 36;
    const COLUMN_SPACING: i32 = 18;
    let gaps = COLUMN_SPACING * count.saturating_sub(1);
    let available = (viewport_width - HORIZONTAL_MARGINS - gaps).max(0);
    let equal_width = (available / count).max(columns::MIN_COLUMN_WIDTH);

    {
        let mut widths = column_widths.borrow_mut();
        for id in visible_columns {
            widths.insert(id.clone(), equal_width);
        }
    }

    let widths = column_widths.borrow().clone();
    apply_header_grid_widths(header_grid, visible_columns, &widths);
    for (index, column) in columns::visible_specs(visible_columns)
        .into_iter()
        .enumerate()
    {
        update_rendered_column_width(list_box, index, columns::column_width(column, &widths));
    }
}

fn update_rendered_column_width(list_box: &gtk::ListBox, column_index: usize, width: i32) {
    let mut current = list_box.first_child();
    while let Some(widget) = current {
        current = widget.next_sibling();

        let Ok(row) = widget.downcast::<gtk::ListBoxRow>() else {
            continue;
        };
        let Some(row_child) = row.child() else {
            continue;
        };
        let Ok(grid) = row_child.downcast::<gtk::Grid>() else {
            continue;
        };
        let Some(cell) = grid.child_at(column_index as i32, 0) else {
            continue;
        };
        let Ok(label) = cell.downcast::<gtk::Label>() else {
            continue;
        };

        label.set_size_request(width, 30);
        label.set_max_width_chars((width / 8).max(1));
    }
}

fn render_track_rows(
    list_box: &gtk::ListBox,
    tracks: &[TrackInfo],
    visible_columns: &[String],
    column_widths: &HashMap<String, i32>,
    on_track_activated: &Rc<dyn Fn(PathBuf)>,
    current_track_path: Option<&Path>,
) {
    while let Some(child) = list_box.first_child() {
        list_box.remove(&child);
    }

    for (index, track) in tracks.iter().enumerate() {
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
        row.add_css_class(if index % 2 == 0 {
            "quiet-player-track-row-odd"
        } else {
            "quiet-player-track-row-even"
        });
        if current_track_path == Some(track.path.as_path()) {
            row.add_css_class("quiet-player-track-row-playing");
        }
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
            label.set_hexpand(false);
            label.set_single_line_mode(true);
            label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let column_width = columns::column_width(column, column_widths);
            label.set_max_width_chars((column_width / 8).max(1));
            label.set_overflow(gtk::Overflow::Hidden);
            label.set_size_request(column_width, 30);
            crate::tooltips::set_tooltip_text(&label, Some(&value));
            grid.attach(&label, index as i32, 0, 1, 1);
        }

        row.set_child(Some(&grid));
        list_box.append(&row);
    }
}
