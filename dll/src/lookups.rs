//! Questions that thousands of characters ask in every simulation step.
//!
//! * Zombie search (0x7E9D20): every guard and prisoner looks for the nearest zombie among all
//!   objects around it. The answer is "none" at once when no zombie is anywhere near.
//! * Tile description (0x61AEA0): walls, doors and objects of one tile. Every walking check asks
//!   for six tiles, many characters for the same ones. An answer is kept until the current part
//!   of the step ends (at most one step), so a door that opens is noticed in the next step.
//! * Post for idle staff (0x546CC0): staff without a post go through all sectors to find one.
//!   Many lose it again at once and search in every step. Everyone now searches at most once in
//!   about `idle_search_seconds` game seconds.
//! * Two loops over all objects wait for memory at every object. They now read ahead.

use super::*;

const ZOMBIE: usize = 0x239;

unsafe fn rd<T: Copy>(address: usize) -> T {
    ptr::read_unaligned(address as *const T)
}

/// True on the thread that runs the current step. Other threads get the original functions.
#[inline(always)]
pub unsafe fn in_step() -> usize {
    let world = sim::UPDATE_WORLD.load(Ordering::Relaxed);
    if world != 0 && sim::UPDATE_THREAD.load(Ordering::Relaxed) == GetCurrentThreadId() {
        world
    } else {
        0
    }
}

pub static mut ZOMBIE_SKIPS: u32 = 0;
pub static mut TILE_ASKED: u32 = 0;
pub static mut TILE_KNOWN: u32 = 0;
pub static mut POST_ASKED: u32 = 0;
pub static mut POST_WAITED: u32 = 0;
pub static mut POST_FAILED: u32 = 0;
/// sim_verify: comparisons and differences for the zombie search, the tiles and the posts.
pub static mut CHECKED: [u32; 3] = [0; 3];
pub static mut WRONG: [u32; 3] = [0; 3];

// ----------------------------------------------------------------------------

type FnFindZombie = unsafe extern "C" fn(usize, usize, f32, usize) -> usize;
type FnZombieTest = unsafe extern "C" fn(*const [usize; 4], usize) -> u8;
static ORIG_FIND_ZOMBIE: AtomicUsize = AtomicUsize::new(0);

/// The nearest zombie a person can attack. The game looks at every tile within the radius, once
/// per step for every guard. Going through the zombies is much shorter; whether one counts is
/// still decided by the game's own test (0x7E9E00), which also remembers the nearest.
unsafe fn find_zombie(world: usize, place: usize, radius: f32, extra: usize) -> Option<usize> {
    // The game keeps a list of objects for every type: objects, space, number.
    let types: usize = rd(world + 0x4568);
    let kinds: i32 = rd(BASE.load(Ordering::Relaxed) + 0xE085CC);
    if types == 0 || kinds <= ZOMBIE as i32 {
        return None;
    }
    let list = types + ZOMBIE * 16;
    let (objects, count): (*const usize, i32) = (rd(list), rd(list + 12));
    if count > 0 && objects.is_null() {
        return None;
    }
    let (x, y): (f32, f32) = (rd(place), rd(place + 4));
    let (x, y) = (x as i32 as f32, y as i32 as f32);
    let (mut best, mut distance) = (0usize, f32::MAX);
    let known = [place, &raw mut best as usize, &raw mut distance as usize, &raw const extra as usize];
    let test: FnZombieTest = core::mem::transmute(BASE.load(Ordering::Relaxed) + 0x7E9E00);
    for i in 0..count.max(0) as usize {
        let object = *objects.add(i);
        if object == 0 || rd::<i32>(object + 0x40) != ZOMBIE as i32 {
            continue;
        }
        // The same tiles as in the game.
        let inside = |at: f32, middle: f32| {
            let tile = at as i32;
            tile >= (middle - radius) as i32 && tile as f32 <= middle + radius
        };
        if inside(rd(object + 0x48), x) && inside(rd(object + 0x4C), y) {
            test(&known, object);
        }
    }
    Some(ptr::read_volatile(&best))
}

