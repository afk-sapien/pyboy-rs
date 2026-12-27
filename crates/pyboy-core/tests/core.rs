use pyboy_core::{
    cpu::{Cpu, FlatBus},
    interaction::{Button, Interaction},
    mb::Machine,
    state::{CLOCK_CAP, REBASE_ABOVE, SECTION_SINCE, SECTION_VERSION},
};

const DEMO: &[u8] = include_bytes!("../../../reference/pyboy-2.7.0/pyboy/default_rom.gb");

#[test]
fn load_low_byte_through_hl_preserves_high_byte_in_optimized_builds() {
    let mut cpu = Cpu {
        hl: std::hint::black_box(0x7a10),
        ..Default::default()
    };
    let mut bus = FlatBus::default();
    bus.memory[0] = std::hint::black_box(0x6e);
    bus.memory[0x7a10] = 0xaf;
    cpu.fetch_and_execute(&mut bus);
    assert_eq!(cpu.hl, 0x7aaf);

    let mut machine = Machine::new(DEMO.to_vec(), None, None, true, 48000).unwrap();
    machine.cpu.pc = std::hint::black_box(0xc100);
    machine.cpu.hl = std::hint::black_box(0xc210);
    machine.write(0xc100, std::hint::black_box(0x6e));
    machine.write(0xc210, 0xaf);
    machine.cpu.fetch_and_execute(&mut machine.mb);
    assert_eq!(machine.cpu.hl, 0xc2af);
}

#[test]
fn native_cpu_wraps_and_pushes_interrupt_return_address() {
    let mut cpu = Cpu {
        pc: 65535,
        sp: 0,
        interrupt_master_enable: true,
        interrupts_flag_register: 5,
        interrupts_enabled_register: 31,
        ..Default::default()
    };
    let mut bus = FlatBus::default();
    assert!(cpu.check_interrupts(&mut bus));
    assert_eq!((cpu.pc, cpu.sp, cpu.cycles), (0x40, 65534, 20));
    assert_eq!(&bus.memory[65534..], &[255, 255]);
    assert_eq!(cpu.interrupts_flag_register, 4);
}

#[test]
fn held_input_only_interrupts_on_press_edge() {
    let mut input = Interaction::default();
    assert_eq!(input.key_event(Button::A, true), 1);
    assert_eq!(input.key_event(Button::A, true), 0);
    assert_eq!(input.key_event(Button::A, false), 0);
}

#[test]
fn native_demo_runs_and_restores_deterministically() {
    let mut machine = Machine::new(DEMO.to_vec(), None, None, true, 48000).unwrap();
    for _ in 0..90 {
        machine.begin_frame(true, true);
        assert!(machine.run_frame().unwrap());
    }
    let checkpoint = machine.save_state().unwrap();
    for _ in 0..5 {
        machine.begin_frame(true, true);
        machine.run_frame().unwrap();
    }
    let expected = machine.save_state().unwrap();
    machine.load_state(&checkpoint).unwrap();
    for _ in 0..5 {
        machine.begin_frame(true, true);
        machine.run_frame().unwrap();
    }
    assert_eq!(machine.save_state().unwrap(), expected);
}

#[test]
fn div_write_with_sound_off_keeps_a_large_clock_state_loadable() {
    let mut machine = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
    for _ in 0..10 {
        machine.begin_frame(false, false);
        machine.run_frame().unwrap();
    }
    // Move every absolute clock far past MAX_CYCLES, as in a long-running save made with sound on.
    let shift = 60_000_000_000_000 - machine.cpu.cycles;
    machine.cpu.cycles += shift;
    machine.mb.lcd.last_cycles += shift;
    machine.mb.timer.last_cycles += shift;
    machine.mb.serial.last_cycles += shift;
    machine.mb.serial.clock += shift;
    let sound = &mut machine.mb.sound;
    sound.cycles = machine.cpu.cycles;
    sound.last_cycles = machine.cpu.cycles;
    sound.cycles_target = sound.cycles as f64 + 100.0;
    sound.cycles_target_512hz = sound.cycles as f64 + 8192.0;
    let state = machine.save_state().unwrap();
    machine.load_state(&state).unwrap();

    machine.mb.timer.div = 16; // the APU divider only resets when this DIV bit is set
    machine.write(0xff04, 0);
    let state = machine.save_state().unwrap();
    machine.load_state(&state).unwrap();
}

#[test]
fn truncated_state_is_atomic_and_wrong_versions_are_rejected() {
    let mut machine = Machine::new(DEMO.to_vec(), None, None, true, 48000).unwrap();
    let before = machine.save_state().unwrap();
    for length in [0, 1, 5, 100, 8192, before.len() - 1] {
        assert!(machine.load_state(&before[..length]).is_err());
        assert_eq!(machine.save_state().unwrap(), before);
    }
    let mut future = before.clone();
    future[0] = 17;
    assert!(machine.load_state(&future).is_err());
    assert_eq!(machine.save_state().unwrap(), before);
}

#[test]
fn every_state_carries_the_section_and_a_state_without_it_loads() {
    let mut machine = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
    for _ in 0..30 {
        machine.begin_frame(false, false);
        machine.run_frame().unwrap();
    }
    let state = machine.save_state().unwrap();
    let body = machine.state_body(&state).unwrap().to_vec();
    assert_eq!(machine.state_body(&body).unwrap(), body);
    let section = &state[body.len()..];
    assert!(SECTION_SINCE.windows(2).all(|pair| pair[0] <= pair[1]));
    // A state that needs no field newer than version 3 is saved as version
    // 3, the bytes 0.2.0 saves.
    let mut header = b"PBRS".to_vec();
    header.extend(3u16.to_le_bytes());
    header.extend(SECTION_SINCE[2]);
    header.extend(11u32.to_le_bytes());
    assert_eq!(section[..13], header);
    // Version 1 with no copy in progress: 8 bytes of stall, then the mode.
    assert_eq!(section[13..21], [0; 8]);
    // Version 2 with no TIMA reload due.
    assert_eq!(section[22], 0xff);
    // Version 3 with no EI delay or halt bug.
    assert_eq!(section[23], 0);
    assert_eq!(section.len(), 24);

    // A state without the section, as PyBoy and pyboy-rs 0.1.9 save it,
    // loads with the section fields idle and saves the same body.
    let mut other = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
    other.load_state(&body).unwrap();
    assert_eq!(other.save_state().unwrap(), state);
    for _ in 0..30 {
        machine.begin_frame(false, false);
        machine.run_frame().unwrap();
        other.begin_frame(false, false);
        other.run_frame().unwrap();
    }
    assert_eq!(other.save_state().unwrap(), machine.save_state().unwrap());
}

#[test]
fn a_bad_or_newer_section_is_refused_without_mutation() {
    let mut machine = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
    machine.begin_frame(false, false);
    machine.run_frame().unwrap();
    let before = machine.save_state().unwrap();
    let at = machine.state_body(&before).unwrap().len();
    let refused = |machine: &mut Machine, state: &[u8], message: &str| {
        let error = machine.load_state(state).unwrap_err();
        assert!(error.contains(message), "{error}");
        assert_eq!(machine.save_state().unwrap(), before);
    };
    let edit = |offset: usize, bytes: &[u8]| {
        let mut state = before.clone();
        state[at + offset..at + offset + bytes.len()].copy_from_slice(bytes);
        state
    };

    // Foreign bytes after the body, and a section cut short or overlong.
    let mut foreign = before[..at].to_vec();
    foreign.extend(b"PBRZ\x01\x00\x00\x02\x00\x09\x00\x00\x00");
    refused(&mut machine, &foreign, "Trailing data");
    refused(&mut machine, &before[..at + 5], "Trailing data");
    refused(&mut machine, &before[..before.len() - 1], "section length");
    let mut longer = before.clone();
    longer.push(0);
    refused(&mut machine, &longer, "section length");
    let overlong = edit(9, &12u32.to_le_bytes());
    refused(&mut machine, &overlong, "section length");
    let unversioned = edit(4, &0u16.to_le_bytes());
    refused(&mut machine, &unversioned, "section version");
    refused(&mut machine, &edit(20, &[4]), "VRAM transfer");
    refused(&mut machine, &edit(22, &[8]), "timer state");
    refused(&mut machine, &edit(23, &[4]), "CPU state");
    // Older sections are shorter: version 2 has no CPU byte, and version 1
    // no timer byte either. With the newer bytes they are refused, and
    // without them they load with those fields idle.
    for (version, length) in [(2u16, 10u32), (1, 9)] {
        let mut older = edit(4, &version.to_le_bytes());
        refused(&mut machine, &older, "section length");
        older.truncate(at + 13 + length as usize);
        older[at + 9..at + 13].copy_from_slice(&length.to_le_bytes());
        machine.load_state(&older).unwrap();
        assert_eq!(machine.save_state().unwrap(), before);
    }

    // A newer version is refused with the release its header names.
    let mut newer = edit(4, &(SECTION_VERSION + 1).to_le_bytes());
    newer[at + 6..at + 9].copy_from_slice(&[0, 3, 1]);
    refused(&mut machine, &newer, "needs pyboy-rs 0.3.1 or newer");
    // The body of a state with a newer section is still its format 15 bytes.
    assert_eq!(machine.state_body(&newer).unwrap(), &before[..at]);
    assert!(machine.state_body(&longer).is_err());
}

