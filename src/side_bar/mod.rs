use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use adw::glib;
use adw::gtk;
use adw::prelude::*;

use crate::media::library::TrackInfo;

#[derive(Default)]
struct SidebarState {
    artists: BTreeMap<String, ArtistGroup>,
    selected_artist: Option<String>,
    selected_album: Option<String>,
    selected_initial: Option<String>,
    expanded_artists: HashSet<String>,
}

#[derive(Clone, Debug)]
pub struct NavigationState {
    pub selected_artist: Option<String>,
    pub selected_album: Option<String>,
    pub selected_initial: Option<String>,
    pub expanded_artists: HashSet<String>,
    pub scroll_value: f64,
}

#[derive(Clone, Default)]
struct AlbumGroup {
    filter_value: String,
    display_name: String,
}

#[derive(Clone, Default)]
struct ArtistGroup {
    filter_value: String,
    display_name: String,
    albums: BTreeMap<String, AlbumGroup>,
}

#[derive(Clone)]
pub struct SideBar {
    root: gtk::Box,
    scrolled: gtk::ScrolledWindow,
    content: gtk::Box,
    alphabet_search: gtk::FlowBox,
    alphabet_search_enabled: Rc<Cell<bool>>,
    state: Rc<RefCell<SidebarState>>,
    on_filter_changed: Rc<dyn Fn(Option<String>, Option<String>)>,
    ignore_articles_in_artist_sorting: Rc<Cell<bool>>,
}

