use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::Source;

#[derive(Clone)]
pub(crate) struct MonoControl {
    enabled: Arc<AtomicBool>,
}

impl Default for MonoControl {
    fn default() -> Self {
        Self {
            enabled: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl MonoControl {
    pub(crate) fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
    }

    fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }
}

fn mix_to_mono(left: f32, right: f32) -> f32 {
    (left + right) * 0.5
}

/// Mixes stereo frames to one signal and writes that signal to both channels.
/// Mono and multichannel sources are passed through unchanged.
pub(crate) struct MonoSource<I> {
    inner: I,
    control: MonoControl,
    pending_mono_sample: Option<f32>,
    next_channel: usize,
}

impl<I> MonoSource<I>
where
    I: Source<Item = f32>,
{
    pub(crate) fn new(inner: I, control: MonoControl) -> Self {
        Self {
            inner,
            control,
            pending_mono_sample: None,
            next_channel: 0,
        }
    }
}

impl<I> Iterator for MonoSource<I>
where
    I: Source<Item = f32>,
{
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        if let Some(sample) = self.pending_mono_sample.take() {
            return Some(sample);
        }

        if self.inner.channels().get() != 2 {
            return self.inner.next();
        }

        // Keep frame alignment when the switch changes between audio samples.
        // If Mono is enabled while the next sample is the right channel, pass
        // that one sample through and begin mixing with the next left channel.
        if !self.control.is_enabled() || self.next_channel != 0 {
            let sample = self.inner.next()?;
            self.next_channel = (self.next_channel + 1) % 2;
            return Some(sample);
        }

        let left = self.inner.next()?;
        let Some(right) = self.inner.next() else {
            self.next_channel = 1;
            return Some(left);
        };
        let mono = mix_to_mono(left, right);
        self.next_channel = 0;
        self.pending_mono_sample = Some(mono);
        Some(mono)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let (lower, upper) = self.inner.size_hint();
        if self.pending_mono_sample.is_some() {
            (
                lower.saturating_add(1),
                upper.map(|length| length.saturating_add(1)),
            )
        } else {
            (lower, upper)
        }
    }
}

impl<I> Source for MonoSource<I>
where
    I: Source<Item = f32>,
{
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len().map(|length| {
            length.saturating_add(if self.pending_mono_sample.is_some() {
                1
            } else {
                0
            })
        })
    }

    fn channels(&self) -> rodio::ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> rodio::SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        self.inner.total_duration()
    }

    fn try_seek(&mut self, position: Duration) -> Result<(), SeekError> {
        self.pending_mono_sample = None;
        self.next_channel = 0;
        self.inner.try_seek(position)
    }
}

#[cfg(test)]
mod tests {
    use super::{mix_to_mono, MonoControl};

    #[test]
    fn identical_channels_keep_their_original_level() {
        assert!((mix_to_mono(0.65, 0.65) - 0.65).abs() < f32::EPSILON);
    }

    #[test]
    fn different_channels_are_averaged() {
        assert!((mix_to_mono(1.0, 0.0) - 0.5).abs() < f32::EPSILON);
        assert!((mix_to_mono(-0.25, 0.75) - 0.25).abs() < f32::EPSILON);
    }

    #[test]
    fn opposite_phase_channels_cancel_out() {
        assert!(mix_to_mono(0.8, -0.8).abs() < f32::EPSILON);
    }

    #[test]
    fn mono_control_is_disabled_by_default_and_can_be_toggled() {
        let control = MonoControl::default();
        assert!(!control.is_enabled());
        control.set_enabled(true);
        assert!(control.is_enabled());
        control.set_enabled(false);
        assert!(!control.is_enabled());
    }
}