unsafe extern "C" fn hook_find_zombie(this: usize, place: usize, radius: f32, extra: usize) -> usize {
    let orig: FnFindZombie = core::mem::transmute(ORIG_FIND_ZOMBIE.load(Ordering::Relaxed));
    let world = in_step();
    let found = if world != 0 && place != 0 { find_zombie(world, place, radius, extra) } else { None };
    let Some(zombie) = found else {
        return orig(this, place, radius, extra);
    };
    ZOMBIE_SKIPS += 1;
    if CFG.sim_verify {
        CHECKED[0] += 1;
        WRONG[0] += (orig(this, place, radius, extra) != zombie) as u32;
    }
    zombie
}

// ----------------------------------------------------------------------------

const TILE_BYTES: usize = 0x60;
const TILE_SLOTS: usize = 512 * 512;

#[repr(C, align(64))]
#[derive(Copy, Clone)]
struct Tile {
    place: u32,
    part: u32,  // when the answer was made
    asked: u32, // when it was last asked for
    data: [u8; TILE_BYTES],
}

type FnTile = unsafe extern "C" fn(*mut u8, i32, i32) -> usize;
static ORIG_TILE: AtomicUsize = AtomicUsize::new(0);
static mut TILES: *mut Tile = ptr::null_mut();
/// Number of the current uninterrupted part of a step; 0 is never used.
static mut PART: u32 = 1;

#[inline(always)]
pub unsafe fn part() -> u32 {
    PART
}

pub unsafe fn new_part() {
    PART = PART.wrapping_add(1).max(1);
}

/// Neighbouring tiles share a memory page. On maps up to 512 x 512 every tile has its own slot.
#[inline(always)]
unsafe fn tile_slot(place: u32) -> *mut Tile {
    let (x, y) = (place as usize & 511, place as usize >> 16 & 511);
    TILES.add(((y >> 2) << 6 | (x >> 3)) << 5 | (y & 3) << 3 | (x & 7))
}

/// The tiles that a step asked for: place, and table index of the object that asked. Sorted by
/// the index. One list is being written, the other one belongs to the previous step.
const MAX_QUESTIONS: usize = 1 << 17;
static mut QUESTIONS: [[(u32, u32); MAX_QUESTIONS]; 2] = [[(0, 0); MAX_QUESTIONS]; 2];
static mut QUESTION_COUNT: [usize; 2] = [0; 2];
static mut WRITING: usize = 0;
/// Number of questions at the start of the current part, and in the last whole part.
static mut PART_START: usize = 0;
static mut PART_QUESTIONS: usize = 0;
pub static mut PREPARED_USED: u32 = 0;
static mut LAST_WORLD: usize = 0;

/// The next part of the simulation begins.
pub unsafe fn part_starts(world: usize) {
    if LAST_WORLD != world {
        LAST_WORLD = world;
        QUESTION_COUNT = [0; 2];
        prepare::PROGRESS.store(0, Ordering::Relaxed);
        new_part(); // nothing that was prepared for another prison
    }
    PART_START = QUESTION_COUNT[WRITING];
}

pub unsafe fn part_ends() {
    ROOM_COUNT.store(0, Ordering::Relaxed);
    PART_QUESTIONS = QUESTION_COUNT[WRITING] - PART_START;
    new_part();
}

/// The step is finished: the next one will ask for almost the same.
pub unsafe fn step_ends() {
    WRITING ^= 1;
    QUESTION_COUNT[WRITING] = 0;
    prepare::PROGRESS.store(0, Ordering::Relaxed);
}

/// The prison is being deleted.
pub unsafe fn forget_world() {
    prepare::stand_still();
    LAST_WORLD = 0;
    QUESTION_COUNT = [0; 2];
}

/// Which questions of the previous step come next. Older answers are no longer used.
pub unsafe fn next_questions() -> (usize, usize) {
    new_part();
    let app: usize = rd(BASE.load(Ordering::Relaxed) + 0xD57900);
    if LAST_WORLD == 0 || app == 0 || rd::<usize>(app + 0x198) != LAST_WORLD {
        return (0, 0);
    }
    let old = WRITING ^ 1;
    let count = QUESTION_COUNT[old];
    let list = core::slice::from_raw_parts((&raw const QUESTIONS[old]).cast::<(u32, u32)>(), count);
    let now = prepare::PROGRESS.load(Ordering::Relaxed);
    let from = list.partition_point(|question| question.1 < now);
    (from, count.min(from + PART_QUESTIONS * 3 / 2 + 1000))
}

