// SPDX-License-Identifier: LGPL-3.0-only
//! Instructions decoded once per ROM offset, for code that runs from ROM.
//!
//! Entries stay valid until the ROM bytes change, which `Rom::generation`
//! tracks. A bank switch only maps other offsets, so it drops nothing.
use crate::cartridge::Rom;
use crate::opcodes::OPCODE_LENGTHS;

/// Set in every decoded entry, so a zero entry is one not decoded yet.
const DECODED: u32 = 1 << 31;

/// The opcode and operand for `opcodes::execute`.
#[inline(always)]
pub(crate) fn decode([pc1, pc2, pc3]: [u8; 3]) -> (u16, u16) {
    if pc1 == 0xcb {
        return (0x100 + u16::from(pc2), 0);
    }
    let value = match OPCODE_LENGTHS[usize::from(pc1)] {
        2 => u16::from(pc2),
        3 => (u16::from(pc3) << 8) + u16::from(pc2),
        _ => 0,
    };
    (u16::from(pc1), value)
}

/// One entry per ROM byte. The table is allocated zeroed, so only the pages
/// written, those code ran from, take memory.
#[derive(Debug, Default)]
pub(crate) struct DecodedRom {
    /// The ROM generation of the entries. Zero, which no ROM has, until `sync`.
    generation: u64,
    /// `DECODED | opcode << 16 | value`, or zero where nothing is decoded.
    entries: Vec<u32>,
}

