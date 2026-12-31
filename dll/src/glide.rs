//! People glide instead of jumping.
//!
//! In a large prison a simulation step covers up to 0.4 seconds and is calculated over several
//! frames. Everybody stood still for that long in the picture and then jumped to the next place.
//! Here the picture shows where people are between two steps: it follows about one step behind,
//! along the way they really took (`steps.rs` calculates walking in pieces of 0.1 seconds).
//! `playback.rs` decides which moment that is.
//!
//! The simulation never sees these places. Right before the game starts to prepare a picture
//! (0x185210), everybody on the screen is put at the place to be shown. When the helper threads
//! are done and the main thread goes on (0x185390), the exact place is put back, bit by bit the
//! same. The only background system that asks where people are, "which object is in which
//! sector" (0x6FEF60), gets the exact place from here. The same before saving.

use super::*;
use playback::Playback;

const MOST: usize = 1 << 16; // table places of objects; the few above them jump as before
const SAMPLES: usize = 32;
const CHUNK: usize = 512;
/// Tiles per second (and one more) beyond which somebody was moved, not walking.
const FASTEST: f32 = 12.0;

/// x, y, and the direction somebody faces (`+0x48`, `+0x4C`, `+0x54`, `+0x58`).
type Place = [f32; 4];

#[derive(Copy, Clone)]
#[repr(C)]
struct Sample {
    time: f64,
    place: Place,
}

/// The last places of one object.
#[repr(C)]
struct Track {
    id: i32,
    life: u32,
    count: u32, // places ever noted; the newest is at (count - 1) % SAMPLES
    listed: u32,
    walks: u32,    // a person: has a field for the object in their hands
    attached: u32, // the frame in which somebody carried this object, and its place then
    hands: [f32; 2],
    samples: [Sample; SAMPLES],
}

#[derive(Copy, Clone)]
#[repr(C)]
struct Last {
    id: i32,
    x: f32,
    y: f32,
}

/// The exact place of an object that is shown elsewhere. Read by the assembly code below.
#[derive(Copy, Clone)]
#[repr(C)]
struct Exact {
    id: i32,
    active: u32,
    x: f32,
    y: f32,
}

#[derive(Copy, Clone)]
struct Shown {
    object: usize,
    slot: u32,
    id: i32,
    exact: Place,
    shown: Place,
}

static BASE: AtomicUsize = AtomicUsize::new(0);
static mut READY: bool = false;
/// Steps are spread over frames, so places are noted.
static mut ON: bool = false;
static mut WHOLE_STEPS: u32 = 0; // steps in a row that fitted into one frame
static mut WORLD: usize = 0;
static mut LIFE: u32 = 1; // tracks of another life are empty
static mut TRACKS: *mut Track = ptr::null_mut();
static mut LAST: *mut Last = ptr::null_mut();
static mut CHANGED: *mut u64 = ptr::null_mut();
static mut LIST: *mut u32 = ptr::null_mut(); // table places of everybody on the way
static mut LISTED: usize = 0;
static mut SHOWN: *mut Shown = ptr::null_mut();
static mut SHOWN_COUNT: usize = 0;
static mut EXACT: *mut Exact = ptr::null_mut();

/// The person the camera follows in this frame: id and table place.
static mut FOLLOW: Option<(i32, usize)> = None;
static ORIG_FOLLOW: AtomicUsize = AtomicUsize::new(0);
/// The camera's place in the game's application object (x, y), and what it was before somebody it
/// is following was put at their shown place: address, exact, shown.
const CAMERA: usize = 0xC8C;
static mut FOLLOWED: Option<(usize, [f32; 2], [f32; 2])> = None;

