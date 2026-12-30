use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use adw::glib;
use adw::gtk;
use adw::prelude::*;
use adw::{ActionRow, ExpanderRow, PreferencesGroup, PreferencesPage};

use crate::playback::equalizer::BAND_FREQUENCIES;

mod genre;
pub(crate) use genre::{EqGenreSettings, GENRE_CHOICES};

#[derive(Clone)]
pub(crate) struct EqPreset {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) gains_db: [f32; 10],
    pub(crate) preamp_db: f32,
}

#[derive(Clone)]
pub(crate) struct EqPresetStore {
    presets: Rc<RefCell<Vec<EqPreset>>>,
    builtin_directory: PathBuf,
    user_directory: PathBuf,
}

impl EqPresetStore {
    pub(crate) fn load() -> Self {
        let builtin_directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/eq_presets");
        let config_directory = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .unwrap_or_else(|| PathBuf::from(".config"));
        let user_directory = config_directory.join("quiet-player/eq_presets");

        let mut paths = BTreeMap::<String, PathBuf>::new();
        for directory in [&builtin_directory, &user_directory] {
            let Ok(entries) = std::fs::read_dir(directory) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_file()
                    || !path
                        .extension()
                        .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("json"))
                {
                    continue;
                }
                let Some(id) = path.file_stem().and_then(|stem| stem.to_str()) else {
                    continue;
                };
                if is_valid_preset_id(id) {
                    // The user copy is visited last and overrides the factory file.
                    paths.insert(id.to_owned(), path);
                }
            }
        }

        let mut presets = Vec::new();
        for (id, path) in paths {
            let parsed = std::fs::read_to_string(&path)
                .ok()
                .and_then(|source| serde_json::from_str::<serde_json::Value>(&source).ok());
            let Some(value) = parsed else {
                eprintln!("Quiet Player: пресет '{id}.json' пропущено: помилка читання або JSON");
                continue;
            };
            let Some(gains_db) = extract_preset_gains(&value) else {
                eprintln!("Quiet Player: пресет '{id}.json' пропущено: не знайдено 10 значень смуг еквалайзера");
                continue;
            };
            let preamp_db = extract_preset_preamp(&value);
            let name = ["name", "title", "preset", "label"]
                .iter()
                .find_map(|key| value.get(*key).and_then(serde_json::Value::as_str))
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| id.clone());
            presets.push(EqPreset {
                id,
                name,
                gains_db,
                preamp_db,
            });
        }

        if presets.is_empty() {
            eprintln!(
                "Quiet Player: не знайдено коректних пресетів у {}",
                builtin_directory.display()
            );
        }

        Self {
            presets: Rc::new(RefCell::new(presets)),
            builtin_directory,
            user_directory,
        }
    }

    pub(crate) fn presets(&self) -> Vec<EqPreset> {
        self.presets.borrow().clone()
    }

    pub(crate) fn get_by_index(&self, index: usize) -> Option<EqPreset> {
        self.presets.borrow().get(index).cloned()
    }

    pub(crate) fn get_by_id(&self, id: &str) -> Option<EqPreset> {
        self.presets
            .borrow()
            .iter()
            .find(|preset| preset.id == id)
            .cloned()
    }

    pub(crate) fn matching_id(&self, gains_db: [f32; 10], preamp_db: f32) -> Option<String> {
        self.presets
            .borrow()
            .iter()
            .find(|preset| {
                preset
                    .gains_db
                    .iter()
                    .zip(gains_db.iter())
                    .all(|(preset_gain, current_gain)| (*preset_gain - *current_gain).abs() <= 0.26)
                    && (preset.preamp_db - preamp_db).abs() <= 0.26
            })
            .map(|preset| preset.id.clone())
    }

    pub(crate) fn save_preset_values(
        &self,
        id: &str,
        gains_db: [f32; 10],
        preamp_db: f32,
    ) -> Result<(), String> {
        if !is_valid_preset_id(id) || !self.presets.borrow().iter().any(|preset| preset.id == id) {
            return Err(format!("Невідомий ідентифікатор пресета: {id}"));
        }

        let user_path = self.user_directory.join(format!("{id}.json"));
        let source_path = if user_path.is_file() {
            user_path.clone()
        } else {
            self.builtin_directory.join(format!("{id}.json"))
        };
        let source = std::fs::read_to_string(&source_path).map_err(|error| {
            format!(
                "Не вдалося прочитати пресет '{}': {error}",
                source_path.display()
            )
        })?;
        let mut value: serde_json::Value = serde_json::from_str(&source)
            .map_err(|error| format!("Некоректний JSON пресета '{id}': {error}"))?;
        let object = value
            .as_object_mut()
            .ok_or_else(|| format!("Корінь JSON пресета '{id}' має бути об'єктом"))?;

        let sanitized = gains_db.map(|gain| {
            if gain.is_finite() {
                gain.clamp(-12.0, 12.0)
            } else {
                0.0
            }
        });
        let sanitized_preamp = if preamp_db.is_finite() {
            preamp_db.clamp(-12.0, 12.0)
        } else {
            0.0
        };
        object.insert("preamp_db".to_owned(), serde_json::json!(sanitized_preamp));
        object.insert(
            "gains_db".to_owned(),
            serde_json::Value::Array(
                sanitized
                    .iter()
                    .map(|gain| serde_json::json!(*gain))
                    .collect(),
            ),
        );
        let mut bands = serde_json::Map::new();
        for (frequency, gain) in BAND_FREQUENCIES.iter().zip(sanitized.iter()) {
            bands.insert(format!("{frequency:.0}Hz"), serde_json::json!(*gain));
        }
        object.insert("bands".to_owned(), serde_json::Value::Object(bands));

        std::fs::create_dir_all(&self.user_directory).map_err(|error| {
            format!(
                "Не вдалося створити теку '{}': {error}",
                self.user_directory.display()
            )
        })?;
        let temporary = self
            .user_directory
            .join(format!(".{id}.{}.tmp", std::process::id()));
        let encoded = serde_json::to_vec_pretty(&value)
            .map_err(|error| format!("Не вдалося сформувати JSON пресета '{id}': {error}"))?;
        std::fs::write(&temporary, encoded)
            .map_err(|error| format!("Не вдалося записати тимчасовий пресет '{id}': {error}"))?;
        if let Err(error) = std::fs::rename(&temporary, &user_path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(format!(
                "Не вдалося зберегти пресет '{}': {error}",
                user_path.display()
            ));
        }

        if let Some(preset) = self
            .presets
            .borrow_mut()
            .iter_mut()
            .find(|preset| preset.id == id)
        {
            preset.gains_db = sanitized;
            preset.preamp_db = sanitized_preamp;
        }
        Ok(())
    }
}

