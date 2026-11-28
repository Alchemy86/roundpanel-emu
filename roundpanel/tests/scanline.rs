//! The `scanline` example's two renderers give the same picture, and the
//! per-row one is estimated faster on the board.
//!
//! The first test is the picture-identity proof every speed-up should land
//! with: the old path and the new one, a sweep of views, every pixel the glass
//! can show compared. The second is a device-speed regression test: a fixed
//! view, priced by the example's calibration, held above a floor.

#[path = "../examples/common/floor.rs"]
mod floor;

use floor::{draw_by_row, draw_per_pixel, glass_span, View};
use roundpanel::cost::{estimate, Calibration, Tally};
use roundpanel::{App, Ctx, Frame, PixelFormat, HEIGHT, WIDTH};

#[test]
fn the_glass_span_is_the_glass() {
    let f = Frame::new();
    for y in 0..HEIGHT as i32 {
        for x in 0..WIDTH as i32 {
            let inside = glass_span(y).is_some_and(|(x0, x1)| (x0..=x1).contains(&x));
            assert_eq!(inside, f.on_glass(x, y), "({x}, {y})");
        }
    }
}

#[test]
fn by_row_is_by_pixel_on_every_dot_of_the_glass() {
    let (mut a, mut b) = (Frame::new(), Frame::new());
    for i in 0..48 {
        let t = f64::from(i) * 0.37;
        let v = View::new(t.sin() * 900.0 - 200.0, t * 700.0 - 5000.0, t * 1.9);
        let slow = draw_per_pixel(&mut a, &v);
        let fast = draw_by_row(&mut b, &v);
        for y in 0..HEIGHT as i32 {
            for x in 0..WIDTH as i32 {
                if a.on_glass(x, y) {
                    assert_eq!(a.get(x, y), b.get(x, y), "view {i} at ({x}, {y})");
                }
            }
        }
        assert_eq!(slow.div.narrow, 0);
        assert_eq!(fast.div.wide, 0, "every row divide fits 32 bits here");
        assert!(fast.px < slow.px * 4 / 5, "the corners are skipped");
    }
}

struct Fixed {
    by_row: bool,
    tally: Tally,
}

impl App for Fixed {
    fn draw(&mut self, f: &mut Frame, _ctx: &Ctx) {
        let v = View::new(120.0, 640.0, 0.8);
        let w = if self.by_row {
            draw_by_row(f, &v)
        } else {
            draw_per_pixel(f, &v)
        };
        self.tally.add(0, w.px);
        self.tally.add(1, w.rows);
        self.tally.add(2, w.div.wide);
        self.tally.add(3, w.div.narrow);
    }

    fn tally(&mut self) -> Option<&mut Tally> {
        Some(&mut self.tally)
    }
}

#[test]
fn the_per_row_floor_stays_above_its_estimated_frame_rate() {
    let cal = Calibration::parse(include_str!("../examples/data/scanline-cost.txt")).unwrap();
    let names: &[&str] = &["px", "rows", "div64", "div32"];
    let run = |by_row| {
        let mut app = Fixed {
            by_row,
            tally: Tally::new(names),
        };
        estimate(&mut app, 0, 4, 60, &cal, PixelFormat::Rgb888)
            .unwrap()
            .0
    };
    let (slow, fast) = (run(false), run(true));
    println!(
        "per pixel {:.1} fps, per row {:.1} fps",
        slow.fps(),
        fast.fps()
    );
    assert!(
        fast.fps() > 3.0 * slow.fps(),
        "{} vs {}",
        fast.fps(),
        slow.fps()
    );
    assert!(fast.fps() >= 20.0, "estimated {:.1} fps", fast.fps());
}
