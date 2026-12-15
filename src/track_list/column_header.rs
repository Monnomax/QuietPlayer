use std::cell::RefCell;
use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;

use super::columns::{self, COLUMNS, GROUPS};

#[derive(Clone)]
pub struct ColumnHeader {
    root: gtk::Box,
    _popover: gtk::Popover,
}

impl ColumnHeader {
    pub fn new(
        visible_columns: Rc<RefCell<Vec<String>>>,
        sort_state: Rc<RefCell<Option<(String, bool)>>>,
        on_columns_changed: Rc<dyn Fn()>,
        on_sort_changed: Rc<dyn Fn()>,
    ) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.set_hexpand(true);
        root.set_vexpand(false);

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
        rebuild_header(
            &grid,
            &visible_columns.borrow(),
            &visible_columns,
            &sort_state,
            &on_sort_changed,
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
                        &on_sort_changed_for_toggle,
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
            _popover: popover,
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
    on_sort_changed: &Rc<dyn Fn()>,
) {
    while let Some(child) = root.first_child() {
        root.remove(&child);
    }

    let current_sort = sort_state.borrow().clone();
    for (index, column) in columns::visible_specs(visible).into_iter().enumerate() {
        let cell = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        cell.set_hexpand(index == 0);
        cell.set_vexpand(false);
        cell.set_halign(gtk::Align::Fill);
        cell.set_valign(gtk::Align::Fill);
        cell.set_size_request(column.width, 40);
        cell.set_overflow(gtk::Overflow::Hidden);
        cell.set_cursor_from_name(Some("pointer"));

        let label = gtk::Label::new(Some(column.label));
        label.set_halign(gtk::Align::Fill);
        label.set_valign(gtk::Align::Center);
        label.set_xalign(if column.right_align { 1.0 } else { 0.0 });
        label.set_hexpand(true);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        label.set_max_width_chars((column.width / 8).max(1));
        label.set_overflow(gtk::Overflow::Hidden);
        label.set_size_request(-1, 40);
        cell.append(&label);

        if let Some((active_column, ascending)) = current_sort.as_ref() {
            if active_column.as_str() == column.id {
                let icon = gtk::Image::from_icon_name(if *ascending {
                    "view-sort-ascending-symbolic"
                } else {
                    "view-sort-descending-symbolic"
                });
                icon.set_pixel_size(16);
                icon.set_valign(gtk::Align::Center);
                cell.append(&icon);
            }
        }

        let column_id = column.id.to_owned();
        let grid_for_sort = root.clone();
        let visible_columns_for_sort = Rc::clone(visible_columns);
        let sort_state_for_sort = Rc::clone(sort_state);
        let on_sort_changed = Rc::clone(on_sort_changed);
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
                &on_sort_changed,
            );
            on_sort_changed();
        });
        cell.add_controller(click);

        let tooltip = match current_sort.as_ref() {
            Some((active, true)) if active.as_str() == column.id => {
                "Натисніть, щоб сортувати за спаданням"
            }
            Some((active, false)) if active.as_str() == column.id => {
                "Натисніть, щоб сортувати за зростанням"
            }
            _ => "Сортувати за зростанням",
        };
        crate::tooltips::set_tooltip_text(&cell, Some(tooltip));

        root.attach(&cell, index as i32, 0, 1, 1);
    }
}
