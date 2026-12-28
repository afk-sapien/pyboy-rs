// First generated from PyBoy 2.7.0 core/sound.py. Edited by hand since the
// first fix that PyBoy does not have, and the generator is retired (see
// docs/compatibility.md).
// SPDX-License-Identifier: LGPL-3.0-only
#![allow(clippy::new_without_default)]
use crate::state::Codec;
use std::ops::{Deref, DerefMut};

/// One length counter step. The channel turns off when the counter runs out.
fn step_length(length_enable: i64, lengthtimer: &mut i64, enable: &mut i64) {
    if length_enable != 0 && *lengthtimer > 0 {
        *lengthtimer -= 1;
        if *lengthtimer == 0 {
            *enable = 0;
        }
    }
}

/// One envelope step. The envelope stops when the volume would leave 0 to 15.
fn step_envelope(envelopetimer: &mut i64, volume: &mut i64, direction: i64, pace: i64) {
    if *envelopetimer == 0 {
        return;
    }
    *envelopetimer -= 1;
    if *envelopetimer == 0 {
        let newvolume = *volume + if direction != 0 { direction } else { -1 };
        if (0..=15).contains(&newvolume) {
            *envelopetimer = pace;
            *volume = newvolume;
        }
    }
}

/// The volume, direction and pace that a write to NR12, NR22 or NR42 sets.
fn split_envelope(val: i64) -> (i64, i64, i64) {
    ((val >> 4) & 15, (val >> 3) & 1, val & 7)
}

/// The DAC is off, and the channel with it, at volume 0 with a falling envelope.
fn dac_off(envelope_volume: i64, envelope_direction: i64) -> bool {
    envelope_volume == 0 && envelope_direction == 0
}

#[derive(Debug, Clone)]
pub struct ToneChannel {
    pub wavetables: Vec<Vec<i64>>,
    pub wave_duty: i64,
    pub init_length_timer: i64,
    pub envelope_volume: i64,
    pub envelope_direction: i64,
    pub envelope_pace: i64,
    pub sound_period: i64,
    pub length_enable: i64,
    pub enable: i64,
    pub lengthtimer: i64,
    pub envelopetimer: i64,
    pub periodtimer: i64,
    pub period: i64,
    pub waveframe: i64,
    pub volume: i64,
}

impl ToneChannel {
    pub fn new() -> Self {
        Self {
            wavetables: vec![
                vec![0, 0, 0, 0, 0, 0, 0, 1],
                vec![1, 0, 0, 0, 0, 0, 0, 1],
                vec![1, 0, 0, 0, 0, 1, 1, 1],
                vec![0, 1, 1, 1, 1, 1, 1, 0],
            ],
            wave_duty: 0,
            init_length_timer: 0,
            envelope_volume: 0,
            envelope_direction: 0,
            envelope_pace: 0,
            sound_period: 0,
            length_enable: 0,
            enable: 0,
            lengthtimer: 64,
            envelopetimer: 0,
            periodtimer: 0,
            period: 4,
            waveframe: 0,
            volume: 0,
        }
    }

    pub fn getreg(&self, reg: i64) -> i64 {
        match reg {
            0 | 3 => 255,
            1 => (self.wave_duty << 6) | 63,
            2 => (self.envelope_volume << 4) | (self.envelope_direction << 3) | self.envelope_pace,
            4 => (self.length_enable << 6) | 191,
            _ => 0,
        }
    }

    pub fn setreg(&mut self, reg: i64, val: i64, force_length_timer: i64) {
        if self.write(reg, val, force_length_timer) {
            self.trigger();
        }
    }

    /// Returns true when the caller must trigger the channel, as the sweep channel's
    /// trigger does more.
    fn write(&mut self, reg: i64, val: i64, force_length_timer: i64) -> bool {
        match reg {
            1 => {
                if force_length_timer == 0 {
                    self.wave_duty = (val >> 6) & 3;
                }
                self.init_length_timer = val & 63;
                self.lengthtimer = 64 - self.init_length_timer;
            }
            2 => {
                (
                    self.envelope_volume,
                    self.envelope_direction,
                    self.envelope_pace,
                ) = split_envelope(val);
                if dac_off(self.envelope_volume, self.envelope_direction) {
                    self.enable = 0;
                }
            }
            3 => self.set_sound_period((self.sound_period & 1792) | val),
            4 => {
                self.length_enable = (val >> 6) & 1;
                self.set_sound_period(((val << 8) & 1792) | (self.sound_period & 255));
                return val & 128 != 0;
            }
            _ => {}
        }
        false
    }

