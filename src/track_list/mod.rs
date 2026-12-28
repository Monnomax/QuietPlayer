mod column_header;
mod columns;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::gio::prelude::FileExt;
use adw::glib;
use adw::gtk;
use adw::prelude::*;

use crate::app_state::{DeleteAction, SortState};
use crate::media::library::TrackInfo;
use crate::side_bar::SidebarSelection;
use crate::sidebar_template::{AudioTag, TagFilter};
use column_header::ColumnHeader;
pub(crate) use columns::{
    artist_initial_for_sort, compare_artist_names_for_sort,
    compare_tracks_for_sort_criteria_with_options,
};
use columns::{column_value, load_visible_columns, visible_specs};

const TRACK_ROW_HEIGHT: i32 = 34;
const ROW_FILLER_CAPACITY: usize = 128;

fn present_delete_errors(parent: Option<&gtk::Window>, errors: &[String]) {
    if errors.is_empty() {
        return;
    }

    let mut details: Vec<String> = errors.iter().take(6).cloned().collect();
    if errors.len() > details.len() {
        details.push(format!("… і ще {} файлів", errors.len() - details.len()));
    }
    let body = details.join("\n");
    let dialog =
        adw::MessageDialog::new(parent, Some("Не вдалося видалити деякі файли"), Some(&body));
    dialog.add_response("ok", "Гаразд");
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("ok");
    dialog.present();
}

fn track_context_menu_button(label: &str) -> gtk::Button {
    let label = gtk::Label::new(Some(label));
    label.set_xalign(0.0);
    label.set_halign(gtk::Align::Fill);
    label.set_hexpand(true);

    let button = gtk::Button::new();
    button.set_child(Some(&label));
    button.set_hexpand(true);
    button.set_halign(gtk::Align::Fill);
    button.add_css_class("flat");
    button.add_css_class("quiet-player-popup-item");
    button
}

#[derive(Clone, Debug)]
pub struct ViewState {
    pub search_query: String,
    pub library_filter: SidebarSelection,
    pub vertical_scroll: f64,
    pub horizontal_scroll: f64,
}

#[derive(Clone)]
pub struct TrackList {
    root: gtk::Box,
    list_view: gtk::ListView,
    vertical_adjustment: gtk::Adjustment,
    horizontal_adjustment: gtk::Adjustment,
    pending_reveal_path: Rc<RefCell<Option<PathBuf>>>,
    pending_view_restore: Rc<RefCell<Option<ViewState>>>,
    row_filler: gtk::Box,
    string_list: gtk::StringList,
    visible_track_indices: Rc<RefCell<Vec<usize>>>,
    realized_rows: Rc<RefCell<Vec<(PathBuf, glib::WeakRef<gtk::Widget>)>>>,
    empty_hint: gtk::Label,
    tracks: Rc<RefCell<Vec<TrackInfo>>>,
    search_query: Rc<RefCell<String>>,
    library_filter: Rc<RefCell<SidebarSelection>>,
    scanning: Rc<Cell<bool>>,
    current_track_path: Rc<RefCell<Option<PathBuf>>>,
    visible_columns: Rc<RefCell<Vec<String>>>,
    column_widths: Rc<RefCell<HashMap<String, i32>>>,
    header: ColumnHeader,
    header_scroll: gtk::ScrolledWindow,
    auto_column_width_enabled: Rc<Cell<bool>>,
    sort_state: Rc<RefCell<SortState>>,
    ignore_articles_in_artist_sorting: Rc<Cell<bool>>,
    order_revision: Rc<Cell<u64>>,
}