#[test]
fn the_ei_delay_and_the_halt_bug_survive_a_state_and_conflicts_are_refused() {
    let mut machine = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
    machine.begin_frame(false, false);
    machine.run_frame().unwrap();
    let at = |machine: &Machine, state: &[u8]| machine.state_body(state).unwrap().len() + 23;
    for (ime_pending, halt_bug, flags) in [(true, false, 1), (false, true, 2), (true, true, 3)] {
        machine.cpu.interrupt_master_enable = false;
        machine.cpu.halted = false;
        machine.cpu.ime_pending = ime_pending;
        machine.cpu.halt_bug = halt_bug;
        let state = machine.save_state().unwrap();
        assert_eq!(state[at(&machine, &state)], flags);
        let mut other = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
        other.load_state(&state).unwrap();
        let cpu = &other.cpu;
        assert_eq!((cpu.ime_pending, cpu.halt_bug), (ime_pending, halt_bug));
        assert_eq!(other.save_state().unwrap(), state);
    }
    // An EI delay with IME already set, or the halt bug on a halted CPU.
    machine.cpu.ime_pending = false;
    machine.cpu.halt_bug = false;
    for (ime, halted, flags) in [(true, false, 1), (false, true, 2)] {
        machine.cpu.interrupt_master_enable = ime;
        machine.cpu.halted = halted;
        let mut state = machine.save_state().unwrap();
        let offset = at(&machine, &state);
        state[offset] = flags;
        let error = machine.load_state(&state).unwrap_err();
        assert!(error.contains("CPU state"), "{error}");
    }
}

#[test]
fn only_lcd_positions_the_lcd_can_reach_load() {
    let mut machine = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
    for _ in 0..90 {
        machine.begin_frame(false, false);
        machine.run_frame().unwrap();
    }
    let lcdc = machine.mb.lcd.lcdc;
    assert_ne!(lcdc & 128, 0);
    // The positions pyboy-rs and PyBoy 2.7.0 write, as the LCD on or off, a
    // restart pending, the STAT mode, the next mode and LY. With the LCD off
    // or a restart pending, LY is 0 in mode 0, and PyBoy keeps any next mode.
    let reached = |on: bool, reset: bool, mode: u8, next: u8, ly: u8| {
        if !on || reset {
            return mode == 0 && ly == 0;
        }
        match (mode, next) {
            (2, 3) | (3, 0) => ly <= 143,
            (0, 2) => ly <= 142,
            (0, 1) => ly == 143,
            (0, 3) => ly == 0,
            (1, 1) => (144..=153).contains(&ly),
            _ => false,
        }
    };
    // The first case ends mode 0 on line 150 of a 144 line table.
    let mut cases = vec![(true, false, 3, 0, 150)];
    for on in [true, false] {
        for reset in [false, true] {
            for mode in 0..4 {
                for next in 0..4 {
                    for ly in [0, 1, 142, 143, 144, 152, 153, 154] {
                        cases.push((on, reset, mode, next, ly));
                    }
                }
            }
        }
    }
    for (on, reset, mode, next, ly) in cases {
        let lcd = &mut machine.mb.lcd;
        lcd.lcdc = if on { lcdc } else { lcdc & 127 };
        lcd.reset = reset;
        lcd.stat = lcd.stat & !3 | mode;
        lcd.next_stat_mode = next;
        lcd.ly = ly;
        let state = machine.save_state().unwrap();
        let mut other = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
        let loaded = other.load_state(&state);
        let case = (on, reset, mode, next, ly);
        if reached(on, reset, mode, next, ly) {
            loaded.unwrap_or_else(|error| panic!("{case:?}: {error}"));
            other.begin_frame(false, false);
            other.run_frame().unwrap();
        } else if loaded.is_ok() {
            other.begin_frame(false, false);
            let _ = other.run_frame();
            panic!("{case:?} loaded");
        } else {
            let error = loaded.unwrap_err();
            assert!(error.contains("LCD position"), "{case:?}: {error}");
        }
    }
}

/// A cartridge of `banks` ROM banks with the header's type and RAM size
/// codes. Each bank starts with its number, low byte first, so banks 1 and
/// 257 differ in their second byte.
fn cart_rom(banks: usize, carttype: u8, ram_code: u8) -> Vec<u8> {
    let mut rom = vec![0; banks * 16384];
    for bank in 0..banks {
        rom[bank * 16384..][..2].copy_from_slice(&(bank as u16).to_le_bytes());
    }
    rom[0x147] = carttype;
    rom[0x148] = banks.trailing_zeros() as u8 - 1;
    rom[0x149] = ram_code;
    rom[0x14d] = rom[0x134..0x14d]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_sub(*byte).wrapping_sub(1));
    rom
}

/// An MBC5 cartridge of 512 ROM banks, 8 MiB.
fn mbc5_512_banks() -> Vec<u8> {
    cart_rom(512, 0x19, 0)
}

#[test]
fn rom_and_ram_without_a_mapper_reads_its_ram_and_ignores_rom_writes() {
    // Types 0x08 and 0x09 wire up to 8 KiB of RAM through a decoder, with
    // no MBC: the RAM always answers, and ROM writes select nothing. Type
    // 0x00 has no RAM.
    for (carttype, ram_code, ram) in [(0x08, 2, true), (0x09, 2, true), (0x00, 0, false)] {
        let rom = cart_rom(2, carttype, ram_code);
        let fresh = || Machine::new(rom.clone(), None, None, false, 48000).unwrap();
        let mut machine = fresh();
        for (address, value) in [(0x0000, 0x0a), (0x2000, 2), (0x4000, 1), (0x6000, 1)] {
            machine.write(address, value);
        }
        assert_eq!(machine.read(0x4000), 1, "type {carttype:#04x}");
        machine.write(0xa000, 0x5a);
        machine.write(0xbfff, 0xa5);
        let expected = if ram { [0x5a, 0xa5] } else { [0xff, 0xff] };
        assert_eq!([machine.read(0xa000), machine.read(0xbfff)], expected);

        // A state keeps the RAM. A state with the RAM disabled or bank 0 in
        // the upper window, as PyBoy and 0.2.0 save it, loads with the RAM
        // answering and bank 1 there.
        let state = machine.save_state().unwrap();
        let mut loaded = fresh();
        loaded.load_state(&state).unwrap();
        assert_eq!([loaded.read(0xa000), loaded.read(0xbfff)], expected);
        assert_eq!(loaded.save_state().unwrap(), state);
        machine.mb.cartridge.rambank_enabled = !ram;
        machine.mb.cartridge.rombank_selected = 0;
        let old = machine.save_state().unwrap();
        loaded.load_state(&old).unwrap();
        assert_eq!(loaded.read(0x4000), 1);
        assert_eq!([loaded.read(0xa000), loaded.read(0xbfff)], expected);
        assert_eq!(loaded.save_state().unwrap(), state);
    }
}

#[test]
fn an_mbc5_ram_bank_past_the_cartridge_ram_is_refused() {
    // MBC5 selects RAM bank value % banks, here 4, so no state holds a bank
    // past the RAM a state keeps.
    let rom = cart_rom(4, 0x1b, 3);
    let fresh = || Machine::new(rom.clone(), None, None, false, 48000).unwrap();
    let mut machine = fresh();
    machine.write(0x4000, 6);
    assert_eq!(machine.mb.cartridge.rambank_selected, 2);
    machine.mb.cartridge.rambank_selected = 4;
    let state = machine.save_state().unwrap();
    let error = fresh().load_state(&state).unwrap_err();
    assert!(error.contains("RAM bank"), "{error}");
}

#[test]
fn an_mbc5_rom_bank_above_255_survives_a_state() {
    let rom = mbc5_512_banks();
    let fresh = || Machine::new(rom.clone(), None, None, false, 48000).unwrap();
    let window = |machine: &mut Machine| [machine.read(0x4000), machine.read(0x4001)];
    // Bank 257: the low 8 bits at 0x2000 and bit 8 at 0x3000.
    let mut machine = fresh();
    machine.write(0x2000, 1);
    machine.write(0x3000, 1);
    assert_eq!(window(&mut machine), [1, 1]);
    let state = machine.save_state().unwrap();
    let mut loaded = fresh();
    loaded.load_state(&state).unwrap();
    assert_eq!(window(&mut loaded), [1, 1]);
    assert_eq!(loaded.save_state().unwrap(), state);

    // Bank 1 saves what 0.2.0 saves for bank 257 too: the body with the low
    // byte, as PyBoy saves it, and a version 3 section.
    let mut low = fresh();
    low.write(0x2000, 1);
    assert_eq!(window(&mut low), [1, 0]);
    let low = low.save_state().unwrap();
    let at = machine.state_body(&state).unwrap().len();
    assert_eq!(state[..at], low[..at]);
    assert_eq!(low[at + 4..at + 13], [3, 0, 0, 2, 0, 11, 0, 0, 0]);
    // Bank 257 adds bit 8 in a version 4 section, after the version 3 fields.
    assert_eq!(SECTION_VERSION, 4);
    let mut section = low[at..].to_vec();
    section[4..6].copy_from_slice(&SECTION_VERSION.to_le_bytes());
    section[6..9].copy_from_slice(&SECTION_SINCE[usize::from(SECTION_VERSION) - 1]);
    section[9..13].copy_from_slice(&12u32.to_le_bytes());
    section.push(1);
    assert_eq!(state[at..], section);

    // A state without bit 8, from 0.2.0 or PyBoy, loads bank 1 as before.
    for old in [&low[..], &low[..at]] {
        let mut loaded = fresh();
        loaded.load_state(old).unwrap();
        assert_eq!(window(&mut loaded), [1, 0]);
    }

    // High bits above bit 8, or bit 8 on a cartridge other than MBC5, are
    // refused.
    let refused = |machine: &mut Machine, state: &[u8]| {
        let before = machine.save_state().unwrap();
        let error = machine.load_state(state).unwrap_err();
        assert!(error.contains("ROM bank"), "{error}");
        assert_eq!(machine.save_state().unwrap(), before);
    };
    let mut wide = state.clone();
    *wide.last_mut().unwrap() = 2;
    refused(&mut fresh(), &wide);
    let mut demo = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
    let mut other = demo.save_state().unwrap();
    let at = demo.state_body(&other).unwrap().len();
    other[at + 4..at + 13].copy_from_slice(&section[4..13]);
    other.push(1);
    refused(&mut demo, &other);
}