impl SideBar {
    pub fn new<F>(
        on_filter_changed: F,
        ignore_articles_in_artist_sorting: bool,
        alphabet_search_enabled: bool,
    ) -> Self
    where
        F: Fn(Option<String>, Option<String>) + 'static,
    {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_size_request(300, -1);
        root.set_hexpand(false);
        root.set_vexpand(true);
        root.add_css_class("quiet-player-side-bar");

        let title = gtk::Label::new(Some("Фонотека"));
        title.set_xalign(0.0);
        title.set_margin_start(16);
        title.set_margin_end(12);
        title.set_margin_top(13);
        title.set_margin_bottom(13);
        title.add_css_class("quiet-player-sidebar-title");
        root.append(&title);

        let alphabet_search = gtk::FlowBox::new();
        alphabet_search.set_selection_mode(gtk::SelectionMode::None);
        alphabet_search.set_homogeneous(true);
        alphabet_search.set_min_children_per_line(1);
        alphabet_search.set_max_children_per_line(12);
        alphabet_search.set_row_spacing(0);
        alphabet_search.set_column_spacing(0);
        alphabet_search.set_hexpand(true);
        alphabet_search.set_halign(gtk::Align::Fill);
        alphabet_search.add_css_class("quiet-player-alphabet-search");
        root.append(&alphabet_search);

        let separator = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        separator.set_size_request(-1, 1);
        separator.add_css_class("quiet-player-panel-separator");
        root.append(&separator);

        let scrolled = gtk::ScrolledWindow::new();
        scrolled.set_hexpand(true);
        scrolled.set_vexpand(true);
        scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

        // Match TrackList: full-width rows with no gaps or inner list margins.
        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.set_hexpand(true);
        content.set_halign(gtk::Align::Fill);
        scrolled.set_child(Some(&content));
        root.append(&scrolled);

        let side_bar = Self {
            root,
            scrolled,
            content,
            alphabet_search,
            alphabet_search_enabled: Rc::new(Cell::new(alphabet_search_enabled)),
            state: Rc::new(RefCell::new(SidebarState::default())),
            on_filter_changed: Rc::new(on_filter_changed),
            ignore_articles_in_artist_sorting: Rc::new(Cell::new(
                ignore_articles_in_artist_sorting,
            )),
        };
        side_bar.rebuild();
        side_bar
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn set_ignore_articles_in_artist_sorting(&self, enabled: bool) {
        if self.ignore_articles_in_artist_sorting.replace(enabled) != enabled {
            let mut state = self.state.borrow_mut();
            if state.selected_initial.as_deref().is_some_and(|selected| {
                selected != "*"
                    && !state.artists.values().any(|artist| {
                        artist_group_initial(artist, enabled).as_deref() == Some(selected)
                    })
            }) {
                state.selected_initial = None;
            }
            drop(state);
            self.rebuild();
        }
    }

    pub fn set_alphabet_search_enabled(&self, enabled: bool) {
        // quiet-player-alphabet-search-hide-title
        let mut child = self.root.first_child();
        while let Some(widget) = child {
            let next = widget.next_sibling();
            if widget.has_css_class("quiet-player-sidebar-title") {
                widget.set_visible(!enabled);
                break;
            }
            child = next;
        }

        if self.alphabet_search_enabled.replace(enabled) != enabled {
            if !enabled {
                self.state.borrow_mut().selected_initial = None;
            }
            self.rebuild();
        }
    }

    /// Clears the artist/album filter when the sidebar is hidden.
    /// The selected alphabet initial is intentionally preserved.
    pub fn clear_library_selection(&self) {
        let had_selection = {
            let mut state = self.state.borrow_mut();
            let had_selection = state.selected_artist.is_some() || state.selected_album.is_some();
            state.selected_artist = None;
            state.selected_album = None;
            had_selection
        };

        if had_selection {
            self.rebuild();
        }
        (self.on_filter_changed)(None, None);
    }

    /// Captures the complete navigation context at the moment a track is activated.
    pub fn capture_navigation_state(&self) -> NavigationState {
        let state = self.state.borrow();
        NavigationState {
            selected_artist: state.selected_artist.clone(),
            selected_album: state.selected_album.clone(),
            selected_initial: state.selected_initial.clone(),
            expanded_artists: state.expanded_artists.clone(),
            scroll_value: self.scrolled.vadjustment().value(),
        }
    }

    /// Restores the SideBar selection and the scroll position captured at playback start.
    pub fn restore_navigation_state(&self, navigation: &NavigationState) {
        {
            let mut state = self.state.borrow_mut();
            state.selected_artist = navigation.selected_artist.clone();
            state.selected_album = navigation.selected_album.clone();
            state.selected_initial = navigation.selected_initial.clone();
            state.expanded_artists = navigation.expanded_artists.clone();
        }
        self.rebuild();
        (self.on_filter_changed)(
            navigation.selected_artist.clone(),
            navigation.selected_album.clone(),
        );

        let adjustment = self.scrolled.vadjustment();
        let requested_value = navigation.scroll_value;
        let attempts = Rc::new(Cell::new(0_u16));
        self.scrolled
            .add_tick_callback(move |_scrolled, _frame_clock| {
                let attempt = attempts.get().saturating_add(1);
                attempts.set(attempt);
                if adjustment.page_size() <= 0.0 && attempt < 120 {
                    return glib::ControlFlow::Continue;
                }
                let maximum = (adjustment.upper() - adjustment.page_size()).max(0.0);
                adjustment.set_value(requested_value.clamp(0.0, maximum));
                glib::ControlFlow::Break
            });
    }

    /// Clears every library-navigation selection before jumping to a playing track.
    pub fn clear_all_selections(&self) {
        let changed = {
            let mut state = self.state.borrow_mut();
            let changed = state.selected_artist.is_some()
                || state.selected_album.is_some()
                || state.selected_initial.is_some();
            state.selected_artist = None;
            state.selected_album = None;
            state.selected_initial = None;
            changed
        };
        if changed {
            self.rebuild();
        }
        (self.on_filter_changed)(None, None);
    }

    pub fn set_tracks(&self, tracks: &[TrackInfo]) {
        let artists = build_artist_groups(tracks);
        let ignore_articles = self.ignore_articles_in_artist_sorting.get();
        let reset_filter = {
            let mut state = self.state.borrow_mut();
            state.artists = artists;

            if state.selected_initial.as_deref().is_some_and(|selected| {
                selected != "*"
                    && !state.artists.values().any(|artist| {
                        artist_group_initial(artist, ignore_articles).as_deref() == Some(selected)
                    })
            }) {
                state.selected_initial = None;
            }

            let selection_exists = match state.selected_artist.as_deref() {
                Some(artist) => state
                    .artists
                    .get(&artist.to_lowercase())
                    .is_some_and(|group| {
                        state.selected_album.as_deref().map_or(true, |album| {
                            group.albums.contains_key(&album.to_lowercase())
                        })
                    }),
                None => true,
            };
            if !selection_exists {
                state.selected_artist = None;
                state.selected_album = None;
                true
            } else {
                false
            }
        };

        if reset_filter {
            (self.on_filter_changed)(None, None);
        }
        self.rebuild();
    }

    fn rebuild(&self) {
        rebuild_alphabet_search(
            &self.alphabet_search,
            &self.content,
            &self.state,
            &self.on_filter_changed,
            self.ignore_articles_in_artist_sorting.get(),
            self.alphabet_search_enabled.get(),
        );
        rebuild_content(
            &self.content,
            &self.state,
            &self.on_filter_changed,
            self.ignore_articles_in_artist_sorting.get(),
            self.alphabet_search_enabled.get(),
        );
    }
}

fn build_artist_groups(tracks: &[TrackInfo]) -> BTreeMap<String, ArtistGroup> {
    let mut artists = BTreeMap::<String, ArtistGroup>::new();

    for track in tracks {
        let artist_value = track_artist(track).trim().to_owned();
        let artist_key = artist_value.to_lowercase();
        let artist_display = if artist_value.is_empty() {
            "Невідомий виконавець".to_owned()
        } else {
            artist_value.clone()
        };

        let artist = artists
            .entry(artist_key.clone())
            .or_insert_with(|| ArtistGroup {
                filter_value: artist_value,
                display_name: artist_display,
                ..ArtistGroup::default()
            });

        let album_value = track.album.trim().to_owned();
        let album_key = album_value.to_lowercase();
        let album_display = if album_value.is_empty() {
            "Невідомий альбом".to_owned()
        } else {
            album_value.clone()
        };
        artist
            .albums
            .entry(album_key)
            .or_insert_with(|| AlbumGroup {
                filter_value: album_value,
                display_name: album_display,
                ..AlbumGroup::default()
            });
    }

    artists
}

fn rebuild_content(
    content: &gtk::Box,
    state: &Rc<RefCell<SidebarState>>,
    on_filter_changed: &Rc<dyn Fn(Option<String>, Option<String>)>,
    ignore_articles_in_artist_sorting: bool,
    alphabet_search_enabled: bool,
) {
    while let Some(child) = content.first_child() {
        content.remove(&child);
    }

    let (artists, selected_artist, selected_album, selected_initial, expanded) = {
        let state = state.borrow();
        (
            state.artists.clone(),
            state.selected_artist.clone(),
            state.selected_album.clone(),
            state.selected_initial.clone(),
            state.expanded_artists.clone(),
        )
    };

    let mut artist_entries: Vec<_> = artists.into_iter().collect();
    artist_entries.sort_by(|(_, left), (_, right)| {
        crate::track_list::compare_artist_names_for_sort(
            &left.filter_value,
            &right.filter_value,
            ignore_articles_in_artist_sorting,
        )
    });
    if let Some(selected_initial) = selected_initial.as_deref().filter(|value| *value != "*") {
        artist_entries.retain(|(_, artist)| {
            artist_group_initial(artist, ignore_articles_in_artist_sorting).as_deref()
                == Some(selected_initial)
        });
    }

    let mut row_index = 0usize;
    let all_row = sidebar_row(row_index);
    all_row.set_visible(!alphabet_search_enabled);
    if !alphabet_search_enabled {
        row_index += 1;
    }
    if selected_artist.is_none() {
        all_row.add_css_class("quiet-player-sidebar-item-selected");
    }
    let all_button = sidebar_item_button("Усі треки", 0);
    let state_for_all = Rc::clone(state);
    let content_for_all = content.downgrade();
    let callback_for_all = Rc::clone(on_filter_changed);
    all_button.connect_clicked(move |_| {
        {
            let mut state = state_for_all.borrow_mut();
            state.selected_artist = None;
            state.selected_album = None;
            state.selected_initial = None;
        }
        callback_for_all(None, None);
        if let Some(content) = content_for_all.upgrade() {
            rebuild_content(
                &content,
                &state_for_all,
                &callback_for_all,
                ignore_articles_in_artist_sorting,
                alphabet_search_enabled,
            );
        }
    });
    all_row.append(&all_button);
    content.append(&all_row);

    for (artist_key, artist) in artist_entries {
        let is_expanded = expanded.contains(&artist_key);
        let artist_is_selected = selected_artist
            .as_deref()
            .is_some_and(|value| value.eq_ignore_ascii_case(&artist.filter_value))
            && selected_album.is_none();

        let artist_row = sidebar_row(row_index);
        row_index += 1;
        artist_row.add_css_class("quiet-player-sidebar-artist-row");
        if artist_is_selected {
            artist_row.add_css_class("quiet-player-sidebar-item-selected");
        }

        let artist_button = sidebar_item_button(&artist.display_name, 0);
        artist_button.set_hexpand(true);
        let filter_artist = artist.filter_value.clone();
        let state_for_artist = Rc::clone(state);
        let content_for_artist = content.downgrade();
        let callback_for_artist = Rc::clone(on_filter_changed);
        artist_button.connect_clicked(move |_| {
            {
                let mut state = state_for_artist.borrow_mut();
                state.selected_artist = Some(filter_artist.clone());
                state.selected_album = None;
            }
            callback_for_artist(Some(filter_artist.clone()), None);
            if let Some(content) = content_for_artist.upgrade() {
                rebuild_content(
                    &content,
                    &state_for_artist,
                    &callback_for_artist,
                    ignore_articles_in_artist_sorting,
                    alphabet_search_enabled,
                );
            }
        });
        artist_row.append(&artist_button);

        let disclosure = gtk::Button::new();
        let disclosure_icon = sidebar_disclosure_icon(is_expanded);
        disclosure.set_child(Some(&disclosure_icon));
        disclosure.set_focusable(false);
        disclosure.set_has_frame(false);
        disclosure.add_css_class("flat");
        disclosure.add_css_class("quiet-player-sidebar-disclosure");
        let state_for_disclosure = Rc::clone(state);
        let content_for_disclosure = content.downgrade();
        let callback_for_disclosure = Rc::clone(on_filter_changed);
        let disclosure_key = artist_key.clone();
        disclosure.connect_clicked(move |_| {
            {
                let mut state = state_for_disclosure.borrow_mut();
                if !state.expanded_artists.remove(&disclosure_key) {
                    state.expanded_artists.insert(disclosure_key.clone());
                }
            }
            if let Some(content) = content_for_disclosure.upgrade() {
                rebuild_content(
                    &content,
                    &state_for_disclosure,
                    &callback_for_disclosure,
                    ignore_articles_in_artist_sorting,
                    alphabet_search_enabled,
                );
            }
        });
        artist_row.append(&disclosure);
        content.append(&artist_row);

        if is_expanded {
            for album in artist.albums.into_values() {
                let album_is_selected = selected_artist
                    .as_deref()
                    .is_some_and(|value| value.eq_ignore_ascii_case(&artist.filter_value))
                    && selected_album
                        .as_deref()
                        .is_some_and(|value| value.eq_ignore_ascii_case(&album.filter_value));

                let album_row = sidebar_row(row_index);
                row_index += 1;
                if album_is_selected {
                    album_row.add_css_class("quiet-player-sidebar-item-selected");
                }

                let album_button = sidebar_item_button(&album.display_name, 18);
                album_button.add_css_class("quiet-player-sidebar-album");

                let filter_artist = artist.filter_value.clone();
                let filter_album = album.filter_value;
                let state_for_album = Rc::clone(state);
                let content_for_album = content.downgrade();
                let callback_for_album = Rc::clone(on_filter_changed);
                album_button.connect_clicked(move |_| {
                    {
                        let mut state = state_for_album.borrow_mut();
                        state.selected_artist = Some(filter_artist.clone());
                        state.selected_album = Some(filter_album.clone());
                    }
                    callback_for_album(Some(filter_artist.clone()), Some(filter_album.clone()));
                    if let Some(content) = content_for_album.upgrade() {
                        rebuild_content(
                            &content,
                            &state_for_album,
                            &callback_for_album,
                            ignore_articles_in_artist_sorting,
                            alphabet_search_enabled,
                        );
                    }
                });
                album_row.append(&album_button);
                content.append(&album_row);
            }
        }
    }
}

fn sidebar_row(position: usize) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.set_hexpand(true);
    row.set_halign(gtk::Align::Fill);
    row.set_vexpand(false);
    row.set_size_request(-1, 30);
    row.add_css_class("quiet-player-sidebar-row");
    row.add_css_class(if position % 2 == 0 {
        "quiet-player-sidebar-row-odd"
    } else {
        "quiet-player-sidebar-row-even"
    });
    row
}