/// Called by the helpers. The same tile may come twice; both write the same answer.
pub unsafe fn prepare_tile(index: usize) {
    let (place, _) = QUESTIONS[WRITING ^ 1][index];
    let (x, y) = (place & 0xFFFF, place >> 16);
    if x < 512 && y < 512 {
        let tile = &mut *tile_slot(place);
        tile.data = describe_tile(x as i32, y as i32);
        tile.place = place;
        tile.part = PART;
    }
}

unsafe fn describe_tile(x: i32, y: i32) -> [u8; TILE_BYTES] {
    let orig: FnTile = core::mem::transmute(ORIG_TILE.load(Ordering::Relaxed));
    let mut data = [0u8; TILE_BYTES];
    // Every caller sets this number to "none" first.
    data[0x58..0x5C].copy_from_slice(&[0xFF; 4]);
    orig(data.as_mut_ptr(), x, y);
    data
}

unsafe extern "C" fn hook_tile(out: *mut u8, x: i32, y: i32) -> usize {
    if in_step() == 0 || !(0..0x8000).contains(&x) || !(0..0x8000).contains(&y) {
        let orig: FnTile = core::mem::transmute(ORIG_TILE.load(Ordering::Relaxed));
        return orig(out, x, y);
    }
    let place = (y as u32) << 16 | x as u32;
    let tile = &mut *tile_slot(place);
    TILE_ASKED += 1;
    let ready = tile.place == place && tile.part == PART;
    if tile.asked != PART || tile.place != place {
        tile.asked = PART;
        PREPARED_USED += ready as u32;
        let count = QUESTION_COUNT[WRITING];
        if count < MAX_QUESTIONS {
            QUESTIONS[WRITING][count] = (place, prepare::PROGRESS.load(Ordering::Relaxed));
            QUESTION_COUNT[WRITING] = count + 1;
        }
    }
    if !ready {
        tile.data = describe_tile(x, y);
        tile.place = place;
        tile.part = PART;
    } else {
        TILE_KNOWN += 1;
        if CFG.sim_verify {
            CHECKED[1] += 1;
            WRONG[1] += (describe_tile(x, y) != tile.data) as u32;
        }
    }
    ptr::copy_nonoverlapping(tile.data.as_ptr(), out, TILE_BYTES);
    out as usize
}

// ----------------------------------------------------------------------------

type FnFindPost = unsafe extern "C" fn(usize) -> u8;
type FnPostList = unsafe extern "C" fn(usize, i32) -> usize;
static ORIG_FIND_POST: AtomicUsize = AtomicUsize::new(0);
static BASE: AtomicUsize = AtomicUsize::new(0);
const POST_SLOTS: usize = 8192;

#[derive(Copy, Clone)]
struct LastSearch {
    id: u64,
    seconds: f64,
    post: [i32; 2],
    answer: u8,
}
static mut SEARCHES: [LastSearch; POST_SLOTS] = [LastSearch { id: 0, seconds: 0.0, post: [0; 2], answer: 0 }; POST_SLOTS];

/// The game answers "found" even when taking the post failed afterwards. True only when the
/// person's id really stands in the list of the sector.
unsafe fn has_post(world: usize, person: usize) -> bool {
    let [slot, sector]: [i32; 2] = rd(person + 0x324);
    let sectors = world + 0x1D10;
    if slot < 0 || sector < 0 || sector >= rd::<i32>(sectors + 0x214) {
        return false;
    }
    if rd::<u8>(rd::<usize>(sectors + 0x220) + sector as usize) == 0 {
        return false;
    }
    let sector: usize = rd(rd::<usize>(sectors + 0x218) + sector as usize * 8);
    let list_of: FnPostList = core::mem::transmute(BASE.load(Ordering::Relaxed) + 0x716420);
    let list = if sector != 0 { list_of(sector, rd(person + 0x40)) } else { 0 };
    list != 0 && slot < rd::<i32>(list + 4) && rd::<u64>(rd::<usize>(list + 8) + slot as usize * 12) == rd::<u64>(person + 0x38)
}

