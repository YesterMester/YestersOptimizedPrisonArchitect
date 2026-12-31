//! The systems of the prison that the game runs on its helper threads after every simulation.
//!
//! The main thread draws in the meantime and then waits until all of them are finished
//! (0x185390). The longest one decides how long it stands idle. In a large prison that was the
//! list "which object is in which sector" (0x6FEF60): it goes through all 38,000 objects on one
//! thread, in every frame. Objects only move in a simulation step, so while steps are spread
//! over several frames, one new list per step is enough. The lists hold object numbers, and
//! everyone who reads them checks whether the object still exists.

use super::*;
use core::sync::atomic::AtomicI64;

type FnSystem = unsafe extern "C" fn(usize, f32);
/// Milliseconds after which the list is made again even when no step has begun.
const LONGEST_MS: i64 = 500;

static ORIG: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
/// Microseconds per system in the current window, and how often the list was kept.
pub static SPENT: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
pub static KEPT: AtomicU32 = AtomicU32::new(0);
static LAST_SYSTEM: AtomicUsize = AtomicUsize::new(0);
static LAST_STEP: AtomicU32 = AtomicU32::new(0);
static LAST_TIME: AtomicI64 = AtomicI64::new(0);

unsafe fn run(index: usize, system: usize, seconds: f32) {
    let orig: FnSystem = core::mem::transmute(ORIG[index].load(Ordering::Relaxed));
    let start = read_qpc();
    orig(system, seconds);
    if QPC_FREQ > 0 {
        SPENT[index].fetch_add(((read_qpc() - start) * 1_000_000 / QPC_FREQ) as u32, Ordering::Relaxed);
    }
}

/// Runs at most once per frame, on one of the game's helper threads.
unsafe extern "C" fn hook_sector_lists(system: usize, seconds: f32) {
    let (step, now) = (lookups::step(), read_qpc());
    let fresh = steps::split()
        && LAST_SYSTEM.load(Ordering::Relaxed) == system
        && LAST_STEP.load(Ordering::Relaxed) == step
        && now - LAST_TIME.load(Ordering::Relaxed) < QPC_FREQ * LONGEST_MS / 1000;
    if fresh {
        KEPT.fetch_add(1, Ordering::Relaxed);
        return;
    }
    run(0, system, seconds);
    LAST_SYSTEM.store(system, Ordering::Relaxed);
    LAST_STEP.store(step, Ordering::Relaxed);
    LAST_TIME.store(now, Ordering::Relaxed);
}

unsafe extern "C" fn hook_a(system: usize, seconds: f32) {
    run(1, system, seconds);
}
unsafe extern "C" fn hook_b(system: usize, seconds: f32) {
    run(2, system, seconds);
}
unsafe extern "C" fn hook_c(system: usize, seconds: f32) {
    run(3, system, seconds);
}
unsafe extern "C" fn hook_d(system: usize, seconds: f32) {
    run(4, system, seconds);
}

/// The prison is being deleted; a new one may get the same address.
pub fn forget_world() {
    LAST_SYSTEM.store(0, Ordering::Relaxed);
}

pub unsafe fn install(base: usize, log: &mut LogBuf) {
    if CFG.sector_lists_per_step {
        let n = sim::detour(
            base + 0x6FEF60,
            &[
                0x40, 0x56, 0x57, 0x41, 0x54, 0x41, 0x56, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x30, 0x48, 0xC7, 0x44, 0x24,
                0x20, 0xFE, 0xFF, 0xFF, 0xFF,
            ],
            hook_sector_lists as *const () as usize,
            &ORIG[0],
        );
        log.push_bytes(if n == 1 {
            b"[OK]   sector_lists_per_step: the main thread no longer waits for them in every frame\n" as &[u8]
        } else {
            b"[SKIP] sector_lists_per_step: signature mismatch\n"
        });
    } else {
        log.push_bytes(b"[SKIP] sector_lists_per_step: disabled\n");
    }
    if !CFG.perf_stats {
        return;
    }
    // Only for the statistics.
    let others: [(usize, &[u8], unsafe extern "C" fn(usize, f32)); 4] = [
        (0x76CD70, &[0x40, 0x53, 0x48, 0x83, 0xEC, 0x40, 0x48, 0xC7, 0x44, 0x24, 0x20, 0xFE, 0xFF, 0xFF, 0xFF], hook_a),
        (
            0x64F520,
            &[0x48, 0x89, 0x4C, 0x24, 0x08, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57],
            hook_b,
        ),
        (
            0x5E4ED0,
            &[
                0x40, 0x56, 0x57, 0x41, 0x56, 0x48, 0x83, 0xEC, 0x40, 0x48, 0xC7, 0x44, 0x24, 0x20, 0xFE, 0xFF, 0xFF,
                0xFF,
            ],
            hook_c,
        ),
        (
            0x4F7780,
            &[
                0x48, 0x8B, 0xC4, 0x41, 0x54, 0x41, 0x56, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x50, 0x48, 0xC7, 0x40, 0xB8,
                0xFE, 0xFF, 0xFF, 0xFF,
            ],
            hook_d,
        ),
    ];
    for (i, &(place, start, hook)) in others.iter().enumerate() {
        sim::detour(base + place, start, hook as *const () as usize, &ORIG[i + 1]);
    }
}