    fn set_sound_period(&mut self, sound_period: i64) {
        self.sound_period = sound_period;
        self.period = 4 * (2048 - sound_period);
    }

    pub fn tick(&mut self, cycles: i64) {
        self.periodtimer -= cycles;
        while self.periodtimer <= 0 {
            self.periodtimer += self.period;
            self.waveframe = (self.waveframe + 1) % 8;
        }
    }

    pub fn tick_length(&mut self) {
        step_length(self.length_enable, &mut self.lengthtimer, &mut self.enable);
    }

    pub fn tick_envelope(&mut self) {
        step_envelope(
            &mut self.envelopetimer,
            &mut self.volume,
            self.envelope_direction,
            self.envelope_pace,
        );
    }

    pub fn sample(&self) -> i64 {
        if self.enable != 0 {
            self.volume * self.wavetables[self.wave_duty as usize][self.waveframe as usize]
        } else {
            0
        }
    }

    pub fn trigger(&mut self) {
        self.enable = 2;
        if self.lengthtimer == 0 {
            self.lengthtimer = 64;
        }
        self.periodtimer = self.period;
        self.envelopetimer = self.envelope_pace;
        self.volume = self.envelope_volume;
        if dac_off(self.envelope_volume, self.envelope_direction) {
            self.enable = 0;
        }
    }

    pub fn codec(&mut self, codec: &mut Codec) -> Result<(), &'static str> {
        codec.int(&mut self.wave_duty, 1)?;
        codec.int(&mut self.init_length_timer, 1)?;
        codec.int(&mut self.envelope_volume, 1)?;
        codec.int(&mut self.envelope_direction, 1)?;
        codec.int(&mut self.envelope_pace, 1)?;
        codec.int(&mut self.sound_period, 2)?;
        codec.int(&mut self.length_enable, 1)?;
        codec.int(&mut self.enable, 1)?;
        codec.int(&mut self.lengthtimer, 8)?;
        codec.int(&mut self.envelopetimer, 8)?;
        codec.int(&mut self.periodtimer, 8)?;
        codec.int(&mut self.period, 8)?;
        codec.int(&mut self.waveframe, 8)?;
        codec.int(&mut self.volume, 8)?;
        Ok(())
    }
}

/// The tone channel with a period sweep. It derefs to `tone`, as PyBoy's class inherits it.
#[derive(Debug, Clone)]
pub struct SweepChannel {
    pub tone: ToneChannel,
    pub sweep_pace: i64,
    pub sweep_direction: i64,
    pub sweep_magnitude: i64,
    pub sweeptimer: i64,
    pub sweepenable: i64,
    pub shadow: i64,
}

impl Deref for SweepChannel {
    type Target = ToneChannel;
    #[inline(always)]
    fn deref(&self) -> &ToneChannel {
        &self.tone
    }
}

impl DerefMut for SweepChannel {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut ToneChannel {
        &mut self.tone
    }
}

impl SweepChannel {
    pub fn new() -> Self {
        Self {
            tone: ToneChannel::new(),
            sweep_pace: 0,
            sweep_direction: 0,
            sweep_magnitude: 0,
            sweeptimer: 0,
            sweepenable: 0,
            shadow: 0,
        }
    }

    pub fn getreg(&self, reg: i64) -> i64 {
        if reg == 0 {
            (self.sweep_pace << 4) | (self.sweep_direction << 3) | self.sweep_magnitude | 128
        } else {
            self.tone.getreg(reg)
        }
    }

    pub fn setreg(&mut self, reg: i64, val: i64, force_length_timer: i64) {
        if reg == 0 {
            self.sweep_pace = (val >> 4) & 7;
            self.sweep_direction = (val >> 3) & 1;
            self.sweep_magnitude = val & 7;
        } else if self.tone.write(reg, val, force_length_timer) {
            self.trigger();
        }
    }