/// Simulated seconds: the end of the last finished step, the length of the current one, and the
/// moment that the picture shows.
static mut FINISHED: f64 = 0.0;
static mut LENGTH: f64 = 0.0;
static mut PICTURE: f64 = 0.0;
static mut PLAYBACK: Playback = Playback::new();
/// When the playback last heard of the time, and whether the simulation had its turn since the
/// last picture. It has none while the game is paused.
static mut TOLD: i64 = 0;
static mut RUNS: bool = false;
/// Simulated seconds per real second in the picture of the last frame.
static mut SPEED: f64 = 0.0;
static mut SHOWN_AT: i64 = 0;

/// For the statistics: frames, frames in which the picture had to wait for the simulation,
/// frames in which people suddenly moved faster or slower, and people shown between two places.
pub static mut FRAMES: u32 = 0;
pub static mut LATE: u32 = 0;
pub static mut UNEVEN: u32 = 0;
pub static mut PEOPLE: u32 = 0;
pub static mut CHECKED: u32 = 0;
pub static mut WRONG: u32 = 0;
static mut SUM: u64 = 0;
static mut FRAME_NUMBER: u32 = 0;

unsafe fn rd<T: Copy>(address: usize) -> T {
    ptr::read_unaligned(address as *const T)
}

unsafe fn place_of(object: usize) -> Place {
    [rd(object + 0x48), rd(object + 0x4C), rd(object + 0x54), rd(object + 0x58)]
}

fn same(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits()
}

/// The object at a table place of the prison, 0 if there is none.
unsafe fn object_at(slot: usize) -> usize {
    if slot >= rd::<i32>(WORLD + 0x44B4) as usize || rd::<u8>(rd::<usize>(WORLD + 0x44C0) + slot) == 0 {
        return 0;
    }
    rd(rd::<usize>(WORLD + 0x44B8) + slot * 8)
}

fn sqrt(value: f32) -> f32 {
    use core::arch::x86_64::*;
    unsafe { _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(value))) }
}

impl Track {
    fn newest(&self) -> Option<&Sample> {
        if self.count == 0 { None } else { Some(&self.samples[(self.count as usize - 1) % SAMPLES]) }
    }

    fn note(&mut self, time: f64, place: Place) {
        let same_time = self.newest().is_some_and(|newest| time <= newest.time + 1e-6);
        if !same_time {
            self.count += 1;
        }
        let index = (self.count as usize - 1) % SAMPLES;
        let time = if same_time { self.samples[index].time } else { time };
        self.samples[index] = Sample { time, place };
    }

    /// Where the object is shown at this moment. `None` once it has reached its place.
    fn at(&self, time: f64) -> Option<Place> {
        let newest = self.newest()?;
        if time >= newest.time {
            return None;
        }
        let mut after = newest;
        for back in 1..(self.count as usize).min(SAMPLES) {
            let before = &self.samples[(self.count as usize - 1 - back) % SAMPLES];
            if before.time <= time {
                let part = ((time - before.time) / (after.time - before.time)) as f32;
                let (a, b) = (&before.place, &after.place);
                let between = |i: usize| a[i] + (b[i] - a[i]) * part;
                let (mut x, mut y) = (between(2), between(3));
                let length = sqrt(x * x + y * y);
                // Half a turn has no direction in between.
                (x, y) = if length > 0.3 { (x / length, y / length) } else { (b[2], b[3]) };
                return Some([between(0), between(1), x, y]);
            }
            after = before;
        }
        Some(after.place)
    }
}

unsafe fn track(slot: usize, id: i32) -> &'static mut Track {
    let track = &mut *TRACKS.add(slot);
    if track.life != LIFE {
        track.life = LIFE;
        track.listed = 0;
        track.id = -1;
    }
    if track.id != id {
        track.id = id;
        track.count = 0;
        track.walks = 0;
        track.attached = 0;
    }
    track
}

pub unsafe fn on() -> bool {
    ON
}

pub unsafe fn forget_world(world: usize) {
    if world == WORLD {
        forget();
    }
}

