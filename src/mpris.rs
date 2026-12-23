use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use adw::gio;
use adw::gio::prelude::*;
use adw::glib;
use adw::glib::variant::{ObjectPath, ToVariant};

use crate::media::artwork::extract_album_art;
use crate::media::metadata::read_track_metadata;
use crate::playback::{PlaybackController, PlaybackSnapshot, RepeatMode};

const BUS_NAME: &str = "org.mpris.MediaPlayer2.quiet_player";
const OBJECT_PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT_INTERFACE: &str = "org.mpris.MediaPlayer2";
const PLAYER_INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
const NO_TRACK_ID: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
const DESKTOP_ENTRY: &str = "org.example.QuietPlayer";

const INTROSPECTION_XML: &str = r#"
<node>
  <interface name="org.mpris.MediaPlayer2">
    <method name="Raise" />
    <method name="Quit" />
    <property name="CanQuit" type="b" access="read" />
    <property name="CanRaise" type="b" access="read" />
    <property name="HasTrackList" type="b" access="read" />
    <property name="Identity" type="s" access="read" />
    <property name="DesktopEntry" type="s" access="read" />
    <property name="SupportedUriSchemes" type="as" access="read" />
    <property name="SupportedMimeTypes" type="as" access="read" />
  </interface>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="Next" />
    <method name="Previous" />
    <method name="Pause" />
    <method name="PlayPause" />
    <method name="Stop" />
    <method name="Play" />
    <method name="Seek">
      <arg name="Offset" type="x" direction="in" />
    </method>
    <method name="SetPosition">
      <arg name="TrackId" type="o" direction="in" />
      <arg name="Position" type="x" direction="in" />
    </method>
    <method name="OpenUri">
      <arg name="Uri" type="s" direction="in" />
    </method>
    <signal name="Seeked">
      <arg name="Position" type="x" />
    </signal>
    <property name="PlaybackStatus" type="s" access="read" />
    <property name="LoopStatus" type="s" access="readwrite" />
    <property name="Rate" type="d" access="readwrite" />
    <property name="Shuffle" type="b" access="readwrite" />
    <property name="Metadata" type="a{sv}" access="read" />
    <property name="Volume" type="d" access="readwrite" />
    <property name="Position" type="x" access="read" />
    <property name="MinimumRate" type="d" access="read" />
    <property name="MaximumRate" type="d" access="read" />
    <property name="CanGoNext" type="b" access="read" />
    <property name="CanGoPrevious" type="b" access="read" />
    <property name="CanPlay" type="b" access="read" />
    <property name="CanPause" type="b" access="read" />
    <property name="CanSeek" type="b" access="read" />
    <property name="CanControl" type="b" access="read" />
  </interface>
</node>
"#;

#[derive(Clone, PartialEq)]
struct MprisTrack {
    id: String,
    path: PathBuf,
    title: String,
    artist: String,
    album: String,
    track_number: Option<u32>,
    uri: String,
    art_uri: Option<String>,
}

#[derive(Clone, PartialEq)]
struct MprisData {
    snapshot: PlaybackSnapshot,
    track: Option<MprisTrack>,
    can_navigate: bool,
}

impl MprisData {
    fn playback_status(&self) -> &'static str {
        if self.track.is_none() || self.snapshot.is_stopped {
            "Stopped"
        } else if self.snapshot.is_playing {
            "Playing"
        } else if self.snapshot.is_paused {
            "Paused"
        } else {
            "Stopped"
        }
    }

    fn metadata_variant(&self) -> glib::Variant {
        let dict = glib::VariantDict::new(None);
        let id = self
            .track
            .as_ref()
            .map(|track| track.id.as_str())
            .unwrap_or(NO_TRACK_ID);
        let object_path =
            ObjectPath::try_from(id).expect("MPRIS track id must be a valid object path");
        dict.insert("mpris:trackid", object_path);

        if let Some(track) = self.track.as_ref() {
            dict.insert("xesam:title", track.title.clone());
            if !track.artist.is_empty() {
                dict.insert("xesam:artist", vec![track.artist.clone()]);
            }
            if !track.album.is_empty() {
                dict.insert("xesam:album", track.album.clone());
            }
            if let Some(number) = track.track_number {
                dict.insert("xesam:trackNumber", number as i32);
            }
            dict.insert("xesam:url", track.uri.clone());
            if let Some(art_uri) = track.art_uri.as_ref() {
                dict.insert("mpris:artUrl", art_uri.clone());
            }
            if let Some(duration) = self.snapshot.duration {
                dict.insert(
                    "mpris:length",
                    duration.as_micros().min(i64::MAX as u128) as i64,
                );
            }
        }

        dict.end()
    }
}

