use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;
use adw::{ActionRow, ExpanderRow, PreferencesGroup, PreferencesPage};

use crate::sidebar_template::{
    AudioTag, SidebarLevel, SidebarTemplate, SidebarTemplateCollection, SortDirection,
};

const BUILTIN_TEMPLATE_ID: &str = "builtin-artist-album";

pub(super) fn build_templates_page(
    collection: Rc<RefCell<SidebarTemplateCollection>>,
    on_templates_changed: Rc<dyn Fn()>,
) -> PreferencesPage {
    let page = PreferencesPage::new();
    page.set_title("Шаблони");
    page.set_icon_name(Some("view-list-symbolic"));

    let create_group = PreferencesGroup::new();
    create_group.set_title("Створити шаблон");

    // quiet-player-templates-libadwaita-boxed-lists-v1
    // Use a real boxed list so preference rows receive standard libadwaita styling.
    let create_rows = gtk::ListBox::new();
    create_rows.set_selection_mode(gtk::SelectionMode::None);
    create_rows.add_css_class("boxed-list");
    create_group.add(&create_rows);

    let saved_group = PreferencesGroup::new();
    saved_group.set_title("Шаблони");

    let saved_rows = gtk::ListBox::new();
    saved_rows.set_selection_mode(gtk::SelectionMode::None);
    saved_rows.add_css_class("boxed-list");
    saved_group.add(&saved_rows);

    let draft = Rc::new(RefCell::new(Vec::<SidebarLevel>::new()));
    rebuild_creation_group(
        &create_rows,
        &saved_rows,
        Rc::clone(&collection),
        Rc::clone(&draft),
        Rc::clone(&on_templates_changed),
    );
    rebuild_saved_templates(
        &saved_rows,
        Rc::clone(&collection),
        Rc::clone(&on_templates_changed),
    );

    page.add(&create_group);
    page.add(&saved_group);
    page
}

fn clear_list(container: &gtk::ListBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn direction_label(direction: SortDirection) -> &'static str {
    match direction {
        SortDirection::Ascending => "За зростанням",
        SortDirection::Descending => "За спаданням",
    }
}

fn direction_icon(direction: SortDirection) -> &'static str {
    match direction {
        SortDirection::Ascending => "view-sort-ascending-symbolic",
        SortDirection::Descending => "view-sort-descending-symbolic",
    }
}

fn make_template_id(levels: &[SidebarLevel]) -> String {
    let identity = levels
        .iter()
        .map(|level| level.tag.id())
        .collect::<Vec<_>>()
        .join("/");
    let mut hasher = DefaultHasher::new();
    identity.hash(&mut hasher);
    format!("custom-{:016x}", hasher.finish())
}

fn make_template_name(levels: &[SidebarLevel]) -> String {
    let name = levels
        .iter()
        .map(|level| level.tag.label())
        .collect::<Vec<_>>()
        .join(" • ");
    if name.chars().count() <= 80 {
        name
    } else {
        format!("{}…", name.chars().take(79).collect::<String>())
    }
}

