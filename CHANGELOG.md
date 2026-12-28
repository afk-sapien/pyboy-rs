# Changelog

## Unreleased

- Rust only: the seven `SweepChannel::tone_*` methods are gone. Their calls
  are now on `sweep.tone`, such as `sweep.tone.tick(cycles)`.

## 0.2.1

This release fixes save states, RAM and bank switching on cartridge types
that few games use, refuses broken save states that could crash a run, and
runs the wait for an OAM transfer faster. It holds no change to the API.

### Changed

- Faster waits for an OAM transfer. The turns of a countdown in high RAM,
  `dec a` and `jr nz` back to it, now run at once where they ran one
  instruction at a time. Interrupts still land on the same instruction at
  the same cycle, and breakpoints and single steps stop as before. Pictures,
  audio and save states do not change.

### Fixed

- A save state of an MBC5 cartridge in ROM bank 256 to 511 loaded in bank
  `bank - 256`, because format 15 holds 8 bits of the bank. The pyboy-rs
  section version 4 holds bit 8. A save writes version 4 only for such a
  bank, and version 3, the bytes 0.2.0 saves, for every other state, so
  those still load in 0.2.0 and a recording from 0.2.0 replays to the same
  checksums. 0.2.0 refuses a version 4 state. Older states, and states
  from PyBoy, load as before. Execution checkpoints name the state format
  `pyboy-format-15+pyboy-rs-4`, so 0.2.0 refuses checkpoints of this build.
- A save state of an MBC1 cartridge loaded with the bank at 0x0000 to
  0x3FFF that the loading machine last had, since format 15 has no field
  for it. A load now rebuilds it from the banking mode and the high bank
  register, as a write to either sets it.
- A save refuses a value too wide for its field, which would load as
  another value, where it wrote the low bytes.
- Cartridge types 0x08 and 0x09, ROM and RAM with no MBC, read 0xFF from
  their RAM, which started disabled with no register to enable it, and a
  write of an even value other than 0 to 0x2000 to 0x3FFF put bank 0 at
  0x4000 to 0x7FFF. As Pan Docs describe these cartridges, the RAM now
  always answers and ROM writes change nothing. Type 0x00, ROM only, no
  longer switches its upper ROM either, and ignores writes to 0xA000 to
  0xBFFF, which no read returned. A state with the old registers loads with
  bank 1 at 0x4000 and the RAM as the cartridge wires it.
- On MBC3 without a clock, a RAM select of 8 to 12 read RAM that no write
  reached and no save kept, and on MBC30 a select of 4 to 7 read its bank
  but dropped writes to it. Every select that is not a clock register now
  picks a RAM bank by its low bits, as SameBoy and Gambatte do, so reads
  and writes reach the same bank. A state with a select of 8 to 12 and no
  clock loads with that bank.
- A state could pass the load checks and then panic in its next frame.
  LY up to 153 loaded with any next LCD mode, and a visible line that ended
  past line 143 indexed past the 144 line table. A load now refuses every
  LCD position that neither pyboy-rs nor PyBoy 2.7.0 writes, and an MBC5 RAM
  bank past the cartridge's RAM, which no write selects.
- `tick(count)` kept running frames after a hook called `stop()`. As in
  PyBoy 2.7.0, the frame the hook stopped in now ends, no later frame runs,
  and `tick` returns False unless the stop came in the last frame asked for.
- The release workflow smoke-tests each wheel on Python 3.14 too, the
  newest version the test workflow runs.

### Conformance

The scores of `tools/conformance.py` are those of 0.2.0, 99 of 145 on DMG and
107 of 200 on CGB, with the same verdict on each of the 440 results.

### Speed

Frames per second of the emulator core alone, without Python, each side built
as its Linux x86_64 wheel is (with PGO from its own profile). 0.2.1 (6186d6d,
the same core code as this release) against v0.2.0, best of 9 rounds of
43,200 frames, with three cells at a time on a core each. Each round ran
0.2.0, 0.2.1 and 0.2.0 again. The figure in brackets is the second 0.2.0 run
against the first, which would be 0 without noise. "Input" presses seeded
random buttons. Both versions ended in the same states and drew the same
pictures.

| Game | Input | Picture off | Every 30th frame | Every frame |
| --- | --- | ---: | ---: | ---: |
| Red | idle | +4.6% (-0.7%) | +9.3% (-7.9%) | +2.7% (+0.5%) |
| Red | input | +4.7% (+0.3%) | +3.6% (+1.2%) | +1.8% (-0.3%) |
| Yellow | idle | +5.3% (-0.1%) | +11.5% (-2.7%) | +1.5% (-0.3%) |
| Yellow | input | +4.2% (-0.4%) | +4.5% (+0.8%) | +1.1% (+0.1%) |
| Gold | idle | +1.2% (-0.5%) | +2.4% (+0.5%) | +1.9% (-0.2%) |
| Gold | input | +3.4% (+0.3%) | +3.5% (-0.1%) | +2.4% (+0.9%) |
| Silver | idle | +0.7% (-0.1%) | +1.3% (-0.2%) | +0.2% (-0.3%) |
| Silver | input | +0.8% (-3.1%) | +2.9% (-1.1%) | +2.0% (+0.0%) |
| Crystal | idle | +0.4% (-1.4%) | +3.5% (+1.2%) | +1.2% (-0.8%) |
| Crystal | input | +3.5% (-1.3%) | +3.8% (+0.2%) | +1.4% (+0.5%) |

