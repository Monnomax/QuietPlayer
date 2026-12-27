use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;

use crate::playback::{PlaybackQueue, QueuedTrack};

#[derive(Clone)]
pub(crate) struct QueuePopover {
    button: gtk::MenuButton,
    popover: gtk::Popover,
    content: gtk::Box,
    queue: Rc<RefCell<PlaybackQueue>>,
    on_queue_refresh: Rc<dyn Fn(Option<gtk::Widget>, bool)>,
}

impl QueuePopover {
    pub(crate) fn new(
        queue: Rc<RefCell<PlaybackQueue>>,
        on_queue_refresh: Rc<dyn Fn(Option<gtk::Widget>, bool)>,
    ) -> Self {
        let icon_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("data/icons/hicolor/scalable/actions/playback-menu-symbolic.svg");
        let image = gtk::Image::from_file(icon_path);
        image.set_pixel_size(16);
        image.add_css_class("quiet-player-settings-icon");

        let button = gtk::MenuButton::new();
        button.set_child(Some(&image));
        button.set_has_frame(false);
        button.set_focusable(false);
        button.set_valign(gtk::Align::Center);
        button.set_visible(false);
        button.add_css_class("flat");
        button.add_css_class("quiet-player-settings-button");
        button.add_css_class("quiet-player-queue-button");
        crate::tooltips::set_tooltip_text(&button, Some("Черга відтворення"));

        let popover = gtk::Popover::new();
        popover.add_css_class("quiet-player-popup");
        popover.set_position(gtk::PositionType::Top);
        popover.set_has_arrow(true);
        popover.set_autohide(true);

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.add_css_class("quiet-player-popup-content");
        content.add_css_class("quiet-player-queue-popover");
        popover.set_child(Some(&content));
        button.set_popover(Some(&popover));

        let queue_for_show = Rc::clone(&queue);
        let button_for_show = button.clone();
        let popover_for_show = popover.clone();
        let content_for_show = content.clone();
        let on_queue_refresh_for_show = Rc::clone(&on_queue_refresh);
        popover.connect_show(move |_| {
            refresh_content(
                &queue_for_show,
                &button_for_show,
                &popover_for_show,
                &content_for_show,
                &on_queue_refresh_for_show,
                false,
            );
        });

        let result = Self {
            button,
            popover,
            content,
            queue,
            on_queue_refresh,
        };
        result.refresh();
        result
    }

    pub(crate) fn widget(&self) -> &gtk::MenuButton {
        &self.button
    }

    pub(crate) fn refresh(&self) {
        refresh_content(
            &self.queue,
            &self.button,
            &self.popover,
            &self.content,
            &self.on_queue_refresh,
            false,
        );
    }
}

fn refresh_content(
    queue: &Rc<RefCell<PlaybackQueue>>,
    button: &gtk::MenuButton,
    popover: &gtk::Popover,
    content: &gtk::Box,
    on_queue_refresh: &Rc<dyn Fn(Option<gtk::Widget>, bool)>,
    force_clear_search_focus: bool,
) {
    let button_was_visible = button.is_visible();
    let popover_was_open = popover.is_visible();
    let focus_before_refresh = if button_was_visible || popover_was_open {
        button
            .root()
            .and_then(|root| root.downcast::<gtk::Window>().ok())
            .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window))
    } else {
        None
    };
    // Explicit user actions clear SearchEntry focus before GTK destroys and
    // rebuilds popover children, preventing even a one-frame caret flash.
    if force_clear_search_focus {
        on_queue_refresh(None, true);
    }
    // Explicit queue actions count as clicks outside SearchEntry.
    // Automatic refreshes preserve the previously focused widget.
    while let Some(child) = content.first_child() {
        content.remove(&child);
    }

    let queued_tracks = queue.borrow().queued_tracks();
    if queued_tracks.is_empty() {
        button.set_visible(false);
        popover.popdown();
        if (button_was_visible || popover_was_open) && !force_clear_search_focus {
            on_queue_refresh(focus_before_refresh, false);
        }
        return;
    }
    button.set_visible(true);

    let scrolled = gtk::ScrolledWindow::new();
    scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    scrolled.set_max_content_height(360);
    scrolled.set_propagate_natural_height(true);
    scrolled.add_css_class("quiet-player-queue-scroll");

    let rows = gtk::Box::new(gtk::Orientation::Vertical, 0);
    rows.add_css_class("quiet-player-queue-rows");
    for queued_track in queued_tracks {
        let row = build_track_row(
            queue,
            button,
            popover,
            content,
            on_queue_refresh,
            &queued_track,
        );
        rows.append(&row);
    }
    scrolled.set_child(Some(&rows));
    content.append(&scrolled);

    let separator = gtk::Separator::new(gtk::Orientation::Horizontal);
    separator.add_css_class("quiet-player-popup-separator");
    content.append(&separator);

    let clear_button = gtk::Button::new();
    let clear_label = gtk::Label::new(Some("Очистити чергу"));
    clear_label.set_xalign(0.0);
    clear_label.set_hexpand(true);
    clear_button.set_child(Some(&clear_label));
    clear_button.set_has_frame(false);
    clear_button.set_halign(gtk::Align::Fill);
    clear_button.add_css_class("flat");
    clear_button.add_css_class("quiet-player-popup-item");
    crate::tooltips::set_tooltip_text(&clear_button, Some("Очистити чергу відтворення"));

    let queue_for_clear = Rc::clone(queue);
    let button_for_clear = button.clone();
    let popover_for_clear = popover.clone();
    let content_for_clear = content.clone();
    let on_queue_refresh_for_clear = Rc::clone(on_queue_refresh);
    clear_button.connect_clicked(move |_| {
        queue_for_clear.borrow_mut().clear_manual_queue();
        refresh_content(
            &queue_for_clear,
            &button_for_clear,
            &popover_for_clear,
            &content_for_clear,
            &on_queue_refresh_for_clear,
            true,
        );
    });
    content.append(&clear_button);
    if popover_was_open && !force_clear_search_focus {
        on_queue_refresh(focus_before_refresh, false);
    }
}