unsafe extern "C" fn hook_find_post(person: usize) -> u8 {
    let orig: FnFindPost = core::mem::transmute(ORIG_FIND_POST.load(Ordering::Relaxed));
    let world = in_step();
    if world == 0 {
        return orig(person);
    }
    let id: u64 = rd(person + 0x38);
    let seconds = rd::<f64>(world + 0x80) * 60.0;
    let last = &mut *(&raw mut SEARCHES).cast::<LastSearch>().add(id as u32 as usize % POST_SLOTS);
    POST_ASKED += 1;
    let passed = seconds - last.seconds;
    // Everyone waits for a slightly different time, so the searches spread over many steps.
    let interval = CFG.idle_search_seconds as f64 * (0.75 + (id as u32 % 16) as f64 / 32.0);
    if last.id == id && passed >= 0.0 && passed < interval {
        POST_WAITED += 1;
        if last.answer != 0 && last.post[0] >= 0 {
            // Same state as after a search whose post could not be taken.
            ptr::write_unaligned((person + 0x324) as *mut [i32; 2], last.post);
        }
        return last.answer;
    }
    let answer = orig(person);
    let taken = answer != 0 && has_post(world, person);
    POST_FAILED += (answer != 0 && !taken) as u32;
    // Who gave up a post that was free a moment ago stays without one for now.
    let post = if taken { [-1; 2] } else { rd(person + 0x324) };
    *last = LastSearch { id, seconds, post, answer };
    answer
}

// ----------------------------------------------------------------------------
// The first sector with a free post for one person (0x70D5A0). For every sector the game first
// asks whether the person can get there, which is slow, and then whether a post is free. Most
// sectors at the front are full. Here the free posts come first and full sectors are only
// looked at once per step.
// ----------------------------------------------------------------------------

type FnFindSector = unsafe extern "C" fn(usize, *mut [i32; 2], usize) -> u8;
type FnPostsOf = unsafe extern "C" fn(usize, usize, i32) -> usize;
type FnMayEnter = unsafe extern "C" fn(usize, i32, i32, usize) -> u8;
type FnSectorClass = unsafe extern "C" fn(usize, i32) -> i32;
static ORIG_FIND_SECTOR: AtomicUsize = AtomicUsize::new(0);

const MAX_SECTORS: usize = 16_384;
const POST_KINDS: usize = 10;
/// Numbers of sectors only: the player can change sectors while a step pauses.
struct OpenPosts {
    kind: i32,
    step: u32,
    count: usize,
    sectors: [u16; MAX_SECTORS * 2],
}
const FULL: u16 = u16::MAX;
static mut OPEN_POSTS: [OpenPosts; POST_KINDS] =
    [const { OpenPosts { kind: 0, step: 0, count: 0, sectors: [0; MAX_SECTORS * 2] } }; POST_KINDS];
static mut CLASSES: [u8; MAX_SECTORS] = [0; MAX_SECTORS];
/// Number of the current step; 0 is never used.
static mut STEP: u32 = 1;

pub unsafe fn step() -> u32 {
    STEP
}

pub unsafe fn new_step() {
    STEP = STEP.wrapping_add(1).max(1);
}

unsafe fn sector_at(sectors: usize, number: usize) -> usize {
    if number >= rd::<i32>(sectors + 0x214) as usize || rd::<u8>(rd::<usize>(sectors + 0x220) + number) == 0 {
        return 0;
    }
    rd(rd::<usize>(sectors + 0x218) + number * 8)
}

/// Number of the first free post in a sector, or -1.
unsafe fn free_post(sectors: usize, sector: usize, kind: i32) -> i32 {
    let posts_of: FnPostsOf = core::mem::transmute(BASE.load(Ordering::Relaxed) + 0x70DF70);
    let list = posts_of(sectors, sector, kind);
    let (count, posts): (i32, usize) = (rd(list + 4), rd(list + 8));
    for i in 0..count {
        let [a, b]: [i32; 2] = rd(posts + i as usize * 12);
        if a == -1 || b == -1 {
            return i;
        }
    }
    -1
}

