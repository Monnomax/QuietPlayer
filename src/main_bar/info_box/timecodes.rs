use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use adw::gtk;
use adw::prelude::*;

use crate::playback::PlaybackSnapshot;

#[derive(Clone)]
pub struct Timecodes {
    root: gtk::Overlay,
    metadata: gtk::Label,
    current: gtk::Label,
    total: gtk::Label,
    current_remaining_mode: Rc<Cell<bool>>,
    remaining_mode: Rc<Cell<bool>>,
}

fn format_time(position: Duration) -> String {
    let total_seconds = position.as_secs();
    let seconds = total_seconds % 60;
    let total_minutes = total_seconds / 60;

    if total_minutes >= 60 {
        let hours = total_minutes / 60;
        let minutes = total_minutes % 60;
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{total_minutes}:{seconds:02}")
    }
}

fn update_current_tooltip(current: &gtk::Label, show_remaining: bool) {
    crate::tooltips::set_tooltip_text(
        current,
        Some(if show_remaining {
            "Клацніть, щоб показати час від початку"
        } else {
            "Клацніть, щоб показати час до завершення"
        }),
    );
}

fn update_total_tooltip(total: &gtk::Label, show_remaining: bool) {
    crate::tooltips::set_tooltip_text(
        total,
        Some(if show_remaining {
            "Клацніть, щоб показати загальну тривалість"
        } else {
            "Клацніть, щоб показати час до завершення"
        }),
    );
}

fn toggle_remaining_mode(remaining_mode: &Cell<bool>, total: &gtk::Label) {
    let show_remaining = !remaining_mode.get();
    remaining_mode.set(show_remaining);
    update_total_tooltip(total, show_remaining);
}

impl Timecodes {
    pub fn new(metadata: gtk::Label) -> Self {
        let root = gtk::Overlay::new();
        root.set_hexpand(true);
        root.set_child(Some(&metadata));

        // The metadata remains centered against the entire InfoBox width.
        metadata.add_css_class("quiet-player-info-metadata");
        metadata.set_halign(gtk::Align::Fill);
        metadata.set_hexpand(true);
        metadata.set_xalign(0.5);

        let current = gtk::Label::new(Some("0:00"));
        current.set_halign(gtk::Align::Start);
        current.set_valign(gtk::Align::Center);
        current.set_xalign(0.0);
        current.add_css_class("quiet-player-info-details");
        current.set_cursor_from_name(Some("pointer"));
        current.add_css_class("quiet-player-clickable-timecode");
        root.add_overlay(&current);

        let total = gtk::Label::new(Some("00:00"));
        total.set_halign(gtk::Align::End);
        total.set_valign(gtk::Align::Center);
        total.set_xalign(1.0);
        total.add_css_class("quiet-player-info-details");
        total.set_cursor_from_name(Some("pointer"));
        total.add_css_class("quiet-player-clickable-timecode");

        let current_remaining_mode = Rc::new(Cell::new(false));
        let remaining_mode = Rc::new(Cell::new(false));
        update_current_tooltip(&current, false);
        update_total_tooltip(&total, false);

        let total_click = gtk::GestureClick::new();
        total_click.set_button(gtk::gdk::BUTTON_PRIMARY);
        let mode_for_total = Rc::clone(&remaining_mode);
        let total_for_total = total.clone();
        total_click.connect_pressed(move |_, _, _, _| {
            toggle_remaining_mode(&mode_for_total, &total_for_total);
        });
        total.add_controller(total_click);

        let current_click = gtk::GestureClick::new();
        current_click.set_button(gtk::gdk::BUTTON_PRIMARY);
        let mode_for_current = Rc::clone(&current_remaining_mode);
        let current_for_current = current.clone();
        current_click.connect_pressed(move |_, _, _, _| {
            let show_remaining = !mode_for_current.get();
            mode_for_current.set(show_remaining);
            update_current_tooltip(&current_for_current, show_remaining);
        });
        current.add_controller(current_click);
        root.add_overlay(&total);

        Self {
            root,
            metadata,
            current,
            total,
            current_remaining_mode,
            remaining_mode,
        }
    }

    pub fn widget(&self) -> &gtk::Overlay {
        &self.root
    }

    pub fn set_remaining_mode(&self, show_remaining: bool) {
        self.remaining_mode.set(show_remaining);
        update_total_tooltip(&self.total, show_remaining);
    }

    pub fn remaining_mode(&self) -> bool {
        self.remaining_mode.get()
    }

    pub fn metadata_label(&self) -> &gtk::Label {
        &self.metadata
    }

    pub fn update(&self, snapshot: &PlaybackSnapshot) {
        let current_text = snapshot
            .duration
            .map(|duration| {
                if self.current_remaining_mode.get() {
                    format_time(duration.saturating_sub(snapshot.position))
                } else {
                    format_time(snapshot.position)
                }
            })
            .unwrap_or_else(|| format_time(snapshot.position));
        self.current.set_text(&current_text);
        let total_text = snapshot
            .duration
            .map(|duration| {
                if self.remaining_mode.get() {
                    format!(
                        "-{}",
                        format_time(duration.saturating_sub(snapshot.position))
                    )
                } else {
                    format_time(duration)
                }
            })
            .unwrap_or_else(|| "00:00".to_owned());
        self.total.set_text(&total_text);
    }
}
