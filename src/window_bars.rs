use adw::gtk;
use adw::prelude::*;

pub(crate) const TOP_BAR_HEIGHT: i32 = 74;
pub(crate) const BAR_SIDE_INSET: i32 = 20;
pub(crate) const BAR_VERTICAL_INSET: i32 = 20;

/// Gives every window TopBar the same full-width, non-expanding geometry.
/// GTK size requests are minimum sizes; with the current centered children
/// (all naturally shorter than 74 px), the allocated height is exactly 74 px.
pub(crate) fn configure_top_bar(bar: &gtk::CenterBox) {
    bar.set_hexpand(true);
    bar.set_vexpand(false);
    bar.set_size_request(-1, TOP_BAR_HEIGHT);
}

/// BottomBars fill the available width and derive their height from their
/// children and the margins assigned to those children in Rust.
pub(crate) fn configure_bottom_bar(bar: &gtk::CenterBox) {
    bar.set_hexpand(true);
    bar.set_vexpand(false);
}

/// Uses the same horizontal and vertical centering for every window tab bar.
pub(crate) fn configure_stack_switcher(switcher: &gtk::StackSwitcher) {
    switcher.set_halign(gtk::Align::Center);
    switcher.set_valign(gtk::Align::Center);
}
