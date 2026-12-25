# Core speed design

This note looks at ways to make the core faster without changing a single
emulated bit. It is based on a profile of the core alone (no Python) on
late-game saves of three Game Boy and Game Boy Color games, run the way
PokeSim runs them. The numbers below describe the core, not any one game, and
every proposal must hold for any cartridge.

## What the profile says

The profile used a release build without PGO, one pinned core and an
in-process sampler. Linux `perf` was not available. The machine was shared,
with a load average between 2 and 10, so fps values are only accurate to
about 10%. The shipped wheels are built with PGO and run somewhat faster.

Each run replays 216,000 frames (one emulated hour) from a save, either idle
or with scripted input. The picture is drawn never, on every frame, or on one
frame in 30 (the app pattern). Frames per second, median of three runs:

| Save | Input | Picture off | Every frame | App pattern |
| --- | --- | ---: | ---: | ---: |
| Red | idle | 24,568 | 12,589 | 24,153 |
| Red | scripted | 19,004 | 13,893 | 22,952 |
| Gold | idle | 17,176 | 10,230 | 14,328 |
| Gold | scripted | 22,543 | 12,059 | 21,898 |
| Crystal | idle | 13,603 | 8,830 | 13,351 |
| Crystal | scripted | 21,350 | 11,295 | 20,807 |

Drawing a frame costs 39 to 42 microseconds on every save. The app pattern
pays that on one frame in 30, which costs 1% to 3% over picture off.

One every-frame Red run fell from about 14,000 to 8,600 fps partway through.
Another run of the same frames, with the same input and the same final state,
stayed at 14,000 throughout, and the load average rose from 2 to 6 during the
slow run. The fall was machine load, not a change in what the game draws.

Where the time goes, as a share of samples across the six picture-off runs:

| Part | Share |
| --- | ---: |
| Fetch and decode (bank mapping, ROM read, length table) | 24% to 29% |
| Opcode execution | 19% to 24% |
| Bus reads and writes | 10% to 16% |
| Opcode dispatch (the jump table, call and return) | 9% to 10% |
| LCD timing | 7% to 10% |
| Scheduler and per-slice device checks | 6% to 7% |
| Per-instruction loop checks | 5% to 6% |
| Interrupt checks at slice start | 4% to 5% |
| Timer, banking, sound and the rest | 1% to 6% |

`Bus::fetch` alone is 13% of samples, and the opcode length lookup in
`fetch_and_execute` is the hottest single line at up to 7.5%.

With the picture drawn on every frame, drawing and LCD timing take 38% to 46%
of samples:

| Part, every frame drawn, idle | Red | Gold | Crystal |
| --- | ---: | ---: | ---: |
| All of `lcd.rs` | 45.6% | 43.0% | 37.9% |
| Background and window pixel loop | 19.6% | 16.7% | 14.4% |
| Per-tile setup (map, attributes, flips) | 5.8% | 7.2% | 6.1% |
| Tile row decode | 3.5% | 5.5% | 4.6% |
| OAM scan for each line | 5.0% | 3.9% | 2.4% |
| Sprite pixels | 3.0% | under 0.1% | under 0.1% |
| Palette build for each line | 0.9% | 1.5% | 1.3% |
| LCD timing | 3.7% | 4.0% | 3.7% |

A counting build of the same core, run on the same replays with the picture
off, gives these numbers:

| | Red idle | Red input | Gold idle | Gold input | Crystal idle | Crystal input |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Instructions per frame | 3,492 | 4,233 | 5,900 | 4,210 | 5,828 | 4,121 |
| Halted share of cycles | 0.54 | 0.40 | 0.00 | 0.32 | 0.00 | 0.34 |
| Slices per frame | 482 | 522 | 458 | 545 | 665 | 557 |
| Instructions per running slice | 15.1 | 12.6 | 12.9 | 13.0 | 8.8 | 12.7 |
| Instructions per straight-line block | 4.2 | 4.2 | 3.1 | 2.9 | 3.1 | 3.0 |
| Distinct instruction addresses | 2,313 | 15,836 | 5,272 | 27,935 | 1,128 | 19,011 |
| Addresses covering 90% of instructions | 778 | 980 | 89 | 1,299 | 253 | 1,270 |
| Instructions run from RAM | 2.4% | 2.0% | 1.4% | 1.7% | 1.4% | 1.8% |
| ROM-area writes per frame | 30.6 | 78.3 | 2.7 | 18.3 | 238.8 | 28.0 |
| 256-byte ROM chunks run | 64 | 260 | 117 | 452 | 35 | 330 |

Every bank switch came from code in bank 0, and the only code run from RAM
was the 10-byte DMA routine in high RAM, which nothing rewrote. Slices end
mostly at LCD mode changes, about 450 times per frame, and then at ROM-area
writes, HALT and a few sound, LCD and joypad register writes.

Four findings drive the proposals.

1. Fetch and decode cost as much as executing the instructions. The fetch
   path checks the boot ROM, maps the program counter to a ROM bank, bounds
   checks three bytes and splits them into an opcode and an operand. It does
   this again for every instruction, even though ROM bytes never change while
   the CPU runs.
2. The working set of code is small. A few hundred to a few thousand distinct
   ROM addresses cover 90% of executed instructions, so a decoded copy of the
   code that runs stays in cache.
3. Slices are short. The scheduler ends a slice at every device deadline and
   on every bail, so the CPU loop runs only 9 to 15 instructions at a time.
   Any cost paid once per slice is paid hundreds of times per frame.
4. When the picture is drawn, drawing is the largest single cost, and most of
   it is the loop that stores each background pixel and its attribute byte.
   Work done once per line (palettes, the OAM scan) is a smaller part.

## A. Pre-decoded instruction cache

### Recommendation

Build it. Keep a decoded copy of the cartridge ROM, one entry per byte offset,
holding exactly what `fetch_and_execute` computes from the three bytes at that
offset: the opcode index (with the CB prefix folded in) and the operand. The
CPU loop looks up the entry for the current program counter and calls the same
`opcodes::execute`. Everything else stays where it is: the cycle deadline, the
bail check, the no-progress check and interrupt handling at the start of each
slice.

Each entry is filled the first time its offset runs. Code outside the
cartridge ROM (work RAM, high RAM, the boot ROM) goes through the existing
fetch path.

Built as one flat table, one 4-byte entry per ROM byte, so a lookup is one
load. A first version kept an index of 256-byte chunks to save memory, but
its two dependent loads made it slower than main even with the cache on
(Red 22,492 against 25,098 frames per second). The flat table is allocated
zeroed, which keeps its memory cost small (see Memory below).

A block cache, which runs a straight line of instructions with one set of
checks, is not worth building. Blocks average 2.9 to 4.2 instructions, so it
would save little over a per-instruction cache, and it is much harder to
prove identical.

### Measured gain

The cache removes the ROM read, the bounds check, the length lookup and the
operand assembly. It keeps a range check, the bank mapping and one load from
the entry table per instruction. The estimate was +9% to +21% with the
picture off. The measured gain is a third to a half of that.

Frames per second of the harness with the picture off, best of 5 runs of
43,200 frames, main and the cache build interleaved:

| Save | Mode | Main | With the cache | Gain |
| --- | --- | ---: | ---: | ---: |
| Red | idle | 25,868 | 26,872 | +3.9% |
| Red | input | 25,661 | 26,641 | +3.8% |
| Gold | idle | 18,684 | 20,213 | +8.2% |
| Gold | input | 24,154 | 25,806 | +6.8% |
| Crystal | idle | 14,254 | 15,138 | +6.2% |
| Crystal | input | 23,025 | 24,685 | +7.2% |

With the picture drawn every frame the gain is +3.2% to +4.9%, and with it
drawn every 30th frame +4.0% to +8.1%. In `benchmark.rs`, best of 7, it is
+3.0% to +6.7% in batch mode, +3.2% to +5.9% in frame mode, +3.5% to +5.4%
in audio mode and +4.9% to +6.5% in render mode. No mode is slower.

These numbers come from a quiet machine: each run started only when the
one-minute load average was below 2. The merge measurement, taken on a loaded
machine with main run again in the same rounds as an A/A control (within 1.9%
in every mode), agreed to within 1.2 points on every harness cell. Its
`benchmark.rs` gains, taken at a load average of 11 to 13, differ by up to
4.1 points. All 18 cells give the same state and frame hashes as main over 216,000
frames.

### Memory