pub struct MprisServer {
    connection: gio::DBusConnection,
    owner_id: Option<gio::OwnerId>,
    registrations: Vec<gio::RegistrationId>,
    state: Rc<RefCell<MprisData>>,
}

impl MprisServer {
    pub fn new(
        controller: Rc<PlaybackController>,
        on_previous: Rc<dyn Fn()>,
        on_next: Rc<dyn Fn()>,
        on_open_uri: Rc<dyn Fn(&str)>,
        on_raise: Rc<dyn Fn()>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let connection = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>)?;
        let node_info = gio::DBusNodeInfo::for_xml(INTROSPECTION_XML)?;
        let root_info = node_info
            .lookup_interface(ROOT_INTERFACE)
            .ok_or_else(|| std::io::Error::other("MPRIS root interface is missing"))?;
        let player_info = node_info
            .lookup_interface(PLAYER_INTERFACE)
            .ok_or_else(|| std::io::Error::other("MPRIS player interface is missing"))?;

        let state = Rc::new(RefCell::new(MprisData {
            snapshot: controller.snapshot(),
            track: None,
            can_navigate: false,
        }));

        let raise_for_method = Rc::clone(&on_raise);
        let root_registration = connection
            .register_object(OBJECT_PATH, &root_info)
            .method_call(
                move |_connection, _sender, _path, _interface, method, _parameters, invocation| {
                    match method {
                        "Raise" => {
                            raise_for_method();
                            invocation.return_value(None);
                        }
                        "Quit" => invocation.return_dbus_error(
                            "org.freedesktop.DBus.Error.NotSupported",
                            "Quiet Player does not allow remote quit requests",
                        ),
                        _ => invocation.return_dbus_error(
                            "org.freedesktop.DBus.Error.UnknownMethod",
                            "Unknown MPRIS root method",
                        ),
                    }
                },
            )
            .property(
                |_connection, _sender, _path, _interface, property| match property {
                    "CanQuit" => false.to_variant(),
                    "CanRaise" => true.to_variant(),
                    "HasTrackList" => false.to_variant(),
                    "Identity" => "Quiet Player".to_variant(),
                    "DesktopEntry" => DESKTOP_ENTRY.to_variant(),
                    "SupportedUriSchemes" => vec!["file".to_owned()].to_variant(),
                    "SupportedMimeTypes" => supported_mime_types().to_variant(),
                    _ => "".to_variant(),
                },
            )
            .build()?;

