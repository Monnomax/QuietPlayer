mod app;
mod app_state;
mod main_bar;
mod media;
mod playback;
mod settings;
mod tool_bar;
mod tooltips;
mod track_list;

fn main() -> adw::glib::ExitCode {
    app::run()
}
