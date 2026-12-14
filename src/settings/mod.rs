mod library;

use adw::glib;
use adw::prelude::*;
use adw::{Application, PreferencesPage, PreferencesWindow};

use crate::settings::library::build_library_page;

#[derive(Clone)]
pub struct SettingsWindow {
    window: PreferencesWindow,
}

impl SettingsWindow {
    pub fn new(app: &Application, parent: &adw::ApplicationWindow) -> Self {
        let window = PreferencesWindow::new();
        window.set_title(Some("Налаштування"));
        window.set_application(Some(app));
        window.set_transient_for(Some(parent));
        window.set_destroy_with_parent(true);
        window.set_default_size(680, 500);

        let general_page = PreferencesPage::new();
        general_page.set_title("Загальне");
        general_page.set_icon_name(Some("preferences-system-symbolic"));

        let general_group = adw::PreferencesGroup::new();
        general_group.set_title("Quiet Player");
        general_group.set_description(Some(
            "Тут будуть розташовані загальні налаштування програвача.",
        ));

        let placeholder = adw::ActionRow::new();
        placeholder.set_title("Налаштування поки що не додані");
        placeholder.set_subtitle("Структуру вікна підготовлено для наступних параметрів програми.");
        general_group.add(&placeholder);
        general_page.add(&general_group);
        window.add(&general_page);

        let library_page = build_library_page(&window);
        window.add(&library_page);

        // Keep the same window instance so the toolbar button can reopen it.
        window.connect_close_request(|window| {
            window.set_visible(false);
            glib::Propagation::Stop
        });

        Self { window }
    }

    pub fn present(&self) {
        self.window.present();
    }
}