fn sidebar_disclosure_icon(is_expanded: bool) -> gtk::Image {
    let icon_name = if is_expanded {
        "arrow-down-tiny-symbolic"
    } else {
        "arrow-end-tiny-symbolic"
    };
    let icon_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("data/icons/hicolor/scalable/actions")
        .join(format!("{icon_name}.svg"));
    let image = gtk::Image::from_file(icon_path);
    image.set_pixel_size(16);
    image
}

fn sidebar_item_button(label: &str, indent: i32) -> gtk::Button {
    let text = gtk::Label::new(Some(label));
    text.set_xalign(0.0);
    text.set_hexpand(true);
    text.set_margin_start(indent);
    text.set_single_line_mode(true);
    text.set_ellipsize(gtk::pango::EllipsizeMode::End);

    let button = gtk::Button::builder()
        .child(&text)
        .has_frame(false)
        .focusable(false)
        .build();
    button.set_hexpand(true);
    button.set_halign(gtk::Align::Fill);
    button.add_css_class("flat");
    button.add_css_class("quiet-player-sidebar-item");
    button
}

fn artist_initial(name: &str, ignore_articles: bool) -> Option<String> {
    crate::track_list::artist_initial_for_sort(name, ignore_articles)
}

fn artist_group_initial(artist: &ArtistGroup, ignore_articles: bool) -> Option<String> {
    if artist.filter_value.trim().is_empty() {
        Some("!".to_owned())
    } else {
        artist_initial(&artist.display_name, ignore_articles)
    }
}

