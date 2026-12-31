//! Spreads a heavy simulation step over several frames.
//!
//! The game runs one simulation step per frame and draws nothing until it is finished. In a
//! prison with 5,000 characters a step takes about 200 ms, so the whole game ran at 3-4 FPS.
//! Here the step runs on a stack of its own. When its share of the frame is used up it is
//! paused, the game handles input and draws, and the next frame continues the step.
//!
//! * Everything stays on the game's main thread, so nothing runs at the same time.
//! * A step only pauses between two objects or between two systems, never inside one. The
//!   game's own loop already copes with objects that appear or disappear between two objects.
//! * A paused step is finished before the game saves, and dropped when its world is deleted.
//! * A step that fits into its share is not paused at all.
//!
//! An overloaded game also simulates less time than has passed: a step covers 0.1 s at normal
//! speed however long it took. The time that passes while a step is spread out is collected
//! here, up to the 0.2 s per step that the game itself uses at its highest speed.
//!
//! Six systems inside a step (fog of war, light, weather, riot level and two timers) do not use
//! the time of the step but the length of the last frame, because the game runs one step per
//! frame. While a step runs, that clock shows the time of all frames since the previous step.

use super::*;

const STACK_SIZE: usize = 8 << 20;
/// What `yester_switch` puts on the stack: 8 registers, 10 vector registers, 3 stack limits.
const SAVED: usize = 8 * 8 + 168 + 3 * 8;
const NEVER: i64 = i64::MAX;
/// Length of the last frame in seconds (f64), written once per frame.
const FRAME_CLOCK: usize = 0xD57870;
/// The fog of war: its update, its place in the prison, "is on" and the time it has collected.
const FOG: usize = 0x75C070;
const FOG_SYSTEM: usize = 0x15C0;
const FOG_ON: usize = 0x60;
const FOG_TIME: usize = 0x38;

/// Counters that the step clears and then counts up again while it goes through the objects.
/// The rest of the game must see the finished numbers of the previous step.
const COUNTERS: [(usize, usize); 3] = [(0x4618, 1), (0x4664, 0x3C), (0x46D4, 8)];
const COUNTER_BYTES: usize = 1 + 0x3C + 8;

#[derive(Copy, Clone, PartialEq)]
enum At {
    Objects, // between two objects
    Systems, // between two systems
    Save,    // the game is about to save
}

/// A place in the game's code where a step may pause. The first field is read by the
/// assembly code below.
#[repr(C)]
struct Site {
    target: usize,
    at: At,
}

struct Step {
    stack: usize,
    own_rsp: usize,  // the step, while it is paused
    main_rsp: usize, // the rest of the game, while the step runs
    thread: u32,
    world: usize,
    dt: f32,
    waiting: f32, // time that no step has covered yet
    clock: f64,   // length of all frames since the previous step
    fog: f64,     // the same as the fog of war counts it
    next_clock: f64,
    next_fog: f64,
    started: bool,
    running: bool,
    deadline: i64,
    objects: u32,
    in_objects: bool,
    finished: [u8; COUNTER_BYTES],
    partial: [u8; COUNTER_BYTES],
    entered: i64, // when the last frame reached the simulation
    left: i64,  // when the step last gave control back
    other: i64, // usual time of a frame without the simulation
    spent: i64,
    cost: f32,   // computing time per second of game time
    whole: f32,  // computing time of a whole step in seconds
    demand: f32, // seconds of game time the game asks for per second
    slices: u32,
    split: bool, // the last step did not fit into one frame
}