1. The table holds one 4-byte entry per ROM byte: 4 MiB for a 1 MiB
   cartridge such as Red, 8 MiB for a 2 MiB one such as Gold or Crystal. It
   is allocated zeroed when the CPU first runs, and the system backs a zeroed
   allocation with memory only for the pages written. Each 4 KiB page holds
   the entries for 1 KiB of ROM.
2. Measured at the end of a 43,200-frame run, the cache adds 128 KiB to
   648 KiB of resident memory. Peak resident memory rises by 4 KiB to 8 KiB
   for Red and not at all for Gold and Crystal, whose peak comes earlier in
   the run.
3. The bound, reached only if code ran from every 1 KiB of ROM, is the whole
   table: 4 MiB for Red, 8 MiB for Gold and Crystal.
4. A copied machine starts with an empty table, so copying a machine does
   not copy the table or back it with memory.

Save states do not include the cache. A loaded state leaves the ROM bytes as
they were, so the entries stay valid.

### Why it stays game-neutral

1. The lookup uses the same two bank registers as `Bus::fetch`,
   `rombank_selected_low` and `rombank_selected`, which every bank controller
   in the core sets, including MBC1 in its large-ROM mode. It knows nothing
   about any controller, game or address.
2. Entries are keyed by ROM offset, so any bank layout and any pattern of bank
   switches maps through the same arithmetic. It does not rely on ROM-area
   writes ending the slice.
3. Code in RAM, the boot ROM and the rare instruction whose three bytes cross
   the end of a bank window take the existing fetch path. Code that rewrites
   itself can only live in RAM, so it is never cached.
4. Memory follows the code that runs, not the cartridge size.

### Why it is bit identical

An entry is a pure function of three ROM bytes, so it is correct as long as
those bytes have not changed since it was filled and the lookup maps the
program counter to the same offset as `fetch` does.

1. ROM bytes change only from outside the CPU, through
   `Cartridge::override_rom`, through writes to `cartridge.rom` from Python,
   and through breakpoints that patch in opcode 0xDB. The ROM becomes a small
   type whose every mutable access takes a new generation number. The cache
   compares generations at the start of each slice and drops everything on a
   change. A program writing to the ROM area only talks to the bank
   controller and never changes ROM bytes.
2. The lookup recomputes the bank mapping for each instruction with the same
   conditions and arithmetic as `Bus::fetch`, so a bank switch takes effect on
   the very next instruction, as it does today.
3. The boot ROM flag can change only through a write to 0xFF50, which bails.
   It is checked once per slice.
4. Three-byte reads that would cross the end of the ROM or the edge of a bank
   window fall back to `fetch`, as today.
5. Illegal opcodes decode as before and still add no cycles, so the loop
   reports the same `NoProgress` error at the same address.

### What cannot move out of the loop

Three checks must still happen after each instruction to stop at the same
place as today.

1. The cycle deadline. Slices end at device deadlines, which fall in the
   middle of blocks. The loop must stop after the first instruction that
   reaches the deadline, because devices tick lazily from `cpu.cycles` and an
   interrupt raised by the deadline is taken at the next slice start.
2. The bail flag, but only after instructions that write memory. The bail
   comes from the written address, which is known only at run time. Other
   instructions can bail only if they are HALT, EI, RETI or 0xDB, which is a
   static property of the opcode.
3. The program counter itself, after every jump, call, return, restart and
   conditional branch.

The no-progress check and the boot ROM check are static, and the bank
mapping is fixed for a whole slice.

### What would prove it identical

1. Lockstep tests in the core: the same machine run with the cache on and
   off, from power on and with input, on DMG and CGB, comparing the full save
   state and the audio buffer after every frame.
2. A test that patches ROM bytes under code the cache has already decoded and
   compares against fetching.
3. Identical save state hashes after long runs from the late-game saves in
   every render mode, with the cache on and off in the same binary, and
   against the previous release.
4. The existing 200,000 frame determinism job and the PyBoy comparison tests.
5. In debug builds, an assertion that each cached entry equals what `fetch`
   would decode, so every debug test checks every instruction it runs.

### Risks

1. A new way to change ROM bytes that skips the generation. The `Rom` type
   makes this hard: the bytes are private, and every `&mut` access takes a new
   generation.
2. Gains smaller than the fetch share. The lookup still costs a branch and a
   load per instruction, and short slices limit what the loop can amortise.
3. Memory, bounded above. The PR reports retained memory before and after.

## B. Drawing

Whenever a picture is made, drawing is the larger prize. It costs 39 to 42
microseconds per frame and 38% to 46% of an every-frame run, against 24% to
29% for fetch and decode. The app pattern draws one frame in 30, so there any
drawing gain is worth under 3%, but every caller that wants the picture on
each frame gains far more from drawing than from the CPU.

Four options, each judged by what it needs for identical framebuffers.

### B1. A faster pixel loop (built)

`tile_span` stored each pixel through a loop whose length was known only at
run time, and indexed a four-color palette with a value the compiler could
not prove is below 4. That loop was 14% to 20% of every-frame time, and the
setup around it another 6% to 7%. What was built:

1. Each tile row stays one u64 of eight color bytes. A flipped tile swaps
   the bytes.
2. The eight attribute bytes come from one zero-byte test plus the priority
   bit, stored in one write.
3. A whole tile looks up its eight pixels in a loop of fixed length 8, with
   the color index masked to two bits. Partial tiles at the screen edges
   copy the visible part.
4. Lines without the color renderer build one palette instead of eight.
5. Sprites are unchanged. Hoisting the sprite palette choice out of the
   pixel loop measured slower.

The first plan, building the 8 colors and 8 attributes as arrays and storing
each as one block, made background drawing 28% to 30% slower and was
dropped.

- Identical framebuffers: the function still computes the same values from
  the same VRAM, registers and palettes at the same moment. Only how the
  stores are issued changes, and the mask is a no-op because tile colors are
  always 0 to 3.
- Proof: a test keeps the old drawing code and compares framebuffer and
  attributes against it on random VRAM, OAM, palettes and registers, changed
  between lines, on DMG, CGB in DMG mode and CGB. All 18 long-run cells give
  the same state and frame hashes as the parent over 216,000 frames, in the
  default and the PGO build.
- Memory: peak resident memory is unchanged in all 18 cells.
- Risk: low. The output is easy to compare against the old code.

Harness frames per second with the picture drawn every frame, best of 9
rounds interleaved with the parent (the cache), PGO build as released:

| Save | Mode | Parent | B1 | Gain |
| --- | --- | ---: | ---: | ---: |
| Red | idle | 16,660 | 17,722 | +6.4% |
| Red | input | 17,459 | 18,883 | +8.2% |
| Gold | idle | 12,910 | 14,164 | +9.7% |
| Gold | input | 14,372 | 15,656 | +8.9% |
| Crystal | idle | 10,898 | 11,664 | +7.0% |
| Crystal | input | 13,868 | 15,050 | +8.5% |

The default release build gains +6.0% to +9.4% in the same cells. With the
picture drawn every 30th frame the PGO build gains +0.3% to +1.1%. In
`benchmark.rs` it gains +4.1% to +8.9% in render mode and +4.3% to +5.3% in
audio mode. The estimate was +8% to +11% for a halved loop.

B1 was first reported as +21% to +26%. That was the background drawing loop
alone, timed by `benchmark.rs` profile mode, which draws the 144 lines of a
frame without running the CPU. A whole run that draws every frame gains 6%
to 10%.

With the picture off none of the changed code runs, and with it drawn every
30th frame little of it does. In the default build 76 of 78 pyboy-core
functions are instruction-identical to the parent, and the two that differ
are the two `tile_span` copies. Everything placed after them moves by 16 to
464 bytes. Some of these modes still read slower than the A/A control, by up
to 2.6% in the default build and up to 0.9% in the PGO build. That is code
placement. The i7-10700K these were measured on has the Skylake family's
jump erratum fix, which makes speed depend on where jumps fall against
32-byte boundaries. In the PGO build, recording the parent's profile again
and rebuilding the unchanged parent changes 8 CPU and LCD functions and
reads slower than the A/A control in 13 modes, by up to 2.7%. The cause was
Crystal's cartridge clock, which read the host clock, so Crystal played
differently in each recording. `tools/pgo_play.py` now locks that clock, and
two records of the same source give the same profile and the same wheel byte
for byte.

### B2. Less work per line (built)

Each line scanned all 40 OAM entries with two signed compares per entry (2%
to 5% of every-frame time), and each CGB line converted its 32 palette
colors one call at a time (1% to 1.5%). What was built:

1. The OAM scan tests each entry with one unsigned compare,
   `ly + 16 - oam_y < height` with wraparound. It still keeps the first 10
   sprites on the line in OAM order.
