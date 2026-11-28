//! The 32-bit divides held to the 64-bit ones they replace.
//!
//! A narrowed divide is only worth landing with this test beside it: random
//! pairs across every width, plus the edges where a value stops fitting.

#[path = "../examples/common/narrow.rs"]
mod narrow;

use narrow::{div_euclid_i64, div_u64, Divides};

fn rng(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

#[test]
fn an_unsigned_divide_in_32_bits_is_the_divide_in_64() {
    let mut s = 0x9e37_79b9_7f4a_7c15;
    let mut count = Divides::default();
    for _ in 0..2_000_000 {
        let n = rng(&mut s) >> (rng(&mut s) % 64);
        let d = (rng(&mut s) >> (rng(&mut s) % 64)).max(1);
        assert_eq!(div_u64(n, d, &mut count), n / d, "{n} / {d}");
    }
    assert!(count.narrow > 0 && count.wide > 0, "{count:?}");
    let edges = [
        0,
        1,
        2,
        u64::from(u32::MAX) - 1,
        u64::from(u32::MAX),
        1 << 32,
        u64::MAX,
    ];
    for &n in &edges {
        for &d in edges.iter().filter(|&&d| d > 0) {
            assert_eq!(div_u64(n, d, &mut count), n / d, "{n} / {d}");
        }
    }
}

#[test]
fn a_euclidean_divide_in_32_bits_is_the_divide_in_64() {
    let mut s = 0x2545_f491_4f6c_dd1d;
    let mut count = Divides::default();
    for _ in 0..2_000_000 {
        let n = (rng(&mut s) as i64) >> (rng(&mut s) % 64);
        let d = ((rng(&mut s) >> 1) as i64 >> (rng(&mut s) % 63)).max(1);
        assert_eq!(
            div_euclid_i64(n, d, &mut count),
            n.div_euclid(d),
            "{n} / {d}"
        );
    }
    assert!(count.narrow > 0 && count.wide > 0, "{count:?}");
    let ns = [
        i64::MIN,
        i64::from(i32::MIN) - 1,
        i64::from(i32::MIN),
        -7,
        -1,
        0,
        1,
        7,
        i64::from(i32::MAX),
        i64::from(i32::MAX) + 1,
        i64::MAX,
    ];
    let ds = [
        1,
        2,
        7,
        i64::from(i32::MAX),
        i64::from(i32::MAX) + 1,
        i64::MAX,
    ];
    for &n in &ns {
        for &d in &ds {
            assert_eq!(
                div_euclid_i64(n, d, &mut count),
                n.div_euclid(d),
                "{n} / {d}"
            );
        }
    }
}
