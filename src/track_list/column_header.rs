use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;

use super::columns::{self, COLUMNS, GROUPS};

#[derive(Clone)]
pub struct ColumnHeader {
    root: gtk::Box,
    grid: gtk::Grid,
    auto_width_enabled: Rc<Cell<bool>>,
    resize_handles: Rc<RefCell<Vec<gtk::Widget>>>,
    _popover: gtk::Popover,
}

impl ColumnHeader {
    pub fn new(
        visible_columns: Rc<RefCell<Vec<String>>>,
        sort_state: Rc<RefCell<Option<(String, bool)>>>,
        column_widths: Rc<RefCell<HashMap<String, i32>>>,
        auto_width_enabled: Rc<Cell<bool>>,
        on_columns_changed: Rc<dyn Fn()>,
        on_column_width_changed: Rc<dyn Fn(&str, i32)>,
        on_sort_changed: Rc<dyn Fn()>,
    ) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.set_hexpand(true);
        root.set_vexpand(false);
        root.add_css_class("quiet-player-column-header-row");

        // Keep the actual column grid separate from the popover parent. This
        // keeps the context menu attached while header cells are rebuilt.
        let grid = gtk::Grid::new();
        grid.set_hexpand(true);
        grid.set_vexpand(false);
        grid.set_size_request(-1, 40);
        grid.set_column_spacing(18);
        grid.set_margin_start(18);
        grid.set_margin_end(18);
        grid.set_column_homogeneous(false);
        grid.add_css_class("quiet-player-column-header");
        root.append(&grid);
        let resize_handles = Rc::new(RefCell::new(Vec::<gtk::Widget>::new()));
        rebuild_header(
            &grid,
            &visible_columns.borrow(),
            &visible_columns,
            &sort_state,
            &column_widths,
            &on_columns_changed,
            &on_column_width_changed,
            &on_sort_changed,
            &auto_width_enabled,
            &resize_handles,
        );

        let menu_content = gtk::Box::new(gtk::Orientation::Vertical, 6);
        menu_content.set_margin_top(10);
        menu_content.set_margin_bottom(10);
        menu_content.set_margin_start(12);
        menu_content.set_margin_end(12);

        for group in GROUPS {
            let heading = gtk::Label::new(Some(group));
            heading.set_halign(gtk::Align::Start);
            heading.add_css_class("heading");
            heading.set_margin_top(6);
            menu_content.append(&heading);

            for column in COLUMNS.iter().filter(|column| column.group == *group) {
                let check = gtk::CheckButton::with_label(column.label);
                check.set_halign(gtk::Align::Start);
                check.set_active(
                    visible_columns
                        .borrow()
                        .iter()
                        .any(|id| id.as_str() == column.id),
                );

                let id = column.id.to_owned();
                let visible_columns_for_toggle = Rc::clone(&visible_columns);
                let sort_state_for_toggle = Rc::clone(&sort_state);
                let widths_for_toggle = Rc::clone(&column_widths);
                let auto_width_for_toggle = Rc::clone(&auto_width_enabled);
                let handles_for_toggle = Rc::clone(&resize_handles);
                let on_columns_changed_for_header = Rc::clone(&on_columns_changed);
                let on_column_width_changed_for_header = Rc::clone(&on_column_width_changed);
                let on_columns_changed = Rc::clone(&on_columns_changed);
                let on_sort_changed_for_toggle = Rc::clone(&on_sort_changed);
                let grid_for_toggle = grid.clone();
                check.connect_toggled(move |check| {
                    let mut visible = visible_columns_for_toggle.borrow_mut();
                    let is_selected = visible.iter().any(|existing| existing == &id);

                    if check.is_active() {
                        if !is_selected {
                            visible.push(id.clone());
                        }
                    } else if is_selected {
                        // Keep at least one column visible so the list never becomes
                        // an apparently empty table by accident.
                        if visible.len() == 1 {
                            drop(visible);
                            check.set_active(true);
                            return;
                        }
                        visible.retain(|existing| existing != &id);
                    }

                    columns::sort_visible_columns(&mut visible);
                    if let Err(error) = columns::save_visible_columns(&visible) {
                        eprintln!("Quiet Player: не вдалося зберегти видимі колонки: {error}");
                    }
                    rebuild_header(
                        &grid_for_toggle,
                        &visible,
                        &visible_columns_for_toggle,
                        &sort_state_for_toggle,
                        &widths_for_toggle,
                        &on_columns_changed_for_header,
                        &on_column_width_changed_for_header,
                        &on_sort_changed_for_toggle,
                        &auto_width_for_toggle,
                        &handles_for_toggle,
                    );
                    drop(visible);
                    on_columns_changed();
                });

                menu_content.append(&check);
            }
        }

        let menu_scroll = gtk::ScrolledWindow::new();
        menu_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        menu_scroll.set_min_content_width(360);
        menu_scroll.set_max_content_width(430);
        menu_scroll.set_min_content_height(440);
        menu_scroll.set_max_content_height(560);
        menu_scroll.set_child(Some(&menu_content));