2. The 32 CGB background colors are converted in one pass and split into the
   eight palettes.

The plan was two caches: a sprite list per line kept until an OAM write, an
OAM DMA or a change of sprite height, and the converted CGB colors kept until
a palette write. Each needs every one of those writes to drop it, and a
missed one gives a wrong picture only in frames that change OAM or palettes
mid-frame. The built version keeps nothing between lines, so no write has to
invalidate anything.

- Identical framebuffers: the unsigned test is true for exactly the lines,
  OAM Y bytes and heights the two signed compares accept, and the colors are
  the same function of the same palette bytes.
- Proof: one test checks the new line test against the signed one for every
  line, OAM Y byte and sprite height, and another checks every color of 1,000
  random palettes against the old conversion. The random comparison from B1
  now also crowds sprites into a band in some frames, so lines pass the
  ten-sprite limit. All 18 long-run cells give the same state and frame
  hashes as the parent over 216,000 frames, in the default and the PGO build.
- Memory: peak resident memory is unchanged in all 18 cells.
- Risk: low. Nothing is cached, and both changes are checked against the old
  code over every input or over random ones.

Harness frames per second with the picture drawn every frame, best of 9
rounds interleaved with the parent (B1), PGO build as released:

| Save | Mode | Parent | B2 | Gain |
| --- | --- | ---: | ---: | ---: |
| Red | idle | 17,775 | 18,237 | +2.6% |
| Red | input | 19,018 | 19,675 | +3.5% |
| Gold | idle | 14,151 | 14,760 | +4.3% |
| Gold | input | 15,668 | 16,327 | +4.2% |
| Crystal | idle | 11,658 | 12,024 | +3.1% |
| Crystal | input | 15,045 | 15,648 | +4.0% |

The default release build gains +0.5% to +4.8% in the same cells. In
`benchmark.rs` the PGO build gains +1.0% to +3.9% in render mode and +1.3% to
+3.1% in audio mode. The estimate was 3% to 6%.

With the picture off none of the changed code runs, and with it drawn every
30th frame little of it does. In the default build 73 of 75 pyboy-core
functions are instruction-identical to the parent. The two that differ are
`Lcd::scanline` and `Lcd::scanline_sprites`, and `opcodes::execute` does not
move. A few of these modes still read slower than the A/A control, by up to
2.0% in the default build (`benchmark.rs` frame mode, which never draws) and
up to 1.7% in the PGO build. A recheck of the three PGO ones read -0.9% to
+0.4%, while Red batch, which ran with them, went from -0.9% to -1.4%. That
is code placement, as for B1. In the PGO build 9
functions differ, and 7 of them are among the 8 that a new profile alone
changes.

### B3. Deferred one-pass drawing (declined)

Declined after B1 and B2 were measured. The drawing that is left is
per-pixel work, which B3 does not change. In a run that draws every frame,
drawing is still 29% to 40% of the time in the sampler (default build, after
B2) and 35% to 46% by timing on the PGO build, down from 40% to 53% before
B1. `tile_span` alone is 19% to 26% of the run and `tile_bits` 3.6% to 5.5%.
The per-line parts B3 could remove, `scanline` (0.3% to 0.5%) and
`scanline_tiles` (0.4% to 1.2%) plus the call and setup around them, come to
about 2% to 3% of the run. That is inside what a rebuild alone moves on this
machine (up to 2.7%), and B3 would add the missed-input risk below across 13
kinds of write. The samples, the script that splits them and every table are
in `data/profiles/2026-11-18-loaded-ab/b3-draw/` on the measuring machine.
`data/` is not in the repository.

The design as proposed:

Draw lines that are due but not drawn in one pass at the latest moment that
still sees the same inputs. Drawing the whole frame at its end when no
drawing input changed during it is the same mechanism, because a write can
come at any line, and the lines before it must be drawn with the old values
when it does. The pending lines are drawn first when any of these happen:

1. A write that can change a drawing input: VRAM, OAM, OAM DMA, HDMA, LCDC,
   SCX, SCY, WX, WY, BGP, OBP0, OBP1 and the CGB palette data registers.
2. The LCD being switched off, or `blank_screen` being called.
3. The end of a frame whose picture was asked for.
4. Anything that reads the framebuffer, the attributes or the save state.

- Identical framebuffers: the drawn lines and their order do not change, only
  the moment they are drawn. The window line counter advances only inside
  drawn lines and resets at line 0 and after line 143. `scanline_parameters`
  is still written at each horizontal blank, because it is in the save state.
- Proof: everything in B1, plus lockstep tests that write each listed input
  mid-frame, including a window toggled per line and scroll changed per line
  from a STAT interrupt, and an LCD switched off mid-frame.
- Gain: it removes the per-line call and setup and lets B2's work happen once
  per frame, but it leaves the per-pixel work as it is. After B1 and B2 the
  remaining gain is a few percent.
- Risk: high. VRAM is written through the fast memory map, so detecting the
  write needs the VRAM pages on the slow path while lines are pending. HDMA
  and OAM DMA need explicit flushes. A missed input gives wrong pixels only in
  frames that change it mid-frame, which ordinary tests can miss.

### B4. Skipping lines or frames whose inputs did not change

No. Proving a line unchanged means tracking all of VRAM, OAM, the palettes
and the registers since the last drawn frame, which costs about what drawing
a typical line does, and adds the same missed-input risk as B3.

### B5. Whole tiles into a padded line buffer (built)

After B1 the first and last tile of each background or window span still
took a separate partial copy, since the scroll offset puts the span edges
inside a tile. B5 draws every tile whole into a line buffer of 176 pixels,
the 160 on screen plus 8 of margin on each side, and copies the 160 screen
pixels and their attributes into the framebuffer once per line:

1. The first tile of a span starts up to 7 pixels left of the span and the
   last ends up to 7 pixels right of it, in the margin.
2. The window is drawn after the background, so it covers the background
   tile that runs past its left edge.
3. The partial-tile branch is gone. The loop has one body, of fixed length 8.

- Identical framebuffers: each screen pixel gets the same color and
  attributes from the same tile, row and palette. The pixels outside the
  span land in the margin or under the window and are never copied out.
- Proof: the random comparison against the old drawing code from B1 and B2
  covers scroll offsets and window positions, including a window left of
  the screen edge. All 18 long-run cells give the same state and frame
  hashes as the parent over 216,000 frames, in the default and the PGO build.
- Memory: the two buffers add 880 bytes per machine. Peak resident memory
  rises by at most 4 kB (one page) in Red on the PGO build and 12 kB in the
  default build, and does not change in Gold or Crystal.
- Risk: low. The output is compared against the old code, and the buffers
  are written before they are read on every line.

