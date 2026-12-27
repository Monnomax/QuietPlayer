use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;

use super::columns::{self, COLUMNS, GROUPS};
use crate::app_state::SortState;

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
        sort_state: Rc<RefCell<SortState>>,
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
        grid.set_column_homogeneous(auto_width_enabled.get());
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

        let menu_content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        menu_content.add_css_class("quiet-player-popup-content");
        menu_content.add_css_class("quiet-player-popup-content-compact");
        menu_content.add_css_class("quiet-player-column-header-menu");

        for group in GROUPS {
            let heading = gtk::Label::new(Some(group));
            heading.set_halign(gtk::Align::Start);
            heading.add_css_class("heading");
            heading.add_css_class("quiet-player-column-header-menu-heading");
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

                    // Newly enabled columns are appended; existing user order is preserved.
                    if let Err(error) = columns::save_visible_columns(&visible) {
                        eprintln!("Quiet Player: не вдалося зберегти видимі колонки: {error}");
                    }
                    drop(visible);

                    // A column that is hidden is removed from the active sort chain.
                    let visible_now = visible_columns_for_toggle.borrow().clone();
                    let sort_changed = {
                        let mut criteria = sort_state_for_toggle.borrow_mut();
                        let previous_len = criteria.len();
                        criteria.retain(|(sort_id, _)| {
                            visible_now.iter().any(|visible_id| visible_id == sort_id)
                        });
                        previous_len != criteria.len()
                    };

                    let visible = visible_columns_for_toggle.borrow();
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
                    if sort_changed {
                        on_sort_changed_for_toggle();
                    }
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
        popover.add_css_class("quiet-player-popup");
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
        self.grid.set_column_homogeneous(enabled);
        for handle in self.resize_handles.borrow().iter() {
            // The divider remains visible; only pointer interaction is disabled.
            handle.set_visible(true);
            handle.set_can_target(!enabled);
        }
    }

    pub fn apply_widths(&self, visible: &[String], widths: &HashMap<String, i32>) {
        for (index, column) in columns::visible_specs(visible).into_iter().enumerate() {
            let width = columns::column_width(column, widths);
            let Some(cell) = self.grid.child_at(index as i32, 0) else {
                continue;
            };
            cell.set_size_request(width, -1);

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

fn set_header_surface_cursor(widget: &gtk::Widget, name: Option<&str>) {
    let Some(surface) = gtk::prelude::WidgetExt::native(widget)
        .and_then(|native| gtk::prelude::NativeExt::surface(&native))
    else {
        return;
    };

    let cursor = name.and_then(|cursor_name| gtk::gdk::Cursor::from_name(cursor_name, None));
    gtk::gdk::prelude::SurfaceExt::set_cursor(&surface, cursor.as_ref());
}

fn rebuild_header(
    root: &gtk::Grid,
    visible: &[String],
    visible_columns: &Rc<RefCell<Vec<String>>>,
    sort_state: &Rc<RefCell<SortState>>,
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
    let column_specs = columns::visible_specs(visible);
    let last_column_index = column_specs.len().saturating_sub(1);
    for (index, column) in column_specs.into_iter().enumerate() {
        let width = columns::column_width(column, &column_widths.borrow());
        let cell = gtk::Overlay::new();
        cell.add_css_class("quiet-player-column-header-cell");
        // Keep every column at its explicit width; spare viewport space stays blank.
        cell.set_hexpand(false);
        cell.set_vexpand(false);
        cell.set_halign(gtk::Align::Fill);
        cell.set_valign(gtk::Align::Fill);
        cell.set_size_request(width, -1);
        cell.set_overflow(gtk::Overflow::Hidden);

        let content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        content.set_hexpand(false);
        content.set_vexpand(true);
        content.set_halign(gtk::Align::Fill);
        content.set_valign(gtk::Align::Fill);
        content.set_cursor_from_name(Some("default"));
        content.add_css_class("quiet-player-column-header-content");

        let label_slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        label_slot.set_hexpand(true);
        label_slot.set_vexpand(true);
        label_slot.set_halign(gtk::Align::Fill);
        label_slot.add_css_class("quiet-player-column-header-label-slot");

        let label = gtk::Label::new(Some(column.label));
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_max_width_chars((width / 8).max(1));
        label.set_overflow(gtk::Overflow::Hidden);
        label.add_css_class("quiet-player-column-header-label");
        label.add_css_class(if column.right_align {
            "quiet-player-column-header-label-right"
        } else {
            "quiet-player-column-header-label-left"
        });
        label_slot.append(&label);
        content.append(&label_slot);

        if let Some(priority) = current_sort
            .iter()
            .position(|(active_column, _)| active_column.as_str() == column.id)
        {
            let ascending = current_sort[priority].1;
            let sort_indicator = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            sort_indicator.add_css_class("quiet-player-column-sort-indicator");

            let priority_label = gtk::Label::new(Some(&(priority + 1).to_string()));
            priority_label.add_css_class("caption");
            priority_label.add_css_class("dim-label");
            priority_label.add_css_class("quiet-player-column-sort-priority");
            priority_label
                .set_tooltip_text(Some(&format!("Пріоритет сортування: {}", priority + 1)));
            sort_indicator.append(&priority_label);

            let icon = gtk::Image::from_icon_name(if ascending {
                "arrow-up-tiny-symbolic"
            } else {
                "arrow-down-tiny-symbolic"
            });
            icon.set_pixel_size(16);
            icon.add_css_class("quiet-player-column-sort-icon");
            sort_indicator.append(&icon);
            content.append(&sort_indicator);
        }

        let column_id = column.id.to_owned();

        // A normal click sorts. GtkDragSource claims the pointer sequence only
        // after the drag threshold is crossed, so the two interactions coexist.
        let click = gtk::GestureClick::new();
        click.set_button(gtk::gdk::BUTTON_PRIMARY);
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let column_id_for_sort = column_id.clone();
        let grid_for_sort = root.clone();
        let visible_columns_for_sort = Rc::clone(visible_columns);
        let sort_state_for_sort = Rc::clone(sort_state);
        let widths_for_sort = Rc::clone(column_widths);
        let on_columns_changed_for_sort = Rc::clone(on_columns_changed);
        let on_column_width_changed_for_sort = Rc::clone(on_column_width_changed);
        let on_sort_changed_for_sort = Rc::clone(on_sort_changed);
        let auto_width_for_sort = Rc::clone(auto_width_enabled);
        let handles_for_sort = Rc::clone(resize_handles);

        let content_for_cursor_press = content.downgrade();
        click.connect_pressed(move |_gesture, _press_count, _x, _y| {
            if let Some(content) = content_for_cursor_press.upgrade() {
                set_header_surface_cursor(content.upcast_ref(), Some("grabbing"));
            }
        });
        let content_for_cursor_release = content.downgrade();
        click.connect_released(move |_gesture, _press_count, _x, _y| {
            if let Some(content) = content_for_cursor_release.upgrade() {
                set_header_surface_cursor(content.upcast_ref(), None);
            }
        });

        click.connect_released(move |gesture, _press_count, _x, _y| {
            let modifiers = gesture.current_event_state();
            let promote = modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK);
            let remove = modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK);
            {
                let mut state = sort_state_for_sort.borrow_mut();
                update_sort_criteria(&mut state, &column_id_for_sort, promote, remove);
            }

            let visible_columns = visible_columns_for_sort.borrow().clone();
            rebuild_header(
                &grid_for_sort,
                &visible_columns,
                &visible_columns_for_sort,
                &sort_state_for_sort,
                &widths_for_sort,
                &on_columns_changed_for_sort,
                &on_column_width_changed_for_sort,
                &on_sort_changed_for_sort,
                &auto_width_for_sort,
                &handles_for_sort,
            );
            on_sort_changed_for_sort();
        });
        content.add_controller(click);

        // A local GestureDrag reorders the header directly. It avoids GTK's
        // cross-widget content negotiation, which is unnecessary for an
        // in-process column move. The resize grip remains a separate overlay.
        let reorder_drag = gtk::GestureDrag::new();
        reorder_drag.set_button(gtk::gdk::BUTTON_PRIMARY);
        reorder_drag.set_propagation_phase(gtk::PropagationPhase::Capture);

        let content_for_drag_begin = content.downgrade();
        reorder_drag.connect_drag_begin(move |gesture, _start_x, _start_y| {
            let _ = gesture.set_state(gtk::EventSequenceState::Claimed);
            if let Some(content) = content_for_drag_begin.upgrade() {
                content.add_css_class("quiet-player-column-header-dragging");
                set_header_surface_cursor(content.upcast_ref(), Some("grabbing"));
            }
        });

        let source_column_id = column_id.clone();
        let content_for_drag_end = content.downgrade();
        let grid_for_drag_end = root.clone();
        let visible_columns_for_drag_end = Rc::clone(visible_columns);
        let sort_state_for_drag_end = Rc::clone(sort_state);
        let widths_for_drag_end = Rc::clone(column_widths);
        let on_columns_changed_for_drag_end = Rc::clone(on_columns_changed);
        let on_column_width_changed_for_drag_end = Rc::clone(on_column_width_changed);
        let on_sort_changed_for_drag_end = Rc::clone(on_sort_changed);
        let auto_width_for_drag_end = Rc::clone(auto_width_enabled);
        let handles_for_drag_end = Rc::clone(resize_handles);

        reorder_drag.connect_drag_end(move |gesture, offset_x, offset_y| {
            let Some(content) = content_for_drag_end.upgrade() else {
                return;
            };
            content.remove_css_class("quiet-player-column-header-dragging");
            set_header_surface_cursor(content.upcast_ref(), None);

            let Some((start_x, start_y)) = gesture.start_point() else {
                return;
            };
            let pointer =
                gtk::graphene::Point::new((start_x + offset_x) as f32, (start_y + offset_y) as f32);
            let Some(pointer) = content.compute_point(&grid_for_drag_end, &pointer) else {
                return;
            };

            // Accept a drop only while the pointer is over the header row.
            if pointer.y() < 0.0 || pointer.y() > grid_for_drag_end.height() as f32 {
                return;
            }

            let current_columns = visible_columns_for_drag_end.borrow().clone();
            let mut insertion_index = current_columns.len();
            for index in 0..current_columns.len() {
                let Some(target_cell) = grid_for_drag_end.child_at(index as i32, 0) else {
                    continue;
                };
                let Some(bounds) = target_cell.compute_bounds(&grid_for_drag_end) else {
                    continue;
                };
                let midpoint = bounds.x() + bounds.width() / 2.0;
                if pointer.x() < midpoint {
                    insertion_index = index;
                    break;
                }
            }

            apply_visible_column_reorder(
                &visible_columns_for_drag_end,
                &source_column_id,
                insertion_index,
                &grid_for_drag_end,
                &sort_state_for_drag_end,
                &widths_for_drag_end,
                &on_columns_changed_for_drag_end,
                &on_column_width_changed_for_drag_end,
                &on_sort_changed_for_drag_end,
                &auto_width_for_drag_end,
                &handles_for_drag_end,
            );
        });
        content.add_controller(reorder_drag);
        cell.set_child(Some(&content));

        // The resize grip is an overlay: it does not consume column width and
        // does not trigger the sort click attached to the header content.
        let resize_handle = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        resize_handle.set_halign(gtk::Align::End);
        resize_handle.set_valign(gtk::Align::Fill);
        resize_handle.set_can_target(true);
        resize_handle.set_cursor_from_name(Some("col-resize"));
        // Keep the divider visible in both manual and automatic width modes.
        resize_handle.set_visible(true);
        resize_handle.set_can_target(!auto_width_enabled.get());
        resize_handles
            .borrow_mut()
            .push(resize_handle.clone().upcast::<gtk::Widget>());
        resize_handle.add_css_class("quiet-player-column-resize-handle");

        // The existing 9 px resize grip also contains the visible 1 × 20 px divider.
        // Equal side margins center the line inside the grip without changing column width.
        if index < last_column_index {
            let separator = gtk::Box::new(gtk::Orientation::Vertical, 0);
            separator.set_valign(gtk::Align::Center);
            separator.set_can_target(false);
            separator.add_css_class("quiet-player-column-separator");
            resize_handle.append(&separator);
        }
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

        let active_sort_direction = current_sort
            .iter()
            .find(|(active, _)| active.as_str() == column.id)
            .map(|(_, ascending)| *ascending);
        let tooltip = match active_sort_direction {
            Some(true) => "Активне сортування за зростанням. Клік — змінити напрямок; Shift+клік — перший пріоритет; Ctrl+клік — видалити. Перетягніть, щоб змінити порядок колонок",
            Some(false) => "Активне сортування за спаданням. Клік — змінити напрямок; Shift+клік — перший пріоритет; Ctrl+клік — видалити. Перетягніть, щоб змінити порядок колонок",
            None => "Клік — додати критерій сортування. Shift+клік — перший пріоритет; Ctrl+клік — прибрати критерій. Перетягніть, щоб змінити порядок колонок",
        };
        crate::tooltips::set_tooltip_text(&content, Some(tooltip));

        root.attach(&cell, index as i32, 0, 1, 1);
    }
}