#[test]
fn mbc3_ram_banks_read_and_write_the_same_bytes() {
    // (RAM size code, bank written, bank that shares its RAM). Without a
    // clock, a select of 8 to 12 picks a RAM bank by its low bits, as in
    // SameBoy and Gambatte. With 64 KiB of RAM (MBC30) banks 4 to 7 hold
    // their own bytes.
    let ends = |machine: &mut Machine| [machine.read(0xa000), machine.read(0xbfff)];
    for (ram_code, bank, alias) in [(3, 9, 1), (3, 12, 0), (2, 10, 0), (5, 5, 5), (5, 12, 4)] {
        let rom = cart_rom(4, 0x13, ram_code);
        let fresh = || Machine::new(rom.clone(), None, None, false, 48000).unwrap();
        let mut machine = fresh();
        machine.write(0x0000, 0x0a);
        machine.write(0x4000, bank);
        machine.write(0xa000, 0x77);
        machine.write(0xbfff, 0x88);
        assert_eq!(ends(&mut machine), [0x77, 0x88], "{bank}");
        machine.write(0x4000, alias);
        assert_eq!(ends(&mut machine), [0x77, 0x88], "{bank}");
        machine.write(0x4000, bank);

        // A state from 0.2.0 or PyBoy can hold the select of 8 to 12. It
        // loads as the bank that select picks now.
        machine.mb.cartridge.rambank_selected = usize::from(bank);
        let state = machine.save_state().unwrap();
        let mut loaded = fresh();
        loaded.load_state(&state).unwrap();
        assert_eq!(ends(&mut loaded), [0x77, 0x88], "{bank}");
        loaded.write(0xa000, 0x99);
        loaded.write(0x4000, alias);
        assert_eq!(loaded.read(0xa000), 0x99, "{bank}");
    }
}

#[test]
fn a_value_too_wide_for_its_state_field_is_refused_at_save() {
    let mut machine = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
    machine.cpu.a = 0x100;
    let error = machine.save_state().unwrap_err();
    assert!(error.contains("too wide"), "{error}");
}

fn mbc3_rtc_demo() -> Vec<u8> {
    let mut rom = DEMO.to_vec();
    rom[0x147] = 0x10;
    rom[0x14d] = rom[0x134..0x14d]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_sub(*byte).wrapping_sub(1));
    rom
}

#[test]
fn machine_clock_lock_counts_completed_frames_only_when_following() {
    for follow in [false, true] {
        let mut machine = Machine::new(mbc3_rtc_demo(), None, None, false, 48000).unwrap();
        assert!(machine.rtc().is_ok());
        machine
            .rtc_mut()
            .unwrap()
            .lock_clock(1_000.0, follow)
            .unwrap();
        for _ in 0..30 {
            machine.begin_frame(false, false);
            assert!(machine.run_frame().unwrap());
        }
        let expected = if follow {
            1_000.0 + 30.0 * 4389.0 / 262144.0
        } else {
            1_000.0
        };
        assert_eq!(machine.clock_now().unwrap(), expected);
    }
    let mut plain = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
    assert!(plain.rtc().is_err() && plain.clock_now().is_err() && plain.rtc_mut().is_err());
}

/// An MBC3 clock machine with RAM and clock access enabled and the clock
/// locked at `at`, reading `elapsed` seconds.
fn locked_rtc_machine(elapsed: f64, at: f64) -> Machine {
    let mut machine = Machine::new(mbc3_rtc_demo(), None, None, false, 48000).unwrap();
    machine.write(0x0000, 0x0a);
    let rtc = machine.rtc_mut().unwrap();
    rtc.timezero = at - elapsed;
    rtc.lock_clock(at, false).unwrap();
    machine
}

fn latch_and_read(machine: &mut Machine) -> [u8; 5] {
    machine.write(0x6000, 0);
    machine.write(0x6000, 1);
    let mut out = [0; 5];
    for (slot, register) in out.iter_mut().zip(8u8..=12) {
        machine.write(0x4000, register);
        *slot = machine.read(0xa000);
    }
    out
}

#[test]
fn loading_a_state_rebuilds_the_latch_from_the_loaded_clock() {
    let at = 1_000_000.0;
    let mut source = locked_rtc_machine(3_600.0, at);
    for _ in 0..10 {
        source.begin_frame(false, false);
        source.run_frame().unwrap();
    }
    assert_eq!(latch_and_read(&mut source), [0, 0, 1, 0, 0]);
    source
        .rtc_mut()
        .unwrap()
        .lock
        .as_mut()
        .unwrap()
        .advance(125.0)
        .unwrap();
    // The state is saved with a stale latch and the latch command set.
    let state = source.save_state().unwrap();

    let mut first = locked_rtc_machine(0.0, at + 125.0);
    let mut second = locked_rtc_machine(9e6, at + 125.0);
    {
        let rtc = second.rtc_mut().unwrap();
        rtc.latch = [1, 2, 3, 4, 1];
        rtc.latch_enabled = true;
    }
    for machine in [&mut first, &mut second] {
        machine.load_state(&state).unwrap();
        let rtc = machine.rtc().unwrap();
        assert_eq!(rtc.latch, [5, 2, 1, 0, 0]);
        assert!(!rtc.latch_enabled);
    }
    assert_eq!(first.save_state().unwrap(), second.save_state().unwrap());
    assert_eq!(
        first.save_execution_runtime().unwrap(),
        second.save_execution_runtime().unwrap()
    );
    // A bare 0x6000 <- 1 latches on both, whatever the loaders had before.
    for machine in [&mut first, &mut second] {
        machine
            .rtc_mut()
            .unwrap()
            .lock
            .as_mut()
            .unwrap()
            .advance(1.0)
            .unwrap();
        machine.write(0x6000, 1);
        assert_eq!(machine.rtc().unwrap().latch[0], 6);
    }
}

/// The frozen reading of a halted clock once the next frame starts.
fn frozen_at_next_frame(machine: &mut Machine) -> f64 {
    machine.begin_frame(false, false);
    let rtc = machine.rtc().unwrap();
    assert!(rtc.halted() && !rtc.unsettled());
    rtc.frozen
}

#[test]
fn a_halted_clock_round_trips_through_a_state_at_the_same_reading() {
    let at = 1_000_000.0;
    let mut source = locked_rtc_machine(0.0, at);
    let rtc = source.rtc_mut().unwrap();
    rtc.set_halt(true, at);
    rtc.frozen = 12_345.0;
    rtc.lock.as_mut().unwrap().advance(500.0).unwrap();
    let state = source.save_state().unwrap();
    let runtime = source.save_execution_runtime().unwrap();
    let lock = source.rtc().unwrap().lock.clone();

    let mut same = locked_rtc_machine(0.0, at + 500.0);
    same.load_state(&state).unwrap();
    // Until its first use the loaded clock writes back the loaded base.
    assert_eq!(same.save_state().unwrap(), state);
    assert_eq!(frozen_at_next_frame(&mut same), 12_345.0);
    source.begin_frame(false, false);
    assert_eq!(same.save_state().unwrap(), source.save_state().unwrap());
    // Loading first and applying the saved lock afterwards gives the same
    // frozen value and latch, whatever the host clock read at load.
    let mut host = Machine::new(mbc3_rtc_demo(), None, None, false, 48000).unwrap();
    host.load_state_at(&state, 2e9).unwrap();
    host.rtc_mut().unwrap().lock = lock.clone();
    assert_eq!(frozen_at_next_frame(&mut host), 12_345.0);
    assert_eq!(host.rtc().unwrap().latch, same.rtc().unwrap().latch);
    // A loader at another reading freezes at that reading less the base.
    let mut later = locked_rtc_machine(0.0, at + 510.0);
    later.load_state(&state).unwrap();
    assert_eq!(frozen_at_next_frame(&mut later), 12_355.0);
    // An execution checkpoint restores the frozen value exactly anyway.
    later.load_execution(&state, &runtime, 7).unwrap();
    assert_eq!(later.rtc().unwrap().frozen, 12_345.0);
    assert!(!later.rtc().unwrap().unsettled());
    // On the host clock a settled halted clock ignores host time, and a
    // state written at one instant is the same whenever it is written then.
    let mut host = Machine::new(mbc3_rtc_demo(), None, None, false, 48000).unwrap();
    host.load_state_at(&state, 2e9).unwrap();
    host.rtc_mut().unwrap().settle(2e9);
    assert_eq!(host.rtc().unwrap().frozen, 2e9 - (at + 500.0 - 12_345.0));
    assert_eq!(host.rtc().unwrap().registers(9e9).seconds, 5);
    assert_eq!(
        host.save_state_at(3e9).unwrap(),
        host.save_state_at(3e9).unwrap()
    );
}