        let popover = gtk::Popover::new();
        popover.set_autohide(true);
        popover.set_has_arrow(true);
        popover.set_position(gtk::PositionType::Bottom);
        popover.set_child(Some(&menu_scroll));
        popover.set_parent(&root);

        let context_click = gtk::GestureClick::new();
        context_click.set_button(gtk::gdk::BUTTON_SECONDARY);
        context_click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let popover_for_click = popover.clone();
        context_click.connect_pressed(move |gesture, _press_count, x, y| {
            let _ = gesture.set_state(gtk::EventSequenceState::Claimed);
            let rect = gtk::gdk::Rectangle::new(x as i32, y as i32, 1, 1);
            popover_for_click.set_pointing_to(Some(&rect));
            popover_for_click.popup();
        });
        root.add_controller(context_click);

        Self {
            root,
            grid,
            auto_width_enabled,
            resize_handles,
            _popover: popover,
        }
    }

    pub fn grid(&self) -> &gtk::Grid {
        &self.grid
    }

    pub fn set_auto_width_enabled(&self, enabled: bool) {
        self.auto_width_enabled.set(enabled);
        for handle in self.resize_handles.borrow().iter() {
            handle.set_visible(!enabled);
            handle.set_can_target(!enabled);
        }
    }

    pub fn apply_widths(&self, visible: &[String], widths: &HashMap<String, i32>) {
        for (index, column) in columns::visible_specs(visible).into_iter().enumerate() {
            let width = columns::column_width(column, widths);
            let Some(cell) = self.grid.child_at(index as i32, 0) else {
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

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }
}

fn rebuild_header(
    root: &gtk::Grid,
    visible: &[String],
    visible_columns: &Rc<RefCell<Vec<String>>>,
    sort_state: &Rc<RefCell<Option<(String, bool)>>>,
    column_widths: &Rc<RefCell<HashMap<String, i32>>>,
    on_columns_changed: &Rc<dyn Fn()>,
    on_column_width_changed: &Rc<dyn Fn(&str, i32)>,
    on_sort_changed: &Rc<dyn Fn()>,
    auto_width_enabled: &Rc<Cell<bool>>,
    resize_handles: &Rc<RefCell<Vec<gtk::Widget>>>,
) {
    while let Some(child) = root.first_child() {
        root.remove(&child);
    }
    resize_handles.borrow_mut().clear();

    let current_sort = sort_state.borrow().clone();
    for (index, column) in columns::visible_specs(visible).into_iter().enumerate() {
        let width = columns::column_width(column, &column_widths.borrow());
        let cell = gtk::Overlay::new();
        // Keep every column at its explicit width; spare viewport space stays blank.
        cell.set_hexpand(false);
        cell.set_vexpand(false);
        cell.set_halign(gtk::Align::Fill);
        cell.set_valign(gtk::Align::Fill);
        cell.set_size_request(width, 40);
        cell.set_overflow(gtk::Overflow::Hidden);

        let content = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        content.set_hexpand(false);
        content.set_vexpand(true);
        content.set_halign(gtk::Align::Fill);
        content.set_valign(gtk::Align::Fill);
        content.set_cursor_from_name(Some("pointer"));

        let label = gtk::Label::new(Some(column.label));
        label.set_halign(gtk::Align::Fill);
        label.set_valign(gtk::Align::Center);
        label.set_xalign(if column.right_align { 1.0 } else { 0.0 });
        label.set_hexpand(true);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_max_width_chars((width / 8).max(1));
        label.set_overflow(gtk::Overflow::Hidden);
        label.set_size_request(-1, 40);
        content.append(&label);

        if let Some((active_column, ascending)) = current_sort.as_ref() {
            if active_column.as_str() == column.id {
                let icon = gtk::Image::from_icon_name(if *ascending {
                    "view-sort-ascending-symbolic"
                } else {
                    "view-sort-descending-symbolic"
                });
                icon.set_pixel_size(16);
                icon.set_valign(gtk::Align::Center);
                icon.add_css_class("quiet-player-column-sort-icon");
                content.append(&icon);
            }
        }

        let column_id = column.id.to_owned();
        let grid_for_sort = root.clone();
        let visible_columns_for_sort = Rc::clone(visible_columns);
        let sort_state_for_sort = Rc::clone(sort_state);
        let widths_for_sort = Rc::clone(column_widths);
        let on_columns_changed_for_sort = Rc::clone(on_columns_changed);
        let on_column_width_changed_for_sort = Rc::clone(on_column_width_changed);
        let on_sort_changed = Rc::clone(on_sort_changed);
        let auto_width_for_sort = Rc::clone(auto_width_enabled);
        let handles_for_sort = Rc::clone(resize_handles);
        let click = gtk::GestureClick::new();
        click.set_button(gtk::gdk::BUTTON_PRIMARY);
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        click.connect_pressed(move |gesture, _press_count, _x, _y| {
            let _ = gesture.set_state(gtk::EventSequenceState::Claimed);
            let mut state = sort_state_for_sort.borrow_mut();
            let ascending = match state.as_ref() {
                Some((active, previous_ascending)) if active == &column_id => !*previous_ascending,
                _ => true,
            };
            *state = Some((column_id.clone(), ascending));
            drop(state);

            let visible_columns = visible_columns_for_sort.borrow().clone();
            rebuild_header(
                &grid_for_sort,
                &visible_columns,
                &visible_columns_for_sort,
                &sort_state_for_sort,
                &widths_for_sort,
                &on_columns_changed_for_sort,
                &on_column_width_changed_for_sort,
                &on_sort_changed,
                &auto_width_for_sort,
                &handles_for_sort,
            );
            on_sort_changed();
        });
        content.add_controller(click);
        cell.set_child(Some(&content));

        // The resize grip is an overlay: it does not consume column width and
        // does not trigger the sort click attached to the header content.
        let resize_handle = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        resize_handle.set_size_request(9, -1);
        resize_handle.set_halign(gtk::Align::End);
        resize_handle.set_valign(gtk::Align::Fill);
        resize_handle.set_can_target(true);
        resize_handle.set_cursor_from_name(Some("col-resize"));
        resize_handle.set_visible(!auto_width_enabled.get());
        resize_handle.set_can_target(!auto_width_enabled.get());
        resize_handles
            .borrow_mut()
            .push(resize_handle.clone().upcast::<gtk::Widget>());
        resize_handle.add_css_class("quiet-player-column-resize-handle");
        crate::tooltips::set_tooltip_text(
            &resize_handle,
            Some("Перетягніть, щоб змінити ширину колонки"),
        );
        cell.add_overlay(&resize_handle);

        let drag = gtk::GestureDrag::new();
        drag.set_button(gtk::gdk::BUTTON_PRIMARY);
        drag.set_propagation_phase(gtk::PropagationPhase::Capture);
        let start_width = Rc::new(Cell::new(width));
        let column_id_for_begin = column.id.to_owned();
        let widths_for_begin = Rc::clone(column_widths);
        let start_width_for_begin = Rc::clone(&start_width);
        let cell_for_begin = cell.clone();
        let auto_width_for_begin = Rc::clone(auto_width_enabled);
        drag.connect_drag_begin(move |gesture, start_x, _start_y| {
            if auto_width_for_begin.get() {
                let _ = gesture.set_state(gtk::EventSequenceState::Denied);
                return;
            }
            // GestureDrag is attached to the stable column cell, not to the
            // moving resize handle. Only begin a resize when the press started
            // inside the 9 px grip at the cell's right edge.
            if start_x < f64::from(cell_for_begin.width()) - 9.0 {
                let _ = gesture.set_state(gtk::EventSequenceState::Denied);
                return;
            }
            let _ = gesture.set_state(gtk::EventSequenceState::Claimed);
            let current = widths_for_begin
                .borrow()
                .get(&column_id_for_begin)
                .copied()
                .unwrap_or(width)
                .clamp(columns::MIN_COLUMN_WIDTH, columns::MAX_COLUMN_WIDTH);
            start_width_for_begin.set(current);
        });

        let column_id_for_update = column.id.to_owned();
        let widths_for_update = Rc::clone(column_widths);
        let start_width_for_update = Rc::clone(&start_width);
        let cell_for_update = cell.clone();
        let label_for_update = label.clone();
        let on_column_width_changed_for_resize = Rc::clone(on_column_width_changed);
        drag.connect_drag_update(move |_gesture, offset_x, _offset_y| {
            let new_width = (f64::from(start_width_for_update.get()) + offset_x)
                .round()
                .clamp(
                    f64::from(columns::MIN_COLUMN_WIDTH),
                    f64::from(columns::MAX_COLUMN_WIDTH),
                ) as i32;
            widths_for_update
                .borrow_mut()
                .insert(column_id_for_update.clone(), new_width);
            cell_for_update.set_size_request(new_width, 40);
            label_for_update.set_max_width_chars((new_width / 8).max(1));
            on_column_width_changed_for_resize(&column_id_for_update, new_width);
        });

        let widths_for_end = Rc::clone(column_widths);
        drag.connect_drag_end(move |_gesture, _offset_x, _offset_y| {
            if let Err(error) = columns::save_column_widths(&widths_for_end.borrow()) {
                eprintln!("Quiet Player: не вдалося зберегти ширини колонок: {error}");
            }
        });
        // Attach to the fixed left edge coordinate system of the column cell.
        // The 9 px overlay grip remains the only accepted drag start area.
        cell.add_controller(drag);

        let tooltip = match current_sort.as_ref() {
            Some((active, true)) if active.as_str() == column.id => {
                "Натисніть, щоб сортувати за спаданням"
            }
            Some((active, false)) if active.as_str() == column.id => {
                "Натисніть, щоб сортувати за зростанням"
            }
            _ => "Сортувати за зростанням",
        };
        crate::tooltips::set_tooltip_text(&content, Some(tooltip));

        root.attach(&cell, index as i32, 0, 1, 1);
    }
}
