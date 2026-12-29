use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rodio::source::{SeekError, Source};

pub(crate) const BAND_FREQUENCIES: [f32; 10] = [
    32.0, 64.0, 125.0, 250.0, 500.0, 1_000.0, 2_000.0, 4_000.0, 8_000.0, 16_000.0,
];

const BAND_Q: f32 = 1.414_213_5;

struct EqualizerShared {
    enabled: AtomicBool,
    gains_db: [AtomicU32; 10],
    preamp_db: AtomicU32,
    revision: AtomicU64,
}

/// Lock-free settings shared by the GTK window and Rodio's audio thread.
#[derive(Clone)]
pub(crate) struct EqualizerControl {
    shared: Arc<EqualizerShared>,
}

impl Default for EqualizerControl {
    fn default() -> Self {
        Self {
            shared: Arc::new(EqualizerShared {
                enabled: AtomicBool::new(false),
                gains_db: std::array::from_fn(|_| AtomicU32::new(0.0_f32.to_bits())),
                preamp_db: AtomicU32::new(0.0_f32.to_bits()),
                revision: AtomicU64::new(0),
            }),
        }
    }
}

impl EqualizerControl {
    pub(crate) fn set_settings(&self, enabled: bool, gains_db: [f32; 10], preamp_db: f32) {
        self.shared.enabled.store(enabled, Ordering::Relaxed);
        for (slot, gain) in self.shared.gains_db.iter().zip(gains_db) {
            slot.store(sanitize_gain(gain).to_bits(), Ordering::Relaxed);
        }
        self.shared
            .preamp_db
            .store(sanitize_gain(preamp_db).to_bits(), Ordering::Relaxed);
        self.shared.revision.fetch_add(1, Ordering::Release);
    }

    pub(crate) fn set_enabled(&self, enabled: bool) {
        if self.shared.enabled.swap(enabled, Ordering::Relaxed) != enabled {
            self.shared.revision.fetch_add(1, Ordering::Release);
        }
    }

    pub(crate) fn set_gains_db(&self, gains_db: [f32; 10]) {
        let mut changed = false;
        for (slot, gain) in self.shared.gains_db.iter().zip(gains_db) {
            let bits = sanitize_gain(gain).to_bits();
            if slot.load(Ordering::Relaxed) != bits {
                slot.store(bits, Ordering::Relaxed);
                changed = true;
            }
        }
        if changed {
            self.shared.revision.fetch_add(1, Ordering::Release);
        }
    }

    pub(crate) fn set_preamp_db(&self, preamp_db: f32) {
        let bits = sanitize_gain(preamp_db).to_bits();
        if self.shared.preamp_db.swap(bits, Ordering::Relaxed) != bits {
            self.shared.revision.fetch_add(1, Ordering::Release);
        }
    }

    fn revision(&self) -> u64 {
        self.shared.revision.load(Ordering::Acquire)
    }

    fn enabled(&self) -> bool {
        self.shared.enabled.load(Ordering::Relaxed)
    }

    fn gains_db(&self) -> [f32; 10] {
        std::array::from_fn(|index| {
            f32::from_bits(self.shared.gains_db[index].load(Ordering::Relaxed))
        })
    }

    fn preamp_db(&self) -> f32 {
        f32::from_bits(self.shared.preamp_db.load(Ordering::Relaxed))
    }
}

fn sanitize_gain(gain: f32) -> f32 {
    if gain.is_finite() {
        gain.clamp(-12.0, 12.0)
    } else {
        0.0
    }
}

fn preamp_linear_gain(preamp_db: f32) -> f32 {
    10.0_f32.powf(sanitize_gain(preamp_db) / 20.0)
}

#[derive(Clone, Copy)]
struct BiquadCoefficients {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Default for BiquadCoefficients {
    fn default() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }
}

