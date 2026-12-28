// SPDX-License-Identifier: LGPL-3.0-only
//! Closed-form period timers for the four sound channels.
//!
//! They give the same state as the `tick` loops in `channels.rs`, which take
//! one iteration per period, thousands a frame for a short period. The loops
//! are the reference, and still run for any state the closed form does not cover.

use crate::channels::{NoiseChannel, ToneChannel, WaveChannel};

/// Divides by one channel's period with a cached reciprocal, as a 64-bit
/// division costs tens of cycles. Below 2^32 the quotient is exactly
/// `ceil(2^64 / d) * n >> 64` (Lemire, Kaser and Kurz, "Faster Remainder by
/// Direct Computation", 2019).
#[derive(Debug, Clone, Default)]
pub struct Divider {
    divisor: u64,
    reciprocal: u64,
}

impl Divider {
    #[inline(always)]
    fn quotient(&mut self, dividend: i64, divisor: i64) -> i64 {
        const LIMIT: i64 = 1 << 32;
        if !(0..LIMIT).contains(&dividend) || !(2..LIMIT).contains(&divisor) {
            return dividend / divisor;
        }
        if self.divisor != divisor as u64 {
            self.divisor = divisor as u64;
            self.reciprocal = u64::MAX / self.divisor + 1;
        }
        ((u128::from(self.reciprocal) * dividend as u128) >> 64) as i64
    }
}

/// Reloads `timer <= 0` until positive. Returns it and the number of reloads.
/// `period` must be positive.
#[inline(always)]
fn reload(timer: i64, period: i64, divider: &mut Divider) -> (i64, i64) {
    if timer + period > 0 {
        (timer + period, 1)
    } else {
        let reloads = divider.quotient(-timer, period) + 1;
        (timer + reloads * period, reloads)
    }
}

/// Runs a square or wave timer forward. Returns false, with nothing changed,
/// when the caller must run the channel's `tick` instead.
#[inline(always)]
fn step_frames(
    timer: &mut i64,
    period: i64,
    frame: &mut i64,
    frames: i64,
    cycles: i64,
    divider: &mut Divider,
) -> bool {
    let left = *timer - cycles;
    if left > 0 {
        *timer = left;
        return true;
    }
    if period <= 0 || !(0..frames).contains(frame) {
        return false;
    }
    let (left, reloads) = reload(left, period, divider);
    *timer = left;
    *frame = (*frame + reloads) % frames;
    true
}

/// Same result as `ToneChannel::tick`, which the sweep channel shares.
#[inline]
pub fn advance_tone(channel: &mut ToneChannel, cycles: i64, divider: &mut Divider) {
    let ToneChannel {
        periodtimer,
        period,
        waveframe,
        ..
    } = channel;
    if !step_frames(periodtimer, *period, waveframe, 8, cycles, divider) {
        channel.tick(cycles);
    }
}

/// Same result as `WaveChannel::tick`.
#[inline]
pub fn advance_wave(channel: &mut WaveChannel, cycles: i64, divider: &mut Divider) {
    let WaveChannel {
        periodtimer,
        period,
        waveframe,
        ..
    } = channel;
    if !step_frames(periodtimer, *period, waveframe, 32, cycles, divider) {
        channel.tick(cycles);
    }
}

