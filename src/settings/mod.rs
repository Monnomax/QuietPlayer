mod library;
mod templates;

use std::cell::RefCell;
use std::rc::Rc;

use adw::glib;
use adw::gtk;
use adw::prelude::*;
use adw::{Application, PreferencesPage, PreferencesWindow};

use crate::settings::library::build_library_page;
use crate::sidebar_template::SidebarTemplateCollection;

#[derive(Clone)]
pub struct SettingsWindow {
    window: PreferencesWindow,
}

impl SettingsWindow {
    pub fn new(
        app: &Application,
        parent: &adw::ApplicationWindow,
        auto_column_width_enabled: bool,
        on_auto_column_width_changed: Rc<dyn Fn(bool)>,
        ignore_articles_in_artist_sorting: bool,
        on_ignore_articles_in_artist_sorting_changed: Rc<dyn Fn(bool)>,
        alphabet_search_enabled: bool,
        on_alphabet_search_changed: Rc<dyn Fn(bool)>,
        launch_fullscreen: bool,
        on_launch_fullscreen_changed: Rc<dyn Fn(bool)>,
        sidebar_templates: Rc<RefCell<SidebarTemplateCollection>>,
        on_sidebar_templates_changed: Rc<dyn Fn()>,
    ) -> Self {
        let window = PreferencesWindow::new();
        window.set_title(Some("Налаштування"));
        window.set_application(Some(app));
        window.set_transient_for(Some(parent));
        window.set_destroy_with_parent(true);
        window.set_default_size(680, 500);

        let general_page = PreferencesPage::new();
        general_page.set_title("Загальне");
        general_page.set_icon_name(Some("preferences-system-symbolic"));

        let launch_group = adw::PreferencesGroup::new();
        launch_group.set_title("Запуск");

        let launch_fullscreen_row = adw::ActionRow::new();
        launch_fullscreen_row.set_title("Запускати в повноекранному режимі");
        let launch_fullscreen_switch = gtk::Switch::new();
        launch_fullscreen_switch.set_valign(gtk::Align::Center);
        launch_fullscreen_switch.set_active(launch_fullscreen);
        launch_fullscreen_row.add_suffix(&launch_fullscreen_switch);
        launch_fullscreen_row.set_activatable_widget(Some(&launch_fullscreen_switch));
        launch_fullscreen_switch.connect_active_notify(move |switch| {
            on_launch_fullscreen_changed(switch.is_active());
        });
        launch_group.add(&launch_fullscreen_row);
        general_page.add(&launch_group);

        let column_width_group = adw::PreferencesGroup::new();
        column_width_group.set_title("Список композицій");

        let auto_width_row = adw::ActionRow::new();
        auto_width_row.set_title("Автоматична ширина колонок");

        let auto_width_switch = gtk::Switch::new();
        auto_width_switch.set_valign(gtk::Align::Center);
        auto_width_switch.set_active(auto_column_width_enabled);
        auto_width_row.add_suffix(&auto_width_switch);
        auto_width_row.set_activatable_widget(Some(&auto_width_switch));
        auto_width_switch.connect_active_notify(move |switch| {
            on_auto_column_width_changed(switch.is_active());
        });
        column_width_group.add(&auto_width_row);
        general_page.add(&column_width_group);

        let sorting_group = adw::PreferencesGroup::new();
        sorting_group.set_title("Сортування виконавців");

        let ignore_articles_row = adw::ActionRow::new();
        ignore_articles_row.set_title("Ігнорувати артиклі \"A\" та \"The\"");

        let ignore_articles_switch = gtk::Switch::new();
        ignore_articles_switch.set_valign(gtk::Align::Center);
        ignore_articles_switch.set_active(ignore_articles_in_artist_sorting);
        ignore_articles_row.add_suffix(&ignore_articles_switch);
        ignore_articles_row.set_activatable_widget(Some(&ignore_articles_switch));
        ignore_articles_switch.connect_active_notify(move |switch| {
            on_ignore_articles_in_artist_sorting_changed(switch.is_active());
        });
        sorting_group.add(&ignore_articles_row);
        general_page.add(&sorting_group);

        let sidebar_group = adw::PreferencesGroup::new();
        sidebar_group.set_title("Бічна панель");

        let alphabet_search_row = adw::ActionRow::new();
        alphabet_search_row.set_title("Показувати AlphabetSearch");
        let alphabet_search_switch = gtk::Switch::new();
        alphabet_search_switch.set_valign(gtk::Align::Center);
        alphabet_search_switch.set_active(alphabet_search_enabled);
        alphabet_search_row.add_suffix(&alphabet_search_switch);
        alphabet_search_row.set_activatable_widget(Some(&alphabet_search_switch));
        alphabet_search_switch.connect_active_notify(move |switch| {
            on_alphabet_search_changed(switch.is_active());
        });
        sidebar_group.add(&alphabet_search_row);
        general_page.add(&sidebar_group);

        let tooltips_group = adw::PreferencesGroup::new();
        tooltips_group.set_title("Підказки");

        let tooltips_row = adw::ActionRow::new();
        tooltips_row.set_title("Показувати підказки");
        let tooltips_switch = gtk::Switch::new();
        tooltips_switch.set_valign(gtk::Align::Center);
        tooltips_switch.set_active(crate::tooltips::is_enabled());
        tooltips_row.add_suffix(&tooltips_switch);
        tooltips_row.set_activatable_widget(Some(&tooltips_switch));
        tooltips_switch.connect_active_notify(|switch| {
            crate::tooltips::set_enabled(switch.is_active());
        });
        tooltips_group.add(&tooltips_row);
        general_page.add(&tooltips_group);
        window.add(&general_page);

        let library_page = build_library_page(&window);
        window.add(&library_page);

        let templates_page =
            templates::build_templates_page(sidebar_templates, on_sidebar_templates_changed);
        window.add(&templates_page);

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