impl BiquadCoefficients {
    fn peaking(sample_rate: f32, frequency: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 0.001 || sample_rate <= 0.0 {
            return Self::default();
        }
        let nyquist = sample_rate * 0.5;
        if frequency >= nyquist * 0.98 {
            return Self::default();
        }

        // RBJ peaking-EQ biquad. Each channel owns an independent delay state.
        let amplitude = 10.0_f32.powf(gain_db / 40.0);
        let omega = std::f32::consts::TAU * frequency / sample_rate;
        let sin_omega = omega.sin();
        let cos_omega = omega.cos();
        let alpha = sin_omega / (2.0 * BAND_Q);
        let a0 = 1.0 + alpha / amplitude;

        Self {
            b0: (1.0 + alpha * amplitude) / a0,
            b1: (-2.0 * cos_omega) / a0,
            b2: (1.0 - alpha * amplitude) / a0,
            a1: (-2.0 * cos_omega) / a0,
            a2: (1.0 - alpha / amplitude) / a0,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct BiquadState {
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl BiquadState {
    fn process(&mut self, input: f32, coefficients: BiquadCoefficients) -> f32 {
        let output =
            coefficients.b0 * input + coefficients.b1 * self.x1 + coefficients.b2 * self.x2
                - coefficients.a1 * self.y1
                - coefficients.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = input;
        self.y2 = self.y1;
        self.y1 = output;
        output
    }
}

/// A live-updatable ten-band peaking equalizer placed between the decoder and Player.
pub(crate) struct EqualizerSource<I> {
    inner: I,
    control: EqualizerControl,
    coefficients: [BiquadCoefficients; 10],
    channel_states: Vec<[BiquadState; 10]>,
    next_channel: usize,
    preamp_gain: f32,
    enabled: bool,
    applied_revision: u64,
}

impl<I> EqualizerSource<I>
where
    I: Source<Item = f32>,
{
    pub(crate) fn new(inner: I, control: EqualizerControl) -> Self {
        let channels = inner.channels().get() as usize;
        Self {
            inner,
            control,
            coefficients: [BiquadCoefficients::default(); 10],
            channel_states: vec![[BiquadState::default(); 10]; channels],
            next_channel: 0,
            preamp_gain: 1.0,
            enabled: false,
            applied_revision: u64::MAX,
        }
    }

    fn reset_states(&mut self) {
        for channel in &mut self.channel_states {
            *channel = [BiquadState::default(); 10];
        }
        self.next_channel = 0;
    }

    fn sync_controls(&mut self) {
        let revision = self.control.revision();
        if revision == self.applied_revision {
            return;
        }

        let enabled = self.control.enabled();
        let gains = self.control.gains_db();
        self.preamp_gain = preamp_linear_gain(self.control.preamp_db());
        let sample_rate = self.inner.sample_rate().get() as f32;
        self.coefficients = std::array::from_fn(|index| {
            BiquadCoefficients::peaking(sample_rate, BAND_FREQUENCIES[index], gains[index])
        });
        if enabled != self.enabled {
            self.reset_states();
        }
        self.enabled = enabled;
        self.applied_revision = revision;
    }
}

impl<I> Iterator for EqualizerSource<I>
where
    I: Source<Item = f32>,
{
    type Item = f32;

    fn next(&mut self) -> Option<Self::Item> {
        let input = self.inner.next()?;
        self.sync_controls();

        let channels = self.inner.channels().get() as usize;
        if self.channel_states.len() != channels {
            self.channel_states = vec![[BiquadState::default(); 10]; channels];
            self.next_channel = 0;
        }
        let channel = self.next_channel % channels;
        self.next_channel = (channel + 1) % channels;

        if !self.enabled {
            return Some(input);
        }

        // Apply the global preamp before the ten peaking filters, like a hardware EQ.
        let mut output = input * self.preamp_gain;
        for (band, coefficients) in self.coefficients.iter().copied().enumerate() {
            output = self.channel_states[channel][band].process(output, coefficients);
        }
        Some(output)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.inner.size_hint()
    }
}

impl<I> Source for EqualizerSource<I>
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
        self.reset_states();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{sanitize_gain, BiquadCoefficients, EqualizerControl, BAND_FREQUENCIES};

    #[test]
    fn gains_are_sanitized_to_the_supported_range() {
        assert_eq!(sanitize_gain(-20.0), -12.0);
        assert_eq!(sanitize_gain(15.0), 12.0);
        assert_eq!(sanitize_gain(f32::NAN), 0.0);
    }

    #[test]
    fn equalizer_control_starts_disabled_and_flat() {
        let control = EqualizerControl::default();
        assert!(!control.enabled());
        assert_eq!(control.gains_db(), [0.0; 10]);
        assert_eq!(control.preamp_db(), 0.0);
    }

    #[test]
    fn preamp_db_is_converted_to_linear_gain() {
        assert!((super::preamp_linear_gain(0.0) - 1.0).abs() < 0.000_001);
        assert!((super::preamp_linear_gain(-6.0) - 0.501_187_2).abs() < 0.000_01);
        assert!((super::preamp_linear_gain(6.0) - 1.995_262_3).abs() < 0.000_02);
        assert!(
            (super::preamp_linear_gain(30.0) - super::preamp_linear_gain(12.0)).abs() < 0.000_01
        );
    }

    #[test]
    fn common_band_coefficients_are_finite_at_44100_and_48000_hz() {
        for sample_rate in [44_100.0, 48_000.0] {
            for frequency in BAND_FREQUENCIES {
                let coefficients = BiquadCoefficients::peaking(sample_rate, frequency, 6.0);
                for value in [
                    coefficients.b0,
                    coefficients.b1,
                    coefficients.b2,
                    coefficients.a1,
                    coefficients.a2,
                ] {
                    assert!(value.is_finite());
                }
            }
        }
    }
}