static mut STEP: Step = Step {
    stack: 0,
    own_rsp: 0,
    main_rsp: 0,
    thread: 0,
    world: 0,
    dt: 0.0,
    waiting: 0.0,
    clock: 0.0,
    fog: 0.0,
    next_clock: 0.0,
    next_fog: 0.0,
    started: false,
    running: false,
    deadline: 0,
    objects: 0,
    in_objects: false,
    finished: [0; COUNTER_BYTES],
    partial: [0; COUNTER_BYTES],
    entered: 0,
    left: 0,
    other: 0,
    spent: 0,
    cost: 0.0,
    whole: 0.0,
    demand: 1.0,
    slices: 0,
    split: false,
};
static mut SITES: [Site; 16] = [const { Site { target: 0, at: At::Systems } }; 16];
static mut SITE_COUNT: usize = 0;
static mut READY: bool = false;
static mut LABELS: bool = false;
/// For the statistics: parts of steps, and the longest one.
pub static mut SLICES: u32 = 0;
pub static mut LONGEST_SLICE: i64 = 0;
pub static mut DROPPED: u32 = 0;

unsafe extern "C" {
    fn yester_switch(save_rsp: *mut usize, new_rsp: usize);
    fn yester_site();
    fn yester_start();
}

// yester_switch: keeps what a Windows function must preserve, and the stack limits of the
// thread, then continues on the other stack.
// yester_site: runs `reached` in front of a call or function without disturbing its arguments.
core::arch::global_asm!(
    ".globl yester_switch",
    "yester_switch:",
    "push rbp", "push rbx", "push rdi", "push rsi", "push r12", "push r13", "push r14", "push r15",
    "sub rsp, 168",
    "movaps [rsp], xmm6", "movaps [rsp+16], xmm7", "movaps [rsp+32], xmm8", "movaps [rsp+48], xmm9",
    "movaps [rsp+64], xmm10", "movaps [rsp+80], xmm11", "movaps [rsp+96], xmm12",
    "movaps [rsp+112], xmm13", "movaps [rsp+128], xmm14", "movaps [rsp+144], xmm15",
    "push qword ptr gs:[0x8]", "push qword ptr gs:[0x10]", "push qword ptr gs:[0x1478]",
    "mov [rcx], rsp",
    "mov rsp, rdx",
    "pop qword ptr gs:[0x1478]", "pop qword ptr gs:[0x10]", "pop qword ptr gs:[0x8]",
    "movaps xmm6, [rsp]", "movaps xmm7, [rsp+16]", "movaps xmm8, [rsp+32]", "movaps xmm9, [rsp+48]",
    "movaps xmm10, [rsp+64]", "movaps xmm11, [rsp+80]", "movaps xmm12, [rsp+96]",
    "movaps xmm13, [rsp+112]", "movaps xmm14, [rsp+128]", "movaps xmm15, [rsp+144]",
    "add rsp, 168",
    "pop r15", "pop r14", "pop r13", "pop r12", "pop rsi", "pop rdi", "pop rbx", "pop rbp",
    "ret",
    ".globl yester_site",
    "yester_site:",
    "sub rsp, 0x88",
    "mov [rsp+0x20], rcx", "mov [rsp+0x28], rdx", "mov [rsp+0x30], r8", "mov [rsp+0x38], r9",
    "movups [rsp+0x40], xmm0", "movups [rsp+0x50], xmm1", "movups [rsp+0x60], xmm2",
    "movups [rsp+0x70], xmm3", "mov [rsp+0x80], r11",
    "mov rcx, r11",
    "call {reached}",
    "mov rcx, [rsp+0x20]", "mov rdx, [rsp+0x28]", "mov r8, [rsp+0x30]", "mov r9, [rsp+0x38]",
    "movups xmm0, [rsp+0x40]", "movups xmm1, [rsp+0x50]", "movups xmm2, [rsp+0x60]",
    "movups xmm3, [rsp+0x70]", "mov r11, [rsp+0x80]",
    "add rsp, 0x88",
    "jmp qword ptr [r11]",
    // The stack is 16-byte aligned here, as in front of any call.
    ".globl yester_start",
    "yester_start:",
    "sub rsp, 32",
    "call {run_steps}",
    "int3",
    reached = sym reached,
    run_steps = sym run_steps,
);

#[inline(always)]
unsafe fn step() -> &'static mut Step {
    &mut *(&raw mut STEP)
}