/// Somebody is about to walk. Their place, if places are noted.
pub unsafe fn before_walking(person: usize) -> Option<Place> {
    let slot = rd::<u32>(person + 0x3C) as usize;
    if !ON || slot >= MOST {
        return None;
    }
    track(slot, rd(person + 0x38)).walks = 1;
    Some(place_of(person))
}

/// Somebody has walked a piece: `part` of the step is over.
pub unsafe fn walked(person: usize, start: &Option<Place>, part: f32) {
    let Some(start) = start else { return };
    let track = track(rd::<u32>(person + 0x3C) as usize, rd(person + 0x38));
    if track.newest().is_none_or(|newest| newest.time < FINISHED - 1e-6) {
        track.note(FINISHED, *start);
    }
    track.note(FINISHED + LENGTH * part as f64, place_of(person));
}

pub unsafe fn step_begins(world: usize, seconds: f32) {
    if !READY {
        return;
    }
    if world != WORLD {
        forget();
        WORLD = world;
    }
    LENGTH = seconds as f64;
    if ON {
        playback().begin(FINISHED + LENGTH);
    }
}

unsafe fn playback() -> &'static mut Playback {
    &mut *(&raw mut PLAYBACK)
}

/// Real time passes: called at the start and at the end of the simulation's turn in a frame.
unsafe fn tell_time(now: i64) {
    if TOLD != 0 {
        playback().pass((now - TOLD) as f64 / QPC_FREQ as f64);
    }
    TOLD = now;
}

/// A frame gives the simulation its turn.
pub unsafe fn frame_begins(now: i64) {
    if ON {
        tell_time(now);
    }
}

pub unsafe fn delay_ms() -> u32 {
    if ON { (playback().delay() * 1000.0) as u32 } else { 0 }
}

struct Pass {
    first: bool,
    count: usize,
    next: AtomicUsize,
}

/// Finds everything that has moved since the last step.
unsafe fn look_part(_part: usize, _parts: usize, context: usize) {
    let pass = &*(context as *const Pass);
    let used: *const u8 = rd(WORLD + 0x44C0);
    let objects: *const usize = rd(WORLD + 0x44B8);
    loop {
        let from = pass.next.fetch_add(CHUNK, Ordering::Relaxed);
        if from >= pass.count {
            return;
        }
        let to = (from + CHUNK).min(pass.count);
        let mut bits = 0u64;
        for slot in from..to {
            if slot + 6 < to {
                core::arch::x86_64::_mm_prefetch::<3>((*objects.add(slot + 6) + 0x40) as *const i8);
            }
            if *used.add(slot) != 0 {
                let object = *objects.add(slot);
                let last = &mut *LAST.add(slot);
                let now = Last { id: rd(object + 0x38), x: rd(object + 0x48), y: rd(object + 0x4C) };
                if pass.first || last.id != now.id {
                    *last = now;
                } else if !same(last.x, now.x) || !same(last.y, now.y) {
                    bits |= 1 << (slot % 64);
                }
            }
            if slot % 64 == 63 || slot + 1 == to {
                *CHANGED.add(slot / 64) = bits;
                bits = 0;
            }
        }
    }
}

unsafe fn look(first: bool) -> usize {
    let count = (rd::<i32>(WORLD + 0x44B4).max(0) as usize).min(MOST);
    let pass = Pass { first, count, next: AtomicUsize::new(0) };
    let threads = yp_pick_threads(count, 4096).min(6);
    yp_run_parallel(look_part, &pass as *const Pass as usize, threads);
    count
}

