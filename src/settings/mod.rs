mod library;
mod playback;
mod templates;

use std::cell::RefCell;
use std::rc::Rc;

use adw::glib;
use adw::gtk;
use adw::prelude::*;
use adw::{Application, ApplicationWindow, PreferencesPage};

use crate::app_state::DeleteAction;
use crate::equalizer::{EqGenreSettings, EqPresetStore};
use crate::playback::ReplayGainMode;
use crate::settings::library::build_library_page;
use crate::sidebar_template::SidebarTemplateCollection;

#[derive(Clone)]
pub struct SettingsWindow {
    window: ApplicationWindow,
}

impl SettingsWindow {
    pub fn new(
        app: &Application,
        eq_presets: EqPresetStore,
        eq_genre_settings: Rc<RefCell<EqGenreSettings>>,
        on_preset_edited: Rc<dyn Fn(String, [f32; 10], f32)>,
        auto_column_width_enabled: bool,
        on_auto_column_width_changed: Rc<dyn Fn(bool)>,
        ignore_articles_in_artist_sorting: bool,
        on_ignore_articles_in_artist_sorting_changed: Rc<dyn Fn(bool)>,
        alphabet_search_enabled: bool,
        on_alphabet_search_changed: Rc<dyn Fn(bool)>,
        launch_fullscreen: bool,
        on_launch_fullscreen_changed: Rc<dyn Fn(bool)>,
        wheel_scroll_rows: u32,
        on_wheel_scroll_rows_changed: Rc<dyn Fn(u32)>,
        delete_action: DeleteAction,
        on_delete_action_changed: Rc<dyn Fn(DeleteAction)>,
        delete_confirmation_required: bool,
        on_delete_confirmation_required_changed: Rc<dyn Fn(bool)>,
        fade_pause_resume_enabled: bool,
        on_fade_pause_resume_changed: Rc<dyn Fn(bool)>,
        fade_seek_enabled: bool,
        on_fade_seek_changed: Rc<dyn Fn(bool)>,
        replay_gain_mode: ReplayGainMode,
        on_replay_gain_mode_changed: Rc<dyn Fn(ReplayGainMode)>,
        replay_gain_prevent_clipping: bool,
        on_replay_gain_prevent_clipping_changed: Rc<dyn Fn(bool)>,
        balance_percent: i32,
        on_balance_changed: Rc<dyn Fn(i32)>,
        mono_enabled: bool,
        on_mono_changed: Rc<dyn Fn(bool)>,
        sidebar_templates: Rc<RefCell<SidebarTemplateCollection>>,
        on_sidebar_templates_changed: Rc<dyn Fn()>,
    ) -> Self {
        let window = ApplicationWindow::new(app);
        window.set_title(Some("Налаштування"));
        window.set_modal(false);
        window.set_default_size(1040, 720);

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

        let list_scroll_group = adw::PreferencesGroup::new();
        list_scroll_group.set_title("Прокручування списків");
        list_scroll_group.set_description(Some(
            "Кількість рядків, на яку зміщуються TrackList і SideBar за один крок колеса миші.",
        ));
        let wheel_scroll_row = adw::ActionRow::new();
        wheel_scroll_row.set_title("Рядків за крок колеса");
        let wheel_scroll_spin = gtk::SpinButton::with_range(1.0, 10.0, 1.0);
        wheel_scroll_spin.set_numeric(true);
        wheel_scroll_spin.set_digits(0);
        wheel_scroll_spin.set_snap_to_ticks(true);
        wheel_scroll_spin.add_css_class("quiet-player-wheel-scroll-spin");
        wheel_scroll_spin.set_valign(gtk::Align::Center);
        wheel_scroll_spin.set_value(wheel_scroll_rows.clamp(1, 10) as f64);
        wheel_scroll_spin.connect_value_changed(move |spin| {
            on_wheel_scroll_rows_changed(spin.value().round() as u32);
        });
        wheel_scroll_row.add_suffix(&wheel_scroll_spin);
        wheel_scroll_row.set_activatable_widget(Some(&wheel_scroll_spin));
        list_scroll_group.add(&wheel_scroll_row);
        general_page.add(&list_scroll_group);

        let deletion_group = adw::PreferencesGroup::new();
        deletion_group.set_title("Видалення");

        let deletion_row = adw::ActionRow::new();
        deletion_row.set_title("Дія під час видалення");
        let delete_action_dropdown =
            gtk::DropDown::from_strings(&["Перемістити в кошик", "Видаляти назавжди"]);
        delete_action_dropdown.set_valign(gtk::Align::Center);
        delete_action_dropdown.set_selected(delete_action.index());
        delete_action_dropdown.connect_selected_notify(move |dropdown| {
            on_delete_action_changed(DeleteAction::from_index(dropdown.selected()));
        });
        deletion_row.add_suffix(&delete_action_dropdown);
        deletion_row.set_activatable_widget(Some(&delete_action_dropdown));
        deletion_group.add(&deletion_row);

        let delete_confirmation_row = adw::ActionRow::new();
        delete_confirmation_row.set_title("Підтверджувати видалення");
        let delete_confirmation_switch = gtk::Switch::new();
        delete_confirmation_switch.set_valign(gtk::Align::Center);
        delete_confirmation_switch.set_active(delete_confirmation_required);
        delete_confirmation_row.add_suffix(&delete_confirmation_switch);
        delete_confirmation_row.set_activatable_widget(Some(&delete_confirmation_switch));
        delete_confirmation_switch.connect_active_notify(move |switch| {
            on_delete_confirmation_required_changed(switch.is_active());
        });
        deletion_group.add(&delete_confirmation_row);
        general_page.add(&deletion_group);

        let library_page = build_library_page(&window);
        let templates_page =
            templates::build_templates_page(sidebar_templates, on_sidebar_templates_changed);
        let playback_page = playback::build_playback_page(
            fade_pause_resume_enabled,
            on_fade_pause_resume_changed,
            fade_seek_enabled,
            on_fade_seek_changed,
        );
        let equalizer_page =
            crate::equalizer::build_settings_page(eq_presets, eq_genre_settings, on_preset_edited);

        let replay_gain_group = adw::PreferencesGroup::new();
        replay_gain_group.set_title("ReplayGain 2.0");
        replay_gain_group.set_description(Some(
            "Використовуються готові теги REPLAYGAIN_*_GAIN та REPLAYGAIN_*_PEAK. Аналіз і запис тегів виконує окрема програма; Quiet Player аудіофайли не змінює.",
        ));

        let replay_gain_model =
            gtk::StringList::new(&["Вимкнено", "Для композиції", "Для альбому"]);
        let replay_gain_row = adw::ComboRow::new();
        replay_gain_row.set_title("Нормалізація гучності");
        replay_gain_row.set_subtitle("Track Gain або Album Gain із тегів аудіофайлу");
        replay_gain_row.set_model(Some(&replay_gain_model));
        replay_gain_row.set_selected(replay_gain_mode.index());
        replay_gain_row.connect_selected_notify(move |row| {
            on_replay_gain_mode_changed(ReplayGainMode::from_index(row.selected()));
        });
        replay_gain_group.add(&replay_gain_row);

        let clipping_row = adw::ActionRow::new();
        clipping_row.set_title("Запобігати кліпінгу");
        clipping_row.set_subtitle(
            "Обмежувати підсилення за PEAK; без пікового тегу не підсилювати вище 0 дБ",
        );
        let clipping_switch = gtk::Switch::new();
        clipping_switch.set_valign(gtk::Align::Center);
        clipping_switch.set_active(replay_gain_prevent_clipping);
        clipping_row.add_suffix(&clipping_switch);
        clipping_row.set_activatable_widget(Some(&clipping_switch));
        clipping_switch.connect_active_notify(move |switch| {
            on_replay_gain_prevent_clipping_changed(switch.is_active());
        });
        replay_gain_group.add(&clipping_row);
        playback_page.add(&replay_gain_group);

        let balance_group = adw::PreferencesGroup::new();
        balance_group.set_title("Баланс");
        balance_group.set_description(Some(
            "Змінює співвідношення рівнів лівого та правого стереоканалів.",
        ));

        let balance_row = adw::ActionRow::new();
        balance_row.set_title("Лівий / правий канал");
        balance_row.set_subtitle("−100 — лише лівий · 0 — центр · +100 — лише правий");
        let balance_scale =
            gtk::Scale::with_range(gtk::Orientation::Horizontal, -100.0, 100.0, 1.0);
        balance_scale.set_draw_value(true);
        balance_scale.set_digits(0);
        balance_scale.set_hexpand(true);
        balance_scale.add_css_class("quiet-player-balance-scale");
        balance_scale.set_valign(gtk::Align::Center);
        balance_scale.set_value(balance_percent.clamp(-100, 100) as f64);
        balance_scale.connect_value_changed(move |scale| {
            on_balance_changed(scale.value().round() as i32);
        });
        balance_row.add_suffix(&balance_scale);
        balance_row.set_activatable_widget(Some(&balance_scale));
        balance_group.add(&balance_row);
        playback_page.add(&balance_group);

        let mono_group = adw::PreferencesGroup::new();
        mono_group.set_title("Моно");
        mono_group.set_description(Some(
            "Змішує лівий і правий канали в один сигнал та подає його на обидва виходи.",
        ));

        let mono_row = adw::ActionRow::new();
        mono_row.set_title("Монофонічне відтворення");
        mono_row.set_subtitle("Однаковий сигнал у лівому та правому каналах.");
        let mono_switch = gtk::Switch::new();
        mono_switch.set_valign(gtk::Align::Center);
        mono_switch.set_active(mono_enabled);
        mono_row.add_suffix(&mono_switch);
        mono_row.set_activatable_widget(Some(&mono_switch));
        mono_switch.connect_active_notify(move |switch| {
            on_mono_changed(switch.is_active());
        });
        mono_group.add(&mono_row);
        playback_page.add(&mono_group);

        // Keep the content pages in a stack; the split view provides GNOME-style navigation.
        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(160);
        stack.set_hexpand(true);
        stack.set_vexpand(true);
        stack.add_named(&general_page, Some("general"));
        stack.add_named(&library_page, Some("library"));
        stack.add_named(&playback_page, Some("playback"));
        stack.add_named(&equalizer_page, Some("equalizer"));
        stack.add_named(&templates_page, Some("templates"));

        let content_header = adw::HeaderBar::new();
        let content_toolbar = adw::ToolbarView::new();
        content_toolbar.set_top_bar_style(adw::ToolbarStyle::Flat);
        content_toolbar.add_top_bar(&content_header);
        content_toolbar.set_content(Some(&stack));
        let content_page = adw::NavigationPage::new(&content_toolbar, "Загальне");

        // Build the standard navigation sidebar used by GNOME Settings.
        let search_button = gtk::ToggleButton::new();
        let search_icon = gtk::Image::from_icon_name("edit-find-symbolic");
        search_icon.set_pixel_size(16);
        search_button.set_child(Some(&search_icon));
        search_button.set_tooltip_text(Some("Пошук розділів налаштувань"));
        search_button.add_css_class("flat");

        let sidebar_header = adw::HeaderBar::new();
        sidebar_header.pack_start(&search_button);

        let search_entry = gtk::SearchEntry::new();
        search_entry.set_hexpand(true);
        search_entry.set_placeholder_text(Some("Знайти розділ"));
        let search_revealer = gtk::Revealer::new();
        search_revealer.set_transition_type(gtk::RevealerTransitionType::SlideDown);
        search_revealer.set_transition_duration(150);
        search_revealer.set_reveal_child(false);
        let search_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        search_box.add_css_class("quiet-player-settings-search-box");
        search_box.append(&search_entry);
        search_revealer.set_child(Some(&search_box));

        let navigation_list = gtk::ListBox::new();
        navigation_list.set_selection_mode(gtk::SelectionMode::Single);
        navigation_list.add_css_class("navigation-sidebar");
        navigation_list.add_css_class("quiet-player-settings-navigation-list");

        let sections = [
            ("general", "Загальне", "preferences-system-symbolic"),
            ("library", "Фонотека", "folder-symbolic"),
            ("playback", "Відтворення", "media-playback-start-symbolic"),
            ("equalizer", "Еквалайзер", "multimedia-equalizer-symbolic"),
            ("templates", "Шаблони", "view-list-symbolic"),
        ];
        let mut navigation_rows = Vec::with_capacity(sections.len());
        for (page_name, title, icon_name) in sections {
            let row = gtk::ListBoxRow::new();
            let row_content = gtk::Box::new(gtk::Orientation::Horizontal, 0);
            row_content.add_css_class("quiet-player-settings-navigation-row-content");

            let icon = gtk::Image::from_icon_name(icon_name);
            icon.set_pixel_size(20);
            icon.set_valign(gtk::Align::Center);
            let label = gtk::Label::new(Some(title));
            label.set_xalign(0.0);
            label.set_hexpand(true);
            row_content.append(&icon);
            row_content.append(&label);
            row.set_child(Some(&row_content));
            row.set_selectable(true);
            row.set_activatable(true);
            navigation_list.append(&row);
            navigation_rows.push((row, title.to_owned(), page_name.to_owned()));
        }

        let search_rows: Vec<_> = navigation_rows
            .iter()
            .map(|(row, title, _)| (row.clone(), title.clone()))
            .collect();
        search_entry.connect_search_changed(move |entry| {
            let query = entry.text().trim().to_lowercase();
            for (row, title) in &search_rows {
                row.set_visible(query.is_empty() || title.to_lowercase().contains(&query));
            }
        });

        let search_entry_for_toggle = search_entry.clone();
        let search_revealer_for_toggle = search_revealer.clone();
        search_button.connect_toggled(move |button| {
            let reveal = button.is_active();
            search_revealer_for_toggle.set_reveal_child(reveal);
            if reveal {
                search_entry_for_toggle.grab_focus();
            } else {
                search_entry_for_toggle.set_text("");
            }
        });

        let sidebar_content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        sidebar_content.append(&search_revealer);
        let sidebar_scrolled = gtk::ScrolledWindow::new();
        sidebar_scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        sidebar_scrolled.set_child(Some(&navigation_list));
        sidebar_scrolled.set_vexpand(true);
        sidebar_content.append(&sidebar_scrolled);

        let sidebar_toolbar = adw::ToolbarView::new();
        sidebar_toolbar.set_top_bar_style(adw::ToolbarStyle::Flat);
        sidebar_toolbar.add_top_bar(&sidebar_header);
        sidebar_toolbar.set_content(Some(&sidebar_content));
        let sidebar_page = adw::NavigationPage::new(&sidebar_toolbar, "Налаштування");

        let split_view = adw::NavigationSplitView::new();
        split_view.set_sidebar(Some(&sidebar_page));
        split_view.set_content(Some(&content_page));
        split_view.set_sidebar_width_fraction(0.25);
        split_view.set_min_sidebar_width(220.0);
        split_view.set_max_sidebar_width(280.0);
        split_view.set_hexpand(true);
        split_view.set_vexpand(true);

        let split_for_selection = split_view.clone();
        let stack_for_selection = stack.clone();
        let content_page_for_selection = content_page.clone();
        navigation_list.connect_row_selected(move |_, row| {
            let Some(row) = row else {
                return;
            };
            let (page_name, title) = match row.index() {
                0 => ("general", "Загальне"),
                1 => ("library", "Фонотека"),
                2 => ("playback", "Відтворення"),
                3 => ("equalizer", "Еквалайзер"),
                4 => ("templates", "Шаблони"),
                _ => return,
            };
            stack_for_selection.set_visible_child_name(page_name);
            content_page_for_selection.set_title(title);
            split_for_selection.set_show_content(true);
        });
        if let Some((first_row, _, _)) = navigation_rows.first() {
            navigation_list.select_row(Some(first_row));
        }

        // Collapse into a single-page navigation flow on narrow windows.
        let breakpoint = adw::Breakpoint::new(
            adw::BreakpointCondition::parse("max-width: 760sp")
                .expect("valid settings sidebar breakpoint"),
        );
        let split_for_collapse = split_view.clone();
        breakpoint.connect_apply(move |_| split_for_collapse.set_collapsed(true));
        let split_for_expand = split_view.clone();
        breakpoint.connect_unapply(move |_| split_for_expand.set_collapsed(false));
        window.add_breakpoint(breakpoint);

        window.set_content(Some(&split_view));
        window.connect_close_request(|window| {
            window.set_visible(false);
            glib::Propagation::Stop
        });

        Self { window }
    }

    pub fn present(&self) {
        self.window.present();
    }

    pub fn destroy(&self) {
        self.window.destroy();
    }
}
