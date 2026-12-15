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
        root.set_margin_top(5);
        root.set_margin_bottom(5);
        root.set_margin_start(5);
        root.set_margin_end(55);
        root.set_overflow(gtk::Overflow::Hidden);
        root.add_css_class("quiet-player-info-box");

        let text = gtk::Box::new(gtk::Orientation::Vertical, 1);
        text.set_hexpand(true);
        text.set_vexpand(true);
        text.set_valign(gtk::Align::Center);
        text.set_margin_start(10);
        text.set_margin_end(10);

        let title = gtk::Label::new(None);
        title.set_halign(gtk::Align::Fill);
        title.set_xalign(0.5);
        title.set_hexpand(true);
        title.set_single_line_mode(true);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.add_css_class("quiet-player-info-title");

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

    pub fn set_metadata(&self, title: &str, artist_album: &str) {
        self.title.set_text(title);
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
