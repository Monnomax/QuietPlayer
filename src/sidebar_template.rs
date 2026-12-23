use std::cmp::Ordering;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::media::library::TrackInfo;

/// A supported, user-facing audio metadata field that can form one Sidebar level.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum AudioTag {
    Title,
    Artist,
    AlbumArtist,
    Album,
    TrackNumber,
    DiscNumber,
    ReleaseDate,
    OriginalYear,
    Genre,
    Composer,
    Lyricist,
    Conductor,
    Remixer,
    Producer,
    Label,
    CatalogNumber,
    Isrc,
    Language,
    Mood,
    Compilation,
    Comment,
    Bpm,
    InitialKey,
    ReplayGainTrack,
    ReplayGainAlbum,
}

impl AudioTag {
    /// The single source of truth used by the template editor and tree builder.
    #[allow(dead_code)]
    pub const ALL: &'static [AudioTag] = &[
        AudioTag::Title,
        AudioTag::Artist,
        AudioTag::AlbumArtist,
        AudioTag::Album,
        AudioTag::TrackNumber,
        AudioTag::DiscNumber,
        AudioTag::ReleaseDate,
        AudioTag::OriginalYear,
        AudioTag::Genre,
        AudioTag::Composer,
        AudioTag::Lyricist,
        AudioTag::Conductor,
        AudioTag::Remixer,
        AudioTag::Producer,
        AudioTag::Label,
        AudioTag::CatalogNumber,
        AudioTag::Isrc,
        AudioTag::Language,
        AudioTag::Mood,
        AudioTag::Compilation,
        AudioTag::Comment,
        AudioTag::Bpm,
        AudioTag::InitialKey,
        AudioTag::ReplayGainTrack,
        AudioTag::ReplayGainAlbum,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Artist => "artist",
            Self::AlbumArtist => "album_artist",
            Self::Album => "album",
            Self::TrackNumber => "track_number",
            Self::DiscNumber => "disc_number",
            Self::ReleaseDate => "year_date",
            Self::OriginalYear => "original_year",
            Self::Genre => "genre",
            Self::Composer => "composer",
            Self::Lyricist => "lyricist",
            Self::Conductor => "conductor",
            Self::Remixer => "remixer",
            Self::Producer => "producer",
            Self::Label => "label",
            Self::CatalogNumber => "catalog_number",
            Self::Isrc => "isrc",
            Self::Language => "language",
            Self::Mood => "mood",
            Self::Compilation => "compilation",
            Self::Comment => "comment",
            Self::Bpm => "bpm",
            Self::InitialKey => "initial_key",
            Self::ReplayGainTrack => "replaygain_track",
            Self::ReplayGainAlbum => "replaygain_album",
        }
    }

    #[allow(dead_code)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Назва",
            Self::Artist => "Виконавець",
            Self::AlbumArtist => "Виконавець альбому",
            Self::Album => "Альбом",
            Self::TrackNumber => "Номер треку",
            Self::DiscNumber => "Номер диска",
            Self::ReleaseDate => "Рік / дата виходу",
            Self::OriginalYear => "Оригінальний рік",
            Self::Genre => "Жанр",
            Self::Composer => "Композитор",
            Self::Lyricist => "Автор тексту",
            Self::Conductor => "Диригент / оркестр",
            Self::Remixer => "Реміксер",
            Self::Producer => "Продюсер",
            Self::Label => "Лейбл / видавець",
            Self::CatalogNumber => "Каталожний номер",
            Self::Isrc => "ISRC",
            Self::Language => "Мова",
            Self::Mood => "Настрій / теги",
            Self::Compilation => "Збірка",
            Self::Comment => "Коментар",
            Self::Bpm => "BPM",
            Self::InitialKey => "Тональність",
            Self::ReplayGainTrack => "ReplayGain треку",
            Self::ReplayGainAlbum => "ReplayGain альбому",
        }
    }

    #[allow(dead_code)]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|tag| tag.id() == id)
    }

    pub fn value_for(self, track: &TrackInfo) -> Option<String> {
        let metadata = |key: &str| {
            track
                .metadata
                .get(key)
                .map(String::as_str)
                .filter(|value| !value.trim().is_empty())
                .map(str::to_owned)
        };

        match self {
            Self::Title => Some(track.title.clone()),
            Self::Artist => Some(track.artist.clone()),
            Self::AlbumArtist => metadata("album_artist").or_else(|| Some(track.artist.clone())),
            Self::Album => Some(track.album.clone()),
            Self::TrackNumber => track.track_number.map(|value| value.to_string()),
            Self::DiscNumber => track.disc_number.map(|value| value.to_string()),
            Self::ReleaseDate => metadata("year_date"),
            Self::OriginalYear => metadata("original_year"),
            Self::Genre => metadata("genre"),
            Self::Composer => metadata("composer"),
            Self::Lyricist => metadata("lyricist"),
            Self::Conductor => metadata("conductor"),
            Self::Remixer => metadata("remixer"),
            Self::Producer => metadata("producer"),
            Self::Label => metadata("label"),
            Self::CatalogNumber => metadata("catalog_number"),
            Self::Isrc => metadata("isrc"),
            Self::Language => metadata("language"),
            Self::Mood => metadata("mood"),
            Self::Compilation => metadata("compilation"),
            Self::Comment => metadata("comment"),
            Self::Bpm => metadata("bpm"),
            Self::InitialKey => metadata("initial_key"),
            Self::ReplayGainTrack => metadata("replaygain_track"),
            Self::ReplayGainAlbum => metadata("replaygain_album"),
        }
    }

    pub fn supports_alphabet_search(self) -> bool {
        !matches!(
            self,
            Self::TrackNumber
                | Self::DiscNumber
                | Self::Bpm
                | Self::ReplayGainTrack
                | Self::ReplayGainAlbum
        )
    }

    pub fn is_artist_name(self) -> bool {
        matches!(self, Self::Artist | Self::AlbumArtist)
    }

    pub fn unknown_label(self) -> &'static str {
        match self {
            Self::Title => "Невідома назва",
            Self::Artist => "Невідомий виконавець",
            Self::AlbumArtist => "Невідомий виконавець",
            Self::Album => "Невідомий альбом",
            Self::Genre => "Невідомий жанр",
            Self::Composer => "Невідомий композитор",
            Self::Lyricist => "Невідомий автор тексту",
            Self::Conductor => "Невідомий диригент",
            Self::Remixer => "Невідомий реміксер",
            Self::Producer => "Невідомий продюсер",
            Self::Label => "Невідомий лейбл",
            Self::Language => "Невідома мова",
            Self::Mood => "Невідомий настрій",
            _ => "Невідоме значення",
        }
    }

    pub fn compare_values(self, left: &str, right: &str, ignore_articles: bool) -> Ordering {
        if left.trim().is_empty() || right.trim().is_empty() {
            return match (left.trim().is_empty(), right.trim().is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => Ordering::Equal,
            };
        }

        if self.is_artist_name() {
            return crate::track_list::compare_artist_names_for_sort(left, right, ignore_articles);
        }

        if matches!(self, Self::TrackNumber | Self::DiscNumber | Self::Bpm) {
            if let (Some(left_number), Some(right_number)) =
                (numeric_prefix(left), numeric_prefix(right))
            {
                return left_number.total_cmp(&right_number);
            }
        }

        left.trim().to_lowercase().cmp(&right.trim().to_lowercase())
    }
}

