//! Keep last frame's pixels while the camera is still.
//!
//!     cargo run --release --example still-camera
//!     cargo run --release --example still-camera -- --device-speed roundpanel/examples/data/still-camera-cost.txt
//!     cargo run --release --example still-camera -- --shot still.png --at 2000 --frames 3
//!
//! The camera turns for a second and a half, then holds for two and a half.
//! The backdrop is costly (three octaves of noise a pixel) and depends only on
//! the camera, so while it holds the backdrop is kept and only the dial in the
//! middle -- the one thing that moves -- is put back and drawn again. Watch the
//! count under the dial drop from a whole glass of shaded pixels to one small
//! box of copied ones, and under `--device-speed` the estimated board frame
//! rate climb while the camera is still.
//!
//! BOOT turns keeping off, so every frame is worked out from nothing; PWR
//! stops the camera turning. `cargo test -p roundpanel --test still_camera`
//! checks that keeping changes no pixel. The shipped calibration is
//! illustrative, not measured: see docs/performance.md.

#[path = "common/keptview.rs"]
mod keptview;

use keptview::KeptView;
use roundpanel::cost::Tally;
use roundpanel::{rgb, App, Ctx, Frame, SideKey};

const COUNTERS: &[&str] = &["shaded", "copied"];
const SHADED: usize = 0;
const COPIED: usize = 1;

/// The camera's angle at `t_ms`, in 1/4096ths of a turn: 1.5 s of turning at
/// a fixed rate, then 2.5 s held, over and over.
fn camera(t_ms: u64) -> i32 {
    let (cycle, phase) = (t_ms / 4000, (t_ms % 4000).min(1500));
    ((cycle * 1500 + phase) * 256 / 1000 % 4096) as i32
}

struct Still {
    view: KeptView,
    turning: bool,
    held_angle: i32,
    tally: Tally,
}

impl App for Still {
    fn draw(&mut self, f: &mut Frame, ctx: &Ctx) {
        if ctx.pressed(SideKey::Boot) {
            self.view.keeping = !self.view.keeping;
        }
        if ctx.pressed(SideKey::Pwr) {
            self.turning = !self.turning;
        }
        if self.turning {
            self.held_angle = camera(ctx.now_ms());
        }
        let w = self.view.draw(f, self.held_angle, ctx.frame_no as u32);
        self.tally.add(SHADED, w.shaded);
        self.tally.add(COPIED, w.copied);

        let (cx, cy) = f.centre();
        let (what, n) = if w.shaded > 0 {
            ("SHADED", w.shaded)
        } else {
            ("KEPT", w.copied)
        };
        let colour = if w.shaded > 0 {
            rgb(0xff_8a_6a)
        } else {
            rgb(0x7d_e3_a8)
        };
        f.text_centred(cx, cy + 42, what, 2, colour);
        f.text_centred(cx, cy + 56, &format!("{} PX", n), 2, rgb(0xe6_ea_f2));
        if !self.view.keeping {
            f.text_centred(cx, cy - 58, "NO KEEP", 2, rgb(0xff_8a_6a));
        }
    }

    fn tally(&mut self) -> Option<&mut Tally> {
        Some(&mut self.tally)
    }
}

fn main() -> Result<(), String> {
    roundpanel::run_cli(Still {
        view: KeptView::default(),
        turning: true,
        held_angle: 0,
        tally: Tally::new(COUNTERS),
    })
}
