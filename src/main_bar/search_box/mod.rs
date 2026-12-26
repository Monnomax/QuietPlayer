use adw::glib;
use adw::gtk;
use adw::prelude::*;

#[derive(Clone)]
pub struct SearchBox {
    root: gtk::Box,
    entry: gtk::SearchEntry,
}

impl SearchBox {
    pub fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root.add_css_class("quiet-player-search-box");
        root.set_hexpand(false);
        root.set_vexpand(false);

        let entry = gtk::SearchEntry::new();
        entry.add_css_class("quiet-player-search-entry");
        entry.set_focus_on_click(true);
        entry.set_placeholder_text(Some("Пошук"));
        entry.set_hexpand(true);
        entry.set_halign(gtk::Align::Fill);
        entry.set_valign(gtk::Align::Center);
        root.append(&entry);

        Self { root, entry }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    /// Watch GTK's native clear icon directly. GtkSearchEntry implements this icon
    /// as its final GtkImage child, with a private GestureClick that claims the click.
    /// A capture-phase legacy controller observes the release before that gesture;
    /// the idle callback runs after GTK has emptied the entry.
    pub fn install_clear_button_focus(&self, window: &adw::ApplicationWindow) {
        let clear_icon = self
            .entry
            .last_child()
            .and_then(|widget| widget.downcast::<gtk::Image>().ok())
            .filter(|image| image.icon_name().as_deref() == Some("edit-clear-symbolic"));

        let Some(clear_icon) = clear_icon else {
            eprintln!(
                "[QUIET_PLAYER] Не знайдено вбудовану кнопку очищення GtkSearchEntry; автоматичне зняття фокуса вимкнено."
            );
            return;
        };

        let controller = gtk::EventControllerLegacy::new();
        controller.set_propagation_phase(gtk::PropagationPhase::Capture);

        let entry = self.entry.clone();
        let window = window.downgrade();
        controller.connect_event(move |_controller, event| {
            if event.event_type() == gtk::gdk::EventType::ButtonRelease {
                let entry = entry.clone();
                let window = window.clone();
                glib::idle_add_local_once(move || {
                    // GTK's own clear-icon handler empties the text later in this
                    // same event dispatch. The idle callback therefore runs after it.
                    if !entry.text().is_empty() {
                        return;
                    }

                    if let Some(window) = window.upgrade() {
                        gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
                    }
                });
            }

            glib::Propagation::Proceed
        });

        clear_icon.add_controller(controller);
    }

    pub fn downgrade_entry(&self) -> glib::WeakRef<gtk::SearchEntry> {
        self.entry.downgrade()
    }

    pub fn set_text(&self, text: &str) {
        if self.entry.text().as_str() != text {
            self.entry.set_text(text);
        }
    }

    pub fn connect_search_changed<F>(&self, callback: F)
    where
        F: Fn(String) + 'static,
    {
        self.entry.connect_search_changed(move |entry| {
            callback(entry.text().to_string());
        });
    }
}