fn is_valid_preset_id(id: &str) -> bool {
    !id.is_empty()
        && id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

fn extract_preset_gains(value: &serde_json::Value) -> Option<[f32; 10]> {
    const GAIN_KEYS: &[&str] = &[
        "gains_db",
        "gains",
        "band_gains",
        "equalizer_gains",
        "values",
        "levels",
        "slider_values",
        "bands",
        "equalizer",
        "equalizer_settings",
        "eq",
        "eq_settings",
        "graphic_eq",
        "filters",
        "frequencies",
        "frequency_response",
    ];

    if let Some(array) = value.as_array() {
        if array.len() == 10 {
            let numbers: Option<Vec<f32>> = array.iter().map(json_number).collect();
            if let Some(numbers) = numbers {
                return Some(std::array::from_fn(|index| {
                    numbers[index].clamp(-12.0, 12.0)
                }));
            }
        }
        if let Some(gains) = gains_from_frequency_entries(array) {
            return Some(gains);
        }
    }

    if let Some(object) = value.as_object() {
        for key in GAIN_KEYS {
            if let Some(child) = object.get(*key) {
                if let Some(gains) = extract_preset_gains(child) {
                    return Some(gains);
                }
            }
        }
        if let Some(gains) = gains_from_frequency_object(object) {
            return Some(gains);
        }
        for child in object.values() {
            if let Some(gains) = extract_preset_gains(child) {
                return Some(gains);
            }
        }
    }
    None
}

fn json_number(value: &serde_json::Value) -> Option<f32> {
    value
        .as_f64()
        .map(|number| number as f32)
        .or_else(|| {
            value
                .as_str()
                .and_then(|number| number.trim().parse::<f32>().ok())
        })
        .filter(|number| number.is_finite())
}

fn extract_preset_preamp(value: &serde_json::Value) -> f32 {
    value
        .get("preamp_db")
        .and_then(json_number)
        .unwrap_or(0.0)
        .clamp(-12.0, 12.0)
}

fn parse_frequency(value: &serde_json::Value) -> Option<f32> {
    if let Some(number) = json_number(value) {
        return Some(number);
    }
    let raw = value.as_str()?.trim().to_ascii_lowercase().replace(' ', "");
    let (number, multiplier) = if let Some(number) = raw.strip_suffix("khz") {
        (number, 1_000.0)
    } else if let Some(number) = raw.strip_suffix("k") {
        (number, 1_000.0)
    } else if let Some(number) = raw.strip_suffix("hz") {
        (number, 1.0)
    } else {
        return raw.parse::<f32>().ok();
    };
    number.parse::<f32>().ok().map(|number| number * multiplier)
}

fn band_index(frequency: f32) -> Option<usize> {
    BAND_FREQUENCIES
        .iter()
        .enumerate()
        .min_by(|(_, left), (_, right)| {
            (*left - frequency)
                .abs()
                .total_cmp(&(*right - frequency).abs())
        })
        .and_then(|(index, candidate)| {
            let tolerance = (*candidate * 0.03).max(1.0);
            ((*candidate - frequency).abs() <= tolerance).then_some(index)
        })
}

fn gains_from_frequency_object(
    object: &serde_json::Map<String, serde_json::Value>,
) -> Option<[f32; 10]> {
    let mut gains = [None; 10];
    for (key, value) in object {
        let frequency_value = serde_json::Value::String(key.clone());
        let Some(frequency) = parse_frequency(&frequency_value) else {
            continue;
        };
        let Some(index) = band_index(frequency) else {
            continue;
        };
        if let Some(gain) = json_number(value) {
            gains[index] = Some(gain.clamp(-12.0, 12.0));
        }
    }
    collect_complete_gains(gains)
}

fn collect_complete_gains(gains: [Option<f32>; 10]) -> Option<[f32; 10]> {
    let values: Option<Vec<f32>> = gains.into_iter().collect();
    let values = values?;
    Some(std::array::from_fn(|index| values[index]))
}

fn gains_from_frequency_entries(entries: &[serde_json::Value]) -> Option<[f32; 10]> {
    let mut gains = [None; 10];
    let mut found_any = false;
    for entry in entries {
        let (frequency, gain) = if let Some(pair) = entry.as_array() {
            if pair.len() != 2 {
                continue;
            }
            (parse_frequency(&pair[0]), json_number(&pair[1]))
        } else if let Some(object) = entry.as_object() {
            let frequency = ["frequency", "freq", "hz", "center_frequency"]
                .iter()
                .find_map(|key| object.get(*key).and_then(parse_frequency));
            let gain = ["gain", "gain_db", "db", "value", "level", "amount"]
                .iter()
                .find_map(|key| object.get(*key).and_then(json_number));
            (frequency, gain)
        } else {
            continue;
        };
        if let (Some(frequency), Some(gain)) = (frequency, gain) {
            if let Some(index) = band_index(frequency) {
                gains[index] = Some(gain.clamp(-12.0, 12.0));
                found_any = true;
            }
        }
    }
    if found_any {
        collect_complete_gains(gains)
    } else {
        None
    }
}

#[cfg(test)]
mod preset_tests {
    use super::{extract_preset_gains, extract_preset_preamp};

    #[test]
    fn parses_ten_band_array() {
        let value = serde_json::json!({"gains_db": [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]});
        let gains = extract_preset_gains(&value).expect("ten-band preset should parse");
        assert_eq!(gains, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0]);
    }

    #[test]
    fn parses_frequency_keyed_object() {
        let value = serde_json::json!({
            "32Hz": -5, "64Hz": -4, "125Hz": -3, "250Hz": -2, "500Hz": -1,
            "1kHz": 0, "2kHz": 1, "4kHz": 2, "8kHz": 3, "16kHz": 4
        });
        let gains = extract_preset_gains(&value).expect("frequency map should parse");
        assert_eq!(
            gains,
            [-5.0, -4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0]
        );
    }

    #[test]
    fn parses_band_objects() {
        let frequencies = [32, 64, 125, 250, 500, 1_000, 2_000, 4_000, 8_000, 16_000];
        let bands: Vec<_> = frequencies.iter().enumerate().map(|(index, frequency)| {
            serde_json::json!({"frequency": frequency, "gain_db": index as f32 - 5.0})
        }).collect();
        let value = serde_json::json!({"bands": bands});
        let gains = extract_preset_gains(&value).expect("band objects should parse");
        assert_eq!(
            gains,
            [-5.0, -4.0, -3.0, -2.0, -1.0, 0.0, 1.0, 2.0, 3.0, 4.0]
        );
    }

    #[test]
    fn reads_preamp_from_preset_and_defaults_missing_values_to_zero() {
        assert_eq!(
            extract_preset_preamp(&serde_json::json!({"preamp_db": -5.0})),
            -5.0
        );
        assert_eq!(extract_preset_preamp(&serde_json::json!({})), 0.0);
        assert_eq!(
            extract_preset_preamp(&serde_json::json!({"preamp_db": "invalid"})),
            0.0
        );
    }

    #[test]
    fn clamps_preset_preamp_to_supported_range() {
        assert_eq!(
            extract_preset_preamp(&serde_json::json!({"preamp_db": -30.0})),
            -12.0
        );
        assert_eq!(
            extract_preset_preamp(&serde_json::json!({"preamp_db": 30.0})),
            12.0
        );
    }

    #[test]
    fn clamps_values_to_supported_range() {
        let value = serde_json::json!({"gains": [-30, -10, -8, -6, -4, 0, 4, 6, 8, 30]});
        let gains = extract_preset_gains(&value).expect("gain array should parse");
        assert_eq!(
            gains,
            [-12.0, -10.0, -8.0, -6.0, -4.0, 0.0, 4.0, 6.0, 8.0, 12.0]
        );
    }
}