/// All sectors with a free post, in the order in which the game looks at them.
unsafe fn open_posts(world: usize, sectors: usize, kind: i32, guards: bool) -> Option<&'static mut OpenPosts> {
    // While the answers are compared with the game's, the list is always fresh.
    let step = if CFG.sim_verify { PART } else { STEP };
    let known = &mut *(&raw mut OPEN_POSTS);
    let i = known.iter().position(|k| k.kind == kind || k.kind == 0)?;
    let known = &mut known[i];
    if known.kind == kind && known.step == step {
        return Some(known);
    }
    known.kind = kind;
    known.step = step;
    known.count = 0;
    let count = rd::<i32>(sectors + 0x214) as usize;
    let table: usize = rd(sectors + 0x218);
    let class_of: FnSectorClass = core::mem::transmute(BASE.load(Ordering::Relaxed) + 0x517D10);
    let mut open = 0;
    for i in 0..count {
        if i + 8 < count {
            prefetch(rd::<usize>(table + (i + 8) * 8) + 0x80);
            prefetch(rd::<usize>(table + (i + 8) * 8) + 0xC0);
        }
        let sector = sector_at(sectors, i);
        if sector != 0 && free_post(sectors, sector, kind) >= 0 {
            // First collected in the second half, then sorted into the first.
            known.sectors[MAX_SECTORS + open] = i as u16;
            // Guards first look at the sectors that the timetable marks with 2, then with 1.
            CLASSES[open] =
                if guards { class_of(world + 0x2B38, rd(sector + 0x30)).clamp(0, 3) as u8 } else { 0 };
            open += 1;
        }
    }
    let first: &[u8] = if guards { &[2, 1] } else { &[] };
    let mut order = 0;
    for class in first {
        for i in 0..open {
            if CLASSES[i] == *class {
                // Both lists together are longer than the first half only if every sector is
                // open and marked. The game then finds a post in the first ones anyway.
                if order + open >= MAX_SECTORS {
                    return None;
                }
                known.sectors[order] = known.sectors[MAX_SECTORS + i];
                order += 1;
            }
        }
    }
    known.sectors.copy_within(MAX_SECTORS..MAX_SECTORS + open, order);
    known.count = order + open;
    Some(known)
}

unsafe fn find_sector(world: usize, sectors: usize, person: usize) -> Option<[i32; 2]> {
    let kind: i32 = rd(person + 0x40);
    // Two special orders have rules of their own.
    if kind == 0x69 && matches!(rd::<i32>(person + 0xB7C), 2 | 3) {
        return None;
    }
    let guards = matches!(kind, 0x69 | 0x6B | 0x78 | 0x79);
    let known = open_posts(world, sectors, kind, guards)?;
    let may_enter: FnMayEnter = core::mem::transmute(BASE.load(Ordering::Relaxed) + 0x70EFE0);
    for number in &mut known.sectors[..known.count] {
        if *number == FULL {
            continue;
        }
        let sector = sector_at(sectors, *number as usize);
        let post = if sector != 0 { free_post(sectors, sector, kind) } else { -1 };
        if post < 0 {
            *number = FULL; // taken in the meantime
            continue;
        }
        let (x, y): (f32, f32) = (rd(sector + 0x4C), rd(sector + 0x50));
        if may_enter(sectors, x as i32, y as i32, person) != 0 {
            return Some([post, rd(sector + 0x30)]);
        }
    }
    Some([-1; 2])
}

unsafe extern "C" fn hook_find_sector(sectors: usize, out: *mut [i32; 2], person: usize) -> u8 {
    let orig: FnFindSector = core::mem::transmute(ORIG_FIND_SECTOR.load(Ordering::Relaxed));
    let world = in_step();
    if world == 0
        || person == 0
        || sectors != world + 0x1D10
        || !matches!(rd::<i32>(person + 0x40), 0x69 | 0x6B | 0x6E | 0x6F | 0x71..=0x73 | 0x78 | 0x79 | 0x173)
        || !(0..=MAX_SECTORS as i32).contains(&rd::<i32>(sectors + 0x214))
    {
        return orig(sectors, out, person);
    }
    let Some(found) = find_sector(world, sectors, person) else {
        return orig(sectors, out, person);
    };
    if CFG.sim_verify {
        let mut game = [-1; 2];
        let answer = orig(sectors, &mut game, person);
        CHECKED[2] += 1;
        WRONG[2] += (answer != (found[0] >= 0) as u8 || (answer != 0 && game != found)) as u32;
    }
    if found[0] < 0 {
        return 0;
    }
    ptr::write_unaligned(out, found);
    1
}

// ----------------------------------------------------------------------------
// Rooms of one kind for one person (0x7BEBC0). The game loads every room to look at its kind.
// A small table answers that, and only rooms of the right kind are loaded.
// ----------------------------------------------------------------------------

