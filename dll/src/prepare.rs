//! Answers that the other cores prepare while the picture is drawn.
//!
//! People change shared data while they decide what to do, so the game's decisions cannot run on
//! several cores at once. But while the game draws, nothing changes in the prison: every core
//! may read it. In that time the helpers here answer the questions that the next part of the
//! step is going to ask, and the main thread finds the answers ready.
//!
//! * Which questions come next is known from the previous step: people ask for almost the same
//!   things in every step, in the same order.
//! * Helpers call the game's own reading functions and write only into tables of this patch.
//! * They run only inside the game's draw function (0x185CB0) and have stopped when it returns.
//! * The number of helpers follows the processor: half of its threads, at most 12.

use super::*;

const MAX_THREADS: usize = 12;
const CHUNK: usize = 16;
/// Fewer answers than this are not worth waking anybody.
const WORTHWHILE: usize = 1000;

/// Table index of the object that the step works on, written by `yester_ahead_objects`.
pub static PROGRESS: AtomicU32 = AtomicU32::new(0);
static RUN: AtomicBool = AtomicBool::new(false);
static HOLDS: AtomicU32 = AtomicU32::new(0);
static BUSY: [AtomicBool; MAX_THREADS] = [const { AtomicBool::new(false) }; MAX_THREADS];
static WAKE: [AtomicUsize; MAX_THREADS] = [const { AtomicUsize::new(0) }; MAX_THREADS];
static THREADS: AtomicUsize = AtomicUsize::new(0);
static NEXT: AtomicUsize = AtomicUsize::new(0);
static END: AtomicUsize = AtomicUsize::new(0);
static mut STARTED: bool = false;
pub static PREPARED: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn helper(param: *mut c_void) -> u32 {
    let me = param as usize;
    let wait: FnWaitForSingleObject = core::mem::transmute(FP_WAIT_SINGLE.load(Ordering::Relaxed));
    loop {
        wait(WAKE[me].load(Ordering::Relaxed), 1000);
        BUSY[me].store(true, Ordering::SeqCst);
        while RUN.load(Ordering::SeqCst) {
            let end = END.load(Ordering::Relaxed);
            let from = NEXT.fetch_add(CHUNK, Ordering::Relaxed);
            if from >= end {
                break;
            }
            let to = (from + CHUNK).min(end);
            for i in from..to {
                lookups::prepare_tile(i);
            }
            PREPARED.fetch_add((to - from) as u32, Ordering::Relaxed);
        }
        BUSY[me].store(false, Ordering::SeqCst);
    }
}

/// No helper reads anything when this returns.
pub unsafe fn stand_still() {
    RUN.store(false, Ordering::SeqCst);
    for busy in &BUSY[..THREADS.load(Ordering::Relaxed)] {
        while busy.load(Ordering::SeqCst) {
            core::hint::spin_loop();
        }
    }
}

/// Around giving memory back to the system, on any thread.
pub unsafe fn hold() {
    HOLDS.fetch_add(1, Ordering::SeqCst);
    stand_still();
}

pub unsafe fn release() {
    HOLDS.fetch_sub(1, Ordering::SeqCst);
}

unsafe fn open() {
    let (from, to) = lookups::next_questions();
    if to < from + WORTHWHILE || !start_threads() {
        return;
    }
    stand_still();
    NEXT.store(from, Ordering::Relaxed);
    END.store(to, Ordering::Relaxed);
    RUN.store(true, Ordering::SeqCst);
    if HOLDS.load(Ordering::SeqCst) != 0 {
        stand_still();
        return;
    }
    let set: FnSetEvent = core::mem::transmute(FP_SET_EVENT.load(Ordering::Relaxed));
    for wake in &WAKE[..THREADS.load(Ordering::Relaxed)] {
        set(wake.load(Ordering::Relaxed));
    }
}

type FnDraw = unsafe extern "C" fn(usize, usize, usize, usize) -> usize;
static ORIG_DRAW: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn hook_draw(app: usize, b: usize, c: usize, d: usize) -> usize {
    let orig: FnDraw = core::mem::transmute(ORIG_DRAW.load(Ordering::Relaxed));
    let start = read_qpc();
    open();
    // Deleting a prison inside the draw function would stop the helpers first (`forget_world`).
    let result = orig(app, b, c, d);
    stand_still();
    clock::add(clock::DRAW, start);
    result
}

unsafe fn start_threads() -> bool {
    if STARTED {
        return THREADS.load(Ordering::Relaxed) != 0;
    }
    STARTED = true;
    // The pool of the renderer also looks up the system functions for events.
    if yp_ensure_init() < 2 {
        return false;
    }
    let mut name = [0u16; 13];
    for (to, from) in name.iter_mut().zip(b"kernel32.dll") {
        *to = *from as u16;
    }
    let k32 = GetModuleHandleW(name.as_ptr());
    let create_thread = GetProcAddress(k32, b"CreateThread\0".as_ptr()) as usize;
    let create_event = GetProcAddress(k32, b"CreateEventA\0".as_ptr()) as usize;
    if create_thread == 0 || create_event == 0 {
        return false;
    }
    let create_thread: FnCreateThread = core::mem::transmute(create_thread);
    let create_event: FnCreateEventA = core::mem::transmute(create_event);
    let (_, logical) = detect_cpu_topology();
    let wanted = if CFG.prepare_threads == AUTOMATIC { logical / 2 } else { CFG.prepare_threads };
    let mut threads = 0;
    for me in 0..(wanted as usize).clamp(1, MAX_THREADS) {
        let event = create_event(ptr::null(), 0, 0, ptr::null());
        if event == 0 {
            break;
        }
        WAKE[me].store(event, Ordering::Release);
        let mut id = 0u32;
        let handle = create_thread(ptr::null(), 0, helper, me as *mut c_void, 0, &mut id);
        if handle == 0 {
            break;
        }
        CloseHandle(handle);
        threads += 1;
        THREADS.store(threads, Ordering::Release);
    }
    threads != 0
}

pub const AUTOMATIC: u32 = 255;

pub unsafe fn install(base: usize, log: &mut LogBuf) {
    if CFG.prepare_threads == 0 || !CFG.step_lookups || !steps::ready() {
        log.push_bytes(b"[SKIP] prepare_threads: disabled\n");
        return;
    }
    let n = sim::detour(
        base + 0x185CB0,
        &[
            0x48, 0x8B, 0xC4, 0x48, 0x89, 0x48, 0x08, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
            0x57,
        ],
        hook_draw as *const () as usize,
        &ORIG_DRAW,
    );
    log.push_bytes(if n == 1 {
        b"[OK]   prepare_threads: other cores prepare the next part of a step while the game draws\n" as &[u8]
    } else {
        b"[SKIP] prepare_threads: signature mismatch\n"
    });
}
