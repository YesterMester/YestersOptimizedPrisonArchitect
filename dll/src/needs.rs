//! Where can a need be satisfied? (0x65C740)
//!
//! Somebody who needs a bed, food or a toilet looks through every such place of the prison,
//! 37,700 in a large one, and loads each to see its kind. Whether a kind helps at all depends
//! only on the person. Here the places are sorted by kind once per step, and the game's loop
//! only visits those whose kind helps, in the same order. Everything else about a place is still
//! decided by the game.

use super::*;

const MAX_PLACES: usize = 1 << 16;
const WORDS: usize = MAX_PLACES / 64;
const MAX_KINDS: usize = 512;
const LOOP_END: usize = 0x65CB1A;

unsafe fn rd<T: Copy>(address: usize) -> T {
    ptr::read_unaligned(address as *const T)
}

static BASE: AtomicUsize = AtomicUsize::new(0);
/// One bit per place, for every kind.
static mut PLACES: *mut [u64; WORDS] = ptr::null_mut();
static mut KIND_USED: [bool; MAX_KINDS] = [false; MAX_KINDS];
static mut SORTED: (usize, u32, i32) = (0, 0, 0); // world, step, number of kinds; step 0 = never
/// The current search: person, last place visited, and the places of all kinds that help.
static mut PERSON: usize = 0;
static mut LAST: usize = 0;
static mut WANTED: [u64; WORDS] = [0; WORDS];
pub static mut SEARCHES: u32 = 0;
pub static mut CHECKED: u32 = 0;
pub static mut WRONG: u32 = 0;

unsafe fn kind_of(world: usize, place: usize) -> usize {
    let kind: i32 = rd(place + 8);
    if kind >= 0 && kind < rd::<i32>(world + 0x1BB4) { kind as usize } else { 0 }
}

/// The game's own first checks: does this kind of place help this person at all?
unsafe fn helps(world: usize, person: usize, kind: usize) -> bool {
    let need: i32 = rd(rd::<usize>(world + 0x1BA8) + kind * 0x80 + 0x40);
    if need <= 0 || need >= rd::<i32>(person + 0x34) {
        return false;
    }
    let state: usize = rd(rd::<usize>(person + 0x28) + need as usize * 8);
    if state == 0 || rd::<f32>(state + 0x24) * 0.5 > rd::<f32>(state + 0x30) {
        return false;
    }
    let base = BASE.load(Ordering::Relaxed);
    let record = if need < rd::<i32>(base + 0xDF37CC) { need as usize } else { 0 };
    rd::<i32>(rd::<usize>(base + 0xDF37A0) + record * 0x70 + 0x40) > rd::<i32>(person + 0x4C)
}

unsafe fn sort_places(world: usize) -> bool {
    let (count, kinds): (i32, i32) = (rd(world + 0x1B94), rd(world + 0x1BB4));
    if count < 0 || count as usize > MAX_PLACES || kinds <= 0 || kinds as usize > MAX_KINDS {
        return false;
    }
    let step = lookups::step();
    if SORTED == (world, step, kinds) {
        return true;
    }
    SORTED = (world, step, kinds);
    for kind in 0..MAX_KINDS {
        if KIND_USED[kind] {
            KIND_USED[kind] = false;
            ptr::write_bytes(PLACES.add(kind), 0, 1);
        }
    }
    let (table, used): (*const usize, *const u8) = (rd(world + 0x1B98), rd(world + 0x1BA0));
    for i in 0..count as usize {
        if i + 12 < count as usize {
            sim::prefetch(*table.add(i + 12) + 8);
        }
        if *used.add(i) != 0 {
            let kind = kind_of(world, *table.add(i));
            KIND_USED[kind] = true;
            (*PLACES.add(kind))[i / 64] |= 1 << (i % 64);
        }
    }
    true
}

unsafe fn begin(world: usize, person: usize, words: usize) {
    SEARCHES += 1;
    let wanted = &mut *(&raw mut WANTED);
    wanted[..words].fill(0);
    for kind in 0..rd::<i32>(world + 0x1BB4) as usize {
        if KIND_USED[kind] && helps(world, person, kind) {
            for (to, from) in wanted[..words].iter_mut().zip(&*PLACES.add(kind)) {
                *to |= from;
            }
        }
    }
}

