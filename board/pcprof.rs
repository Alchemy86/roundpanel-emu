// REFERENCE CODE FOR THE REAL BOARD -- not compiled by this workspace.
// See board/README.md and docs/performance.md.
//
// A sampling profiler for core 0, run on core 1.
//
// The S3's assist-debug block records each core's program counter, and core 1
// can read core 0's at any moment without stopping it. Read it whenever core 1
// would otherwise wait (its idle spin, a DMA in flight), count each sample in
// a bucket of code, and print the fullest buckets every few seconds.
// `board/pc-prof.py LOG ELF` turns the addresses back into function names.
//
// It is the tool that told us where a frame went on the board. A host
// profiler of the same code ranked the work differently: the host is a 64-bit
// machine at opt-level 3, it does not pay for the ROM's 64-bit divide, the
// uninlined array copies or a 32 KB instruction cache, and the board does.
//
// What to know when reading it:
//
// - Samples are taken when core 1 is free, so they lean towards whatever core
//   0 does while core 1 waits. Read it as where core 0's time goes, not as an
//   exact split. If core 1 also draws, profile a build where it does not.
// - Samples outside the app's own code are the ROM: the 64-bit divides,
//   `memcpy`, `memset`. Their total is the most removing them could save.
// - Leave it out of the build you measure frame rates with.
//
// Register addresses from the ESP32-S3 Technical Reference Manual
// (assist-debug, and the system clock/reset registers); written against
// esp-hal 1.2.2 and esp-alloc 0.11.0.

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

const ASSIST_DEBUG: usize = 0x600c_e000;
const CORE_0_RCD_EN: usize = ASSIST_DEBUG + 0x48;
const CORE_0_RCD_RECORDING: usize = ASSIST_DEBUG + 0x4c;
const CORE_0_RCD_PDEBUGPC: usize = ASSIST_DEBUG + 0x5c;
const SYSTEM_CPU_PERI_CLK_EN: usize = 0x600c_0008;
const SYSTEM_CPU_PERI_RST_EN: usize = 0x600c_000c;
const ASSIST_DEBUG_BIT: u32 = 1 << 6;

/// Code mapped from flash, then IRAM.
const FLASH: (u32, u32) = (0x4200_0000, 0x4280_0000);
const IRAM: (u32, u32) = (0x4037_0000, 0x403e_0000);
/// 32-byte buckets: fine enough to name a function, coarse enough to fit.
const SHIFT: u32 = 5;
const FLASH_N: usize = ((FLASH.1 - FLASH.0) >> SHIFT) as usize;
const BUCKETS: usize = FLASH_N + ((IRAM.1 - IRAM.0) >> SHIFT) as usize;

/// About 1.1 MB of counters: allocate them in PSRAM.
static TABLE: AtomicU32 = AtomicU32::new(0);

fn table() -> Option<&'static [AtomicU32]> {
    let p = TABLE.load(Relaxed) as *const AtomicU32;
    // SAFETY: set once by `start` from a leaked allocation of BUCKETS atomics.
    (!p.is_null()).then(|| unsafe { core::slice::from_raw_parts(p, BUCKETS) })
}

/// Turn the PC record on and make the buckets. Once, at boot, on core 0.
pub fn start() {
    // SAFETY: the assist-debug block's clock and reset bits and its record
    // enables; nothing else in the firmware may use the block.
    unsafe {
        let clk = SYSTEM_CPU_PERI_CLK_EN as *mut u32;
        clk.write_volatile(clk.read_volatile() | ASSIST_DEBUG_BIT);
        let rst = SYSTEM_CPU_PERI_RST_EN as *mut u32;
        rst.write_volatile(rst.read_volatile() & !ASSIST_DEBUG_BIT);
        (CORE_0_RCD_EN as *mut u32).write_volatile(1);
        (CORE_0_RCD_RECORDING as *mut u32).write_volatile(1);
    }
    let mut v = allocator_api2::vec::Vec::with_capacity_in(BUCKETS, esp_alloc::ExternalMemory);
    v.resize_with(BUCKETS, || AtomicU32::new(0));
    let leaked = allocator_api2::boxed::Box::leak(v.into_boxed_slice());
    TABLE.store(leaked.as_ptr() as u32, Relaxed);
}

/// One sample of core 0's program counter. Call from core 1 whenever it
/// would otherwise spin.
#[inline(always)]
pub fn sample() {
    let Some(t) = table() else { return };
    // SAFETY: a read-only status register.
    let pc = unsafe { (CORE_0_RCD_PDEBUGPC as *const u32).read_volatile() };
    let i = if (FLASH.0..FLASH.1).contains(&pc) {
        ((pc - FLASH.0) >> SHIFT) as usize
    } else if (IRAM.0..IRAM.1).contains(&pc) {
        FLASH_N + ((pc - IRAM.0) >> SHIFT) as usize
    } else {
        return;
    };
    t[i].fetch_add(1, Relaxed);
}

/// Print the `top` fullest buckets as `rp-prof: ADDR N` and empty the table.
/// Call from the frame loop every few seconds, between `echo mark` lines
/// from your drive script so the profile can be cut by place.
pub fn dump(top: usize) {
    let Some(t) = table() else { return };
    let mut best: heapless::Vec<(u32, usize), 64> = heapless::Vec::new();
    for _ in 0..top.min(64) {
        let (mut at, mut n) = (usize::MAX, 0u32);
        for (i, c) in t.iter().enumerate() {
            let v = c.load(Relaxed);
            if v > n && !best.iter().any(|&(_, j)| j == i) {
                (at, n) = (i, v);
            }
        }
        if n == 0 {
            break;
        }
        let _ = best.push((n, at));
    }
    for &(n, i) in &best {
        let addr = if i < FLASH_N {
            FLASH.0 + ((i as u32) << SHIFT)
        } else {
            IRAM.0 + (((i - FLASH_N) as u32) << SHIFT)
        };
        esp_println::println!("rp-prof: {addr:08x} {n}");
    }
    t.iter().for_each(|c| c.store(0, Relaxed));
}
