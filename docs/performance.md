# Making it fast on the board

The ESP32-S3 runs your drawing code about 150 times slower per step than a
desktop, and it is slow in different places. A 64-bit divide that costs the
desktop a cycle costs the board a ROM call. A 3 KB array copy the desktop never
notices misses a 32 KB instruction cache. So the first rule comes before any
trick:

**Measure on the board, not the host.** A change that took 6% off a frame on
the desktop took exactly nothing off it on the board. Host timings rank the
work differently, and they will send you after the wrong thing.

Everything below was measured on this board (ESP32-S3R8, 16 MB flash, 8 MB
PSRAM), on a 3D renderer that streams its buffers out of PSRAM every frame and
sends each frame to the panel from the second core. Your gains will differ;
the direction should not.

- [Settings that cost nothing](#settings-that-cost-nothing)
- [The 64-bit divide](#the-64-bit-divide)
- [Fills and copies](#fills-and-copies)
- [Rendering tricks that paid](#rendering-tricks-that-paid)
- [Tricks that did not](#tricks-that-did-not)
- [Measuring on the device](#measuring-on-the-device)
- [Device speed in the emulator](#device-speed-in-the-emulator)
- [Flash mode: keep the bootloader DIO](#flash-mode-keep-the-bootloader-dio)

## Settings that cost nothing

### PSRAM at 80 MHz, not 40

`esp_alloc::psram_allocator!(p.PSRAM, esp_hal::psram)` with no config uses
`PsramConfig::default()`, and its `ram_frequency` is `SpiRamFreq::Freq40m`.
Asking for 80 MHz gave **+1 to +3 fps** on the PSRAM-heavy renderer:

```rust
use esp_hal::psram::{PsramConfig, SpiRamFreq};

esp_alloc::heap_allocator!(size: 72 * 1024);
esp_alloc::psram_allocator!(
    p.PSRAM,
    esp_hal::psram,
    PsramConfig {
        ram_frequency: SpiRamFreq::Freq80m,
        ..Default::default()
    }
);
```

The internal heap goes first, so small allocations land in SRAM while it has
room. [`board/psram.rs`](../board/psram.rs) has the whole thing, with notes on
what belongs in which memory. 120 MHz exists; Espressif's own flash and PSRAM
guide advises against it, and we did not try it.

### 64-byte data cache lines

```toml
# .cargo/config.toml
[env]
ESP_HAL_CONFIG_DATA_CACHE_LINE_SIZE = "64B"
```

esp-hal's default is 32 bytes. 64 was a small gain at every place we measured
and never a loss, for code that walks PSRAM a row at a time. The cache sizes
are already as big as they go on the S3 (32 KB instruction, 64 KB data), so
there is nothing to raise there.

### `opt-level = "s"` for hot render code

```toml
# Cargo.toml
[profile.release]
opt-level = "s"
lto = "fat"
codegen-units = 1
```

`"s"` beat `opt-level = 2` on the hot render path. Code runs from flash through
the 32 KB instruction cache, and smaller code misses it less; the unrolling and
inlining that win on a desktop lose here. It is not free: at `"s"`,
`core::array::from_fn`, `[T; N]::map` and small array copies stay real calls
in hot loops. Write those loops plainly (see *read data straight*, below)
rather than reaching for a higher opt-level, and if you try one, try it on the
board.

## The 64-bit divide

| | on the S3 |
|---|---|
| 32-bit divide | one instruction (`quou` / `quos`) |
| 64-bit divide | a call into the ROM (`__udivdi3` / `__divdi3`), **about 0.74 us** |
| 64-bit multiply | three instructions in line: cheap |

0.74 us is roughly 180 cycles at 240 MHz. A frame that does a few thousand
64-bit divides spends milliseconds in the ROM. The fix keeps the 64-bit type
and its range, and takes the 32-bit path whenever this particular pair fits:

```rust
#[inline]
pub fn div_u64(n: u64, d: u64) -> u64 {
    if (n | d) >> 32 == 0 {
        u64::from(n as u32 / d as u32)
    } else {
        n / d
    }
}

/// `n.div_euclid(d)` for d > 0, in 32 bits when both fit.
#[inline]
pub fn div_euclid_i64(n: i64, d: i64) -> i64 {
    if i32::try_from(n).is_ok() && i32::try_from(d).is_ok() {
        i64::from((n as i32).div_euclid(d as i32))
    } else {
        n.div_euclid(d)
    }
}
```

The answer is the same by construction. Land it with an equality test anyway;
that test is what makes the change safe:

```rust
#[test]
fn an_unsigned_divide_in_32_bits_is_the_divide_in_64() {
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    for _ in 0..2_000_000 {
        let n = rng(&mut s) >> (rng(&mut s) % 64);
        let d = (rng(&mut s) >> (rng(&mut s) % 64)).max(1);
        assert_eq!(div_u64(n, d), n / d, "{n} / {d}");
    }
    for &n in &[0, 1, u32::MAX as u64, 1 << 32, u64::MAX] { /* and the edges */ }
}
```

The full version, counting how often each path is taken, is
[`roundpanel/examples/common/narrow.rs`](../roundpanel/examples/common/narrow.rs),
tested in [`roundpanel/tests/narrow.rs`](../roundpanel/tests/narrow.rs). Count
the wide divides a frame still takes: a site that narrows its common case but
not its far one still shows in the image's call sites, and only a count tells
you it has stopped mattering.

Before narrowing everything, find the ceiling. On the PC profile (below), the
samples that land outside your own code are the ROM: the wide divides,
`memcpy`, `memset` together. On our renderer that was 7 to 13% of a frame, so
removing all of them was worth a tenth of a frame at most. Narrow the hot
ones; leave the once-a-frame ones alone.

## Fills and copies

`slice.fill` is a scalar loop on this chip, about **8 cycles a 32-bit word**.
The S3's processor instruction extensions (PIE) load and store 16 bytes an
instruction, `ee.vld.128.ip` and `ee.vst.128.ip`, advancing the pointer as
they go. On the board a PIE loop filled a 10.6 KB buffer **5.3 times faster**
than `fill`, and copied it **about 20% faster** than `copy_from_slice`, both in
cache.

```rust
#[repr(C, align(16))]
#[derive(Copy, Clone)]
pub struct Block(pub [u32; 4]);

pub fn fill_blocks(dst: &mut [Block], word: u32) {
    if dst.is_empty() {
        return;
    }
    let pattern = Block([word; 4]);
    unsafe {
        core::arch::asm!(
            "ee.vld.128.ip q0, {src}, 0",
            "2:",
            "ee.vst.128.ip q0, {dst}, 16",
            "addi {n}, {n}, -1",
            "bnez {n}, 2b",
            src = inout(reg) &pattern as *const Block => _,
            dst = inout(reg) dst.as_mut_ptr() => _,
            n = inout(reg) dst.len() => _,
            options(nostack),
        );
    }
}
```

[`board/pie.rs`](../board/pie.rs) has the copy too and the rules that go with
it. The ones that bite: both buffers 16-byte aligned (the instructions ignore
the low address bits rather than fault, so a misaligned buffer quietly gets the
wrong bytes), and task code only, because the runtime switches the
coprocessors off inside interrupt handlers and does not save the Q registers.

## Rendering tricks that paid

These are all picture-identical: each one landed with a test that drew the old
way and the new way and compared every pixel.

**Keep last frame's pixels while the camera is still.** If a pixel is a
function of the view, and the view has not changed, the pixel has not changed.
Keep the expensive layer, key it on everything it reads, and on a still frame
put back only the rectangles the moving things cover. On the renderer this
took standing frames from 18 to 25 fps at one place and 19 to 26 at another.
The [`still-camera`](#the-examples) example is the pattern.

**Skip work that cannot matter.** Two kinds paid:

- *Dry-cell skip.* A ground cell with no water within reach answers "land"
  everywhere, so it never needs the per-pixel water search. Decide once per
  cell, not once per pixel.
- *Occlusion.* Do not shade a floor pixel a building will cover, or a sprite
  texel that is transparent or already behind something nearer.

On this panel there is a third, free one: **the corners.** The buffer is
square and the glass is the inscribed circle, so a fifth of the pixels
(1 - pi/4) can never be seen. Solve the glass's span once a row and loop over
that.

**Carry per-row state along the scanline.** A perspective floor's row is all
one depth, so the depth, the step across the ground and the haze are row
constants. Work them out once a row, then add the step once a pixel. Define
the picture as *row start + x \* row step*, which is exactly what the additions
produce in integers, and the per-row renderer is not an approximation; it is
the same picture. The [`scanline`](#the-examples) example does this. The same
idea at a bigger scale: per-object setup (a building's faces, its fit) once a
frame, not once for every band of rows it touches.

**Read data straight instead of copying arrays.** Reading twelve words with
`array::from_fn` and then widening them with `[i16; 12]::map` cost the sky about 17%
of a frame on the board, at `"s"`, where neither is inlined. Reading the words
straight into locals took the hot closure from 1,845 instructions with three
`memcpy` calls to 1,210 with none.

## Tricks that did not

Worth knowing before you spend a day on one:

- **A host-only win.** Computing the sky a column at a time took 6% off the
  frame on the desktop and nothing off it on the board.
- **Sharing rows with a busy core.** Core 1 was already sending the last frame;
  rows offered to it were rows it took from the send. One screen got slower.
  (See [two-cores.md](two-cores.md).)
- **Taller row bands for one object pass.** Doubling the band height to cut
  per-band setup unbalanced the two cores and lost 3 fps.
- **Hot code in IRAM.** The hot floor functions were 15.4 KB; IRAM comes out
  of the same SRAM as the stack, and moving them cut the stack from 77 KB to
  62 KB, which the deepest call paths could not spare.
- **Clipping shadows to the glass early**, and testing transparency before the
  nearest-thing test: no change.

## Measuring on the device

The method that made the numbers above trustworthy:

1. **Print a heartbeat.** Once a second the firmware prints its frame rate and
   what the frames did. For device speed (below) that is one line:

   ```text
   rp-cost: frames 25 ms 1031.50 | px 3325000 rows 10300 div64 0 div32 19575
   ```

   [`board/heartbeat.rs`](../board/heartbeat.rs) prints it.

2. **Drive the board with a pinned script.** Same build, same seed, same
   place, same camera yaw, every run. Wait for anything slow to settle before
   measuring: our first scripts measured one place *before* the WiFi join had
   finished and silently measured the start position instead. Echo a
   `mark NAME` line into the log at each place so a log can be cut by place.

3. **Profile on the board.** The S3's assist-debug block records core 0's
   program counter, and core 1 can read it without stopping core 0.
   [`board/pcprof.rs`](../board/pcprof.rs) samples it into buckets whenever
   core 1 would otherwise wait and prints the fullest; [`board/pc-prof.py`](../board/pc-prof.py)
   names them:

   ```sh
   board/pc-prof.py board.log target/xtensa-esp32s3-none-elf/release/myfw \
       --mark square --addr2line xtensa-esp32s3-elf-addr2line
   ```

   For instruction counts of one function, `xtensa-esp32s3-elf-objdump -d` on
   the image and count the `mull`, `quou` and `call` lines: a hot function
   calling `__udivdi3` or `memcpy` is a lead.

4. **Prove the picture did not change.** Hash the frame at fixed views (a
   golden hash), or compare the old and new renderer pixel for pixel, as
   `roundpanel/tests/scanline.rs` and `still_camera.rs` do. A speed-up that
   changes the picture is a different decision, and it should be made on
   purpose.

5. **Land one change at a time**, with its before and after on the board.

## Device speed in the emulator

The board is the final word, but you cannot flash it for every idea. Device
speed gets you most of the way on the desktop: your app counts its work, a
calibration fitted to the board prices the counts, and the emulator runs your
app only as often as the board would.

**Count.** Give the app a `Tally` with your own counter names and hand it to
the harness:

```rust
use roundpanel::cost::Tally;

const COUNTERS: &[&str] = &["px", "rows", "div64"];

impl App for MyApp {
    fn draw(&mut self, f: &mut Frame, ctx: &Ctx) {
        let work = self.renderer.draw(f);
        self.tally.add(0, work.px);
        self.tally.add(1, work.rows);
        self.tally.add(2, work.wide_divides);
    }

    fn tally(&mut self) -> Option<&mut Tally> {
        Some(&mut self.tally)
    }
}
```

Count in the code the firmware shares, a row or a span at a time, so the same
counts come out of the board's heartbeat.

**Calibrate.** A calibration is a small text file:

```text
fixed_ms 3.0        # every frame, whatever it counted
core1_ms 19.8       # the other core's share: a frame is never shorter
cost px 0.00030     # ms one count costs
cost div64 0.00074
```

Board milliseconds a frame are `fixed_ms` plus each count times its cost, and
never less than `core1_ms` (here, the encode and the send on core 1). Fit one
from board logs with any roundpanel app:

```sh
cargo run --release --example myapp -- --calibrate my-cost.txt board.log --core1-ms 19.8
```

It fits the costs by least squares, none allowed below zero, and prints the
mean error a frame. Log several places with different mixes of work, or the
fit cannot tell the counters apart.

**Run.**

```sh
cargo run --release --example myapp -- --device-speed my-cost.txt
```

The window now draws a frame only when the board would have finished the last
one, shows the estimated board fps in the status strip, and prints a heartbeat
in the board's own format. With `--shot`, it prints the estimate for the frames
it rendered. For CI, `roundpanel::cost::estimate` runs headless and returns the
estimate, so a test can fail when a change costs the board frames:

```rust
let (est, _panel) = estimate(&mut app, 0, 4, 60, &cal, PixelFormat::Rgb888)?;
assert!(est.fps() >= 20.0, "estimated {:.1} fps", est.fps());
```

What it cannot see: a change that makes a counted unit *cheaper* (narrowing a
divide you count as `px`, say) does not move a count, so the estimate does not
move. Re-fit after such a change, or count the thing you changed. The model is
also linear and the board is not; ours read walking frames several fps high at
some places. Use it to compare two versions of your code and to catch a change
that suddenly does far more work, then confirm on the board.

### The examples

```sh
cargo run --release --example scanline     -- --device-speed roundpanel/examples/data/scanline-cost.txt
cargo run --release --example still-camera -- --device-speed roundpanel/examples/data/still-camera-cost.txt
```

<p align="center">
  <img src="scanline.png" width="330" alt="The scanline example: a checkerboard floor in perspective under a blue sky, with a panel reading BY ROW, 133K PX, 0 WIDE 783 NARROW" />
  <img src="still-camera.png" width="330" alt="The still-camera example: a blue and amber noise backdrop with a small dial in the middle, and under it KEPT 19600 PX" />
</p>

- **`scanline`**: a perspective floor drawn a row at a time, divides narrowed,
  only the glass visited. BOOT swaps to the per-pixel renderer it replaced
  (same picture: 133K pixels and 783 32-bit divides a frame, against 170K
  pixels and three 64-bit divides on every floor pixel). With the shipped calibration:
  22.8 fps by row, 3.4 by pixel.
- **`still-camera`**: an expensive backdrop kept while the camera holds, only
  the moving dial's box put back each frame. BOOT turns keeping off.

The shipped calibrations are illustrative so the examples run out of the box.
The 0.74 us divide, the 2.7 ms encode and the 17.1 ms send (computed from the
driver's transfers) are real; the per-pixel costs are guesses of the right
order. Fit your own.

## Flash mode: keep the bootloader DIO

`espflash flash --flash-mode qio` does not just set the app's flash mode. It
also patches the second-stage bootloader's header, and the ROM cannot load a
QIO bootloader: the board boot-loops. Flash with the default DIO. If you want
QIO code fetch, it has to come from an ESP-IDF style bootloader that switches
after it is loaded, or from the app switching the flash mode itself after boot.