/// The game is about to look at place `index`. Returns the first place from there on that can
/// help, or -1 when there is none left.
unsafe extern "C" fn next_place(world: usize, person: usize, index: usize) -> isize {
    if lookups::in_step() != world || !sort_places(world) {
        return index as isize;
    }
    let count = rd::<i32>(world + 0x1B94) as usize;
    let words = count.div_ceil(64);
    if PERSON != person || index <= LAST {
        PERSON = person;
        begin(world, person, words);
    }
    let used: *const u8 = rd(world + 0x1BA0);
    let mut found = -1;
    let mut word = index / 64;
    let mut bits = if word < words { WANTED[word] & (!0 << (index % 64)) } else { 0 };
    loop {
        if bits != 0 {
            let place = word * 64 + bits.trailing_zeros() as usize;
            if place >= count {
                break;
            }
            if *used.add(place) != 0 {
                found = place as isize;
                break;
            }
            bits &= bits - 1;
            continue;
        }
        word += 1;
        if word >= words {
            break;
        }
        bits = WANTED[word];
    }
    if CFG.sim_verify {
        let table: *const usize = rd(world + 0x1B98);
        for i in index..if found < 0 { count } else { found as usize } {
            if *used.add(i) != 0 {
                CHECKED += 1;
                WRONG += helps(world, person, kind_of(world, *table.add(i))) as u32;
            }
        }
    }
    if found < 0 {
        PERSON = 0;
    } else {
        LAST = found as usize;
    }
    found
}

unsafe extern "C" {
    fn yester_need();
}

// Replaces "load the place" inside the loop. rcx = world, edx = a number to keep, r15 = person,
// rbp = r12d = index; result r14 = place. When nothing is left, the loop ends.
core::arch::global_asm!(
    ".globl yester_need",
    "yester_need:",
    "push rcx",
    "push rdx",
    "sub rsp, 0x28",
    "mov rdx, r15",
    "mov r8, rbp",
    "call {next}",
    "add rsp, 0x28",
    "pop rdx",
    "pop rcx",
    "test rax, rax",
    "js 2f",
    "mov rbp, rax",
    "mov r12d, eax",
    "mov rax, [rcx+0x1B98]",
    "mov r14, [rax+rbp*8]",
    "ret",
    "2:",
    "add rsp, 8",
    "jmp qword ptr [rip + {end}]",
    next = sym next_place,
    end = sym END_ADDRESS,
);
static END_ADDRESS: AtomicUsize = AtomicUsize::new(0);

pub unsafe fn install(base: usize, log: &mut LogBuf) {
    if !CFG.step_lookups {
        return;
    }
    BASE.store(base, Ordering::Release);
    END_ADDRESS.store(base + LOOP_END, Ordering::Release);
    let bytes = MAX_KINDS * WORDS * 8;
    PLACES = VirtualAlloc(ptr::null_mut(), bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE).cast();
    let known = !PLACES.is_null()
        && check_bytes(base + 0x65C740, &[0x48, 0x8B, 0xC4, 0x4C, 0x89, 0x48, 0x20, 0x4C, 0x89, 0x40, 0x18])
        && check_bytes(base + LOOP_END, &[0x41, 0x0F, 0xB6, 0x9F, 0x81, 0x00, 0x00, 0x00, 0x41, 0xB3, 0x01])
        && ptr::read((base + 0xB1B408) as *const f32) == 0.5;
    let done = known
        && lookups::call_instead(
            base,
            0x65C931,
            &[0x48, 0x8B, 0x81, 0x98, 0x1B, 0x00, 0x00, 0x4C, 0x8B, 0x34, 0xE8],
            0x65F452,
            yester_need as *const () as usize,
        );
    log.push_bytes(if done {
        b"[OK]   step_lookups: places for needs are sorted by kind\n" as &[u8]
    } else {
        b"[SKIP] step_lookups: signature mismatch at the needs\n"
    });
}
