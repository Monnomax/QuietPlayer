pub mod art_box;
pub mod control_box;
pub mod info_box;
pub mod search_box;

use std::path::Path;
use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;

use crate::media::artwork::create_artwork_thumbnail;
use crate::playback::{PlaybackController, PlaybackSnapshot};

#[derive(Clone)]
pub struct MainBar {
    root: gtk::Box,
    controls: control_box::ControlBox,
    artwork: art_box::ArtBox,
    info: info_box::InfoBox,
}

impl MainBar {
    pub fn new(
        controller: Rc<PlaybackController>,
        on_previous_track: Rc<dyn Fn()>,
        on_next_track: Rc<dyn Fn()>,
        on_stop: Rc<dyn Fn()>,
    ) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(false);

        let top_panel = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        top_panel.set_hexpand(true);
        top_panel.set_vexpand(false);
        top_panel.set_size_request(-1, 60);

        let controls = control_box::ControlBox::new(
            Rc::clone(&controller),
            on_previous_track,
            on_next_track,
            on_stop,
        );
        top_panel.append(controls.widget());

        let artwork = art_box::ArtBox::new();
        top_panel.append(artwork.widget());

        let info = info_box::InfoBox::new(Rc::clone(&controller));
        top_panel.append(info.widget());

        let search = search_box::SearchBox::new();
        top_panel.append(search.widget());

        root.append(&top_panel);

        // Keep the 1 px separator under MainBar aligned with the window border.
        let separator = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        separator.set_size_request(-1, 1);
        separator.add_css_class("quiet-player-panel-separator");
        root.append(&separator);

        Self {
            root,
            controls,
            artwork,
            info,
        }
    }

    pub fn install_css() {
        let provider = gtk::CssProvider::new();
        provider.load_from_data(
            r#".quiet-player-info-box { background-color: #313135; border-radius: 10px; }
.quiet-player-art-box { background-color: #313135; border-radius: 10px; }
.quiet-player-panel-separator { background-color: #313135; min-height: 1px; }
.quiet-player-info-box label { color: #f2f2f3; }
.quiet-player-info-box label.quiet-player-info-details { color: #c3c3c8; font-size: 0.9em; }
.quiet-player-info-box label.quiet-player-info-title { color: #f2f2f3; font-size: 0.95em; font-weight: 600; }
progressbar.quiet-player-progress { min-height: 5px; padding: 0; margin: 0; border: none; background: transparent; }
progressbar.quiet-player-progress > trough { min-height: 5px; border: none; border-radius: 0; background-color: rgba(174, 168, 176, 0.5); }
progressbar.quiet-player-progress > trough > progress { min-height: 5px; border: none; border-radius: 0; background-color: rgba(174, 168, 176, 1); }"#,
        );

        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        } else {
            eprintln!("Quiet Player: could not load MainBar CSS because no display is available.");
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn update(&self, snapshot: &PlaybackSnapshot) {
        self.controls.update(snapshot);
        self.info.update(snapshot);
    }

    pub fn set_track_info(&self, title: &str, artist_album: &str, artwork_path: Option<&Path>) {
        self.info.set_metadata(title, artist_album);
        let thumbnail = artwork_path.and_then(create_artwork_thumbnail);
        self.artwork.set_artwork(artwork_path, thumbnail.as_deref());
    }

    pub fn clear_track_info(&self) {
        self.info.set_metadata("", "");
        self.artwork.set_artwork(None, None);
    }
}