#[test]
fn running_clock_states_keep_the_old_layout_and_bad_flags_are_rejected() {
    let at = 1_000_000.0;
    let mut machine = locked_rtc_machine(77.0, at);
    let state = machine.save_state().unwrap();
    // The clock fields are the old ones: base, halt, carry, at the old offset.
    let base = (at - 77.0).to_le_bytes();
    let offset = state
        .windows(10)
        .position(|window| window[..8] == base && window[8..] == [0, 0])
        .expect("clock fields");
    let mut other = locked_rtc_machine(0.0, 5.0);
    other.load_state(&state).unwrap();
    assert_eq!(other.save_state().unwrap(), state);
    for (index, value) in [(8, 2), (9, 2)] {
        let mut bad = state.clone();
        bad[offset + index] = value;
        assert!(other.load_state(&bad).is_err());
    }
    // A state written with halt set by an older build (where halt did not
    // stop the clock) loads frozen at the loader's reading.
    let mut halted = state.clone();
    halted[offset + 8] = 1;
    machine.load_state(&halted).unwrap();
    assert_eq!(frozen_at_next_frame(&mut machine), 77.0);
}

#[test]
fn only_a_halted_clock_writes_runtime_version_two() {
    let mut machine = locked_rtc_machine(10.0, 1_000.0);
    let state = machine.save_state().unwrap();
    let runtime = machine.save_execution_runtime().unwrap();
    // A running clock keeps the 0.1.1 layout, so old recordings compare equal.
    assert_eq!(runtime[0], 1);
    machine.load_execution(&state, &runtime, 3).unwrap();
    assert_eq!(machine.save_execution_runtime().unwrap(), runtime);
    let mut future = runtime.clone();
    future[0] = 4;
    assert!(machine.load_execution(&state, &future, 3).is_err());

    machine.rtc_mut().unwrap().set_halt(true, 1_000.0);
    let state = machine.save_state().unwrap();
    let halted = machine.save_execution_runtime().unwrap();
    assert_eq!(halted[0], 2);
    // Version 2 is version 1 followed by the frozen reading.
    assert_eq!(halted[1..halted.len() - 8], runtime[1..]);
    assert_eq!(halted[halted.len() - 8..], 10.0f64.to_le_bytes());
    // A version 1 runtime of a halted clock (from 0.1.1) leaves it pending
    // from the state's base, so it freezes at the reading the state gives.
    let mut old = halted[..halted.len() - 8].to_vec();
    old[0] = 1;
    machine.rtc_mut().unwrap().frozen = 99.0;
    machine.load_execution(&state, &old, 3).unwrap();
    assert!(machine.rtc().unwrap().pending);
    assert_eq!(frozen_at_next_frame(&mut machine), 10.0);
    machine.load_execution(&state, &halted, 3).unwrap();
    assert_eq!(machine.save_execution_runtime().unwrap(), halted);
    // A running clock must not carry a frozen reading.
    machine.rtc_mut().unwrap().set_halt(false, 1_000.0);
    let state = machine.save_state().unwrap();
    let mut bad = halted.clone();
    let len = bad.len();
    bad[len - 8..].copy_from_slice(&5.0f64.to_le_bytes());
    assert!(machine.load_execution(&state, &bad, 3).is_err());
}

#[test]
fn non_rtc_runtime_keeps_version_one() {
    let mut machine = Machine::new(DEMO.to_vec(), None, None, false, 48000).unwrap();
    assert_eq!(machine.save_execution_runtime().unwrap()[0], 1);
}

/// A rate with exactly 88 cycles per sample. The float sample deadlines are
/// then whole numbers at any clock, so audio compares sample for sample.
const EXACT_RATE: u32 = 47880;

fn new_machine(cgb: bool, sound: bool, rate: u32) -> Machine {
    let mut rom = DEMO.to_vec();
    if cgb {
        rom[0x143] = 0x80;
        rom[0x14d] = rom[0x134..0x14d]
            .iter()
            .fold(0u8, |sum, byte| sum.wrapping_sub(*byte).wrapping_sub(1));
    }
    Machine::new(rom, None, None, sound, rate).unwrap()
}

/// A powered-on machine of the same kind, to load states into.
fn fresh_like(machine: &Machine) -> Machine {
    let sound = &machine.mb.sound;
    new_machine(machine.mb.cgb, sound.emulate, sound.sample_rate)
}

fn run_frames(machine: &mut Machine, frames: usize) {
    for _ in 0..frames {
        machine.begin_frame(true, true);
        assert!(machine.run_frame().unwrap());
    }
}

fn dmg_machine(sound: bool) -> Machine {
    let mut machine = new_machine(false, sound, EXACT_RATE);
    run_frames(&mut machine, 120);
    machine
}

/// The CGB demo after its boot animation, switched to double speed the way
/// a speed switch at a frame end leaves it.
fn double_speed_machine() -> Machine {
    let mut machine = new_machine(true, true, EXACT_RATE);
    run_frames(&mut machine, 200);
    machine.mb.key1 = 0x80;
    machine.mb.double_speed = true;
    machine.mb.lcd.speed_shift = 1;
    machine.mb.sound.speed_shift = 1;
    run_frames(&mut machine, 30);
    machine
}

/// Move every absolute clock forward as a run that much longer would have.
/// This restates the clock list instead of calling the rebase. The APU
/// divider grows by a multiple of 8, so its phase stays.
fn shift_clocks(machine: &mut Machine, cpu: i64, sound: i64) {
    machine.cpu.cycles += cpu;
    let mb = &mut machine.mb;
    for clock in [
        &mut mb.lcd.last_cycles,
        &mut mb.sound.last_cycles,
        &mut mb.timer.last_cycles,
        &mut mb.serial.last_cycles,
        &mut mb.serial.clock,
        &mut mb.serial.clock_target,
    ] {
        *clock += cpu;
    }
    let apu = &mut mb.sound;
    if apu.emulate {
        apu.cycles += sound;
        apu.cycles_target += sound as f64;
        apu.cycles_target_512hz += sound as f64;
        apu.div_apu += (sound >> 16) << 3;
    }
}

/// Every clock as an offset from the CPU or sound clock it runs against.
fn clock_offsets(machine: &Machine) -> Vec<f64> {
    let (cpu, mb) = (machine.cpu.cycles, &machine.mb);
    let apu = &mb.sound;
    vec![
        (cpu - mb.lcd.last_cycles) as f64,
        (cpu - apu.last_cycles) as f64,
        (cpu - mb.timer.last_cycles) as f64,
        (cpu - mb.serial.last_cycles) as f64,
        (cpu - mb.serial.clock) as f64,
        (mb.serial.clock_target - mb.serial.clock) as f64,
        apu.cycles_target - apu.cycles as f64,
        apu.cycles_target_512hz - apu.cycles as f64,
        (apu.div_apu % 8) as f64,
    ]
}

/// Start all four channels with length counters, envelopes and a sweep, so
/// every step of the APU divider shows in the samples.
fn play_notes(machine: &mut Machine) {
    let registers = [
        (0xff26, 0x80),
        (0xff24, 0x77),
        (0xff25, 0xff),
        (0xff10, 0x15),
        (0xff11, 0x94),
        (0xff12, 0xf3),
        (0xff13, 0x40),
        (0xff14, 0xc6),
        (0xff16, 0x72),
        (0xff17, 0x5d),
        (0xff18, 0x90),
        (0xff19, 0xc7),
        (0xff1a, 0x00),
    ];
    for (address, value) in registers {
        machine.write(address, value);
    }
    for address in 0xff30..0xff40u16 {
        machine.write(address, (address as u8).wrapping_mul(37));
    }
    let registers = [
        (0xff1a, 0x80),
        (0xff1b, 0xc0),
        (0xff1c, 0x20),
        (0xff1d, 0x10),
        (0xff1e, 0xc6),
        (0xff20, 0x30),
        (0xff21, 0xf2),
        (0xff22, 0x52),
        (0xff23, 0xc0),
    ];
    for (address, value) in registers {
        machine.write(address, value);
    }
}

/// Run two machines frame by frame with the same notes and require the same
/// screen every frame. Audio and the sound clocks must match too when
/// cycles per sample is whole.
fn assert_same_run(a: &mut Machine, b: &mut Machine, frames: usize) {
    let exact = a.mb.sound.cycles_per_sample.fract() == 0.0;
    let mut sounding = 0;
    for frame in 0..frames {
        for machine in [&mut *a, &mut *b] {
            if frame % 30 == 0 {
                play_notes(machine);
            }
            machine.begin_frame(true, true);
            assert!(machine.run_frame().unwrap());
        }
        assert!(
            a.mb.lcd.framebuffer == b.mb.lcd.framebuffer,
            "screen at frame {frame}"
        );
        if exact {
            assert_eq!(
                a.mb.sound.samples(),
                b.mb.sound.samples(),
                "audio at frame {frame}"
            );
        }
        sounding += a.mb.sound.samples().iter().filter(|&&s| s != 0).count();
    }
    assert!(a.mb.ram == b.mb.ram);
    let compared = if exact { 9 } else { 6 };
    assert_eq!(clock_offsets(a)[..compared], clock_offsets(b)[..compared]);
    assert_eq!(a.mb.sound.emulate, sounding > 0);
}