pub(crate) fn build_settings_page(
    presets: EqPresetStore,
    genre_settings: Rc<RefCell<EqGenreSettings>>,
    on_preset_edited: Rc<dyn Fn(String, [f32; 10], f32)>,
) -> PreferencesPage {
    let page = PreferencesPage::new();
    page.set_title("Еквалайзер");
    page.set_icon_name(Some("multimedia-equalizer-symbolic"));

    let preset_items = presets.presets();
    let mut preset_labels = vec!["Не призначено".to_owned()];
    preset_labels.extend(preset_items.iter().map(|preset| preset.name.clone()));
    let preset_label_refs: Vec<&str> = preset_labels.iter().map(String::as_str).collect();
    let preset_ids: Vec<String> = preset_items
        .iter()
        .map(|preset| preset.id.clone())
        .collect();

    let automation_group = PreferencesGroup::new();
    automation_group.set_title("Автоматичне перемикання");
    automation_group.set_description(Some(
        "Автоматично застосовувати профіль, призначений жанру поточної композиції.",
    ));
    let automation_row = ActionRow::new();
    automation_row.set_title("Вибирати пресет за жанром");
    automation_row.set_subtitle("Якщо жанр не має відповідності, поточний пресет не змінюється.");
    let automation_switch = gtk::Switch::new();
    automation_switch.set_valign(gtk::Align::Center);
    automation_switch.set_active(genre_settings.borrow().is_enabled());
    automation_row.add_suffix(&automation_switch);
    automation_row.set_activatable_widget(Some(&automation_switch));
    let settings_for_switch = Rc::clone(&genre_settings);
    automation_switch.connect_active_notify(move |switch| {
        if let Err(error) = settings_for_switch
            .borrow_mut()
            .set_enabled(switch.is_active())
        {
            eprintln!(
                "Quiet Player: не вдалося зберегти автоматичне перемикання еквалайзера: {error}"
            );
        }
    });
    automation_group.add(&automation_row);

    let mapping_group = PreferencesGroup::new();
    mapping_group.set_title("Відповідність жанрів і пресетів");
    mapping_group.set_description(Some(
        "Для кожного жанру можна вибрати будь-який пресет. «Не призначено» залишає поточне налаштування.",
    ));
    for (genre, _) in GENRE_CHOICES {
        let row = adw::ComboRow::new();
        row.set_use_markup(false);
        row.set_title(genre);
        row.set_subtitle("Пресет для цього жанру");
        let model = gtk::StringList::new(&preset_label_refs);
        row.set_model(Some(&model));
        let selected = genre_settings
            .borrow()
            .mapping_for(genre)
            .and_then(|id| preset_ids.iter().position(|candidate| candidate == &id))
            .map(|index| index as u32 + 1)
            .unwrap_or(0);
        row.set_selected(selected);
        let settings_for_mapping = Rc::clone(&genre_settings);
        let genre_for_mapping = (*genre).to_owned();
        let ids_for_mapping = preset_ids.clone();
        row.connect_selected_notify(move |row| {
            let selected = row.selected() as usize;
            let preset_id = selected
                .checked_sub(1)
                .and_then(|index| ids_for_mapping.get(index))
                .cloned();
            if let Err(error) = settings_for_mapping
                .borrow_mut()
                .set_mapping(&genre_for_mapping, preset_id)
            {
                eprintln!(
                    "Quiet Player: не вдалося зберегти відповідність жанру '{}': {error}",
                    genre_for_mapping
                );
            }
        });
        mapping_group.add(&row);
    }
    page.add(&automation_group);
    page.add(&mapping_group);

    let presets_group = PreferencesGroup::new();
    presets_group.set_title("Пресети");
    presets_group.set_description(Some(
        "Зміни зберігаються в особистих копіях пресетів і не змінюють заводські файли програми.",
    ));

    for preset in preset_items.iter().cloned() {
        let expander = ExpanderRow::new();
        expander.set_use_markup(false);
        expander.set_title(&preset.name);

        let editor_row = ActionRow::new();
        editor_row.set_title(" ");
        editor_row.set_size_request(-1, 226);
        editor_row.add_css_class("quiet-player-equalizer-preset-editor-row");

        let bands = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        bands.set_hexpand(true);
        bands.set_homogeneous(true);
        bands.add_css_class("quiet-player-equalizer-bands");

        let scales: Rc<RefCell<Vec<gtk::Scale>>> = Rc::new(RefCell::new(Vec::with_capacity(10)));
        let latest_gains = Rc::new(RefCell::new(preset.gains_db));
        let latest_preamp = Rc::new(Cell::new(preset.preamp_db));
        let save_pending = Rc::new(Cell::new(false));

        let pending_for_save = Rc::clone(&save_pending);
        let gains_for_save = Rc::clone(&latest_gains);
        let preamp_for_save = Rc::clone(&latest_preamp);
        let store_for_save = presets.clone();
        let preset_id_for_save = preset.id.clone();
        let edited_for_save = Rc::clone(&on_preset_edited);
        let schedule_save: Rc<dyn Fn()> = Rc::new(move || {
            if !pending_for_save.replace(true) {
                let pending = Rc::clone(&pending_for_save);
                let gains = Rc::clone(&gains_for_save);
                let preamp = Rc::clone(&preamp_for_save);
                let store = store_for_save.clone();
                let id = preset_id_for_save.clone();
                let edited = Rc::clone(&edited_for_save);
                glib::timeout_add_local(Duration::from_millis(300), move || {
                    pending.set(false);
                    let gains_db = *gains.borrow();
                    let preamp_db = preamp.get();
                    match store.save_preset_values(&id, gains_db, preamp_db) {
                        Ok(()) => edited(id.clone(), gains_db, preamp_db),
                        Err(error) => {
                            eprintln!("Quiet Player: не вдалося зберегти пресет '{id}': {error}")
                        }
                    }
                    glib::ControlFlow::Break
                });
            }
        });

        let preamp_column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        preamp_column.add_css_class("quiet-player-equalizer-column");
        preamp_column.add_css_class("quiet-player-equalizer-preset-column");
        preamp_column.add_css_class("quiet-player-equalizer-preamp-column");
        preamp_column.set_hexpand(true);
        preamp_column.set_vexpand(true);
        preamp_column.set_halign(gtk::Align::Center);

        let preamp_value_label = gtk::Label::new(None);
        preamp_value_label.set_width_chars(5);
        preamp_value_label.add_css_class("quiet-player-equalizer-value");

        let preamp_scale = gtk::Scale::with_range(gtk::Orientation::Vertical, -12.0, 12.0, 0.5);
        preamp_scale.set_inverted(true);
        preamp_scale.set_draw_value(false);
        preamp_scale.set_digits(1);
        preamp_scale.set_increments(0.5, 0.5);
        preamp_scale.set_size_request(-1, 180);
        preamp_scale.set_vexpand(true);
        preamp_scale.set_valign(gtk::Align::Fill);
        preamp_scale.set_value(f64::from(preset.preamp_db));
        preamp_value_label.set_text(&format!("{:+.1}", preamp_scale.value()));

        let preamp_label_for_change = preamp_value_label.clone();
        let latest_preamp_for_change = Rc::clone(&latest_preamp);
        let schedule_preamp_save = Rc::clone(&schedule_save);
        preamp_scale.connect_value_changed(move |scale| {
            let value = scale.value() as f32;
            preamp_label_for_change.set_text(&format!("{value:+.1}"));
            latest_preamp_for_change.set(value);
            schedule_preamp_save();
        });

        let preamp_name_label = gtk::Label::new(Some("Preamp"));
        preamp_name_label.add_css_class("quiet-player-equalizer-frequency");
        crate::tooltips::set_tooltip_text(&preamp_name_label, Some("Попереднє підсилення"));

        preamp_column.append(&preamp_value_label);
        preamp_column.append(&preamp_scale);
        preamp_column.append(&preamp_name_label);
        bands.append(&preamp_column);

        for (index, frequency) in BAND_FREQUENCIES.iter().copied().enumerate() {
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            column.set_hexpand(true);
            column.set_vexpand(true);
            column.set_halign(gtk::Align::Center);
            column.add_css_class("quiet-player-equalizer-column");
            column.add_css_class("quiet-player-equalizer-preset-column");

            let value_label = gtk::Label::new(None);
            value_label.set_width_chars(5);
            value_label.add_css_class("quiet-player-equalizer-value");

            let scale = gtk::Scale::with_range(gtk::Orientation::Vertical, -12.0, 12.0, 0.5);
            scale.set_inverted(true);
            scale.set_draw_value(false);
            scale.set_digits(1);
            scale.set_increments(0.5, 0.5);
            scale.set_size_request(-1, 180);
            scale.set_vexpand(true);
            scale.set_valign(gtk::Align::Fill);
            scale.set_value(f64::from(preset.gains_db[index].clamp(-12.0, 12.0)));
            value_label.set_text(&format!("{:+.1}", scale.value()));

            let frequency_label = gtk::Label::new(Some(&format_frequency(frequency)));
            frequency_label.add_css_class("quiet-player-equalizer-frequency");
            crate::tooltips::set_tooltip_text(
                &frequency_label,
                Some(&format!("{frequency:.0} Гц")),
            );

            let value_label_for_change = value_label.clone();
            let scales_for_change = Rc::clone(&scales);
            let latest_for_change = Rc::clone(&latest_gains);
            let schedule_for_change = Rc::clone(&schedule_save);
            scale.connect_value_changed(move |scale| {
                value_label_for_change.set_text(&format!("{:+.1}", scale.value()));
                let gains = {
                    let current_scales = scales_for_change.borrow();
                    std::array::from_fn(|band| {
                        current_scales
                            .get(band)
                            .map(|item| item.value() as f32)
                            .unwrap_or(0.0)
                    })
                };
                *latest_for_change.borrow_mut() = gains;
                schedule_for_change();
            });

            scales.borrow_mut().push(scale.clone());
            column.append(&value_label);
            column.append(&scale);
            column.append(&frequency_label);
            bands.append(&column);
        }

        editor_row.add_suffix(&bands);
        expander.add_row(&editor_row);
        presets_group.add(&expander);
    }

    page.add(&presets_group);
    page
}

