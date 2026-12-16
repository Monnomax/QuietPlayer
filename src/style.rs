use adw::gtk;
use adw::prelude::*;
use adw::ApplicationWindow;
use std::path::PathBuf;

/// Завантажує стилі з окремого файла проєкту. Зміни CSS не потребують
/// повторної компіляції: достатньо перезапустити Quiet Player.
pub fn install_css() {
    let css_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("data")
        .join("quiet-player.css");

    let css = match std::fs::read_to_string(&css_path) {
        Ok(css) => css,
        Err(error) => {
            eprintln!(
                "Quiet Player: не вдалося прочитати CSS-файл '{}': {error}",
                css_path.display()
            );
            return;
        }
    };

    let provider = gtk::CssProvider::new();
    provider.load_from_data(&css);

    if let Some(display) = gtk::gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    } else {
        eprintln!("Quiet Player: не вдалося завантажити CSS — дисплей недоступний.");
    }
}

/// Синхронізує класи головного вікна з ефективною темою Libadwaita.
pub fn watch_system_theme(window: &ApplicationWindow) {
    sync_window_theme(window);

    let weak_window = window.downgrade();
    adw::StyleManager::default().connect_notify_local(Some("dark"), move |manager, _| {
        if let Some(window) = weak_window.upgrade() {
            set_window_theme_class(&window, manager.is_dark());
        }
    });
}

fn sync_window_theme(window: &ApplicationWindow) {
    set_window_theme_class(window, adw::StyleManager::default().is_dark());
}

fn set_window_theme_class(window: &ApplicationWindow, is_dark: bool) {
    if is_dark {
        window.remove_css_class("light");
        window.add_css_class("dark");
    } else {
        window.remove_css_class("dark");
        window.add_css_class("light");
    }
}