    pub fn trigger(&mut self) {
        self.tone.trigger();
        if self.enable != 0 {
            self.enable = 1;
        }
        self.shadow = self.sound_period;
        self.sweeptimer = self.sweep_pace;
        self.sweepenable = i64::from(self.sweep_pace != 0 || self.sweep_magnitude != 0);
        if self.sweep_magnitude != 0 {
            self.sweep(false);
        }
    }

    pub fn tick_sweep(&mut self) {
        if self.sweepenable != 0 && self.sweep_pace != 0 {
            self.sweeptimer -= 1;
            if self.sweeptimer == 0 && self.sweep(true) {
                self.sweeptimer = self.sweep_pace;
                self.sweep(false);
            }
        }
    }

    /// Works out the next period, and turns the channel off when it is above 2047.
    /// Returns true when `save` stored it.
    pub fn sweep(&mut self, save: bool) -> bool {
        let change = self.shadow >> self.sweep_magnitude;
        let newper = if self.sweep_direction == 0 {
            self.shadow + change
        } else {
            self.shadow - change
        };
        if newper >= 2048 {
            self.enable = 0;
            return false;
        }
        let stored = save && self.sweep_magnitude != 0;
        if stored {
            self.shadow = newper;
            self.tone.set_sound_period(newper);
        }
        stored
    }

    pub fn codec(&mut self, codec: &mut Codec) -> Result<(), &'static str> {
        self.tone.codec(codec)?;
        codec.int(&mut self.sweep_pace, 1)?;
        codec.int(&mut self.sweep_direction, 1)?;
        codec.int(&mut self.sweep_magnitude, 1)?;
        codec.int(&mut self.sweeptimer, 8)?;
        codec.int(&mut self.sweepenable, 1)?;
        codec.int(&mut self.shadow, 8)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct WaveChannel {
    pub wavetable: Vec<i64>,
    pub cgb: i64,
    pub dacpow: i64,
    pub init_length_timer: i64,
    pub volreg: i64,
    pub sound_period: i64,
    pub length_enable: i64,
    pub enable: i64,
    pub lengthtimer: i64,
    pub periodtimer: i64,
    pub period: i64,
    pub waveframe: i64,
    pub volumeshift: i64,
}

impl WaveChannel {
    pub fn new(cgb: i64) -> Self {
        Self {
            wavetable: vec![255; 16],
            cgb,
            dacpow: 0,
            init_length_timer: 0,
            volreg: 0,
            sound_period: 0,
            length_enable: 0,
            enable: 0,
            lengthtimer: 256,
            periodtimer: 0,
            period: 4,
            waveframe: 0,
            volumeshift: 0,
        }
    }

    pub fn getreg(&self, reg: i64) -> i64 {
        match reg {
            0 => (self.dacpow << 7) | 127,
            1 | 3 => 255,
            2 => (self.volreg << 5) | 159,
            4 => (self.length_enable << 6) | 191,
            _ => 0,
        }
    }

    pub fn setreg(&mut self, reg: i64, val: i64) {
        match reg {
            0 => {
                self.dacpow = (val >> 7) & 1;
                if self.dacpow == 0 {
                    self.enable = 0;
                }
            }
            1 => {
                self.init_length_timer = val;
                self.lengthtimer = 256 - self.init_length_timer;
            }
            2 => {
                self.volreg = (val >> 5) & 3;
                self.volumeshift = if self.volreg > 0 { self.volreg - 1 } else { 4 };
            }
            3 => self.set_sound_period((self.sound_period & 1792) | val),
            4 => {
                self.length_enable = (val >> 6) & 1;
                self.set_sound_period(((val << 8) & 1792) | (self.sound_period & 255));
                if val & 128 != 0 {
                    self.trigger();
                }
            }
            _ => {}
        }
    }

    fn set_sound_period(&mut self, sound_period: i64) {
        self.sound_period = sound_period;
        self.period = 2 * (2048 - sound_period);
    }

