// REFERENCE CODE FOR THE REAL BOARD -- not compiled by this workspace.
// See board/README.md and docs/performance.md.
//
// The firmware half of device speed: the same work counters the emulator
// prices, counted on the board, printed once a second beside the time the
// frames took. `--calibrate OUT LOG...` on any roundpanel app fits a
// calibration to these lines:
//
//   rp-cost: frames 25 ms 1031.50 | px 3325000 rows 10300 div64 0 div32 19575
//
// `frames` is how many frames the window covers, `ms` the drawing core's
// total over them (not the wall clock: core 1's share goes in the
// calibration's core1_ms), then each counter's total, by the same names the
// emulator app gives its `Tally`.
//
// Count in the code both builds share, a row or a span at a time -- never once
// a pixel on a path that is already cheap -- so counting costs the board next
// to nothing. Relaxed atomics, so both cores can add to the same words.
// Written against esp-hal 1.2.2; `esp_println` for the output.

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Your counters, in the order and with the names your emulator app uses.
pub const NAMES: [&str; 4] = ["px", "rows", "div64", "div32"];

static COUNTS: [AtomicU32; NAMES.len()] = [const { AtomicU32::new(0) }; NAMES.len()];

/// Add `n` to counter `i`. Cheap enough to leave in every build.
#[inline(always)]
pub fn add(i: usize, n: u32) {
    COUNTS[i].fetch_add(n, Relaxed);
}

/// Sums one heartbeat window and prints it.
pub struct Heartbeat {
    from_us: u64,
    frames: u32,
    draw_us: u64,
    totals: [u64; NAMES.len()],
}

impl Heartbeat {
    pub const fn new() -> Heartbeat {
        Heartbeat { from_us: 0, frames: 0, draw_us: 0, totals: [0; NAMES.len()] }
    }

    /// After every frame: `draw_us` is how long core 0 spent drawing it,
    /// `now_us` the clock. Prints once a second.
    pub fn frame(&mut self, now_us: u64, draw_us: u64) {
        self.frames += 1;
        self.draw_us += draw_us;
        for (t, c) in self.totals.iter_mut().zip(COUNTS.iter()) {
            *t += u64::from(c.swap(0, Relaxed));
        }
        if now_us < self.from_us + 1_000_000 {
            return;
        }
        let mut line: heapless::String<256> = heapless::String::new();
        let _ = core::fmt::write(
            &mut line,
            format_args!("rp-cost: frames {} ms {}.{:02} |", self.frames, self.draw_us / 1000, (self.draw_us % 1000) / 10),
        );
        for (name, t) in NAMES.iter().zip(self.totals.iter()) {
            let _ = core::fmt::write(&mut line, format_args!(" {name} {t}"));
        }
        esp_println::println!("{line}");
        *self = Heartbeat { from_us: now_us, ..Heartbeat::new() };
    }
}

// In the frame loop:
//
//     let t0 = esp_hal::time::Instant::now();
//     app.draw(&mut canvas);
//     let draw_us = t0.elapsed().as_micros();
//     beat.frame(esp_hal::time::Instant::now().duration_since_epoch().as_micros(), draw_us);
//
// Run a pinned script (fixed camera, fixed seed, after any WiFi join has
// settled), echo a `mark NAME` line into the log at each place, and fit:
//
//     cargo run --release --example myapp -- --calibrate my-cost.txt board.log --core1-ms 19.8