No best rate is slower. The machine was in use, so changes of 1% to 3% are
near the noise, and the two idle cells above 9% are too noisy to take as
gains of that size. Time spent in Python is not in these numbers. The other
four wheels are built without PGO and were not timed.

Instructions retired in `examples/benchmark.rs` on the default release build
(no PGO), counted by `tools/icount.py` under Cachegrind, 0.2.1 against
v0.2.0. Both versions gave the same outputs in every cell:

| Game | Batch | Frame | Audio | Render |
| --- | ---: | ---: | ---: | ---: |
| Red | -3.24% | -3.24% | -1.16% | -1.48% |
| Yellow | -3.66% | -3.66% | -1.18% | -1.48% |
| Gold | -1.89% | -1.90% | -0.90% | -1.10% |
| Silver | -0.00% | -0.01% | -0.01% | -0.01% |
| Crystal | -1.51% | -1.51% | -0.80% | -0.95% |

Counts measure work, not time.

## 0.2.0

pyboy-rs now follows the Game Boy hardware where it and PyBoy differ. Up to
0.1.9 it followed PyBoy 2.7.0, and its tests checked its output against
PyBoy's. This release fixes the timer, EI and the halt bug, interrupt
dispatch, the STAT interrupt line and the length of mode 3, and also IO
register reads and CGB VRAM transfers. These change when timer,
interrupt and LCD events happen, so after the same input a game can show
other screens, play other audio and save other states than in PyBoy 2.7.0 or
in pyboy-rs 0.1.9. The save state body keeps PyBoy's format 15 layout, and a
pyboy-rs section after it holds what format 15 has no field for.

On the test ROM suites of `tools/conformance.py`, this release passes 99 of
145 tests on DMG and 107 of 200 on CGB, where 0.1.9 passes 75 and 80
([docs/conformance.md](docs/conformance.md)). No test passes in 0.1.9 and
fails here.

It also has the 0.1.9 fix for hooks and ROM writes and the 0.1.9 PGO
profile scan rule, which reached main as #46 and #47.

### Changed

