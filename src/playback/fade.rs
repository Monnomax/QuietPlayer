use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rodio::source::SeekError;
use rodio::Source;

#[derive(Default)]
struct FadeShared {
    revision: AtomicU64,
    target_gain: AtomicU32,
    duration_ms: AtomicU64,
    current_gain: AtomicU32,
    fading: AtomicBool,
}

#[derive(Clone)]
pub(crate) struct FadeControl {
    shared: Arc<FadeShared>,
}

impl Default for FadeControl {
    fn default() -> Self {
        Self {
            shared: Arc::new(FadeShared {
                revision: AtomicU64::new(0),
                target_gain: AtomicU32::new(1.0_f32.to_bits()),
                duration_ms: AtomicU64::new(0),
                current_gain: AtomicU32::new(1.0_f32.to_bits()),
                fading: AtomicBool::new(false),
            }),
        }
    }
}

impl FadeControl {
    pub(crate) fn set_immediate(&self, gain: f32) {
        let gain = sanitize_gain(gain);
        self.shared
            .target_gain
            .store(gain.to_bits(), Ordering::Relaxed);
        self.shared
            .current_gain
            .store(gain.to_bits(), Ordering::Relaxed);
        self.shared.duration_ms.store(0, Ordering::Relaxed);
        self.shared.fading.store(false, Ordering::Relaxed);
        self.shared.revision.fetch_add(1, Ordering::Release);
    }

    pub(crate) fn fade_to(&self, gain: f32, duration: Duration) {
        let gain = sanitize_gain(gain);
        let duration_ms = duration.as_millis().min(u64::MAX as u128) as u64;
        if duration_ms == 0 || (self.current_gain() - gain).abs() < f32::EPSILON {
            self.set_immediate(gain);
            return;
        }
        self.shared
            .target_gain
            .store(gain.to_bits(), Ordering::Relaxed);
        self.shared
            .duration_ms
            .store(duration_ms, Ordering::Relaxed);
        self.shared.fading.store(true, Ordering::Relaxed);
        self.shared.revision.fetch_add(1, Ordering::Release);
    }

    pub(crate) fn current_gain(&self) -> f32 {
        f32::from_bits(self.shared.current_gain.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }

    pub(crate) fn is_fading(&self) -> bool {
        self.shared.fading.load(Ordering::Acquire)
    }
}

fn sanitize_gain(gain: f32) -> f32 {
    if gain.is_finite() {
        gain.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

#[derive(Clone, Copy, Debug)]
struct LinearRamp {
    current: f32,
    target: f32,
    step: f32,
    remaining_samples: u64,
}

impl LinearRamp {
    fn new(gain: f32) -> Self {
        Self {
            current: sanitize_gain(gain),
            target: sanitize_gain(gain),
            step: 0.0,
            remaining_samples: 0,
        }
    }

    fn retarget(&mut self, target: f32, duration_samples: u64) {
        self.target = sanitize_gain(target);
        if duration_samples == 0 || (self.current - self.target).abs() < f32::EPSILON {
            self.current = self.target;
            self.step = 0.0;
            self.remaining_samples = 0;
            return;
        }
        self.remaining_samples = duration_samples;
        self.step = (self.target - self.current) / duration_samples as f32;
    }

    fn next_gain(&mut self) -> f32 {
        if self.remaining_samples > 0 {
            self.current += self.step;
            self.remaining_samples -= 1;
            if self.remaining_samples == 0 {
                self.current = self.target;
                self.step = 0.0;
            }
        }
        self.current
    }

    fn is_fading(&self) -> bool {
        self.remaining_samples > 0
    }
}

/// Multiplies decoded samples by a lock-free, sample-accurate gain envelope.
pub(crate) struct FadeSource<I> {
    inner: I,
    control: FadeControl,
    ramp: LinearRamp,
    applied_revision: u64,
    sample_rate: u64,
    channels: u64,
}

impl<I> FadeSource<I>
where
    I: Source<Item = f32>,
{
    pub(crate) fn new(inner: I, control: FadeControl) -> Self {
        let gain = control.current_gain();
        let sample_rate = inner.sample_rate().get() as u64;
        let channels = inner.channels().get() as u64;
        Self {
            inner,
            control,
            ramp: LinearRamp::new(gain),
            applied_revision: u64::MAX,
            sample_rate,
            channels,
        }
    }

    fn sync_command(&mut self) {
        let revision = self.control.shared.revision.load(Ordering::Acquire);
        if revision == self.applied_revision {
            return;
        }
        self.applied_revision = revision;
        let target = f32::from_bits(self.control.shared.target_gain.load(Ordering::Relaxed));
        let duration_ms = self.control.shared.duration_ms.load(Ordering::Relaxed);
        let duration_samples = self
            .sample_rate
            .saturating_mul(self.channels.max(1))
            .saturating_mul(duration_ms)
            / 1_000;
        self.ramp.retarget(
            target,
            duration_samples.max(if duration_ms > 0 { 1 } else { 0 }),
        );
        if !self.ramp.is_fading() {
            self.control
                .shared
                .current_gain
                .store(self.ramp.current.to_bits(), Ordering::Relaxed);
            self.control.shared.fading.store(false, Ordering::Release);
        }
    }
}

impl<I> Iterator for FadeSource<I>
where
    I: Source<Item = f32>,
{
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        let sample = self.inner.next()?;
        self.sync_command();
        let gain = self.ramp.next_gain();
        self.control
            .shared
            .current_gain
            .store(gain.to_bits(), Ordering::Relaxed);
        if !self.ramp.is_fading() {
            self.control.shared.fading.store(false, Ordering::Release);
        }
        Some(sample * gain)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<I> Source for FadeSource<I>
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
        self.inner.try_seek(position)
    }
}

#[cfg(test)]
mod tests {
    use super::LinearRamp;

    #[test]
    fn fade_reaches_target_exactly_after_requested_sample_count() {
        let mut ramp = LinearRamp::new(1.0);
        ramp.retarget(0.0, 4);
        let values: Vec<_> = (0..4).map(|_| ramp.next_gain()).collect();
        assert_eq!(values, vec![0.75, 0.5, 0.25, 0.0]);
        assert!(!ramp.is_fading());
    }

    #[test]
    fn retargeting_during_a_fade_is_continuous() {
        let mut ramp = LinearRamp::new(1.0);
        ramp.retarget(0.0, 10);
        let before = ramp.next_gain();
        ramp.retarget(1.0, 4);
        assert_eq!(ramp.current, before);
        let values: Vec<_> = (0..4).map(|_| ramp.next_gain()).collect();
        assert_eq!(values.last().copied(), Some(1.0));
    }

    #[test]
    fn zero_duration_changes_gain_immediately() {
        let mut ramp = LinearRamp::new(0.4);
        ramp.retarget(1.0, 0);
        assert_eq!(ramp.next_gain(), 1.0);
        assert!(!ramp.is_fading());
    }
}