unsafe fn copy_counters(world: usize, bytes: *mut u8, to_world: bool) {
    let mut at = 0;
    for (offset, len) in COUNTERS {
        let game = (world + offset) as *mut u8;
        if to_world {
            ptr::copy_nonoverlapping(bytes.add(at), game, len);
        } else {
            ptr::copy_nonoverlapping(game, bytes.add(at), len);
        }
        at += len;
    }
}

/// First code on the step's own stack.
unsafe extern "C" fn run_steps() -> ! {
    loop {
        let orig: FnWorldUpdate = core::mem::transmute(ORIG_WORLD_UPDATE.load(Ordering::Relaxed));
        let (world, dt) = (step().world, step().dt);
        orig(world as *mut c_void, dt);
        step().started = false;
        yester_switch(&raw mut STEP.own_rsp, step().main_rsp);
    }
}

/// Puts the step's stack into the state `yester_switch` leaves behind, about to return to
/// `yester_start`.
unsafe fn reset_stack() {
    let s = step();
    let low = s.stack + 0x1_0000; // the lowest 64 KB stay without access, as a guard
    let top = s.stack + STACK_SIZE;
    let entry = top - 72; // like every return address, 8 above a multiple of 16
    let rsp = entry - SAVED;
    ptr::write_bytes(rsp as *mut u8, 0, top - rsp);
    *(entry as *mut usize) = yester_start as *const () as usize;
    *(rsp as *mut [usize; 3]) = [s.stack, low, top];
    s.own_rsp = rsp;
}

/// Lets the step run until it pauses or is finished.
unsafe fn continue_step(deadline: i64) {
    let s = step();
    let start = read_qpc();
    if s.in_objects {
        copy_counters(s.world, (&raw mut s.partial).cast(), true);
        s.in_objects = false;
    }
    s.deadline = deadline;
    s.running = true;
    enter_simulation(s.world);
    let clock = (EXE_BASE.load(Ordering::Relaxed) + FRAME_CLOCK) as *mut f64;
    let frame = *clock;
    *clock = s.clock;
    yester_switch(&raw mut STEP.main_rsp, s.own_rsp);
    *clock = frame;
    let s = step();
    s.running = false;
    leave_simulation();
    let end = read_qpc();
    s.left = end;
    s.spent += end - start;
    s.slices += 1;
    SLICES += 1;
    LONGEST_SLICE = (*(&raw const LONGEST_SLICE)).max(end - start);
    if s.started {
        s.split = true;
    } else {
        if s.dt > 0.0 {
            let cost = s.spent as f32 / QPC_FREQ as f32 / s.dt;
            s.cost += (cost - s.cost) * 0.2;
            s.whole += (s.spent as f32 / QPC_FREQ as f32 - s.whole) * 0.2;
        }
        s.split = s.slices > 1;
        step_ends(s.world, s.spent, end);
        glide::step_done(s.split);
    }
}

/// What the fog of war adds for a frame of this length.
fn fog_share(frame: f64) -> f64 {
    if frame > 1.0 { 0.1 } else { frame.clamp(0.0, 0.1) }
}

/// The fog of war counts at most 0.1 s per call, which was one frame. The rest of the frames
/// since the previous step is added here, or areas would stay visible for too long.
unsafe fn fog_catches_up() {
    let s = step();
    let system = s.world + FOG_SYSTEM;
    let rest = s.fog - fog_share(s.clock);
    s.fog = 0.0;
    if rest > 0.0 && *((system + FOG_ON) as *const u8) != 0 {
        *((system + FOG_TIME) as *mut f64) += rest;
    }
}