- Save states carry a pyboy-rs section after the PyBoy state format 15 body.
  The body stays byte-identical with PyBoy 2.7.0. The section holds what
  format 15 has no field for: the cycles a VRAM transfer still holds the CPU
  for, the LCD mode an HBlank transfer last saw, the cycles since a TIMA
  overflow, and an EI or halt bug still to act on the next instruction. So
  a state saved mid-transfer, just after an overflow or just after EI
  continues exactly like the run that saved it. Layout, versions and rules
  are in [docs/compatibility.md](docs/compatibility.md#save-states).
- Execution checkpoints name the hardware state format
  `pyboy-format-15+pyboy-rs-3`. Checkpoints and recordings from 0.1.9 and
  older still restore and replay. A recording replays to the same states
  only while the game never reaches a case this release runs differently,
  such as the timer cases under Fixed. Otherwise the replay raises
  `ReplayDivergence` at the first checksum that differs.
- `PyBoy.tick(count)` runs its frames in native calls of up to 600 frames
  with the GIL released, where it made two native calls a frame and took
  the GIL back after each. A recording, the last frame of `tick_read`, the
  frame where queued input comes due and a frame a hook stops keep one call
  a frame, so every frame runs as before. On one thread this is level
  within noise, on two and four threads total frames per second rise 2.2%
  and 3.5%, and one-frame ticks with the picture off lose up to 2.8% on
  Crystal.
- Release builds use full LTO (`lto = "fat"`, one codegen unit) and keep
  unwinding, so a core panic still reaches Python as an exception. The
  native module is about 70 kB smaller.

### Fixed

- IO registers read back as on hardware. The unused bits of SC, TAC, IF and
  STAT read 1, FF46 reads the last OAM DMA source, FF50 reads 0xFE until the
  boot ROM is off, and unmapped IO, and the CGB-only registers outside CGB
  mode, read 0xFF. A KEY1 write sets only the speed switch request, so the
  combined CGB `cpu_instrs` ROM runs every subtest in double speed. CGB wave
  RAM access during playback goes to the byte of the current sample. Three
  more tests pass on DMG and four more on CGB.
- CGB VRAM transfers (GDMA and HDMA) run as in SameBoy. A general transfer
  holds the CPU for the copy. An HBlank transfer copies one block as each
  visible line enters mode 0, or one block when started with the LCD off,
  and a halted CPU takes a block only as it wakes in mode 0. The counters
  keep their place, the addresses are masked as on hardware, and HDMA1 to
  HDMA4 read 0xFF. SameSuite `dma` goes from 0 of 4 to 4 of 4.
- The timer counts as on hardware. TIMA counts on each falling edge of the
  system counter bit that TAC selects, the counter whose high byte is DIV.
  So a DIV write, or a TAC write that stops the timer or selects another
  bit, counts once when it takes the selected bit from 1 to 0. An
  overflowed TIMA reads 0 for 4 cycles, then takes TMA and sets the
  interrupt flag. A TIMA write in those 4 cycles cancels the reload and the
  flag. In the 4 cycles after the reload a TIMA write is ignored and a TMA
  write reaches TIMA too. IF reads and writes see a timer flag due on their
  own cycle. PyBoy 2.7.0 keeps a TIMA counter of its own, apart from DIV,
  and reloads at once. Mooneye timer goes from 5 of 13 to 13 of 13 on DMG
  and CGB.
- EI sets IME after the instruction that follows it, so exactly one
  instruction runs before an interrupt is taken, and DI there takes none.
  HALT with IME clear and an interrupt pending does not halt, and the next
  instruction reads its first byte twice (the halt bug). After EI then
  HALT the interrupt returns to the HALT. PyBoy 2.7.0 sets IME at once and
  has no halt bug.
- Interrupt dispatch chooses the interrupt after pushing the high byte of
  the return address, so a push onto IE can move the dispatch to another
  interrupt, or cancel it and jump to 0x0000. PyBoy 2.7.0 chooses the
  interrupt first.
- The STAT sources share one line, and the interrupt is requested only as
  the line rises. So while one source holds the line high, another that
  starts to hold requests nothing. A STAT, LYC or LCDC write that raises
  the line requests the interrupt at the write. The mode 2 source also
  requests as line 144 starts. An LYC write and turning the LCD on compare
  LY with LYC at once, and with the LCD off the LY=LYC bit keeps its value.
  The first line after the LCD turns on reads as mode 0 until mode 3
  starts. PyBoy 2.7.0 requests for each source on its own, only at mode
  and line changes. Five Mooneye PPU results go from fail to pass, 3 on
  DMG and 2 on CGB.
- Mode 3 takes 172 cycles and one more for each pixel of fine scroll
  (`SCX & 7`), and mode 0 takes the rest of the line. In single speed a
  STAT read shows a new mode from 4 cycles before it starts, and an LY read
  shows a new line from 8 cycles before it starts. That is because PyBoy
  makes each memory access 4 cycles before the hardware does, and LY moves
  on 4 cycles before mode 2. A halted CPU wakes on a machine cycle, so an
  interrupt flagged partway through one is taken as it ends. PyBoy 2.7.0
  gives mode 3 170 cycles and mode 0 206 whatever SCX is, and wakes at the
  flag. Five Mooneye PPU results go from fail to pass, 3 on DMG and 2 on
  CGB.
- With the picture off, a halted CPU could wake up to 3 cycles later than
  in PyBoy when an LCD mode change came just before a timer or serial
  event, since the instruction cache skips mode changes that set no flag.
  The last mode change before such an event now stays a slice end.
- `tools/pgo.sh record` writes the same profile on each run from the same
  source and states, and the wheel built from it is the same byte for byte.
  Crystal's cartridge clock read the host clock, so Crystal played
  differently in each recording and the counters of 45 functions moved.
  `tools/pgo_play.py` now locks a cartridge clock to a fixed date that moves
  only with the frames played. The instrumented wheel is linked without a
  build ID, which changed with the work directory. One pyo3 function that
  sets up each Python class runs in a different order in each process and
  is left out of the profile. It runs once per class at import.

### Speed

Frames per second of the emulator core alone, without Python, each side built
as its Linux x86_64 wheel is (with PGO from its own profile). 0.1.9 (5751e26)
against 0.2.0 (ae4769d, the same core code as this release), best of 9
rounds of 43,200 frames on one core. Both profiles were recorded by the
same tools (#59) from the same states. Each round ran 0.1.9, 0.2.0 and 0.1.9
again, and the two 0.1.9 runs agreed within 2.4%. "Input" presses a seeded
random button for 1 to 16 frames, then waits 1 to 30 frames. The two
releases end in different states, since the accuracy fixes change what the
games do.

| Game | Input | Picture off | Every 30th frame | Every frame |
| --- | --- | ---: | ---: | ---: |
| Red | idle | +4.5% | +7.4% | +3.5% |
| Red | input | +11.4% | +9.7% | +4.8% |
| Gold | idle | +8.0% | +9.1% | +9.8% |
| Gold | input | +7.8% | +7.3% | +8.8% |
| Crystal | idle | +5.3% | +4.6% | +9.5% |
| Crystal | input | +5.3% | +5.3% | +6.6% |

`examples/benchmark.rs` on the same builds and rounds, one driver on both
sides, where the two 0.1.9 runs agreed within 1.8%:

| Game | Batch | Frame | Audio | Render |
| --- | ---: | ---: | ---: | ---: |
| Red | +4.5% | +8.1% | +2.7% | +5.1% |
| Gold | +6.9% | +6.8% | +5.6% | +7.9% |
| Crystal | +4.6% | +8.5% | +7.5% | +7.3% |

Peak resident memory fell by 128 to 132 kB. Time spent in Python is not in
these numbers. The other four wheels are built without PGO and were not
timed.

Instructions retired in `examples/benchmark.rs` on the default release build
(no PGO), counted by `tools/icount.py` under Cachegrind, 0.2.0 against
v0.1.9:

| Game | Batch | Frame | Audio | Render |
| --- | ---: | ---: | ---: | ---: |
| Red | -3.24% | -3.24% | -4.87% | -6.00% |
| Gold | -1.84% | -1.84% | -4.45% | -5.31% |
| Crystal | -1.60% | -1.60% | -4.36% | -5.11% |

Counts measure work, not time. Full LTO alone made Red batch and frame mode
4.7% to 5.4% slower on the default build (#43), so the counts do not give
the speed of the four wheels without PGO.

Where the gain comes from:

- The next LCD mode change that sets an interrupt flag is worked out in
  closed form, where it was found one mode change at a time, and an SCX
  write forgets it only when the fine scroll changes outside VBlank. The
  output is the same. On the Red, Gold and Crystal speed fixtures in
  `examples/benchmark.rs`, batch and frame mode run 1.4% to 3.3% faster
  than before by median, and audio and render mode within 1% of before.
- Background and window tiles are drawn whole into a padded line buffer.
  Cells that draw every frame gain 2.6% to 5.1% on the PGO build.
- Full LTO (under Changed) gains 0.0% to 2.9% in the 18 cells and 0.9% to
  5.0% in `examples/benchmark.rs` on the PGO build.

### Compatibility

- pyboy-rs 0.1.9 and older refuse a state saved by this release, with
  "Trailing data in save state". Keep the old build's own states for it, or
  pass it `state_body(state)`, which loads with the section fields idle.
- PyBoy 2.7.0 loads a state saved by this release and leaves the section
  unread.
- States saved by PyBoy and by pyboy-rs 0.1.9 and older load, with the
  section fields idle.
- The TIMA counter those states hold is not used. TIMA counts in step with
  DIV from the load on, so its next count can come up to one period, 16 to
  1024 cycles, earlier or later than in the build that saved the state.
- Compare states with PyBoy or across builds by their `state_body`, not as
  whole files.

### Added

- `tools/conformance.py` runs the Mooneye, SameSuite, Blargg, dmg-acid2,
  cgb-acid2 and rtc3test suites against the installed core and writes a
  pass table per suite and model. It is a report, not a CI gate. No test
  ROM is stored in the repository. The tool downloads each file and refuses
  one whose sha256 differs from the pinned value. Scores and method are in
  [docs/conformance.md](docs/conformance.md).
- `PyBoy.state_body(state)` and `Machine.state_body(state)` return the
  format 15 body of a saved state. `pyboy_rs.STATE_SECTION_VERSION` and
  `pyboy_rs.STATE_SECTION_SINCE` give the section version this build writes
  and the first release that reads it. Features `state_section` and
  `state_body`.
- A release fails if its version is below the release that the newest
  section version names.

### Tests

- Tests over demo ROM runs no longer expect PyBoy 2.7.0's output once the
  LCD is on, where pyboy-rs may follow the hardware instead. They compare
  PyBoy in the boot frames with the LCD off, in API shapes and in the state
  format, and check the rest against digests of pyboy-rs's own output.
  `python -m pytest --update-digests` rewrites the digests and lists those
  that moved. A pull request that changes one names the test ROM or hardware
  fact behind it ([tests/digests/README.md](tests/digests/README.md)).
- `tools/icount.py` counts the instructions `examples/benchmark.rs` retires
  in each game and mode under Valgrind's Cachegrind, which repeats to a few
  hundred instructions in billions, and fails a change that adds more than
  1% to any cell ([docs/benchmarks.md](docs/benchmarks.md#instruction-counts)).
  `examples/benchmark.rs` takes an optional last argument that locks a
  cartridge clock at that Unix time.

## 0.1.9

0.1.8 with one fix: a hook no longer slows the emulator down. The same save
states, screens and audio as 0.1.8.

Built from the `release/0.1.9` branch. The changes on main after 0.1.8 (#37
to #43) are not in it.

### Fixed

- Hooks and ROM writes. In 0.1.8 every write to a ROM byte, such as the two
  writes of each hook hit, cleared the whole instruction cache and decoded
  every instruction again, so a hook that fires every frame made the core
  several times slower than in 0.1.7 and used up to 14 MB more memory. A
  ROM write through `memory[bank, address]` now drops only the cached
  instructions that read the written byte, the ones starting at it and at
  the two bytes before it. A new ROM still clears the whole cache.
- The Linux x86_64 wheel's PGO profile is recorded again from the 0.1.9
  source, from the same five Red and five Crystal play states, with Rust
  1.97.1. The profile holds no ROM or save data.

### Speed

Frames per second of the emulator core alone, without Python, each version
built as its Linux x86_64 wheel is (with PGO from its own profile), best of 9
rounds of 43,200 frames on one core. The fix (3b8d6e9, the same code as this
release apart from the version) against 0.1.8 (v0.1.8) and against 0.1.7
(v0.1.7), with a hook on the VBlank vector that is handled as PyBoy's hook
handler does, without the Python callback:

| Game | Input | Picture | 0.1.7 | 0.1.8 | 0.1.9 |
| --- | --- | --- | ---: | ---: | ---: |
| Red | idle | off | 29,397 | 5,244 | 43,234 |
| Red | input | off | 31,075 | 5,340 | 42,922 |
| Red | input | every frame | 16,195 | 4,598 | 19,304 |
| Crystal | idle | off | 16,362 | 1,928 | 21,899 |
| Crystal | input | off | 26,569 | 2,012 | 32,814 |
| Crystal | input | every frame | 13,032 | 1,846 | 15,441 |

With 0.1.9 a hooked run is as fast as the same run without the hook. Without
a hook, the 18 cases of the 0.1.8 table run at the speed of 0.1.8 (no case
slower than its A/A spread). Peak resident memory with the hook falls back
to the 0.1.7 level (6.6 MB for Red, 7.2 MB for Crystal).

### Identical output

- In each of the 18 cases of the 0.1.8 table, run for 216,000 frames, 0.1.9
  ends with the same save state as 0.1.8, and every drawn frame has the same
  pixels and pixel attributes. Every hooked run ends with the same save state
  on 0.1.7, 0.1.8 and 0.1.9.
- Tests write each byte from the one before an instruction to three after
  it, also across a bank edge, and check that exactly the cached
  instructions that read the byte are dropped. A breakpoint on running code
  stops as often, and saves the same state, as without the cache.
- No save state format change and no Python API change.

## 0.1.8

The same save states, screens and audio as 0.1.7, in less time. The emulator
core runs 22% to 47% faster with the picture off and 15% to 18% faster with
the picture drawn every frame.

### Changed

- Instruction cache. Code that runs from the cartridge ROM is decoded once
  per ROM byte and kept in a table, so each later run of that instruction
  skips the fetch and decode through the bus. Code in work RAM, high RAM or
  the boot ROM still takes the fetch path. Any change to the ROM bytes, such
  as a patch or a breakpoint, clears the table.
- Faster tile drawing. A background tile row is drawn eight pixels at a time
  through a loop of fixed length, with one store for its eight attribute
  bytes. Lines without the color renderer build one palette instead of eight.
- Less work per line. The sprite scan tests each of the 40 OAM entries with
  one compare instead of two, and on CGB the 32 background colors of a line
  are converted in one pass. Nothing is kept between lines, so no write has
  to clear a cache.
- Skipped unobserved LCD mode changes. PyBoy ends a run of CPU time at every
  LCD mode change, about 450 times a frame. With the picture off, 0.1.8 ends
  one only at a mode change that sets an interrupt flag, at the last mode
  change before each 512 Hz sound step, and at the end of the frame. The LCD
  takes the skipped changes at their own cycles the next time it runs, so
  every interrupt happens at the same cycle as before. Skipping is off while
  CGB HDMA runs. With the picture on, every mode change still ends a run,
  since drawing needs each one.
- The Linux x86_64 wheel's PGO profile is recorded again from the 0.1.8
  source, from five Red and five Crystal play states as in 0.1.7, with Rust
  1.97.1. The profile holds no ROM or save data.

### Speed

Frames per second of the emulator core alone, without Python, each side built
as its Linux x86_64 wheel is (with PGO from its own profile). 0.1.7 (af89e51,
the same core code as v0.1.7) against 0.1.8 (48cbb91, the same core code as
this release apart from the version), best of 9 rounds of 43,200 frames on
one core. Each round ran
0.1.7, 0.1.8 and 0.1.7 again, and the two 0.1.7 runs agreed within 1%.
"Input" presses a seeded random button for 1 to 16 frames, then waits 1 to
30 frames.

| Game | Input | Picture off | Every 30th frame | Every frame |
| --- | --- | ---: | ---: | ---: |
| Red | idle | +46.6% | +44.8% | +16.9% |
| Red | input | +36.4% | +34.0% | +17.7% |
| Gold | idle | +27.1% | +26.2% | +16.5% |
| Gold | input | +22.2% | +20.7% | +17.9% |
| Crystal | idle | +29.8% | +29.2% | +15.1% |
| Crystal | input | +22.4% | +22.5% | +17.7% |

Time spent in Python is unchanged, so a program that does more work per frame
in Python gains less. The other four wheels are built without PGO and were
not measured end to end. Peak resident memory rose by 128 to 132 kB, for the
instruction cache.

### Identical output

- In each of the 18 cases in the table, run for 216,000 frames, 0.1.8 ends
  with the same save state as 0.1.7, and every drawn frame has the same
  pixels and pixel attributes. Each case compares a 64-bit hash of the final
  state and one of all drawn frames.
- Tests run each change beside the code it replaces. The drawing tests
  compare frames on random video memory and registers. The instruction cache
  and mode change tests compare save states, frames and audio samples.
- No save state format change. 0.1.8 writes the same state bytes as 0.1.7,
  and each version loads the other's states. The Python API is unchanged.

## 0.1.7

The same save states and audio as 0.1.6, in less time.

### Changed

- `tick` copies the screen out only after a frame drew a line, blanked the
  screen or a state load replaced it, and copies the audio buffer out only
  when the audio head moved since the last copy. Before, every tick copied
  the 92 KB screen and the audio buffer. After any tick, `screen.raw_buffer`,
  `screen.ndarray`, `sound.raw_buffer` and `sound.ndarray` hold the same bytes
  as in 0.1.6, and so do save states. A load or a restore still copies both.
  `tick(1)` without rendering runs 10% faster on Red and 4% to 6% faster on
  Crystal, and the PokeSim pattern, 4 frames a tick rendering every 30th
  frame, 1% to 2% faster. Rendering every frame is unchanged.
- `memory.read_bytes`, memory slices and `tick_read` copy each run of
  addresses the bus maps straight to a buffer, such as work RAM, high RAM,
  video RAM, the ROM banks and mapped cartridge RAM, in one slice copy. IO
  registers, OAM, the clock registers and other device-backed addresses still
  take the full bus read, in address order, so every byte equals a read of its
  address. Reading the 8 KB of work RAM at 0xc000 takes about 0.3 us instead
  of 11 us, and all 64 KB 16 to 39 us instead of 150 to 170 us, on Red and Crystal.
- The four sound channels advance their period timers in closed form instead
  of one period at a time. The square and wave positions move by division and
  the noise register jumps up to 14 steps at once. Save states and audio
  samples are identical to 0.1.6. On one core, Red and Crystal scenes run up to
  18% faster with sound emulated and sampling off, and up to 8% faster with
  sound sampled. Scenes with little sound activity are unchanged.
- The end of each run of CPU time ticks only the devices with an event due.
  PyBoy ticks the sound, serial port, timer and LCD every time, 470 to 620
  times a frame, although most of those ticks only advance a clock. In single
  speed a skipped device catches up when the CPU reads or writes one of its
  registers and at the end of the frame, so every run of CPU time ends at the
  same cycle as before. Double speed and single stepping still tick every
  device. Save states and audio samples are identical to 0.1.6. A halted CPU
  already jumps to the next device deadline, so halts needed no change. On
  one core, the six Red and Crystal bench scenes run 2% to 20% faster with
  sound emulated and sampling off, 14% faster on average.
- CPU reads and writes of work RAM, its echo up to 0xefff, high RAM, video
  RAM, the ROM banks and MBC3 and MBC5 cartridge RAM look up a table of 4 KiB
  pages instead of matching the address against every region. Each entry is a
  buffer offset derived from the bank registers. Bank switches, RAM enable,
  VBK, SVBK, the boot ROM register and state loads rebuild the table, so it
  never enters a save state. IO registers, OAM, the clock registers and other
  cartridge RAM keep the full path. A cartridge write now reads the host clock
  only when it writes the MBC3 clock. Save states and audio samples are
  identical to 0.1.6. On one core, the six Red and Crystal bench scenes run 5%
  to 23% faster with sound emulated and sampling off, 13% faster on average.
- The Linux x86_64 wheel is built with profile-guided optimization from a
  committed profile of Red and Crystal play, recorded with `tools/pgo.sh` and
  built with Rust 1.97.1. Save states and audio are identical to a build
  without it. Through Python on one core, Red and Crystal scenes run 12% to 33%
  faster in the PokeSim pattern (a render every 30 frames, no sampling), up to
  12% faster with render and sound every frame, and 12% to 24% faster headless.
  The other wheels and the sdist are unchanged. The profile holds no ROM or
  save data. See `docs/RELEASING.md` for how to refresh it.

## 0.1.6

A run of any length keeps saving states that load again.

### Fixed

- State loading refused a CPU cycle count above 2^48 (about 777 emulated
  days), but saving had no such limit. A long run at maximum speed (a hosted
  game reaches it in about 2.7 days) kept writing states that every later load
  rejected as an invalid emulator state. Now each frame that ends above 2^47
  cycles moves every absolute clock back by one common multiple of 2^40, so a
  state never grows past about 2^47 and 0.1.5 can still load it. The clocks
  moved are the CPU, LCD, timer, serial and sound clocks, plus the sound
  sample deadlines by the matching half step in double speed. A state saved
  above 2^48 by an older build is rebased the same way when it loads, with all
  progress kept. A state at or below 2^48 loads byte for byte as before. The
  new feature name `long_run_state` reports it.

### Changed

- `registers()["cycles"]` drops by a multiple of 2^40 when a frame ends above
  2^47 cycles. Use differences between nearby readings, not the absolute
  value, for timing.

### Tests

- A state saved past the old cap loads and runs like the same state at small
  clocks for 1500 frames, on DMG and on CGB in double speed. A state at
  exactly 2^48 loads unchanged and one cycle more is rebased. A run across the
  in-memory rebase matches the same run at small clocks frame by frame for up
  to 2400 frames in screen, RAM and every clock offset, and in every audio
  sample at 47880 Hz (an exact 88 cycles per sample). At 48000 Hz the audio
  already differed between small and large clocks in 0.1.5, because sample
  deadlines are floats that round more coarsely at large values. Screens and
  RAM still match there.

## 0.1.5

A save state now continues exactly like the run that saved it, in any process.

### Changed (intentional divergence from PyBoy 2.7.0)

- The window line counter is reset at line 0 of every rendered frame. Format 15
  save states do not store it, and PyBoy resets it only after a rendered line
  143. The first rendered frame after a load therefore depended on what the
  loading machine had run before: a fresh process drew the window one line
  low, and so did a run without rendering since boot or an LCD switched off
  mid-frame. Now that frame matches the uninterrupted run. It differs from
  PyBoy 2.7.0 by that one frame only. The state format is unchanged. The new
  feature name `exact_state_reload` reports it.

### Tests

- A long determinism test runs one input script in separate processes and
  compares a state and screen hash at 20 intervals, then loads the midpoint
  save state in a fresh process and checks every later interval. Every test
  job runs 20,000 frames on the demo ROM, and a Linux job runs 200,000 (about
  a minute) on every pull request and push to main. `PYBOY_RS_DETERMINISM_ROM`
  adds local games.

### CI

- macOS jobs and the arm64 macOS wheel run on `macos-15`. GitHub no longer
  accepts `macos-14`. The wheel keeps its `macosx_11_0_arm64` tag.

## 0.1.4

The tag v0.1.3 was never published as a release: its wheel run built
everything but failed the release file check. 0.1.4 is the same code as
v0.1.3 plus the pinned maturin below, and carries its DIV fix.

### Fixed

- With sound emulation off, a game write to DIV (0xFF04) no longer resets the
  APU frame sequencer target to `MAX_CYCLES` (2^31). A state whose sound clock
  was past that point, such as a long-running save made with sound on, then
  failed to load with "Invalid scheduler state" after the next DIV write. The
  write now leaves the sound state alone, as a sound tick already does with
  sound off. PyBoy 2.7.0 has the same reset. Saves made with sound off from
  boot are unchanged, because their target is already `MAX_CYCLES`.

### Packaging

- The wheel workflow pins maturin 1.15.0. maturin 1.16.0 writes the Linux
  wheel tags as `manylinux2014_*.manylinux_2_17_*`, which changed the file
  names the release check and the README expect.

## 0.1.2

MBC3 real-time clock fixes so Gen 2 games can set and stop their clock. Game
visible clock behavior now intentionally differs from PyBoy 2.7.0 where PyBoy
does not follow the hardware.

### Changed (intentional divergence from PyBoy 2.7.0)

- A game write to an RTC register sets exactly that counter, as Pan Docs
  describes: 0x08 seconds, 0x09 minutes, 0x0A hours, 0x0B the low eight day
  bits, 0x0C day bit 8 (bit 0), halt (bit 6) and day carry (bit 7). PyBoy
  turns every write into an adjustment of its base timestamp that also moves
  the other counters. Out of range values are masked to the register width
  (six bits for seconds and minutes, five for hours) and then wrap without a
  carry, so 60 to 63 read as 0 to 3 and 24 to 31 as 0 to 7. A seconds write
  also clears the sub-second fraction. Other writes keep it.
- The halt bit stops the clock, and clearing it resumes from the frozen value.
  This composes with the clock lock, `set_rtc_registers`, `rtc_registers`, the
  day carry and `latch_rtc`. A halted clock is stored in `.rtc` files and save
  states as the base timestamp that shows the frozen value at the moment of
  writing, so the ten-byte formats are unchanged and PyBoy reads such a file as
  a running clock at the right time. A loaded halted clock freezes at its first
  use (the next frame or a game access), so `load_state` followed by
  `set_clock_lock_state` restores it exactly, and a file written back before
  then is unchanged. After that, with a host clock, a halted file moves forward
  by the host time between the freeze and the write.

### Fixed

- Loading a save state is deterministic. The latch is rebuilt from the loaded
  clock (again at the first use, so a lock applied right after loading counts)
  and the latch command is reset, instead of keeping whatever the loading
  emulator had. The state layout is unchanged, so Gen 1 states stay byte
  identical to PyBoy 2.7.0 and 0.1.1 Gen 2 states still load. Clock flags other
  than 0 or 1 in a state are rejected.
- `memory[a:a]` returns `[]` (and an empty slice write does nothing) instead of
  raising. PyBoy 2.7.0 raises here.

### Added

- Execution runtime format 2 carries a halted clock's frozen value. It is
  written only while a clock is halted, so every other checkpoint keeps the
  0.1.1 layout and old checkpoints and recordings still restore and replay.
  Checkpoints record the format their runtime uses.
- Features `rtc_register_writes`, `rtc_halt` and `empty_memory_slices`.

## 0.1.1

Real-time clock support and release hardening.

### Added

- `rtc_file` import and export in PyBoy 2.7.0's ten-byte `.rtc` format:
  `PyBoy(..., rtc_file=stream)`, `export_rtc` (`rtc_export`) and `rtc_import`.
- `stop(ram_file=..., rtc_file=...)` writes battery RAM and the clock.
- Deterministic clock: `lock_clock(at, follow_frames)`, `unlock_clock`,
  `advance_clock`, `clock_now`, `clock_locked`, plus `clock_lock_state` and
  `set_clock_lock_state` to save and restore a lock exactly.
- `rtc_registers`, `set_rtc_registers`, `rtc_state`, `set_rtc_timezero`.
- Capability detection that does not depend on the version number:
  `pyboy_rs.FEATURES`, `pyboy_rs.has_feature(name)`, `pyboy_rs.HAS_CLOCK_CONTROL`
  and `PyBoy.has_rtc` (False, never an error, without a clock). `pyboy_rs.__version__`
  is new.

### Fixed before the first tag (#3)

- `rtc_export()` and `stop(rtc_file=...)` while the clock is locked now write the
  host-following equivalent. They used to write the base relative to the locked
  fake time, which an unlocked emulator or a real cartridge read as roughly
  1000 days off. `rtc_export(raw=True)` keeps the stored base. New features:
  `rtc_export_follows_host`, `checkpoint_clock_lock`.
- `has_live_rtc` is false for a locked clock, so execution recording works with
  a locked clock and still refuses a live one. Clock changes are refused while
  recording.
- Execution checkpoints carry the clock lock. Restoring one with no clock data
  releases any lock (without shifting the clock) instead of keeping it.
- Execution checkpoints are compatible across builds: they check the state
  format (`pyboy-format-15`), the runtime format and the cartridge, not the
  native build. Checkpoints with no format information still need the same build.
- Profiling code is no longer in release wheels; it is the `profile` cargo
  feature. Without it `start_profiling` and friends raise `RuntimeError`;
  `has_feature("profiling")` tells them apart.
- The release workflow refuses to modify a published release and attaches a
  checksum file with the six packages.

### Added before the first tag (#4)

- `memory.read_bank_bytes(bank, start, stop)` and the native
  `Machine.read_bank_bytes(bank, start, stop)` read a banked range (a whole WRAM,
  cartridge RAM or VRAM bank) in one native call and returns `bytes`. Banked
  slices `memory[bank, start:stop]` use the same call instead of one call per
  byte. Values and errors match the per-byte reads exactly. Feature `bank_bytes`.

### Known limits

- Using an emulator from another thread during `tick` raises
  `RuntimeError: Already borrowed`.
- On Game Boy Color, a save made with sound off is silent when loaded into a
  sound-on emulator (and the reverse). Load saves with the same `sound_emulated`.

### Deviations from PyBoy 2.7.0

- Importing an `.rtc` file with a non-finite timestamp (NaN or infinity) or a
  halt or day-carry byte above 1 is rejected with `ValueError`; PyBoy loads it
  and misbehaves. A rejected import leaves the clock unchanged.
- `stop` truncates the stream it writes to; PyBoy overwrites the first ten bytes
  in place and leaves any longer tail.

### Changed

- `stop()` no longer fails when the constructor's `ram_file` or `rtc_file` is
  read-only (for example `open("gold.rtc", "rb")`). PyBoy 2.7.0 never writes the
  constructor streams. They are now written at `stop()` only if they are
  writable; streams passed explicitly to `stop` are still written and errors
  still raise. `stopped` is always set, even if a write fails.
- Clock lock values and `advance_clock` are range checked. An advance (or lock
  field) that would make the clock non-finite or larger than 1e15 seconds in
  magnitude is rejected and changes nothing; previously two huge advances could
  overflow to infinity and later produce states that could not be loaded. The
  frame counter saturates instead of overflowing.

### Limitations

- Raw save states do not carry the clock lock (execution checkpoints do). Store `clock_lock_state()` with
  each state and restore it with `set_clock_lock_state` after `load_state`.
  Loading a state saved while locked into an unlocked emulator, or into PyBoy,
  makes the clock jump by host time minus the lock base.

### Packaging

- Version 0.1.1 is `pyproject.toml`, `Cargo.toml` and `pyboy_rs.__version__`.
- Wheel workflow: sdist, manylinux2014 x86_64 and aarch64, macOS x86_64 and
  arm64, Windows amd64, each wheel smoke-tested on Python 3.11, 3.12 and 3.13
  (import, version, a short run and `Machine.read_bank_bytes` against per-byte
  reads).
- A `v*` tag publishes the GitHub release (the distribution channel) with the six
  files and `SHA256SUMS.txt`, and this CHANGELOG section as the notes. The run
  fails before building unless the tag equals the version in `Cargo.toml` and
  `pyproject.toml` (and `__init__.py` and `Cargo.lock` agree). The assets are
  checked against `SHA256SUMS.txt` after upload, before the draft is published.
- A manual `workflow_dispatch` run is a dry run: it builds, tests and uploads the
  release files as the `release-files` workflow artifact and never touches a
  release. PyPI stays a manual opt-in input, off by default, never on a tag.
- README documents installing a wheel from the GitHub release URL with its sha256.
- `THIRD_PARTY_NOTICES.md`, LGPL relinking instructions, and LICENSE files in
  sdist and wheel. Local filesystem paths removed from two benchmark files.
- README corrected: PokeBench does not use PyBoy RS.

## 0.1.0

Initial Rust translation of PyBoy 2.7.0 with PyO3 bindings.