#[test]
fn state_saved_past_the_old_cap_loads_with_all_progress_kept() {
    for mut short in [dmg_machine(true), double_speed_machine()] {
        play_notes(&mut short);
        run_frames(&mut short, 5);
        let mut long = short.clone();
        let shift = CLOCK_CAP + (5 << 36);
        shift_clocks(&mut long, shift, shift >> short.mb.sound.speed_shift);
        assert!(long.cpu.cycles > CLOCK_CAP);
        let state = long.save_state().unwrap();

        let mut loaded = fresh_like(&short);
        loaded.load_state(&state).unwrap();
        assert!(((1 << 40)..(1 << 41)).contains(&loaded.cpu.cycles));
        assert_eq!(loaded.cpu.cycles % (1 << 40), long.cpu.cycles % (1 << 40));
        assert_eq!(
            loaded.mb.sound.cycles % (1 << 39),
            long.mb.sound.cycles % (1 << 39)
        );
        assert_eq!(clock_offsets(&loaded), clock_offsets(&long));
        assert!(loaded.mb.sound.div_apu < 8);
        assert!(loaded.mb.ram == short.mb.ram);
        assert!(loaded.mb.lcd.framebuffer == short.mb.lcd.framebuffer);
        assert_eq!(loaded.cpu.pc, short.cpu.pc);

        // The rebased state is under the cap and loads exactly as saved.
        let again = loaded.save_state().unwrap();
        let mut reloaded = fresh_like(&short);
        reloaded.load_state(&again).unwrap();
        assert_eq!(reloaded.save_state().unwrap(), again);
        assert_same_run(&mut short, &mut loaded, 1500);
    }
}

#[test]
fn only_a_state_past_the_old_cap_is_rebased_on_load() {
    let short = dmg_machine(true);
    let load = |cycles: i64| {
        let mut long = short.clone();
        let shift = cycles - short.cpu.cycles;
        shift_clocks(&mut long, shift, shift);
        let state = long.save_state().unwrap();
        let mut loaded = fresh_like(&short);
        loaded.load_state(&state)?;
        Ok::<_, String>((loaded.cpu.cycles, loaded.save_state().unwrap() == state))
    };
    assert_eq!(load(CLOCK_CAP), Ok((CLOCK_CAP, true)));
    assert_eq!(load(CLOCK_CAP + 1), Ok(((1 << 40) + 1, false)));

    // A state no rebase can bring under the cap is still refused and leaves
    // the machine as it was.
    let mut broken = short.clone();
    shift_clocks(&mut broken, CLOCK_CAP, CLOCK_CAP);
    broken.mb.timer.last_cycles = 0;
    let state = broken.save_state().unwrap();
    let mut machine = fresh_like(&short);
    let before = machine.save_state().unwrap();
    assert!(machine.load_state(&state).is_err());
    assert_eq!(machine.save_state().unwrap(), before);
}

#[test]
fn a_frame_ending_past_half_the_cap_rebases() {
    let short = dmg_machine(true);
    let mut probe = short.clone();
    run_frames(&mut probe, 1);
    for (over, expected) in [(0, REBASE_ABOVE), (1, (1 << 40) + 1)] {
        let mut long = short.clone();
        let shift = REBASE_ABOVE - probe.cpu.cycles + over;
        shift_clocks(&mut long, shift, shift);
        run_frames(&mut long, 1);
        assert_eq!(long.cpu.cycles, expected);
        assert_eq!(clock_offsets(&long), clock_offsets(&probe));
        assert!(long.mb.lcd.framebuffer == probe.mb.lcd.framebuffer);
        assert_eq!(long.mb.sound.samples(), probe.mb.sound.samples());
    }
}

#[test]
fn a_run_across_the_rebase_matches_the_same_run_at_small_clocks() {
    // At 48 kHz the sample deadlines are fractions that round on a coarser
    // float grid at large clocks, before any rebase, so only the screen,
    // RAM and CPU clocks compare there.
    let mut default_rate = new_machine(false, true, 48000);
    run_frames(&mut default_rate, 120);
    for (mut short, frames) in [
        (dmg_machine(true), 2400),
        (dmg_machine(false), 1200),
        (double_speed_machine(), 1500),
        (default_rate, 1200),
    ] {
        let mut long = short.clone();
        // Some 15 to 25 million cycles short of the rebase.
        let shift = REBASE_ABOVE - (1 << 25);
        shift_clocks(&mut long, shift, shift >> short.mb.sound.speed_shift);
        assert!(long.cpu.cycles < REBASE_ABOVE);
        assert_same_run(&mut short, &mut long, frames);
        assert!(long.cpu.cycles < 1 << 41);

        // Saving and loading the rebased run is exact.
        let state = long.save_state().unwrap();
        let mut loaded = fresh_like(&long);
        loaded.load_state(&state).unwrap();
        assert_eq!(loaded.save_state().unwrap(), state);
        assert_same_run(&mut short, &mut loaded, 60);
    }
}

/// The same machine with the instruction cache off, which fetches and
/// decodes every instruction through the bus.
#[cfg(feature = "instruction-cache-switch")]
fn fetching_copy(machine: &Machine) -> Machine {
    let mut copy = machine.clone();
    copy.mb.instruction_cache = false;
    copy
}

#[test]
#[cfg(feature = "instruction-cache-switch")]
fn the_instruction_cache_runs_the_same_frames_as_fetching() {
    const BUTTONS: [Button; 8] = [
        Button::Start,
        Button::A,
        Button::Right,
        Button::Down,
        Button::B,
        Button::Left,
        Button::Up,
        Button::Select,
    ];
    for cgb in [false, true] {
        // From power on, so the boot ROM and its unmapping run too.
        let mut cached = new_machine(cgb, true, EXACT_RATE);
        let mut fetched = fetching_copy(&cached);
        for frame in 0..400 {
            let button = BUTTONS[frame / 25 % BUTTONS.len()];
            for machine in [&mut cached, &mut fetched] {
                match frame % 25 {
                    0 => machine.button(button, true),
                    6 => machine.button(button, false),
                    _ => {}
                }
                // Rendered and unrendered frames, as an app runs them.
                machine.begin_frame(frame % 4 == 0, true);
                assert!(machine.run_frame().unwrap());
            }
            assert_eq!(
                cached.save_state().unwrap(),
                fetched.save_state().unwrap(),
                "cgb {cgb}, frame {frame}"
            );
            assert_eq!(cached.mb.sound.samples(), fetched.mb.sound.samples());
        }
        assert!(cached.mb.instruction_cache_bytes() > 0);
        assert_eq!(fetched.mb.instruction_cache_bytes(), 0);
    }
}

#[test]
#[cfg(feature = "instruction-cache-switch")]
fn a_rom_patch_reaches_code_the_cache_already_decoded() {
    // Each way to write ROM bytes: through the cartridge, through the ROM
    // slice, and through the motherboard as the Python ROM writes do. Only
    // the last keeps the decoded instructions that do not read the bytes.
    for way in 0..3 {
        let mut cached = new_machine(false, false, 48000);
        run_frames(&mut cached, 120);
        let mut fetched = fetching_copy(&cached);
        let mut unpatched = cached.clone();
        // The demo idles in a loop in ROM, so the frame ends inside code
        // that ran, and was decoded, many times.
        let pc = cached.cpu.pc as usize;
        assert!(pc < 0x8000, "the demo idles at {pc:#x}");
        let (bank, address) = if pc < 0x4000 {
            (0, pc)
        } else {
            (cached.mb.cartridge.rombank_selected, pc - 0x4000)
        };
        for machine in [&mut cached, &mut fetched] {
            for address in address.saturating_sub(8)..(address + 8).min(0x4000) {
                let address16 = u16::try_from(address).unwrap();
                match way {
                    0 => machine
                        .mb
                        .cartridge
                        .override_rom(bank, address16, 0)
                        .unwrap(),
                    1 => machine.mb.cartridge.rom[bank * 16384 + address] = 0,
                    _ => machine.mb.override_rom(bank, address16, 0).unwrap(),
                }
            }
        }
        for frame in 0..60 {
            let mut results = Vec::new();
            for machine in [&mut cached, &mut fetched, &mut unpatched] {
                machine.begin_frame(true, false);
                results.push(machine.run_frame());
            }
            assert_eq!(results[0], results[1], "way {way}, frame {frame}");
            assert_eq!(
                cached.save_state().unwrap(),
                fetched.save_state().unwrap(),
                "way {way}, frame {frame}"
            );
            if results[0].is_err() {
                break;
            }
        }
        assert_ne!(
            cached.save_state().unwrap(),
            unpatched.save_state().unwrap(),
            "way {way}: the patched code ran"
        );
    }
}

/// Run the instruction under a breakpoint that stopped `machine`, as the
/// Python hooks do. `set` puts the byte back when given true and the
/// breakpoint when given false.
#[cfg(feature = "instruction-cache-switch")]
fn step_over(machine: &mut Machine, set: impl Fn(&mut Machine, bool)) {
    set(machine, true);
    // As the Python step_instruction and clear_breakpoint do.
    machine.mb.singlestep = false;
    machine.cpu.bail = false;
    machine.cpu.tick(&mut machine.mb, 4).unwrap();
    let cycles = machine.cpu.cycles;
    machine.mb.sound.tick(cycles);
    if machine.mb.serial.tick(cycles) {
        machine.cpu.set_interruptflag(8);
    }
    if machine.mb.timer.tick(cycles) {
        machine.cpu.set_interruptflag(4);
    }
    let flags = machine.mb.lcd.tick(cycles);
    machine.cpu.set_interruptflag(flags);
    machine.mb.singlestep = false;
    machine.mb.singlestep_latch = false;
    machine.cpu.bail = false;
    set(machine, false);
}

