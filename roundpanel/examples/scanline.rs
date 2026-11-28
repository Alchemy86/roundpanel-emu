//! A perspective floor drawn a row at a time: row constants hoisted out of the
//! pixel loop, the ground position carried along the row by addition, 64-bit
//! divides narrowed to 32 bits, and only the pixels the round glass can show.
//!
//!     cargo run --release --example scanline
//!     cargo run --release --example scanline -- --device-speed roundpanel/examples/data/scanline-cost.txt
//!     cargo run --release --example scanline -- --shot scanline.png --at 2500
//!
//! BOOT swaps between the per-row renderer and the per-pixel one it replaced;
//! PWR stops the camera. The two give the same picture on the glass to the bit
//! (`cargo test -p roundpanel --test scanline` checks a sweep of views), so the
//! only thing BOOT changes is the work: watch the counts at the bottom of the
//! glass, and under `--device-speed` the estimated board frame rate in the
//! status strip and on stdout.
//!
//! The shipped calibration is illustrative, not measured, apart from the 64-bit
//! divide (0.74 us, measured on the board). Fit your own with `--calibrate`:
//! see docs/performance.md.

#[path = "common/floor.rs"]
mod floor;

use floor::{draw_by_row, draw_per_pixel, View, Work};
use roundpanel::cost::Tally;
use roundpanel::{rgb, App, Ctx, Frame, SideKey};

const COUNTERS: &[&str] = &["px", "rows", "div64", "div32"];
const PX: usize = 0;
const ROWS: usize = 1;
const DIV64: usize = 2;
const DIV32: usize = 3;

struct Scanline {
    by_row: bool,
    moving: bool,
    paused_at_us: u64,
    held_us: u64,
    tally: Tally,
}

impl Scanline {
    fn view(&self, now_us: u64) -> View {
        let t = now_us.saturating_sub(self.held_us) as f64 / 1e6;
        View::new(t.sin() * 300.0, t * 140.0, t * 0.35)
    }
}

impl App for Scanline {
    fn draw(&mut self, f: &mut Frame, ctx: &Ctx) {
        if ctx.pressed(SideKey::Boot) {
            self.by_row = !self.by_row;
        }
        if ctx.pressed(SideKey::Pwr) {
            self.moving = !self.moving;
            if self.moving {
                self.held_us += ctx.now_us - self.paused_at_us;
            } else {
                self.paused_at_us = ctx.now_us;
            }
        }
        let now = if self.moving {
            ctx.now_us
        } else {
            self.paused_at_us
        };
        let v = self.view(now);

        let w: Work = if self.by_row {
            draw_by_row(f, &v)
        } else {
            draw_per_pixel(f, &v)
        };
        self.tally.add(PX, w.px);
        self.tally.add(ROWS, w.rows);
        self.tally.add(DIV64, w.div.wide);
        self.tally.add(DIV32, w.div.narrow);

        let (cx, _) = f.centre();
        let ink = rgb(0xf4_f1_e8);
        let label = if self.by_row { "BY ROW" } else { "BY PIXEL" };
        f.rect(cx - 100, 296, 200, 72, rgb(0x10_18_24));
        f.text_centred(cx, 304, label, 2, rgb(0xff_b3_4e));
        f.text_centred(cx, 324, &format!("{}K PX", w.px / 1000), 2, ink);
        f.text_centred(
            cx,
            344,
            &format!("{} WIDE {} NARROW", w.div.wide, w.div.narrow),
            2,
            ink,
        );
    }

    fn tally(&mut self) -> Option<&mut Tally> {
        Some(&mut self.tally)
    }
}

fn main() -> Result<(), String> {
    roundpanel::run_cli(Scanline {
        by_row: true,
        moving: true,
        paused_at_us: 0,
        held_us: 0,
        tally: Tally::new(COUNTERS),
    })
}