fn available_artist_initials(
    artists: &BTreeMap<String, ArtistGroup>,
    ignore_articles: bool,
) -> Vec<String> {
    let has_unknown_artist = artists
        .values()
        .any(|artist| artist.filter_value.trim().is_empty());
    let mut initials = vec!["*".to_owned()];
    if has_unknown_artist {
        initials.push("!".to_owned());
    }

    let regular_initials = artists
        .values()
        .filter(|artist| !artist.filter_value.trim().is_empty())
        .filter_map(|artist| artist_initial(&artist.display_name, ignore_articles))
        .collect::<BTreeSet<_>>();
    initials.extend(regular_initials);
    initials
}

fn rebuild_alphabet_search(
    alphabet_search: &gtk::FlowBox,
    content: &gtk::Box,
    state: &Rc<RefCell<SidebarState>>,
    on_filter_changed: &Rc<dyn Fn(Option<String>, Option<String>)>,
    ignore_articles_in_artist_sorting: bool,
    enabled: bool,
) {
    while let Some(child) = alphabet_search.first_child() {
        alphabet_search.remove(&child);
    }

    let (artists, selected_initial, selected_artist, selected_album) = {
        let state = state.borrow();
        (
            state.artists.clone(),
            state.selected_initial.clone(),
            state.selected_artist.clone(),
            state.selected_album.clone(),
        )
    };
    let initials = available_artist_initials(&artists, ignore_articles_in_artist_sorting);
    alphabet_search.set_visible(enabled && !initials.is_empty());
    if !enabled {
        return;
    }

    for initial in initials {
        // Use a plain Label instead of GtkButton so GTK cannot draw its
        // theme-provided square hover/pressed background.
        let letter = gtk::Label::new(Some(&initial));
        letter.set_halign(gtk::Align::Center);
        letter.set_valign(gtk::Align::Center);
        letter.set_size_request(20, 20);
        letter.set_can_target(true);
        letter.set_focusable(false);
        letter.add_css_class("quiet-player-alphabet-search-letter");
        let is_selected = if initial == "*" {
            selected_initial.as_deref() == Some("*")
                || (selected_initial.is_none()
                    && selected_artist.is_none()
                    && selected_album.is_none())
        } else {
            selected_initial.as_deref() == Some(initial.as_str())
        };
        if is_selected {
            letter.add_css_class("quiet-player-alphabet-search-letter-selected");
        }

        let motion = gtk::EventControllerMotion::new();
        let letter_for_enter = letter.downgrade();
        motion.connect_enter(move |_, _, _| {
            if let Some(letter) = letter_for_enter.upgrade() {
                letter.add_css_class("quiet-player-alphabet-search-letter-hovered");
            }
        });
        let letter_for_leave = letter.downgrade();
        motion.connect_leave(move |_| {
            if let Some(letter) = letter_for_leave.upgrade() {
                letter.remove_css_class("quiet-player-alphabet-search-letter-hovered");
            }
        });
        letter.add_controller(motion);

        let click = gtk::GestureClick::new();
        click.set_button(gtk::gdk::BUTTON_PRIMARY);
        let state_for_letter = Rc::clone(state);
        let content_for_letter = content.downgrade();
        let alphabet_search_for_letter = alphabet_search.downgrade();
        let callback_for_letter = Rc::clone(on_filter_changed);
        let initial_for_letter = initial.clone();
        click.connect_released(move |_, _, _, _| {
            let selecting_all_tracks = initial_for_letter == "*";
            {
                let mut state = state_for_letter.borrow_mut();
                if selecting_all_tracks {
                    state.selected_artist = None;
                    state.selected_album = None;
                    state.selected_initial = Some("*".to_owned());
                } else if state.selected_initial.as_deref() == Some(initial_for_letter.as_str()) {
                    state.selected_initial = None;
                } else {
                    state.selected_initial = Some(initial_for_letter.clone());
                }
            }
            if selecting_all_tracks {
                callback_for_letter(None, None);
            }

            if let (Some(content), Some(alphabet_search)) = (
                content_for_letter.upgrade(),
                alphabet_search_for_letter.upgrade(),
            ) {
                rebuild_content(
                    &content,
                    &state_for_letter,
                    &callback_for_letter,
                    ignore_articles_in_artist_sorting,
                    enabled,
                );
                rebuild_alphabet_search(
                    &alphabet_search,
                    &content,
                    &state_for_letter,
                    &callback_for_letter,
                    ignore_articles_in_artist_sorting,
                    enabled,
                );
            }
        });
        letter.add_controller(click);
        alphabet_search.append(&letter);
    }
}