#[test]
#[cfg(feature = "instruction-cache-switch")]
fn a_breakpoint_on_running_code_runs_as_fetching_does() {
    // A breakpoint as the Python hooks set one, on a byte of code that runs
    // every frame: write 0xdb, and on every stop put the byte back, run its
    // instruction, and write 0xdb again. Every write goes through the
    // motherboard, so only the decoded instructions that read it drop.
    let mut cached = new_machine(false, false, 48000);
    run_frames(&mut cached, 120);
    let mut fetched = fetching_copy(&cached);
    let pc = cached.cpu.pc as usize;
    assert!(pc < 0x4000, "the demo idles at {pc:#x}");
    let address = u16::try_from(pc).unwrap();
    let original = cached.mb.cartridge.rom[pc];
    // Stepping over the breakpoint runs the same instruction, so the states
    // match even when a machine misses a stop. The stop counts tell.
    let mut stops = [0; 2];
    for machine in [&mut cached, &mut fetched] {
        machine.mb.override_rom(0, address, 0xdb).unwrap();
    }
    for frame in 0..60 {
        for (index, machine) in [&mut cached, &mut fetched].into_iter().enumerate() {
            machine.begin_frame(frame % 4 == 0, false);
            while !machine.run_frame().unwrap() {
                assert_eq!(machine.cpu.pc as usize, pc, "frame {frame}");
                step_over(machine, |machine, stopped| {
                    let byte = if stopped { original } else { 0xdb };
                    machine.mb.override_rom(0, address, byte).unwrap();
                });
                stops[index] += 1;
            }
        }
        assert_eq!(stops[0], stops[1], "frame {frame}");
        assert_eq!(
            cached.save_state().unwrap(),
            fetched.save_state().unwrap(),
            "frame {frame}"
        );
    }
    assert!(stops[0] >= 60, "the breakpoint stopped {} times", stops[0]);
}

/// `dec a` and `jr nz` back to it.
#[cfg(feature = "instruction-cache-switch")]
const COUNTDOWN: [u8; 3] = [0x3d, 0x20, 0xfd];

/// Every start value of A, with slices that end at every instruction near
/// the start of the countdown and near its end, and in the middle of it.
#[test]
#[cfg(feature = "instruction-cache-switch")]
fn a_countdown_in_high_ram_runs_as_fetching_does() {
    let mut cached = new_machine(false, false, 48000);
    run_frames(&mut cached, 120);
    let mut fetched = fetching_copy(&cached);
    // The first and last place in high RAM it fits.
    for start in [0xff80u16, 0xfffc] {
        for machine in [&mut cached, &mut fetched] {
            for (address, byte) in (start..=0xffff).zip(COUNTDOWN) {
                machine.write(address, byte);
            }
        }
        for a in 0..=255i64 {
            let whole = if a == 0 { 256 * 16 } else { a * 16 };
            // The first `jr` of a start there takes 12 cycles more.
            let near = whole - 40..whole + 12;
            for length in (1..=68).chain([whole / 2]).chain(near) {
                // F with C set and clear, and a start at the `jr`.
                for (f, skew) in [(0x10, 0), (0xe0, 0), (0x00, 1)] {
                    let mut ends = Vec::new();
                    for machine in [&mut cached, &mut fetched] {
                        let cpu = &mut machine.cpu;
                        cpu.interrupt_master_enable = false;
                        cpu.halted = false;
                        cpu.a = a;
                        cpu.f = f;
                        cpu.pc = i64::from(start) + skew;
                        cpu.cycles = 1000;
                        // The last `jr` does not jump and takes 4 cycles
                        // less. Past it is IE at 0xffff, so stop there.
                        let left = whole + skew * 12 - 4;
                        cpu.tick(&mut machine.mb, length.min(left)).unwrap();
                        if length >= left {
                            let end = i64::from(start) + 3;
                            assert_eq!((cpu.a, cpu.pc, cpu.cycles), (0, end, 1000 + left));
                        }
                        ends.push((cpu.a, cpu.f, cpu.pc, cpu.cycles, cpu.bail));
                    }
                    assert_eq!(
                        ends[0], ends[1],
                        "start {start:#x}, a {a}, f {f:#x}, skew {skew}, length {length}"
                    );
                }
            }
        }
    }
    assert!(cached.mb.skipped_countdown_turns > 100_000);
    assert_eq!(fetched.mb.skipped_countdown_turns, 0);
}

/// `Cpu::tick` clears `bail` before it runs a slice, but `Bus::run` can be
/// called with it set, and then stops after one instruction.
#[test]
#[cfg(feature = "instruction-cache-switch")]
fn a_countdown_entered_with_bail_set_runs_one_instruction() {
    let mut cached = new_machine(false, false, 48000);
    run_frames(&mut cached, 120);
    let mut fetched = fetching_copy(&cached);
    for machine in [&mut cached, &mut fetched] {
        for (address, byte) in (0xff80..).zip(COUNTDOWN) {
            machine.write(address, byte);
        }
        machine.mb.skipped_countdown_turns = 0;
        let cpu = &mut machine.cpu;
        cpu.halted = false;
        cpu.a = 3;
        cpu.f = 0;
        cpu.pc = 0xff80;
        cpu.cycles = 0;
        cpu.bail = true;
        pyboy_core::cpu::Bus::run(&mut machine.mb, cpu, 32).unwrap();
        assert_eq!((cpu.a, cpu.pc, cpu.cycles, cpu.bail), (2, 0xff81, 4, true));
        assert_eq!(machine.mb.skipped_countdown_turns, 0);
    }
}

/// Another byte in the loop, as code written over it or a breakpoint puts
/// there, and single steps leave every instruction to run on its own.
#[test]
#[cfg(feature = "instruction-cache-switch")]
fn only_an_unbroken_countdown_is_skipped() {
    let mut machine = new_machine(false, false, 48000);
    run_frames(&mut machine, 120);
    machine.cpu.interrupt_master_enable = false;
    let mut turns = |bytes: [u8; 3], singlestep: bool| {
        for (address, byte) in (0xff80..).zip(bytes) {
            machine.write(address, byte);
        }
        machine.cpu.halted = false;
        machine.cpu.a = 200;
        machine.cpu.pc = 0xff80;
        machine.mb.singlestep = singlestep;
        machine.mb.skipped_countdown_turns = 0;
        machine.cpu.tick(&mut machine.mb, 160).unwrap();
        machine.mb.singlestep = false;
        machine.mb.skipped_countdown_turns
    };
    assert_eq!(turns(COUNTDOWN, false), 10);
    assert_eq!(turns(COUNTDOWN, true), 0);
    for (index, byte) in [
        (0, 0xdb), // a breakpoint on each byte
        (1, 0xdb),
        (2, 0xdb),
        (0, 0x05), // dec b
        (0, 0x3c), // inc a
        (1, 0x28), // jr z
        (1, 0x18), // jr
        (2, 0xfe), // back to the jr itself
    ] {
        let mut bytes = COUNTDOWN;
        bytes[index] = byte;
        assert_eq!(turns(bytes, false), 0, "{bytes:02x?}");
    }
}

/// A 32 KiB cartridge that starts an OAM transfer from high RAM and waits
/// for it with a countdown, over and over with another count each time, 0
/// for 256 turns among them. VBlank, STAT at each HBlank and a timer that
/// overflows every 208 cycles interrupt it. Every timer period is a multiple
/// of the 16 cycles of a turn, so the timer alone would keep hitting the same
/// part of a turn. The code around the countdown, the handlers and a line of
/// 456 cycles are no multiples of 16, and they move the countdown against the
/// interrupts, which so land all over it. Every handler counts in work RAM.
#[cfg(feature = "instruction-cache-switch")]
fn oam_wait_rom(cgb: bool) -> Vec<u8> {
    let mut rom = vec![0u8; 0x8000];
    let mut put = |at: usize, code: &[u8]| rom[at..at + code.len()].copy_from_slice(code);
    // The logo and title of the demo, so any boot ROM accepts the header.
    put(0x100, &DEMO[0x100..0x150]);
    put(0x100, &[0x00, 0xc3, 0x50, 0x01]); // nop; jp 0x0150
    put(0x143, &[if cgb { 0x80 } else { 0x00 }]);
    put(0x147, &[0x00, 0x00, 0x00]); // ROM only, 32 KiB, no RAM
    put(0x40, &[0xc3, 0x00, 0x02]); // VBlank: jp 0x0200
    put(0x48, &[0xc3, 0x10, 0x02]); // STAT: jp 0x0210
    put(0x50, &[0xc3, 0x20, 0x02]); // timer: jp 0x0220
    #[rustfmt::skip]
    put(0x150, &[
        0xf3,             // di
        0x31, 0xf0, 0xdf, // ld sp, 0xdff0
        0x21, 0x80, 0x01, // ld hl, 0x0180
        0x0e, 0x80,       // ld c, 0x80
        0x06, 0x09,       // ld b, 9
        0x2a,             // ld a, (hl+)       0x015b, copy to high RAM
        0xe2,             // ldh (c), a
        0x0c,             // inc c
        0x05,             // dec b
        0x20, 0xfa,       // jr nz, 0x015b
        0x3e, 0xf3,       // ld a, 0xf3
        0xe0, 0x06,       // ldh (TMA), a
        0x3e, 0x05,       // ld a, 5
        0xe0, 0x07,       // ldh (TAC), a      13 ticks of 16 cycles
        0x3e, 0x08,       // ld a, 8
        0xe0, 0x41,       // ldh (STAT), a
        0x3e, 0x07,       // ld a, 7
        0xe0, 0xff,       // ldh (IE), a
        0xfb,             // ei
        0x0c,             // inc c             0x0172
        0xcd, 0x80, 0xff, // call 0xff80       0x0173
        0x18, 0xfa,       // jr 0x0172
    ]);
    #[rustfmt::skip]
    put(0x180, &[
        0x3e, 0xc1,       // ld a, 0xc1
        0xe0, 0x46,       // ldh (DMA), a
        0x79,             // ld a, c
        0x3d,             // dec a             0xff85
        0x20, 0xfd,       // jr nz, 0xff85
        0xc9,             // ret
    ]);
    for (at, counter) in [(0x200, 0x00), (0x210, 0x01), (0x220, 0x02)] {
        #[rustfmt::skip]
        put(at, &[
            0xf5,                // push af
            0xe5,                // push hl
            0x21, counter, 0xc0, // ld hl, 0xc000 + counter
            0x34,                // inc (hl)
            0xe1,                // pop hl
            0xf1,                // pop af
            0xd9,                // reti
        ]);
    }
    rom[0x14d] = rom[0x134..0x14d]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_sub(*byte).wrapping_sub(1));
    rom
}