impl TrackList {
    pub fn new<F>(
        on_track_activated: F,
        on_track_info: Rc<
            dyn Fn(
                Vec<TrackInfo>,
                crate::track_info::TrackInfoNavigator,
                crate::track_info::TrackInfoUpdateCallback,
                bool,
                bool,
            ),
        >,
        on_tracks_updated: Rc<dyn Fn(Vec<TrackInfo>)>,
        on_add_to_queue: Rc<dyn Fn(Vec<TrackInfo>)>,
        initial_sort_state: SortState,
        initial_auto_column_width: bool,
        initial_ignore_articles_in_artist_sorting: bool,
        on_sort_state_changed: Rc<dyn Fn(SortState)>,
        wheel_scroll_rows: Rc<Cell<u32>>,
        delete_action: Rc<Cell<DeleteAction>>,
        delete_confirmation_required: Rc<Cell<bool>>,
    ) -> Self
    where
        F: Fn(PathBuf, ViewState) + 'static,
    {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(true);

        let string_list = gtk::StringList::new(&[]);
        let selection_model = gtk::MultiSelection::new(Some(string_list.clone()));

        let on_track_activated: Rc<dyn Fn(PathBuf, ViewState)> = Rc::new(on_track_activated);
        let tracks = Rc::new(RefCell::new(Vec::<TrackInfo>::new()));
        let track_info_update_slot = Rc::new(RefCell::new(
            None::<crate::track_info::TrackInfoUpdateCallback>,
        ));
        let delete_tracks_slot = Rc::new(RefCell::new(
            None::<Rc<dyn Fn(Vec<PathBuf>, bool) -> Vec<String>>>,
        ));
        let search_query = Rc::new(RefCell::new(String::new()));
        let library_filter = Rc::new(RefCell::new(SidebarSelection::All));
        let scanning = Rc::new(Cell::new(false));
        let current_track_path = Rc::new(RefCell::new(None::<PathBuf>));
        let pending_reveal_path = Rc::new(RefCell::new(None::<PathBuf>));
        let pending_view_restore = Rc::new(RefCell::new(None::<ViewState>));
        let visible_columns = Rc::new(RefCell::new(load_visible_columns()));
        let column_widths = Rc::new(RefCell::new(columns::load_column_widths()));
        let auto_column_width_enabled = Rc::new(Cell::new(initial_auto_column_width));
        let mut initial_sort_state = initial_sort_state;
        initial_sort_state.retain(|(id, _)| {
            columns::COLUMNS
                .iter()
                .any(|column| column.id == id.as_str())
        });
        let sort_state = Rc::new(RefCell::new(initial_sort_state));
        let ignore_articles_in_artist_sorting =
            Rc::new(Cell::new(initial_ignore_articles_in_artist_sorting));
        let order_revision = Rc::new(Cell::new(0_u64));

        let visible_track_indices = Rc::new(RefCell::new(Vec::<usize>::new()));
        let realized_rows = Rc::new(RefCell::new(
            Vec::<(PathBuf, glib::WeakRef<gtk::Widget>)>::new(),
        ));
        let selection_model_for_context = selection_model.clone();
        let tracks_for_context = Rc::clone(&tracks);
        let indices_for_context = Rc::clone(&visible_track_indices);
        let on_track_info_for_context = Rc::clone(&on_track_info);
        let on_add_to_queue_for_context = Rc::clone(&on_add_to_queue);
        let track_info_update_slot_for_context = Rc::clone(&track_info_update_slot);
        let delete_action_for_setup = Rc::clone(&delete_action);
        let delete_confirmation_for_setup = Rc::clone(&delete_confirmation_required);
        let delete_tracks_slot_for_setup = Rc::clone(&delete_tracks_slot);
        let factory = gtk::SignalListItemFactory::new();
        let auto_width_for_factory = Rc::clone(&auto_column_width_enabled);

        // Setup runs only for list items GTK needs to keep around. The same
        // widgets are rebound as the user scrolls through the library.
        factory.connect_setup(move |_, object| {
            let item = object
                .downcast_ref::<gtk::ListItem>()
                .expect("GtkSignalListItemFactory must provide GtkListItem");
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            row.set_hexpand(true);
            row.set_vexpand(false);
            row.add_css_class("quiet-player-track-row");

            let grid = gtk::Grid::new();
            grid.set_hexpand(true);
            grid.set_vexpand(false);
            grid.add_css_class("quiet-player-track-row-grid");
            grid.set_column_homogeneous(auto_width_for_factory.get());
            row.append(&grid);

            // Each virtualized row owns a lightweight context popover. The row's
            // ListItem position is read at click time because GTK reuses rows.
            let item_weak = item.downgrade();
            let popover = gtk::Popover::new();
            popover.add_css_class("quiet-player-popup");
            popover.set_has_arrow(false);
            popover.set_autohide(true);
            popover.set_position(gtk::PositionType::Bottom);

            let context_menu = gtk::Box::new(gtk::Orientation::Vertical, 0);
            context_menu.set_hexpand(true);
            context_menu.set_halign(gtk::Align::Fill);
            context_menu.add_css_class("quiet-player-popup-content");
            context_menu.add_css_class("quiet-player-popup-content-compact");
            let add_to_queue_button = track_context_menu_button("Додати до черги");
            context_menu.append(&add_to_queue_button);

            let info_button = track_context_menu_button("Інформація");
            context_menu.append(&info_button);

            let delete_button = track_context_menu_button("Видалити");
            delete_button.add_css_class("destructive-action");
            context_menu.append(&delete_button);
            popover.set_child(Some(&context_menu));
            popover.set_parent(&row);

            let item_for_queue = item_weak.clone();
            let tracks_for_queue = Rc::clone(&tracks_for_context);
            let indices_for_queue = Rc::clone(&indices_for_context);
            let selection_for_queue = selection_model_for_context.clone();
            let callback_for_queue = Rc::clone(&on_add_to_queue_for_context);
            let popover_for_queue = popover.downgrade();
            add_to_queue_button.connect_clicked(move |_| {
                let Some(item) = item_for_queue.upgrade() else {
                    return;
                };
                let position = item.position();
                if position == u32::MAX {
                    return;
                }

                let selected_tracks = {
                    let current_tracks = tracks_for_queue.borrow();
                    let visible_indices = indices_for_queue.borrow();
                    visible_indices
                        .iter()
                        .enumerate()
                        .filter_map(|(visible_position, track_index)| {
                            if selection_for_queue.is_selected(visible_position as u32) {
                                current_tracks.get(*track_index).cloned()
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>()
                };
                let selected_tracks = if selected_tracks.is_empty() {
                    let current_tracks = tracks_for_queue.borrow();
                    indices_for_queue
                        .borrow()
                        .get(position as usize)
                        .and_then(|track_index| current_tracks.get(*track_index))
                        .cloned()
                        .into_iter()
                        .collect::<Vec<_>>()
                } else {
                    selected_tracks
                };
                if selected_tracks.is_empty() {
                    return;
                }

                if let Some(popover) = popover_for_queue.upgrade() {
                    popover.popdown();
                }
                callback_for_queue(selected_tracks);
            });

            let item_for_info = item_weak.clone();
            let tracks_for_info = Rc::clone(&tracks_for_context);
            let indices_for_info = Rc::clone(&indices_for_context);
            let callback_for_info = Rc::clone(&on_track_info_for_context);
            let selection_for_info = selection_model_for_context.clone();
            let update_slot_for_info = Rc::clone(&track_info_update_slot_for_context);
            let popover_for_info = popover.downgrade();
            info_button.connect_clicked(move |_| {
                let Some(item) = item_for_info.upgrade() else {
                    return;
                };
                let position = item.position();
                let Some(track_index) = indices_for_info.borrow().get(position as usize).copied()
                else {
                    return;
                };
                let Some(track) = tracks_for_info.borrow().get(track_index).cloned() else {
                    return;
                };
                let selected_tracks = {
                    let current_tracks = tracks_for_info.borrow();
                    let visible_indices = indices_for_info.borrow();
                    visible_indices
                        .iter()
                        .enumerate()
                        .filter_map(|(visible_position, selected_track_index)| {
                            if selection_for_info.is_selected(visible_position as u32) {
                                current_tracks.get(*selected_track_index).cloned()
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>()
                };
                let selected_tracks = if selected_tracks
                    .iter()
                    .any(|selected_track| selected_track.path == track.path)
                {
                    selected_tracks
                } else {
                    vec![track.clone()]
                };
                if let Some(popover) = popover_for_info.upgrade() {
                    popover.popdown();
                }
                let visible_paths = {
                    let current_tracks = tracks_for_info.borrow();
                    indices_for_info
                        .borrow()
                        .iter()
                        .filter_map(|index| {
                            current_tracks.get(*index).map(|track| track.path.clone())
                        })
                        .collect::<Vec<_>>()
                };
                let Some(initial_position) =
                    visible_paths.iter().position(|path| path == &track.path)
                else {
                    return;
                };
                let navigation_len = visible_paths.len();
                let paths_for_navigation = Rc::new(visible_paths);
                let position_for_navigation = Rc::new(Cell::new(initial_position));
                let tracks_for_navigation = Rc::clone(&tracks_for_info);
                let navigator: crate::track_info::TrackInfoNavigator = Rc::new(move |direction| {
                    let current_position = position_for_navigation.get();
                    let target_position = match direction {
                        -1 => current_position.checked_sub(1)?,
                        1 => current_position.checked_add(1)?,
                        _ => return None,
                    };
                    let target_path = paths_for_navigation.get(target_position)?;
                    let target_track = tracks_for_navigation
                        .borrow()
                        .iter()
                        .find(|candidate| candidate.path.as_path() == target_path.as_path())
                        .cloned()?;
                    position_for_navigation.set(target_position);
                    Some((
                        target_track,
                        target_position > 0,
                        target_position + 1 < navigation_len,
                    ))
                });
                let Some(on_track_updated) = update_slot_for_info.borrow().clone() else {
                    return;
                };
                callback_for_info(
                    selected_tracks,
                    navigator,
                    on_track_updated,
                    initial_position > 0,
                    initial_position + 1 < navigation_len,
                );
            });

            let item_for_delete = item_weak.clone();
            let row_for_delete = row.downgrade();
            let tracks_for_delete = Rc::clone(&tracks_for_context);
            let indices_for_delete = Rc::clone(&indices_for_context);
            let selection_for_delete = selection_model_for_context.clone();
            let action_for_delete = Rc::clone(&delete_action_for_setup);
            let confirmation_for_delete = Rc::clone(&delete_confirmation_for_setup);
            let delete_slot_for_delete = Rc::clone(&delete_tracks_slot_for_setup);
            let popover_for_delete = popover.downgrade();
            delete_button.connect_clicked(move |_| {
                let Some(item) = item_for_delete.upgrade() else {
                    return;
                };
                let position = item.position();
                if position == u32::MAX {
                    return;
                }

                let selected_paths = {
                    let current_tracks = tracks_for_delete.borrow();
                    let visible_indices = indices_for_delete.borrow();
                    visible_indices
                        .iter()
                        .enumerate()
                        .filter_map(|(visible_position, track_index)| {
                            if selection_for_delete.is_selected(visible_position as u32) {
                                current_tracks
                                    .get(*track_index)
                                    .map(|track| track.path.clone())
                            } else {
                                None
                            }
                        })
                        .collect::<Vec<_>>()
                };
                if selected_paths.is_empty() {
                    return;
                }

                if let Some(popover) = popover_for_delete.upgrade() {
                    popover.popdown();
                }
                let Some(delete_tracks) = delete_slot_for_delete.borrow().clone() else {
                    return;
                };

                let permanent = action_for_delete.get() == DeleteAction::Permanent;
                let parent = row_for_delete
                    .upgrade()
                    .and_then(|row| row.root())
                    .and_then(|root| root.downcast::<gtk::Window>().ok());

                if confirmation_for_delete.get() {
                    let count = selected_paths.len();
                    let last_two = count % 100;
                    let last_digit = count % 10;
                    let file_word = if last_two == 11 || (12..=14).contains(&last_two) {
                        "файлів"
                    } else if last_digit == 1 {
                        "файл"
                    } else if (2..=4).contains(&last_digit) {
                        "файли"
                    } else {
                        "файлів"
                    };
                    let (title, body, confirm_label) = if permanent {
                        (
                            "Видалити назавжди?",
                            format!(
                                "Буде безповоротно видалено {count} {file_word}. Відновити їх буде неможливо."
                            ),
                            "Видалити назавжди",
                        )
                    } else {
                        (
                            "Перемістити в кошик?",
                            format!("Буде переміщено до кошика {count} {file_word}."),
                            "Перемістити в кошик",
                        )
                    };
                    let dialog = adw::MessageDialog::new(
                        parent.as_ref(),
                        Some(title),
                        Some(&body),
                    );
                    dialog.add_response("cancel", "Скасувати");
                    dialog.add_response("delete", confirm_label);
                    if permanent {
                        dialog.set_response_appearance(
                            "delete",
                            adw::ResponseAppearance::Destructive,
                        );
                    }
                    dialog.set_default_response(Some("cancel"));
                    dialog.set_close_response("cancel");
                    let delete_tracks_for_confirmation = Rc::clone(&delete_tracks);
                    dialog.choose(
                        None::<&adw::gio::Cancellable>,
                        move |response| {
                            if response.as_str() == "delete" {
                                let errors =
                                    delete_tracks_for_confirmation(selected_paths, permanent);
                                present_delete_errors(parent.as_ref(), &errors);
                            }
                        },
                    );
                } else {
                    let errors = delete_tracks(selected_paths, permanent);
                    present_delete_errors(parent.as_ref(), &errors);
                }
            });

            let selection_for_context = selection_model_for_context.clone();
            let item_for_context = item_weak;
            let popover_for_context = popover.downgrade();
            let context_click = gtk::GestureClick::new();
            context_click.set_button(gtk::gdk::BUTTON_SECONDARY);
            context_click.set_propagation_phase(gtk::PropagationPhase::Capture);
            context_click.connect_pressed(move |gesture, _presses, x, y| {
                let Some(item) = item_for_context.upgrade() else {
                    return;
                };
                let position = item.position();
                if position == u32::MAX {
                    return;
                }

                // Right-clicking an unselected row selects only that row.
                // Right-clicking an already selected row preserves multi-selection.
                if !selection_for_context.is_selected(position) {
                    selection_for_context.select_item(position, true);
                }

                gesture.set_state(gtk::EventSequenceState::Claimed);
                if let Some(popover) = popover_for_context.upgrade() {
                    let pointing_to =
                        gtk::gdk::Rectangle::new(x.round() as i32, y.round() as i32, 1, 1);
                    popover.set_pointing_to(Some(&pointing_to));
                    popover.popup();
                }
            });
            row.add_controller(context_click);

            item.set_child(Some(&row));
        });

        let tracks_for_factory = Rc::clone(&tracks);
        let indices_for_factory = Rc::clone(&visible_track_indices);
        let columns_for_factory = Rc::clone(&visible_columns);
        let widths_for_factory = Rc::clone(&column_widths);
        let current_track_for_factory = Rc::clone(&current_track_path);
        let realized_rows_for_factory = Rc::clone(&realized_rows);
        factory.connect_bind(move |_, object| {
            let Some(item) = object.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let position = item.position() as usize;
            let Some(track_index) = indices_for_factory.borrow().get(position).copied() else {
                return;
            };
            let tracks = tracks_for_factory.borrow();
            let Some(track) = tracks.get(track_index) else {
                return;
            };
            let Some(row) = item
                .child()
                .and_then(|child| child.downcast::<gtk::Box>().ok())
            else {
                return;
            };
            let Some(grid) = row
                .first_child()
                .and_then(|child| child.downcast::<gtk::Grid>().ok())
            else {
                return;
            };

            while let Some(child) = grid.first_child() {
                grid.remove(&child);
            }

            row.remove_css_class("quiet-player-track-row-odd");
            row.remove_css_class("quiet-player-track-row-even");
            row.remove_css_class("quiet-player-track-row-playing");
            row.add_css_class(if position % 2 == 0 {
                "quiet-player-track-row-odd"
            } else {
                "quiet-player-track-row-even"
            });
            if current_track_for_factory.borrow().as_deref() == Some(track.path.as_path()) {
                row.add_css_class("quiet-player-track-row-playing");
            }

            let file_path = track.path.to_string_lossy();
            crate::tooltips::set_tooltip_text(&row, Some(file_path.as_ref()));
            let visible = columns_for_factory.borrow().clone();
            let widths = widths_for_factory.borrow().clone();
            for (column_index, column) in visible_specs(&visible).into_iter().enumerate() {
                let value = column_value(track, column.id);
                let label = gtk::Label::new(Some(&value));
                label.set_halign(gtk::Align::Fill);
                label.set_valign(gtk::Align::Center);
                label.set_xalign(if column.right_align { 1.0 } else { 0.0 });
                label.set_hexpand(false);
                label.set_single_line_mode(true);
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                let width = columns::column_width(column, &widths);
                label.set_max_width_chars((width / 8).max(1));
                label.set_overflow(gtk::Overflow::Hidden);
                label.set_size_request(width, -1);
                crate::tooltips::set_tooltip_text(&label, Some(&value));
                grid.attach(&label, column_index as i32, 0, 1, 1);
            }

            // Keep weak references to currently realized row widgets so the
            // playing highlight can be updated without relying on tooltips.
            let row_widget: gtk::Widget = row.clone().upcast();
            realized_rows_for_factory.borrow_mut().retain(|(_, weak)| {
                weak.upgrade()
                    .is_some_and(|existing| existing != row_widget)
            });
            realized_rows_for_factory
                .borrow_mut()
                .push((track.path.clone(), row_widget.downgrade()));
        });

        let selection_model_for_delete_action = selection_model.clone();
        let list_view = gtk::ListView::new(Some(selection_model), Some(factory));
        list_view.set_hexpand(true);
        list_view.set_vexpand(true);
        list_view.set_focusable(true);
        list_view.set_single_click_activate(false);
        list_view.add_css_class("quiet-player-track-list");

        // These non-interactive visual rows extend the table's stripe pattern
        // without adding placeholder entries to GtkListView's model.
        let row_filler = gtk::Box::new(gtk::Orientation::Vertical, 0);
        row_filler.set_hexpand(true);
        row_filler.set_vexpand(true);
        row_filler.set_halign(gtk::Align::Fill);
        row_filler.set_valign(gtk::Align::Fill);
        row_filler.set_can_target(false);
        row_filler.set_focusable(false);
        row_filler.set_visible(false);

        for position in 0..ROW_FILLER_CAPACITY {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            row.set_hexpand(true);
            row.add_css_class("quiet-player-track-row");
            row.add_css_class(if position % 2 == 0 {
                "quiet-player-track-row-odd"
            } else {
                "quiet-player-track-row-even"
            });
            row_filler.append(&row);
        }

        // A shared horizontal adjustment keeps the header aligned with the rows
        // when users enable more columns than fit in the window.
        let horizontal_adjustment = gtk::Adjustment::new(0.0, 0.0, 0.0, 1.0, 24.0, 0.0);

        let header_grid_slot: Rc<RefCell<Option<glib::WeakRef<gtk::Grid>>>> =
            Rc::new(RefCell::new(None));
        let header_scroll_slot: Rc<RefCell<Option<glib::WeakRef<gtk::ScrolledWindow>>>> =
            Rc::new(RefCell::new(None));

        let list_view_for_refresh = list_view.downgrade();
        let string_list_for_refresh = string_list.clone();
        let indices_for_refresh = Rc::clone(&visible_track_indices);
        let tracks_for_refresh = Rc::clone(&tracks);
        let search_query_for_refresh = Rc::clone(&search_query);
        let library_filter_for_refresh = Rc::clone(&library_filter);
        let columns_for_refresh = Rc::clone(&visible_columns);
        let widths_for_refresh = Rc::clone(&column_widths);
        let header_grid_for_refresh = Rc::clone(&header_grid_slot);
        let header_scroll_for_refresh = Rc::clone(&header_scroll_slot);
        let auto_width_for_refresh = Rc::clone(&auto_column_width_enabled);
        let on_columns_changed: Rc<dyn Fn()> = Rc::new(move || {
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
                let list_view = list_view_for_refresh.upgrade();
                if let (Some(header_grid), Some(header_scroll), Some(list_view)) =
                    (header_grid, header_scroll, list_view)
                {
                    apply_equal_column_widths(
                        header_scroll.width(),
                        &current_columns,
                        &widths_for_refresh,
                        &header_grid,
                        &list_view,
                    );
                }
            }
            let current_tracks = tracks_for_refresh.borrow();
            let current_query = search_query_for_refresh.borrow().clone();
            let current_filter = library_filter_for_refresh.borrow().clone();
            render_track_rows(
                &string_list_for_refresh,
                &indices_for_refresh,
                &current_tracks,
                &current_query,
                &current_filter,
            );
        });

        let list_view_for_width = list_view.downgrade();
        let columns_for_width = Rc::clone(&visible_columns);
        let on_column_width_changed: Rc<dyn Fn(&str, i32)> = Rc::new(move |column_id, width| {
            let index = columns_for_width
                .borrow()
                .iter()
                .position(|id| id.as_str() == column_id);
            let Some(index) = index else {
                return;
            };
            if let Some(list_view) = list_view_for_width.upgrade() {
                update_realized_column_width(&list_view, index, width);
            }
        });

        let tracks_for_sort = Rc::clone(&tracks);
        let search_query_for_sort = Rc::clone(&search_query);
        let library_filter_for_sort = Rc::clone(&library_filter);
        let sort_state_for_sort = Rc::clone(&sort_state);
        let string_list_for_sort = string_list.clone();
        let indices_for_sort = Rc::clone(&visible_track_indices);
        let order_revision_for_sort = Rc::clone(&order_revision);
        let ignore_articles_for_sort = Rc::clone(&ignore_articles_in_artist_sorting);
        let row_filler_for_sort = row_filler.clone();
        let on_sort_state_changed_for_sort = Rc::clone(&on_sort_state_changed);
        let on_sort_changed: Rc<dyn Fn()> = Rc::new(move || {
            let current_sort = sort_state_for_sort.borrow().clone();

            // Save all levels immediately after the user's header action.
            on_sort_state_changed_for_sort(current_sort.clone());

            let mut current_tracks = tracks_for_sort.borrow_mut();
            current_tracks.sort_by(|left, right| {
                columns::compare_tracks_for_sort_criteria_with_options(
                    left,
                    right,
                    &current_sort,
                    ignore_articles_for_sort.get(),
                )
            });
            let tracks_snapshot = current_tracks.clone();
            drop(current_tracks);
            order_revision_for_sort.set(order_revision_for_sort.get().wrapping_add(1));

            let current_query = search_query_for_sort.borrow().clone();
            let current_filter = library_filter_for_sort.borrow().clone();
            let visible_count = render_track_rows(
                &string_list_for_sort,
                &indices_for_sort,
                &tracks_snapshot,
                &current_query,
                &current_filter,
            );
            update_row_filler(&row_filler_for_sort, visible_count);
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
        let list_view_for_viewport = list_view.downgrade();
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
            if let (Some(list_view), Some(header_grid)) = (
                list_view_for_viewport.upgrade(),
                header_grid_for_viewport.upgrade(),
            ) {
                let current_columns = columns_for_viewport.borrow().clone();
                apply_equal_column_widths(
                    viewport_width,
                    &current_columns,
                    &widths_for_viewport,
                    &header_grid,
                    &list_view,
                );
            }
            glib::ControlFlow::Continue
        });
        root.append(&header_scroll);

        let separator = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        separator.set_hexpand(true);
        separator.add_css_class("quiet-player-panel-separator");
        root.append(&separator);

        let scrolled = gtk::ScrolledWindow::new();
        scrolled.set_hexpand(true);
        scrolled.set_vexpand(true);
        scrolled.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        scrolled.set_hadjustment(Some(&horizontal_adjustment));
        scrolled.set_child(Some(&list_view));
        let vertical_adjustment = scrolled.vadjustment();
        crate::list_scrolling::install_wheel_scroll_controller(
            &scrolled,
            wheel_scroll_rows,
            TRACK_ROW_HEIGHT as f64,
        );

        let tracks_for_activation = Rc::clone(&tracks);
        let indices_for_activation = Rc::clone(&visible_track_indices);
        let search_for_activation = Rc::clone(&search_query);
        let filter_for_activation = Rc::clone(&library_filter);
        let vertical_for_activation = vertical_adjustment.clone();
        let horizontal_for_activation = horizontal_adjustment.clone();
        let activate_for_view = Rc::clone(&on_track_activated);
        list_view.connect_activate(move |_, position| {
            let Some(track_index) = indices_for_activation
                .borrow()
                .get(position as usize)
                .copied()
            else {
                return;
            };
            let Some(path) = tracks_for_activation
                .borrow()
                .get(track_index)
                .map(|track| track.path.clone())
            else {
                return;
            };
            let view_state = ViewState {
                search_query: search_for_activation.borrow().clone(),
                library_filter: filter_for_activation.borrow().clone(),
                vertical_scroll: vertical_for_activation.value(),
                horizontal_scroll: horizontal_for_activation.value(),
            };
            activate_for_view(path, view_state);
        });

        let body = gtk::Overlay::new();
        body.set_hexpand(true);
        body.set_vexpand(true);
        body.set_child(Some(&scrolled));
        body.add_overlay(&row_filler);
        body.set_measure_overlay(&row_filler, false);
        body.set_clip_overlay(&row_filler, true);

        // Re-evaluate the filler when the viewport is first allocated or resized.
        // This also prevents a stale overlay from masking a newly expanded list.
        let row_filler_for_layout = row_filler.clone();
        let indices_for_layout = Rc::clone(&visible_track_indices);
        let previous_filler_layout = Rc::new(Cell::new((-1_i32, usize::MAX)));
        let previous_filler_layout_for_tick = Rc::clone(&previous_filler_layout);
        body.add_tick_callback(move |body, _frame_clock| {
            let current_layout = (body.height(), indices_for_layout.borrow().len());
            if previous_filler_layout_for_tick.replace(current_layout) != current_layout {
                update_row_filler(&row_filler_for_layout, current_layout.1);
            }
            glib::ControlFlow::Continue
        });

        let empty_hint = gtk::Label::new(Some("Сканування фонотеки…"));
        empty_hint.set_halign(gtk::Align::Center);
        empty_hint.set_valign(gtk::Align::Center);
        empty_hint.set_can_target(false);
        empty_hint.add_css_class("quiet-player-empty-hint");
        body.add_overlay(&empty_hint);

        root.append(&body);

        // Track Info writes tags to disk. Re-read the file and update the
        // shared TrackList model, visible rows, sorting, filters and SideBar.
        let tracks_for_info_update = Rc::clone(&tracks);
        let sort_for_info_update = Rc::clone(&sort_state);
        let ignore_articles_for_info_update = Rc::clone(&ignore_articles_in_artist_sorting);
        let revision_for_info_update = Rc::clone(&order_revision);
        let string_list_for_info_update = string_list.clone();
        let indices_for_info_update = Rc::clone(&visible_track_indices);
        let query_for_info_update = Rc::clone(&search_query);
        let filter_for_info_update = Rc::clone(&library_filter);
        let row_filler_for_info_update = row_filler.clone();
        let empty_hint_for_info_update = empty_hint.clone();
        let scanning_for_info_update = Rc::clone(&scanning);
        let on_tracks_updated_for_info = Rc::clone(&on_tracks_updated);
        let on_track_updated: crate::track_info::TrackInfoUpdateCallback = Rc::new(move |path| {
            let updated_track = crate::media::library::read_track_info(path);
            let mut current_tracks = tracks_for_info_update.borrow_mut();
            let Some(existing) = current_tracks
                .iter_mut()
                .find(|candidate| candidate.path == updated_track.path)
            else {
                return;
            };
            *existing = updated_track;

            let sort_criteria = sort_for_info_update.borrow().clone();
            if !sort_criteria.is_empty() {
                current_tracks.sort_by(|left, right| {
                    columns::compare_tracks_for_sort_criteria_with_options(
                        left,
                        right,
                        &sort_criteria,
                        ignore_articles_for_info_update.get(),
                    )
                });
            }
            let tracks_snapshot = current_tracks.clone();
            drop(current_tracks);

            revision_for_info_update.set(revision_for_info_update.get().wrapping_add(1));
            let query = query_for_info_update.borrow().clone();
            let filter = filter_for_info_update.borrow().clone();
            let visible_count = render_track_rows(
                &string_list_for_info_update,
                &indices_for_info_update,
                &tracks_snapshot,
                &query,
                &filter,
            );
            update_row_filler(&row_filler_for_info_update, visible_count);

            if !scanning_for_info_update.get() {
                if tracks_snapshot.is_empty() {
                    empty_hint_for_info_update.set_text("У доданих теках не знайдено аудіофайлів");
                    empty_hint_for_info_update.set_visible(true);
                } else if visible_count == 0 {
                    if !matches!(filter, SidebarSelection::All) {
                        empty_hint_for_info_update
                            .set_text("У вибраному розділі нічого не знайдено");
                    } else {
                        empty_hint_for_info_update.set_text("За запитом нічого не знайдено");
                    }
                    empty_hint_for_info_update.set_visible(true);
                } else {
                    empty_hint_for_info_update.set_visible(false);
                }
            }

            on_tracks_updated_for_info(tracks_snapshot);
        });
        *track_info_update_slot.borrow_mut() = Some(on_track_updated);

        let tracks_for_delete_action = Rc::clone(&tracks);
        let revision_for_delete_action = Rc::clone(&order_revision);
        let string_list_for_delete_action = string_list.clone();
        let indices_for_delete_action = Rc::clone(&visible_track_indices);
        let query_for_delete_action = Rc::clone(&search_query);
        let filter_for_delete_action = Rc::clone(&library_filter);
        let row_filler_for_delete_action = row_filler.clone();
        let empty_hint_for_delete_action = empty_hint.clone();
        let scanning_for_delete_action = Rc::clone(&scanning);
        let selection_for_delete_action = selection_model_for_delete_action;
        let on_tracks_updated_for_delete = Rc::clone(&on_tracks_updated);
        let delete_tracks_action: Rc<dyn Fn(Vec<PathBuf>, bool) -> Vec<String>> =
            Rc::new(move |paths, permanently| {
                if scanning_for_delete_action.get() {
                    return Vec::new();
                }

                let mut removed_paths = HashSet::new();
                let mut errors = Vec::new();
                for path in paths {
                    let result = if !path.exists() {
                        Ok(())
                    } else if permanently {
                        std::fs::remove_file(&path).map_err(|error| error.to_string())
                    } else {
                        adw::gio::File::for_path(&path)
                            .trash(None::<&adw::gio::Cancellable>)
                            .map(|_| ())
                            .map_err(|error| error.to_string())
                    };

                    match result {
                        Ok(()) => {
                            removed_paths.insert(path);
                        }
                        Err(error) => {
                            errors.push(format!("{}: {error}", path.display()));
                        }
                    }
                }

                if removed_paths.is_empty() {
                    return errors;
                }

                let mut current_tracks = tracks_for_delete_action.borrow_mut();
                current_tracks.retain(|track| !removed_paths.contains(&track.path));
                let tracks_snapshot = current_tracks.clone();
                drop(current_tracks);

                selection_for_delete_action.unselect_all();
                revision_for_delete_action.set(revision_for_delete_action.get().wrapping_add(1));
                let query = query_for_delete_action.borrow().clone();
                let filter = filter_for_delete_action.borrow().clone();
                let visible_count = render_track_rows(
                    &string_list_for_delete_action,
                    &indices_for_delete_action,
                    &tracks_snapshot,
                    &query,
                    &filter,
                );
                update_row_filler(&row_filler_for_delete_action, visible_count);

                if tracks_snapshot.is_empty() {
                    empty_hint_for_delete_action
                        .set_text("У доданих теках не знайдено аудіофайлів");
                    empty_hint_for_delete_action.set_visible(true);
                } else if visible_count == 0 {
                    if !matches!(filter, SidebarSelection::All) {
                        empty_hint_for_delete_action
                            .set_text("У вибраному розділі нічого не знайдено");
                    } else {
                        empty_hint_for_delete_action.set_text("За запитом нічого не знайдено");
                    }
                    empty_hint_for_delete_action.set_visible(true);
                } else {
                    empty_hint_for_delete_action.set_visible(false);
                }

                on_tracks_updated_for_delete(tracks_snapshot);
                errors
            });
        *delete_tracks_slot.borrow_mut() = Some(delete_tracks_action);

        Self {
            root,
            list_view,
            vertical_adjustment,
            horizontal_adjustment,
            pending_reveal_path,
            pending_view_restore,
            row_filler,
            string_list,
            visible_track_indices,
            realized_rows,
            empty_hint,
            tracks,
            search_query,
            library_filter,
            scanning,
            current_track_path,
            visible_columns,
            column_widths,
            header,
            header_scroll,
            auto_column_width_enabled,
            sort_state,
            ignore_articles_in_artist_sorting,
            order_revision,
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
        set_realized_track_grid_homogeneous(&self.list_view, enabled);

        if enabled {
            let visible = self.visible_columns.borrow().clone();
            apply_equal_column_widths(
                self.header_scroll.width(),
                &visible,
                &self.column_widths,
                self.header.grid(),
                &self.list_view,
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
            update_realized_column_width(
                &self.list_view,
                index,
                columns::column_width(column, &widths),
            );
        }
    }

    pub fn sort_state(&self) -> SortState {
        self.sort_state.borrow().clone()
    }

    // quiet-player-persist-library-view-v1
    pub fn capture_view_state(&self) -> ViewState {
        ViewState {
            search_query: self.search_query.borrow().clone(),
            library_filter: self.library_filter.borrow().clone(),
            vertical_scroll: self.vertical_adjustment.value(),
            horizontal_scroll: self.horizontal_adjustment.value(),
        }
    }

    pub fn is_scanning(&self) -> bool {
        self.scanning.get()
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
        self.scanning.set(true);
        update_row_filler(&self.row_filler, 0);
        self.order_revision
            .set(self.order_revision.get().wrapping_add(1));
        self.tracks.borrow_mut().clear();
        self.visible_track_indices.borrow_mut().clear();
        self.string_list.splice(0, self.string_list.n_items(), &[]);
        self.empty_hint.set_text("Сканування фонотеки…");
        self.empty_hint.set_visible(true);
    }

    pub fn set_scan_progress(&self, message: &str) {
        if self.scanning.get() {
            self.empty_hint.set_text(message);
            self.empty_hint.set_visible(true);
        }
    }

    pub fn set_search_query(&self, query: &str) {
        let query = query.trim().to_owned();
        if *self.search_query.borrow() == query {
            return;
        }
        *self.search_query.borrow_mut() = query.clone();

        // Keep the scanning message visible until the background scan completes.
        if self.scanning.get() {
            return;
        }

        let tracks = self.tracks.borrow();
        let current_filter = self.library_filter.borrow().clone();
        let visible_count = render_track_rows(
            &self.string_list,
            &self.visible_track_indices,
            tracks.as_slice(),
            &query,
            &current_filter,
        );
        update_row_filler(&self.row_filler, visible_count);
        self.update_empty_hint(tracks.len(), visible_count);
    }

    pub fn set_library_filter(&self, selection: SidebarSelection) {
        let selection = match selection {
            SidebarSelection::Tags(filters) => SidebarSelection::Tags(
                filters
                    .into_iter()
                    .map(|mut filter| {
                        filter.value = filter.value.trim().to_owned();
                        filter
                    })
                    .collect(),
            ),
            other => other,
        };
        if *self.library_filter.borrow() == selection {
            return;
        }
        *self.library_filter.borrow_mut() = selection.clone();

        if self.scanning.get() {
            return;
        }

        let tracks = self.tracks.borrow();
        let query = self.search_query.borrow().clone();
        let visible_count = render_track_rows(
            &self.string_list,
            &self.visible_track_indices,
            tracks.as_slice(),
            &query,
            &selection,
        );
        update_row_filler(&self.row_filler, visible_count);
        self.update_empty_hint(tracks.len(), visible_count);
    }

    /// Clears transient filters and scrolls the current playing track into view.
    /// If the library scan is still running, the target is applied when it completes.
    pub fn reveal_track(&self, path: &Path) {
        *self.search_query.borrow_mut() = String::new();
        *self.library_filter.borrow_mut() = SidebarSelection::All;

        if self.scanning.get() {
            *self.pending_reveal_path.borrow_mut() = Some(path.to_path_buf());
            return;
        }

        let tracks = self.tracks.borrow();
        let visible_count = render_track_rows(
            &self.string_list,
            &self.visible_track_indices,
            tracks.as_slice(),
            "",
            &SidebarSelection::All,
        );
        update_row_filler(&self.row_filler, visible_count);
        self.update_empty_hint(tracks.len(), visible_count);
        drop(tracks);
        self.scroll_to_track(path);
    }

    fn scroll_to_track(&self, path: &Path) {
        let position = {
            let tracks = self.tracks.borrow();
            let visible_indices = self.visible_track_indices.borrow();
            visible_indices.iter().position(|track_index| {
                tracks
                    .get(*track_index)
                    .is_some_and(|track| track.path.as_path() == path)
            })
        };
        let Some(position) = position else {
            return;
        };

        let visible_count = self.visible_track_indices.borrow().len();
        let expected_content_height = visible_count as f64 * TRACK_ROW_HEIGHT as f64;
        let adjustment = self.vertical_adjustment.clone();
        let attempts = Rc::new(Cell::new(0_u16));
        self.list_view
            .add_tick_callback(move |_list_view, _frame_clock| {
                let attempt = attempts.get().saturating_add(1);
                attempts.set(attempt);
                let upper = adjustment.upper();
                let page_size = adjustment.page_size();

                // Wait for GtkListView to publish the new full content height after filtering.
                if expected_content_height > page_size
                    && upper + 1.0 < expected_content_height
                    && attempt < 120
                {
                    return glib::ControlFlow::Continue;
                }

                adjustment.set_value(centered_track_scroll_value(position, page_size, upper));
                glib::ControlFlow::Break
            });
    }

    /// Restores the library view that was active when the current playback began.
    pub fn restore_view_state(&self, view: &ViewState) {
        *self.search_query.borrow_mut() = view.search_query.clone();
        let library_filter = self.library_filter.borrow().clone();

        if self.scanning.get() {
            let mut pending = view.clone();
            pending.library_filter = library_filter;
            *self.pending_view_restore.borrow_mut() = Some(pending);
            return;
        }

        let tracks = self.tracks.borrow();
        let visible_count = render_track_rows(
            &self.string_list,
            &self.visible_track_indices,
            tracks.as_slice(),
            &view.search_query,
            &library_filter,
        );
        update_row_filler(&self.row_filler, visible_count);
        self.update_empty_hint(tracks.len(), visible_count);
        drop(tracks);
        self.restore_scroll_position(view, visible_count);
    }

    fn restore_scroll_position(&self, view: &ViewState, visible_count: usize) {
        let vertical = self.vertical_adjustment.clone();
        let horizontal = self.horizontal_adjustment.clone();
        let vertical_value = view.vertical_scroll;
        let horizontal_value = view.horizontal_scroll;
        let expected_height = visible_count as f64 * TRACK_ROW_HEIGHT as f64;
        let attempts = Rc::new(Cell::new(0_u16));
        self.list_view
            .add_tick_callback(move |_list_view, _frame_clock| {
                let attempt = attempts.get().saturating_add(1);
                attempts.set(attempt);
                let page_size = vertical.page_size();
                if expected_height > page_size
                    && vertical.upper() + 1.0 < expected_height
                    && attempt < 120
                {
                    return glib::ControlFlow::Continue;
                }

                let vertical_max = (vertical.upper() - vertical.page_size()).max(0.0);
                let horizontal_max = (horizontal.upper() - horizontal.page_size()).max(0.0);
                vertical.set_value(vertical_value.clamp(0.0, vertical_max));
                horizontal.set_value(horizontal_value.clamp(0.0, horizontal_max));
                glib::ControlFlow::Break
            });
    }

    fn update_empty_hint(&self, total_count: usize, visible_count: usize) {
        if self.scanning.get() {
            return;
        }

        if total_count == 0 {
            self.empty_hint
                .set_text("У доданих теках не знайдено аудіофайлів");
            self.empty_hint.set_visible(true);
        } else if visible_count == 0 {
            if !matches!(&*self.library_filter.borrow(), SidebarSelection::All) {
                self.empty_hint
                    .set_text("У вибраному розділі нічого не знайдено");
            } else {
                self.empty_hint.set_text("За запитом нічого не знайдено");
            }
            self.empty_hint.set_visible(true);
        } else {
            self.empty_hint.set_visible(false);
        }
    }

    pub fn set_current_track(&self, path: Option<&Path>) {
        let path = path.map(Path::to_path_buf);
        let mut current_track_path = self.current_track_path.borrow_mut();
        if *current_track_path == path {
            return;
        }
        *current_track_path = path.clone();
        drop(current_track_path);

        update_playing_rows(&self.realized_rows, path.as_deref());
    }

    pub fn set_ignore_articles_in_artist_sorting(&self, enabled: bool) {
        if self.ignore_articles_in_artist_sorting.replace(enabled) == enabled {
            return;
        }

        // A scan in progress will apply the current preference when its result arrives.
        if self.scanning.get() {
            return;
        }

        let sort_criteria = self.sort_state.borrow().clone();
        if sort_criteria.is_empty() {
            return;
        }

        let mut current_tracks = self.tracks.borrow_mut();
        current_tracks.sort_by(|left, right| {
            columns::compare_tracks_for_sort_criteria_with_options(
                left,
                right,
                &sort_criteria,
                enabled,
            )
        });
        let tracks_snapshot = current_tracks.clone();
        drop(current_tracks);

        self.order_revision
            .set(self.order_revision.get().wrapping_add(1));
        let query = self.search_query.borrow().clone();
        let filter = self.library_filter.borrow().clone();
        let visible_count = render_track_rows(
            &self.string_list,
            &self.visible_track_indices,
            &tracks_snapshot,
            &query,
            &filter,
        );
        update_row_filler(&self.row_filler, visible_count);
        self.update_empty_hint(tracks_snapshot.len(), visible_count);
    }

    pub fn set_tracks(&self, tracks: &[TrackInfo]) {
        self.scanning.set(false);
        let mut sorted_tracks = tracks.to_vec();
        let sort_criteria = self.sort_state.borrow().clone();
        if !sort_criteria.is_empty() {
            sorted_tracks.sort_by(|left, right| {
                columns::compare_tracks_for_sort_criteria_with_options(
                    left,
                    right,
                    &sort_criteria,
                    self.ignore_articles_in_artist_sorting.get(),
                )
            });
        }

        *self.tracks.borrow_mut() = sorted_tracks.clone();
        self.order_revision
            .set(self.order_revision.get().wrapping_add(1));
        let search_query = self.search_query.borrow().clone();
        let library_filter = self.library_filter.borrow().clone();
        let visible_count = render_track_rows(
            &self.string_list,
            &self.visible_track_indices,
            &sorted_tracks,
            &search_query,
            &library_filter,
        );
        update_row_filler(&self.row_filler, visible_count);
        self.update_empty_hint(sorted_tracks.len(), visible_count);
        if let Some(view) = self.pending_view_restore.borrow_mut().take() {
            let visible_count = self.visible_track_indices.borrow().len();
            self.restore_scroll_position(&view, visible_count);
        }
        if let Some(path) = self.pending_reveal_path.borrow_mut().take() {
            self.scroll_to_track(&path);
        }
    }
}

fn centered_track_scroll_value(position: usize, page_size: f64, upper: f64) -> f64 {
    let row_height = TRACK_ROW_HEIGHT as f64;
    let desired = position as f64 * row_height - (page_size - row_height) / 2.0;
    desired.clamp(0.0, (upper - page_size).max(0.0))
}

#[cfg(test)]
mod centered_track_scroll_tests {
    use super::centered_track_scroll_value;

    #[test]
    fn playing_track_is_centered_when_scroll_range_allows_it() {
        assert_eq!(centered_track_scroll_value(10, 200.0, 1_000.0), 257.0);
    }

    #[test]
    fn scroll_position_is_clamped_at_both_ends() {
        assert_eq!(centered_track_scroll_value(0, 200.0, 1_000.0), 0.0);
        assert_eq!(centered_track_scroll_value(100, 200.0, 1_000.0), 800.0);
    }
}

fn row_filler_is_needed(visible_count: usize, viewport_height: i32) -> bool {
    if visible_count == 0 {
        return false;
    }

    // Before the first allocation, keep the existing filler state. The layout
    // tick below recalculates it as soon as the Overlay receives its real size.
    if viewport_height <= 0 {
        return true;
    }

    let tracks_height = visible_count.saturating_mul(TRACK_ROW_HEIGHT as usize);
    tracks_height < viewport_height as usize
}

fn update_row_filler(row_filler: &gtk::Box, visible_count: usize) {
    let viewport_height = row_filler
        .parent()
        .map(|parent| parent.height())
        .unwrap_or(0);

    if !row_filler_is_needed(visible_count, viewport_height) {
        // Never leave the overlay above a full or scrollable track list.
        // Reset the margin too, so a later short filter starts from a clean state.
        row_filler.set_visible(false);
        row_filler.set_margin_top(0);
        return;
    }

    let offset = visible_count
        .saturating_mul(TRACK_ROW_HEIGHT as usize)
        .min(i32::MAX as usize) as i32;
    row_filler.set_margin_top(offset);
    row_filler.set_visible(true);

    // The first real row uses the odd stripe. Continue that exact sequence
    // after the current number of visible tracks.
    let mut index = 0usize;
    let mut child = row_filler.first_child();
    while let Some(row) = child {
        child = row.next_sibling();
        row.remove_css_class("quiet-player-track-row-odd");
        row.remove_css_class("quiet-player-track-row-even");
        let is_odd = (visible_count % 2 + index % 2) % 2 == 0;
        row.add_css_class(if is_odd {
            "quiet-player-track-row-odd"
        } else {
            "quiet-player-track-row-even"
        });
        index += 1;
    }
}

#[cfg(test)]
mod row_filler_visibility_tests {
    use super::{row_filler_is_needed, TRACK_ROW_HEIGHT};

    #[test]
    fn short_filtered_lists_keep_the_stripe_filler() {
        let viewport_height = 700;
        for visible_count in [3, 5, 8] {
            assert!(row_filler_is_needed(visible_count, viewport_height));
        }
    }

    #[test]
    fn full_or_scrollable_lists_hide_the_overlay_filler() {
        let viewport_height = TRACK_ROW_HEIGHT * 8;
        assert!(!row_filler_is_needed(8, viewport_height));
        assert!(!row_filler_is_needed(9, viewport_height));
        assert!(!row_filler_is_needed(10_000, viewport_height));
    }

    #[test]
    fn zero_tracks_hide_the_filler_but_unallocated_viewports_are_deferred() {
        assert!(!row_filler_is_needed(0, 700));
        assert!(row_filler_is_needed(3, 0));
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

fn apply_equal_column_widths(
    viewport_width: i32,
    visible_columns: &[String],
    column_widths: &Rc<RefCell<HashMap<String, i32>>>,
    header_grid: &gtk::Grid,
    list_view: &gtk::ListView,
) {
    let count = visible_columns.len() as i32;
    if count == 0 || viewport_width <= 0 {
        return;
    }

    // CSS applies 12 px margins to both sides of the header and track-row grids.
    // Measure the allocated cells so CSS border-spacing drives the gap calculation.
    const HORIZONTAL_MARGINS: i32 = 24;
    let column_spacing = if count > 1 {
        let first_bounds = header_grid
            .child_at(0, 0)
            .and_then(|cell| cell.compute_bounds(header_grid));
        let second_bounds = header_grid
            .child_at(1, 0)
            .and_then(|cell| cell.compute_bounds(header_grid));
        let (Some(first), Some(second)) = (first_bounds, second_bounds) else {
            return;
        };
        (second.x() - first.x() - first.width()).round().max(0.0) as i32
    } else {
        0
    };
    let gaps = column_spacing * count.saturating_sub(1);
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
        update_realized_column_width(list_view, index, columns::column_width(column, &widths));
    }
}

fn update_realized_column_width(list_view: &gtk::ListView, column_index: usize, width: i32) {
    fn visit(widget: &gtk::Widget, column_index: usize, width: i32) {
        if widget.has_css_class("quiet-player-track-row") {
            if let Some(grid) = widget
                .first_child()
                .and_then(|child| child.downcast::<gtk::Grid>().ok())
            {
                if let Some(label) = grid
                    .child_at(column_index as i32, 0)
                    .and_then(|cell| cell.downcast::<gtk::Label>().ok())
                {
                    label.set_size_request(width, -1);
                    label.set_max_width_chars((width / 8).max(1));
                }
            }
        }

        let mut child = widget.first_child();
        while let Some(current) = child {
            child = current.next_sibling();
            visit(&current, column_index, width);
        }
    }

    visit(list_view.upcast_ref(), column_index, width);
}

fn set_realized_track_grid_homogeneous(list_view: &gtk::ListView, homogeneous: bool) {
    fn visit(widget: &gtk::Widget, homogeneous: bool) {
        if widget.has_css_class("quiet-player-track-row-grid") {
            if let Ok(grid) = widget.clone().downcast::<gtk::Grid>() {
                grid.set_column_homogeneous(homogeneous);
            }
        }

        let mut child = widget.first_child();
        while let Some(current) = child {
            child = current.next_sibling();
            visit(&current, homogeneous);
        }
    }

    visit(list_view.upcast_ref(), homogeneous);
}

fn update_playing_rows(
    realized_rows: &Rc<RefCell<Vec<(PathBuf, glib::WeakRef<gtk::Widget>)>>>,
    current_track_path: Option<&Path>,
) {
    realized_rows.borrow_mut().retain(|(row_path, weak)| {
        let Some(widget) = weak.upgrade() else {
            return false;
        };
        if current_track_path == Some(row_path.as_path()) {
            widget.add_css_class("quiet-player-track-row-playing");
        } else {
            widget.remove_css_class("quiet-player-track-row-playing");
        }
        true
    });
}

fn search_terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

#[cfg(test)]
fn track_matches_search(track: &TrackInfo, query: &str) -> bool {
    track_matches_terms(track, &search_terms(query))
}

fn track_matches_library_filter(track: &TrackInfo, filters: &[TagFilter]) -> bool {
    filters.iter().all(|filter| filter.matches(track))
}

fn track_matches_alphabet_initial(
    track: &TrackInfo,
    tag: AudioTag,
    initial: &str,
    ignore_articles: bool,
) -> bool {
    let value = tag.value_for(track).unwrap_or_default();
    let track_initial = if value.trim().is_empty() {
        Some("!".to_owned())
    } else {
        artist_initial_for_sort(&value, ignore_articles && tag.is_artist_name())
    };
    track_initial.as_deref() == Some(initial)
}

fn track_matches_terms(track: &TrackInfo, terms: &[String]) -> bool {
    if terms.is_empty() {
        return true;
    }

    let mut searchable = String::new();
    let mut push_value = |value: &str| {
        if !value.is_empty() {
            searchable.push_str(value);
            searchable.push(' ');
        }
    };

    push_value(&track.title);
    push_value(&track.artist);
    push_value(&track.album);
    push_value(&track.duration);
    let path = track.path.to_string_lossy();
    push_value(path.as_ref());
    if let Some(number) = track.track_number {
        push_value("track");
        push_value(&number.to_string());
    }
    if let Some(number) = track.disc_number {
        push_value("disc");
        push_value(&number.to_string());
    }
    for value in track.metadata.values() {
        push_value(value);
    }

    let searchable = searchable.to_lowercase();
    terms.iter().all(|term| searchable.contains(term.as_str()))
}

fn render_track_rows(
    string_list: &gtk::StringList,
    visible_track_indices: &Rc<RefCell<Vec<usize>>>,
    tracks: &[TrackInfo],
    search_query: &str,
    library_filter: &SidebarSelection,
) -> usize {
    let terms = search_terms(search_query);
    let indices: Vec<usize> = match library_filter {
        SidebarSelection::All => tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| track_matches_terms(track, &terms))
            .map(|(index, _)| index)
            .collect(),
        SidebarSelection::Tags(filters) => tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| track_matches_library_filter(track, filters))
            .filter(|(_, track)| track_matches_terms(track, &terms))
            .map(|(index, _)| index)
            .collect(),
        SidebarSelection::Initial {
            tag,
            initial,
            ignore_articles,
        } => tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| {
                track_matches_alphabet_initial(track, *tag, initial, *ignore_articles)
            })
            .filter(|(_, track)| track_matches_terms(track, &terms))
            .map(|(index, _)| index)
            .collect(),
        SidebarSelection::OrderedPaths(paths) => {
            let by_path: HashMap<PathBuf, usize> = tracks
                .iter()
                .enumerate()
                .map(|(index, track)| (track.path.clone(), index))
                .collect();
            paths
                .iter()
                .filter_map(|path| by_path.get(path).copied())
                .filter(|index| track_matches_terms(&tracks[*index], &terms))
                .collect()
        }
    };

    // Store the backing indices before notifying GListModel. GTK can bind
    // visible list items synchronously in response to the splice operation.
    *visible_track_indices.borrow_mut() = indices.clone();
    let item_values: Vec<String> = indices
        .iter()
        .map(|index| tracks[*index].path.to_string_lossy().into_owned())
        .collect();
    let item_refs: Vec<&str> = item_values.iter().map(String::as_str).collect();
    string_list.splice(0, string_list.n_items(), &item_refs);

    indices.len()
}

#[cfg(test)]
mod search_tests {
    use super::{
        track_matches_alphabet_initial, track_matches_library_filter, track_matches_search,
    };
    use crate::media::library::TrackInfo;
    use crate::sidebar_template::{AudioTag, TagFilter};
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn sample_track() -> TrackInfo {
        let mut metadata = HashMap::new();
        metadata.insert("genre".to_owned(), "Alternative Rock".to_owned());
        metadata.insert("year_date".to_owned(), "2000".to_owned());

        TrackInfo {
            path: PathBuf::from("/music/Coldplay/Parachutes/Yellow.flac"),
            title: "Yellow".to_owned(),
            artist: "Coldplay".to_owned(),
            album: "Parachutes".to_owned(),
            track_number: Some(4),
            disc_number: Some(1),
            metadata,
            duration: "4:29".to_owned(),
        }
    }

    #[test]
    fn arbitrary_sidebar_tag_filters_are_combined_with_and_semantics() {
        let track = sample_track();
        assert!(track_matches_library_filter(
            &track,
            &[
                TagFilter::new(AudioTag::AlbumArtist, "Coldplay"),
                TagFilter::new(AudioTag::Album, "Parachutes"),
                TagFilter::new(AudioTag::Genre, "Alternative Rock"),
            ],
        ));
        assert!(!track_matches_library_filter(
            &track,
            &[
                TagFilter::new(AudioTag::AlbumArtist, "Coldplay"),
                TagFilter::new(AudioTag::Album, "A Rush of Blood"),
            ],
        ));
        assert!(!track_matches_library_filter(
            &track,
            &[TagFilter::new(AudioTag::Genre, "Jazz")],
        ));
    }

    #[test]
    fn album_artist_filter_falls_back_to_track_artist() {
        let track = sample_track();
        assert!(track_matches_library_filter(
            &track,
            &[TagFilter::new(AudioTag::AlbumArtist, "Coldplay")],
        ));
    }

    #[test]
    fn album_artist_filter_prefers_album_artist_metadata_when_available() {
        let mut track = sample_track();
        track
            .metadata
            .insert("album_artist".to_owned(), "Coldplay Group".to_owned());
        assert!(track_matches_library_filter(
            &track,
            &[TagFilter::new(AudioTag::AlbumArtist, "Coldplay Group")],
        ));
        assert!(!track_matches_library_filter(
            &track,
            &[TagFilter::new(AudioTag::AlbumArtist, "Coldplay")],
        ));
    }

    #[test]
    fn alphabet_filter_matches_a_regular_root_initial() {
        let track = sample_track();
        assert!(track_matches_alphabet_initial(
            &track,
            AudioTag::AlbumArtist,
            "C",
            false,
        ));
        assert!(track_matches_alphabet_initial(
            &track,
            AudioTag::Album,
            "P",
            false,
        ));
        assert!(!track_matches_alphabet_initial(
            &track,
            AudioTag::Album,
            "A",
            false,
        ));
    }

    #[test]
    fn alphabet_filter_uses_artist_fallback_and_article_preference() {
        let mut track = sample_track();
        track
            .metadata
            .insert("album_artist".to_owned(), "The Beatles".to_owned());
        assert!(track_matches_alphabet_initial(
            &track,
            AudioTag::AlbumArtist,
            "B",
            true,
        ));
        assert!(!track_matches_alphabet_initial(
            &track,
            AudioTag::AlbumArtist,
            "T",
            true,
        ));
        assert!(track_matches_alphabet_initial(
            &track,
            AudioTag::AlbumArtist,
            "T",
            false,
        ));
    }

    #[test]
    fn alphabet_filter_places_missing_root_values_under_unknown_initial() {
        let mut track = sample_track();
        track.metadata.remove("genre");
        assert!(track_matches_alphabet_initial(
            &track,
            AudioTag::Genre,
            "!",
            false,
        ));
        assert!(!track_matches_alphabet_initial(
            &track,
            AudioTag::Genre,
            "A",
            false,
        ));
    }

    #[test]
    fn empty_query_matches_every_track() {
        assert!(track_matches_search(&sample_track(), "  \t"));
    }

    #[test]
    fn query_is_case_insensitive_and_can_match_across_fields() {
        assert!(track_matches_search(&sample_track(), "cOLDplay PARACHUTES"));
    }

    #[test]
    fn every_query_word_must_match() {
        assert!(!track_matches_search(
            &sample_track(),
            "Coldplay nonexistent"
        ));
    }

    #[test]
    fn path_format_duration_numbers_and_metadata_are_searchable() {
        let track = sample_track();
        assert!(track_matches_search(&track, "yellow flac"));
        assert!(track_matches_search(&track, "track 4"));
        assert!(track_matches_search(&track, "disc 1"));
        assert!(track_matches_search(&track, "4:29"));
        assert!(track_matches_search(&track, "alternative rock 2000"));
    }

    #[test]
    fn unicode_case_is_ignored() {
        let mut track = sample_track();
        track.title = "Київ".to_owned();
        assert!(track_matches_search(&track, "КИЇВ"));
    }
}