    /// The wave RAM byte an access reaches, if any. While the channel plays, CGB
    /// reaches the byte of the current sample, two to a byte, and DMG reaches none.
    fn wave_index(&self, offset: i64) -> Option<usize> {
        if self.enable == 0 {
            Some(offset as usize)
        } else if self.cgb != 0 {
            Some((self.waveframe / 2) as usize)
        } else {
            None
        }
    }

    pub fn getwavebyte(&self, offset: i64) -> i64 {
        self.wave_index(offset)
            .map_or(255, |index| self.wavetable[index])
    }

    pub fn setwavebyte(&mut self, offset: i64, value: i64) {
        if let Some(index) = self.wave_index(offset) {
            self.wavetable[index] = value;
        }
    }

    pub fn tick(&mut self, cycles: i64) {
        self.periodtimer -= cycles;
        while self.periodtimer <= 0 {
            self.periodtimer += self.period;
            self.waveframe = (self.waveframe + 1) % 32;
        }
    }

    pub fn tick_length(&mut self) {
        step_length(self.length_enable, &mut self.lengthtimer, &mut self.enable);
    }

    pub fn sample(&self) -> i64 {
        if self.enable == 0 || self.dacpow == 0 {
            return 0;
        }
        let byte = self.wavetable[(self.waveframe / 2) as usize];
        let sample = if self.waveframe % 2 == 1 {
            byte >> 4
        } else {
            byte
        };
        (sample & 15) >> self.volumeshift
    }

    pub fn trigger(&mut self) {
        self.enable = if self.dacpow != 0 { 4 } else { 0 };
        if self.lengthtimer == 0 {
            self.lengthtimer = 256;
        }
        self.periodtimer = self.period;
    }

    pub fn codec(&mut self, codec: &mut Codec) -> Result<(), &'static str> {
        for byte in &mut self.wavetable[..16] {
            codec.int(byte, 1)?;
        }
        codec.int(&mut self.dacpow, 1)?;
        codec.int(&mut self.init_length_timer, 1)?;
        codec.int(&mut self.volreg, 1)?;
        codec.int(&mut self.sound_period, 2)?;
        codec.int(&mut self.length_enable, 1)?;
        codec.int(&mut self.enable, 1)?;
        codec.int(&mut self.lengthtimer, 8)?;
        codec.int(&mut self.periodtimer, 8)?;
        codec.int(&mut self.period, 8)?;
        codec.int(&mut self.waveframe, 8)?;
        codec.int(&mut self.volumeshift, 8)?;
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct NoiseChannel {
    pub divtable: Vec<i64>,
    pub init_length_timer: i64,
    pub envelope_volume: i64,
    pub envelope_direction: i64,
    pub envelope_pace: i64,
    pub clkpow: i64,
    pub regwid: i64,
    pub clkdiv: i64,
    pub length_enable: i64,
    pub enable: i64,
    pub lengthtimer: i64,
    pub periodtimer: i64,
    pub envelopetimer: i64,
    pub period: i64,
    pub shiftregister: i64,
    pub lfsrfeed: i64,
    pub volume: i64,
}

impl NoiseChannel {
    pub fn new() -> Self {
        Self {
            divtable: vec![8, 16, 32, 48, 64, 80, 96, 112],
            init_length_timer: 0,
            envelope_volume: 0,
            envelope_direction: 0,
            envelope_pace: 0,
            clkpow: 0,
            regwid: 0,
            clkdiv: 0,
            length_enable: 0,
            enable: 0,
            lengthtimer: 64,
            periodtimer: 0,
            envelopetimer: 0,
            period: 8,
            shiftregister: 1,
            lfsrfeed: 0x4000,
            volume: 0,
        }
    }

    pub fn getreg(&self, reg: i64) -> i64 {
        match reg {
            0 | 1 => 255,
            2 => (self.envelope_volume << 4) | (self.envelope_direction << 3) | self.envelope_pace,
            3 => (self.clkpow << 4) | (self.regwid << 3) | self.clkdiv,
            4 => (self.length_enable << 6) | 191,
            _ => 0,
        }
    }