/// Runs in front of every marked call.
unsafe extern "C" fn reached(site: &Site) {
    let s = step();
    match site.at {
        At::Save => {
            if s.thread == GetCurrentThreadId() {
                glide::put_back();
            }
            if s.started && !s.running && s.thread == GetCurrentThreadId() {
                continue_step(NEVER);
            }
        }
        _ if !s.running => {}
        at => {
            if at == At::Objects {
                s.objects = s.objects.wrapping_add(1);
                if s.objects % 8 != 0 {
                    return;
                }
            }
            if read_qpc() >= s.deadline {
                if at == At::Objects {
                    copy_counters(s.world, (&raw mut s.partial).cast(), false);
                    copy_counters(s.world, (&raw mut s.finished).cast(), true);
                    s.in_objects = true;
                }
                yester_switch(&raw mut STEP.own_rsp, s.main_rsp);
            }
            if site.target == EXE_BASE.load(Ordering::Relaxed) + FOG {
                fog_catches_up();
            }
        }
    }
}

// ----------------------------------------------------------------------------
// Statistics of the security sectors (0x712850)
//
// The game goes through all characters and rebuilds these numbers in every frame, which was
// once per step. With split steps that is several times per step and cost more than drawing.
// They only describe the present, so while steps are split they are rebuilt after a whole
// step and at most every 4 seconds.
// ----------------------------------------------------------------------------

type FnSectorNumbers = unsafe extern "C" fn(*mut c_void);
static ORIG_SECTOR_NUMBERS: AtomicUsize = AtomicUsize::new(0);
static mut SECTOR_NUMBERS_AT: i64 = 0;

unsafe extern "C" fn hook_sector_numbers(system: *mut c_void) {
    let s = step();
    let now = read_qpc();
    if READY && s.split && system as usize == s.world + 0x1D10 {
        let age = now - SECTOR_NUMBERS_AT;
        if age < QPC_FREQ * 4 || (s.started && age < QPC_FREQ * 5) {
            return;
        }
    }
    SECTOR_NUMBERS_AT = now;
    let orig: FnSectorNumbers = core::mem::transmute(ORIG_SECTOR_NUMBERS.load(Ordering::Relaxed));
    orig(system);
}

type FnDelete = unsafe extern "C" fn(*mut c_void, u32) -> *mut c_void;
static ORIG_DELETE_WORLD: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn hook_delete_world(world: *mut c_void, flags: u32) -> *mut c_void {
    let s = step();
    lookups::forget_world();
    systems::forget_world();
    glide::forget_world(world as usize);
    if s.started && !s.running && s.world == world as usize {
        // Its world is going away: this step must never continue.
        if s.in_objects && LABELS {
            // The two names the paused step had put on the game's crash-report stack.
            let pop: unsafe extern "C" fn() =
                core::mem::transmute(EXE_BASE.load(Ordering::Relaxed) + 0x825A40);
            pop();
            pop();
        }
        s.started = false;
        s.in_objects = false;
        s.waiting = 0.0;
        reset_stack();
        DROPPED += 1;
    }
    let orig: FnDelete = core::mem::transmute(ORIG_DELETE_WORLD.load(Ordering::Relaxed));
    orig(world, flags)
}

// ----------------------------------------------------------------------------
// Walking in small pieces (0x532FD0)
//
// The game moves a person by speed times step length and only then looks whether the next point
// of the path was reached. With long steps people run past corners, turn around and lose a third
// of their way. Decisions are still made once per step, but walking is calculated in pieces
// as short as in a normal game. Pushing other people aside (0x533950) stays at the game's limit.
// ----------------------------------------------------------------------------