Harness frames per second with the picture drawn every frame, best of 9
rounds interleaved with the parent (main at dc0c24e, whose core is the same
as after #38), PGO build as released:

| Save | Mode | Parent | B5 | Gain | A/A |
| --- | --- | ---: | ---: | ---: | ---: |
| Red | idle | 18,069 | 18,662 | +3.3% | -0.3% |
| Red | input | 19,492 | 20,166 | +3.5% | +0.1% |
| Gold | idle | 14,379 | 15,109 | +5.1% | 0.0% |
| Gold | input | 16,194 | 16,777 | +3.6% | +0.3% |
| Crystal | idle | 11,898 | 12,372 | +4.0% | 0.0% |
| Crystal | input | 15,460 | 15,866 | +2.6% | +0.2% |

The largest A/A reading in these rounds was 0.7% in the harness and 1.0% in
`benchmark.rs`. In `benchmark.rs` the PGO build gains +2.7% to +4.7% in
render mode and +1.4% to +2.7% in audio mode. Drawn every 30th frame the
harness reads 0.0% to +2.1%.

With the picture off none of the changed code runs, and `benchmark.rs` batch
and frame modes never draw. On the PGO build those read -0.1% to +1.4% in
the harness and +0.8% to +3.0% in `benchmark.rs`. That is code placement, as
for B1, not a gain from B5. The default release build gains +0.8% to +3.1%
in the harness cells drawn every frame, +1.9% to +4.5% in render mode and
+0.9% to +3.1% in audio mode. Its cells that draw rarely or never read -3.5%
to +1.0%, slower than the A/A control in 7 of 18, most in Gold idle drawn
every 30th frame (-3.5% against -0.9%). Placement moves the default build
more than the PGO build here too. The raw rounds, hashes and scripts are in
`data/profiles/2026-11-18-padded-line/` (`data/` is not in the repository).

### B6. Sprite colors once per sprite, and on-screen columns only (dropped)

Two changes to the sprite loop, built one on top of the other:

1. B6a looks up a sprite's four colors and which background pixels hide it
   once per sprite on each line, instead of once per pixel.
2. B6b works out once which of a sprite's eight columns are on the screen
   and draws only those, instead of checking each pixel against the edges.

Both gave identical runs: all 18 long-run cells give the same state and
frame hashes as their parent over 216,000 frames in the default build. Peak
resident memory did not change. Neither leaves the code simpler: B6a adds 12
lines to `lcd.rs` and B6b adds 5. So each had to win by more than the A/A
spread of its own rounds, and neither did.

Harness frames per second with the picture drawn every frame, best of 9
rounds interleaved with the parent, PGO build as released. B6a is measured
against B5 and B6b against B6a:

| Save | Mode | B6a | A/A | B6b | A/A |
| --- | --- | ---: | ---: | ---: | ---: |
| Red | idle | -1.4% | +0.3% | +1.3% | -0.1% |
| Red | input | -3.1% | -0.1% | +0.7% | -0.1% |
| Gold | idle | -1.9% | +0.6% | -0.2% | -0.1% |
| Gold | input | +0.3% | +0.4% | +0.8% | -0.3% |
| Crystal | idle | -1.0% | +0.3% | +0.6% | -0.5% |
| Crystal | input | +0.7% | +0.1% | +1.3% | +0.3% |

- B6a is slower than the A/A control in 15 of the 18 harness cells and 8 of
  the 12 `benchmark.rs` modes. Render mode reads +1.7%, -2.7% and -1.1%.
  With the picture off, where none of the changed code runs, it reads -0.3%
  to -2.8%, so code placement moved the whole loop. The default release
  build gains +0.5% to +1.9% drawn every frame and +0.2% to +2.4% in render
  mode, which PGO does not keep.
- B6b reads -2.1% to +1.3% across the harness and -0.3% to +1.4% in render
  mode. The largest A/A reading in its rounds was 1.5% in the harness and
  1.0% in `benchmark.rs`, so no cell gains more than build noise. It was
  only measured on top of B6a, which is dropped with it.
- Crystal's sound output in `benchmark.rs` audio mode differed between
  rounds of B6b, and between the parent's own two rounds the same way. The
  cartridge clock there starts from the wall clock.

The one-minute load average was 1.5 to 2.2 during the PGO rounds. The raw
rounds, hashes and scripts are in `data/profiles/2026-11-18-sprite-pick-clip/`.

### Recommendation

B1, B2 and B5 are built, each with the same proof as the cache plus
identical framebuffers and attributes after every frame. B3 waited until B1
and B2 were measured and is declined: the per-line part of the cost it
attacks is now inside build noise, and its risk is the highest. B4 is not
built. B6 was built, measured inside build noise or slower, and dropped.

## C. One native call for many frames (built)

`PyBoy.tick(count)` made two native calls per frame, `begin_frame` and
`run_frame`, and took the GIL back after every frame to apply input and check
for a pause. `run_frames(count, render, sound)` runs up to 600 frames with one
release of the GIL, calls `begin_frame` and `Machine::run_frame` in the same
order with the same arguments, and draws or samples sound only on the last
frame of the tick, as the loop did. `tick` uses it whenever no Python has to
run between frames:

- A recording records every frame, so it keeps the one-frame path.
- `tick_read` reads after its last frame, so that frame keeps the one-frame
  path.
- A run ends at the frame where queued input comes due.
- A hook stops the run inside a frame. The hook runs, that frame finishes from
  Python as before, and the next run starts after it.

The cap of 600 frames is ten emulated seconds, well under a second of real
time, so Ctrl+C still lands between calls. Python between frames only applied
input and checked the pause flag, and the run limits above keep every frame
where either could matter on the one-frame path. So the frames run exactly as
before. All 18 cells give the same state and frame hashes before and after
over 216,000 frames, in the default and the PGO build.

On one thread this is not a speed gain. Every one-thread difference in the
table below sits inside the spread of the parent run again in the same
rounds, up to 1.2%, so one thread is level. The change stays because a whole
tick now runs with the GIL released and every output is identical. It could
not gain much on one thread, because the wrapper was already cheap. With a
stub machine that returns at once, the parent's `tick(12)` costs 2,258 ns per
call, about 190 ns per frame, and the change's 622 ns. That is 0.8% of a Red
frame at 42,000 fps and 0.4% of a Crystal frame at 21,000 fps. On the PGO
build, best of 9 rounds of 86,400 frames, with tick lengths following the
input schedule of the speed harness (7,174 calls):

| Threads | Red idle | Red input | Gold idle | Gold input | Crystal idle | Crystal input | Mean | A/A mean |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | +1.5% | +1.7% | +1.1% | +1.2% | -0.5% | +1.8% | +1.1% | -0.1% |
| 2 | +2.6% | +3.7% | +1.2% | +2.7% | +0.6% | +2.5% | +2.2% | -0.3% |
| 4 | +5.3% | +5.4% | +1.8% | +4.5% | +1.4% | +2.7% | +3.5% | 0.0% |

The thread rows are total frames per second over all threads, best of 5.
Threads likely gain more because a frame no longer has to wait to take the
GIL back from another thread. Crystal idle at one thread equals its A/A control
(-0.6%). The default build reads +1.2% on the mean at one thread, also inside
build noise, with Gold idle and Crystal idle slower than their A/A controls by
at most 1.7 points.

With the picture on, the harness makes one tick per drawn frame, so a run
drawn every frame is all one-frame ticks. On the PGO build, best of 5, the six
cells drawn every frame read -0.9% to +1.0%, mean 0.0%. Crystal idle loses
0.9% against an A/A control of +0.1%, and Crystal input 0.6% against -0.2%.
Drawn every 30th frame they read -0.6% to +1.4%, mean +0.6%. Peak resident
memory does not rise: Red falls from about 37,200 to 35,400 kB, and the other
cells match to within a page.

One-frame ticks lose. Ticks capped at N frames, Red idle and Crystal idle,
best of 5:

| Frames per tick | 1 | 4 | 12 | 60 | 600 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Red idle | -0.7% | +2.2% | +2.2% | +2.3% | +2.1% |
| Crystal idle | -2.8% | -0.9% | 0.0% | -1.3% | +1.1% |
| A/A, both cells | -0.4%, -0.6% | +1.1%, -0.3% | -0.4%, +0.1% | -0.1%, -0.4% | -0.5%, +0.4% |

A one-frame tick still makes one native call per frame, so it cannot gain,
and it pays for the longer loop in `tick`. With a stub machine `tick(1)` costs
612 ns against the parent's 506 ns, 0.4% of a Red frame and 0.2% of a Crystal
frame. The native library is not the cause. Run under the parent's Python, the
change's library reads the same as the parent's, best of 5:

| Frames per tick | Cell | Parent Python, new library | Change | A/A |
| --- | --- | ---: | ---: | ---: |
| 1 | Red idle | +0.7% | -0.0% | +0.3% |
| 1 | Crystal idle | 0.0% | -0.9% | +1.1% |
| Schedule | Red idle | -0.4% | +1.7% | +0.1% |
| Schedule | Crystal idle | -0.7% | -0.2% | -0.2% |

So both readings come from the new loop. Across three runs of
one-frame ticks (the first version, which kept the old native calls for a
one-frame run, this version, and the split above), Red idle reads -1.7% to
0.0% and Crystal idle -2.8% to -0.9%. Crystal idle trails its A/A control by
1.3 to 2.2 points in all three, more than the wrapper's 106 ns explains.
`perf` is not available on this machine to look further. A separate path for
`tick(1)` could remove the loss at the cost of a second copy of the loop. It
is not built. Outside the link cable and the compatibility checks, PokeSim
ticks several frames at a time. The link cable ticks one frame at a time with
the picture drawn, and runs drawn every frame read 0.0% on the mean.

The raw rounds, hashes and scripts are in
`data/profiles/2026-11-18-multi-tick/` (`data/` is not in the repository).

## Other candidates

Each of these needs its own measurement and proof before it is built.

1. `Bus::fetch`, 13% of picture-off samples. Yes. It is what the cache
   replaces for code in ROM, which runs 98% of instructions. Code in RAM keeps
   using it.
2. Slice ends at LCD mode changes, about 450 per frame. Yes, after the cache,
   for mode changes nothing observes. With the picture off a mode change is
   observed only through an interrupt flag it sets (VBlank, and STAT for each
   enabled source), reads of STAT and LY, the scanline parameters stored at
   each horizontal blank, and HDMA on CGB, which has its own deadline. The
   scheduler could keep a deadline only at mode changes that set an
   interrupt flag, and step the LCD up to the current cycle before reads of
   STAT and LY and before writes to 0xFF40 to 0xFF4B. Those writes already
   end the slice. `Lcd::tick` takes one mode step per call today, so catching
   up needs a loop over steps. A halted CPU wakes only on an interrupt flag,
   so it is not affected. The gain is at most the scheduler and slice-start
   shares, 9% to 12% of picture-off time, for a game whose STAT register
   enables no source. Gold and Crystal take about 135 STAT interrupts per
   frame, so they would keep about a third of their slice ends and gain less.
   The proof adds a test that records the program counter at every interrupt
   entry, cache on against off, since a moved interrupt may not show in a
   save state until much later.

   Built. Slice ends skip mode changes that set no flag only with the
   picture off, since drawing needs the LCD at every mode change, and the
   picture switch changes only between frames. The LCD takes the skipped
   changes at their own cycles on its next tick. Sound needs two more
   limits. A sound tick finds a 512 Hz frame step at the first slice end at
   or past it, so skipping stops at the last mode change before the next
   frame step, and it never goes past the sound deadline. Skipping is also
   off while CGB HDMA runs, since an HBlank transfer copies a block at each
   entry to mode 0. The lockstep test runs a ROM that enables STAT
   sources from a table, polls LY and STAT, halts, switches the LCD off and,
   on CGB, runs HDMA and switches speed. With the picture on every fifth
   frame and notes playing, it matches the interrupt log, state, sound and
   frames against a machine with no skipping, over 50,000 skipped changes.
   All 18 long runs give the same state and frame hashes as the parent (B2)
   over 216,000 frames, in the default and the PGO build. On the PGO build,
   best of 9 rounds interleaved with the parent, it gains 15% to 35% with the
   picture off and 12% to 35% with it drawn every 30th frame. That is more
   than the bound above, so a slice end costs more than the shares the
   profile gave it. The default release build gains 12% to 27% with the
   picture off and 11% to 25% every 30th frame. Peak resident memory is
   unchanged.

   With the picture drawn every frame it reads -0.9% to +0.5%, slower than
   the A/A control in 4 of 6 cells by at most 0.9%, and `benchmark.rs`
   render and audio modes read -1.0% to +0.2%. The default build reads
   -1.7% to +0.3% in the same cells. This is not only code
   placement: the slice loop that runs with the picture on changed too. It
   now stores the next mode change after each LCD tick and checks the
   picture switch. But it is inside what a rebuild alone moves on this
   machine. Recording the parent's profile again and rebuilding the
   unchanged parent read slower than the A/A control by up to 2.7% (B1). A
   second copy of the slice loop for the picture-on case could remove the
   change, at the price of two hot loops to keep in step, so it was not
   built.
3. `lazy_slice_target`, 3.3%. No, not on its own. It runs once per slice and
   computes five deadlines without ticking any device unless the sound
   deadline may have moved. Keeping a cached minimum would save part of that
   3.3% at the price of invalidating it on every register write that moves a
   deadline. Item 2 cuts the number of calls instead, with no new
   invalidation rule.
4. Slice ends on ROM-area writes, 2.7 to 239 per frame. Dropped, measured
   slower. A bank switch sets no interrupt flag and moves no device
   deadline, and the cache maps banks per instruction, so a slice can go on
   past such a write when a check finds no device event, frame end, HDMA
   block or interrupt due and the slice target unchanged. Built that way it
   gave identical runs but was slower in every save: 3.7% to 4.0% in batch
   and 0.8% to 1.4% with the picture on. The likely cause is the check
   itself: it runs after every ROM-area write and recomputes the slice
   target, much as a slice end does.
5. Slice ends on sound and LCD register writes, about 10 per frame. No. Too
   few to matter.
6. Profile-guided builds for local benchmarks. Yes, for measurement only.
   Release wheels already use PGO, and comparing PGO builds would make local
   numbers match shipped ones.
7. Function-pointer dispatch in place of the opcode match. No. The compiler
   already emits a jump table, and indirect calls would stop inlining of the
   small handlers.
8. Full LTO (`lto = "fat"`) in place of thin LTO for release builds. Built.
   On the PGO build, best of 9 rounds interleaved with the parent (#41), the
   harness gains 0.0% to 2.9% in all 18 cells, none slower than its A/A
   control (within 1.2%), and `benchmark.rs` gains 0.9% to 5.0% in every
   mode. Six harness cells gain more than the 1.5% a rebuild alone can move:
   Gold idle with the picture off and every 30th frame, all three Crystal
   idle cells and Crystal input with the picture off. All 18 long runs give
   the same state and frame hashes as the parent. Peak resident memory is 128
   to 140 kB lower, and the native module shrinks from 984,216 to 913,616
   bytes.

   Only the Linux x86_64 wheel builds with PGO. The other four wheels build
   as the default release build does, and there the gain is less even. The
   harness reads -0.8% to +4.1%, with Gold idle, picture off, the one cell
   slower than its A/A control (-0.2% against -0.1%). `benchmark.rs` loses 4.7% to
   5.4% in Red batch and frame modes and 1.2% to 1.6% in Gold batch and frame
   modes, beyond A/A, and reads -2.0% to +3.4% in the others. These numbers
   come from x86_64, so they stand in for the other targets but do not
   measure them.

   `panic = "abort"` was measured with fat LTO and rejected. Do not retry it.
   On the PGO build it gave +0.0% to +2.7% on the harness, 128 to 268 kB less
   memory and a module 124 kB smaller, but Red batch and render in
   `benchmark.rs` read 1.7% and 1.6% slower, beyond A/A. Speed is not the
   reason it stays out. With unwinding, PyO3 turns a panic in the core into a
   Python exception. With abort, the panic kills the process with no cleanup.
   PokeSim runs adventures for thousands of hours, and its `BaseException`
   handlers (`pokecore/emulator.py` and `runtime/restart.py` in PokeSim) are
   how a core bug becomes a clean stop with a readable error and a restart.
   A percent or two is not worth losing that.

   The raw rounds and hashes are in `data/profiles/2026-11-18-fat-lto/` and,
   for `panic = "abort"`, `data/profiles/2026-11-18-lto-abort/` (`data/` is
   not in the repository).
9. `run_frame` inlined into its one caller. Rejected, measured slower. Once
   the CGB transfer rewrite (#42) made the frame loop smaller, the PGO build
   inlined `Machine::run_frame` into its caller and read 1.0% to 3.8% slower
   than its A/A control in all 18 harness cells, so #42 marks it
   `#[inline(never)]`. With the busy flag in (a slice checks one flag while
   no transfer runs), the attribute was tried out once more, against main at
   5ac0ed6, on the PGO build with 9 rounds interleaved with the parent.
   Without it, 17 of 18 harness cells and 3 of 12 `benchmark.rs` modes read
   slower than A/A. With it, 2 and 2 do. Keep the attribute.

   Percent speed change against main at 5ac0ed6, PGO build. Each entry is
   the best of 9 rounds with the A/A control in brackets, then the median of
   the same rounds with its A/A control.

   | Harness cell | With, best (A/A) | With, median (A/A) | Without, best (A/A) | Without, median (A/A) |
   | --- | ---: | ---: | ---: | ---: |
   | Red idle, off | -0.1% (+0.1%) | +0.2% (-0.8%) | -1.9% (-0.6%), slower | -0.5% (+0.3%) |
   | Red idle, every frame | +0.8% (-0.9%) | +1.2% (+0.2%) | -1.0% (-0.2%), slower | -1.0% (+0.1%) |
   | Red idle, every 30th | -0.7% (-0.3%), slower | +0.1% (-0.8%) | -2.4% (-0.8%), slower | -1.8% (-0.1%) |
   | Red input, off | +0.1% (+0.2%) | -0.8% (+0.1%) | -2.3% (-0.2%), slower | -3.0% (-0.2%) |
   | Red input, every frame | +0.6% (-0.4%) | +1.4% (-0.1%) | -0.8% (+0.7%), slower | -1.1% (+0.3%) |
   | Red input, every 30th | -0.2% (+0.5%) | +0.0% (+0.3%) | -2.7% (-0.5%), slower | -3.5% (-0.8%) |
   | Gold idle, off | +0.3% (-0.5%) | +0.2% (-0.7%) | -3.1% (-0.4%), slower | -3.6% (-0.5%) |
   | Gold idle, every frame | +2.8% (+0.3%) | +2.9% (-0.2%) | +0.1% (+0.2%) | -0.8% (-0.2%) |
   | Gold idle, every 30th | -0.2% (-0.1%), slower | +0.8% (+0.8%) | -3.4% (-0.8%), slower | -3.2% (-0.7%) |
   | Gold input, off | +1.7% (+0.5%) | +0.9% (-0.4%) | -2.0% (+1.2%), slower | -1.9% (+1.0%) |
   | Gold input, every frame | +2.6% (-0.0%) | +2.9% (+0.7%) | -0.2% (+0.0%), slower | +0.3% (+0.1%) |
   | Gold input, every 30th | +1.3% (+0.4%) | +1.8% (+0.9%) | -1.5% (-0.2%), slower | -2.2% (-0.1%) |
   | Crystal idle, off | +1.4% (+0.0%) | +0.9% (+0.5%) | -1.3% (+0.1%), slower | -2.0% (+0.4%) |
   | Crystal idle, every frame | +2.3% (+0.2%) | +2.3% (-0.2%) | -1.2% (+0.1%), slower | -1.2% (-0.2%) |
   | Crystal idle, every 30th | +0.9% (+0.1%) | +1.2% (+0.3%) | -1.8% (+0.2%), slower | -2.3% (-0.3%) |
   | Crystal input, off | +1.0% (+0.6%) | +0.4% (-0.1%) | -2.3% (-0.5%), slower | -2.6% (-0.1%) |
   | Crystal input, every frame | +2.0% (-0.5%) | +2.2% (-0.1%) | -0.3% (+0.2%), slower | +0.1% (+0.6%) |
   | Crystal input, every 30th | +0.4% (-0.6%) | +0.2% (-0.0%) | -1.5% (-0.0%), slower | -2.3% (+0.1%) |

   | `benchmark.rs` | With, best (A/A) | With, median (A/A) | Without, best (A/A) | Without, median (A/A) |
   | --- | ---: | ---: | ---: | ---: |
   | Red batch | +0.8% (-0.0%) | +0.2% (+0.1%) | -0.5% (-0.8%) | +0.4% (-0.5%) |
   | Red frame | -0.7% (-0.2%), slower | -0.7% (-0.6%) | -0.1% (-0.3%) | +0.0% (-0.9%) |
   | Red audio | +2.3% (+0.5%) | +3.2% (+0.8%) | +0.7% (+0.0%) | +1.1% (+0.2%) |
   | Red render | -1.0% (+0.3%), slower | -0.7% (-0.1%) | +2.8% (+1.7%) | +2.1% (+1.2%) |
   | Gold batch | +1.5% (-0.8%) | +1.2% (-0.2%) | -1.0% (+0.1%), slower | +0.0% (+0.2%) |
   | Gold frame | +1.3% (+0.4%) | +1.7% (+0.9%) | -0.4% (-0.1%), slower | +0.0% (+0.2%) |
   | Gold audio | +2.4% (-0.6%) | +3.4% (-0.8%) | +0.1% (-0.1%) | +0.6% (+0.2%) |
   | Gold render | +2.2% (-1.4%) | +3.5% (+0.2%) | +1.1% (-0.1%) | +1.0% (+0.4%) |
   | Crystal batch | +1.1% (-0.3%) | +1.4% (-0.0%) | +1.0% (+0.3%) | +0.4% (+0.1%) |
   | Crystal frame | +1.8% (+0.7%) | +1.7% (+0.4%) | -0.6% (+0.5%), slower | -0.7% (-0.1%) |
   | Crystal audio | +3.6% (-0.4%) | +2.2% (+0.2%) | -0.4% (-1.4%) | +0.6% (-0.4%) |
   | Crystal render | +1.7% (-1.3%) | +2.8% (-0.2%) | -0.4% (-0.6%) | +0.7% (-0.9%) |

   With the attribute, the 4 slower cells read 0.2% to 1.0% slower at best,
   and their medians (-0.7% to +0.8%) sit within the A/A medians seen in
   other cells, which reach -0.8%. `benchmark.rs` outputs are the same in
   every mode. Peak resident memory with the attribute is unchanged except
   Red idle, every 30th frame, one 4 kB page more (6,468 to 6,472 kB).
   Without it every Red cell reads one or two pages more, up to 6,476 kB.
   The raw rounds are in `data/profiles/2026-11-20-hdma-busy/`, which is not
   in the repository.
10. The countdown that waits for an OAM transfer, `dec a` and `jr nz` back to
    it in high RAM. Built. The CPU can reach only high RAM during an OAM
    transfer, so this wait is standard on the Game Boy. `skip_countdown` takes
    at once the turns that end inside the slice and jump. A turn is 16 cycles
    and changes only A, F and the cycle count, and interrupts and devices act
    only between slices, so nothing can see the turns it skips. The last turn
    runs one instruction at a time, and so does a turn the slice cuts. The
    code matches two instructions in three bytes, not a game or an address.
    It reads the loop's bytes on every call, so a breakpoint on any of them
    turns it off, and it is off under single step. A breakpoint elsewhere
    leaves it on, since no skipped instruction can reach one.

    Of 4,629 public test ROM files, 22 run the loop within 600 frames. In
    `strikethrough.gb` it takes 1.6% of all cycles, and in the others at most
    0.03%. The default release build runs `strikethrough.gb`
    3.9% faster at best and 5.0% at the median of 15 rounds (A/A -0.4% and
    +0.1%).

    Percent speed change against main at 3da3048, PGO build, best then median
    of 11 rounds. `Rebuild` is main built again from a newly recorded profile.

    | Harness cell | Picture off | A/A | Rebuild | Every frame | A/A | Rebuild |
    | --- | ---: | ---: | ---: | ---: | ---: | ---: |
    | Red idle | +2.7, +3.6 | +0.2, -0.9 | -1.0, 0.0 | +1.3, +1.3 | -0.6, 0.0 | -0.3, +0.8 |
    | Red input | +4.4, +4.0 | -0.9, -0.1 | -0.7, -0.5 | +2.1, +1.7 | +0.1, +0.6 | +0.4, +0.4 |
    | Yellow idle | +3.6, +3.6 | -0.1, -0.1 | +0.6, +0.3 | +1.8, +1.8 | -0.4, -0.1 | -0.6, -0.2 |
    | Yellow input | +2.5, +3.2 | -0.1, +0.1 | +0.2, 0.0 | +1.9, +2.2 | -0.4, +0.5 | +0.3, +0.3 |
    | Gold idle | +1.5, +0.9 | -0.2, -0.9 | -0.1, -0.7 | +2.7, +3.1 | -0.2, +0.1 | -0.5, +0.1 |
    | Gold input | +1.8, +2.0 | -0.5, -0.4 | -0.5, 0.0 | +2.3, +1.7 | +0.7, -0.4 | +0.7, -0.6 |
    | Silver idle | +0.8, -0.5 | 0.0, +0.2 | -0.2, -0.5 | +0.3, +0.4 | -0.5, -0.5 | -0.4, -0.2 |
    | Silver input | +2.7, +3.0 | -0.6, 0.0 | -0.5, -0.5 | +2.6, +2.6 | +0.2, -0.2 | -0.3, +0.3 |
    | Crystal idle | +3.1, +1.9 | +0.9, -0.5 | -0.7, -0.1 | +1.5, +2.0 | +0.3, -0.1 | -0.8, -0.2 |
    | Crystal input | +1.7, +3.4 | -0.2, +0.3 | -0.4, +0.1 | +1.0, +1.4 | -1.7, -0.2 | -0.3, +0.6 |

    The Silver idle save sits where the game seldom starts an OAM transfer, so
    it gains nothing. Instruction counts rise in no cell. They fall 0.85% to
    3.66% in Red, Yellow, Gold and Crystal, and by 0.01% or less in Silver.

    The lockstep tests run a ROM that takes interrupts on every turn of the
    loop, at both speeds, and stop at breakpoints on and around it. On five
    commercial saves, 2,000 frames each with and without input, with the
    picture on every, every 7th and no frame, and with a breakpoint on the
    loop, on the VBlank vector and none, the registers, cycle counts,
    interrupt logs, save states, sound and pictures match plain fetching
    after each frame.
11. Late sound: while no samples are asked for, the channels lag behind and
    run only when something can see them. Declined after a prototype. The bar
    was 0.4 s of thread CPU a game hour on each of three games.

    The scheduler reads four values from the sound clock: the clock itself,
    the next 512 Hz step, the next sample and the cycles to the next event.
    The prototype kept all four as they are, so slice lengths did not move.
    It had two parts:
    - Lag: the channel timers run up only at a register write, a wave RAM or
      PCM read, a sweep that changes the period, and a save.
    - Closed form: the next sample target moves in one step where main adds
      once a sample. Inside one power of two each addition adds the same
      amount, ties included from the second addition on, and the plain loop
      runs across the border. It matched the loop bit for bit in a test over
      every allowed sample rate and all sizes up to 2^53.

    Real PokeSim play, one game hour a run, seconds in the emulator, main at
    f15a0320, each build with its own newly recorded profile, two alternating
    rounds:

    | Game | Main | Both, saved | Closed form alone | Lag alone |
    | --- | ---: | ---: | ---: | ---: |
    | Red | 6.07, 6.17 | 0.20, 0.25 | 0.15, 0.26 | 0.10, 0.25 |
    | Gold | 7.91, 7.95 | 0.16, 0.12 | 0.17, 0.19 | 0.16, 0.18 |
    | Crystal | 8.02, 8.05 | 0.13, 0.18 | 0.24, 0.05 | 0.13, 0.06 |

    The best single pair saved 0.26 s, so more rounds would not have reached
    the bar. The parts do not add up: both together save about as much as
    either alone. Save states, apart from the host time in the cartridge
    clock, and the decisions and frame counts were the same as main in every
    run. The benchmark ROMs and play with samples on were not timed, since
    the bar was already missed.

    An earlier round with main's profile on the changed code read up to
    0.43 s slower. The profile no longer matched `run_frame` and five other
    hot functions, so that round says nothing about the change. A prototype
    needs its own recorded profile before it is timed.
12. Skipping loops whose turns change nothing. Declined after a count, with
    nothing built. A turn runs from one arrival at the target of a jump back
    of under 128 bytes to the next. It is still when it writes nothing, does
    not halt and leaves every register and IME as it was. It could be skipped
    when it follows another still turn of the same loop in the same slice.
    The rule looks at no address, title or byte pattern.

    Real PokeSim play, frames 14,400 to 230,400, on main at f15a0320 with a
    counter added, share of all instructions that could be skipped:

    | What the loop reads | Red | Gold | Crystal |
    | --- | ---: | ---: | ---: |
    | RAM or ROM only | 9.3% | 7.1% | 8.6% |
    | LY or STAT | 3.5% | 1.3% | 0.7% |

    The ceiling is an estimate, not a timed build: the time a sampling
    profile found in the main polling loops, times the share of their turns
    that could be skipped. In seconds a game hour, at no cost for finding
    and skipping:

    | | Red | Gold | Crystal |
    | --- | ---: | ---: | ---: |
    | RAM or ROM loops | 0.17 | 0.25 | 0.34 |
    | LY loops | 0.19 | 0.07 | 0.03 |
    | Both | 0.36 | 0.32 | 0.37 |

    That is under the bar of 0.4 s on all three. The real gain would be
    lower, since Gold and Crystal would skip only about 21 instructions at a
    time in the RAM or ROM loops, over 3 million times an hour.

    Of 4,625 public test ROM files, run for 600 frames on each model, 51
    could skip over 1% of their instructions in RAM or ROM loops and 192 in
    LY or STAT loops. In all 51 the loop itself runs from RAM. No public ROM
    covers a RAM poll from ROM code, the main case in these games, so a
    proof would have needed test ROMs of our own.

## Open items

1. The default build after #42. The Linux x86_64 wheel is the only release
   file built with the profile. The other four wheels and any install from
   the sdist build as the default release build does (item 8). Against main
   at 5ac0ed6, #42 at 7df8f59 reads slower than A/A in this build in 19 of
   30 cells, best of 5 rounds interleaved with the parent:
   - Harness: 16 of 18 cells, by 1.0% to 4.2%, with medians of -0.7% to
     -4.5%. Red is among them (-1.0% to -4.0% in 5 of 6 cells), and Red
     never runs a CGB transfer.
   - `benchmark.rs`: Red audio -1.2%, Crystal frame -3.1% and Crystal audio
     -0.7%.

   Without `#[inline(never)]` on `run_frame` (item 9) the same build reads
   slower in 17 of 18 harness cells. On the PGO build the same commit is
   within A/A or faster in 26 of 30 cells. Since Red runs none of the transfer
   code, this is a code layout or inlining effect, not the transfer itself.

   Settled for 0.2.0 by `tools/icount.py`, which counts the work and not the
   time. In the default build #42 retires 0.92% to 5.70% fewer instructions
   than 5ac0ed6 in each of the 12 `benchmark.rs` cells, 3.17% fewer over
   all of them, with the same outputs. So the slower wall time is code
   placement, and no change to the code is made for it.

   | Game | Batch | Frame | Audio | Render |
   | --- | ---: | ---: | ---: | ---: |
   | Red | -5.70% | -5.70% | -1.15% | -0.92% |
   | Gold | -4.93% | -4.92% | -2.28% | -2.18% |
   | Crystal | -2.68% | -2.68% | -1.41% | -1.17% |

## Measured gains

Harness frames per second on the PGO build as released, each change against
the main it merged into, best of 9 rounds of 43,200 frames. Each round ran
the parent, the change and the parent again, so every cell has an A/A
control. The A/A spread was within 1.5% in every cell. As a control for build
noise, the unchanged cache build, rebuilt from a newly recorded profile, read
-0.9% to +1.5% in these cells and down to -2.7% in `benchmark.rs`. A gain
under about 1.5% cannot be told apart from a rebuild.

Instruction counts do not have that floor. `tools/icount.py` counts the work
of each `benchmark.rs` cell under Cachegrind, exact to a few hundred
instructions, and fails a change that adds more than 1% to any cell
([Benchmarks](benchmarks.md#instruction-counts)). From 0.2.0 on, a change to
the core gives those counts next to its wall time.

| Change | Picture | Red idle | Red input | Gold idle | Gold input | Crystal idle | Crystal input |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| A, the cache (#30) | off | +9.9% | +7.0% | +3.1% | +6.1% | +6.8% | +7.0% |
| | every frame | +7.8% | +5.1% | +3.4% | +4.8% | +4.2% | +5.0% |
| B1 (#29) | off | -0.4% | +0.3% | +0.2% | +0.1% | +0.4% | -0.2% |
| | every frame | +6.4% | +8.2% | +9.7% | +8.9% | +7.0% | +8.5% |
| B2 (#32) | off | 0.0% | +0.5% | +2.2% | +0.1% | +0.5% | -1.1% |
| | every frame | +2.6% | +3.5% | +4.3% | +4.2% | +3.1% | +4.0% |
| Item 2 (#33) | off | +34.9% | +28.5% | +18.1% | +15.1% | +21.8% | +15.5% |
| | every frame | -0.9% | -0.9% | -0.8% | +0.2% | +0.5% | -0.9% |
| All four, end to end | off | +46.6% | +36.4% | +27.1% | +22.2% | +29.8% | +22.4% |
| | every frame | +16.9% | +17.7% | +16.5% | +17.9% | +15.1% | +17.7% |
| B5 (#39) | off | +1.3% | -0.1% | +1.0% | +1.4% | +1.2% | +0.8% |
| | every frame | +3.3% | +3.5% | +5.1% | +3.6% | +4.0% | +2.6% |
| Fat LTO (#43) | off | +0.3% | +1.4% | +1.7% | +0.9% | +2.6% | +1.9% |
| | every frame | 0.0% | +0.7% | +0.7% | +1.4% | +2.9% | +0.6% |

B5 and fat LTO came after the end-to-end run and are not in its rows. None
of B5's code runs with the picture off, so its picture-off row is code
placement. Its A/A spread was within 0.7% in every cell, and fat LTO's within
1.2% (see [Other candidates](#other-candidates), item 8).

The end-to-end rows run main before the cache (af89e51) and main after item
2 (48cbb91) in the same rounds, so they are measured, not multiplied from the
rows above. Multiplying the four rows comes within 2.4 points of them in
every cell. With the picture drawn every 30th frame, end to end read +20.7%
to +44.8%. The full set, with raw rounds and hashes, is in
`data/profiles/2026-11-18-end-to-end/e2e.txt` (`data/` is not in the
repository).

B2's Crystal input reading with the picture off was rechecked and read +0.4%.
Peak resident memory on the PGO build rose with the cache, from 6,472 to
about 6,600 kB for Red and from 7,040 to 7,168 kB for Gold and Crystal, and
did not change with B1, B2 or item 2. B5 adds at most one 4 kB page in Red.
All 18 cells give the same state and frame hashes before and after each
change in the default build, after B1, B2, item 2 and B5 in the PGO build,
and end to end in the PGO build.

## Accuracy fixes

Each accuracy fix merged since 0.1.9, with the test ROMs it turns from fail
to pass and its speed. Tests are the totals from `tools/conformance.py`
over every suite, before and after the fix. Speed is harness frames per
second on the PGO build as released, over 9 rounds of 43,200 frames,
against 0.1.9 and against the main it merged into. Each speed column gives
the range over the 18 cells of the best round, then of the median round.
Each round ran both builds and the first again, and the A/A column is the
largest change between those two runs of one build, best then median. A
change smaller than that is noise.

| Fix | PR | DMG tests | CGB tests | Against 0.1.9 | Against its parent | A/A spread |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Timer on the system counter | #53 | 78 to 86 of 145 | 88 to 96 of 200 | +3.4% to +9.6%, median +2.8% to +10.0% | +0.2% to +3.7%, median -0.2% to +3.8% | 2.3%, median 1.4% |
| EI delay and the halt bug | #54 | 86 to 92 of 145 | 96 to 102 of 200 | +3.6% to +10.6%, median +3.7% to +11.2% | -1.2% to +2.0%, median -0.5% to +2.4% | 0.9%, median 1.2% |
| Interrupt dispatch and the IE push | #55 | 92 to 93 of 145 | 102 to 103 of 200 | +4.6% to +10.3%, median +4.9% to +10.0% | -1.0% to +1.1%, median -1.3% to +1.4% | 1.2%, median 1.9% |
| One STAT line | #56 | 93 to 96 of 145 | 103 to 105 of 200 | +2.6% to +9.6%, median +3.0% to +9.1% | -2.9% to +0.5%, median -2.4% to +0.8% | 0.9%, median 1.2% |
| Mode 3 and fine scroll | #58 | 96 to 99 of 145 | 105 to 107 of 200 | +4.0% to +10.1%, median +2.7% to +10.0% | -0.1% to +1.7%, median -0.6% to +2.9% | 1.5%, median 1.7% |

Cells past their A/A against the parent, from the `examples/benchmark.rs`
rounds that run beside the harness:

- #53, Red audio, about 1% slower than its parent in three runs, best then
  median: -1.1% and -0.3% at d4f3759, -0.9% and -1.4% in a 15-round
  re-check, -1.4% and -0.9% at 5d5fd46 (A/A 0.4% and 0.2%). The cause is
  unknown. The cell is measured again after the last fix of this group,
  and the loss is bisected only if it is still past its A/A then. After
  #58, against #52 in 15 rounds, best then median: -2.2% and -0.4% (A/A
  1.5% and 0.5%), past its A/A by best and within it by median. In the
  same rounds Red batch, frame and render read -1.2% to -2.4% best and
  -1.4% to -1.8% median, so after the five fixes Red as a whole reads
  slower in `benchmark.rs`, and audio no longer stands out. A bisect of
  the audio cell alone would not find that, so it is not bisected.
- #54, three cells more than 1% slower than its parent by median in a
  15-round run at load 1 to 3, best then median: Gold audio -2.5% and
  -2.3% (A/A 0.9% and 0.3%), Crystal batch -1.6% and -1.4% (A/A 0.6% and
  0.5%), Red audio -2.1% and -1.2% (A/A 0.7% and 0.4%). Gold audio was
  -2.5% and -1.2% in an earlier run at load 6 too. The other nine cells
  are within 1% by median. Moving the EI and HALT bodies out of the opcode
  match made 10 of the 12 cells slower again, so that was dropped.
- #55, Gold batch and Gold frame about 1% slower than its parent by
  median, best then median: -0.1% and -1.1% (A/A 0.6% and 0.4%), -0.6%
  and -1.0% (A/A 0.2% and 0.1%). The change runs only when an interrupt
  is taken, and all 18 harness cells give the same state and frame hashes
  as the parent over 216,000 frames. Gold audio was 2.6% and 1.4% faster
  in the same rounds.
- #56, 17 of the 18 harness cells slower than its parent past their A/A,
  by up to 1.9% in Red, 2.4% in Gold and 2.9% in Crystal, and Gold render
  in `benchmark.rs` -1.3% and -3.1%, best then median (A/A 0.1% and 0.9%).
  All 18 cells give the same state and frame hashes as the parent over
  216,000 frames. The added work is at most about 0.7% of a Red frame: the
  halted check's fast path on 71 slices a frame and 3 to 5 operations per
  mode step. The rest is code placement, since the new profile lays out
  `opcodes::execute`, which the fix does not change, anew. A first version
  that worked out the line in full on every mode step read up to 2.5%
  slower in Red by median. The cost is taken for the five tests.
- #58, 9 of the 12 `benchmark.rs` cells slower than its parent past their
  A/A, best then median, by up to 2.5% and 2.3% in Gold batch (A/A 0.4%
  and 1.1%), 2.3% and 2.0% in Crystal batch (A/A 0.8% and 0.8%) and 2.8%
  and 2.4% in Crystal render (A/A 0.3% and 0.1%). All 18 harness cells
  are within their A/A or faster, by up to 1.7% best and 2.9% median, on
  the same three games. A STAT or LY read makes a few comparisons more,
  and an SCX write resets the LCD deadline, so code placement from the
  new profile is the likely cause, as in #56. The 9 idle harness cells
  give the same state and frame hashes as the parent over 216,000
  frames, and the 9 input cells do not.

#60 takes back the work #58 added, with the same output.
`Lcd::next_flag_change` stepped through each mode change up to the next one
that sets a flag, and #58's SCX write reset sent games that scroll in VBlank
through it once more a frame. It now works the answer out in closed form,
since past the current line every visible line has its mode changes at the
same offsets from its start. An SCX write resets the deadline only when it
changes `SCX & 7` with the LCD on outside VBlank. Resetting only while the
current line's mode 3 is still to end would not be enough, since the
prediction can reach later lines, whose mode 3 moves with SCX too. A cached
mode 3 length would save nothing, since it is 172 plus `SCX & 7`. Counted
over the four modes of the Red `benchmark.rs` scene, the function ran 94.0
million blocks at #58 and 73.1 million at #56 and #52, and runs 6.6 million,
in 967,788 calls against 1,002,948 at #58 and 965,675 at #56. All pyboy-core
work falls 2.71% against #58, 2.07% against #56 and 3.20% against #52, so
the 0.66% that #58 added came back, and the older cost of the walk with it.

Timed with each build's profile recorded by the tools of #59, by median over
100 rounds on Red and 50 on Gold and Crystal, against #58 and then against
#52, with A/A at most 0.3% on Red and 0.5% on Gold and Crystal:

| Game | Batch | Frame | Audio | Render |
| --- | ---: | ---: | ---: | ---: |
| Red | +3.3%, +1.4% | +3.3%, +1.7% | +0.1%, -0.7% | -0.2%, -1.5% |
| Gold | +2.5%, +1.3% | +1.8%, +0.4% | -0.1%, +0.1% | -0.5%, +0.4% |
| Crystal | +1.4%, +0.4% | +1.7%, +1.3% | +0.7%, +1.1% | +0.7%, +0.8% |

Red audio and render stay slower than #52, as they were at #58, and this
change leaves them where #58 had them. All 18 harness cells give the same
state and frame hashes as #58 over 216,000 frames, and each of the 440
conformance results is the same.

`tools/icount.py` shows that loss is not work. In the default build main
counts 0.32% more instructions than #52 in Red audio and 0.41% more in
render, and 3.29% fewer in batch and frame, where #60's closed form applies.
The rise comes from two fixes, each counted against its parent:

- #53, +0.15% and +0.19%: the timer's interrupt check at each slice end in
  `run_frame`, about 3 instructions a slice over about 480 slices a frame.
- #54, +0.26% and +0.33%: the slice end store and the EI and halt bug test
  at each slice start in `Cpu::tick`, about 4.5 instructions a slice.

#55 and #56 take back about 0.17 points. Each part is a store or a test the
fix needs once a slice, and no cheaper form with the same output was found.
On the PGO build, each with its profile recorded by the tools of
#59, main counts fewer instructions than #52 in every Red mode: -0.56% in
audio, -0.50% in render and -4.41% in batch. D1 misses fall 6.5% in audio
and render and mispredicts 1.5% to 1.8%. Simulated I1 misses rise, from 9
to 25 a frame in render and from 15 to 16 in audio, against 679,000 and
899,000 instructions a frame. Both builds give the same outputs. Cachegrind
models neither the micro-op cache nor branch target alignment, so the 0.7%
to 1.5% in wall time is code placement, and no change to the code is made
for it.