    pub fn setreg(&mut self, reg: i64, val: i64) {
        match reg {
            1 => {
                self.init_length_timer = val & 63;
                self.lengthtimer = 64 - self.init_length_timer;
            }
            2 => {
                (
                    self.envelope_volume,
                    self.envelope_direction,
                    self.envelope_pace,
                ) = split_envelope(val);
                if dac_off(self.envelope_volume, self.envelope_direction) {
                    self.enable = 0;
                }
            }
            3 => {
                self.clkpow = (val >> 4) & 15;
                self.regwid = (val >> 3) & 1;
                self.clkdiv = val & 7;
                self.period = self.divtable[self.clkdiv as usize] << self.clkpow;
                self.lfsrfeed = if self.regwid != 0 { 0x4040 } else { 0x4000 };
            }
            4 => {
                self.length_enable = (val >> 6) & 1;
                if val & 128 != 0 {
                    self.trigger();
                }
            }
            _ => {}
        }
    }

    pub fn tick(&mut self, cycles: i64) {
        self.periodtimer -= cycles;
        while self.periodtimer <= 0 {
            self.periodtimer += self.period;
            let old = self.shiftregister;
            self.shiftregister >>= 1;
            if (old ^ self.shiftregister) & 1 != 0 {
                self.shiftregister |= self.lfsrfeed;
            } else {
                self.shiftregister &= !self.lfsrfeed;
            }
        }
    }

    pub fn tick_length(&mut self) {
        step_length(self.length_enable, &mut self.lengthtimer, &mut self.enable);
    }

    pub fn tick_envelope(&mut self) {
        step_envelope(
            &mut self.envelopetimer,
            &mut self.volume,
            self.envelope_direction,
            self.envelope_pace,
        );
    }

    pub fn sample(&self) -> i64 {
        if self.enable != 0 && self.shiftregister & 1 == 0 {
            self.volume
        } else {
            0
        }
    }

    pub fn trigger(&mut self) {
        self.enable = 8;
        if self.lengthtimer == 0 {
            self.lengthtimer = 64;
        }
        self.periodtimer = self.period;
        self.envelopetimer = self.envelope_pace;
        self.volume = self.envelope_volume;
        self.shiftregister = 0x7fff;
        if dac_off(self.envelope_volume, self.envelope_direction) {
            self.enable = 0;
        }
    }

    pub fn codec(&mut self, codec: &mut Codec) -> Result<(), &'static str> {
        codec.int(&mut self.init_length_timer, 1)?;
        codec.int(&mut self.envelope_volume, 1)?;
        codec.int(&mut self.envelope_direction, 1)?;
        codec.int(&mut self.envelope_pace, 1)?;
        codec.int(&mut self.clkpow, 1)?;
        codec.int(&mut self.regwid, 1)?;
        codec.int(&mut self.clkdiv, 1)?;
        codec.int(&mut self.length_enable, 1)?;
        codec.int(&mut self.enable, 1)?;
        codec.int(&mut self.lengthtimer, 8)?;
        codec.int(&mut self.periodtimer, 8)?;
        codec.int(&mut self.envelopetimer, 8)?;
        codec.int(&mut self.period, 8)?;
        codec.int(&mut self.shiftregister, 8)?;
        codec.int(&mut self.lfsrfeed, 8)?;
        codec.int(&mut self.volume, 8)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cgb_wave_ram_access_while_playing_goes_to_the_current_sample() {
        let mut wave = WaveChannel::new(1);
        wave.wavetable = (0..16).collect();
        wave.enable = 1;
        for waveframe in 0..32 {
            wave.waveframe = waveframe;
            assert_eq!(wave.getwavebyte(3), waveframe / 2);
        }
        for waveframe in 0..32 {
            wave.waveframe = waveframe;
            wave.setwavebyte(3, 100 + waveframe);
            assert_eq!(wave.wavetable[(waveframe / 2) as usize], 100 + waveframe);
        }
        // DMG reads 0xFF and drops writes while the channel plays.
        let mut wave = WaveChannel::new(0);
        wave.enable = 1;
        wave.waveframe = 9;
        wave.setwavebyte(3, 7);
        assert_eq!(wave.getwavebyte(3), 255);
        assert!(wave.wavetable.iter().all(|byte| *byte == 255));
    }
}