type FnWalk = unsafe extern "C" fn(usize, f32, f32, *const [f32; 2], usize) -> u8;
type FnAvoid = unsafe extern "C" fn(usize, f32);
static ORIG_WALK: AtomicUsize = AtomicUsize::new(0);
static ORIG_AVOID: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn hook_walk(person: usize, dt: f32, speed: f32, look: *const [f32; 2], extra: usize) -> u8 {
    let orig: FnWalk = core::mem::transmute(ORIG_WALK.load(Ordering::Relaxed));
    let start = glide::before_walking(person);
    let piece = CFG.walk_step_ms as f32 / 1000.0;
    if !(dt > piece * 1.01) {
        return orig(person, dt, speed, look, extra);
    }
    let pieces = ((dt / piece + 0.99) as u32).clamp(1, 16);
    // Position, direction and path of the person.
    let state = || -> ([u32; 2], [u32; 2], u64) {
        (
            ptr::read_volatile((person + 0x48) as *const [u32; 2]),
            ptr::read_volatile((person + 0x54) as *const [u32; 2]),
            ptr::read_volatile((person + 0x238) as *const u64),
        )
    };
    let mut before = state();
    for piece in 0..pieces {
        if orig(person, dt / pieces as f32, speed, look, extra) != 0 {
            return 1;
        }
        glide::walked(person, &start, (piece + 1) as f32 / pieces as f32);
        let now = state();
        // The way is blocked, or the path has just ended: the game decides in the next step.
        if now == before || now.2 != before.2 {
            break;
        }
        before = now;
    }
    0
}

unsafe extern "C" fn hook_avoid(person: usize, dt: f32) {
    let orig: FnAvoid = core::mem::transmute(ORIG_AVOID.load(Ordering::Relaxed));
    orig(person, dt.min(0.2));
}

unsafe fn install_walking(base: usize, log: &mut LogBuf) {
    if CFG.walk_step_ms == 0 {
        log.push_bytes(b"[SKIP] walk_step_ms: disabled\n");
        return;
    }
    let n = sim::detour(
        base + 0x532FD0,
        &[0x40, 0x53, 0x57, 0x41, 0x56, 0x48, 0x81, 0xEC, 0xC0, 0, 0, 0, 0xF3, 0x0F, 0x10, 0x81, 0xD8, 0x06, 0, 0],
        hook_walk as *const () as usize,
        &ORIG_WALK,
    ) + sim::detour(
        base + 0x533950,
        &[0x48, 0x8B, 0xC4, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57],
        hook_avoid as *const () as usize,
        &ORIG_AVOID,
    );
    log.push_bytes(b"[OK]   walk_step_ms: people walk in pieces of ");
    log.push_u32(CFG.walk_step_ms);
    log.push_bytes(b" ms (");
    log.push_u32(n);
    log.push_bytes(b"/2)\n");
}

/// How long the simulation may run in this frame.
///
/// While it keeps up with the time that passes, it gets the share it needs and the rest goes
/// to the frame rate. When it cannot keep up, frames last `frame_split_ms` and the simulation
/// gets everything that drawing leaves over.
///
/// A step costs about the same whether it covers 0.1 or 0.4 seconds. When the picture shows
/// people between two steps (`glide.rs`), long steps cannot be seen, so a step takes nearly all
/// the time it may cover. Small prisons still get a whole step in every frame up to 60 FPS.
unsafe fn slice_length(s: &Step, freq: i64) -> i64 {
    let longest = (CFG.frame_split_ms as i64 * freq / 1000 - s.other).max(s.other);
    if glide::on() {
        let covers = CFG.step_max_ms as f32 / 1000.0;
        if s.waiting > covers * 0.9 {
            return longest.clamp(freq / 250, freq / 5); // time is about to be lost
        }
        let share = s.whole * s.demand / (covers * 0.92);
        let needed = if share < 0.9 { (s.other as f32 * share / (1.0 - share)) as i64 } else { longest };
        return needed.min(longest).max(freq / 60 - s.other).clamp(freq / 250, freq / 5);
    }
    let share = s.cost * s.demand * 1.1;
    let needed = if share < 0.9 { (s.other as f32 * share / (1.0 - share)) as i64 } else { longest };
    needed.min(longest).clamp(freq / 250, freq / 5)
}

