use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use adw::gio;
use adw::gio::prelude::*;
use adw::gtk;
use adw::prelude::*;
use adw::{ActionRow, PreferencesGroup, PreferencesPage};

pub(super) fn build_library_page(parent: &adw::ApplicationWindow) -> PreferencesPage {
    let page = PreferencesPage::new();
    page.set_title("Фонотека");
    page.set_icon_name(Some("folder-symbolic"));

    let group = PreferencesGroup::new();
    group.set_title("Джерела");

    let sources = Rc::new(RefCell::new(load_sources()));

    let add_row = ActionRow::new();
    add_row.set_title("Додати джерело");

    let add_button = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .has_frame(false)
        .focusable(false)
        .valign(gtk::Align::Center)
        .build();
    crate::tooltips::set_tooltip_text(&add_button, Some("Додати теку"));
    add_button.add_css_class("flat");
    add_button.add_css_class("quiet-player-library-source-action-button");
    add_row.add_suffix(&add_button);
    add_row.set_activatable_widget(Some(&add_button));
    group.add(&add_row);

    // Restore saved sources below the add-source row.
    for path in sources.borrow().iter() {
        append_source_row(&group, path.clone(), Rc::clone(&sources));
    }

    {
        // Weak widget references avoid ownership cycles through GTK signal handlers.
        let parent = parent.downgrade();
        let group = group.downgrade();
        let sources = Rc::clone(&sources);
        add_button.connect_clicked(move |_| {
            let Some(parent) = parent.upgrade() else {
                return;
            };
            let chooser = gtk::FileChooserNative::new(
                Some("Вибрати теку з музикою"),
                Some(&parent),
                gtk::FileChooserAction::SelectFolder,
                Some("Вибрати"),
                Some("Скасувати"),
            );
            chooser.set_modal(true);

            let group = group.clone();
            let sources = Rc::clone(&sources);
            chooser.connect_response(move |dialog, response| {
                if response == gtk::ResponseType::Accept {
                    if let (Some(group), Some(path)) =
                        (group.upgrade(), dialog.file().and_then(|file| file.path()))
                    {
                        if path.is_dir() {
                            let mut current = sources.borrow_mut();
                            if !current.iter().any(|existing| existing == &path) {
                                current.push(path.clone());
                                if let Err(error) = save_sources(&current) {
                                    eprintln!(
                                        "Quiet Player: не вдалося зберегти список тек: {error}"
                                    );
                                }
                                drop(current);
                                append_source_row(&group, path, Rc::clone(&sources));
                            }
                        }
                    }
                }
                dialog.hide();
            });
            chooser.show();
        });
    }

    page.add(&group);
    page
}

fn append_source_row(group: &PreferencesGroup, path: PathBuf, sources: Rc<RefCell<Vec<PathBuf>>>) {
    let row = ActionRow::new();
    let title = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| path.to_string_lossy().into_owned());
    let subtitle = path.to_string_lossy();
    row.set_title(&title);
    row.set_subtitle(&subtitle);

    let remove_button = gtk::Button::builder()
        .icon_name("list-remove-symbolic")
        .has_frame(false)
        .focusable(false)
        .valign(gtk::Align::Center)
        .build();
    crate::tooltips::set_tooltip_text(&remove_button, Some("Видалити джерело"));
    remove_button.add_css_class("flat");
    remove_button.add_css_class("quiet-player-library-source-action-button");
    row.add_suffix(&remove_button);

    let group_for_remove = group.downgrade();
    let row_for_remove = row.downgrade();
    let sources_for_remove = Rc::clone(&sources);
    remove_button.connect_clicked(move |_| {
        if let (Some(group), Some(row)) = (group_for_remove.upgrade(), row_for_remove.upgrade()) {
            group.remove(&row);
        }
        let mut current = sources_for_remove.borrow_mut();
        current.retain(|existing| existing != &path);
        if let Err(error) = save_sources(&current) {
            eprintln!("Quiet Player: не вдалося оновити список тек: {error}");
        }
    });

    group.add(&row);
}

fn sources_file() -> PathBuf {
    glib_config_dir()
        .join("quiet-player")
        .join("library-sources.txt")
}

fn glib_config_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(path);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".config");
    }
    PathBuf::from(".")
}

fn load_sources() -> Vec<PathBuf> {
    let file_path = sources_file();
    let Ok(contents) = fs::read_to_string(file_path) else {
        return Vec::new();
    };

    let mut paths = Vec::new();
    for uri in contents.lines().filter(|line| !line.trim().is_empty()) {
        if let Some(path) = gio::File::for_uri(uri).path() {
            if (path.is_dir() || path.is_file()) && !paths.iter().any(|existing| existing == &path)
            {
                paths.push(path);
            }
        }
    }
    paths
}

fn save_sources(paths: &[PathBuf]) -> std::io::Result<()> {
    let file_path = sources_file();
    if let Some(parent) = file_path.parent() {
        fs::create_dir_all(parent)?;
    }

    let contents = paths
        .iter()
        .map(|path| gio::File::for_path(path).uri().to_string())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(file_path, contents)
}
