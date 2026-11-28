// REFERENCE CODE FOR THE REAL BOARD -- not compiled by this workspace.
// See board/README.md and docs/performance.md.
//
// The board's 8 MB of PSRAM at 80 MHz instead of esp-hal's default 40.
//
// `esp_alloc::psram_allocator!(p.PSRAM, esp_hal::psram)` with no config
// takes `PsramConfig::default()`, whose `ram_frequency` is
// `SpiRamFreq::Freq40m`. A renderer that streams its buffers out of PSRAM
// every frame gained 1 to 3 fps on the board from this one field. 120 MHz
// exists too; Espressif's flash/PSRAM guide advises against it, and it was
// not tried here.
//
// Two more settings that go with it live outside the code:
//
//   .cargo/config.toml
//     [env]
//     ESP_HAL_CONFIG_DATA_CACHE_LINE_SIZE = "64B"
//
//   64-byte data cache lines instead of 32: a small gain on the board, never a
//   loss, for code that walks PSRAM a row at a time. The cache sizes are
//   already esp-hal's maximum on the S3 (32 KB instruction, 64 KB data).
//
//   Cargo.toml
//     [profile.release]
//     opt-level = "s"
//     lto = "fat"
//     codegen-units = 1
//
//   "s" beat opt-level 2 on hot render code: the code runs from flash
//   through a 32 KB instruction cache, and smaller code misses it less.
//   Measure yours both ways on the board; the desktop cannot tell you.
//
// Written against esp-hal 1.2.2 (`unstable`, `psram`) and esp-alloc 0.11.0.

use esp_hal::psram::{PsramConfig, SpiRamFreq};

/// Internal RAM first, then PSRAM. Call once, early in `main`, before
/// anything allocates.
pub fn heaps(psram: esp_hal::peripherals::PSRAM<'static>) {
    // Internal SRAM for what must not live in PSRAM (DMA descriptors, the
    // radio's buffers -- see docs/wifi.md); size it against your stack.
    esp_alloc::heap_allocator!(size: 72 * 1024);

    esp_alloc::psram_allocator!(
        psram,
        esp_hal::psram,
        PsramConfig {
            ram_frequency: SpiRamFreq::Freq80m,
            ..Default::default()
        }
    );
}

// What to put where, once both heaps exist:
//
// - The frame's hot, small state (the canvas you draw into, a row's scratch)
//   in internal RAM: a plain `Vec` allocates there first while it has room.
// - Big, streamed buffers (a kept frame, a world cache) in PSRAM, read and
//   written in order, a row at a time, so each 64-byte line is used whole:
//
//     let kept: Vec<u16, _> = Vec::with_capacity_in(n, esp_alloc::ExternalMemory);
//
// - Never scatter single-pixel reads across a PSRAM buffer in a hot loop: a
//   miss costs a whole line over the SPI bus.
