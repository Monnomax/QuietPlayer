pub mod progress;
pub mod timecodes;

use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;

use crate::playback::{PlaybackController, PlaybackSnapshot};
use progress::TrackProgress;
use timecodes::Timecodes;

#[derive(Clone)]
pub struct InfoBox {
    root: gtk::Box,
    title: gtk::Label,
    artist_album: gtk::Label,
    timecodes: Timecodes,
    progress: TrackProgress,
}

impl InfoBox {
    pub fn new(controller: Rc<PlaybackController>) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(false);
        root.set_size_request(0, -1);
        root.set_overflow(gtk::Overflow::Hidden);
        root.add_css_class("quiet-player-info-box");

        let text = gtk::Box::new(gtk::Orientation::Vertical, 1);
        text.set_hexpand(true);
        text.set_vexpand(true);
        text.set_valign(gtk::Align::Center);
        text.add_css_class("quiet-player-info-text");

        let title = gtk::Label::new(None);
        title.set_halign(gtk::Align::Fill);
        title.set_xalign(0.5);
        title.set_hexpand(true);
        title.set_single_line_mode(true);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.add_css_class("quiet-player-info-title");
        // quiet-player-info-title-track-reveal
        title.add_css_class("quiet-player-info-title-clickable");
        crate::tooltips::set_tooltip_text(&title, Some("Показати відтворюваний трек у фонотеці"));

        let artist_album = gtk::Label::new(None);
        artist_album.set_halign(gtk::Align::Fill);
        artist_album.set_xalign(0.5);
        artist_album.set_hexpand(true);
        artist_album.set_single_line_mode(true);
        artist_album.set_ellipsize(gtk::pango::EllipsizeMode::End);
        artist_album.add_css_class("quiet-player-info-details");

        let timecodes = Timecodes::new(artist_album);
        text.append(&title);
        text.append(timecodes.widget());
        root.append(&text);

        let progress = TrackProgress::new(controller);
        root.append(progress.widget());

        Self {
            root,
            title,
            artist_album: timecodes.metadata_label().clone(),
            timecodes,
            progress,
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn connect_title_clicked<F>(&self, callback: F)
    where
        F: Fn() + 'static,
    {
        let click = gtk::GestureClick::new();
        click.set_button(gtk::gdk::BUTTON_PRIMARY);
        click.connect_pressed(move |_gesture, _press_count, _x, _y| callback());
        self.title.add_controller(click);
    }

    pub fn set_metadata(&self, title: &str, artist_album: &str) {
        self.title.set_text(title);
        // quiet-player-info-title-pointer-v1
        // Show the hand cursor only while a real track title is available.
        self.title.set_cursor_from_name(if title.trim().is_empty() {
            None
        } else {
            Some("pointer")
        });
        self.artist_album.set_text(artist_album);
    }

    pub fn set_remaining_mode(&self, show_remaining: bool) {
        self.timecodes.set_remaining_mode(show_remaining);
    }

    pub fn remaining_mode(&self) -> bool {
        self.timecodes.remaining_mode()
    }

    pub fn update(&self, snapshot: &PlaybackSnapshot) {
        self.timecodes.update(snapshot);
        self.progress.update(snapshot);
    }
}
