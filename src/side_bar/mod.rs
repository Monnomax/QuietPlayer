use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use adw::glib;
use adw::gtk;
use adw::prelude::*;

use crate::media::library::TrackInfo;
use crate::media::library_stats::{LibraryStatsStore, TrackStats};
use crate::sidebar_template::{AudioTag, SidebarLevel, SidebarTemplate, SortDirection, TagFilter};
use crate::track_list::compare_tracks_for_sort_criteria_with_options;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SidebarMode {
    #[default]
    Template,
    Best,
    New,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum SidebarSelection {
    #[default]
    All,
    Tags(Vec<TagFilter>),
    Initial {
        tag: AudioTag,
        initial: String,
        ignore_articles: bool,
    },
    OrderedPaths(Vec<PathBuf>),
}

#[derive(Clone, Default)]
struct SidebarState {
    mode: SidebarMode,
    selected_special: Option<usize>,
    roots: Vec<SidebarNode>,
    selected_path: Vec<TagFilter>,
    selected_initial: Option<String>,
    expanded_paths: HashSet<String>,
    // Compatibility with the v1 app-state.ini representation. In the built-in
    // template these are the lower-case keys of expanded album artists.
    expanded_artists: HashSet<String>,
}

#[derive(Clone, Debug)]
pub struct NavigationState {
    // Legacy fields remain available so older app-state.ini data can be migrated.
    pub selected_artist: Option<String>,
    pub selected_album: Option<String>,
    pub selected_initial: Option<String>,
    pub expanded_artists: HashSet<String>,
    pub scroll_value: f64,
    pub(crate) selected_path: Vec<TagFilter>,
    pub(crate) expanded_paths: HashSet<String>,
    pub(crate) mode: SidebarMode,
    pub(crate) selected_special: Option<usize>,
}

impl NavigationState {
    pub(crate) fn from_legacy(
        selected_artist: Option<String>,
        selected_album: Option<String>,
        selected_initial: Option<String>,
        expanded_artists: HashSet<String>,
        scroll_value: f64,
    ) -> Self {
        Self {
            selected_artist,
            selected_album,
            selected_initial,
            expanded_artists,
            scroll_value,
            selected_path: Vec::new(),
            expanded_paths: HashSet::new(),
            mode: SidebarMode::Template,
            selected_special: None,
        }
    }
}

#[derive(Clone, Debug)]
struct SidebarNode {
    filter: TagFilter,
    label: String,
    children: Vec<SidebarNode>,
}

#[derive(Clone)]
pub struct SideBar {
    root: gtk::Box,
    scrolled: gtk::ScrolledWindow,
    content: gtk::Box,
    alphabet_search: gtk::FlowBox,
    alphabet_search_enabled: Rc<Cell<bool>>,
    state: Rc<RefCell<SidebarState>>,
    tracks: Rc<RefCell<Vec<TrackInfo>>>,
    template: Rc<RefCell<SidebarTemplate>>,
    on_filter_changed: Rc<dyn Fn(SidebarSelection)>,
    ignore_articles_in_artist_sorting: Rc<Cell<bool>>,
    library_stats: Arc<LibraryStatsStore>,
}

impl SideBar {
    pub fn new<F>(
        on_filter_changed: F,
        ignore_articles_in_artist_sorting: bool,
        alphabet_search_enabled: bool,
        library_stats: Arc<LibraryStatsStore>,
        wheel_scroll_rows: Rc<Cell<u32>>,
    ) -> Self
    where
        F: Fn(SidebarSelection) + 'static,
    {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.set_hexpand(false);
        root.set_vexpand(true);
        root.add_css_class("quiet-player-side-bar");

        let title = gtk::Label::new(Some("Фонотека"));
        title.set_xalign(0.0);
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
        separator.add_css_class("quiet-player-panel-separator");
        root.append(&separator);

        let scrolled = gtk::ScrolledWindow::new();
        scrolled.set_hexpand(true);
        scrolled.set_vexpand(true);
        scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

        let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
        content.set_hexpand(true);
        content.set_halign(gtk::Align::Fill);
        scrolled.set_child(Some(&content));
        crate::list_scrolling::install_wheel_scroll_controller(&scrolled, wheel_scroll_rows, 34.0);
        root.append(&scrolled);

        let side_bar = Self {
            root,
            scrolled,
            content,
            alphabet_search,
            alphabet_search_enabled: Rc::new(Cell::new(alphabet_search_enabled)),
            state: Rc::new(RefCell::new(SidebarState::default())),
            tracks: Rc::new(RefCell::new(Vec::new())),
            template: Rc::new(RefCell::new(SidebarTemplate::default())),
            on_filter_changed: Rc::new(on_filter_changed),
            ignore_articles_in_artist_sorting: Rc::new(Cell::new(
                ignore_articles_in_artist_sorting,
            )),
            library_stats,
        };
        side_bar.rebuild();
        side_bar
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    #[allow(dead_code)]
    pub fn template(&self) -> SidebarTemplate {
        self.template.borrow().clone()
    }

    /// Rebuilds the same generic tree for a different sequence of tags.
    /// This is the entry point used by the template manager in the next stage.
    #[allow(dead_code)]
    pub fn set_template(&self, template: SidebarTemplate) -> bool {
        if !template.validate() {
            return false;
        }
        let already_active = self.state.borrow().mode == SidebarMode::Template
            && *self.template.borrow() == template;
        if already_active {
            return true;
        }

        // quiet-player-sidebar-preserve-template-selection-v1
        // A direction-only edit changes ordering, not the selected tag path.
        let same_tag_hierarchy = self.state.borrow().mode == SidebarMode::Template
            && same_template_hierarchy(&*self.template.borrow(), &template);
        if same_tag_hierarchy {
            *self.template.borrow_mut() = template;
            self.rebuild_tree();
            self.update_title_visibility();
            self.rebuild();
            // Deliberately do not emit SidebarSelection::All: TrackList keeps
            // its current tag filter while AlphabetSearch keeps its selection.
            return true;
        }

        *self.template.borrow_mut() = template;
        {
            let mut state = self.state.borrow_mut();
            state.mode = SidebarMode::Template;
            state.selected_special = None;
            state.selected_path.clear();
            state.selected_initial = None;
            state.expanded_paths.clear();
            state.expanded_artists.clear();
        }
        self.rebuild_tree();
        self.update_title_visibility();
        self.rebuild();
        (self.on_filter_changed)(SidebarSelection::All);
        true
    }

    pub fn set_builtin_mode(&self, mode: SidebarMode) -> bool {
        if mode == SidebarMode::Template {
            return false;
        }
        if self.state.borrow().mode == mode {
            return true;
        }
        {
            let mut state = self.state.borrow_mut();
            state.mode = mode;
            state.selected_special = None;
            state.selected_path.clear();
            state.selected_initial = None;
            state.expanded_paths.clear();
            state.expanded_artists.clear();
        }
        self.update_title_visibility();
        self.rebuild();
        (self.on_filter_changed)(SidebarSelection::All);
        true
    }

    pub fn active_view_id(&self) -> String {
        match self.state.borrow().mode {
            SidebarMode::Template => self.template.borrow().id.clone(),
            SidebarMode::Best => "builtin-best".to_owned(),
            SidebarMode::New => "builtin-new".to_owned(),
        }
    }

    pub fn set_ignore_articles_in_artist_sorting(&self, enabled: bool) {
        if self.ignore_articles_in_artist_sorting.replace(enabled) != enabled {
            self.rebuild_tree();
            let selected_initial = self.state.borrow().selected_initial.clone();
            if let Some(selected_initial) =
                selected_initial.as_deref().filter(|value| *value != "*")
            {
                let tag = self.template.borrow().levels[0].tag;
                let ignore = enabled && tag.is_artist_name();
                let has_initial = self.state.borrow().roots.iter().any(|node| {
                    initial_for_value(tag, &node.filter.value, ignore).as_deref()
                        == Some(selected_initial)
                });
                if !has_initial {
                    self.state.borrow_mut().selected_initial = None;
                }
                self.rebuild();
                self.emit_current_selection();
            } else {
                self.rebuild();
            }
        }
    }

    pub fn set_alphabet_search_enabled(&self, enabled: bool) {
        if self.alphabet_search_enabled.replace(enabled) != enabled {
            let had_initial = !enabled && self.state.borrow().selected_initial.is_some();
            if !enabled {
                self.state.borrow_mut().selected_initial = None;
            }
            self.update_title_visibility();
            self.rebuild();
            if had_initial {
                self.emit_current_selection();
            }
        } else {
            self.update_title_visibility();
        }
    }

    pub fn capture_navigation_state(&self) -> NavigationState {
        let state = self.state.borrow();
        let selected_artist = state
            .selected_path
            .first()
            .filter(|filter| filter.tag.is_artist_name())
            .map(|filter| filter.value.clone());
        let selected_album = state
            .selected_path
            .iter()
            .find(|filter| filter.tag == AudioTag::Album)
            .map(|filter| filter.value.clone());

        NavigationState {
            selected_artist,
            selected_album,
            selected_initial: state.selected_initial.clone(),
            expanded_artists: state.expanded_artists.clone(),
            scroll_value: self.scrolled.vadjustment().value(),
            selected_path: state.selected_path.clone(),
            expanded_paths: state.expanded_paths.clone(),
            mode: state.mode,
            selected_special: state.selected_special,
        }
    }

    pub fn restore_navigation_state(&self, navigation: &NavigationState) {
        let selected_path = if navigation.selected_path.is_empty() {
            let mut legacy_path = Vec::new();
            if let Some(artist) = navigation.selected_artist.as_deref() {
                legacy_path.push(TagFilter::new(AudioTag::AlbumArtist, artist));
                if let Some(album) = navigation.selected_album.as_deref() {
                    legacy_path.push(TagFilter::new(AudioTag::Album, album));
                }
            }
            legacy_path
        } else {
            navigation.selected_path.clone()
        };

        let expanded_paths = if navigation.expanded_paths.is_empty() {
            navigation
                .expanded_artists
                .iter()
                .map(|artist| path_key(&[TagFilter::new(AudioTag::AlbumArtist, artist)]))
                .collect()
        } else {
            navigation.expanded_paths.clone()
        };

        {
            let mut state = self.state.borrow_mut();
            state.selected_path = selected_path.clone();
            state.selected_initial = navigation.selected_initial.clone();
            state.expanded_paths = expanded_paths;
            state.expanded_artists = navigation.expanded_artists.clone();
            state.mode = navigation.mode;
            state.selected_special = navigation.selected_special;
        }
        self.update_title_visibility();
        self.rebuild();
        self.emit_current_selection();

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

    pub fn clear_all_selections(&self) {
        let changed = {
            let mut state = self.state.borrow_mut();
            let changed = !state.selected_path.is_empty()
                || state.selected_initial.is_some()
                || state.selected_special.is_some();
            state.selected_path.clear();
            state.selected_initial = None;
            state.selected_special = None;
            changed
        };
        if changed {
            self.rebuild();
        }
        (self.on_filter_changed)(SidebarSelection::All);
    }

    pub fn set_tracks(&self, tracks: &[TrackInfo]) {
        *self.tracks.borrow_mut() = tracks.to_vec();
        self.rebuild_tree();

        let mode = self.state.borrow().mode;
        let mut selection_changed = false;
        if mode == SidebarMode::Template {
            let selected_path = self.state.borrow().selected_path.clone();
            let selection_exists = {
                let state = self.state.borrow();
                selected_path.is_empty() || find_node(&state.roots, &selected_path)
            };
            if !selection_exists {
                self.state.borrow_mut().selected_path.clear();
                selection_changed = true;
            }

            let initial = self.state.borrow().selected_initial.clone();
            if let Some(initial) = initial.as_deref().filter(|value| *value != "*") {
                let tag = self.template.borrow().levels[0].tag;
                let ignore = self.ignore_articles_in_artist_sorting.get() && tag.is_artist_name();
                let has_initial = self.state.borrow().roots.iter().any(|node| {
                    initial_for_value(tag, &node.filter.value, ignore).as_deref() == Some(initial)
                });
                if !has_initial {
                    self.state.borrow_mut().selected_initial = None;
                    selection_changed = true;
                }
            }
        }
        self.rebuild();
        if mode != SidebarMode::Template || selection_changed {
            self.emit_current_selection();
        }
    }

    fn rebuild_tree(&self) {
        let template = self.template.borrow().clone();
        let tracks = self.tracks.borrow();
        let refs = tracks.iter().collect::<Vec<_>>();
        let ignore = self.ignore_articles_in_artist_sorting.get();
        let roots = build_tree(&refs, &template.levels, 0, ignore);
        self.state.borrow_mut().roots = roots;
    }

    fn rebuild(&self) {
        let mode = self.state.borrow().mode;
        if mode == SidebarMode::Template {
            let template = self.template.borrow().clone();
            let ignore = self.ignore_articles_in_artist_sorting.get();
            rebuild_views(
                &self.content,
                &self.alphabet_search,
                &self.state,
                &self.on_filter_changed,
                &template,
                ignore,
                self.alphabet_search_enabled.get(),
            );
        } else {
            rebuild_special_content(
                &self.content,
                &self.alphabet_search,
                &self.state,
                &self.tracks,
                &self.library_stats,
                &self.on_filter_changed,
                mode,
            );
        }
    }

    fn emit_current_selection(&self) {
        let state = self.state.borrow();
        match state.mode {
            SidebarMode::Template => {
                if !state.selected_path.is_empty() {
                    (self.on_filter_changed)(SidebarSelection::Tags(state.selected_path.clone()));
                } else if let Some(initial) = state
                    .selected_initial
                    .as_deref()
                    .filter(|value| *value != "*")
                {
                    if let Some(tag) = self.template.borrow().levels.first().map(|level| level.tag)
                    {
                        (self.on_filter_changed)(SidebarSelection::Initial {
                            tag,
                            initial: initial.to_owned(),
                            ignore_articles: self.ignore_articles_in_artist_sorting.get()
                                && tag.is_artist_name(),
                        });
                    } else {
                        (self.on_filter_changed)(SidebarSelection::All);
                    }
                } else {
                    (self.on_filter_changed)(SidebarSelection::All);
                }
            }
            mode => {
                if let Some(index) = state.selected_special {
                    let tracks = self.tracks.borrow();
                    let stats = self.library_stats.snapshot();
                    let paths = ordered_special_paths(mode, index, &tracks, &stats);
                    (self.on_filter_changed)(SidebarSelection::OrderedPaths(paths));
                } else {
                    (self.on_filter_changed)(SidebarSelection::All);
                }
            }
        }
    }

    pub fn refresh_library_stats(&self) {
        if self.state.borrow().mode == SidebarMode::Template {
            return;
        }
        self.rebuild();
        self.emit_current_selection();
    }

    fn update_title_visibility(&self) {
        let mode = self.state.borrow().mode;
        let hide_title = mode == SidebarMode::Template
            && self.alphabet_search_enabled.get()
            && self
                .template
                .borrow()
                .levels
                .first()
                .is_some_and(|level| level.tag.supports_alphabet_search());
        let mut child = self.root.first_child();
        while let Some(widget) = child {
            let next = widget.next_sibling();
            if widget.has_css_class("quiet-player-sidebar-title") {
                widget.set_visible(!hide_title);
                break;
            }
            child = next;
        }
    }
}

fn same_template_hierarchy(current: &SidebarTemplate, next: &SidebarTemplate) -> bool {
    current.levels.len() == next.levels.len()
        && current
            .levels
            .iter()
            .zip(&next.levels)
            .all(|(current, next)| current.tag == next.tag)
}

// quiet-player-sidebar-metadata-sort-v1
fn build_tree<'a>(
    tracks: &[&'a TrackInfo],
    levels: &[SidebarLevel],
    depth: usize,
    ignore_articles_in_artist_sorting: bool,
) -> Vec<SidebarNode> {
    let Some(level) = levels.get(depth).copied() else {
        return Vec::new();
    };

    let mut groups = HashMap::<String, (String, Vec<&TrackInfo>)>::new();
    for track in tracks {
        let value = level
            .tag
            .value_for(track)
            .unwrap_or_default()
            .trim()
            .to_owned();
        let key = value.to_lowercase();
        groups
            .entry(key)
            .or_insert_with(|| (value.clone(), Vec::new()))
            .1
            .push(track);
    }

    // Album and Title are ordered by the same metadata keys as TrackList.
    // Other tags retain their normal value/artist-name comparison.
    let sort_column = match level.tag {
        AudioTag::Album => Some("album"),
        AudioTag::Title => Some("title"),
        _ => None,
    };
    // Choose a stable representative for every group using the ascending
    // TrackList key. The current level direction is applied only when groups
    // are compared with one another.
    let representative_criteria = sort_column.map(|column| vec![(column.to_owned(), true)]);
    let ordering_criteria = sort_column.map(|column| {
        vec![(
            column.to_owned(),
            level.direction == SortDirection::Ascending,
        )]
    });
    let mut groups = groups
        .into_values()
        .map(|(value, members)| {
            let representative = representative_criteria.as_ref().and_then(|criteria| {
                members.iter().copied().min_by(|left, right| {
                    compare_tracks_for_sort_criteria_with_options(
                        left,
                        right,
                        criteria,
                        ignore_articles_in_artist_sorting,
                    )
                })
            });
            (value, members, representative)
        })
        .collect::<Vec<_>>();

    let ignore_articles = ignore_articles_in_artist_sorting && level.tag.is_artist_name();
    groups.sort_by(
        |(left_value, _, left_track), (right_value, _, right_track)| match (
            *left_track,
            *right_track,
            ordering_criteria.as_ref(),
        ) {
            (Some(left), Some(right), Some(criteria)) => {
                compare_tracks_for_sort_criteria_with_options(
                    left,
                    right,
                    criteria,
                    ignore_articles_in_artist_sorting,
                )
            }
            _ => {
                let order = level
                    .tag
                    .compare_values(left_value, right_value, ignore_articles);
                match level.direction {
                    SortDirection::Ascending => order,
                    SortDirection::Descending => order.reverse(),
                }
            }
        },
    );

    let nodes = groups
        .into_iter()
        .map(|(value, members, _representative)| SidebarNode {
            label: if value.is_empty() {
                level.tag.unknown_label().to_owned()
            } else {
                value.clone()
            },
            filter: TagFilter::new(level.tag, value),
            children: build_tree(
                &members,
                levels,
                depth + 1,
                ignore_articles_in_artist_sorting,
            ),
        })
        .collect::<Vec<_>>();

    nodes
}

fn find_node(nodes: &[SidebarNode], path: &[TagFilter]) -> bool {
    let Some((head, tail)) = path.split_first() else {
        return true;
    };
    nodes
        .iter()
        .find(|node| {
            node.filter.tag == head.tag && node.filter.value.eq_ignore_ascii_case(&head.value)
        })
        .is_some_and(|node| tail.is_empty() || find_node(&node.children, tail))
}

fn path_key(path: &[TagFilter]) -> String {
    let mut key = String::new();
    for filter in path {
        key.push_str(filter.tag.id());
        key.push(':');
        for byte in filter.value.to_lowercase().as_bytes() {
            key.push_str(&format!("{byte:02x}"));
        }
        key.push('/');
    }
    key
}

fn rebuild_views(
    content: &gtk::Box,
    alphabet_search: &gtk::FlowBox,
    state: &Rc<RefCell<SidebarState>>,
    on_filter_changed: &Rc<dyn Fn(SidebarSelection)>,
    template: &SidebarTemplate,
    ignore_articles_in_artist_sorting: bool,
    alphabet_search_enabled: bool,
) {
    rebuild_alphabet_search(
        alphabet_search,
        content,
        state,
        on_filter_changed,
        template,
        ignore_articles_in_artist_sorting,
        alphabet_search_enabled,
    );
    rebuild_content(
        content,
        alphabet_search,
        state,
        on_filter_changed,
        template,
        ignore_articles_in_artist_sorting,
        alphabet_search_enabled,
    );
}

fn rebuild_content(
    content: &gtk::Box,
    alphabet_search: &gtk::FlowBox,
    state: &Rc<RefCell<SidebarState>>,
    on_filter_changed: &Rc<dyn Fn(SidebarSelection)>,
    template: &SidebarTemplate,
    ignore_articles_in_artist_sorting: bool,
    alphabet_search_enabled: bool,
) {
    while let Some(child) = content.first_child() {
        content.remove(&child);
    }

    let (roots, selected_path, selected_initial, expanded_paths) = {
        let state = state.borrow();
        (
            state.roots.clone(),
            state.selected_path.clone(),
            state.selected_initial.clone(),
            state.expanded_paths.clone(),
        )
    };
    let supports_alphabet = template
        .levels
        .first()
        .is_some_and(|level| level.tag.supports_alphabet_search());
    let show_alphabet = alphabet_search_enabled && supports_alphabet;

    let all_row = sidebar_row(0);
    all_row.set_visible(!show_alphabet);
    if selected_path.is_empty() {
        all_row.add_css_class("quiet-player-sidebar-item-selected");
    }
    let all_button = sidebar_item_button("Усі треки", 0);
    let state_for_all = Rc::clone(state);
    let content_for_all = content.downgrade();
    let alphabet_for_all = alphabet_search.downgrade();
    let callback_for_all = Rc::clone(on_filter_changed);
    let template_for_all = template.clone();
    all_button.connect_clicked(move |_| {
        {
            let mut state = state_for_all.borrow_mut();
            state.selected_path.clear();
            state.selected_initial = None;
        }
        callback_for_all(SidebarSelection::All);
        if let (Some(content), Some(alphabet)) =
            (content_for_all.upgrade(), alphabet_for_all.upgrade())
        {
            rebuild_views(
                &content,
                &alphabet,
                &state_for_all,
                &callback_for_all,
                &template_for_all,
                ignore_articles_in_artist_sorting,
                alphabet_search_enabled,
            );
        }
    });
    all_row.append(&all_button);
    content.append(&all_row);

    let mut row_index = 1usize;
    let mut parent_path = Vec::new();
    append_tree_nodes(
        content,
        alphabet_search,
        &roots,
        0,
        &mut parent_path,
        &mut row_index,
        &selected_path,
        selected_initial.as_deref(),
        &expanded_paths,
        state,
        on_filter_changed,
        template,
        ignore_articles_in_artist_sorting,
        alphabet_search_enabled,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_tree_nodes(
    content: &gtk::Box,
    alphabet_search: &gtk::FlowBox,
    nodes: &[SidebarNode],
    depth: usize,
    parent_path: &mut Vec<TagFilter>,
    row_index: &mut usize,
    selected_path: &[TagFilter],
    selected_initial: Option<&str>,
    expanded_paths: &HashSet<String>,
    state: &Rc<RefCell<SidebarState>>,
    on_filter_changed: &Rc<dyn Fn(SidebarSelection)>,
    template: &SidebarTemplate,
    ignore_articles_in_artist_sorting: bool,
    alphabet_search_enabled: bool,
) {
    for node in nodes {
        if depth == 0 {
            if let Some(initial) = selected_initial.filter(|value| *value != "*") {
                let tag = template.levels[0].tag;
                let ignore = ignore_articles_in_artist_sorting && tag.is_artist_name();
                if initial_for_value(tag, &node.filter.value, ignore).as_deref() != Some(initial) {
                    continue;
                }
            }
        }

        parent_path.push(node.filter.clone());
        let current_path = parent_path.clone();
        let key = path_key(&current_path);
        let is_expanded = expanded_paths.contains(&key);

        let row = sidebar_row(*row_index);
        *row_index += 1;
        if depth == 0 {
            row.add_css_class("quiet-player-sidebar-artist-row");
        }
        if current_path == selected_path {
            row.add_css_class("quiet-player-sidebar-item-selected");
        }

        let button = sidebar_item_button(&node.label, (depth as i32) * 18);
        button.set_hexpand(true);
        if depth > 0 {
            button.add_css_class("quiet-player-sidebar-album");
        }
        let state_for_item = Rc::clone(state);
        let content_for_item = content.downgrade();
        let alphabet_for_item = alphabet_search.downgrade();
        let callback_for_item = Rc::clone(on_filter_changed);
        let template_for_item = template.clone();
        let click_path = current_path.clone();
        button.connect_clicked(move |_| {
            state_for_item.borrow_mut().selected_path = click_path.clone();
            callback_for_item(SidebarSelection::Tags(click_path.clone()));
            if let (Some(content), Some(alphabet)) =
                (content_for_item.upgrade(), alphabet_for_item.upgrade())
            {
                rebuild_views(
                    &content,
                    &alphabet,
                    &state_for_item,
                    &callback_for_item,
                    &template_for_item,
                    ignore_articles_in_artist_sorting,
                    alphabet_search_enabled,
                );
            }
        });
        row.append(&button);

        if !node.children.is_empty() {
            let disclosure = gtk::Button::new();
            disclosure.set_child(Some(&sidebar_disclosure_icon(is_expanded)));
            disclosure.set_focusable(false);
            disclosure.set_has_frame(false);
            disclosure.add_css_class("flat");
            disclosure.add_css_class("quiet-player-sidebar-disclosure");
            let state_for_disclosure = Rc::clone(state);
            let content_for_disclosure = content.downgrade();
            let alphabet_for_disclosure = alphabet_search.downgrade();
            let callback_for_disclosure = Rc::clone(on_filter_changed);
            let template_for_disclosure = template.clone();
            let disclosure_key = key.clone();
            let root_value = node.filter.value.to_lowercase();
            let is_root = depth == 0;
            disclosure.connect_clicked(move |_| {
                {
                    let mut state = state_for_disclosure.borrow_mut();
                    if state.expanded_paths.remove(&disclosure_key) {
                        if is_root {
                            state.expanded_artists.remove(&root_value);
                        }
                    } else {
                        state.expanded_paths.insert(disclosure_key.clone());
                        if is_root {
                            state.expanded_artists.insert(root_value.clone());
                        }
                    }
                }
                if let (Some(content), Some(alphabet)) = (
                    content_for_disclosure.upgrade(),
                    alphabet_for_disclosure.upgrade(),
                ) {
                    rebuild_views(
                        &content,
                        &alphabet,
                        &state_for_disclosure,
                        &callback_for_disclosure,
                        &template_for_disclosure,
                        ignore_articles_in_artist_sorting,
                        alphabet_search_enabled,
                    );
                }
            });
            row.append(&disclosure);
        }
        content.append(&row);

        if is_expanded {
            append_tree_nodes(
                content,
                alphabet_search,
                &node.children,
                depth + 1,
                parent_path,
                row_index,
                selected_path,
                None,
                expanded_paths,
                state,
                on_filter_changed,
                template,
                ignore_articles_in_artist_sorting,
                alphabet_search_enabled,
            );
        }
        parent_path.pop();
    }
}

fn ordered_special_paths(
    mode: SidebarMode,
    index: usize,
    tracks: &[TrackInfo],
    stats: &HashMap<PathBuf, TrackStats>,
) -> Vec<PathBuf> {
    match mode {
        SidebarMode::Template => Vec::new(),
        SidebarMode::Best => {
            let limits = [10_usize, 20, 50, 100];
            let Some(limit) = limits.get(index).copied() else {
                return Vec::new();
            };
            let mut ranked: Vec<_> = tracks
                .iter()
                .filter_map(|track| {
                    let count = stats
                        .get(&track.path)
                        .map(|value| value.play_count)
                        .unwrap_or(0);
                    (count > 0).then_some((track, count))
                })
                .collect();
            ranked.sort_by(|(left, left_count), (right, right_count)| {
                right_count
                    .cmp(left_count)
                    .then_with(|| left.title.to_lowercase().cmp(&right.title.to_lowercase()))
                    .then_with(|| left.path.cmp(&right.path))
            });
            ranked
                .into_iter()
                .take(limit)
                .map(|(track, _)| track.path.clone())
                .collect()
        }
        SidebarMode::New => {
            let windows = [10_u64, 20, 50, 100];
            let Some(days) = windows.get(index).copied() else {
                return Vec::new();
            };
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let cutoff = now.saturating_sub(days.saturating_mul(86_400));
            let mut recent: Vec<_> = tracks
                .iter()
                .filter_map(|track| {
                    let added = stats.get(&track.path)?.added_at_unix;
                    (added >= cutoff).then_some((track, added))
                })
                .collect();
            recent.sort_by(|(left, left_added), (right, right_added)| {
                right_added
                    .cmp(left_added)
                    .then_with(|| left.title.to_lowercase().cmp(&right.title.to_lowercase()))
                    .then_with(|| left.path.cmp(&right.path))
            });
            recent
                .into_iter()
                .map(|(track, _)| track.path.clone())
                .collect()
        }
    }
}

fn rebuild_special_content(
    content: &gtk::Box,
    alphabet_search: &gtk::FlowBox,
    state: &Rc<RefCell<SidebarState>>,
    tracks: &Rc<RefCell<Vec<TrackInfo>>>,
    library_stats: &Arc<LibraryStatsStore>,
    on_filter_changed: &Rc<dyn Fn(SidebarSelection)>,
    mode: SidebarMode,
) {
    while let Some(child) = content.first_child() {
        content.remove(&child);
    }
    alphabet_search.set_visible(false);

    let labels: [&str; 4] = match mode {
        SidebarMode::Best => ["Топ 10", "Топ 20", "Топ 50", "Топ 100"],
        SidebarMode::New => [
            "За останні 10 днів",
            "За останні 20 днів",
            "За останні 50 днів",
            "За останні 100 днів",
        ],
        SidebarMode::Template => return,
    };
    let selected = state.borrow().selected_special;

    for (index, label) in labels.iter().enumerate() {
        let row = sidebar_row(index);
        row.add_css_class("quiet-player-sidebar-artist-row");
        if selected == Some(index) {
            row.add_css_class("quiet-player-sidebar-item-selected");
        }
        let button = sidebar_item_button(label, 0);
        button.set_hexpand(true);
        let state_for_select = Rc::clone(state);
        let tracks_for_select = Rc::clone(tracks);
        let stats_for_select = Arc::clone(library_stats);
        let callback_for_select = Rc::clone(on_filter_changed);
        let content_for_select = content.downgrade();
        let alphabet_for_select = alphabet_search.downgrade();
        let label_mode = mode;
        button.connect_clicked(move |_| {
            state_for_select.borrow_mut().selected_special = Some(index);
            let track_snapshot = tracks_for_select.borrow();
            let stats_snapshot = stats_for_select.snapshot();
            let paths = ordered_special_paths(label_mode, index, &track_snapshot, &stats_snapshot);
            callback_for_select(SidebarSelection::OrderedPaths(paths));
            if let (Some(content), Some(alphabet)) =
                (content_for_select.upgrade(), alphabet_for_select.upgrade())
            {
                rebuild_special_content(
                    &content,
                    &alphabet,
                    &state_for_select,
                    &tracks_for_select,
                    &stats_for_select,
                    &callback_for_select,
                    label_mode,
                );
            }
        });
        row.append(&button);
        content.append(&row);
    }
}

fn sidebar_row(position: usize) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    row.set_hexpand(true);
    row.set_halign(gtk::Align::Fill);
    row.set_vexpand(false);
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

fn initial_for_value(tag: AudioTag, value: &str, ignore_articles: bool) -> Option<String> {
    if value.trim().is_empty() {
        Some("!".to_owned())
    } else {
        crate::track_list::artist_initial_for_sort(value, ignore_articles && tag.is_artist_name())
    }
}

fn available_initials(roots: &[SidebarNode], tag: AudioTag, ignore_articles: bool) -> Vec<String> {
    let mut initials = vec!["*".to_owned()];
    let mut regular = BTreeSet::new();
    let mut has_unknown = false;
    for node in roots {
        if let Some(initial) = initial_for_value(
            tag,
            &node.filter.value,
            ignore_articles && tag.is_artist_name(),
        ) {
            if initial == "!" {
                has_unknown = true;
            } else {
                regular.insert(initial);
            }
        }
    }
    if has_unknown {
        initials.push("!".to_owned());
    }
    initials.extend(regular);
    initials
}

fn rebuild_alphabet_search(
    alphabet_search: &gtk::FlowBox,
    content: &gtk::Box,
    state: &Rc<RefCell<SidebarState>>,
    on_filter_changed: &Rc<dyn Fn(SidebarSelection)>,
    template: &SidebarTemplate,
    ignore_articles_in_artist_sorting: bool,
    enabled: bool,
) {
    while let Some(child) = alphabet_search.first_child() {
        alphabet_search.remove(&child);
    }

    let Some(first_level) = template.levels.first() else {
        alphabet_search.set_visible(false);
        return;
    };
    let tag = first_level.tag;
    if !enabled || !tag.supports_alphabet_search() {
        alphabet_search.set_visible(false);
        return;
    }

    let (roots, selected_initial, selected_path) = {
        let state = state.borrow();
        (
            state.roots.clone(),
            state.selected_initial.clone(),
            state.selected_path.clone(),
        )
    };
    let ignore = ignore_articles_in_artist_sorting && tag.is_artist_name();
    let initials = available_initials(&roots, tag, ignore);
    alphabet_search.set_visible(true);

    for initial in initials {
        let letter = gtk::Label::new(Some(&initial));
        letter.set_halign(gtk::Align::Center);
        letter.set_valign(gtk::Align::Center);
        letter.set_can_target(true);
        letter.set_focusable(false);
        letter.add_css_class("quiet-player-alphabet-search-letter");
        let is_selected = if initial == "*" {
            selected_initial.as_deref() == Some("*")
                || (selected_initial.is_none() && selected_path.is_empty())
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
        let alphabet_for_letter = alphabet_search.downgrade();
        let callback_for_letter = Rc::clone(on_filter_changed);
        let template_for_letter = template.clone();
        let initial_for_letter = initial.clone();
        click.connect_released(move |_, _, _, _| {
            if initial_for_letter == "*" {
                {
                    let mut state = state_for_letter.borrow_mut();
                    state.selected_path.clear();
                    state.selected_initial = Some("*".to_owned());
                }
                callback_for_letter(SidebarSelection::All);
            } else {
                {
                    let mut state = state_for_letter.borrow_mut();
                    state.selected_path.clear();
                    state.selected_initial = Some(initial_for_letter.clone());
                    state.expanded_paths.clear();
                    state.expanded_artists.clear();
                }
                if let Some(tag) = template_for_letter.levels.first().map(|level| level.tag) {
                    callback_for_letter(SidebarSelection::Initial {
                        tag,
                        initial: initial_for_letter.clone(),
                        ignore_articles: ignore_articles_in_artist_sorting && tag.is_artist_name(),
                    });
                } else {
                    callback_for_letter(SidebarSelection::All);
                }
            }

            if let (Some(content), Some(alphabet)) =
                (content_for_letter.upgrade(), alphabet_for_letter.upgrade())
            {
                rebuild_views(
                    &content,
                    &alphabet,
                    &state_for_letter,
                    &callback_for_letter,
                    &template_for_letter,
                    ignore_articles_in_artist_sorting,
                    enabled,
                );
            }
        });
        letter.add_controller(click);
        alphabet_search.append(&letter);
    }
}

#[cfg(test)]
mod builtin_sidebar_tests {
    use super::{ordered_special_paths, SidebarMode};
    use crate::media::library::TrackInfo;
    use crate::media::library_stats::TrackStats;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn track(name: &str) -> TrackInfo {
        TrackInfo {
            path: PathBuf::from(format!("/music/{name}.flac")),
            title: name.to_owned(),
            artist: "Artist".to_owned(),
            album: "Album".to_owned(),
            track_number: None,
            disc_number: None,
            metadata: HashMap::new(),
            duration: "3:00".to_owned(),
        }
    }

    #[test]
    fn best_mode_ranks_by_play_count_and_applies_top_limit() {
        let tracks = vec![track("A"), track("B"), track("C")];
        let stats = HashMap::from([
            (
                tracks[0].path.clone(),
                TrackStats {
                    play_count: 2,
                    added_at_unix: 0,
                },
            ),
            (
                tracks[1].path.clone(),
                TrackStats {
                    play_count: 9,
                    added_at_unix: 0,
                },
            ),
            (
                tracks[2].path.clone(),
                TrackStats {
                    play_count: 5,
                    added_at_unix: 0,
                },
            ),
        ]);
        assert_eq!(
            ordered_special_paths(SidebarMode::Best, 0, &tracks, &stats),
            vec![
                tracks[1].path.clone(),
                tracks[2].path.clone(),
                tracks[0].path.clone()
            ]
        );
    }

    #[test]
    fn best_mode_omits_tracks_that_have_never_been_played() {
        let tracks = vec![track("A"), track("B")];
        let stats = HashMap::from([(
            tracks[0].path.clone(),
            TrackStats {
                play_count: 1,
                added_at_unix: 0,
            },
        )]);
        assert_eq!(
            ordered_special_paths(SidebarMode::Best, 3, &tracks, &stats),
            vec![tracks[0].path.clone()]
        );
    }

    #[test]
    fn new_mode_uses_inclusive_day_windows_and_newest_first_order() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let tracks = vec![track("five"), track("fifteen"), track("twenty_five")];
        let stats = HashMap::from([
            (
                tracks[0].path.clone(),
                TrackStats {
                    play_count: 0,
                    added_at_unix: now - 5 * 86_400,
                },
            ),
            (
                tracks[1].path.clone(),
                TrackStats {
                    play_count: 0,
                    added_at_unix: now - 15 * 86_400,
                },
            ),
            (
                tracks[2].path.clone(),
                TrackStats {
                    play_count: 0,
                    added_at_unix: now - 25 * 86_400,
                },
            ),
        ]);
        assert_eq!(
            ordered_special_paths(SidebarMode::New, 0, &tracks, &stats),
            vec![tracks[0].path.clone()]
        );
        assert_eq!(
            ordered_special_paths(SidebarMode::New, 1, &tracks, &stats),
            vec![tracks[0].path.clone(), tracks[1].path.clone()]
        );
        assert_eq!(
            ordered_special_paths(SidebarMode::New, 2, &tracks, &stats),
            vec![
                tracks[0].path.clone(),
                tracks[1].path.clone(),
                tracks[2].path.clone()
            ]
        );
    }
}

#[cfg(test)]
mod metadata_sorting_tests {
    use super::build_tree;
    use crate::media::library::TrackInfo;
    use crate::sidebar_template::{AudioTag, SidebarLevel, SortDirection};
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn track(
        title: &str,
        album: &str,
        track_number: Option<u32>,
        disc_number: Option<u32>,
        year: Option<&str>,
    ) -> TrackInfo {
        let mut metadata = HashMap::new();
        if let Some(year) = year {
            metadata.insert("year_date".to_owned(), year.to_owned());
        }
        TrackInfo {
            path: PathBuf::from(format!("/music/{title}.flac")),
            title: title.to_owned(),
            artist: "Artist".to_owned(),
            album: album.to_owned(),
            track_number,
            disc_number,
            metadata,
            duration: "3:00".to_owned(),
        }
    }

    fn labels(nodes: &[super::SidebarNode]) -> Vec<String> {
        nodes.iter().map(|node| node.label.clone()).collect()
    }

    #[test]
    fn album_nodes_follow_release_year_and_keep_undated_albums_last() {
        let tracks = vec![
            track(
                "New release",
                "A Newer Album",
                Some(1),
                Some(1),
                Some("2010"),
            ),
            track(
                "Old release",
                "Z Older Album",
                Some(1),
                Some(1),
                Some("1980"),
            ),
            track(
                "Unknown year",
                "M Album Without Year",
                Some(1),
                Some(1),
                None,
            ),
        ];
        let refs = tracks.iter().collect::<Vec<_>>();

        let ascending = build_tree(
            &refs,
            &[SidebarLevel::new(AudioTag::Album, SortDirection::Ascending)],
            0,
            false,
        );
        assert_eq!(
            labels(&ascending),
            vec!["Z Older Album", "A Newer Album", "M Album Without Year"]
        );

        let descending = build_tree(
            &refs,
            &[SidebarLevel::new(
                AudioTag::Album,
                SortDirection::Descending,
            )],
            0,
            false,
        );
        assert_eq!(
            labels(&descending),
            vec!["A Newer Album", "Z Older Album", "M Album Without Year"]
        );
    }

    #[test]
    fn title_nodes_follow_disc_and_track_numbers_not_title_text() {
        let tracks = vec![
            track("Alpha track ten", "Album", Some(10), Some(1), None),
            track("Zulu track two", "Album", Some(2), Some(1), None),
            track("Beta disc two track one", "Album", Some(1), Some(2), None),
            track("Middle without number", "Album", None, Some(1), None),
        ];
        let refs = tracks.iter().collect::<Vec<_>>();

        let ascending = build_tree(
            &refs,
            &[SidebarLevel::new(AudioTag::Title, SortDirection::Ascending)],
            0,
            false,
        );
        assert_eq!(
            labels(&ascending),
            vec![
                "Zulu track two",
                "Alpha track ten",
                "Middle without number",
                "Beta disc two track one",
            ]
        );

        let descending = build_tree(
            &refs,
            &[SidebarLevel::new(
                AudioTag::Title,
                SortDirection::Descending,
            )],
            0,
            false,
        );
        assert_eq!(
            labels(&descending),
            vec![
                "Beta disc two track one",
                "Alpha track ten",
                "Zulu track two",
                "Middle without number",
            ]
        );
    }
}

#[cfg(test)]
mod tree_tests {
    use super::{build_tree, find_node};
    use crate::media::library::TrackInfo;
    use crate::sidebar_template::{AudioTag, SidebarTemplate, TagFilter};
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn track(genre: &str, artist: &str, album: &str) -> TrackInfo {
        let mut metadata = HashMap::new();
        metadata.insert("genre".to_owned(), genre.to_owned());
        metadata.insert("album_artist".to_owned(), artist.to_owned());
        TrackInfo {
            path: PathBuf::from(format!("/music/{artist}/{album}.flac")),
            title: album.to_owned(),
            artist: artist.to_owned(),
            album: album.to_owned(),
            track_number: Some(1),
            disc_number: Some(1),
            metadata,
            duration: "3:00".to_owned(),
        }
    }

    #[test]
    fn recursive_tree_supports_three_or_more_arbitrary_tag_levels() {
        let tracks = vec![
            track("Rock", "Coldplay", "Parachutes"),
            track("Rock", "Coldplay", "Viva la Vida"),
            track("Jazz", "Miles Davis", "Kind of Blue"),
        ];
        let refs = tracks.iter().collect::<Vec<_>>();
        let mut template = SidebarTemplate::default();
        template.levels = vec![
            super::SidebarLevel::new(AudioTag::Genre, super::SortDirection::Ascending),
            super::SidebarLevel::new(AudioTag::AlbumArtist, super::SortDirection::Ascending),
            super::SidebarLevel::new(AudioTag::Album, super::SortDirection::Ascending),
        ];
        let nodes = build_tree(&refs, &template.levels, 0, false);
        assert_eq!(nodes.len(), 2);
        let rock = nodes
            .iter()
            .find(|node| node.filter.value == "Rock")
            .expect("Rock root node must exist");
        assert_eq!(rock.filter.tag, AudioTag::Genre);
        assert_eq!(rock.children[0].filter.tag, AudioTag::AlbumArtist);
        assert_eq!(rock.children[0].children.len(), 2);
        assert!(find_node(
            &nodes,
            &[
                TagFilter::new(AudioTag::Genre, "Rock"),
                TagFilter::new(AudioTag::AlbumArtist, "Coldplay"),
                TagFilter::new(AudioTag::Album, "Parachutes"),
            ]
        ));
    }

    #[test]
    fn descending_sort_is_applied_independently_at_each_level() {
        let tracks = vec![track("Alternative", "A", "One"), track("Rock", "B", "Two")];
        let refs = tracks.iter().collect::<Vec<_>>();
        let levels = [super::SidebarLevel::new(
            AudioTag::Genre,
            super::SortDirection::Descending,
        )];
        let nodes = build_tree(&refs, &levels, 0, false);
        assert_eq!(nodes[0].filter.value, "Rock");
    }
}

#[cfg(test)]
mod template_hierarchy_tests {
    use super::same_template_hierarchy;
    use crate::sidebar_template::{AudioTag, SidebarLevel, SidebarTemplate, SortDirection};

    fn template(levels: Vec<SidebarLevel>) -> SidebarTemplate {
        SidebarTemplate {
            id: "test-template".to_owned(),
            name: "Test template".to_owned(),
            levels,
        }
    }

    #[test]
    fn sort_direction_change_keeps_the_same_tag_hierarchy() {
        let current = template(vec![
            SidebarLevel::new(AudioTag::AlbumArtist, SortDirection::Ascending),
            SidebarLevel::new(AudioTag::Album, SortDirection::Ascending),
        ]);
        let updated = template(vec![
            SidebarLevel::new(AudioTag::AlbumArtist, SortDirection::Descending),
            SidebarLevel::new(AudioTag::Album, SortDirection::Descending),
        ]);
        assert!(same_template_hierarchy(&current, &updated));
    }

    #[test]
    fn changing_tag_order_is_a_different_hierarchy() {
        let current = template(vec![
            SidebarLevel::new(AudioTag::AlbumArtist, SortDirection::Ascending),
            SidebarLevel::new(AudioTag::Album, SortDirection::Ascending),
        ]);
        let updated = template(vec![
            SidebarLevel::new(AudioTag::Album, SortDirection::Ascending),
            SidebarLevel::new(AudioTag::AlbumArtist, SortDirection::Ascending),
        ]);
        assert!(!same_template_hierarchy(&current, &updated));
    }
}