#[derive(Clone)]
pub struct EqualizerWindow {
    window: adw::Window,
    scales: Rc<RefCell<Vec<gtk::Scale>>>,
    value_labels: Rc<RefCell<Vec<gtk::Label>>>,
    applying_preset: Rc<Cell<bool>>,
    preamp_scale: gtk::Scale,
    preamp_value_label: gtk::Label,
    preset_dropdown: gtk::DropDown,
    preset_ids: Vec<String>,
    enabled_switch: gtk::Switch,
}

impl EqualizerWindow {
    pub fn new(
        parent: &adw::ApplicationWindow,
        enabled: bool,
        gains_db: [f32; 10],
        preamp_db: f32,
        on_enabled_changed: Rc<dyn Fn(bool)>,
        on_gains_changed: Rc<dyn Fn([f32; 10])>,
        on_preamp_changed: Rc<dyn Fn(f32)>,
        presets: EqPresetStore,
        on_preset_selected: Rc<dyn Fn(Option<String>)>,
    ) -> Self {
        let window = adw::Window::new();
        if let Some(application) = parent.application() {
            window.set_application(Some(&application));
        }
        window.add_css_class("quiet-player-equalizer-window");
        window.set_title(Some("Еквалайзер"));
        window.set_modal(false);
        window.set_default_size(600, -1);
        window.set_resizable(false);

        let style_manager = adw::StyleManager::default();
        if style_manager.is_dark() {
            window.add_css_class("dark");
        } else {
            window.add_css_class("light");
        }
        let weak_window = window.downgrade();
        style_manager.connect_notify_local(Some("dark"), move |manager, _| {
            if let Some(window) = weak_window.upgrade() {
                if manager.is_dark() {
                    window.remove_css_class("light");
                    window.add_css_class("dark");
                } else {
                    window.remove_css_class("dark");
                    window.add_css_class("light");
                }
            }
        });

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.add_css_class("quiet-player-equalizer");
        root.set_hexpand(true);
        root.set_spacing(14);
        root.set_margin_bottom(18);

        // Preset selector lives in the BottomBar.
        let preset_items = presets.presets();
        let preset_ids: Vec<String> = preset_items
            .iter()
            .map(|preset| preset.id.clone())
            .collect();
        let mut preset_labels = vec!["Власний".to_owned()];
        preset_labels.extend(preset_items.iter().map(|preset| preset.name.clone()));
        let preset_label_refs: Vec<&str> = preset_labels.iter().map(String::as_str).collect();
        let preset_dropdown = gtk::DropDown::from_strings(&preset_label_refs);
        preset_dropdown.add_css_class("quiet-player-equalizer-preset-dropdown");
        preset_dropdown.set_tooltip_text(Some("Завантажити пресет еквалайзера"));
        preset_dropdown.set_margin_top(6);
        preset_dropdown.set_margin_bottom(2);
        preset_dropdown.set_valign(gtk::Align::Center);
        let initial_preset =
            preset_items
                .iter()
                .position(|preset| {
                    preset.gains_db.iter().zip(gains_db.iter()).all(
                        |(preset_gain, current_gain)| (*preset_gain - *current_gain).abs() <= 0.26,
                    ) && (preset.preamp_db - preamp_db).abs() <= 0.26
                })
                .map(|index| index as u32 + 1)
                .unwrap_or(0);
        preset_dropdown.set_selected(initial_preset);

        let applying_preset = Rc::new(Cell::new(false));
        let value_labels: Rc<RefCell<Vec<gtk::Label>>> =
            Rc::new(RefCell::new(Vec::with_capacity(10)));

        // TopBar: enabled switch on the left, page tabs in the centre, reset on the right.
        let top_bar = gtk::CenterBox::new();
        top_bar.add_css_class("quiet-player-equalizer-top-bar");
        top_bar.add_css_class("quiet-player-window-tab-bar");
        crate::window_bars::configure_top_bar(&top_bar);

        let enabled_switch = gtk::Switch::new();
        enabled_switch.set_valign(gtk::Align::Center);
        enabled_switch.set_margin_start(crate::window_bars::BAR_SIDE_INSET);
        enabled_switch.set_active(enabled);
        top_bar.set_start_widget(Some(&enabled_switch));
        enabled_switch.connect_active_notify(move |switch| {
            on_enabled_changed(switch.is_active());
        });

        let reset_button = gtk::Button::from_icon_name("reset-settings-symbolic");
        reset_button.set_tooltip_text(Some("Скинути налаштування еквалайзера"));
        reset_button.set_valign(gtk::Align::Center);
        reset_button.set_margin_end(crate::window_bars::BAR_SIDE_INSET);
        reset_button.add_css_class("flat");
        reset_button.add_css_class("quiet-player-equalizer-reset");
        top_bar.set_end_widget(Some(&reset_button));

        // Keep the TopBar and its full-width separator in one zero-spacing section.
        let top_section = gtk::Box::new(gtk::Orientation::Vertical, 0);
        top_section.set_hexpand(true);
        top_section.append(&top_bar);

        let top_separator = gtk::Separator::new(gtk::Orientation::Horizontal);
        top_separator.set_hexpand(true);
        top_section.append(&top_separator);
        root.append(&top_section);

        // CenterBar: a stack keeps the EQ controls and the Effects page separate.
        let center_bar = gtk::Box::new(gtk::Orientation::Vertical, 0);
        center_bar.add_css_class("quiet-player-equalizer-center-bar");
        center_bar.set_hexpand(true);
        center_bar.set_margin_start(crate::window_bars::BAR_SIDE_INSET);
        center_bar.set_margin_end(crate::window_bars::BAR_SIDE_INSET);

        let center_stack = gtk::Stack::new();
        center_stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        center_stack.set_transition_duration(140);
        center_stack.set_hexpand(true);

        let equalizer_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        equalizer_page.set_hexpand(true);

        let bands = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        bands.add_css_class("quiet-player-equalizer-bands");
        bands.set_hexpand(true);
        bands.set_homogeneous(true);

        let scales: Rc<RefCell<Vec<gtk::Scale>>> = Rc::new(RefCell::new(Vec::with_capacity(10)));

        let preamp_column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        preamp_column.add_css_class("quiet-player-equalizer-column");
        preamp_column.add_css_class("quiet-player-equalizer-preamp-column");
        preamp_column.set_hexpand(true);
        preamp_column.set_halign(gtk::Align::Center);

        let preamp_value_label = gtk::Label::new(None);
        preamp_value_label.set_width_chars(5);
        preamp_value_label.add_css_class("quiet-player-equalizer-value");

        let preamp_scale = gtk::Scale::with_range(gtk::Orientation::Vertical, -12.0, 12.0, 0.5);
        preamp_scale.set_inverted(true);
        preamp_scale.set_draw_value(false);
        preamp_scale.set_digits(1);
        preamp_scale.set_increments(0.5, 0.5);
        preamp_scale.set_size_request(-1, 180);
        preamp_scale.set_valign(gtk::Align::Fill);
        preamp_scale.set_value(f64::from(preamp_db.clamp(-12.0, 12.0)));
        preamp_value_label.set_text(&format!("{:+.1}", preamp_scale.value()));

        let preamp_value_label_for_change = preamp_value_label.clone();
        let applying_for_preamp_change = Rc::clone(&applying_preset);
        let dropdown_for_preamp_change = preset_dropdown.clone();
        let on_preamp_changed_for_scale = Rc::clone(&on_preamp_changed);
        preamp_scale.connect_value_changed(move |scale| {
            let value = scale.value() as f32;
            preamp_value_label_for_change.set_text(&format!("{value:+.1}"));
            if !applying_for_preamp_change.get() {
                dropdown_for_preamp_change.set_selected(0);
                on_preamp_changed_for_scale(value);
            }
        });

        let preamp_name_label = gtk::Label::new(Some("Preamp"));
        preamp_name_label.add_css_class("quiet-player-equalizer-frequency");
        crate::tooltips::set_tooltip_text(&preamp_name_label, Some("Попереднє підсилення"));

        preamp_column.append(&preamp_value_label);
        preamp_column.append(&preamp_scale);
        preamp_column.append(&preamp_name_label);
        bands.append(&preamp_column);

        for (index, frequency) in BAND_FREQUENCIES.iter().copied().enumerate() {
            let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
            column.add_css_class("quiet-player-equalizer-column");
            column.set_hexpand(true);
            column.set_halign(gtk::Align::Center);

            let value_label = gtk::Label::new(None);
            value_label.set_width_chars(5);
            value_label.add_css_class("quiet-player-equalizer-value");

            let scale = gtk::Scale::with_range(gtk::Orientation::Vertical, -12.0, 12.0, 0.5);
            scale.set_inverted(true);
            scale.set_draw_value(false);
            scale.set_digits(1);
            scale.set_increments(0.5, 0.5);
            scale.set_size_request(-1, 180);
            scale.set_valign(gtk::Align::Fill);
            scale.set_value(f64::from(gains_db[index].clamp(-12.0, 12.0)));
            value_label.set_text(&format!("{:+.1}", scale.value()));

            value_labels.borrow_mut().push(value_label.clone());
            let value_label_for_change = value_label.clone();
            let scales_for_change = Rc::clone(&scales);
            let applying_for_change = Rc::clone(&applying_preset);
            let dropdown_for_change = preset_dropdown.clone();
            let on_gains_changed = Rc::clone(&on_gains_changed);
            scales.borrow_mut().push(scale.clone());
            scale.connect_value_changed(move |scale| {
                value_label_for_change.set_text(&format!("{:+.1}", scale.value()));
                let values = {
                    let current_scales = scales_for_change.borrow();
                    std::array::from_fn(|band| {
                        current_scales
                            .get(band)
                            .map(|item| item.value() as f32)
                            .unwrap_or(0.0)
                    })
                };
                if !applying_for_change.get() {
                    dropdown_for_change.set_selected(0);
                    on_gains_changed(values);
                }
            });

            let frequency_label = gtk::Label::new(Some(&format_frequency(frequency)));
            frequency_label.add_css_class("quiet-player-equalizer-frequency");
            crate::tooltips::set_tooltip_text(
                &frequency_label,
                Some(&format!("{frequency:.0} Гц")),
            );

            column.append(&value_label);
            column.append(&scale);
            column.append(&frequency_label);
            bands.append(&column);
        }
        equalizer_page.append(&bands);
        center_stack.add_titled(&equalizer_page, Some("equalizer"), "Еквалайзер");

        let effects_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        effects_page.set_size_request(-1, 220);
        effects_page.set_hexpand(true);
        let effects_placeholder = gtk::Label::new(Some("Поки що немає ефектів."));
        effects_placeholder.set_halign(gtk::Align::Center);
        effects_placeholder.set_valign(gtk::Align::Center);
        effects_placeholder.set_vexpand(true);
        effects_page.append(&effects_placeholder);
        center_stack.add_titled(&effects_page, Some("effects"), "Ефекти");
        center_bar.append(&center_stack);
        root.append(&center_bar);

        // Native tabs match TrackInfo and stay synchronized with the Stack.
        let switcher = gtk::StackSwitcher::new();
        switcher.set_stack(Some(&center_stack));
        switcher.add_css_class("quiet-player-window-tab-switcher");
        crate::window_bars::configure_stack_switcher(&switcher);
        top_bar.set_center_widget(Some(&switcher));
        center_stack.set_visible_child_name("equalizer");

        // Dragging and double-click maximize are available on empty TopBar space;
        // switches, reset, and tab buttons keep their normal interactions.
        crate::track_info::install_window_top_bar_interactions(&window, &top_bar);

        let bottom_separator = gtk::Separator::new(gtk::Orientation::Horizontal);
        bottom_separator.set_hexpand(true);
        root.append(&bottom_separator);

        // BottomBar: keep the preset DropDown exactly centred.
        let bottom_bar = gtk::CenterBox::new();
        bottom_bar.add_css_class("quiet-player-equalizer-bottom-bar");
        crate::window_bars::configure_bottom_bar(&bottom_bar);
        bottom_bar.set_center_widget(Some(&preset_dropdown));
        root.append(&bottom_bar);

        let presets_for_selection = presets.clone();
        let scales_for_selection = Rc::clone(&scales);
        let labels_for_selection = Rc::clone(&value_labels);
        let applying_for_selection = Rc::clone(&applying_preset);
        let switch_for_selection = enabled_switch.clone();
        let gains_callback_for_selection = Rc::clone(&on_gains_changed);
        let preamp_scale_for_selection = preamp_scale.clone();
        let preamp_label_for_selection = preamp_value_label.clone();
        let preamp_callback_for_selection = Rc::clone(&on_preamp_changed);
        let preset_selected_callback = Rc::clone(&on_preset_selected);
        preset_dropdown.connect_selected_notify(move |dropdown| {
            if applying_for_selection.get() {
                return;
            }
            let selected = dropdown.selected() as usize;
            if selected == 0 {
                preset_selected_callback(None);
                return;
            }
            let Some(preset) = presets_for_selection.get_by_index(selected - 1) else {
                return;
            };
            preset_selected_callback(Some(preset.id.clone()));

            applying_for_selection.set(true);
            let current_scales = scales_for_selection.borrow().clone();
            let current_labels = labels_for_selection.borrow().clone();
            for (index, gain) in preset.gains_db.iter().copied().enumerate() {
                if let Some(scale) = current_scales.get(index) {
                    scale.set_value(f64::from(gain));
                }
                if let Some(label) = current_labels.get(index) {
                    label.set_text(&format!("{gain:+.1}"));
                }
            }
            preamp_scale_for_selection.set_value(f64::from(preset.preamp_db));
            preamp_label_for_selection.set_text(&format!("{:+.1}", preset.preamp_db));
            applying_for_selection.set(false);
            gains_callback_for_selection(preset.gains_db);
            preamp_callback_for_selection(preset.preamp_db);
            switch_for_selection.set_active(true);
        });

        let scales_for_reset = Rc::clone(&scales);
        let preamp_scale_for_reset = preamp_scale.clone();
        let dropdown_for_reset = preset_dropdown.clone();
        reset_button.connect_clicked(move |_| {
            dropdown_for_reset.set_selected(0);
            preamp_scale_for_reset.set_value(0.0);
            let current_scales = scales_for_reset.borrow().clone();
            for scale in current_scales {
                scale.set_value(0.0);
            }
        });

        window.set_content(Some(&root));
        window.connect_close_request(|window| {
            window.set_visible(false);
            glib::Propagation::Stop
        });

        Self {
            window,
            scales,
            value_labels,
            applying_preset,
            preamp_scale,
            preamp_value_label,
            preset_dropdown,
            preset_ids,
            enabled_switch,
        }
    }