        let method_state = Rc::clone(&state);
        let method_controller = Rc::clone(&controller);
        let method_previous = Rc::clone(&on_previous);
        let method_next = Rc::clone(&on_next);
        let method_open_uri = Rc::clone(&on_open_uri);
        let player_registration_result = connection
            .register_object(OBJECT_PATH, &player_info)
            .method_call(
                move |connection, _sender, _path, _interface, method, parameters, invocation| {
                    match method {
                        "Next" => {
                            navigate_preserving_pause(&method_controller, &method_next);
                        }
                        "Previous" => {
                            navigate_preserving_pause(&method_controller, &method_previous);
                        }
                        "Play" => method_controller.play_with_fade(),
                        "Pause" => method_controller.pause_with_fade(),
                        "PlayPause" => method_controller.toggle_play_pause_with_fade(),
                        "Stop" => method_controller.stop_for_mpris(),
                        "Seek" => {
                            if let Some((offset_us,)) = parameters.get::<(i64,)>() {
                                if method_state.borrow().track.is_some() {
                                    method_controller.seek_relative_micros(offset_us);
                                    emit_seeked(&connection, method_controller.snapshot().position);
                                }
                            }
                        }
                        "SetPosition" => {
                            if let Some((track_id, position_us)) =
                                parameters.get::<(ObjectPath, i64)>()
                            {
                                let current = method_state.borrow();
                                let matches_current = current
                                    .track
                                    .as_ref()
                                    .is_some_and(|track| track.id.as_str() == track_id.as_str());
                                let in_range = position_us >= 0
                                    && current.snapshot.duration.is_some_and(|duration| {
                                        Duration::from_micros(position_us as u64) <= duration
                                    });
                                drop(current);
                                if matches_current && in_range {
                                    method_controller
                                        .seek_to(Duration::from_micros(position_us as u64));
                                    emit_seeked(&connection, method_controller.snapshot().position);
                                }
                            }
                        }
                        "OpenUri" => {
                            if let Some((uri,)) = parameters.get::<(String,)>() {
                                if gio::File::for_uri(&uri)
                                    .path()
                                    .is_some_and(|path| path.is_file())
                                {
                                    method_open_uri(&uri);
                                } else {
                                    invocation.return_dbus_error(
                                        "org.mpris.MediaPlayer2.Player.Error.InvalidUri",
                                        "Quiet Player supports local file URIs only",
                                    );
                                    return;
                                }
                            }
                        }
                        _ => {
                            invocation.return_dbus_error(
                                "org.freedesktop.DBus.Error.UnknownMethod",
                                "Unknown MPRIS player method",
                            );
                            return;
                        }
                    }
                    invocation.return_value(None);
                },
            )
            .property({
                let property_state = Rc::clone(&state);
                move |_connection, _sender, _path, _interface, property| {
                    player_property(&property_state.borrow(), property)
                }
            })
            .set_property({
                let set_controller = Rc::clone(&controller);
                move |_connection, _sender, _path, _interface, property, value| match property {
                    "Shuffle" => {
                        if let Some(enabled) = value.get::<bool>() {
                            set_controller.set_shuffle_enabled(enabled);
                            true
                        } else {
                            false
                        }
                    }
                    "LoopStatus" => {
                        let Some(value) = value.get::<String>() else {
                            return false;
                        };
                        let mode = match value.as_str() {
                            "None" => RepeatMode::Off,
                            "Track" => RepeatMode::One,
                            "Playlist" => RepeatMode::All,
                            _ => return false,
                        };
                        set_controller.set_repeat_mode(mode);
                        true
                    }
                    "Volume" => {
                        let Some(value) = value.get::<f64>() else {
                            return false;
                        };
                        if !value.is_finite() {
                            return false;
                        }
                        set_controller.set_volume(value.clamp(0.0, 1.0) as f32);
                        true
                    }
                    "Rate" => {
                        let Some(value) = value.get::<f64>() else {
                            return false;
                        };
                        if !value.is_finite() || !(0.5..=2.0).contains(&value) {
                            return false;
                        }
                        set_controller.set_rate(value as f32);
                        true
                    }
                    _ => false,
                }
            })
            .build();

        let player_registration = match player_registration_result {
            Ok(registration) => registration,
            Err(error) => {
                let _ = connection.unregister_object(root_registration);
                return Err(Box::new(error));
            }
        };

        let owner_id = gio::bus_own_name_on_connection(
            &connection,
            BUS_NAME,
            gio::BusNameOwnerFlags::NONE,
            |_connection, name| eprintln!("Quiet Player: MPRIS name acquired: {name}"),
            |_connection, name| {
                eprintln!("Quiet Player: could not own MPRIS name: {name}");
            },
        );