/// Notes everything that has moved: during a step where it was before, after a step where it
/// is now. Until a step is finished the picture must not show anything of it.
unsafe fn note_moved(end: Option<f64>) {
    let count = look(false);
    let jump = FASTEST * LENGTH as f32 + 1.0;
    for word in 0..count.div_ceil(64) {
        let mut bits = *CHANGED.add(word);
        while bits != 0 {
            let slot = word * 64 + bits.trailing_zeros() as usize;
            bits &= bits - 1;
            if bits != 0 {
                let next = word * 64 + bits.trailing_zeros() as usize;
                core::arch::x86_64::_mm_prefetch::<3>(TRACKS.add(next).cast());
            }
            let object = object_at(slot);
            if object == 0 {
                continue;
            }
            let place = place_of(object);
            let last = &mut *LAST.add(slot);
            let track = track(slot, last.id);
            if track.newest().is_none_or(|newest| newest.time < FINISHED - 1e-6) {
                track.note(FINISHED, [last.x, last.y, place[2], place[3]]);
            }
            if let Some(end) = end {
                // Where the object was before this step, or after the last piece of its way.
                let from = track.newest().map_or(place, |newest| newest.place);
                let (x, y) = (place[0] - from[0], place[1] - from[1]);
                if x * x + y * y > jump * jump {
                    // Moved by the game: stays until the end of the step and is then there at once.
                    track.note(end - 1e-4, from);
                }
                track.note(end, place);
                last.x = place[0];
                last.y = place[1];
            }
            if track.listed == 0 && LISTED < MOST {
                track.listed = 1;
                *LIST.add(LISTED) = slot as u32;
                LISTED += 1;
            }
        }
    }
}

/// A step is finished. `split`: it took more than one frame.
pub unsafe fn step_done(split: bool) {
    if !READY || WORLD == 0 {
        return;
    }
    let end = FINISHED + LENGTH;
    WHOLE_STEPS = if split { 0 } else { WHOLE_STEPS.saturating_add(1) };
    if !ON {
        FINISHED = end;
        PICTURE = end;
        if split {
            LIFE = LIFE.wrapping_add(1).max(1);
            LISTED = 0;
            look(true);
            playback().restart(end);
            TOLD = 0;
            ON = true;
        }
        return;
    }
    if WHOLE_STEPS > 2000 {
        ON = false; // every frame has a step of its own again
        LISTED = 0;
        FINISHED = end;
        PICTURE = end;
        return;
    }
    note_moved(Some(end));
    FINISHED = end;
    playback().finish();
}

/// Once per frame, after the simulation had its turn. What follows, drawing, takes about the
/// same time in every frame, so this is the moment that counts for the picture.
pub unsafe fn time_passes() {
    if !ON {
        return;
    }
    let before = TOLD;
    let now = read_qpc();
    tell_time(now);
    RUNS = true;
    let (picture, late) = playback().picture();
    FRAMES += 1;
    LATE += late as u32;
    if before != 0 && SHOWN_AT != 0 && now > SHOWN_AT {
        let speed = (picture - PICTURE) / ((now - SHOWN_AT) as f64 / QPC_FREQ as f64);
        UNEVEN += ((speed - SPEED).abs() > 0.3 * speed.max(SPEED)) as u32;
        SPEED = speed;
    }
    SHOWN_AT = now;
    PICTURE = picture.min(FINISHED);
}