fn track_artist(track: &TrackInfo) -> &str {
    track
        .metadata
        .get("album_artist")
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(track.artist.as_str())
}

#[cfg(test)]
mod alphabet_search_tests {
    use super::{artist_group_initial, artist_initial, available_artist_initials, ArtistGroup};
    use std::collections::BTreeMap;

    #[test]
    fn initials_are_case_insensitive_and_trimmed() {
        assert_eq!(artist_initial("  justice", false), Some("J".to_owned()));
        assert_eq!(artist_initial("Metallica", false), Some("M".to_owned()));
    }

    #[test]
    fn initials_support_cyrillic_and_digits() {
        assert_eq!(artist_initial("їжак", false), Some("Ї".to_owned()));
        assert_eq!(artist_initial("  42nd Street", false), Some("4".to_owned()));
    }

    #[test]
    fn punctuation_before_a_name_is_skipped() {
        assert_eq!(artist_initial("...Jewel", false), Some("J".to_owned()));
        assert_eq!(artist_initial("---", false), None);
    }

    #[test]
    fn enabled_article_ignoring_uses_the_same_initial_as_sorting() {
        assert_eq!(artist_initial("The Beatles", true), Some("B".to_owned()));
        assert_eq!(
            artist_initial("A Tribe Called Quest", true),
            Some("T".to_owned())
        );
        assert_eq!(
            artist_initial("  the Rolling Stones", true),
            Some("R".to_owned())
        );
    }