        Ok(Self {
            connection,
            owner_id: Some(owner_id),
            registrations: vec![root_registration, player_registration],
            state,
        })
    }

    /// Publish the latest controller state and emit only properties that changed.
    pub fn update(
        &self,
        snapshot: PlaybackSnapshot,
        current_path: Option<&Path>,
        library_ready: bool,
    ) {
        let previous = self.state.borrow().clone();
        let track = match current_path {
            Some(path) => match previous.track.as_ref() {
                Some(current) if current.path == path => previous.track.clone(),
                _ => Some(read_mpris_track(path)),
            },
            None => None,
        };
        let next = MprisData {
            snapshot,
            can_navigate: library_ready && track.is_some(),
            track,
        };

        let changed = glib::VariantDict::new(None);
        if previous.playback_status() != next.playback_status() {
            changed.insert("PlaybackStatus", next.playback_status());
        }
        if previous.track != next.track {
            changed.insert("Metadata", next.metadata_variant());
            changed.insert("CanPlay", next.track.is_some());
            changed.insert("CanPause", next.track.is_some());
            changed.insert(
                "CanSeek",
                next.track.is_some() && next.snapshot.duration.is_some(),
            );
        }
        if previous.can_navigate != next.can_navigate {
            changed.insert("CanGoNext", next.can_navigate);
            changed.insert("CanGoPrevious", next.can_navigate);
        }
        if previous.snapshot.shuffle_enabled != next.snapshot.shuffle_enabled {
            changed.insert("Shuffle", next.snapshot.shuffle_enabled);
        }
        if previous.snapshot.repeat_mode != next.snapshot.repeat_mode {
            changed.insert("LoopStatus", loop_status(next.snapshot.repeat_mode));
        }
        if (previous.snapshot.volume - next.snapshot.volume).abs() > f32::EPSILON {
            changed.insert("Volume", next.snapshot.volume as f64);
        }
        if (previous.snapshot.rate - next.snapshot.rate).abs() > f32::EPSILON {
            changed.insert("Rate", next.snapshot.rate as f64);
        }

        *self.state.borrow_mut() = next;
        let changed = changed.end();
        if changed.n_children() == 0 {
            return;
        }

        let parameters = properties_changed_parameters(changed);
        if let Err(error) = self.connection.emit_signal(
            None,
            OBJECT_PATH,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            Some(&parameters),
        ) {
            eprintln!("Quiet Player: failed to publish MPRIS property changes: {error}");
        }
    }
}

fn properties_changed_parameters(changed: glib::Variant) -> glib::Variant {
    // A Variant inside ToVariant tuple conversion would be wrapped in `v`.
    // D-Bus PropertiesChanged requires the dictionary directly: (sa{sv}as).
    glib::Variant::tuple_from_iter([
        PLAYER_INTERFACE.to_variant(),
        changed,
        Vec::<String>::new().to_variant(),
    ])
}

impl Drop for MprisServer {
    fn drop(&mut self) {
        if let Some(owner_id) = self.owner_id.take() {
            gio::bus_unown_name(owner_id);
        }
        for registration in self.registrations.drain(..) {
            let _ = self.connection.unregister_object(registration);
        }
    }
}

fn player_property(data: &MprisData, property: &str) -> glib::Variant {
    match property {
        "PlaybackStatus" => data.playback_status().to_variant(),
        "LoopStatus" => loop_status(data.snapshot.repeat_mode).to_variant(),
        "Rate" => (data.snapshot.rate as f64).to_variant(),
        "Shuffle" => data.snapshot.shuffle_enabled.to_variant(),
        "Metadata" => data.metadata_variant(),
        "Volume" => (data.snapshot.volume as f64).to_variant(),
        "Position" => duration_to_mpris_time(data.snapshot.position).to_variant(),
        "MinimumRate" => 0.5_f64.to_variant(),
        "MaximumRate" => 2.0_f64.to_variant(),
        "CanGoNext" | "CanGoPrevious" => data.can_navigate.to_variant(),
        "CanPlay" | "CanPause" => data.track.is_some().to_variant(),
        "CanSeek" => (data.track.is_some() && data.snapshot.duration.is_some()).to_variant(),
        "CanControl" => true.to_variant(),
        _ => "".to_variant(),
    }
}

