//! Which objects are on the screen: asked by several cores at once.
//!
//! In every frame one helper thread of the game goes through all objects of the prison (0x4295A0),
//! works out the box of each and compares it with the part of the map that the camera shows. In a
//! prison with 38,000 objects that took 6 to 7 ms per frame, and the main thread waited for it.
//! Usually about nine of ten objects are outside.
//!
//! The box function (0x7DA7D0) only reads. So the cores share the objects here, and the game's own
//! loop then only visits the objects that may be visible. Everything else about them is still
//! decided by the game. An object outside gets the same mark (`+0x14 = 0`) as from the game.

use super::*;

const BOX: usize = 0x7DA7D0;
const MOST: usize = 1 << 18;
const CHUNK: usize = 512;
/// Below this number of objects one core is as fast.
const WORTHWHILE: usize = 4096;

static BASE: AtomicUsize = AtomicUsize::new(0);
static mut MAYBE: *mut AtomicU64 = ptr::null_mut();
/// Objects covered by `MAYBE`; 0: the game's loop visits all of them.
static mut COUNT: usize = 0;
static mut CHECKING: usize = 0;
pub static CHECKED: AtomicU32 = AtomicU32::new(0);
pub static WRONG: AtomicU32 = AtomicU32::new(0);

struct Pass {
    renderer: usize,
    world: usize,
    view: [f32; 4], // left, top, right, bottom
    count: usize,
    next: AtomicUsize,
}

type FnBox = unsafe extern "C" fn(usize, *mut f32, *mut f32, *mut f32, *mut f32);

unsafe fn rd<T: Copy>(address: usize) -> T {
    ptr::read_unaligned(address as *const T)
}

unsafe fn check_part(_part: usize, _parts: usize, context: usize) {
    let pass = &*(context as *const Pass);
    let base = BASE.load(Ordering::Relaxed);
    let bounds: FnBox = core::mem::transmute(base + BOX);
    let (doors_y, doors_h): (f32, f32) = (rd(base + 0xB1C0AC), rd(base + 0xB1BA88));
    let used: *const u8 = rd(pass.world + 0x44C0);
    let objects: *const usize = rd(pass.world + 0x44B8);
    let drawn_used: *const u8 = rd(pass.renderer + 0x2C8);
    let drawn: *const usize = rd(pass.renderer + 0x2C0);
    let [left, top, right, bottom] = pass.view;
    loop {
        let from = pass.next.fetch_add(CHUNK, Ordering::Relaxed);
        if from >= pass.count {
            return;
        }
        let to = (from + CHUNK).min(pass.count);
        let mut bits = 0u64;
        for i in from..to {
            if i + 6 < to {
                let ahead = *objects.add(i + 6);
                core::arch::x86_64::_mm_prefetch::<3>((ahead + 0x40) as *const i8);
            }
            let maybe = if *used.add(i) == 0 {
                // Left over from a deleted object: the game's loop throws it away.
                *drawn_used.add(i) != 0
            } else if *drawn_used.add(i) == 0 {
                true
            } else {
                let object = *objects.add(i);
                let kind: i32 = rd(object + 0x40);
                if rd::<usize>(rd::<usize>(object) + 0xE8) != base + BOX || kind == 0x83 || kind == 0x6D {
                    true
                } else {
                    let (mut x, mut y, mut w, mut h) = (0f32, 0f32, 0f32, 0f32);
                    bounds(object, &mut x, &mut y, &mut w, &mut h);
                    if kind == 0x181 || kind == 0x182 {
                        y += doors_y;
                        h += doors_h;
                    }
                    let inside = x + w >= left && y + h >= top && !(x > right) && !(y > bottom);
                    if !inside {
                        ptr::write((*drawn.add(i) + 0x14) as *mut u8, 0);
                    }
                    inside
                }
            };
            bits |= (maybe as u64) << (i & 63);
            if i & 63 == 63 || i + 1 == to {
                (*MAYBE.add(i >> 6)).store(bits, Ordering::Relaxed);
                bits = 0;
            }
        }
    }
}

/// At the start of the game's loop. `view`: left, top, right, bottom in whole tiles.
unsafe extern "C" fn before_loop(renderer: usize, view: *const [i32; 4]) {
    COUNT = 0;
    CHECKING = 0;
    let app: usize = rd(BASE.load(Ordering::Relaxed) + 0xD57900);
    let world: usize = rd(app + 0x198);
    let count: i32 = rd(world + 0x44B4);
    if count < WORTHWHILE as i32 || count as usize > MOST || rd::<i32>(renderer + 0x2BC) < count {
        return;
    }
    let view = *view;
    let pass = Pass {
        renderer,
        world,
        view: [view[0] as f32, view[1] as f32, view[2] as f32, view[3] as f32],
        count: count as usize,
        next: AtomicUsize::new(0),
    };
    let threads = yp_ensure_init().clamp(1, 6);
    yp_run_parallel(check_part, &pass as *const Pass as usize, threads);
    if CFG.sim_verify {
        CHECKING = count as usize;
    } else {
        COUNT = count as usize;
    }
}

