mod app;
mod app_state;
mod equalizer;
mod list_scrolling;
mod main_bar;
mod media;
mod mpris;
mod playback;
mod settings;
mod side_bar;
mod sidebar_template;
mod style;
mod tool_bar;
mod tooltips;
mod track_info;
mod track_list;
mod window_bars;

fn main() -> adw::glib::ExitCode {
    app::run()
}
