use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;
use adw::{ActionRow, PreferencesGroup, PreferencesPage};

pub(super) fn build_playback_page(
    fade_pause_resume_enabled: bool,
    on_fade_pause_resume_changed: Rc<dyn Fn(bool)>,
    fade_seek_enabled: bool,
    on_fade_seek_changed: Rc<dyn Fn(bool)>,
) -> PreferencesPage {
    let page = PreferencesPage::new();
    page.set_title("Відтворення");
    page.set_icon_name(Some("media-playback-start-symbolic"));

    let transitions_group = PreferencesGroup::new();
    transitions_group.set_title("Плавність переходів");
    transitions_group.set_description(Some(
        "Згладжування зміни гучності під час керування відтворенням.",
    ));

    let pause_row = ActionRow::new();
    pause_row.set_title("Плавна пауза та відновлення");
    pause_row.set_subtitle(
        "Згасання перед паузою та плавне повернення гучності під час відтворення (200 мс).",
    );
    let pause_switch = gtk::Switch::new();
    pause_switch.set_valign(gtk::Align::Center);
    pause_switch.set_active(fade_pause_resume_enabled);
    pause_row.add_suffix(&pause_switch);
    pause_row.set_activatable_widget(Some(&pause_switch));
    pause_switch.connect_active_notify(move |switch| {
        on_fade_pause_resume_changed(switch.is_active());
    });
    transitions_group.add(&pause_row);

    let seek_row = ActionRow::new();
    seek_row.set_title("Плавна навігація по треку");
    seek_row.set_subtitle(
        "Згасання під час перемотування та відновлення гучності після переходу (120 мс).",
    );
    let seek_switch = gtk::Switch::new();
    seek_switch.set_valign(gtk::Align::Center);
    seek_switch.set_active(fade_seek_enabled);
    seek_row.add_suffix(&seek_switch);
    seek_row.set_activatable_widget(Some(&seek_switch));
    seek_switch.connect_active_notify(move |switch| {
        on_fade_seek_changed(switch.is_active());
    });
    transitions_group.add(&seek_row);

    page.add(&transitions_group);
    page
}