    #[test]
    fn disabled_article_ignoring_keeps_the_original_initial() {
        assert_eq!(artist_initial("The Beatles", false), Some("T".to_owned()));
        assert_eq!(
            artist_initial("A Tribe Called Quest", false),
            Some("A".to_owned())
        );
    }

    #[test]
    fn empty_artist_group_uses_exclamation_mark() {
        let unknown = ArtistGroup {
            filter_value: String::new(),
            display_name: "Невідомий виконавець".to_owned(),
            ..ArtistGroup::default()
        };
        assert_eq!(artist_group_initial(&unknown, false), Some("!".to_owned()));
    }

    #[test]
    fn alphabet_cells_start_with_all_tracks_then_unknown_artist() {
        let artists = BTreeMap::from([
            (
                String::new(),
                ArtistGroup {
                    filter_value: String::new(),
                    display_name: "Невідомий виконавець".to_owned(),
                    ..ArtistGroup::default()
                },
            ),
            (
                "the beatles".to_owned(),
                ArtistGroup {
                    filter_value: "The Beatles".to_owned(),
                    display_name: "The Beatles".to_owned(),
                    ..ArtistGroup::default()
                },
            ),
            (
                "justice".to_owned(),
                ArtistGroup {
                    filter_value: "Justice".to_owned(),
                    display_name: "Justice".to_owned(),
                    ..ArtistGroup::default()
                },
            ),
        ]);
        assert_eq!(
            available_artist_initials(&artists, true),
            vec![
                "*".to_owned(),
                "!".to_owned(),
                "B".to_owned(),
                "J".to_owned(),
            ]
        );
    }

    #[test]
    fn all_tracks_cell_is_available_even_without_artist_groups() {
        assert_eq!(
            available_artist_initials(&BTreeMap::new(), false),
            vec!["*".to_owned()]
        );
    }
}