    pub fn set_gains_db(&self, gains_db: [f32; 10]) {
        self.applying_preset.set(true);
        let scales = self.scales.borrow().clone();
        let labels = self.value_labels.borrow().clone();
        for (index, gain) in gains_db.iter().copied().enumerate() {
            if let Some(scale) = scales.get(index) {
                scale.set_value(f64::from(gain.clamp(-12.0, 12.0)));
            }
            if let Some(label) = labels.get(index) {
                label.set_text(&format!("{:+.1}", gain));
            }
        }
        self.applying_preset.set(false);
    }

    pub fn set_preamp_db(&self, preamp_db: f32) {
        self.applying_preset.set(true);
        let value = preamp_db.clamp(-12.0, 12.0);
        self.preamp_scale.set_value(f64::from(value));
        self.preamp_value_label.set_text(&format!("{value:+.1}"));
        self.applying_preset.set(false);
    }

    /// Update both the live curve and the Toolbar preset selector.
    pub(crate) fn apply_preset(&self, preset_id: &str, gains_db: [f32; 10], preamp_db: f32) {
        self.applying_preset.set(true);
        let scales = self.scales.borrow().clone();
        let labels = self.value_labels.borrow().clone();
        for (index, gain) in gains_db.iter().copied().enumerate() {
            if let Some(scale) = scales.get(index) {
                scale.set_value(f64::from(gain.clamp(-12.0, 12.0)));
            }
            if let Some(label) = labels.get(index) {
                label.set_text(&format!("{gain:+.1}"));
            }
        }
        let preamp = preamp_db.clamp(-12.0, 12.0);
        self.preamp_scale.set_value(f64::from(preamp));
        self.preamp_value_label.set_text(&format!("{preamp:+.1}"));
        if let Some(index) = self
            .preset_ids
            .iter()
            .position(|candidate| candidate == preset_id)
        {
            self.preset_dropdown.set_selected(index as u32 + 1);
        } else {
            self.preset_dropdown.set_selected(0);
        }
        self.enabled_switch.set_active(true);
        self.applying_preset.set(false);
    }

    pub fn present(&self) {
        self.window.present();
    }

    pub fn destroy(&self) {
        self.window.destroy();
    }
}

fn format_frequency(frequency: f32) -> String {
    if frequency >= 1_000.0 {
        format!("{}k", (frequency / 1_000.0).round() as u32)
    } else {
        format!("{frequency:.0}")
    }
}
