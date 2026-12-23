/// Playback policy for ReplayGain metadata.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
}

impl ReplayGainMode {
    pub fn as_key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Track => "track",
            Self::Album => "album",
        }
    }

    pub fn from_key(value: Option<&str>) -> Self {
        match value {
            Some("track") => Self::Track,
            Some("album") => Self::Album,
            _ => Self::Off,
        }
    }

    pub const fn index(self) -> u32 {
        match self {
            Self::Off => 0,
            Self::Track => 1,
            Self::Album => 2,
        }
    }

    pub const fn from_index(index: u32) -> Self {
        match index {
            1 => Self::Track,
            2 => Self::Album,
            _ => Self::Off,
        }
    }
}

/// The four standard ReplayGain values stored in audio-file metadata.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReplayGainInfo {
    pub track_gain_db: Option<f32>,
    pub album_gain_db: Option<f32>,
    pub track_peak: Option<f32>,
    pub album_peak: Option<f32>,
}

impl ReplayGainInfo {
    pub fn from_tag_values(
        track_gain: Option<&str>,
        album_gain: Option<&str>,
        track_peak: Option<&str>,
        album_peak: Option<&str>,
    ) -> Self {
        Self {
            track_gain_db: track_gain.and_then(parse_gain_db),
            album_gain_db: album_gain.and_then(parse_gain_db),
            track_peak: track_peak.and_then(parse_peak),
            album_peak: album_peak.and_then(parse_peak),
        }
    }

    /// Convert the selected gain to a linear multiplier.
    /// Clipping prevention uses the most conservative available peak value.
    pub fn gain_linear(self, mode: ReplayGainMode, prevent_clipping: bool) -> f32 {
        let (gain_db, peak) = match mode {
            ReplayGainMode::Off => return 1.0,
            ReplayGainMode::Track => (self.track_gain_db, self.track_peak),
            ReplayGainMode::Album => match self.album_gain_db {
                Some(gain) => (Some(gain), self.album_peak.or(self.track_peak)),
                None => (self.track_gain_db, self.track_peak),
            },
        };

        let Some(gain_db) = gain_db else {
            return 1.0;
        };

        // Bound malformed third-party tags to a sensible range.
        let requested = 10.0_f32.powf(gain_db.clamp(-60.0, 24.0) / 20.0);
        if !prevent_clipping {
            return requested;
        }

        // Without a peak tag, attenuation remains safe but positive gain is
        // not applied because there is no reliable clipping headroom estimate.
        let maximum = peak
            .filter(|value| value.is_finite() && *value > 0.0)
            .map(|value| 1.0 / value)
            .unwrap_or(1.0);
        requested.min(maximum)
    }
}

fn parse_gain_db(value: &str) -> Option<f32> {
    let token = value.split_whitespace().next()?;
    let number = token
        .strip_suffix("dB")
        .or_else(|| token.strip_suffix("db"))
        .unwrap_or(token);
    let parsed = number.trim().parse::<f32>().ok()?;
    parsed.is_finite().then_some(parsed)
}

fn parse_peak(value: &str) -> Option<f32> {
    let token = value.split_whitespace().next()?;
    let parsed = token.parse::<f32>().ok()?;
    (parsed.is_finite() && parsed > 0.0).then_some(parsed)
}

#[cfg(test)]
mod tests {
    use super::{parse_gain_db, ReplayGainInfo, ReplayGainMode};

    #[test]
    fn parses_gain_values_with_optional_db_suffix() {
        assert_eq!(parse_gain_db("+4.25 dB"), Some(4.25));
        assert_eq!(parse_gain_db("-7.00dB"), Some(-7.0));
        assert_eq!(parse_gain_db("not available"), None);
        assert_eq!(parse_gain_db("NaN dB"), None);
    }

    #[test]
    fn track_mode_uses_track_gain_and_peak() {
        let info = ReplayGainInfo::from_tag_values(
            Some("6.00 dB"),
            Some("-2.00 dB"),
            Some("0.5"),
            Some("0.9"),
        );
        let gain = info.gain_linear(ReplayGainMode::Track, false);
        assert!((gain - 10.0_f32.powf(6.0 / 20.0)).abs() < 0.0001);
    }

    #[test]
    fn album_mode_prefers_album_gain_and_falls_back_to_track_gain() {
        let album = ReplayGainInfo::from_tag_values(
            Some("4.00 dB"),
            Some("-3.00 dB"),
            Some("0.8"),
            Some("0.6"),
        );
        assert!(
            (album.gain_linear(ReplayGainMode::Album, false) - 10.0_f32.powf(-3.0 / 20.0)).abs()
                < 0.0001
        );

        let fallback = ReplayGainInfo::from_tag_values(Some("6.00 dB"), None, Some("0.8"), None);
        assert!(
            (fallback.gain_linear(ReplayGainMode::Album, false) - 10.0_f32.powf(6.0 / 20.0)).abs()
                < 0.0001
        );
        assert!((fallback.gain_linear(ReplayGainMode::Album, true) - 1.25).abs() < 0.0001);
    }

    #[test]
    fn clipping_prevention_caps_gain_using_peak_or_disables_unsafe_boost() {
        let with_peak = ReplayGainInfo::from_tag_values(Some("6.00 dB"), None, Some("0.8"), None);
        assert!((with_peak.gain_linear(ReplayGainMode::Track, true) - 1.25).abs() < 0.0001);

        let without_peak = ReplayGainInfo::from_tag_values(Some("6.00 dB"), None, None, None);
        assert_eq!(without_peak.gain_linear(ReplayGainMode::Track, true), 1.0);

        let attenuation_without_peak =
            ReplayGainInfo::from_tag_values(Some("-6.00 dB"), None, None, None);
        assert!(
            (attenuation_without_peak.gain_linear(ReplayGainMode::Track, true) - 0.5011872).abs()
                < 0.0001
        );
    }

    #[test]
    fn off_mode_is_unity_gain_and_invalid_peak_is_ignored() {
        let info = ReplayGainInfo::from_tag_values(Some("-6.00 dB"), None, Some("0"), None);
        assert_eq!(info.gain_linear(ReplayGainMode::Off, true), 1.0);
        assert!(info.track_peak.is_none());
    }
}
