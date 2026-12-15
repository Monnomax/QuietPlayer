use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;

use adw::glib;
use adw::gtk;
use adw::prelude::*;

struct TooltipEntry {
    widget: glib::WeakRef<gtk::Widget>,
    text: String,
}

struct TooltipState {
    enabled: bool,
    entries: Vec<TooltipEntry>,
}

impl TooltipState {
    fn load() -> Self {
        let enabled = fs::read_to_string(settings_file())
            .map(|value| !matches!(value.trim(), "false" | "0" | "off"))
            .unwrap_or(true);
        Self {
            enabled,
            entries: Vec::new(),
        }
    }
}

thread_local! {
    static STATE: RefCell<TooltipState> = RefCell::new(TooltipState::load());
}

/// Returns whether application tooltips are currently enabled.
pub fn is_enabled() -> bool {
    STATE.with(|state| state.borrow().enabled)
}

/// Updates the global application tooltip preference and all live registered widgets.
pub fn set_enabled(enabled: bool) {
    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.enabled = enabled;
        state.entries.retain(|entry| {
            if let Some(widget) = entry.widget.upgrade() {
                widget.set_tooltip_text(if enabled {
                    Some(entry.text.as_str())
                } else {
                    None
                });
                true
            } else {
                false
            }
        });
    });

    if let Err(error) = save_enabled(enabled) {
        eprintln!("Quiet Player: не вдалося зберегти параметр підказок: {error}");
    }
}

/// Registers or updates a widget tooltip and applies the current preference immediately.
pub fn set_tooltip_text<W: IsA<gtk::Widget>>(widget: &W, text: Option<&str>) {
    let widget: &gtk::Widget = widget.as_ref();

    STATE.with(|state| {
        let mut state = state.borrow_mut();
        state.entries.retain(|entry| {
            entry
                .widget
                .upgrade()
                .map(|registered| registered != *widget)
                .unwrap_or(false)
        });

        if let Some(text) = text.filter(|text| !text.is_empty()) {
            state.entries.push(TooltipEntry {
                widget: widget.downgrade(),
                text: text.to_owned(),
            });
            widget.set_tooltip_text(if state.enabled { Some(text) } else { None });
        } else {
            widget.set_tooltip_text(None);
        }
    });
}

fn settings_file() -> PathBuf {
    config_dir()
        .join("quiet-player")
        .join("tooltips-enabled.txt")
}

fn config_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(path);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config");
    }
    PathBuf::from(".")
}

fn save_enabled(enabled: bool) -> std::io::Result<()> {
    let path = settings_file();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, if enabled { "true\n" } else { "false\n" })
}