fn build_track_row(
    queue: &Rc<RefCell<PlaybackQueue>>,
    button: &gtk::MenuButton,
    popover: &gtk::Popover,
    content: &gtk::Box,
    on_queue_refresh: &Rc<dyn Fn(Option<gtk::Widget>, bool)>,
    queued_track: &QueuedTrack,
) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_hexpand(true);
    row.add_css_class("quiet-player-queue-row");

    let labels = gtk::Box::new(gtk::Orientation::Vertical, 2);
    labels.set_hexpand(true);
    labels.add_css_class("quiet-player-queue-track-labels");

    let title_text = if queued_track.title.trim().is_empty() {
        queued_track
            .path
            .file_stem()
            .and_then(|name| name.to_str())
            .unwrap_or("Невідомий трек")
            .to_owned()
    } else {
        queued_track.title.clone()
    };
    let title = gtk::Label::new(Some(&title_text));
    title.set_xalign(0.0);
    title.set_hexpand(true);
    title.set_single_line_mode(true);
    title.set_max_width_chars(34);
    title.set_ellipsize(gtk::pango::EllipsizeMode::End);
    title.add_css_class("quiet-player-queue-track-title");
    labels.append(&title);

    let subtitle_text = [&queued_track.artist, &queued_track.album]
        .into_iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    let subtitle = gtk::Label::new(Some(&subtitle_text));
    subtitle.set_xalign(0.0);
    subtitle.set_hexpand(true);
    subtitle.set_single_line_mode(true);
    subtitle.set_max_width_chars(40);
    subtitle.set_ellipsize(gtk::pango::EllipsizeMode::End);
    subtitle.add_css_class("quiet-player-queue-track-subtitle");
    labels.append(&subtitle);
    row.append(&labels);

    let delete_image = gtk::Image::from_icon_name("edit-delete-symbolic");
    delete_image.set_pixel_size(16);
    let delete_button = gtk::Button::new();
    delete_button.set_child(Some(&delete_image));
    delete_button.set_has_frame(false);
    delete_button.set_focusable(false);
    delete_button.set_valign(gtk::Align::Center);
    delete_button.add_css_class("flat");
    delete_button.add_css_class("quiet-player-popup-icon-button");
    crate::tooltips::set_tooltip_text(&delete_button, Some("Видалити з черги"));
    row.append(&delete_button);

    let queue_for_delete = Rc::clone(queue);
    let button_for_delete = button.clone();
    let popover_for_delete = popover.clone();
    let content_for_delete = content.clone();
    let on_queue_refresh_for_delete = Rc::clone(on_queue_refresh);
    let queued_id = queued_track.id;
    delete_button.connect_clicked(move |_| {
        queue_for_delete.borrow_mut().remove_queued(queued_id);
        refresh_content(
            &queue_for_delete,
            &button_for_delete,
            &popover_for_delete,
            &content_for_delete,
            &on_queue_refresh_for_delete,
            true,
        );
    });

    row
}