/// Same result as `NoiseChannel::tick`.
///
/// One step shifts the register right and writes the tap `bit0 ^ bit1` into
/// bit 14, and into bit 6 in 7-bit mode. The next k taps depend only on the old
/// register while k is at most 14 (6 in 7-bit mode), so they are `r ^ r >> 1`
/// masked to k bits and one update covers k steps.
#[inline]
pub fn advance_noise(channel: &mut NoiseChannel, cycles: i64, divider: &mut Divider) {
    let left = channel.periodtimer - cycles;
    if left > 0 {
        channel.periodtimer = left;
        return;
    }
    let chunk = match channel.lfsrfeed {
        0x4000 => 14,
        0x4040 => 6,
        _ => 0,
    };
    if channel.period <= 0 || chunk == 0 || !(0..0x8000).contains(&channel.shiftregister) {
        channel.tick(cycles);
        return;
    }
    let (left, mut steps) = reload(left, channel.period, divider);
    channel.periodtimer = left;
    let mut register = channel.shiftregister;
    while steps > 0 {
        let k = steps.min(chunk);
        let taps = (register ^ (register >> 1)) & ((1 << k) - 1);
        register = if chunk == 14 {
            (register >> k) | (taps << (15 - k))
        } else {
            ((register >> k) & 0x7f80)
                | (taps << (15 - k))
                | ((register & 0x7f) >> k)
                | (taps << (7 - k))
        };
        steps -= k;
    }
    channel.shiftregister = register;
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::channels::SweepChannel;

    pub(crate) struct Lcg(pub u64);

    impl Lcg {
        pub fn below(&mut self, bound: i64) -> i64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((self.0 >> 33) % bound as u64) as i64
        }
    }

    #[test]
    fn divider_matches_division() {
        let mut rng = Lcg(0xd1d);
        let wide = |rng: &mut Lcg| (rng.below(1 << 16) << 16) | rng.below(1 << 16);
        let mut divider = Divider::default();
        let edges = [
            0,
            1,
            2,
            3,
            7,
            8,
            87,
            88,
            4095,
            1 << 31,
            (1 << 32) - 2,
            (1 << 32) - 1,
        ];
        let mut check = |dividend: i64, divisor: i64| {
            assert_eq!(
                divider.quotient(dividend, divisor),
                dividend / divisor,
                "{dividend} / {divisor}"
            );
        };
        for &divisor in &edges[1..] {
            for &dividend in &edges {
                check(dividend, divisor);
            }
            check(1 << 32, divisor);
            check(i64::MAX, divisor);
        }
        for _ in 0..1_000_000 {
            let divisor = if rng.below(2) == 0 {
                1 + rng.below(112 << 15)
            } else {
                wide(&mut rng).max(1)
            };
            let dividend = match rng.below(3) {
                0 => wide(&mut rng),
                1 => rng.below(divisor * 40 + 1),
                _ => (divisor * rng.below(1 << 10)).min((1 << 32) - 1),
            };
            check(dividend, divisor);
            check(dividend, 1 << rng.below(32));
        }
    }

    #[test]
    fn noise_matches_the_generated_loop_for_every_register() {
        let mut divider = Divider::default();
        let mut reference = NoiseChannel::new();
        let mut fast = NoiseChannel::new();
        for feed in [0x4000, 0x4040] {
            for register in 0..0x8000 {
                for steps in 1..=30 {
                    for channel in [&mut reference, &mut fast] {
                        channel.period = 8;
                        channel.periodtimer = 8;
                        channel.lfsrfeed = feed;
                        channel.shiftregister = register;
                    }
                    reference.tick(8 * steps);
                    advance_noise(&mut fast, 8 * steps, &mut divider);
                    assert_eq!(
                        (fast.shiftregister, fast.periodtimer),
                        (reference.shiftregister, reference.periodtimer),
                        "feed {feed:#x} register {register:#x} steps {steps}"
                    );
                }
            }
        }
    }

    // Includes timers at zero and states that fall back to the loop.
    #[test]
    fn every_channel_matches_the_generated_loop() {
        let mut rng = Lcg(0x5eed);
        let mut dividers: [Divider; 4] = Default::default();
        let mut tone = ToneChannel::new();
        let mut sweep = SweepChannel::new();
        let mut wave = WaveChannel::new(1);
        let mut noise = NoiseChannel::new();
        for _ in 0..100_000 {
            let period = if rng.below(4) == 0 {
                1 + rng.below(112 << 15)
            } else {
                1 + rng.below(64)
            };
            let timer = if rng.below(2) == 0 {
                rng.below(period + 1)
            } else {
                rng.below((112 << 15) + 1)
            };
            let periods = 1 + rng.below(40);
            let cycles = rng.below(period * periods + 1);
            let odd = rng.below(50) == 0;
            let frame = if odd { 8 + rng.below(40) } else { rng.below(8) };

            tone.period = period;
            tone.periodtimer = timer;
            tone.waveframe = frame;
            let mut expected = tone.clone();
            expected.tick(cycles);
            advance_tone(&mut tone, cycles, &mut dividers[0]);
            assert_eq!(format!("{tone:?}"), format!("{expected:?}"));

            sweep.period = period;
            sweep.periodtimer = timer;
            sweep.waveframe = frame;
            let mut expected = sweep.clone();
            expected.tick(cycles);
            advance_tone(&mut sweep, cycles, &mut dividers[1]);
            assert_eq!(format!("{sweep:?}"), format!("{expected:?}"));

            wave.period = period;
            wave.periodtimer = timer;
            wave.waveframe = if odd {
                32 + rng.below(40)
            } else {
                rng.below(32)
            };
            let mut expected = wave.clone();
            expected.tick(cycles);
            advance_wave(&mut wave, cycles, &mut dividers[2]);
            assert_eq!(format!("{wave:?}"), format!("{expected:?}"));

            noise.period = period;
            noise.periodtimer = timer;
            noise.lfsrfeed = match rng.below(20) {
                0 => rng.below(0x8000),
                n if n % 2 == 0 => 0x4000,
                _ => 0x4040,
            };
            noise.shiftregister = if odd {
                0x8000 + rng.below(0x8000)
            } else {
                rng.below(0x8000)
            };
            let mut expected = noise.clone();
            expected.tick(cycles);
            advance_noise(&mut noise, cycles, &mut dividers[3]);
            assert_eq!(format!("{noise:?}"), format!("{expected:?}"));
        }
    }
}