fn rebuild_creation_group(
    group: &gtk::ListBox,
    saved_group: &gtk::ListBox,
    collection: Rc<RefCell<SidebarTemplateCollection>>,
    draft: Rc<RefCell<Vec<SidebarLevel>>>,
    on_templates_changed: Rc<dyn Fn()>,
) {
    clear_list(group);

    let available_tags: Vec<AudioTag> = AudioTag::ALL
        .iter()
        .copied()
        .filter(|tag| !draft.borrow().iter().any(|level| level.tag == *tag))
        .collect();
    let labels: Vec<&str> = available_tags.iter().map(|tag| tag.label()).collect();
    let dropdown = gtk::DropDown::from_strings(&labels);
    dropdown.set_hexpand(true);
    dropdown.add_css_class("quiet-player-template-tag-dropdown");
    dropdown.set_valign(gtk::Align::Center);
    dropdown.set_sensitive(!available_tags.is_empty() && draft.borrow().len() < 8);

    let add_button = gtk::Button::builder()
        .icon_name("list-add-symbolic")
        .has_frame(false)
        .valign(gtk::Align::Center)
        .build();
    add_button.add_css_class("flat");
    add_button.add_css_class("quiet-player-template-action-button");
    add_button.set_sensitive(!available_tags.is_empty() && draft.borrow().len() < 8);
    crate::tooltips::set_tooltip_text(&add_button, Some("Додати рівень"));

    let add_row = ActionRow::new();
    add_row.set_title("Додати рівень дерева");
    add_row.add_suffix(&dropdown);
    add_row.add_suffix(&add_button);

    let group_weak = group.downgrade();
    let saved_group_weak = saved_group.downgrade();
    let collection_for_add = Rc::clone(&collection);
    let draft_for_add = Rc::clone(&draft);
    let changed_for_add = Rc::clone(&on_templates_changed);
    let available_for_add = available_tags.clone();
    add_button.connect_clicked(move |_| {
        let Some(tag) = available_for_add.get(dropdown.selected() as usize).copied() else {
            return;
        };
        {
            let mut levels = draft_for_add.borrow_mut();
            if levels.len() >= 8 || levels.iter().any(|level| level.tag == tag) {
                return;
            }
            levels.push(SidebarLevel::new(tag, SortDirection::Ascending));
        }
        if let (Some(group), Some(saved_group)) = (group_weak.upgrade(), saved_group_weak.upgrade())
        {
            rebuild_creation_group(
                &group,
                &saved_group,
                Rc::clone(&collection_for_add),
                Rc::clone(&draft_for_add),
                Rc::clone(&changed_for_add),
            );
        }
    });
    group.append(&add_row);

    let draft_snapshot = draft.borrow().clone();
    for (index, level) in draft_snapshot.iter().copied().enumerate() {
        let row = ActionRow::new();
        row.set_title(level.tag.label());
        row.set_subtitle(direction_label(level.direction));

        let direction_button = gtk::Button::builder()
            .icon_name(direction_icon(level.direction))
            .has_frame(false)
            .valign(gtk::Align::Center)
            .build();
        direction_button.add_css_class("flat");
        direction_button.add_css_class("quiet-player-template-action-button");
        crate::tooltips::set_tooltip_text(&direction_button, Some("Змінити напрямок сортування"));

        let remove_button = gtk::Button::builder()
            .icon_name("list-remove-symbolic")
            .has_frame(false)
            .valign(gtk::Align::Center)
            .build();
        remove_button.add_css_class("flat");
        remove_button.add_css_class("quiet-player-template-action-button");
        crate::tooltips::set_tooltip_text(&remove_button, Some("Видалити рівень"));
        row.add_suffix(&direction_button);
        row.add_suffix(&remove_button);

        let draft_for_direction = Rc::clone(&draft);
        let row_for_direction = row.downgrade();
        direction_button.connect_clicked(move |button| {
            let updated = {
                let mut levels = draft_for_direction.borrow_mut();
                let Some(current) = levels.get_mut(index) else {
                    return;
                };
                current.direction = current.direction.toggled();
                current.direction
            };
            button.set_icon_name(direction_icon(updated));
            if let Some(row) = row_for_direction.upgrade() {
                row.set_subtitle(direction_label(updated));
            }
        });

        let group_weak = group.downgrade();
        let saved_group_weak = saved_group.downgrade();
        let collection_for_remove = Rc::clone(&collection);
        let draft_for_remove = Rc::clone(&draft);
        let changed_for_remove = Rc::clone(&on_templates_changed);
        remove_button.connect_clicked(move |_| {
            {
                let mut levels = draft_for_remove.borrow_mut();
                if index >= levels.len() {
                    return;
                }
                levels.remove(index);
            }
            if let (Some(group), Some(saved_group)) =
                (group_weak.upgrade(), saved_group_weak.upgrade())
            {
                rebuild_creation_group(
                    &group,
                    &saved_group,
                    Rc::clone(&collection_for_remove),
                    Rc::clone(&draft_for_remove),
                    Rc::clone(&changed_for_remove),
                );
            }
        });

        group.append(&row);
    }

    let action_row = ActionRow::new();
    action_row.set_title("Зберегти шаблон");
    let cancel_button = gtk::Button::with_label("Скасувати");
    cancel_button.add_css_class("flat");
    cancel_button.set_valign(gtk::Align::Center);
    let save_button = gtk::Button::with_label("Зберегти");
    save_button.add_css_class("suggested-action");
    save_button.set_valign(gtk::Align::Center);
    save_button.set_sensitive(!draft_snapshot.is_empty());
    action_row.add_suffix(&cancel_button);
    action_row.add_suffix(&save_button);

    let group_weak = group.downgrade();
    let saved_group_weak = saved_group.downgrade();
    let draft_for_cancel = Rc::clone(&draft);
    let collection_for_cancel = Rc::clone(&collection);
    let changed_for_cancel = Rc::clone(&on_templates_changed);
    cancel_button.connect_clicked(move |_| {
        draft_for_cancel.borrow_mut().clear();
        if let (Some(group), Some(saved_group)) = (group_weak.upgrade(), saved_group_weak.upgrade())
        {
            rebuild_creation_group(
                &group,
                &saved_group,
                Rc::clone(&collection_for_cancel),
                Rc::clone(&draft_for_cancel),
                Rc::clone(&changed_for_cancel),
            );
        }
    });

    let group_weak = group.downgrade();
    let saved_group_weak = saved_group.downgrade();
    let collection_for_save = Rc::clone(&collection);
    let draft_for_save = Rc::clone(&draft);
    let changed_for_save = Rc::clone(&on_templates_changed);
    save_button.connect_clicked(move |_| {
        let levels = draft_for_save.borrow().clone();
        if levels.is_empty() {
            return;
        }
        let template = SidebarTemplate {
            id: make_template_id(&levels),
            name: make_template_name(&levels),
            levels,
        };
        let save_result = {
            let mut collection = collection_for_save.borrow_mut();
            let previous = collection.clone();
            if !collection.add_template(template) {
                eprintln!(
                    "Quiet Player: шаблон із такою комбінацією тегів уже існує або некоректний."
                );
                return;
            }
            if let Err(error) = collection.save() {
                *collection = previous;
                Err(error)
            } else {
                Ok(())
            }
        };
        if let Err(error) = save_result {
            eprintln!("Quiet Player: не вдалося зберегти шаблон SideBar: {error}");
            return;
        }
        draft_for_save.borrow_mut().clear();
        changed_for_save();
        if let Some(saved_group) = saved_group_weak.upgrade() {
            rebuild_saved_templates(
                &saved_group,
                Rc::clone(&collection_for_save),
                Rc::clone(&changed_for_save),
            );
        }
        if let (Some(group), Some(saved_group)) = (group_weak.upgrade(), saved_group_weak.upgrade())
        {
            rebuild_creation_group(
                &group,
                &saved_group,
                Rc::clone(&collection_for_save),
                Rc::clone(&draft_for_save),
                Rc::clone(&changed_for_save),
            );
        }
    });

    group.append(&action_row);
}