type FnFindRooms = unsafe extern "C" fn(usize, i32, usize, usize, i32) -> usize;
static ORIG_FIND_ROOMS: AtomicUsize = AtomicUsize::new(0);
const MAX_ROOMS: usize = 4096;
/// Kind of every room, valid for the current part of a step while the number is not 0.
static mut ROOM_KINDS: [i32; MAX_ROOMS] = [0; MAX_ROOMS];
static ROOM_COUNT: AtomicU32 = AtomicU32::new(0);
/// The loop of the game sees this room instead of a room of another kind. Its kind fits nobody.
static NO_ROOM: [i32; 64] = [i32::MIN; 64];

unsafe extern "C" fn hook_find_rooms(world: usize, kind: i32, person: usize, out: usize, open_only: i32) -> usize {
    let orig: FnFindRooms = core::mem::transmute(ORIG_FIND_ROOMS.load(Ordering::Relaxed));
    if in_step() == world && ROOM_COUNT.load(Ordering::Relaxed) == 0 {
        let count: i32 = rd(world + 0x449C);
        let (rooms, used): (*const usize, *const u8) = (rd(world + 0x44A0), rd(world + 0x44A8));
        if (1..=MAX_ROOMS as i32).contains(&count) {
            for i in 0..count as usize {
                if i + 12 < count as usize {
                    prefetch(*rooms.add(i + 12) + 0x38);
                }
                ROOM_KINDS[i] = if *used.add(i) != 0 { rd(*rooms.add(i) + 0x38) } else { i32::MIN };
            }
            ROOM_COUNT.store(count as u32, Ordering::Release);
        }
    }
    orig(world, kind, person, out, open_only)
}

#[inline(always)]
unsafe fn prefetch(address: usize) {
    use core::arch::x86_64::{_mm_prefetch, _MM_HINT_T0};
    _mm_prefetch::<_MM_HINT_T0>(address as *const i8);
}

/// The player can change rooms while a step pauses.
// ----------------------------------------------------------------------------
// Entry of one guard in a list of all guards (0x5E4FE0). Every guard asks in every step and the
// game compares the whole list. The place where the entry was last time is tried first.
// ----------------------------------------------------------------------------

const ENTRY_SLOTS: usize = 8192;
static mut ENTRY_PLACES: [u32; ENTRY_SLOTS] = [0; ENTRY_SLOTS];

unsafe extern "C" fn hook_find_entry(list: usize, id: *const [i32; 2]) -> usize {
    let entries: *const usize = rd(list + 0x8);
    let count: i32 = rd(list + 0x14);
    let id = *id;
    if count <= 0 || id[0] == -1 || id[1] == -1 {
        return 0;
    }
    let count = count as usize;
    // Object ids are unique, so there is at most one entry per object.
    let place = &mut *(&raw mut ENTRY_PLACES).cast::<u32>().add(id[0] as u32 as usize % ENTRY_SLOTS);
    if (*place as usize) < count {
        let entry = *entries.add(*place as usize);
        if rd::<[i32; 2]>(entry) == id {
            return entry;
        }
    }
    for i in 0..count {
        let entry = *entries.add(i);
        if rd::<[i32; 2]>(entry) == id {
            *place = i as u32;
            return entry;
        }
    }
    0
}

// ----------------------------------------------------------------------------

unsafe extern "C" {
    fn yester_ahead_jobs();
    fn yester_ahead_objects();
    fn yester_near();
    fn yester_room();
}

