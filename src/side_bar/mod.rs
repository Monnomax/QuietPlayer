use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

use adw::gtk;
use adw::prelude::*;

use crate::media::library::TrackInfo;

#[derive(Default)]
struct SidebarState {
    artists: BTreeMap<String, ArtistGroup>,
    selected_artist: Option<String>,
    selected_album: Option<String>,
    expanded_artists: HashSet<String>,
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
    content: gtk::Box,
    state: Rc<RefCell<SidebarState>>,
    on_filter_changed: Rc<dyn Fn(Option<String>, Option<String>)>,
    ignore_articles_in_artist_sorting: Rc<Cell<bool>>,
}

impl SideBar {
    pub fn new<F>(on_filter_changed: F, ignore_articles_in_artist_sorting: bool) -> Self
    where
        F: Fn(Option<String>, Option<String>) + 'static,
    {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_size_request(331, -1);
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
            content,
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
            self.rebuild();
        }
    }

    pub fn set_tracks(&self, tracks: &[TrackInfo]) {
        let artists = build_artist_groups(tracks);
        let reset_filter = {
            let mut state = self.state.borrow_mut();
            state.artists = artists;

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
        rebuild_content(
            &self.content,
            &self.state,
            &self.on_filter_changed,
            self.ignore_articles_in_artist_sorting.get(),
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
) {
    while let Some(child) = content.first_child() {
        content.remove(&child);
    }

    let (artists, selected_artist, selected_album, expanded) = {
        let state = state.borrow();
        (
            state.artists.clone(),
            state.selected_artist.clone(),
            state.selected_album.clone(),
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

    let mut row_index = 0usize;
    let all_row = sidebar_row(row_index);
    row_index += 1;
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
        }
        callback_for_all(None, None);
        if let Some(content) = content_for_all.upgrade() {
            rebuild_content(
                &content,
                &state_for_all,
                &callback_for_all,
                ignore_articles_in_artist_sorting,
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

fn track_artist(track: &TrackInfo) -> &str {
    track
        .metadata
        .get("album_artist")
        .map(String::as_str)
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(track.artist.as_str())
}
