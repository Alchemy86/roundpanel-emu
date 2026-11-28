//! A 64-bit divide done in 32 bits whenever the operands allow it.
//!
//! On the ESP32-S3 a 32-bit divide is one instruction (`quou` / `quos`). A
//! 64-bit divide is a call into the ROM (`__udivdi3` / `__divdi3`), measured at
//! about 0.74 us a call on the board -- roughly 180 cycles at 240 MHz. A desktop
//! does both in hardware, so a frame full of `i64` divides is fast here and slow
//! there.
//!
//! The fix is not to give up the range. Keep the 64-bit type, test whether this
//! particular pair fits, and take the 32-bit path when it does. The answer is
//! the same by construction, and `roundpanel/tests/narrow.rs` holds it to the
//! wide divide over millions of random pairs and the edges anyway, which is the
//! part that makes the change safe to land.
//!
//! The test is two compares; it pays wherever most operands are small, which is
//! the usual shape (a row's depth, a pixel's offset). Count both paths, as
//! [`Divides`] does, so you know how often the wide one is still taken.

/// How many divides a frame did, and how many of them needed 64 bits.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Divides {
    pub narrow: u64,
    pub wide: u64,
}

/// `n / d` for unsigned operands, in 32 bits when both fit.
#[inline]
pub fn div_u64(n: u64, d: u64, count: &mut Divides) -> u64 {
    if (n | d) >> 32 == 0 {
        count.narrow += 1;
        u64::from(n as u32 / d as u32)
    } else {
        count.wide += 1;
        n / d
    }
}

/// `n.div_euclid(d)` for a positive divisor, in 32 bits when both fit.
///
/// `i32::div_euclid` and `i64::div_euclid` agree for every pair that fits in
/// an `i32` with `d > 0` (the one 32-bit overflow, `i32::MIN / -1`, needs a
/// negative divisor). Euclidean rather than truncating so negative offsets
/// floor, which is what a screen coordinate wants.
#[inline]
pub fn div_euclid_i64(n: i64, d: i64, count: &mut Divides) -> i64 {
    debug_assert!(d > 0);
    if i32::try_from(n).is_ok() && i32::try_from(d).is_ok() {
        count.narrow += 1;
        i64::from((n as i32).div_euclid(d as i32))
    } else {
        count.wide += 1;
        n.div_euclid(d)
    }
}