// Both replace "load the object, load its type" and first request the data of a later object.
// Reading ahead cannot fail, even when a table slot is unused.
core::arch::global_asm!(
    // rax = table, r12 = index, rcx = world; result rdi, r11
    ".globl yester_ahead_jobs",
    "yester_ahead_jobs:",
    "mov rdi, [rax+r12*8]",
    "lea r11d, [r12+16]",
    "cmp r11d, [rcx+0x44B4]",
    "jge 2f",
    "mov r11, [rax+r12*8+128]",
    "prefetcht0 [r11+0x40]",
    "2:",
    "movsxd r11, dword ptr [rdi+0x40]",
    "ret",
    // rax = table, rsi = index, rdi = world; result rbx, rax
    ".globl yester_ahead_objects",
    "yester_ahead_objects:",
    "mov dword ptr [rip + {progress}], esi",
    "mov rbx, [rax+rsi*8]",
    "lea ecx, [rsi+10]",
    "cmp ecx, [rdi+0x44B4]",
    "jge 2f",
    "mov rcx, [rax+rsi*8+80]",
    "prefetcht0 [rcx]",
    "prefetcht0 [rcx+0x40]",
    "mov rcx, [rax+rsi*8+24]",
    "prefetcht0 [rcx+0x80]",
    "prefetcht0 [rcx+0x2C0]",
    "prefetcht0 [rcx+0x300]",
    "2:",
    "movsxd rax, dword ptr [rbx+0x40]",
    "ret",
    // Avoiding other people (0x533950): the game compares distances last, after five checks that
    // all load data of the other person. None of them changes anything, so the distance can
    // decide first. The limit is a little wider than the game's 1.0, which still decides.
    // rdx = index, rbp = world, rsi = person; result rbx, 0 = too far away
    ".globl yester_near",
    "yester_near:",
    "mov rax, [rbp+0x44B8]",
    "mov rbx, [rax+rdx*8]",
    "test rbx, rbx",
    "jz 2f",
    "movss xmm0, dword ptr [rsi+0x48]",
    "movss xmm1, dword ptr [rsi+0x4C]",
    "subss xmm0, dword ptr [rbx+0x48]",
    "subss xmm1, dword ptr [rbx+0x4C]",
    "mulss xmm0, xmm0",
    "mulss xmm1, xmm1",
    "addss xmm0, xmm1",
    "mov eax, 0x3F8147AE", // 1.01
    "movd xmm1, eax",
    "comiss xmm0, xmm1",
    "jbe 2f",
    "xor ebx, ebx",
    "2:",
    "ret",
    // rbx = world, rdi = index, [rbp+0x67] = wanted kind; result rsi = room
    ".globl yester_room",
    "yester_room:",
    "mov rax, [rbx+0x44A0]",
    "mov rsi, [rax+rdi*8]",
    "cmp edi, dword ptr [rip + {rooms}]",
    "jae 2f",
    "lea rax, [rip + {kinds}]",
    "mov eax, [rax+rdi*4]",
    "cmp eax, [rbp+0x67]",
    "je 2f",
    "lea rsi, [rip + {no_room}]",
    "2:",
    "ret",
    progress = sym prepare::PROGRESS,
    rooms = sym ROOM_COUNT,
    kinds = sym ROOM_KINDS,
    no_room = sym NO_ROOM,
);

/// Replaces the bytes `old` at `place` with a call to `code`, through free padding nearby.
pub unsafe fn call_instead(base: usize, place: usize, old: &[u8], padding: usize, code: usize) -> bool {
    if !check_bytes(base + place, old) || !check_bytes(base + padding, &[0xCC; 14]) {
        return false;
    }
    let mut jump = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    jump[6..].copy_from_slice(&(code as u64).to_le_bytes());
    // call; 3-byte nop; 3 single nops
    let mut call = [0xE8, 0, 0, 0, 0, 0x0F, 0x1F, 0x00, 0x90, 0x90, 0x90];
    call[1..5].copy_from_slice(&((padding as i64 - place as i64 - 5) as i32).to_le_bytes());
    write_code_bytes(base + padding, &jump) && write_code_bytes(base + place, &call[..old.len()])
}

/// 0x61AEA0 starts with 7 plain bytes and one instruction that depends on its address.
unsafe fn install_tiles(base: usize) -> bool {
    let start = [0x40, 0x53, 0x56, 0x48, 0x83, 0xEC, 0x38, 0x48, 0x8B, 0x05, 0x52, 0xCA, 0x73, 0x00];
    if !check_bytes(base + 0x61AEA0, &start) {
        return false;
    }
    TILES = VirtualAlloc(
        ptr::null_mut(),
        TILE_SLOTS * core::mem::size_of::<Tile>(),
        MEM_COMMIT | MEM_RESERVE,
        PAGE_READWRITE,
    ) as *mut Tile;
    // The same instructions with the address written out, then on to the rest.
    let mut code = [0u8; 34];
    code[..7].copy_from_slice(&start[..7]);
    code[7..9].copy_from_slice(&[0x48, 0xB8]); // mov rax, address
    code[9..17].copy_from_slice(&((base + 0xD57900) as u64).to_le_bytes());
    code[17..20].copy_from_slice(&[0x48, 0x8B, 0x00]); // mov rax, [rax]
    code[20..26].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
    code[26..].copy_from_slice(&((base + 0x61AEAE) as u64).to_le_bytes());
    let original = alloc_trampoline_stub(&code);
    if TILES.is_null() || original == 0 {
        return false;
    }
    ORIG_TILE.store(original, Ordering::Release);
    install_replace(base + 0x61AEA0, &start, hook_tile as *const () as usize)
}