/// Run whole frames of `oam_wait_rom` on both machines and compare
/// everything they give, then whether each interrupt came at the same cycle
/// and the same instruction with the same A. Returns the program counter
/// and A of each interrupt that came inside the countdown.
#[cfg(feature = "instruction-cache-switch")]
fn assert_same_waits(cached: &mut Machine, fetched: &mut Machine, frame: usize) -> Vec<(i64, i64)> {
    assert_eq!(
        cached.cpu.interrupt_log, fetched.cpu.interrupt_log,
        "frame {frame}"
    );
    assert_eq!(
        cached.save_state().unwrap(),
        fetched.save_state().unwrap(),
        "frame {frame}"
    );
    assert_eq!(cached.mb.sound.samples(), fetched.mb.sound.samples());
    assert!(cached.mb.lcd.framebuffer == fetched.mb.lcd.framebuffer);
    fetched.cpu.interrupt_log = Some(Vec::new());
    let log = cached.cpu.interrupt_log.replace(Vec::new()).unwrap();
    log.iter()
        .filter(|(_, pc, _, _)| (0xff85..=0xff86).contains(pc))
        .map(|&(_, pc, _, a)| (pc, a))
        .collect()
}

#[test]
#[cfg(feature = "instruction-cache-switch")]
fn interrupts_land_on_the_same_turn_of_a_countdown() {
    for cgb in [false, true] {
        for double_speed in [false, true] {
            let rom = oam_wait_rom(cgb);
            let mut cached = Machine::new(rom, None, None, true, EXACT_RATE).unwrap();
            run_frames(&mut cached, 400);
            assert_ne!(cached.read(0xc000), 0, "the cartridge runs");
            if double_speed {
                if !cgb {
                    continue;
                }
                cached.mb.key1 = 0x80;
                cached.mb.double_speed = true;
                cached.mb.lcd.speed_shift = 1;
                cached.mb.sound.speed_shift = 1;
            }
            cached.cpu.interrupt_log = Some(Vec::new());
            cached.mb.skipped_countdown_turns = 0;
            let mut fetched = fetching_copy(&cached);
            // Interrupts before the `dec a` and before the `jr`, by A there.
            let mut inside = [[0usize; 256]; 2];
            for frame in 0..300 {
                for machine in [&mut cached, &mut fetched] {
                    if frame % 30 == 0 {
                        play_notes(machine);
                    }
                    machine.begin_frame(frame % 3 == 0, true);
                    assert!(machine.run_frame().unwrap());
                }
                for (pc, a) in assert_same_waits(&mut cached, &mut fetched, frame) {
                    inside[(pc - 0xff85) as usize][a as usize] += 1;
                }
            }
            let taken: usize = inside.iter().flatten().sum();
            assert!(taken > 10_000, "cgb {cgb}, {taken} inside");
            assert!(inside.iter().all(|at| at.iter().sum::<usize>() > 1000));
            // A turn is told by the A it starts with, one more than A at its
            // `jr`, and 0 in the first of 256 turns.
            let missed: Vec<_> = (0..256)
                .filter(|&a| inside[0][a] + inside[1][(a + 255) % 256] == 0)
                .collect();
            assert!(
                missed.is_empty(),
                "cgb {cgb}, double speed {double_speed}, no interrupt in turns {missed:?}"
            );
            assert!(
                cached.mb.skipped_countdown_turns > 50_000,
                "cgb {cgb}, {} skipped",
                cached.mb.skipped_countdown_turns
            );
            assert_eq!(fetched.mb.skipped_countdown_turns, 0);
        }
    }
}

/// Breakpoints on the call of the wait and in the timer handler that
/// interrupts it, and on both instructions of the countdown itself. Its
/// third byte is an operand, which `only_an_unbroken_countdown_is_skipped`
/// changes.
#[test]
#[cfg(feature = "instruction-cache-switch")]
fn breakpoints_around_a_countdown_stop_as_fetching_does() {
    let mut start = Machine::new(oam_wait_rom(false), None, None, true, EXACT_RATE).unwrap();
    run_frames(&mut start, 120);
    start.cpu.interrupt_log = Some(Vec::new());
    for address in [0x0173u16, 0x0220, 0xff85, 0xff86] {
        let mut cached = start.clone();
        let mut fetched = fetching_copy(&start);
        let original = cached.read(address);
        let set = |machine: &mut Machine, byte| {
            if address < 0x4000 {
                machine.mb.override_rom(0, address, byte).unwrap();
            } else {
                machine.write(address, byte);
            }
        };
        let mut stops = [Vec::new(), Vec::new()];
        for machine in [&mut cached, &mut fetched] {
            set(machine, 0xdb);
        }
        for frame in 0..20 {
            for (machine, stops) in [&mut cached, &mut fetched].into_iter().zip(&mut stops) {
                machine.begin_frame(frame % 4 == 0, true);
                while !machine.run_frame().unwrap() {
                    assert_eq!(machine.cpu.pc, i64::from(address), "frame {frame}");
                    stops.push((machine.cpu.cycles, machine.cpu.a));
                    step_over(machine, |machine, stopped| {
                        set(machine, if stopped { original } else { 0xdb });
                    });
                }
            }
            assert_eq!(stops[0], stops[1], "{address:#x}, frame {frame}");
            assert_same_waits(&mut cached, &mut fetched, frame);
        }
        assert!(stops[0].len() > 20, "{address:#x}, {}", stops[0].len());
    }
}

