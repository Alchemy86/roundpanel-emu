<p align="center">
  <img src="brand/roundpanel-emu-logo.svg" width="760" alt="roundpanel-emu - the wordmark with a round display module standing where the O would be, over a ruler of ticks four apart, and the tagline: a 412 x 412 round display, on your desktop" />
</p>

---

A desktop emulator for the **ESP32-S3 Development Board With 1.46 Round Display
412 x 412** — Waveshare's ESP32-S3-Touch-LCD-1.46B. Write your application in
Rust, run it in a window the size and shape of the real round display, and every
frame goes out over an emulated QSPI bus to a software model of the board's
SPD2010 display controller before you see it. You do not need the hardware to
start, and when you do have it, the driver half of this repo is the same code
that would run on the ESP32-S3.

The board: [ESP32-S3 Development Board With 1.46 Round Display 412 x 412](https://thepihut.com/products/esp32-s3-development-board-with-1-46-round-display-412-x-412)
at The Pi Hut — a 1.46 inch, 412 x 412 round touch IPS module on an ESP32-S3,
with PWR and BOOT side buttons.

<p align="center">
  <img src="docs/test-pattern.png" width="330" alt="The test pattern: twelve colour wedges round the rim, concentric rings, a crosshair, and a ruler of ticks four dots apart" />
  <img src="docs/bouncing-dot.png" width="330" alt="The bouncing dot example: a blue dot with a fading trail inside the round glass" />
  <img src="docs/chiptune.png" width="330" alt="The chiptune example: four coloured rings round the glass, one per synth voice, lit at each note's pitch and as wide as it is loud, a lead-time gauge round the rim, and the mixer's cost and a waveform in the middle" />
  <img src="docs/steps.png" width="330" alt="The steps example during a shake: a step count at the top, the filtered accelerometer signal swinging steadily across the middle with its peaks marked red as rejected, and SHAKE REJECTED below" />
</p>

All four pictures are the panel's own readback — drawn by the example, encoded,
sent as QSPI transfers, decoded by the chip model, and read back out of its RAM.
Neither was drawn to a canvas and screenshotted.

## Run it

You need [Rust](https://rustup.rs). Nothing else.

```sh
git clone https://github.com/Alchemy86/roundpanel-emu
cd roundpanel-emu
cargo run --release --example test-pattern
```

A window opens with the round screen in it and the board's two side keys beside
it. Mouse is the touch panel, `1` is PWR, `2` is BOOT, `S` writes a screenshot,
`Esc` quits.

```sh
cargo run --release --example bouncing-dot     # touch, keys, and a trail
cargo run --release --example chiptune         # a sound engine the board can afford
cargo run --release --example steps            # a software pedometer on a walk trace
cargo run --release --example colour-table     # one colour table a frame, timed against per pixel
cargo run --release --example frame-budget     # where a frame's time goes, one core or two
cargo run --release --example scanline         # a floor drawn a row at a time, at the board's speed
cargo run --release --example still-camera     # keep last frame's pixels while the camera holds
cargo run --release --example test-pattern -- --scale 2 --format 565
```

No display? Every example takes `--shot`, which renders one frame headless and
writes the PNG — through the panel, same as the window:

```sh
cargo run --release --example bouncing-dot -- --shot out.png --frames 200
```

`--help` lists the rest (`--scale`, `--format`, `--fps`, `--bare`, `--at`,
`--device-speed`, `--calibrate`).

## Write your own

Implement one method. `Frame` is the panel's whole framebuffer — 412 x 412, RGB,
one byte a channel — and `Ctx` is what the hardware would have told you.

```rust
use roundpanel::{rgb, App, Ctx, Frame, SideKey};

struct Hello { r: i32 }

impl App for Hello {
    fn draw(&mut self, f: &mut Frame, ctx: &Ctx) {
        let (cx, cy) = f.centre();
        f.clear(rgb(0x0d1117));
        f.ring(cx, cy, self.r, 6, rgb(0x4ea3ff));
        f.text_centred(cx, cy - 6, "HELLO", 4, rgb(0xe6eaf2));

        // Tap the glass and the ring follows your finger.
        for (x, y) in ctx.taps() {
            let (dx, dy) = ((x - cx) as f32, (y - cy) as f32);
            self.r = (dx * dx + dy * dy).sqrt() as i32;
        }
        if ctx.pressed(SideKey::Boot) {
            self.r = 60;
        }
    }
}

fn main() -> Result<(), String> {
    roundpanel::run_cli(Hello { r: 120 })
}
```

Add `roundpanel = { git = "https://github.com/Alchemy86/roundpanel-emu" }` to
your `Cargo.toml`, or copy `roundpanel/examples/bouncing-dot.rs` and start
editing. The full API is `cargo doc --open -p roundpanel`.

Testing it needs no window and no mouse:

```rust
let panel = roundpanel::render_frames(&mut app, 0, 120, 60, PixelFormat::Rgb888)?;
assert_eq!(&panel.dots()[(206 * 412 + 60) * 3..][..3], &[0xff, 0xb3, 0x4e]);
```

## What's in here

| | |
|---|---|
| `spd2010/` | the panel. A QSPI driver for the SPD2010 display controller, and a software model of the chip. `no_std`, `forbid(unsafe_code)`, no dependencies — the half that would go on the board |
| `roundpanel/` | the harness. Framebuffer, window, touch, the two side keys, screenshots, and the headless path |
| `roundpanel/examples/` | `test-pattern` and `bouncing-dot` — start from either; `chiptune` when your application makes sound, `steps` when it counts steps, `colour-table`, `frame-budget`, `scanline` and `still-camera` when it needs to be fast |
| `board/` | on-device reference code for the IMU, WiFi, flash, the second core, PSRAM, PIE fills, a PC-sampling profiler and the cost heartbeat — not built here, since it needs the real chip |
| `docs/` | what the emulator cannot show you: [time and sound](docs/timing-and-audio.md), [using both cores](docs/two-cores.md), [making it fast](docs/performance.md), [the IMU and steps](docs/imu-and-steps.md), [WiFi](docs/wifi.md), [flash storage](docs/flash-storage.md), [the battery](docs/battery.md) |
| `brand/` | the logo, and the [Glyphsmith](https://github.com/Alchemy86/Glyphsmith) script that draws it |

## Why this is an emulator and not a canvas

Every frame is encoded to the interface pixel format, handed to the real driver,
decoded by a model of the controller, and read back out of that model's RAM.
Nothing reaches around it. So the desktop run tells you about the *panel*, and
the panel has opinions:

- **Columns come in fours.** `CASET`'s start column must be a multiple of four
  and its end one less than a multiple of four (datasheet p.48). A full-frame
  update is fine — 412 divides by four — but a partial update at an arbitrary x
  is not, and `Panel::present_region` snaps the window outwards rather than
  quietly moving your picture.
- **A whole frame may not go out on one `RAMWR`.** Page 50: "Cannot write whole
  frame data using 0x2C. Separate whole frame into several segment." The driver
  splits it and the model checks that it did.
- **There is no grey mode.** `COLMOD` offers 16.7M, 262k and 65k colour and
  nothing else. Run with `--format 565` and you are looking at what your palette
  becomes on the wire.
- **The buffer is square and the glass is round.** The controller addresses a
  rectangle; the module only lights the inscribed circle. The four corners are
  addresses with no dot behind them, and the window draws the circle only.

`spd2010/tests/protocol.rs` is 36 checks against the datasheet and the two real
drivers — Espressif's `esp_lcd_spd2010` and ESPHome's `mipi_spi` model for this
exact board — each naming the page or source line it comes from.

## Running on the real board — what is and is not covered

**Covered.** `spd2010` is the driver, not a host-side sketch of one. It is
`no_std`, allocation-free and generic over a `QspiBus` trait, so the code that
drew your frame on the desktop is the code that drives the panel on the board.
Frames, windowing, the alignment rule, the chunking, brightness, sleep and
`COLMOD` all come with it.

**Not covered, and you will have to write it.** This repo ships no ESP32-S3
firmware. To bring the panel up on hardware you still need:

- a `QspiBus` implementation over `esp-hal`'s SPI2 in quad mode, with the pins
  for this board;
- the reset release, which on this module goes through an IO expander rather
  than a GPIO;
- the vendor initialisation table — roughly 380 gamma, GIP and power register
  writes that the panel supplier provides and that nobody publishes. The driver
  takes it as a parameter (`Spd2010::init(format, vendor_table)`) and sends it
  in exactly the place both real drivers do;
- the delays, which a `no_std` driver has no clock for: 5 ms after `SWRESET` and
  120 ms across sleep transitions;
- the touch controller. The SPD2010 is a TDDI part, so the same die carries
  touch, but it speaks its own I2C bus and nothing here models it. On the
  desktop the mouse stands in for it.

It is also not an ESP32-S3 emulator. Your drawing code runs natively as a Rust
program on your machine — no Xtensa core, no FreeRTOS, no WiFi, no filesystem.

That also means it says nothing about **time**: the same code runs roughly 150
times slower per step on the board than on a current desktop, and there is no
sound emulation at all. If you put audio on the board's speaker, read
[docs/timing-and-audio.md](docs/timing-and-audio.md) first; it covers a real
stutter that the desktop never showed, and the rules that fixed it.

## Sound: the `chiptune` example

The harness has no speaker, and the desktop is about 150 times faster than the
board, so sound code that is fine here can stutter there. `chiptune` is the
pattern that fixed a real stutter on this board, around an original tune: a
four-voice chip synth in integer maths that skips silent voices and batches
noise runs, mixed ahead into a ring in small budgeted slices on a second
thread (the ESP32-S3's second core), fed by a lock-free command queue. The
glass shows each voice as a ring, the ring's lead time round the rim, and what
each mixing call costs.

```sh
cargo run --release --example chiptune -- --wav tune.wav          # hear it
cargo run --release --example chiptune -- --board-projection      # will it fit?
cargo test -p roundpanel --test chiptune                          # skip changes nothing
```

The engine is `roundpanel/examples/common/chipsynth.rs`; copy that.
[docs/timing-and-audio.md](docs/timing-and-audio.md) says why it is built the
way it is.

## Speed: using both cores

On the board, a frame is drawing, encoding and sending 339,488 bytes over a
40 MHz QSPI bus, which takes about 17 ms by itself. Moving the encode and send
to the second core, encoding through one colour table a frame, and filling the
next DMA buffer while the last is on the wire more than doubled
[Pokewalker](https://github.com/Alchemy86/pokewalker)'s frame rate: 13.2 to
36.5 fps on a per-pixel-shaded sphere, 12.1 to 24.3 in a 3D battle.

```sh
cargo run --release --example frame-budget -- --print --draw 20 --encode 18.8
cargo run --release --example colour-table -- --bench 200
```

`frame-budget` computes the three passes, one core, core 1 sending, and
pipelined, from the transfers the driver really sends; `colour-table` times
the table against per-pixel conversion on your desktop and checks they give the
same bytes. [docs/two-cores.md](docs/two-cores.md) has the design, the rules
core 1 must follow, the heartbeat line to measure with, and where sharing rows
between cores made things slower. The board code is `board/present.rs`,
`board/lend.rs` and `board/rows.rs`.

## Speed: what the board is slow at, and device speed

[docs/performance.md](docs/performance.md) is the board's performance guide,
from measurements on a PSRAM-heavy 3D renderer: PSRAM at 80 MHz (+1 to +3
fps), 64-byte data cache lines, `opt-level = "s"`, 64-bit divides narrowed to
32 bits (a 64-bit divide is a 0.74 us ROM call here), 128-bit PIE fills (5.3x
`slice.fill`), why `--flash-mode qio` boot-loops the board, and the rendering
tricks that paid and the ones that did not. Measure on the board: a 6% host
win was nothing there.

Device speed brings the board's frame rate to the desktop. Your app counts its
own work in a `roundpanel::cost::Tally`, a calibration fitted to board logs
prices the counts, and the window runs the app only as often as the board
would:

```sh
cargo run --release --example scanline -- --device-speed roundpanel/examples/data/scanline-cost.txt
cargo run --release --example scanline -- --calibrate my-cost.txt board.log --core1-ms 19.8
```

<p align="center">
  <img src="docs/scanline.png" width="330" alt="The scanline example: a checkerboard floor in perspective under a blue sky, with a panel reading BY ROW, 133K PX, 0 WIDE 783 NARROW" />
  <img src="docs/still-camera.png" width="330" alt="The still-camera example: a blue and amber noise backdrop with a small dial in the middle, and under it KEPT 19600 PX" />
</p>

`scanline` draws a perspective floor a row at a time (row constants hoisted,
divides narrowed, only the round glass visited) and swaps to the per-pixel
version on BOOT; `still-camera` keeps an expensive backdrop while the camera
holds. Both are tested picture-identical to the slow way, and
`roundpanel::cost::estimate` gives a CI test an estimated board fps to hold.
The examples' calibrations are illustrative; fit your own.

## Steps, WiFi, flash and battery: what we learned on the board

The emulator has no IMU, no radio, no flash and no battery, and each of them surprised us
on the real board. The notes are findings first, with the numbers:

- [docs/imu-and-steps.md](docs/imu-and-steps.md) — the QMI8658's own
  pedometer never counted a step, the FIFO and the pedometer cannot run
  together, and the CTRL9 handshake must use `STATUSINT` only. Count steps in
  software: the `steps` example runs the detector that worked on a walk trace,
  with a shake being rejected, and `board/qmi8658.rs` is the init that keeps
  the accelerometer live, cited line by line.
- [docs/wifi.md](docs/wifi.md) — never bring the radio up at boot, internal
  heap before PSRAM, size `esp-radio`'s event channel, a deadline on every
  wait, and a sync policy that lets the radio sleep. `board/wifi.rs`.
- [docs/flash-storage.md](docs/flash-storage.md) — open the flash once; a
  second `FlashStorage` misread the chip's size and every save failed.
  `board/flash.rs`.
- [docs/battery.md](docs/battery.md) — the 1.25 mm LiPo we used came wired
  backwards for the BAT socket, so it never powered the board; how to spot
  it (the LEDs and the USB voltage reading prove nothing), and holding
  `BAT_Control` high so the board stays on when USB comes out.

## Sources

- Solomon Systech, *L-WEA2010: 454x454 TDDI for IOT/Wearable*, Product Preview
  Rev 0.50 — every page citation in `spd2010/` is that document's printed page.
  Espressif publish it alongside their driver.
- Espressif's `esp_lcd_spd2010` component — the vendor's own driver.
- ESPHome's `mipi_spi` model `WAVESHARE-ESP32-S3-TOUCH-LCD-1.46` — the same init
  table reached independently, plus this board's 412x412 and `draw_rounding=4`.

The wordmark is drawn by [Glyphsmith](https://github.com/Alchemy86/Glyphsmith);
`python3 brand/make.py` regenerates it. No font is embedded, subset or traced.

MIT licensed. Not affiliated with Waveshare, The Pi Hut, Espressif or Solomon
Systech.