fn loop_status(mode: RepeatMode) -> &'static str {
    match mode {
        RepeatMode::Off => "None",
        RepeatMode::One => "Track",
        RepeatMode::All => "Playlist",
    }
}

fn supported_mime_types() -> Vec<String> {
    [
        "audio/mpeg",
        "audio/flac",
        "audio/ogg",
        "audio/vorbis",
        "application/ogg",
        "audio/wav",
        "audio/x-wav",
        "audio/mp4",
        "audio/aac",
        "audio/aiff",
        "audio/x-aiff",
        "audio/webm",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

fn read_mpris_track(path: &Path) -> MprisTrack {
    let metadata = read_track_metadata(path);
    let artwork_uri = extract_album_art(path).map(|artwork| gio::File::for_path(&artwork).uri());
    let uri = gio::File::for_path(path).uri();

    MprisTrack {
        id: track_id(path),
        path: path.to_path_buf(),
        title: metadata.title,
        artist: metadata.artist,
        album: metadata.album,
        track_number: metadata.track_number,
        uri: uri.to_string(),
        art_uri: artwork_uri.map(|uri| uri.to_string()),
    }
}

fn track_id(path: &Path) -> String {
    let mut hasher = DefaultHasher::new();
    path.hash(&mut hasher);
    format!("/org/example/QuietPlayer/Track/{:016x}", hasher.finish())
}

fn duration_to_mpris_time(duration: Duration) -> i64 {
    duration.as_micros().min(i64::MAX as u128) as i64
}

fn emit_seeked(connection: &gio::DBusConnection, position: Duration) {
    let parameters = (duration_to_mpris_time(position),).to_variant();
    if let Err(error) = connection.emit_signal(
        None,
        OBJECT_PATH,
        PLAYER_INTERFACE,
        "Seeked",
        Some(&parameters),
    ) {
        eprintln!("Quiet Player: failed to publish MPRIS Seeked signal: {error}");
    }
}

fn navigate_preserving_pause(controller: &PlaybackController, navigate: &Rc<dyn Fn()>) {
    let previous = controller.snapshot();
    navigate();
    if !controller.snapshot().is_playing {
        return;
    }
    if previous.is_stopped {
        controller.stop_for_mpris();
    } else if !previous.is_playing {
        controller.pause();
    }
}

#[cfg(test)]
mod tests {
    use super::{
        duration_to_mpris_time, loop_status, properties_changed_parameters, track_id, NO_TRACK_ID,
    };
    use crate::playback::RepeatMode;
    use adw::glib;
    use std::path::Path;
    use std::time::Duration;

    #[test]
    fn mpris_track_ids_are_valid_object_paths() {
        let id = track_id(Path::new("/tmp/Музика/track one.flac"));
        assert!(id.starts_with("/org/example/QuietPlayer/Track/"));
        assert!(adw::glib::Variant::is_object_path(&id));
        assert!(adw::glib::Variant::is_object_path(NO_TRACK_ID));
    }

    #[test]
    fn duration_is_exported_in_microseconds() {
        assert_eq!(
            duration_to_mpris_time(Duration::from_millis(1234)),
            1_234_000
        );
    }

    #[test]
    fn repeat_modes_follow_mpris_names() {
        assert_eq!(loop_status(RepeatMode::Off), "None");
        assert_eq!(loop_status(RepeatMode::One), "Track");
        assert_eq!(loop_status(RepeatMode::All), "Playlist");
    }

    #[test]
    fn properties_changed_uses_standard_dbus_signature() {
        let changed = glib::VariantDict::new(None);
        changed.insert("PlaybackStatus", "Playing");

        let parameters = properties_changed_parameters(changed.end());
        assert_eq!(parameters.type_().as_str(), "(sa{sv}as)");
    }
}
