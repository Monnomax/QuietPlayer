mod app;
mod main_bar;
mod media;
mod playback;

fn main() -> adw::glib::ExitCode {
    app::run()
}