fn numeric_prefix(value: &str) -> Option<f64> {
    let token = value.trim().split_whitespace().next()?;
    let parsed = token.trim_end_matches('%').parse::<f64>().ok()?;
    parsed.is_finite().then_some(parsed)
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SortDirection {
    Ascending,
    Descending,
}

impl SortDirection {
    #[allow(dead_code)]
    pub fn toggled(self) -> Self {
        match self {
            Self::Ascending => Self::Descending,
            Self::Descending => Self::Ascending,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SidebarLevel {
    pub tag: AudioTag,
    pub direction: SortDirection,
}

impl SidebarLevel {
    pub fn new(tag: AudioTag, direction: SortDirection) -> Self {
        Self { tag, direction }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SidebarTemplate {
    pub id: String,
    pub name: String,
    pub levels: Vec<SidebarLevel>,
}

impl SidebarTemplate {
    pub fn validate(&self) -> bool {
        let valid_id = !self.id.is_empty()
            && self.id.len() <= 64
            && self
                .id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_');
        let valid_name = !self.name.trim().is_empty() && self.name.chars().count() <= 80;

        valid_id
            && valid_name
            && !self.levels.is_empty()
            && self.levels.len() <= 8
            && self.levels.iter().enumerate().all(|(index, level)| {
                self.levels[..index]
                    .iter()
                    .all(|prior| prior.tag != level.tag)
            })
    }
}

impl Default for SidebarTemplate {
    fn default() -> Self {
        Self {
            id: "builtin-artist-album".to_owned(),
            name: "Виконавець альбому • Альбом".to_owned(),
            levels: vec![
                SidebarLevel::new(AudioTag::AlbumArtist, SortDirection::Ascending),
                SidebarLevel::new(AudioTag::Album, SortDirection::Ascending),
            ],
        }
    }
}

const TEMPLATE_FILE_VERSION: u64 = 1;
const BUILTIN_TEMPLATE_ID: &str = "builtin-artist-album";
const BUILTIN_BEST_ID: &str = "builtin-best";
const BUILTIN_NEW_ID: &str = "builtin-new";

/// The complete persisted template set and the template selected for the next launch.
#[derive(Clone, Debug)]
pub struct SidebarTemplateCollection {
    templates: Vec<SidebarTemplate>,
    active_template_id: String,
}

impl Default for SidebarTemplateCollection {
    fn default() -> Self {
        Self {
            templates: vec![SidebarTemplate::default()],
            active_template_id: BUILTIN_TEMPLATE_ID.to_owned(),
        }
    }
}

#[allow(dead_code)]
impl SidebarTemplateCollection {
    /// Load user templates. Missing or malformed files safely fall back to the built-in tree.
    pub fn load() -> Self {
        let Ok(contents) = fs::read_to_string(template_file()) else {
            return Self::default();
        };
        Self::decode_json(&contents).unwrap_or_default()
    }

    /// Atomically save the collection to ~/.config/quiet-player/sidebar-templates.json.
    pub fn save(&self) -> io::Result<()> {
        let path = template_file();
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        fs::create_dir_all(parent)?;
        let contents = self.encode_json();
        let temporary = path.with_extension("json.tmp");
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&temporary)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        fs::rename(&temporary, &path)
    }

    pub fn templates(&self) -> &[SidebarTemplate] {
        &self.templates
    }

    pub fn active_template_id(&self) -> &str {
        &self.active_template_id
    }

    pub fn active_template(&self) -> &SidebarTemplate {
        self.templates
            .iter()
            .find(|template| template.id == self.active_template_id)
            .or_else(|| self.templates.first())
            .expect("the built-in Sidebar template is always present")
    }

    pub fn set_active_template(&mut self, id: &str) -> bool {
        let is_builtin_view = matches!(id, BUILTIN_TEMPLATE_ID | BUILTIN_BEST_ID | BUILTIN_NEW_ID);
        if !is_builtin_view && !self.templates.iter().any(|template| template.id == id) {
            return false;
        }
        self.active_template_id = id.to_owned();
        true
    }

    /// Add a user template. IDs are stable and must be unique; the built-in ID is reserved.
    pub fn add_template(&mut self, template: SidebarTemplate) -> bool {
        if template.id == BUILTIN_TEMPLATE_ID
            || template.id == BUILTIN_BEST_ID
            || template.id == BUILTIN_NEW_ID
            || !template.validate()
            || self.templates.iter().any(|item| item.id == template.id)
        {
            return false;
        }
        self.templates.push(template);
        true
    }

    /// Replace an existing user template without changing its stable ID.
    pub fn replace_template(&mut self, template: SidebarTemplate) -> bool {
        if template.id == BUILTIN_TEMPLATE_ID
            || template.id == BUILTIN_BEST_ID
            || template.id == BUILTIN_NEW_ID
            || !template.validate()
        {
            return false;
        }
        let Some(index) = self
            .templates
            .iter()
            .position(|item| item.id == template.id && item.id != BUILTIN_TEMPLATE_ID)
        else {
            return false;
        };
        self.templates[index] = template;
        true
    }

    /// The built-in template cannot be removed. Removing the active custom template
    /// switches the collection back to the built-in hierarchy.
    pub fn remove_template(&mut self, id: &str) -> bool {
        if id == BUILTIN_TEMPLATE_ID {
            return false;
        }
        let Some(index) = self.templates.iter().position(|item| item.id == id) else {
            return false;
        };
        self.templates.remove(index);
        if self.active_template_id == id {
            self.active_template_id = BUILTIN_TEMPLATE_ID.to_owned();
        }
        true
    }

    fn encode_json(&self) -> String {
        let templates = self
            .templates
            .iter()
            .map(|template| {
                let levels = template
                    .levels
                    .iter()
                    .map(|level| {
                        serde_json::json!({
                            "tag": level.tag.id(),
                            "direction": match level.direction {
                                SortDirection::Ascending => "asc",
                                SortDirection::Descending => "desc",
                            },
                        })
                    })
                    .collect::<Vec<_>>();
                serde_json::json!({
                    "id": template.id,
                    "name": template.name,
                    "levels": levels,
                })
            })
            .collect::<Vec<_>>();

        serde_json::to_string_pretty(&serde_json::json!({
            "version": TEMPLATE_FILE_VERSION,
            "active_template_id": self.active_template_id,
            "templates": templates,
        }))
        .expect("Sidebar template data is always JSON serializable")
    }

    fn decode_json(contents: &str) -> Option<Self> {
        let document: serde_json::Value = serde_json::from_str(contents).ok()?;
        if document.get("version")?.as_u64()? != TEMPLATE_FILE_VERSION {
            return None;
        }

        let mut collection = Self::default();
        let Some(entries) = document
            .get("templates")
            .and_then(serde_json::Value::as_array)
        else {
            return Some(collection);
        };

        for entry in entries {
            let Some(template) = decode_template(entry) else {
                continue;
            };
            // The built-in definition is controlled by the application, never by user JSON.
            if template.id == BUILTIN_TEMPLATE_ID || !template.validate() {
                continue;
            }
            if !collection.add_template(template) {
                continue;
            }
        }

        if let Some(active_id) = document
            .get("active_template_id")
            .and_then(serde_json::Value::as_str)
        {
            collection.set_active_template(active_id);
        }
        Some(collection)
    }
}

fn decode_template(value: &serde_json::Value) -> Option<SidebarTemplate> {
    let id = value.get("id")?.as_str()?.to_owned();
    let name = value.get("name")?.as_str()?.to_owned();
    let values = value.get("levels")?.as_array()?;
    let mut levels = Vec::with_capacity(values.len());

    for value in values {
        let tag = AudioTag::from_id(value.get("tag")?.as_str()?)?;
        let direction = match value.get("direction")?.as_str()? {
            "asc" => SortDirection::Ascending,
            "desc" => SortDirection::Descending,
            _ => return None,
        };
        levels.push(SidebarLevel::new(tag, direction));
    }

    let template = SidebarTemplate { id, name, levels };
    template.validate().then_some(template)
}

fn template_file() -> PathBuf {
    let config_dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."));
    config_dir
        .join("quiet-player")
        .join("sidebar-templates.json")
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct TagFilter {
    pub tag: AudioTag,
    pub value: String,
}

impl TagFilter {
    pub fn new(tag: AudioTag, value: impl Into<String>) -> Self {
        Self {
            tag,
            value: value.into(),
        }
    }

    pub fn matches(&self, track: &TrackInfo) -> bool {
        self.tag
            .value_for(track)
            .unwrap_or_default()
            .trim()
            .eq_ignore_ascii_case(self.value.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::{AudioTag, SidebarTemplate, SidebarTemplateCollection, SortDirection, TagFilter};
    use crate::media::library::TrackInfo;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn track() -> TrackInfo {
        let mut metadata = HashMap::new();
        metadata.insert("genre".to_owned(), "Alternative Rock".to_owned());
        TrackInfo {
            path: PathBuf::from("/music/Yellow.flac"),
            title: "Yellow".to_owned(),
            artist: "Coldplay".to_owned(),
            album: "Parachutes".to_owned(),
            track_number: Some(4),
            disc_number: Some(1),
            metadata,
            duration: "4:29".to_owned(),
        }
    }

    #[test]
    fn built_in_template_preserves_the_current_sidebar_hierarchy() {
        let template = SidebarTemplate::default();
        assert!(template.validate());
        assert_eq!(template.levels[0].tag, AudioTag::AlbumArtist);
        assert_eq!(template.levels[1].tag, AudioTag::Album);
    }

    #[test]
    fn album_artist_uses_track_artist_as_fallback() {
        assert_eq!(
            AudioTag::AlbumArtist.value_for(&track()).as_deref(),
            Some("Coldplay")
        );
    }

    #[test]
    fn generic_filter_matches_any_registered_tag() {
        assert!(TagFilter::new(AudioTag::Genre, "alternative rock").matches(&track()));
        assert!(TagFilter::new(AudioTag::Album, "Parachutes").matches(&track()));
        assert!(!TagFilter::new(AudioTag::Genre, "Jazz").matches(&track()));
    }

    #[test]
    fn duplicate_template_levels_are_rejected() {
        let mut template = SidebarTemplate::default();
        template.levels.push(template.levels[0]);
        assert!(!template.validate());
    }

    #[test]
    fn sort_direction_toggles_without_mutating_other_levels() {
        assert_eq!(
            SortDirection::Ascending.toggled(),
            SortDirection::Descending
        );
    }

    #[test]
    fn template_collection_json_round_trip_preserves_order_and_directions() {
        let mut collection = SidebarTemplateCollection::default();
        let template = SidebarTemplate {
            id: "genre-artist-album".to_owned(),
            name: "Жанр • Виконавець • Альбом".to_owned(),
            levels: vec![
                super::SidebarLevel::new(AudioTag::Genre, SortDirection::Descending),
                super::SidebarLevel::new(AudioTag::AlbumArtist, SortDirection::Ascending),
                super::SidebarLevel::new(AudioTag::Album, SortDirection::Descending),
            ],
        };
        assert!(collection.add_template(template));
        assert!(collection.set_active_template("genre-artist-album"));

        let encoded = collection.encode_json();
        let restored = SidebarTemplateCollection::decode_json(&encoded).unwrap();
        assert_eq!(restored.active_template_id(), "genre-artist-album");
        assert_eq!(restored.templates().len(), 2);
        assert_eq!(restored.active_template().levels[0].tag, AudioTag::Genre);
        assert_eq!(
            restored.active_template().levels[0].direction,
            SortDirection::Descending
        );
        assert_eq!(
            restored.active_template().levels[1].tag,
            AudioTag::AlbumArtist
        );
        assert_eq!(restored.active_template().levels[2].tag, AudioTag::Album);
    }

    #[test]
    fn builtin_best_and_new_views_are_selectable_but_not_editable_templates() {
        let mut collection = SidebarTemplateCollection::default();
        assert!(collection.set_active_template("builtin-best"));
        assert_eq!(collection.active_template_id(), "builtin-best");
        assert!(collection.set_active_template("builtin-new"));
        assert_eq!(collection.active_template_id(), "builtin-new");
        let reserved = SidebarTemplate {
            id: "builtin-best".to_owned(),
            name: "Найкраще".to_owned(),
            levels: vec![super::SidebarLevel::new(
                AudioTag::Genre,
                SortDirection::Ascending,
            )],
        };
        assert!(!collection.add_template(reserved.clone()));
        assert!(!collection.replace_template(reserved));
    }

    #[test]
    fn collection_always_keeps_the_builtin_template_and_rejects_duplicate_ids() {
        let mut collection = SidebarTemplateCollection::default();
        let custom = SidebarTemplate {
            id: "genre-album".to_owned(),
            name: "Жанр • Альбом".to_owned(),
            levels: vec![
                super::SidebarLevel::new(AudioTag::Genre, SortDirection::Ascending),
                super::SidebarLevel::new(AudioTag::Album, SortDirection::Ascending),
            ],
        };
        assert!(collection.add_template(custom.clone()));
        assert!(!collection.add_template(custom));
        assert!(!collection.remove_template("builtin-artist-album"));
        assert_eq!(collection.templates()[0].id, "builtin-artist-album");
        assert_eq!(collection.templates().len(), 2);
    }

    #[test]
    fn removing_the_active_template_returns_to_the_builtin_template() {
        let mut collection = SidebarTemplateCollection::default();
        assert!(collection.add_template(SidebarTemplate {
            id: "genre".to_owned(),
            name: "Жанр".to_owned(),
            levels: vec![super::SidebarLevel::new(
                AudioTag::Genre,
                SortDirection::Ascending,
            )],
        }));
        assert!(collection.set_active_template("genre"));
        assert!(collection.remove_template("genre"));
        assert_eq!(collection.active_template_id(), "builtin-artist-album");
        assert_eq!(
            collection.active_template().name,
            "Виконавець альбому • Альбом"
        );
    }

    #[test]
    fn invalid_or_unknown_json_templates_are_ignored_safely() {
        let json = r#"{
            "version": 1,
            "active_template_id": "missing",
            "templates": [
                {"id":"bad-tag","name":"Bad tag","levels":[{"tag":"not_a_tag","direction":"asc"}]},
                {"id":"duplicate","name":"Duplicate","levels":[{"tag":"genre","direction":"asc"},{"tag":"genre","direction":"desc"}]},
                {"id":"good","name":"Жанр","levels":[{"tag":"genre","direction":"asc"}]}
            ]
        }"#;
        let collection = SidebarTemplateCollection::decode_json(json).unwrap();
        assert_eq!(collection.templates().len(), 2);
        assert_eq!(collection.active_template_id(), "builtin-artist-album");
        assert_eq!(collection.templates()[1].id, "good");
        assert!(SidebarTemplateCollection::decode_json("not json").is_none());
    }
}
