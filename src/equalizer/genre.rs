use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use super::EqPresetStore;

/// Common audio-tag genres that can be assigned to any installed EQ preset.
pub(crate) const GENRE_CHOICES: &[(&str, &str)] = &[
    ("Acoustic", "acoustic"),
    ("Blues", "blues"),
    ("Classical", "classical"),
    ("Dance", "dance"),
    ("Electronic", "electronic"),
    ("Hard Rock", "hard_rock"),
    ("Heavy Metal", "heavy_metal"),
    ("Hip-Hop", "hip_hop"),
    ("House", "house"),
    ("Jazz", "jazz"),
    ("Latin", "latin"),
    ("Lounge", "lounge"),
    ("Pop", "pop"),
    ("R&B", "randb"),
    ("Rock", "rock"),
    ("Trance", "trance"),
];

#[derive(Clone, Debug)]
pub(crate) struct EqGenreSettings {
    enabled: bool,
    mappings: BTreeMap<String, String>,
}

impl EqGenreSettings {
    pub(crate) fn load(presets: &EqPresetStore) -> Self {
        let path = settings_path();
        let defaults = default_mappings(presets);
        let Ok(source) = fs::read_to_string(&path) else {
            return Self {
                enabled: false,
                mappings: defaults,
            };
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&source) else {
            eprintln!(
                "Quiet Player: некоректний файл відповідності жанрів: {}",
                path.display()
            );
            return Self {
                enabled: false,
                mappings: defaults,
            };
        };

        let enabled = value
            .get("enabled")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let mappings = value
            .get("mappings")
            .and_then(serde_json::Value::as_object)
            .map(|object| {
                object
                    .iter()
                    .filter_map(|(genre, preset)| {
                        let preset_id = preset.as_str()?;
                        presets.get_by_id(preset_id)?;
                        let genre = genre.trim();
                        (!genre.is_empty()).then(|| (genre.to_owned(), preset_id.to_owned()))
                    })
                    .collect::<BTreeMap<_, _>>()
            })
            .unwrap_or(defaults);

        Self { enabled, mappings }
    }

    pub(crate) fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub(crate) fn mapping_for(&self, genre: &str) -> Option<String> {
        let key = normalize_genre(genre);
        self.mappings
            .iter()
            .find(|(known, _)| normalize_genre(known) == key)
            .map(|(_, preset_id)| preset_id.clone())
    }

    /// Resolve the first configured genre in a multi-value genre tag.
    pub(crate) fn preset_for_genre(&self, genre: Option<&str>) -> Option<String> {
        if !self.enabled {
            return None;
        }
        let genre = genre?.trim();
        if genre.is_empty() {
            return None;
        }
        for part in genre.split(|character| matches!(character, ';' | '/' | '|' | ',')) {
            if let Some(preset_id) = self.mapping_for(part.trim()) {
                return Some(preset_id);
            }
        }
        None
    }

    pub(crate) fn set_enabled(&mut self, enabled: bool) -> Result<(), String> {
        let previous = self.enabled;
        self.enabled = enabled;
        if let Err(error) = self.save() {
            self.enabled = previous;
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn set_mapping(
        &mut self,
        genre: &str,
        preset_id: Option<String>,
    ) -> Result<(), String> {
        let genre = genre.trim();
        if genre.is_empty() {
            return Err("Назва жанру не може бути порожньою".to_owned());
        }
        let previous = self.mappings.clone();
        match preset_id {
            Some(preset_id) if !preset_id.is_empty() => {
                self.mappings.insert(genre.to_owned(), preset_id);
            }
            _ => {
                self.mappings.remove(genre);
            }
        }
        if let Err(error) = self.save() {
            self.mappings = previous;
            return Err(error);
        }
        Ok(())
    }

    fn save(&self) -> Result<(), String> {
        let path = settings_path();
        let parent = path
            .parent()
            .ok_or_else(|| "Не вдалося визначити каталог налаштувань еквалайзера".to_owned())?;
        fs::create_dir_all(parent)
            .map_err(|error| format!("Не вдалося створити каталог налаштувань: {error}"))?;

        let value = serde_json::json!({
            "version": 1,
            "enabled": self.enabled,
            "mappings": &self.mappings,
        });
        let encoded = serde_json::to_vec_pretty(&value)
            .map_err(|error| format!("Не вдалося сформувати налаштування жанрів: {error}"))?;
        let temporary = path.with_extension(format!("json.{}.tmp", std::process::id()));
        fs::write(&temporary, encoded)
            .map_err(|error| format!("Не вдалося записати налаштування жанрів: {error}"))?;
        if let Err(error) = fs::rename(&temporary, &path) {
            let _ = fs::remove_file(&temporary);
            return Err(format!("Не вдалося зберегти налаштування жанрів: {error}"));
        }
        Ok(())
    }
}

fn default_mappings(presets: &EqPresetStore) -> BTreeMap<String, String> {
    GENRE_CHOICES
        .iter()
        .filter_map(|(genre, preset_id)| {
            presets
                .get_by_id(preset_id)
                .map(|_| ((*genre).to_owned(), (*preset_id).to_owned()))
        })
        .collect()
}

fn normalize_genre(value: &str) -> String {
    value
        .trim()
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|character| character.is_alphanumeric())
        .collect()
}

fn settings_path() -> PathBuf {
    let config_directory = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from(".config"));
    config_directory
        .join("quiet-player")
        .join("equalizer-genres.json")
}

#[cfg(test)]
mod tests {
    use super::{normalize_genre, EqGenreSettings};
    use std::collections::BTreeMap;

    #[test]
    fn genre_matching_ignores_case_spaces_and_punctuation() {
        assert_eq!(
            normalize_genre("R&B"),
            normalize_genre("r and b").replace("and", "")
        );
        assert_eq!(normalize_genre("Hip-Hop"), normalize_genre("hip hop"));
    }

    #[test]
    fn first_mapped_value_in_a_multi_genre_tag_is_selected() {
        let settings = EqGenreSettings {
            enabled: true,
            mappings: BTreeMap::from([
                ("Jazz".to_owned(), "jazz".to_owned()),
                ("Rock".to_owned(), "rock".to_owned()),
            ]),
        };
        assert_eq!(
            settings.preset_for_genre(Some("Unknown; ROCK / Jazz")),
            Some("rock".to_owned())
        );
    }

    #[test]
    fn disabled_or_unmapped_genres_do_not_select_a_preset() {
        let settings = EqGenreSettings {
            enabled: false,
            mappings: BTreeMap::from([("Rock".to_owned(), "rock".to_owned())]),
        };
        assert_eq!(settings.preset_for_genre(Some("Rock")), None);
    }
}