fn rebuild_saved_templates(
    group: &gtk::ListBox,
    collection: Rc<RefCell<SidebarTemplateCollection>>,
    on_templates_changed: Rc<dyn Fn()>,
) {
    clear_list(group);
    let templates = collection.borrow().templates().to_vec();
    let group_weak = group.downgrade();

    for template in templates {
        let expander = ExpanderRow::new();
        expander.set_title(&template.name);
        if template.id == BUILTIN_TEMPLATE_ID {}
        for (index, level) in template.levels.iter().copied().enumerate() {
            let row = ActionRow::new();
            row.set_title(level.tag.label());
            row.set_subtitle(direction_label(level.direction));

            if template.id != BUILTIN_TEMPLATE_ID {
                let direction_button = gtk::Button::builder()
                    .icon_name(direction_icon(level.direction))
                    .has_frame(false)
                    .valign(gtk::Align::Center)
                    .build();
                direction_button.add_css_class("flat");
                direction_button.add_css_class("quiet-player-template-action-button");
                crate::tooltips::set_tooltip_text(
                    &direction_button,
                    Some("Змінити напрямок сортування"),
                );
                row.add_suffix(&direction_button);

                let template_id = template.id.clone();
                let collection_for_direction = Rc::clone(&collection);
                let changed_for_direction = Rc::clone(&on_templates_changed);
                let row_for_direction = row.downgrade();
                let button_for_direction = direction_button.downgrade();
                direction_button.connect_clicked(move |_| {
                    let save_result = {
                        let mut collection = collection_for_direction.borrow_mut();
                        let Some(mut updated) = collection
                            .templates()
                            .iter()
                            .find(|item| item.id == template_id)
                            .cloned()
                        else {
                            return;
                        };
                        let previous = updated.clone();
                        let Some(level) = updated.levels.get_mut(index) else {
                            return;
                        };
                        level.direction = level.direction.toggled();
                        let new_direction = level.direction;
                        if !collection.replace_template(updated) {
                            return;
                        }
                        match collection.save() {
                            Ok(()) => Ok(new_direction),
                            Err(error) => {
                                let _ = collection.replace_template(previous);
                                Err(error)
                            }
                        }
                    };
                    let new_direction = match save_result {
                        Ok(direction) => direction,
                        Err(error) => {
                            eprintln!(
                                "Quiet Player: не вдалося зберегти сортування шаблону: {error}"
                            );
                            return;
                        }
                    };
                    if let Some(row) = row_for_direction.upgrade() {
                        row.set_subtitle(direction_label(new_direction));
                    }
                    if let Some(button) = button_for_direction.upgrade() {
                        button.set_icon_name(direction_icon(new_direction));
                    }
                    changed_for_direction();
                });
            }
            expander.add_row(&row);
        }

        if template.id != BUILTIN_TEMPLATE_ID {
            let delete_button = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .has_frame(false)
                .valign(gtk::Align::Center)
                .build();
            delete_button.add_css_class("flat");
            delete_button.add_css_class("quiet-player-template-action-button");
            crate::tooltips::set_tooltip_text(&delete_button, Some("Видалити шаблон"));
            expander.add_suffix(&delete_button);

            let template_id = template.id.clone();
            let collection_for_delete = Rc::clone(&collection);
            let changed_for_delete = Rc::clone(&on_templates_changed);
            let group_for_delete = group_weak.clone();
            delete_button.connect_clicked(move |_| {
                let save_result = {
                    let mut collection = collection_for_delete.borrow_mut();
                    if !collection.remove_template(&template_id) {
                        return;
                    }
                    collection.save()
                };
                if let Err(error) = save_result {
                    eprintln!("Quiet Player: не вдалося видалити шаблон SideBar: {error}");
                    return;
                }
                changed_for_delete();
                if let Some(group) = group_for_delete.upgrade() {
                    rebuild_saved_templates(
                        &group,
                        Rc::clone(&collection_for_delete),
                        Rc::clone(&changed_for_delete),
                    );
                }
            });
        }

        group.append(&expander);
    }
}
