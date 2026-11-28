// REFERENCE CODE FOR THE REAL BOARD -- not compiled by this workspace.
// See board/README.md and docs/performance.md.
//
// Fills and copies with the ESP32-S3's 128-bit PIE instructions.
//
// `slice.fill` on this chip is a scalar loop at about 8 cycles a 32-bit word.
// The S3's processor instruction extensions load and store 16 bytes at a time
// (`ee.vld.128.ip` / `ee.vst.128.ip`, which also advance the pointer). On the
// board a PIE loop filled a 10.6 KB buffer 5.3 times faster than `fill` and
// copied it about 20% faster than `copy_from_slice`, both with the buffer in
// cache. Measure your own buffer: from PSRAM the bus, not the loop, may be
// what you are waiting for.
//
// This file assembles for `xtensa-esp32s3-none-elf` with the `esp` toolchain
// (checked: the loop is `ee.vst.128.ip`, `addi`, `bnez`). It is a plain branch
// loop rather than `loopnez`, so it cannot collide with a hardware loop the
// compiler put around the call.
//
// Rules:
//
// - Both buffers 16-byte aligned. The instructions ignore the low four address
//   bits rather than fault, so a misaligned pointer silently writes the wrong
//   bytes. `Block` makes the alignment a type.
// - Task code only, never an interrupt handler: `xtensa-lx-rt` (0.23) turns
//   the coprocessors off on interrupt entry and does not save the Q registers.
// - If the first `ee.` instruction traps with a "coprocessor disabled"
//   exception, your runtime has left the PIE coprocessor off; set its bit in
//   `CPENABLE` once at boot.
// - Keep the scalar version, and a test that the two give the same bytes.
//
// Needs `#![feature(asm_experimental_arch)]` in the crate root (the `esp`
// toolchain is a nightly).

use core::arch::asm;

/// Sixteen bytes, aligned the way the 128-bit loads and stores need.
#[repr(C, align(16))]
#[derive(Copy, Clone)]
pub struct Block(pub [u32; 4]);

/// Fill `dst` with `word`, sixteen bytes a store.
pub fn fill_blocks(dst: &mut [Block], word: u32) {
    if dst.is_empty() {
        return;
    }
    let pattern = Block([word; 4]);
    // SAFETY: q0 is loaded from a local aligned block and stored to exactly
    // `dst.len()` aligned blocks inside `dst`; the pointer and count registers
    // are consumed by the loop and discarded.
    unsafe {
        asm!(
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

/// Copy `src` into `dst`, sixteen bytes a load and a store.
pub fn copy_blocks(dst: &mut [Block], src: &[Block]) {
    let n = dst.len().min(src.len());
    if n == 0 {
        return;
    }
    // SAFETY: both pointers are 16-byte aligned (the `Block` type) and the
    // loop touches `n` blocks of each, inside both slices.
    unsafe {
        asm!(
            "2:",
            "ee.vld.128.ip q0, {s}, 16",
            "ee.vst.128.ip q0, {d}, 16",
            "addi {n}, {n}, -1",
            "bnez {n}, 2b",
            s = inout(reg) src.as_ptr() => _,
            d = inout(reg) dst.as_mut_ptr() => _,
            n = inout(reg) n => _,
            options(nostack),
        );
    }
}