/// Called once per frame instead of `World::Update`. Returns false when the step must run
/// the normal way.
pub unsafe fn frame(world: usize, dt: f32) -> bool {
    if !READY {
        return false;
    }
    let s = step();
    if s.running {
        return false; // the game never does this; do not make it worse
    }
    if s.started && s.world != world {
        continue_step(NEVER); // two living worlds: finish the other one first
    }
    let now = read_qpc();
    let freq = QPC_FREQ;
    let gap = now - s.left;
    if s.left != 0 && gap < freq / 3 {
        s.other += (gap - s.other) / 8;
        let frame = (now - s.entered).max(1) as f32 / freq as f32;
        s.demand += (dt / frame - s.demand) * 0.1;
    }
    s.entered = now;
    glide::frame_begins(now);
    let longest = CFG.step_max_ms as f32 / 1000.0;
    s.waiting = (s.waiting + dt).min(longest.max(dt));
    let frame = *((EXE_BASE.load(Ordering::Relaxed) + FRAME_CLOCK) as *const f64);
    s.next_clock = (s.next_clock + frame.max(0.0)).min(1.0);
    s.next_fog += fog_share(frame);
    if !s.started {
        s.thread = GetCurrentThreadId();
        s.world = world;
        s.dt = s.waiting;
        s.waiting = 0.0;
        (s.clock, s.fog) = (s.next_clock, s.next_fog);
        (s.next_clock, s.next_fog) = (0.0, 0.0);
        s.spent = 0;
        s.slices = 0;
        s.started = true;
        copy_counters(world, (&raw mut s.finished).cast(), false);
        step_starts(world);
        glide::step_begins(world, s.dt);
    }
    continue_step(now + slice_length(s, freq));
    glide::time_passes();
    true
}

unsafe fn add_site(target: usize, at: At) -> usize {
    let site = (&raw mut SITES).cast::<Site>().add(SITE_COUNT);
    *site = Site { target, at };
    SITE_COUNT += 1;
    // mov r11, site; jmp yester_site
    let mut code = [0u8; 24];
    code[..2].copy_from_slice(&[0x49, 0xBB]);
    code[2..10].copy_from_slice(&(site as u64).to_le_bytes());
    code[10..16].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
    code[16..].copy_from_slice(&(yester_site as *const () as u64).to_le_bytes());
    alloc_trampoline_stub(&code)
}

/// `call` instructions in World::Update: address, called function, free padding nearby.
const CALLS: [(usize, usize, usize, At); 8] = [
    (0x7BBFE3, 0x825A40, 0x7B0341, At::Objects),
    (0x7BB4F6, 0x73E200, 0x7B1122, At::Systems),
    (0x7BB656, 0x75C070, 0x7B1401, At::Systems),
    (0x7BB70A, 0x6DCA60, 0x7B1CA2, At::Systems),
    (0x7BB752, 0x664F10, 0x7B2232, At::Systems),
    (0x7BB7BE, 0x7416F0, 0x7B88E1, At::Systems),
    (0x7BBA22, 0x7D15E0, 0x7B89B1, At::Systems),
    (0x7BC1D9, 0x7BCEF0, 0x7B8AF0, At::Systems),
];
/// Functions that write a prison to disk, with their first instructions.
const SAVES: [(usize, &[u8]); 4] = [
    (0x188A90, &[0x48, 0x8B, 0xC4, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57]),
    (0x18DCA0, &[
        0x48, 0x8B, 0xC4, 0x55, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x8D, 0xA8, 0xB8,
        0xFD, 0xFF, 0xFF,
    ]),
    (0x18EB30, &[0x48, 0x8B, 0xC4, 0x89, 0x50, 0x10, 0x48, 0x89, 0x48, 0x08, 0x55, 0x56, 0x57, 0x41, 0x54]),
    (0x18B400, &[0x48, 0x8B, 0xC4, 0x48, 0x89, 0x48, 0x08, 0x55, 0x48, 0x8D, 0xA8, 0xC8, 0xFE, 0xFF, 0xFF]),
];
const WORLD_DELETE_SLOT: usize = 0xB14188;
const WORLD_DELETE: usize = 0x7B7920;

