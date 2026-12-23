use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rodio::source::{SeekError, Source};

struct BalanceShared {
    percent: AtomicI32,
}

/// A lock-free stereo balance value shared with Rodio's audio thread.
#[derive(Clone)]
pub(crate) struct BalanceControl {
    shared: Arc<BalanceShared>,
}

impl Default for BalanceControl {
    fn default() -> Self {
        Self {
            shared: Arc::new(BalanceShared {
                percent: AtomicI32::new(0),
            }),
        }
    }
}

impl BalanceControl {
    pub(crate) fn set_percent(&self, percent: i32) {
        self.shared
            .percent
            .store(percent.clamp(-100, 100), Ordering::Relaxed);
    }

    fn gains(&self) -> (f32, f32) {
        balance_gains(self.shared.percent.load(Ordering::Relaxed))
    }
}

fn balance_gains(percent: i32) -> (f32, f32) {
    let normalized = percent.clamp(-100, 100) as f32 / 100.0;
    if normalized < 0.0 {
        (1.0, 1.0 + normalized)
    } else {
        (1.0 - normalized, 1.0)
    }
}

/// Applies stereo balance after the equalizer and before the playback fade.
/// Mono and additional surround channels are left unchanged.
pub(crate) struct BalanceSource<I> {
    inner: I,
    control: BalanceControl,
    next_channel: usize,
}

impl<I> BalanceSource<I>
where
    I: Source<Item = f32>,
{
    pub(crate) fn new(inner: I, control: BalanceControl) -> Self {
        Self {
            inner,
            control,
            next_channel: 0,
        }
    }
}

impl<I> Iterator for BalanceSource<I>
where
    I: Source<Item = f32>,
{
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        let channels = self.inner.channels().get() as usize;
        if channels < 2 {
            return Some(sample);
        }

        let channel = self.next_channel % channels;
        self.next_channel = (channel + 1) % channels;
        let (left_gain, right_gain) = self.control.gains();

        Some(match channel {
            0 => sample * left_gain,
            1 => sample * right_gain,
            _ => sample,
        })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<I> Source for BalanceSource<I>
where
    I: Source<Item = f32>,
{
    fn current_span_len(&self) -> Option<usize> {
        self.inner.current_span_len()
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
        self.inner.try_seek(position)?;
        self.next_channel = 0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::balance_gains;

    #[test]
    fn center_keeps_both_channels_at_full_level() {
        assert_eq!(balance_gains(0), (1.0, 1.0));
    }

    #[test]
    fn left_and_right_extremes_mute_only_the_opposite_channel() {
        assert_eq!(balance_gains(-100), (1.0, 0.0));
        assert_eq!(balance_gains(100), (0.0, 1.0));
    }

    #[test]
    fn intermediate_values_only_attenuate_the_opposite_channel() {
        assert_eq!(balance_gains(-50), (1.0, 0.5));
        assert_eq!(balance_gains(50), (0.5, 1.0));
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        assert_eq!(balance_gains(-150), (1.0, 0.0));
        assert_eq!(balance_gains(150), (0.0, 1.0));
    }
}