/// A 32 KiB cartridge that keeps changing what the LCD interrupts on, with
/// VBlank, STAT and timer interrupts on. Each pass of the main loop picks
/// STAT sources from a table, none for long stretches, and sets LYC. Then
/// it runs a delay loop of up to a frame that touches no register, reads
/// LY and STAT, and on 1 pass in 4 polls LY for the next line. Every 8th
/// pass it requests a STAT interrupt through IF under DI and enables
/// interrupts with it pending, and every 16th it halts. Twice in 256
/// passes it switches the LCD off, once for less than a frame and once for
/// more. On CGB it also starts HBlank DMA and switches speed, staying in
/// double speed for 16 passes in 256. The STAT handler moves LYC 7 lines
/// on, and the timer handler reads STAT. Counters in work RAM show that
/// the handlers ran and the LCD went off.
#[cfg(feature = "instruction-cache-switch")]
#[allow(clippy::too_many_lines)] // One program, listed instruction by instruction.
fn lcd_source_rom(cgb: bool) -> Vec<u8> {
    let mut rom = vec![0u8; 0x8000];
    let mut put = |at: usize, code: &[u8]| rom[at..at + code.len()].copy_from_slice(code);
    // The logo and title of the demo, so any boot ROM accepts the header.
    put(0x100, &DEMO[0x100..0x150]);
    put(0x100, &[0x00, 0xc3, 0x50, 0x01]); // nop; jp 0x0150
    put(0x143, &[if cgb { 0x80 } else { 0x00 }]);
    put(0x147, &[0x00, 0x00, 0x00]); // ROM only, 32 KiB, no RAM
    put(0x40, &[0xc3, 0x40, 0x02]); // VBlank: jp 0x0240
    put(0x48, &[0xc3, 0x60, 0x02]); // STAT: jp 0x0260
    put(0x50, &[0xc3, 0x80, 0x02]); // timer: jp 0x0280
    #[rustfmt::skip]
    put(0x150, &[
        0xf3,             // di
        0x31, 0xf0, 0xdf, // ld sp, 0xdff0
        0xaf,             // xor a
        0x21, 0x00, 0xc0, // ld hl, 0xc000
        0x06, 0x10,       // ld b, 16
        0x22,             // ld (hl+), a       clear the counters
        0x05,             // dec b
        0x20, 0xfc,       // jr nz, 0x015a
        0x3e, 0x80,       // ld a, 0x80
        0xe0, 0x06,       // ldh (TMA), a
        0x3e, 0x05,       // ld a, 5
        0xe0, 0x07,       // ldh (TAC), a      overflow every 2048 cycles
        0x3e, 0x07,       // ld a, 7
        0xe0, 0xff,       // ldh (IE), a
        0xfb,             // ei
        // 0x016b, the main loop
        0x21, 0x03, 0xc0, // ld hl, 0xc003
        0x34,             // inc (hl)
        0x4e,             // ld c, (hl)        c counts passes
        0x79,             // ld a, c
        0x0f, 0x0f, 0x0f, // rrca x3
        0xe6, 0x07,       // and 7
        0x5f,             // ld e, a
        0x16, 0x00,       // ld d, 0
        0x21, 0x00, 0x03, // ld hl, 0x0300
        0x19,             // add hl, de
        0x7e,             // ld a, (hl)
        0xe0, 0x41,       // ldh (STAT), a     sources for 8 passes
        0x79,             // ld a, c
        0xe6, 0x7f,       // and 0x7f
        0xc6, 0x05,       // add a, 5
        0xe0, 0x45,       // ldh (LYC), a
        0x79,             // ld a, c
        0x87,             // add a, a
        0x81,             // add a, c
        0xe6, 0x7f,       // and 0x7f
        0x47,             // ld b, a           3c mod 128, 0 counts 256
        0x16, 0x10,       // ld d, 16          0x018d
        0x15,             // dec d             0x018f
        0x20, 0xfd,       // jr nz, 0x018f
        0x05,             // dec b
        0x20, 0xf8,       // jr nz, 0x018d     276 cycles a count
        0xf0, 0x44,       // ldh a, (LY)
        0x47,             // ld b, a
        0x79,             // ld a, c
        0xe6, 0x03,       // and 3
        0x20, 0x05,       // jr nz, 0x01a2
        0xf0, 0x44,       // ldh a, (LY)       0x019d
        0xb8,             // cp b
        0x28, 0xfb,       // jr z, 0x019d      wait for the next line
        0xf0, 0x41,       // ldh a, (STAT)     0x01a2
        0xa8,             // xor b
        0x21, 0x04, 0xc0, // ld hl, 0xc004
        0xae,             // xor (hl)
        0x77,             // ld (hl), a
        0x79,             // ld a, c
        0xe6, 0x07,       // and 7
        0x20, 0x0a,       // jr nz, 0x01b9
        0xf3,             // di
        0xf0, 0x0f,       // ldh a, (IF)
        0xf6, 0x02,       // or 2
        0xe0, 0x0f,       // ldh (IF), a       a STAT interrupt waits
        0x00,             // nop
        0xfb,             // ei
        0x00,             // nop
        0x79,             // ld a, c           0x01b9
        0xe6, 0x0f,       // and 0x0f
        0xfe, 0x03,       // cp 3
        0x20, 0x02,       // jr nz, 0x01c2
        0x76,             // halt
        0x00,             // nop
        0xfa, 0x43, 0x01, // ld a, (0x0143)    0x01c2
        0xfe, 0x80,       // cp 0x80
        0x20, 0x27,       // jr nz, 0x01f0     DMG skips HDMA and speed
        0x79,             // ld a, c
        0xe6, 0x1f,       // and 0x1f
        0xfe, 0x10,       // cp 0x10
        0x20, 0x13,       // jr nz, 0x01e3
        0x3e, 0xc1,       // ld a, 0xc1
        0xe0, 0x51,       // ldh (HDMA1), a
        0xaf,             // xor a
        0xe0, 0x52,       // ldh (HDMA2), a    from 0xc100
        0x3e, 0x08,       // ld a, 0x08
        0xe0, 0x53,       // ldh (HDMA3), a
        0xaf,             // xor a
        0xe0, 0x54,       // ldh (HDMA4), a    to 0x8800
        0x3e, 0x83,       // ld a, 0x83
        0xe0, 0x55,       // ldh (HDMA5), a    4 blocks in HBlank
        0x00,             // nop
        0x79,             // ld a, c           0x01e3
        0xe6, 0xef,       // and 0xef
        0xfe, 0x08,       // cp 8
        0x20, 0x06,       // jr nz, 0x01f0     passes 8 and 24 switch
        0x3e, 0x01,       // ld a, 1
        0xe0, 0x4d,       // ldh (KEY1), a
        0x10, 0x00,       // stop
        0x79,             // ld a, c           0x01f0
        0xfe, 0x20,       // cp 0x20
        0x20, 0x05,       // jr nz, 0x01fa
        0x01, 0x40, 0x00, // ld bc, 0x0040     LCD off for some 1800 cycles
        0x18, 0x07,       // jr 0x0201
        0xfe, 0xa0,       // cp 0xa0           0x01fa
        0x20, 0x06,       // jr nz, 0x0204
        0x01, 0x00, 0x0c, // ld bc, 0x0c00     LCD off for some 74000 cycles
        0xcd, 0xc0, 0x02, // call 0x02c0       0x0201
        0xc3, 0x6b, 0x01, // jp 0x016b         0x0204
    ]);
    #[rustfmt::skip]
    put(0x240, &[
        0xf5,             // push af
        0xe5,             // push hl
        0x21, 0x00, 0xc0, // ld hl, 0xc000
        0x34,             // inc (hl)          VBlank count
        0xe1,             // pop hl
        0xf1,             // pop af
        0xd9,             // reti
    ]);
    #[rustfmt::skip]
    put(0x260, &[
        0xf5,             // push af
        0xe5,             // push hl
        0x21, 0x01, 0xc0, // ld hl, 0xc001
        0x34,             // inc (hl)          STAT count
        0xf0, 0x44,       // ldh a, (LY)
        0xc6, 0x07,       // add a, 7
        0xfe, 0x9a,       // cp 154
        0x38, 0x02,       // jr c, 0x0270
        0xd6, 0x9a,       // sub 154
        0xe0, 0x45,       // ldh (LYC), a      0x0270
        0xe1,             // pop hl
        0xf1,             // pop af
        0xd9,             // reti
    ]);
    #[rustfmt::skip]
    put(0x280, &[
        0xf5,             // push af
        0xe5,             // push hl
        0x21, 0x02, 0xc0, // ld hl, 0xc002
        0x34,             // inc (hl)          timer count
        0xf0, 0x41,       // ldh a, (STAT)
        0x21, 0x06, 0xc0, // ld hl, 0xc006
        0xae,             // xor (hl)
        0x77,             // ld (hl), a
        0xe1,             // pop hl
        0xf1,             // pop af
        0xd9,             // reti
    ]);
    #[rustfmt::skip]
    put(0x2c0, &[
        0xf0, 0x40,       // ldh a, (LCDC)
        0xe6, 0x7f,       // and 0x7f
        0xe0, 0x40,       // ldh (LCDC), a     off
        0x0b,             // dec bc            0x02c6
        0x78,             // ld a, b
        0xb1,             // or c
        0x20, 0xfb,       // jr nz, 0x02c6
        0xf0, 0x40,       // ldh a, (LCDC)
        0xf6, 0x80,       // or 0x80
        0xe0, 0x40,       // ldh (LCDC), a     on
        0x21, 0x05, 0xc0, // ld hl, 0xc005
        0x34,             // inc (hl)          LCD off count
        0xc9,             // ret
    ]);
    // STAT sources by pass: none, LYC, none, OAM, VBlank, HBlank, none, all
    // but HBlank.
    put(0x300, &[0x00, 0x40, 0x00, 0x20, 0x10, 0x08, 0x00, 0x70]);
    rom[0x14d] = rom[0x134..0x14d]
        .iter()
        .fold(0u8, |sum, byte| sum.wrapping_sub(*byte).wrapping_sub(1));
    rom
}

/// PyBoy ends a slice at every LCD mode change. With the picture off the
/// cache ends one only where a flag is set or the frame ends, which must
/// not move an interrupt or change a single cycle.
#[test]
#[cfg(feature = "instruction-cache-switch")]
fn skipped_lcd_mode_changes_run_as_every_slice_end() {
    for cgb in [false, true] {
        let rom = lcd_source_rom(cgb);
        let mut cached = Machine::new(rom, None, None, true, EXACT_RATE).unwrap();
        cached.cpu.interrupt_log = Some(Vec::new());
        let mut fetched = fetching_copy(&cached);
        // Interrupts taken by both machines, by flag bit.
        let mut interrupts = [0; 5];
        let mut double_speed_frames = 0;
        for frame in 0..600 {
            let render = frame % 5 == 0;
            for machine in [&mut cached, &mut fetched] {
                if frame % 30 == 0 {
                    play_notes(machine);
                }
                machine.begin_frame(render, true);
                assert!(machine.run_frame().unwrap());
            }
            // A moved interrupt can leave no trace in the state once its
            // return address on the stack is overwritten, so compare where
            // each one was taken.
            assert_eq!(
                cached.cpu.interrupt_log, fetched.cpu.interrupt_log,
                "cgb {cgb}, frame {frame}"
            );
            assert_eq!(
                cached.save_state().unwrap(),
                fetched.save_state().unwrap(),
                "cgb {cgb}, frame {frame}"
            );
            assert_eq!(cached.mb.sound.samples(), fetched.mb.sound.samples());
            if render {
                assert!(cached.mb.lcd.framebuffer == fetched.mb.lcd.framebuffer);
            }
            for machine in [&mut cached, &mut fetched] {
                for (_, _, flag, _) in machine.cpu.interrupt_log.replace(Vec::new()).unwrap() {
                    interrupts[flag.trailing_zeros() as usize] += 1;
                }
            }
            double_speed_frames += usize::from(cached.mb.double_speed);
        }
        // VBlank, STAT and timer interrupts all ran, and the LCD went off.
        assert!(
            interrupts[..3].iter().all(|&count| count > 600),
            "cgb {cgb}, interrupts {interrupts:?}"
        );
        assert_ne!(cached.read(0xc005), 0, "cgb {cgb}");
        assert!(
            cached.mb.skipped_lcd_steps > 50_000,
            "cgb {cgb}, {} skipped",
            cached.mb.skipped_lcd_steps
        );
        assert_eq!(fetched.mb.skipped_lcd_steps, 0);
        assert_eq!(double_speed_frames > 0, cgb, "{double_speed_frames} frames");
    }
}
