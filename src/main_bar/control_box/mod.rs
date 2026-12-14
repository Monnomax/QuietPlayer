use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;

use crate::playback::{
    PlaybackController, PlaybackSnapshot, ICON_NEXT, ICON_PAUSE, ICON_PLAY, ICON_PREVIOUS,
    ICON_REPEAT_OFF, ICON_SHUFFLE,
};

#[derive(Clone)]
pub struct ControlBox {
    root: gtk::Box,
    shuffle: gtk::Button,
    previous: gtk::Button,
    play_pause: gtk::Button,
    next: gtk::Button,
    repeat: gtk::Button,
}

fn icon_button(icon_name: &str, tooltip: &str) -> gtk::Button {
    let button = gtk::Button::builder()
        .icon_name(icon_name)
        .tooltip_text(tooltip)
        .has_frame(false)
        .focusable(false)
        .hexpand(true)
        .vexpand(true)
        .build();
    button.add_css_class("flat");
    button.set_size_request(60, 60);
    button
}

impl ControlBox {
    pub fn new(controller: Rc<PlaybackController>) -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.set_size_request(330, 60);
        root.set_hexpand(false);
        root.set_vexpand(false);
        root.set_homogeneous(false);

        let shuffle = icon_button(ICON_SHUFFLE, "Увімкнути випадкове відтворення");
        let previous = icon_button(ICON_PREVIOUS, "Перезапустити поточний трек");
        let play_pause = icon_button(ICON_PLAY, "Відтворити");
        let next = icon_button(ICON_NEXT, "Наступний трек");
        let repeat = icon_button(ICON_REPEAT_OFF, "Повтор вимкнено");

        // Five adjacent 60 px buttons occupy 300 px, leaving 15 px on both sides.
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        row.set_size_request(300, 60);
        row.set_hexpand(false);
        row.set_vexpand(false);
        row.set_halign(gtk::Align::Center);
        row.set_valign(gtk::Align::Center);
        row.set_homogeneous(true);
        row.append(&shuffle);
        row.append(&previous);
        row.append(&play_pause);
        row.append(&next);
        row.append(&repeat);
        root.append(&row);

        {
            let controller = Rc::clone(&controller);
            play_pause.connect_clicked(move |_| controller.toggle_play_pause());
        }
        {
            let controller = Rc::clone(&controller);
            previous.connect_clicked(move |_| controller.previous());
        }
        {
            let controller = Rc::clone(&controller);
            shuffle.connect_clicked(move |_| controller.toggle_shuffle());
        }
        {
            let controller = Rc::clone(&controller);
            repeat.connect_clicked(move |_| controller.toggle_repeat());
        }

        Self {
            root,
            shuffle,
            previous,
            play_pause,
            next,
            repeat,
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn update(&self, snapshot: &PlaybackSnapshot) {
        self.play_pause.set_icon_name(if snapshot.is_playing {
            ICON_PAUSE
        } else {
            ICON_PLAY
        });
        self.play_pause.set_sensitive(snapshot.has_track);
        self.previous.set_sensitive(snapshot.has_track);
        self.next.set_sensitive(false);
        self.next.set_tooltip_text(Some(
            "Наступний трек буде доступний після додавання плейлиста",
        ));

        self.repeat.set_icon_name(snapshot.repeat_mode.icon_name());
        self.repeat
            .set_tooltip_text(Some(snapshot.repeat_mode.tooltip()));
        if snapshot.repeat_mode == crate::playback::RepeatMode::Off {
            self.repeat.remove_css_class("suggested-action");
        } else {
            self.repeat.add_css_class("suggested-action");
        }

        if snapshot.shuffle_enabled {
            self.shuffle.add_css_class("suggested-action");
            self.shuffle
                .set_tooltip_text(Some("Випадкове відтворення увімкнено"));
        } else {
            self.shuffle.remove_css_class("suggested-action");
            self.shuffle
                .set_tooltip_text(Some("Увімкнути випадкове відтворення"));
        }
    }
}
