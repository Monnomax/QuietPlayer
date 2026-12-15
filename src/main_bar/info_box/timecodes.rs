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

impl Timecodes {
    pub fn new(metadata: gtk::Label) -> Self {
        let root = gtk::Overlay::new();
        root.set_hexpand(true);
        root.set_child(Some(&metadata));

        // The metadata remains centered against the entire InfoBox width.
        metadata.set_margin_start(56);
        metadata.set_margin_end(56);
        metadata.set_halign(gtk::Align::Fill);
        metadata.set_hexpand(true);
        metadata.set_xalign(0.5);

        let current = gtk::Label::new(Some("0:00"));
        current.set_halign(gtk::Align::Start);
        current.set_valign(gtk::Align::Center);
        current.set_xalign(0.0);
        current.add_css_class("quiet-player-info-details");
        root.add_overlay(&current);

        let total = gtk::Label::new(Some("00:00"));
        total.set_halign(gtk::Align::End);
        total.set_valign(gtk::Align::Center);
        total.set_xalign(1.0);
        total.add_css_class("quiet-player-info-details");
        total.set_cursor_from_name(Some("pointer"));
        total.add_css_class("quiet-player-clickable-timecode");
        crate::tooltips::set_tooltip_text(&total, Some("Клацніть, щоб показати час до завершення"));

        let remaining_mode = Rc::new(Cell::new(false));
        let click = gtk::GestureClick::new();
        click.set_button(gtk::gdk::BUTTON_PRIMARY);
        let mode_for_click = Rc::clone(&remaining_mode);
        let total_for_click = total.clone();
        click.connect_pressed(move |_, _, _, _| {
            let show_remaining = !mode_for_click.get();
            mode_for_click.set(show_remaining);
            crate::tooltips::set_tooltip_text(
                &total_for_click,
                Some(if show_remaining {
                    "Клацніть, щоб показати загальну тривалість"
                } else {
                    "Клацніть, щоб показати час до завершення"
                }),
            );
        });
        total.add_controller(click);
        root.add_overlay(&total);

        Self {
            root,
            metadata,
            current,
            total,
            remaining_mode,
        }
    }

    pub fn widget(&self) -> &gtk::Overlay {
        &self.root
    }

    pub fn set_remaining_mode(&self, show_remaining: bool) {
        self.remaining_mode.set(show_remaining);
        crate::tooltips::set_tooltip_text(
            &self.total,
            Some(if show_remaining {
                "Клацніть, щоб показати загальну тривалість"
            } else {
                "Клацніть, щоб показати час до завершення"
            }),
        );
    }

    pub fn remaining_mode(&self) -> bool {
        self.remaining_mode.get()
    }

    pub fn metadata_label(&self) -> &gtk::Label {
        &self.metadata
    }

    pub fn update(&self, snapshot: &PlaybackSnapshot) {
        self.current.set_text(&format_time(snapshot.position));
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
