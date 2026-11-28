//! A scene that keeps last frame's pixels while the camera is still: the
//! `still-camera` example's renderer, shared with
//! `roundpanel/tests/still_camera.rs`.
//!
//! The backdrop is expensive -- three octaves of value noise a pixel, turned
//! by the camera -- and it is a pure function of the camera. So when the
//! camera has not moved since the last frame, every backdrop pixel is the same
//! as last time, and working it out again is waste. What *does* change on a
//! still frame is the small animated thing drawn over it, so only that
//! thing's rectangle is put back from the kept copy and drawn again.
//!
//! The rule that keeps this honest: the key that decides "same as last frame"
//! must cover everything the backdrop reads. Here that is the camera's angle
//! and nothing else; add a time-of-day tint and it goes in the key too. The
//! test draws a run with keeping on and with it off and checks every frame
//! comes out identical.

use roundpanel::{Frame, Rgb, HEIGHT, WIDTH};

/// What a frame did, for device speed.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Backdrop pixels worked out from the noise.
    pub shaded: u64,
    /// Pixels put back from the kept copy.
    pub copied: u64,
}

/// The animated thing's box, centred on the glass.
pub const BADGE: i32 = 140;

pub struct KeptView {
    /// Keep the backdrop between still frames. Off works it out every frame.
    pub keeping: bool,
    kept: Vec<Rgb>,
    kept_for: Option<i32>,
}

impl Default for KeptView {
    fn default() -> Self {
        KeptView {
            keeping: true,
            kept: vec![[0; 3]; WIDTH * HEIGHT],
            kept_for: None,
        }
    }
}

impl KeptView {
    /// Draw one frame: the backdrop as seen at `angle` (1/4096ths of a turn)
    /// and the badge at `tick`.
    pub fn draw(&mut self, f: &mut Frame, angle: i32, tick: u32) -> Work {
        let mut w = Work::default();
        let (cx, cy) = f.centre();
        let (bx, by) = (cx - BADGE / 2, cy - BADGE / 2);
        if self.keeping && self.kept_for == Some(angle) {
            for y in by..by + BADGE {
                for x in bx..bx + BADGE {
                    f.set(x, y, self.kept[y as usize * WIDTH + x as usize]);
                }
            }
            w.copied += (BADGE * BADGE) as u64;
        } else {
            let (s, c) = turn(angle);
            for y in 0..HEIGHT as i32 {
                for x in 0..WIDTH as i32 {
                    if !f.on_glass(x, y) {
                        continue;
                    }
                    let px = backdrop(x - cx, y - cy, s, c);
                    self.kept[y as usize * WIDTH + x as usize] = px;
                    f.set(x, y, px);
                    w.shaded += 1;
                }
            }
            self.kept_for = Some(angle);
        }
        badge(f, cx, cy, tick);
        w
    }
}

/// 2.14 fixed-point sine and cosine of `angle`/4096 of a turn.
fn turn(angle: i32) -> (i32, i32) {
    let a = f64::from(angle) * std::f64::consts::TAU / 4096.0;
    (
        (a.sin() * 16384.0).round() as i32,
        (a.cos() * 16384.0).round() as i32,
    )
}

fn hash(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x27d4_eb2d) ^ (y as u32).wrapping_mul(0x1656_67b1);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^ (h >> 13)
}

/// Value noise at `(x, y)` in 24.8 fixed point, 0..=255.
fn vnoise(x: i32, y: i32) -> i32 {
    let (ix, iy) = (x >> 8, y >> 8);
    let (fx, fy) = (x & 255, y & 255);
    let v = |dx: i32, dy: i32| (hash(ix + dx, iy + dy) >> 24) as i32;
    let top = v(0, 0) * (256 - fx) + v(1, 0) * fx;
    let bottom = v(0, 1) * (256 - fx) + v(1, 1) * fx;
    (top * (256 - fy) + bottom * fy) >> 16
}

const DEEP: Rgb = [0x0c, 0x10, 0x2a];
const GLOW: Rgb = [0x3a, 0x6e, 0xc8];
const HOT: Rgb = [0xf0, 0xb0, 0x5a];

fn ramp(v: i32) -> Rgb {
    let lerp = |a: Rgb, b: Rgb, k: i32| {
        let m = |a: u8, b: u8| (i32::from(a) + (i32::from(b) - i32::from(a)) * k / 256) as u8;
        [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
    };
    if v < 128 {
        lerp(DEEP, GLOW, v * 2)
    } else {
        lerp(GLOW, HOT, (v - 128) * 2)
    }
}

/// The backdrop at an offset from the centre, the camera turned by `(s, c)`.
fn backdrop(dx: i32, dy: i32, s: i32, c: i32) -> Rgb {
    let u = (dx * c - dy * s) >> 11;
    let v = (dx * s + dy * c) >> 11;
    let n = (vnoise(u, v) * 4 + vnoise(u * 2 + 9000, v * 2) * 2 + vnoise(u * 4, v * 4 + 9000)) / 7;
    ramp(n)
}

/// A small dial that moves every frame, camera or not.
fn badge(f: &mut Frame, cx: i32, cy: i32, tick: u32) {
    let a = f64::from(tick % 120) * std::f64::consts::TAU / 120.0;
    f.disc(cx, cy, 34, [0x10, 0x14, 0x1c]);
    f.ring(cx, cy, 34, 3, [0xe6, 0xea, 0xf2]);
    let (hx, hy) = ((a.sin() * 26.0) as i32, (-a.cos() * 26.0) as i32);
    f.line(cx, cy, cx + hx, cy + hy, [0xff, 0xb3, 0x4e]);
    f.disc(cx + hx, cy + hy, 4, [0xff, 0xb3, 0x4e]);
}