/// The next object from `index` on that the game's loop has to visit.
unsafe extern "C" fn next_visible(index: u32) -> u32 {
    let i = index as usize;
    if i - 1 < CHECKING {
        // The game has just decided about the object before.
        let renderer = rd::<usize>(BASE.load(Ordering::Relaxed) + 0xD57900) + 0x6B0;
        let used: *const u8 = rd(renderer + 0x2C8);
        let maybe = (*MAYBE.add((i - 1) >> 6)).load(Ordering::Relaxed) >> ((i - 1) & 63) & 1 != 0;
        CHECKED.fetch_add(1, Ordering::Relaxed);
        if !maybe && *used.add(i - 1) != 0 {
            let drawn: *const usize = rd(renderer + 0x2C0);
            WRONG.fetch_add((rd::<u8>(*drawn.add(i - 1) + 0x14) != 0) as u32, Ordering::Relaxed);
        }
    }
    if i >= COUNT {
        return index;
    }
    let words = (COUNT + 63) >> 6;
    let mut word = i >> 6;
    let mut bits = (*MAYBE.add(word)).load(Ordering::Relaxed) & (!0u64 << (i & 63));
    while bits == 0 {
        word += 1;
        if word >= words {
            return COUNT as u32;
        }
        bits = (*MAYBE.add(word)).load(Ordering::Relaxed);
    }
    ((word << 6) + bits.trailing_zeros() as usize) as u32
}

unsafe extern "C" {
    fn yester_view();
    fn yester_visible();
}

static APP: AtomicUsize = AtomicUsize::new(0);
static LOOP: AtomicUsize = AtomicUsize::new(0);
static LOOP_TEST: AtomicUsize = AtomicUsize::new(0);

// Both replace whole instructions inside 0x4295A0. rsi = renderer, r9d = 0 at the first one.
// The loop index is in r12d and [rsp+0x30], and again with 64 bits in r14 and [rsp+0x50].
core::arch::global_asm!(
    ".globl yester_view",
    "yester_view:",
    "mov r12d, r9d",
    "mov [rsp+0x30], r9d",
    "mov rcx, rsi",
    "lea rdx, [rsp+0x3C]",
    "sub rsp, 0x20",
    "call {before}",
    "add rsp, 0x20",
    "xor r9d, r9d",
    "mov rax, [rip + {app}]",
    "mov rax, [rax]",
    "jmp qword ptr [rip + {start}]",
    ".globl yester_visible",
    "yester_visible:",
    "lea ecx, [r12+1]",
    "sub rsp, 0x20",
    "call {next}",
    "add rsp, 0x20",
    "mov r12d, eax",
    "mov [rsp+0x30], eax",
    "mov r14d, eax",
    "mov [rsp+0x50], r14",
    "jmp qword ptr [rip + {test}]",
    before = sym before_loop,
    next = sym next_visible,
    app = sym APP,
    start = sym LOOP,
    test = sym LOOP_TEST,
);

unsafe fn jump(place: usize, length: usize, to: usize) -> bool {
    let mut code = [0x90u8; 16];
    code[..6].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
    code[6..14].copy_from_slice(&(to as u64).to_le_bytes());
    write_code_bytes(place, &code[..length])
}

pub unsafe fn install(base: usize, log: &mut LogBuf) {
    if !CFG.visible_parallel {
        log.push_bytes(b"[SKIP] visible_parallel: disabled\n");
        return;
    }
    BASE.store(base, Ordering::Release);
    APP.store(base + 0xD57900, Ordering::Release);
    LOOP.store(base + 0x4299B5, Ordering::Release);
    LOOP_TEST.store(base + 0x42A15D, Ordering::Release);
    MAYBE = VirtualAlloc(ptr::null_mut(), MOST / 8, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE).cast();
    let known = !MAYBE.is_null()
        && check_bytes(
            base + 0x4299A6,
            &[0x45, 0x8B, 0xE1, 0x44, 0x89, 0x4C, 0x24, 0x30, 0x48, 0x8B, 0x05, 0x4B, 0xDF, 0x92, 0x00],
        )
        && check_bytes(
            base + 0x42A14D,
            &[0x41, 0xFF, 0xC4, 0x44, 0x89, 0x64, 0x24, 0x30, 0x49, 0xFF, 0xC6, 0x4C, 0x89, 0x74, 0x24, 0x50],
        )
        // The box function, and how the loop compares its result with the view.
        && check_bytes(base + BOX, &[0xE9, 0x3B, 0xFE, 0xFF, 0xFF])
        && check_bytes(base + 0x429AF1, &[0xFF, 0x90, 0xE8, 0x00, 0x00, 0x00])
        && check_bytes(base + 0x429B71, &[0x41, 0x80, 0x7D, 0x6D, 0x00]);
    let done = known
        && jump(base + 0x42A14D, 16, yester_visible as *const () as usize)
        && jump(base + 0x4299A6, 15, yester_view as *const () as usize);
    log.push_bytes(if done {
        b"[OK]   visible_parallel: all cores look for the objects on the screen\n" as &[u8]
    } else {
        b"[SKIP] visible_parallel: signature mismatch\n"
    });
}
