use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use adw::glib;
use adw::gtk;
use adw::prelude::*;

use crate::playback::equalizer::BAND_FREQUENCIES;

#[derive(Clone)]
struct EqPreset {
    name: String,
    gains_db: [f32; 10],
}

fn load_presets() -> Vec<EqPreset> {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("data/eq_presets");
    let Ok(entries) = std::fs::read_dir(&directory) else {
        eprintln!(
            "Quiet Player: не вдалося прочитати теку пресетів: {}",
            directory.display()
        );
        return Vec::new();
    };

    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case("json"))
        })
        .collect();
    paths.sort();

    let mut presets = Vec::new();
    for path in paths {
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("unknown.json");
        let parsed = std::fs::read_to_string(&path)
            .ok()
            .and_then(|source| serde_json::from_str::<serde_json::Value>(&source).ok());
        let Some(value) = parsed else {
            eprintln!("Quiet Player: пресет '{filename}' пропущено: помилка читання або JSON");
            continue;
        };
        let Some(gains_db) = extract_preset_gains(&value) else {
            eprintln!("Quiet Player: пресет '{filename}' пропущено: не знайдено 10 значень смуг еквалайзера");
            continue;
        };
        let name = ["name", "title", "preset", "label"]
            .iter()
            .find_map(|key| value.get(*key).and_then(serde_json::Value::as_str))
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(str::to_owned)
            })
            .unwrap_or_else(|| "Пресет".to_owned());
        presets.push(EqPreset { name, gains_db });
    }
    presets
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
    use super::extract_preset_gains;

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
    fn clamps_values_to_supported_range() {
        let value = serde_json::json!({"gains": [-30, -10, -8, -6, -4, 0, 4, 6, 8, 30]});
        let gains = extract_preset_gains(&value).expect("gain array should parse");
        assert_eq!(
            gains,
            [-12.0, -10.0, -8.0, -6.0, -4.0, 0.0, 4.0, 6.0, 8.0, 12.0]
        );
    }
}

#[derive(Clone)]
pub struct EqualizerWindow {
    window: adw::Window,
}

impl EqualizerWindow {
    pub fn new(
        parent: &adw::ApplicationWindow,
        enabled: bool,
        gains_db: [f32; 10],
        on_enabled_changed: Rc<dyn Fn(bool)>,
        on_gains_changed: Rc<dyn Fn([f32; 10])>,
    ) -> Self {
        let window = adw::Window::new();
        if let Some(application) = parent.application() {
            window.set_application(Some(&application));
        }
        window.add_css_class("quiet-player-equalizer-window");
        window.set_title(Some("Еквалайзер"));
        window.set_modal(false);
        window.set_default_size(600, 400);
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

        let root = gtk::Box::new(gtk::Orientation::Vertical, 14);
        root.set_margin_start(20);
        root.set_margin_end(20);
        root.set_margin_top(18);
        root.set_margin_bottom(18);
        root.add_css_class("quiet-player-equalizer");

        let header = gtk::CenterBox::new();
        header.set_hexpand(true);

        // quiet-player-equalizer-presets-dropdown
        let presets = Rc::new(load_presets());
        let mut preset_labels = vec!["Власний".to_owned()];
        preset_labels.extend(presets.iter().map(|preset| preset.name.clone()));
        let preset_label_refs: Vec<&str> = preset_labels.iter().map(String::as_str).collect();
        let preset_dropdown = gtk::DropDown::from_strings(&preset_label_refs);
        preset_dropdown.add_css_class("quiet-player-equalizer-preset-dropdown");
        preset_dropdown.set_tooltip_text(Some("Завантажити пресет еквалайзера"));
        let initial_preset =
            presets
                .iter()
                .position(|preset| {
                    preset.gains_db.iter().zip(gains_db.iter()).all(
                        |(preset_gain, current_gain)| (*preset_gain - *current_gain).abs() <= 0.26,
                    )
                })
                .map(|index| index as u32 + 1)
                .unwrap_or(0);
        preset_dropdown.set_selected(initial_preset);
        header.set_center_widget(Some(&preset_dropdown));
        let applying_preset = Rc::new(Cell::new(false));
        let value_labels: Rc<RefCell<Vec<gtk::Label>>> =
            Rc::new(RefCell::new(Vec::with_capacity(10)));

        let enabled_switch = gtk::Switch::new();
        enabled_switch.set_valign(gtk::Align::Center);
        enabled_switch.set_active(enabled);
        header.set_start_widget(Some(&enabled_switch));
        enabled_switch.connect_active_notify(move |switch| {
            on_enabled_changed(switch.is_active());
        });

        let reset_button = gtk::Button::from_icon_name("reset-settings-symbolic");
        reset_button.set_tooltip_text(Some("Скинути налаштування еквалайзера"));
        reset_button.set_valign(gtk::Align::Center);
        reset_button.add_css_class("flat");
        reset_button.add_css_class("quiet-player-equalizer-reset");
        header.set_end_widget(Some(&reset_button));
        root.append(&header);

        let separator = gtk::Separator::new(gtk::Orientation::Horizontal);
        root.append(&separator);

        let bands = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        bands.set_hexpand(true);
        bands.set_vexpand(true);
        bands.set_homogeneous(true);

        let scales: Rc<RefCell<Vec<gtk::Scale>>> = Rc::new(RefCell::new(Vec::with_capacity(10)));
        for (index, frequency) in BAND_FREQUENCIES.iter().copied().enumerate() {
            let column = gtk::Box::new(gtk::Orientation::Vertical, 7);
            column.set_hexpand(true);
            column.set_vexpand(true);
            column.set_halign(gtk::Align::Center);

            let value_label = gtk::Label::new(None);
            value_label.set_width_chars(5);
            value_label.add_css_class("quiet-player-equalizer-value");

            let scale = gtk::Scale::with_range(gtk::Orientation::Vertical, -12.0, 12.0, 0.5);
            scale.set_inverted(true);
            scale.set_draw_value(false);
            scale.set_digits(1);
            scale.set_increments(0.5, 3.0);
            scale.set_size_request(38, 190);
            scale.set_vexpand(true);
            scale.set_valign(gtk::Align::Fill);
            scale.set_value(f64::from(gains_db[index].clamp(-12.0, 12.0)));
            scale.add_css_class("quiet-player-equalizer-scale");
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
        root.append(&bands);

        let presets_for_selection = Rc::clone(&presets);
        let scales_for_selection = Rc::clone(&scales);
        let labels_for_selection = Rc::clone(&value_labels);
        let applying_for_selection = Rc::clone(&applying_preset);
        let switch_for_selection = enabled_switch.clone();
        let gains_callback_for_selection = Rc::clone(&on_gains_changed);
        preset_dropdown.connect_selected_notify(move |dropdown| {
            let selected = dropdown.selected() as usize;
            if selected == 0 {
                return;
            }
            let Some(preset) = presets_for_selection.get(selected - 1) else {
                return;
            };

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
            applying_for_selection.set(false);
            gains_callback_for_selection(preset.gains_db);
            switch_for_selection.set_active(true);
        });

        let range_hint = gtk::Label::new(Some(
            "−12 dB                         0 dB                         +12 dB",
        ));
        range_hint.set_xalign(0.5);
        range_hint.add_css_class("quiet-player-equalizer-range-hint");
        root.append(&range_hint);

        let scales_for_reset = Rc::clone(&scales);
        let dropdown_for_reset = preset_dropdown.clone();
        reset_button.connect_clicked(move |_| {
            dropdown_for_reset.set_selected(0);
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

        Self { window }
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