pub unsafe fn install(base: usize, log: &mut LogBuf) {
    BASE.store(base, Ordering::Release);
    if CFG.step_lookups {
        let zombies = sim::detour(
            base + 0x7E9D20,
            &[0x48, 0x8B, 0xC4, 0x4C, 0x89, 0x48, 0x20, 0x48, 0x89, 0x48, 0x08, 0x55, 0x48, 0x8D, 0x68, 0xA1],
            hook_find_zombie as *const () as usize,
            &ORIG_FIND_ZOMBIE,
        );
        let tiles = install_tiles(base) as u32;
        let jobs = call_instead(
            base,
            0x7A28C9,
            &[0x4A, 0x8B, 0x3C, 0xE0, 0x4C, 0x63, 0x5F, 0x40],
            0x7B9791,
            yester_ahead_jobs as *const () as usize,
        ) as u32;
        let objects = call_instead(
            base,
            0x7BBB33,
            &[0x48, 0x8B, 0x1C, 0xF0, 0x48, 0x63, 0x43, 0x40],
            0x7BA811,
            yester_ahead_objects as *const () as usize,
        ) as u32;
        let kinds = call_instead(
            base,
            0x7BECBD,
            &[0x48, 0x8B, 0x83, 0xA0, 0x44, 0x00, 0x00, 0x48, 0x8B, 0x34, 0xF8],
            0x7BF562,
            yester_room as *const () as usize,
        ) as u32;
        let near = call_instead(
            base,
            0x533C95,
            &[0x48, 0x8B, 0x85, 0xB8, 0x44, 0x00, 0x00, 0x48, 0x8B, 0x1C, 0xD0],
            0x541C41,
            yester_near as *const () as usize,
        ) as u32;
        let entries = install_replace(
            base + 0x5E4FE0,
            &[0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x89, 0x7C, 0x24, 0x10, 0x48, 0x63, 0x41, 0x14],
            hook_find_entry as *const () as usize,
        ) as u32;
        let posts = sim::detour(
            base + 0x70D5A0,
            &[0x48, 0x8B, 0xC4, 0x4C, 0x89, 0x40, 0x18, 0x48, 0x89, 0x50, 0x10, 0x48, 0x89, 0x48, 0x08],
            hook_find_sector as *const () as usize,
            &ORIG_FIND_SECTOR,
        );
        let rooms = sim::detour(
            base + 0x7BEBC0,
            &[0x48, 0x8B, 0xC4, 0x4C, 0x89, 0x48, 0x20, 0x4C, 0x89, 0x40, 0x18, 0x89, 0x50, 0x10, 0x48, 0x89, 0x48, 0x08],
            hook_find_rooms as *const () as usize,
            &ORIG_FIND_ROOMS,
        );
        log.push_bytes(b"[OK]   step_lookups: zombies, tiles, posts, guard entries, rooms, distances, reading ahead (");
        log.push_u32(zombies + tiles + posts + entries + rooms + kinds + near + jobs + objects);
        log.push_bytes(b"/9)\n");
    } else {
        log.push_bytes(b"[SKIP] step_lookups: disabled\n");
    }
    if CFG.idle_search_seconds != 0 {
        let n = sim::detour(
            base + 0x546CC0,
            &[0x40, 0x57, 0x48, 0x83, 0xEC, 0x30, 0x48, 0xC7, 0x44, 0x24, 0x20, 0xFE, 0xFF, 0xFF, 0xFF],
            hook_find_post as *const () as usize,
            &ORIG_FIND_POST,
        );
        log.push_bytes(b"[OK]   idle_search_seconds: idle staff look for a post every ");
        log.push_u32(CFG.idle_search_seconds);
        log.push_bytes(b" game seconds (");
        log.push_u32(n);
        log.push_bytes(b"/1)\n");
    }
}