impl Clone for DecodedRom {
    /// A copy starts empty, so copying a machine does not touch the whole table.
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl DecodedRom {
    /// Forget every entry when the ROM changed since they were decoded.
    #[inline]
    pub fn sync(&mut self, rom: &Rom) {
        if self.generation != rom.generation() {
            self.generation = rom.generation();
            // Clearing the old table would back every page of it with memory.
            self.entries = vec![0; rom.len()];
        }
    }

    /// Write a ROM byte and drop only the entries that read it, those starting up
    /// to two bytes before it. Panics when `offset` is not in `rom`.
    pub fn write(&mut self, rom: &mut Rom, offset: usize, value: u8) {
        let before = rom.generation();
        rom[offset] = value;
        if self.generation != before {
            // Already stale, so the next `sync` starts the table over.
            return;
        }
        self.generation = rom.generation();
        for start in offset.saturating_sub(2)..=offset {
            if let Some(entry) = self.entries.get_mut(start) {
                // A store would back a page no code ran from with memory.
                if *entry != 0 {
                    *entry = 0;
                }
            }
        }
    }

    /// The opcode and operand at `offset`, decoded on first use. None when its three
    /// bytes do not all lie in `rom`, which must be the ROM last passed to `sync`.
    #[inline(always)]
    pub fn get(&mut self, rom: &[u8], offset: usize) -> Option<(u16, u16)> {
        let entry = *self.entries.get(offset)?;
        if entry != 0 {
            return Some(((entry >> 16) as u16 & 0x1ff, entry as u16));
        }
        self.fill(rom, offset)
    }

    #[cold]
    #[inline(never)]
    fn fill(&mut self, rom: &[u8], offset: usize) -> Option<(u16, u16)> {
        let bytes = rom.get(offset..offset.checked_add(3)?)?;
        let (opcode, value) = decode([bytes[0], bytes[1], bytes[2]]);
        *self.entries.get_mut(offset)? = DECODED | (u32::from(opcode) << 16) | u32::from(value);
        Some((opcode, value))
    }

    /// Bytes allocated for the table, more than the memory it takes.
    pub fn heap_bytes(&self) -> usize {
        self.entries.capacity() * std::mem::size_of::<u32>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rom(bytes: Vec<u8>) -> Rom {
        Rom::new(bytes)
    }

    #[test]
    fn decoding_matches_the_fetch_path_for_every_first_byte() {
        for pc1 in 0..=255u8 {
            let (opcode, value) = decode([pc1, 0x34, 0x12]);
            if pc1 == 0xcb {
                assert_eq!((opcode, value), (0x134, 0));
                continue;
            }
            let expected = match OPCODE_LENGTHS[usize::from(pc1)] {
                2 => 0x34,
                3 => 0x1234,
                _ => 0,
            };
            assert_eq!((opcode, value), (u16::from(pc1), expected));
        }
    }

    #[test]
    fn every_entry_reads_back_as_decoded() {
        let bytes: Vec<u8> = (0..32768u32).map(|i| (i * 7 + i / 255) as u8).collect();
        let rom = rom(bytes.clone());
        let mut decoded = DecodedRom::default();
        decoded.sync(&rom);
        // Twice, so the second pass reads the stored entries.
        for _ in 0..2 {
            for offset in (0..bytes.len() - 2).rev().step_by(3) {
                let expected = decode([bytes[offset], bytes[offset + 1], bytes[offset + 2]]);
                assert_eq!(decoded.get(&rom, offset), Some(expected), "offset {offset}");
            }
        }
    }

    #[test]
    fn a_rom_write_drops_the_decoded_entries() {
        let mut rom = rom(vec![0; 32768]);
        let mut decoded = DecodedRom::default();
        decoded.sync(&rom);
        assert_eq!(decoded.get(&rom, 0x100), Some((0x00, 0)));
        rom[0x100] = 0x3e;
        rom[0x101] = 0x42;
        decoded.sync(&rom);
        assert_eq!(decoded.get(&rom, 0x100), Some((0x3e, 0x42)));
    }

    #[test]
    fn a_byte_write_drops_exactly_the_entries_that_read_it() {
        // The second instruction runs from the end of bank 0 into bank 1. Both are
        // three bytes, so a write to any of their bytes changes their decoding.
        for start in [0x150, 16382] {
            for written in start - 1..=start + 3 {
                let mut bytes: Vec<u8> = (0..32768u32).map(|i| (i * 13 + i / 251) as u8).collect();
                bytes[start] = 0xc3;
                let mut rom = rom(bytes);
                let mut decoded = DecodedRom::default();
                decoded.sync(&rom);
                let window = written - 4..written + 5;
                for offset in window.clone() {
                    decoded.get(&rom, offset);
                }
                let table = (decoded.entries.as_ptr(), decoded.entries.capacity());
                let value = !rom[written];
                decoded.write(&mut rom, written, value);
                for offset in window.clone() {
                    let reads_it = offset <= written && written < offset + 3;
                    assert_eq!(
                        decoded.entries[offset] == 0,
                        reads_it,
                        "write {written:#x}, entry {offset:#x}"
                    );
                }
                decoded.sync(&rom);
                assert_eq!(
                    (decoded.entries.as_ptr(), decoded.entries.capacity()),
                    table,
                    "write {written:#x} made a new table"
                );
                for offset in window {
                    let expected = decode([rom[offset], rom[offset + 1], rom[offset + 2]]);
                    assert_eq!(
                        decoded.get(&rom, offset),
                        Some(expected),
                        "write {written:#x}, entry {offset:#x}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_byte_write_after_another_change_still_starts_the_table_over() {
        let mut rom = rom(vec![0; 32768]);
        let copy = rom.clone();
        let mut unsynced = DecodedRom::default();
        unsynced.write(&mut rom, 0x100, 0x00);
        assert_eq!(unsynced.heap_bytes(), 0);
        assert_ne!(rom.generation(), copy.generation());
        let mut decoded = DecodedRom::default();
        decoded.sync(&rom);
        assert_eq!(decoded.get(&rom, 0x200), Some((0x00, 0)));
        // A write through the slice, which the table cannot follow.
        rom[0x200] = 0x3e;
        decoded.write(&mut rom, 0x300, 0x00);
        decoded.sync(&rom);
        assert_eq!(decoded.get(&rom, 0x200), Some((0x3e, 0)));
    }

    #[test]
    fn another_rom_of_the_same_size_drops_the_decoded_entries() {
        let first = rom(vec![0; 32768]);
        let mut second = vec![0; 32768];
        second[0x100] = 0xc3;
        second[0x101] = 0x50;
        second[0x102] = 0x01;
        let second = rom(second);
        let mut decoded = DecodedRom::default();
        decoded.sync(&first);
        assert_eq!(decoded.get(&first, 0x100), Some((0x00, 0)));
        decoded.sync(&second);
        assert_eq!(decoded.get(&second, 0x100), Some((0xc3, 0x0150)));
    }

    #[test]
    fn a_copy_starts_empty_and_decodes_again() {
        let mut bytes = vec![0; 32768];
        bytes[0x200] = 0x21;
        bytes[0x201] = 0x34;
        bytes[0x202] = 0x12;
        let rom = rom(bytes);
        let mut decoded = DecodedRom::default();
        decoded.sync(&rom);
        assert_eq!(decoded.get(&rom, 0x200), Some((0x21, 0x1234)));
        let mut copy = decoded.clone();
        assert_eq!(copy.heap_bytes(), 0);
        copy.sync(&rom);
        assert_eq!(copy.get(&rom, 0x200), Some((0x21, 0x1234)));
    }

    #[test]
    fn instructions_running_past_the_end_of_the_rom_are_refused() {
        let rom = rom(vec![0; 16384]);
        let mut decoded = DecodedRom::default();
        decoded.sync(&rom);
        assert_eq!(decoded.get(&rom, 16381), Some((0x00, 0)));
        assert_eq!(decoded.get(&rom, 16382), None);
        assert_eq!(decoded.get(&rom, 16383), None);
        assert_eq!(decoded.get(&rom, 16384), None);
        assert_eq!(decoded.get(&rom, usize::MAX), None);
    }
}
