use std::rc::Rc;

use adw::glib;
use adw::gtk;
use adw::prelude::*;

use crate::playback::{PlaybackController, PlaybackSnapshot};

#[derive(Clone)]
pub struct TrackProgress {
    bar: gtk::ProgressBar,
}

impl TrackProgress {
    pub fn new(controller: Rc<PlaybackController>) -> Self {
        let bar = gtk::ProgressBar::new();
        bar.set_fraction(0.0);
        bar.set_show_text(false);
        bar.set_hexpand(true);
        bar.set_vexpand(false);
        bar.set_size_request(-1, 5);
        bar.add_css_class("quiet-player-progress");
        bar.set_can_target(true);
        bar.set_cursor_from_name(Some("pointer"));
        crate::tooltips::set_tooltip_text(
            &bar,
            Some("Клік — перейти до позиції · Коліщатко — перемотування на 5 секунд"),
        );

        let click = gtk::GestureClick::new();
        click.set_button(gtk::gdk::BUTTON_PRIMARY);
        click.set_propagation_phase(gtk::PropagationPhase::Capture);
        let controller_for_click = Rc::clone(&controller);
        let bar_for_click = bar.clone();
        click.connect_released(move |_, _, x, _| {
            let width = bar_for_click.width();
            if width > 0 && controller_for_click.snapshot().duration.is_some() {
                controller_for_click.seek_fraction_with_fade(x / f64::from(width));
            }
        });
        bar.add_controller(click);

        let scroll = gtk::EventControllerScroll::new(
            gtk::EventControllerScrollFlags::VERTICAL | gtk::EventControllerScrollFlags::DISCRETE,
        );
        scroll.set_propagation_phase(gtk::PropagationPhase::Capture);
        scroll.connect_scroll(move |_, _dx, dy| {
            if dy == 0.0 || controller.snapshot().duration.is_none() {
                return glib::Propagation::Proceed;
            }
            // GTK reports an upward wheel notch as a negative delta.
            controller.seek_relative_with_fade(if dy < 0.0 { 5 } else { -5 });
            glib::Propagation::Stop
        });
        bar.add_controller(scroll);

        Self { bar }
    }

    pub fn widget(&self) -> &gtk::ProgressBar {
        &self.bar
    }

    pub fn update(&self, snapshot: &PlaybackSnapshot) {
        self.bar.set_fraction(snapshot.progress_fraction);
    }
}
