use std::path::PathBuf;
use std::rc::Rc;

use adw::gio;
use adw::gtk;
use adw::prelude::*;

pub fn build_button(
    parent: &adw::ApplicationWindow,
    on_selected: Rc<dyn Fn(Vec<PathBuf>)>,
) -> gtk::Button {
    let icon_directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("data/icons/hicolor/scalable/actions");
    let icon_svg = icon_directory.join("add-files-symbolic.svg");
    let icon_without_extension = icon_directory.join("add-files-symbolic");
    let icon_path = if icon_without_extension.is_file() {
        icon_without_extension
    } else {
        icon_svg
    };
    let image = if icon_path.is_file() {
        let icon_file = gio::File::for_path(&icon_path);
        let icon = gtk::IconPaintable::for_file(&icon_file, 16, 1);
        gtk::Image::from_paintable(Some(&icon))
    } else {
        gtk::Image::from_icon_name("list-add-symbolic")
    };
    image.set_pixel_size(16);
    image.add_css_class("quiet-player-settings-icon");

    let button = gtk::Button::builder()
        .child(&image)
        .has_frame(false)
        .focusable(false)
        .build();
    button.add_css_class("flat");
    button.add_css_class("quiet-player-settings-button");
    button.add_css_class("quiet-player-add-files-button");
    button.set_valign(gtk::Align::Center);
    crate::tooltips::set_tooltip_text(&button, Some("Додати файли або теки до фонотеки"));

    // AdwApplicationWindow is a GtkWindow subclass; explicitly upcast before
    // storing the weak reference used by the generic GTK dialog.
    let parent_window: gtk::Window = parent.clone().upcast();
    let parent = parent_window.downgrade();
    button.connect_clicked(move |_| {
        let Some(parent) = parent.upgrade() else {
            return;
        };
        present_source_chooser(&parent, Rc::clone(&on_selected));
    });

    button
}

#[allow(deprecated)]
fn present_source_chooser(parent: &gtk::Window, on_selected: Rc<dyn Fn(Vec<PathBuf>)>) {
    let dialog = gtk::Dialog::builder()
        .transient_for(parent)
        .modal(true)
        .title("Додати до фонотеки")
        .default_width(860)
        .default_height(620)
        .build();
    dialog.add_button("Скасувати", gtk::ResponseType::Cancel);
    let add_button = dialog.add_button("Додати", gtk::ResponseType::Accept);
    add_button.add_css_class("suggested-action");
    dialog.set_default_response(gtk::ResponseType::Accept);

    let content = dialog.content_area();
    content.set_spacing(10);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);

    let mode_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    mode_row.set_valign(gtk::Align::Center);
    let mode_label = gtk::Label::new(Some("Тип вибору:"));
    mode_label.set_xalign(0.0);
    let mode = gtk::DropDown::from_strings(&["Аудіофайли", "Теки"]);
    mode.set_selected(0);
    mode.set_valign(gtk::Align::Center);
    mode_row.append(&mode_label);
    mode_row.append(&mode);
    content.append(&mode_row);

    let chooser = gtk::FileChooserWidget::new(gtk::FileChooserAction::Open);
    chooser.set_hexpand(true);
    chooser.set_vexpand(true);
    chooser.set_select_multiple(true);

    let audio_filter = gtk::FileFilter::new();
    audio_filter.set_name(Some("Підтримувані аудіофайли"));
    for extension in [
        "aac", "aif", "aiff", "ape", "dff", "dsf", "flac", "m4a", "m4b", "mp3", "mp4", "mpc",
        "oga", "ogg", "opus", "spx", "wav", "wv",
    ] {
        audio_filter.add_pattern(&format!("*.{extension}"));
        audio_filter.add_pattern(&format!("*.{}", extension.to_ascii_uppercase()));
    }
    chooser.add_filter(&audio_filter);
    chooser.set_filter(&audio_filter);

    let chooser_for_mode = chooser.clone();
    mode.connect_selected_notify(move |mode| {
        let action = if mode.selected() == 1 {
            gtk::FileChooserAction::SelectFolder
        } else {
            gtk::FileChooserAction::Open
        };
        chooser_for_mode.set_action(action);
    });
    content.append(&chooser);

    let chooser_for_response = chooser.clone();
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            let selected = chooser_for_response.files();
            let mut paths = Vec::new();
            for index in 0..selected.n_items() {
                let Some(object) = selected.item(index) else {
                    continue;
                };
                let Ok(file) = object.downcast::<gio::File>() else {
                    continue;
                };
                if let Some(path) = file.path() {
                    if !paths.iter().any(|existing| existing == &path) {
                        paths.push(path);
                    }
                }
            }
            if !paths.is_empty() {
                on_selected(paths);
            }
        }
        dialog.close();
    });

    dialog.present();
}