fn apply_visible_column_reorder(
    visible_columns: &Rc<RefCell<Vec<String>>>,
    source_column_id: &str,
    insertion_index: usize,
    root: &gtk::Grid,
    sort_state: &Rc<RefCell<SortState>>,
    column_widths: &Rc<RefCell<HashMap<String, i32>>>,
    on_columns_changed: &Rc<dyn Fn()>,
    on_column_width_changed: &Rc<dyn Fn(&str, i32)>,
    on_sort_changed: &Rc<dyn Fn()>,
    auto_width_enabled: &Rc<Cell<bool>>,
    resize_handles: &Rc<RefCell<Vec<gtk::Widget>>>,
) {
    let mut reordered = visible_columns.borrow().clone();
    if !columns::move_visible_column(&mut reordered, source_column_id, insertion_index) {
        return;
    }

    if let Err(error) = columns::save_visible_columns(&reordered) {
        eprintln!("Quiet Player: не вдалося зберегти порядок колонок: {error}");
        return;
    }

    *visible_columns.borrow_mut() = reordered.clone();
    rebuild_header(
        root,
        &reordered,
        visible_columns,
        sort_state,
        column_widths,
        on_columns_changed,
        on_column_width_changed,
        on_sort_changed,
        auto_width_enabled,
        resize_handles,
    );
    on_columns_changed();
}