/// The sum over the places of all objects, to check that nothing has changed.
unsafe fn sum() -> u64 {
    let mut sum = 0u64;
    for slot in 0..(rd::<i32>(WORLD + 0x44B4).max(0) as usize).min(MOST) {
        let object = object_at(slot);
        if object != 0 {
            let place = place_of(object).map(f32::to_bits);
            for value in place {
                sum = (sum.rotate_left(5) ^ value as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            }
        }
    }
    sum
}

/// Where an object is shown. `None`: where it really is.
unsafe fn shown_place(slot: usize, unfinished: bool) -> Option<Place> {
    let track = &*TRACKS.add(slot);
    if track.life != LIFE {
        return None;
    }
    let place = track.at(PICTURE);
    if place.is_some() || !unfinished {
        return place;
    }
    // At its place, but the unfinished step has already moved it on.
    let (object, last) = (object_at(slot), *LAST.add(slot));
    let moved = object != 0
        && rd::<i32>(object + 0x38) == last.id
        && (!same(rd(object + 0x48), last.x) || !same(rd(object + 0x4C), last.y));
    if moved { track.newest().map(|newest| newest.place) } else { None }
}

/// What people carry stays in their hands: the same distance in front of them, also around
/// corners. The game (0x535510) places it right after they have walked.
unsafe fn attach_carried(unfinished: bool) {
    for i in 0..LISTED {
        if i + 8 < LISTED {
            let next = *LIST.add(i + 8) as usize;
            if (*TRACKS.add(next)).walks != 0 && object_at(next) != 0 {
                core::arch::x86_64::_mm_prefetch::<3>((object_at(next) + 0x318) as *const i8);
            }
        }
        let slot = *LIST.add(i) as usize;
        let carrier = &*TRACKS.add(slot);
        let person = object_at(slot);
        if carrier.life != LIFE || carrier.walks == 0 || person == 0 || rd::<i32>(person + 0x38) != carrier.id {
            continue;
        }
        let [id, at]: [i32; 2] = rd(person + 0x318);
        if id == -1 || at < 0 || at as usize >= MOST || at as usize == slot {
            continue;
        }
        let object = object_at(at as usize);
        if object == 0 || rd::<i32>(object + 0x38) != id {
            continue;
        }
        let exact = place_of(person);
        let shown = shown_place(slot, unfinished).unwrap_or(exact);
        let thing = place_of(object);
        // Forward and sideways, seen from the person.
        let (x, y) = (thing[0] - exact[0], thing[1] - exact[1]);
        let turn = |x: f32, y: f32, fx: f32, fy: f32| (x * fx - y * fy, x * fy + y * fx);
        let size = |f: Place| f[2] * f[2] + f[3] * f[3];
        let (x, y) = if (0.8..1.2).contains(&size(exact)) && (0.8..1.2).contains(&size(shown)) {
            let (forward, side) = turn(x, y, exact[2], -exact[3]);
            turn(forward, side, shown[2], shown[3])
        } else {
            (x, y)
        };
        let track = track(at as usize, id);
        track.attached = FRAME_NUMBER;
        track.hands = [shown[0] + x, shown[1] + y];
    }
}

/// Everybody on the screen stands where the picture should show them.
unsafe fn show(app: usize) {
    put_back();
    if !RUNS {
        // Paused: this time belongs to no step.
        TOLD = read_qpc();
        SHOWN_AT = TOLD;
    }
    RUNS = false;
    let follow = (*(&raw mut FOLLOW)).take();
    // Helpers of the last frame still at work: leave everything as it is.
    if !ON || WORLD == 0 || rd::<usize>(app + 0x198) != WORLD || rd::<u8>(app + 0x3B80) != 0 {
        return;
    }
    if CFG.sim_verify {
        SUM = sum();
    }
    let unfinished = steps::unfinished();
    if unfinished {
        note_moved(None);
    }
    FRAME_NUMBER = FRAME_NUMBER.wrapping_add(1).max(1);
    attach_carried(unfinished);
    let view = |offset: usize| rd::<i32>(app + 0x6B0 + offset) as f32;
    let camera: [f32; 2] = rd(app + CAMERA);
    let (left, right, top, bottom) = (view(0x598) - 4.0, view(0x59C) + 4.0, view(0x5A0) - 4.0, view(0x5A4) + 4.0);
    let mut i = 0;
    while i < LISTED {
        let slot = *LIST.add(i) as usize;
        if i + 4 < LISTED {
            core::arch::x86_64::_mm_prefetch::<3>(TRACKS.add(*LIST.add(i + 4) as usize).cast());
        }
        let place = shown_place(slot, unfinished);
        let track = &mut *TRACKS.add(slot);
        let object = object_at(slot);
        let exists = object != 0 && track.life == LIFE && rd::<i32>(object + 0x38) == track.id;
        if exists {
            // Draw it anew. Otherwise only people are, and everything else keeps its old picture
            // until the simulation changes it. Drawing takes the mark away again.
            *((object + 0x72) as *mut u8) = 1;
        }
        let Some(mut place) = place.filter(|_| exists) else {
            track.listed = 0;
            LISTED -= 1;
            *LIST.add(i) = *LIST.add(LISTED);
            continue;
        };
        if track.attached == FRAME_NUMBER {
            [place[0], place[1]] = track.hands;
        }
        i += 1;
        if place[0] < left || place[0] > right || place[1] < top || place[1] > bottom {
            continue;
        }
        let exact = place_of(object);
        if follow == Some((track.id, slot)) || (same(exact[0], camera[0]) && same(exact[1], camera[1])) {
            FOLLOWED = Some((app + CAMERA, camera, [place[0], place[1]]));
            ptr::write((app + CAMERA) as *mut [f32; 2], [place[0], place[1]]);
        }
        *EXACT.add(slot) = Exact { id: track.id, active: 1, x: exact[0], y: exact[1] };
        *SHOWN.add(SHOWN_COUNT) = Shown { object, slot: slot as u32, id: track.id, exact, shown: place };
        SHOWN_COUNT += 1;
        ptr::write((object + 0x48) as *mut [f32; 2], [place[0], place[1]]);
        ptr::write((object + 0x54) as *mut [f32; 2], [place[2], place[3]]);
    }
    PEOPLE += SHOWN_COUNT as u32;
}

/// Everybody stands at their exact place again. A place that the player changed in the meantime stays.
pub unsafe fn put_back() {
    if SHOWN_COUNT == 0 {
        return;
    }
    for i in 0..SHOWN_COUNT {
        if i + 6 < SHOWN_COUNT {
            core::arch::x86_64::_mm_prefetch::<3>(((*SHOWN.add(i + 6)).object + 0x40) as *const i8);
        }
        let Shown { object, slot, id, exact, shown } = *SHOWN.add(i);
        if object_at(slot as usize) == object && rd::<i32>(object + 0x38) == id {
            let now = place_of(object);
            if same(now[0], shown[0]) && same(now[1], shown[1]) {
                ptr::write((object + 0x48) as *mut [f32; 2], [exact[0], exact[1]]);
            }
            if same(now[2], shown[2]) && same(now[3], shown[3]) {
                ptr::write((object + 0x54) as *mut [f32; 2], [exact[2], exact[3]]);
            }
        }
        (*EXACT.add(slot as usize)).active = 0;
    }
    SHOWN_COUNT = 0;
    if let Some((address, exact, shown)) = (*(&raw mut FOLLOWED)).take() {
        let now: [f32; 2] = rd(address);
        if same(now[0], shown[0]) && same(now[1], shown[1]) {
            ptr::write(address as *mut [f32; 2], exact);
        }
    }
    if CFG.sim_verify {
        CHECKED += 1;
        WRONG += (sum() != SUM) as u32;
    }
}

/// The prison is being deleted, or another one is running.
unsafe fn forget() {
    if WORLD != 0 {
        put_back();
    }
    ON = false;
    WORLD = 0;
    WHOLE_STEPS = 0;
    LISTED = 0;
    LIFE = LIFE.wrapping_add(1).max(1);
}

unsafe extern "C" fn hook_wait(app: usize) {
    let orig: unsafe extern "C" fn(usize) = core::mem::transmute(BASE.load(Ordering::Relaxed) + 0x185390);
    orig(app);
    put_back();
}

unsafe extern "C" fn hook_start(app: usize, a: f32, b: f32) {
    show(app);
    let orig: unsafe extern "C" fn(usize, f32, f32) = core::mem::transmute(BASE.load(Ordering::Relaxed) + 0x185210);
    orig(app, a, b);
}

/// Moves the camera (first field at 0xC68 of the application object) to its target: a place, or
/// an object whose id is at +0x30.
unsafe extern "C" fn hook_follow(camera: usize, target: usize) -> u8 {
    let orig: unsafe extern "C" fn(usize, usize) -> u8 = core::mem::transmute(ORIG_FOLLOW.load(Ordering::Relaxed));
    let result = orig(camera, target);
    if target != 0 {
        let [id, slot]: [i32; 2] = rd(target + 0x30);
        FOLLOW = if id != -1 && slot >= 0 { Some((id, slot as usize)) } else { None };
    }
    result
}

unsafe extern "C" {
    fn yester_exact_cell();
}
// Replaces `cvttss2si r8d, [rdi+0x4C]; cvttss2si edx, [rdi+0x48]` with the exact place.
core::arch::global_asm!(
    ".globl yester_exact_cell",
    "yester_exact_cell:",
    "push rax",
    "push r9",
    "mov r9d, dword ptr [rdi+0x3C]",
    "cmp r9d, 65536",
    "jae 2f",
    "shl r9, 4",
    "mov rax, [rip + {exact}]",
    "add rax, r9",
    "cmp dword ptr [rax+4], 0",
    "je 2f",
    "mov r9d, dword ptr [rdi+0x38]",
    "cmp r9d, dword ptr [rax]",
    "jne 2f",
    "cvttss2si r8d, dword ptr [rax+12]",
    "cvttss2si edx, dword ptr [rax+8]",
    "pop r9",
    "pop rax",
    "ret",
    "2:",
    "cvttss2si r8d, dword ptr [rdi+0x4C]",
    "cvttss2si edx, dword ptr [rdi+0x48]",
    "pop r9",
    "pop rax",
    "ret",
    exact = sym EXACT,
);

pub unsafe fn install(base: usize, log: &mut LogBuf) {
    if !CFG.smooth_people || !steps::ready() {
        log.push_bytes(b"[SKIP] smooth_people: disabled\n");
        return;
    }
    BASE.store(base, Ordering::Release);
    let room = |bytes: usize| VirtualAlloc(ptr::null_mut(), bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    TRACKS = room(MOST * core::mem::size_of::<Track>()).cast();
    LAST = room(MOST * core::mem::size_of::<Last>()).cast();
    CHANGED = room(MOST / 8).cast();
    LIST = room(MOST * 4).cast();
    SHOWN = room(MOST * core::mem::size_of::<Shown>()).cast();
    EXACT = room(MOST * core::mem::size_of::<Exact>()).cast();
    let memory = !TRACKS.is_null()
        && !LAST.is_null()
        && !CHANGED.is_null()
        && !LIST.is_null()
        && !SHOWN.is_null()
        && !EXACT.is_null();
    // The exact places come first: without them nobody is shown elsewhere.
    READY = memory
        && lookups::call_instead(
            base,
            0x6FF001,
            &[0xF3, 0x44, 0x0F, 0x2C, 0x47, 0x4C, 0xF3, 0x0F, 0x2C, 0x57, 0x48],
            0x6FED81,
            yester_exact_cell as *const () as usize,
        )
        && lookups::call_instead(
            base,
            0x184B51,
            &[0xE8, 0x3A, 0x08, 0x00, 0x00],
            0x189331,
            hook_wait as *const () as usize,
        )
        && lookups::call_instead(
            base,
            0x185137,
            &[0xE8, 0xD4, 0x00, 0x00, 0x00],
            0x185381,
            hook_start as *const () as usize,
        );
    if READY {
        sim::detour(
            base + 0x1CAE30,
            &[0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x48, 0x83, 0xEC, 0x60, 0x48, 0x8B, 0xDA, 0x48, 0x8B, 0xF9],
            hook_follow as *const () as usize,
            &ORIG_FOLLOW,
        );
    }
    log.push_bytes(if READY {
        b"[OK]   smooth_people: people are shown between two steps of the simulation\n" as &[u8]
    } else {
        b"[SKIP] smooth_people: signature mismatch\n"
    });
}
