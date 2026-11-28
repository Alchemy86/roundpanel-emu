//! A perspective floor drawn two ways that give the same picture: the
//! `scanline` example's renderer, shared with `roundpanel/tests/scanline.rs`.
//!
//! The floor is the classic Mode 7 shape. Every pixel of one screen row is the
//! same distance away, so the row's depth, its step across the ground and its
//! colour are row constants. [`draw_per_pixel`] works them out again for every
//! pixel, with 64-bit divides; [`draw_by_row`] works them out once a row (in
//! 32 bits where they fit), carries the ground position along the row by
//! addition, and visits only the pixels the round glass can show.
//!
//! The per-row version is not an approximation. The picture is *defined* as
//! `row start + (x - centre) * row step`, which is exactly what adding the step
//! once a pixel produces in integers, so the two agree to the bit -- and the
//! test checks every on-glass pixel of a sweep of views to prove it. Only the
//! corners differ, and nothing on the board can show them.

#[path = "narrow.rs"]
mod narrow;

pub use narrow::Divides;
use narrow::{div_euclid_i64, div_u64};

use roundpanel::{Frame, Rgb, WIDTH};

/// The screen row the horizon sits on.
pub const HORIZON: i32 = 150;
/// Camera height above the ground, world units.
const CAM_H: i64 = 48;
/// Focal length, pixels.
const FOCAL: i64 = 220;
/// Fixed point: 16 fractional bits.
const ONE: i64 = 1 << 16;
const CX: i64 = (WIDTH as i64 - 1) / 2;

/// Where the camera stands and which way it looks.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct View {
    /// Ground position, 16.16 world units.
    pub x: i64,
    pub z: i64,
    /// Facing, as 16.16 sine and cosine -- worked out once a frame.
    pub sin: i64,
    pub cos: i64,
}

impl View {
    pub fn new(x: f64, z: f64, yaw: f64) -> View {
        View {
            x: (x * ONE as f64) as i64,
            z: (z * ONE as f64) as i64,
            sin: (yaw.sin() * ONE as f64).round() as i64,
            cos: (yaw.cos() * ONE as f64).round() as i64,
        }
    }
}

/// What a frame did, for device speed.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Pixels shaded.
    pub px: u64,
    /// Rows set up.
    pub rows: u64,
    pub div: Divides,
}

const SKY_TOP: Rgb = [0x0b, 0x16, 0x2e];
const SKY_LOW: Rgb = [0x5d, 0x8c, 0xc4];
const TILE_A: Rgb = [0x3d, 0x9a, 0x5b];
const TILE_B: Rgb = [0xd8, 0xc8, 0x8a];
const HAZE: Rgb = [0x9c, 0xb8, 0xd8];

fn mix(a: Rgb, b: Rgb, k: i64) -> Rgb {
    let m = |a: u8, b: u8| (i64::from(a) + (i64::from(b) - i64::from(a)) * k / 256) as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])]
}

/// One floor row's constants: the ground position at the centre column, the
/// step one pixel to the right, and how far the haze has come in (0..=256).
#[derive(Copy, Clone)]
struct Row {
    gx: i64,
    gz: i64,
    sx: i64,
    sz: i64,
    haze: i64,
}

/// The row worked out as it always was: 64-bit divides throughout.
fn row_wide(v: &View, y: i32, div: &mut Divides) -> Row {
    let dy = i64::from(y - HORIZON);
    div.wide += 3;
    let depth = (CAM_H * ONE * FOCAL) / dy;
    let step = depth / FOCAL;
    let haze = 256 - (dy * 256 * 4 / (i64::from(WIDTH as i32 - HORIZON))).min(256);
    row_from(v, depth, step, haze)
}

/// The same row with the divides narrowed: the same numbers, by construction.
fn row_narrow(v: &View, y: i32, div: &mut Divides) -> Row {
    let dy = i64::from(y - HORIZON);
    let depth = div_u64((CAM_H * ONE * FOCAL) as u64, dy as u64, div) as i64;
    let step = div_u64(depth as u64, FOCAL as u64, div) as i64;
    let span = div_euclid_i64(dy * 256 * 4, i64::from(WIDTH as i32 - HORIZON), div);
    row_from(v, depth, step, 256 - span.min(256))
}

fn row_from(v: &View, depth: i64, step: i64, haze: i64) -> Row {
    Row {
        gx: v.x + ((v.sin * depth) >> 16),
        gz: v.z + ((v.cos * depth) >> 16),
        sx: (v.cos * step) >> 16,
        sz: (-v.sin * step) >> 16,
        haze: haze.max(0),
    }
}

fn floor_colour(gx: i64, gz: i64, haze: i64) -> Rgb {
    let (tx, tz) = (gx >> 16, gz >> 16);
    let tile = if ((tx >> 5) ^ (tz >> 5)) & 1 == 0 {
        TILE_A
    } else {
        TILE_B
    };
    mix(tile, HAZE, haze)
}

fn sky_colour(y: i32) -> Rgb {
    mix(SKY_TOP, SKY_LOW, i64::from(y) * 256 / i64::from(HORIZON))
}

/// Before: every pixel of the square buffer, every row constant worked out
/// again for each one, all in 64 bits.
pub fn draw_per_pixel(f: &mut Frame, v: &View) -> Work {
    let mut w = Work::default();
    for y in 0..WIDTH as i32 {
        for x in 0..WIDTH as i32 {
            let c = if y <= HORIZON {
                sky_colour(y)
            } else {
                let r = row_wide(v, y, &mut w.div);
                let dx = i64::from(x) - CX;
                floor_colour(r.gx + dx * r.sx, r.gz + dx * r.sz, r.haze)
            };
            f.set(x, y, c);
            w.px += 1;
        }
    }
    w
}

/// After: a row's constants once, the ground position carried along the row
/// by addition, and only the pixels on the glass.
pub fn draw_by_row(f: &mut Frame, v: &View) -> Work {
    let mut w = Work::default();
    for y in 0..WIDTH as i32 {
        let Some((x0, x1)) = glass_span(y) else {
            continue;
        };
        w.rows += 1;
        if y <= HORIZON {
            let c = sky_colour(y);
            for x in x0..=x1 {
                f.set(x, y, c);
            }
        } else {
            let r = row_narrow(v, y, &mut w.div);
            let dx = i64::from(x0) - CX;
            let (mut gx, mut gz) = (r.gx + dx * r.sx, r.gz + dx * r.sz);
            for x in x0..=x1 {
                f.set(x, y, floor_colour(gx, gz, r.haze));
                gx += r.sx;
                gz += r.sz;
            }
        }
        w.px += (x1 - x0 + 1) as u64;
    }
    w
}

/// The columns of row `y` that are on the round glass, inclusive: the same
/// test as [`Frame::on_glass`], solved once a row instead of asked once a
/// pixel. The square's corners are a fifth of its pixels (1 - pi/4).
pub fn glass_span(y: i32) -> Option<(i32, i32)> {
    let d = WIDTH as i64;
    let dy = 2 * i64::from(y) - (d - 1);
    let left = d * d - dy * dy;
    if left < 0 {
        return None;
    }
    let mut half = (left as f64).sqrt() as i64;
    while half * half > left {
        half -= 1;
    }
    while (half + 1) * (half + 1) <= left {
        half += 1;
    }
    let x0 = (d - 1 - half + 1).div_euclid(2);
    let x1 = (d - 1 + half).div_euclid(2);
    (x0 <= x1).then_some((x0 as i32, x1 as i32))
}