fn update_sort_criteria(criteria: &mut SortState, column_id: &str, promote: bool, remove: bool) {
    if remove {
        criteria.retain(|(existing, _)| existing != column_id);
        return;
    }

    if promote {
        if let Some(index) = criteria
            .iter()
            .position(|(existing, _)| existing == column_id)
        {
            let criterion = criteria.remove(index);
            criteria.insert(0, criterion);
        } else {
            criteria.insert(0, (column_id.to_owned(), true));
        }
        return;
    }

    if let Some((_, ascending)) = criteria
        .iter_mut()
        .find(|(existing, _)| existing.as_str() == column_id)
    {
        *ascending = !*ascending;
    } else {
        criteria.push((column_id.to_owned(), true));
    }
}

#[cfg(test)]
mod sort_header_state_tests {
    use super::update_sort_criteria;

    #[test]
    fn normal_click_appends_and_repeated_click_toggles_direction() {
        let mut state = vec![("artist".to_owned(), true)];
        update_sort_criteria(&mut state, "album", false, false);
        assert_eq!(
            state,
            vec![("artist".to_owned(), true), ("album".to_owned(), true)]
        );

        update_sort_criteria(&mut state, "artist", false, false);
        assert_eq!(
            state,
            vec![("artist".to_owned(), false), ("album".to_owned(), true)]
        );
    }

    #[test]
    fn shift_click_promotes_a_criterion_without_changing_its_direction() {
        let mut state = vec![("artist".to_owned(), true), ("album".to_owned(), false)];
        update_sort_criteria(&mut state, "album", true, false);
        assert_eq!(
            state,
            vec![("album".to_owned(), false), ("artist".to_owned(), true)]
        );
    }

    #[test]
    fn control_click_removes_a_criterion() {
        let mut state = vec![("artist".to_owned(), true), ("album".to_owned(), false)];
        update_sort_criteria(&mut state, "artist", false, true);
        assert_eq!(state, vec![("album".to_owned(), false)]);
    }
}