fn relative(from: usize, to: usize) -> [u8; 5] {
    let distance = (to as i64 - (from as i64 + 5)) as i32;
    let mut call = [0xE8; 5];
    call[1..].copy_from_slice(&distance.to_le_bytes());
    call
}

/// The last step did not fit into one frame.
pub unsafe fn split() -> bool {
    READY && step().split
}

/// A step is paused.
pub unsafe fn unfinished() -> bool {
    READY && step().started
}

/// Steps are split, and the deletion of a prison is noticed.
pub unsafe fn ready() -> bool {
    READY
}

unsafe fn prepare(base: usize) -> bool {
    if ORIG_WORLD_UPDATE.load(Ordering::Relaxed) == 0
        || *((base + WORLD_DELETE_SLOT) as *const usize) != base + WORLD_DELETE
    {
        return false;
    }
    for (call, target, padding, _) in CALLS {
        // Patch "profiler labels" replaces the call in the object loop with NOPs.
        let known = check_bytes(base + call, &relative(call, target)) || check_bytes(base + call, &[0x90; 5]);
        if !known || !check_bytes(base + padding, &[0xCC; 14]) {
            return false;
        }
    }
    for (save, start) in SAVES {
        if !check_bytes(base + save, start) {
            return false;
        }
    }
    let s = step();
    s.stack = VirtualAlloc(ptr::null_mut(), STACK_SIZE, MEM_RESERVE, PAGE_READWRITE) as usize;
    if s.stack == 0
        || VirtualAlloc((s.stack + 0x1_0000) as *mut c_void, STACK_SIZE - 0x1_0000, MEM_COMMIT, PAGE_READWRITE)
            .is_null()
    {
        return false;
    }
    reset_stack();
    // Nothing pauses while READY is false, so a half-installed set is harmless.
    let hook = (hook_delete_world as *const () as u64).to_le_bytes();
    ORIG_DELETE_WORLD.store(base + WORLD_DELETE, Ordering::Release);
    if !write_code_bytes(base + WORLD_DELETE_SLOT, &hook) {
        return false;
    }
    for (save, start) in SAVES {
        let code = add_site(0, At::Save);
        let site = SITE_COUNT - 1;
        // `install_detour` publishes the hook at once: the target is set right after, before
        // the game's main thread can get here.
        let original = if code == 0 { 0 } else { install_detour(base + save, start, code) };
        if original == 0 {
            return false;
        }
        (*(&raw mut SITES).cast::<Site>().add(site)).target = original;
    }
    let nothing = alloc_trampoline_stub(&[0xC3]); // ret
    if nothing == 0 {
        return false;
    }
    for (call, target, padding, at) in CALLS {
        let removed = check_bytes(base + call, &[0x90; 5]);
        if at == At::Objects {
            LABELS = !removed;
        }
        let code = add_site(if removed { nothing } else { base + target }, at);
        let mut jump = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        jump[6..].copy_from_slice(&(code as u64).to_le_bytes());
        if code == 0
            || !write_code_bytes(base + padding, &jump)
            || !write_code_bytes(base + call, &relative(call, padding))
        {
            return false;
        }
    }
    true
}

pub unsafe fn install(base: usize, log: &mut LogBuf) {
    install_walking(base, log);
    if CFG.frame_split_ms == 0 {
        log.push_bytes(b"[SKIP] frame_split_ms: disabled\n");
        return;
    }
    READY = prepare(base);
    if READY {
        sim::detour(
            base + 0x712850,
            &[0x48, 0x8B, 0xC4, 0x48, 0x89, 0x48, 0x08, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57],
            hook_sector_numbers as *const () as usize,
            &ORIG_SECTOR_NUMBERS,
        );
        log.push_bytes(b"[OK]   frame_split_ms: heavy steps are spread over frames of ");
        log.push_u32(CFG.frame_split_ms);
        log.push_bytes(b" ms\n");
    } else {
        log.push_bytes(b"[SKIP] frame_split_ms: signature mismatch\n");
    }
}
