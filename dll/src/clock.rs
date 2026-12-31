//! Where the time of a frame goes, for the statistics only (`perf_stats=1`).
//!
//! After the simulation, the main thread hands jobs to the game's helper threads: preparing the
//! picture (0x4295A0) and the systems of the prison such as heat, water and paths (0x1851C0).
//! While drawing, it waits for both (0x160030).

use super::*;

/// Microseconds in the current window, in this order: draw function, buffer swap, sound,
/// waiting for the prepared picture, waiting for the systems, preparing the picture, systems.
pub static SPENT: [AtomicU32; 7] = [const { AtomicU32::new(0) }; 7];
pub const DRAW: usize = 0;
pub const SWAP: usize = 1;
pub const SOUND: usize = 2;
const WAIT_PICTURE: usize = 3;
const WAIT_SYSTEMS: usize = 4;
const PICTURE: usize = 5;
const SYSTEMS: usize = 6;

pub unsafe fn add(what: usize, start: i64) {
    if QPC_FREQ > 0 {
        SPENT[what].fetch_add(((read_qpc() - start) * 1_000_000 / QPC_FREQ) as u32, Ordering::Relaxed);
    }
}

static ORIG_WAIT: AtomicUsize = AtomicUsize::new(0);
static ORIG_PICTURE: AtomicUsize = AtomicUsize::new(0);
static ORIG_SYSTEMS: AtomicUsize = AtomicUsize::new(0);
static ORIG_SWAP: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn hook_wait(group: usize) {
    let orig: unsafe extern "C" fn(usize) = core::mem::transmute(ORIG_WAIT.load(Ordering::Relaxed));
    let start = read_qpc();
    orig(group);
    let app = ptr::read((EXE_BASE.load(Ordering::Relaxed) + 0xD57900) as *const usize);
    if group == app + 0x3B40 {
        add(WAIT_SYSTEMS, start);
    } else if group == app + 0x6B0 + 0x2E8 {
        add(WAIT_PICTURE, start);
    }
}

unsafe extern "C" fn hook_picture(a: usize, b: usize, c: usize, d: usize) -> usize {
    let orig: unsafe extern "C" fn(usize, usize, usize, usize) -> usize =
        core::mem::transmute(ORIG_PICTURE.load(Ordering::Relaxed));
    let start = read_qpc();
    let result = orig(a, b, c, d);
    add(PICTURE, start);
    result
}

unsafe extern "C" fn hook_systems(app: usize, b: f32, c: f32, d: usize) -> usize {
    let orig: unsafe extern "C" fn(usize, f32, f32, usize) -> usize =
        core::mem::transmute(ORIG_SYSTEMS.load(Ordering::Relaxed));
    let start = read_qpc();
    let result = orig(app, b, c, d);
    add(SYSTEMS, start);
    result
}

unsafe extern "system" fn hook_swap(window: usize) -> i32 {
    let orig: unsafe extern "system" fn(usize) -> i32 = core::mem::transmute(ORIG_SWAP.load(Ordering::Relaxed));
    let start = read_qpc();
    let result = orig(window);
    add(SWAP, start);
    result
}

pub unsafe fn install(base: usize) {
    if !CFG.perf_stats {
        return;
    }
    sim::detour(
        base + 0x160030,
        &[0x40, 0x57, 0x48, 0x83, 0xEC, 0x30, 0x48, 0xC7, 0x44, 0x24, 0x20, 0xFE, 0xFF, 0xFF, 0xFF],
        hook_wait as *const () as usize,
        &ORIG_WAIT,
    );
    sim::detour(
        base + 0x4295A0,
        &[
            0x48, 0x8B, 0xC4, 0x48, 0x89, 0x48, 0x08, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
            0x57,
        ],
        hook_picture as *const () as usize,
        &ORIG_PICTURE,
    );
    sim::detour(
        base + 0x1851C0,
        &[0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x89, 0x98, 0x01, 0x00, 0x00, 0x48, 0x85, 0xC9],
        hook_systems as *const () as usize,
        &ORIG_SYSTEMS,
    );
    let swap = base + 0xA45140;
    let original = ptr::read(swap as *const usize);
    if original != 0 {
        ORIG_SWAP.store(original, Ordering::Release);
        write_code_bytes(swap, &(hook_swap as *const () as u64).to_le_bytes());
    }
}
