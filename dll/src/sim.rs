//! Simulation fixes for mega-prisons.
//!
//! The game answers several "which character ..." questions by walking the complete object
//! table (about 38,000 entries in a large prison) although it also keeps a list of the
//! characters alone (about 4,700). These replacements walk the short list. They return
//! exactly what the original returns; `sim_verify=1` runs both and counts differences.
//!
//! `reform_rescan_minutes` is the one deliberate behaviour change: when a reform programme
//! could not enrol anybody, it tries again after that many game minutes, not every tick.

use super::*;
use core::arch::x86_64::{
    _MM_HINT_T0, _mm_cvtss_f32, _mm_cvttss_si32, _mm_prefetch, _mm_set_ss, _mm_sqrt_ss,
};

const PRISONER: i32 = 0x6D;
const DOG_HANDLER: i32 = 0x6F;

#[inline(always)]
unsafe fn rd<T: Copy>(addr: usize) -> T {
    ptr::read_unaligned(addr as *const T)
}

#[inline(always)]
pub unsafe fn prefetch(addr: usize) {
    _mm_prefetch::<_MM_HINT_T0>(addr as *const i8);
}

#[inline(always)]
unsafe fn current_world() -> usize {
    let app: usize = rd(EXE_BASE.load(Ordering::Relaxed) + 0xD57900);
    if app == 0 { 0 } else { rd(app + 0x198) }
}

fn is_guard(kind: i32) -> bool {
    (0x69..=0x6C).contains(&kind) || kind == 0x7B
}

/// The game's own test for "this object type is a character".
unsafe fn is_character_type(kind: i32) -> bool {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let types: usize = rd(base + 0xDECCA0);
    let count: i32 = rd(base + 0xE085CC);
    let props = if kind >= 0 && kind < count { types + kind as usize * 0x198 } else { types };
    rd::<u8>(props + 0x98) & 2 != 0
}

/// Object at a table index, or 0 when that slot is unused.
#[inline(always)]
unsafe fn table_object(world: usize, index: i32) -> usize {
    if index < 0 || index >= rd::<i32>(world + 0x44B4) {
        return 0;
    }
    let used: usize = rd(world + 0x44C0);
    if rd::<u8>(used + index as usize) == 0 {
        return 0;
    }
    let objects: usize = rd(world + 0x44B8);
    rd(objects + index as usize * 8)
}

/// Resolves an object id the way the game does: every part must be set and must match.
#[inline(always)]
unsafe fn resolve(world: usize, unique: i32, index: i32) -> usize {
    let obj = table_object(world, index);
    if obj == 0
        || unique == -1
        || rd::<i32>(obj + 0x38) != unique
        || rd::<i32>(obj + 0x3C) != index
    {
        return 0;
    }
    obj
}

#[inline(always)]
pub unsafe fn character_list(world: usize) -> &'static [usize] {
    let list: *const usize = rd(world + 0x4588);
    let count: i32 = rd(world + 0x4594);
    if list.is_null() || count <= 0 {
        return &[];
    }
    core::slice::from_raw_parts(list, count as usize)
}

// ----------------------------------------------------------------------------
// Is the character list complete? Checked when a world starts and now and then.
// ----------------------------------------------------------------------------

static LIST_WORLD: AtomicUsize = AtomicUsize::new(0);
static LIST_OK: AtomicBool = AtomicBool::new(false);
static mut WORLD_TICKS: u32 = 0;

#[inline(always)]
fn list_trusted(world: usize) -> bool {
    LIST_OK.load(Ordering::Relaxed) && LIST_WORLD.load(Ordering::Relaxed) == world
}

unsafe fn audit_list(world: usize) -> bool {
    let relevant = |obj: usize| {
        let kind: i32 = rd(obj + 0x40);
        is_character_type(kind) || is_guard(kind) || kind == PRISONER || kind == DOG_HANDLER
    };
    let mut in_table = 0u32;
    for index in 0..rd::<i32>(world + 0x44B4) {
        let obj = table_object(world, index);
        in_table += (obj != 0 && relevant(obj)) as u32;
    }
    let mut in_list = 0u32;
    for &obj in character_list(world) {
        in_list += (table_object(world, rd(obj + 0x3C)) == obj && relevant(obj)) as u32;
    }
    in_table == in_list
}

// ----------------------------------------------------------------------------
// Which character holds a job? (0x794B90)
// ----------------------------------------------------------------------------

unsafe fn job_holder_from_table(world: usize, job: i32) -> u64 {
    for index in 0..rd::<i32>(world + 0x44B4) {
        let obj = table_object(world, index);
        if obj != 0 && is_character_type(rd(obj + 0x40)) && rd::<i32>(obj + 0x320) == job {
            return rd(obj + 0x38);
        }
    }
    u64::MAX
}

unsafe fn job_holder_from_list(world: usize, job: i32) -> u64 {
    let list = character_list(world);
    let mut best = i32::MAX;
    let mut id = u64::MAX;
    for (i, &obj) in list.iter().enumerate() {
        if let Some(&ahead) = list.get(i + 12) {
            prefetch(ahead + 0x320);
        }
        if rd::<i32>(obj + 0x320) != job {
            continue;
        }
        // The original returns the first match in table order.
        let index: i32 = rd(obj + 0x3C);
        if index < best
            && table_object(world, index) == obj
            && is_character_type(rd(obj + 0x40))
        {
            best = index;
            id = rd(obj + 0x38);
        }
    }
    id
}

pub unsafe extern "C" fn hook_job_holder(_queue: *mut c_void, out: *mut u64, job: i32) -> *mut u64 {
    if job == -1 {
        *out = u64::MAX;
        return out;
    }
    let world = current_world();
    let id = if list_trusted(world) {
        let id = job_holder_from_list(world, job);
        if CFG.sim_verify {
            verify(0, id == job_holder_from_table(world, job));
        }
        id
    } else {
        job_holder_from_table(world, job)
    };
    *out = id;
    out
}

// ----------------------------------------------------------------------------
// How many build or repair jobs does a sector have for one object type? (0x7A07B0)
// ----------------------------------------------------------------------------

type FnCountJobs = unsafe extern "C" fn(*mut c_void, i32, i32, i32) -> i32;
pub static ORIG_COUNT_JOBS: AtomicUsize = AtomicUsize::new(0);

pub unsafe extern "C" fn hook_count_jobs(
    queue: *mut c_void,
    sector: i32,
    kind: i32,
    subtype: i32,
) -> i32 {
    let total = match job_rows(queue as usize) {
        Some(rows) => count_rows(rows, sector, kind, subtype),
        None => count_jobs(queue as usize, sector, kind, subtype),
    };
    if CFG.sim_verify {
        let orig: FnCountJobs = core::mem::transmute(ORIG_COUNT_JOBS.load(Ordering::Relaxed));
        verify(1, total == orig(queue, sector, kind, subtype));
    }
    total
}

/// Everything a count needs to know about one build or repair job.
#[repr(C)]
#[derive(Copy, Clone)]
struct JobRow {
    sector: i32,
    kind: i32,
    subtype: i32,
    weight: i32,
}

const MAX_JOB_ROWS: usize = 65_536;
/// Rows of the current part of a step, and the part, list and length they were made from.
static mut JOB_ROWS: *mut JobRow = core::ptr::null_mut();
static mut JOB_ROW_COUNT: usize = 0;
static mut JOB_ROWS_FROM: (u32, usize, i32) = (0, 0, 0);

/// Hundreds of counts per step look at the same jobs, which lie scattered in memory.
/// One pass collects them. It is repeated when the number of jobs changes.
unsafe fn job_rows(queue: usize) -> Option<&'static [JobRow]> {
    let world = crate::lookups::in_step();
    let count: i32 = rd(queue + 0x54);
    if world == 0 || world != current_world() || !(1..=MAX_JOB_ROWS as i32).contains(&count) {
        return None;
    }
    if JOB_ROWS.is_null() {
        JOB_ROWS = crate::VirtualAlloc(
            core::ptr::null_mut(),
            MAX_JOB_ROWS * core::mem::size_of::<JobRow>(),
            crate::MEM_COMMIT | crate::MEM_RESERVE,
            crate::PAGE_READWRITE,
        ) as *mut JobRow;
        if JOB_ROWS.is_null() {
            return None;
        }
    }
    let from = (crate::lookups::part(), rd::<usize>(queue + 0x48), count);
    if JOB_ROWS_FROM != from {
        let jobs = core::slice::from_raw_parts(from.1 as *const usize, count as usize);
        let sector_map: usize = rd(world + 0x1D48);
        let width: i32 = rd(world + 0x60);
        let height: i32 = rd(world + 0x64);
        let outside: i32 = rd(EXE_BASE.load(Ordering::Relaxed) + 0xD2CA40);
        let mut rows = 0;
        for (i, &job) in jobs.iter().enumerate() {
            if let Some(&ahead) = jobs.get(i + 12) {
                prefetch(ahead + 0x20);
                prefetch(ahead + 0xC0);
            }
            if !matches!(rd::<i32>(job + 0x20), 3 | 5) {
                continue;
            }
            let x: i32 = rd(job + 0x24);
            let y: i32 = rd(job + 0x28);
            let sector = if sector_map != 0 && x >= 0 && y >= 0 && x < width && y < height {
                rd(sector_map + (width * y + x) as usize * 20)
            } else {
                outside
            };
            let obj = resolve(world, rd(job + 0xC0), rd(job + 0xC4));
            let kind = if obj == 0 { -1 } else { rd(obj + 0x40) };
            let (subtype, weight) =
                if kind == 2 { (rd(obj + 0x238), rd(obj + 0x23C)) } else { (0, 1) };
            *JOB_ROWS.add(rows) = JobRow { sector, kind, subtype, weight };
            rows += 1;
        }
        JOB_ROW_COUNT = rows;
        JOB_ROWS_FROM = from;
    }
    Some(core::slice::from_raw_parts(JOB_ROWS, JOB_ROW_COUNT))
}

fn count_rows(rows: &[JobRow], sector: i32, kind: i32, subtype: i32) -> i32 {
    let mut total = 0i32;
    for row in rows {
        // Without a wanted kind every job counts once.
        let (fits, weight) = match kind {
            -1 => (true, 1),
            2 => (row.kind == 2 && row.subtype == subtype, row.weight),
            _ => (row.kind == kind, 1),
        };
        total = total.wrapping_add(if fits && row.sector == sector { weight } else { 0 });
    }
    total
}

unsafe fn count_jobs(queue: usize, sector: i32, kind: i32, subtype: i32) -> i32 {
    let count: i32 = rd(queue + 0x54);
    if count <= 0 {
        return 0;
    }
    let jobs = core::slice::from_raw_parts(rd::<*const usize>(queue + 0x48), count as usize);
    let world = current_world();
    let sector_map: usize = rd(world + 0x1D48);
    let width: i32 = rd(world + 0x60);
    let height: i32 = rd(world + 0x64);
    let outside: i32 = rd(EXE_BASE.load(Ordering::Relaxed) + 0xD2CA40);

    let mut total = 0i32;
    for (i, &job) in jobs.iter().enumerate() {
        if let Some(&ahead) = jobs.get(i + 8) {
            prefetch(ahead + 0x20);
        }
        if !matches!(rd::<i32>(job + 0x20), 3 | 5) {
            continue;
        }
        let x: i32 = rd(job + 0x24);
        let y: i32 = rd(job + 0x28);
        let here = if sector_map != 0 && x >= 0 && y >= 0 && x < width && y < height {
            rd(sector_map + (width * y + x) as usize * 20)
        } else {
            outside
        };
        if here != sector {
            continue;
        }
        let mut weight = 1;
        if kind != -1 {
            let obj = resolve(world, rd(job + 0xC0), rd(job + 0xC4));
            if obj == 0 || rd::<i32>(obj + 0x40) != kind {
                continue;
            }
            if kind == 2 {
                if rd::<i32>(obj + 0x238) != subtype {
                    continue;
                }
                weight = rd(obj + 0x23C);
            }
        }
        total = total.wrapping_add(weight);
    }
    total
}

// ----------------------------------------------------------------------------
// How much staff is assigned to a target, counting far away staff half? (0x7C68B0)
// ----------------------------------------------------------------------------

type FnPresence = unsafe extern "C" fn(*mut c_void, *const i32) -> i32;
pub static ORIG_PRESENCE: AtomicUsize = AtomicUsize::new(0);

pub unsafe extern "C" fn hook_presence(world: *mut c_void, target: *const i32) -> i32 {
    let orig: FnPresence = core::mem::transmute(ORIG_PRESENCE.load(Ordering::Relaxed));
    if !list_trusted(world as usize) {
        return orig(world, target);
    }
    let total = presence(world as usize, *target, *target.add(1));
    if CFG.sim_verify {
        verify(2, total == orig(world, target));
    }
    total
}

unsafe fn presence(world: usize, unique: i32, index: i32) -> i32 {
    let target = resolve(world, unique, index);
    if target == 0 {
        return 0;
    }
    let base = EXE_BASE.load(Ordering::Relaxed);
    let incapacitated: unsafe extern "C" fn(usize) -> u8 = core::mem::transmute(base + 0x5434D0);
    let prisoner_helps: unsafe extern "C" fn(usize) -> u8 = core::mem::transmute(base + 0x6C2FA0);
    let same_sector: unsafe extern "C" fn(usize, i32, i32, i32, i32) -> u8 =
        core::mem::transmute(base + 0x70F260);
    let sectors = current_world() + 0x1D10;
    let cell = |obj: usize, offset: usize| _mm_cvttss_si32(_mm_set_ss(rd(obj + offset)));
    let assigned = |obj: usize, offset: usize| {
        rd::<i32>(obj + offset) == unique && rd::<i32>(obj + offset + 4) == index
    };
    let near = |obj: usize| {
        if same_sector(sectors, cell(target, 0x48), cell(target, 0x4C), cell(obj, 0x48), cell(obj, 0x4C)) == 0 {
            return None;
        }
        let dx = rd::<f32>(target + 0x48) - rd::<f32>(obj + 0x48);
        let dy = rd::<f32>(target + 0x4C) - rd::<f32>(obj + 0x4C);
        let distance = _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(dx * dx + dy * dy)));
        Some(!(distance >= 10.0))
    };
    let able = |obj: usize| {
        1.0 > rd::<f32>(obj + 0x68) || rd::<u32>(obj + 0x9E8) & 0x400_0000 != 0
    };

    let list = character_list(world);
    let mut halves = 0i32;
    for (i, &obj) in list.iter().enumerate() {
        if let Some(&ahead) = list.get(i + 12) {
            prefetch(ahead + 0x40);
        }
        // The id comparison comes first here: it rejects nearly everybody.
        let kind: i32 = rd(obj + 0x40);
        let offset = match kind {
            PRISONER => 0xA24,
            DOG_HANDLER => 0xB30,
            _ if is_guard(kind) => 0xB80,
            _ => continue,
        };
        if !assigned(obj, offset)
            || table_object(world, rd(obj + 0x3C)) != obj
            || incapacitated(obj) != 0
        {
            continue;
        }
        let counts = if kind == PRISONER {
            rd::<u8>(obj + 0x30A) == 0 && prisoner_helps(obj) != 0
        } else {
            able(obj)
        };
        if !counts {
            continue;
        }
        halves += match near(obj) {
            Some(true) => 2,
            // A dog handler who is far away does not count at all.
            _ if kind == DOG_HANDLER => 0,
            _ => 1,
        };
    }
    halves / 2
}

// ----------------------------------------------------------------------------
// Who qualifies for a reform programme? (0x6DF6A0)
// ----------------------------------------------------------------------------

type FnCandidates = unsafe extern "C" fn(*mut c_void, i32, *mut c_void, u8, u8);
pub static ORIG_CANDIDATES: AtomicUsize = AtomicUsize::new(0);
const PROGRAM_TYPES: usize = 64;
static mut EMPTY_UNTIL: [i64; PROGRAM_TYPES * 2] = [i64::MIN; PROGRAM_TYPES * 2];
static mut EMPTY_WORLD: usize = 0;

pub unsafe extern "C" fn hook_candidates(
    system: *mut c_void,
    program: i32,
    out: *mut c_void,
    allow_enrolled: u8,
    available_now: u8,
) {
    let orig: FnCandidates = core::mem::transmute(ORIG_CANDIDATES.load(Ordering::Relaxed));
    let world = current_world();
    let out_count = (out as usize + 0x0C) as *const i32;
    // available_now is only set by the simulation. The reports window always gets a full search.
    if available_now != 1
        || world == 0
        || system as usize != world + 0x2340
        || !(0..PROGRAM_TYPES as i32).contains(&program)
        || *out_count != 0
        || CFG.reform_rescan_minutes == 0
    {
        return orig(system, program, out, allow_enrolled, available_now);
    }
    if EMPTY_WORLD != world {
        EMPTY_WORLD = world;
        EMPTY_UNTIL = [i64::MIN; PROGRAM_TYPES * 2];
    }
    let window = rescan_window(world, program as usize);
    let slot = program as usize * 2 + (allow_enrolled != 0) as usize;
    if ENROL_WAITS || EMPTY_UNTIL[slot] == window {
        STATS.reform_skipped += 1;
        if CFG.sim_verify {
            orig(system, program, out, allow_enrolled, available_now);
            STATS.reform_late += (*out_count != 0) as u32;
        }
        return;
    }
    orig(system, program, out, allow_enrolled, available_now);
    STATS.reform_searches += 1;
    if *out_count == 0 {
        EMPTY_UNTIL[slot] = window;
    } else {
        STATS.reform_found += 1;
    }
}

/// Number of the current rescan interval. The key gives everyone their own moment within
/// the interval, which spreads the searches over many ticks.
unsafe fn rescan_window(world: usize, key: usize) -> i64 {
    let minutes: f64 = rd(world + 0x80);
    (minutes / CFG.reform_rescan_minutes as f64 + (key % 64) as f64 * 0.381_966) as i64
}

// ----------------------------------------------------------------------------
// Fill the free places of a reform programme (0x6DF140)
//
// Many programmes find candidates of whom nobody can join, for example because their day is
// full. The game then tests every candidate again in every tick. Existing students are still
// checked every tick here; only the search for new ones waits.
// ----------------------------------------------------------------------------

type FnEnrol = unsafe extern "C" fn(*mut c_void, *mut c_void);
pub static ORIG_ENROL: AtomicUsize = AtomicUsize::new(0);

#[derive(Copy, Clone)]
struct FailedEnrol {
    program: usize,
    window: i64,
    students: i32,
}

const FAILED_SLOTS: usize = 1024;
static mut FAILED_ENROLS: [FailedEnrol; FAILED_SLOTS] =
    [FailedEnrol { program: 0, window: 0, students: 0 }; FAILED_SLOTS];
static mut ENROL_WAITS: bool = false;

pub unsafe extern "C" fn hook_enrol(system: *mut c_void, program: *mut c_void) {
    let orig: FnEnrol = core::mem::transmute(ORIG_ENROL.load(Ordering::Relaxed));
    let world = current_world();
    if program.is_null() || world == 0 || CFG.reform_rescan_minutes == 0 {
        return orig(system, program);
    }
    let address = program as usize;
    let key = address >> 5;
    let failed = &mut *(&raw mut FAILED_ENROLS).cast::<FailedEnrol>().add(key % FAILED_SLOTS);
    let window = rescan_window(world, key);
    let before: i32 = rd(address + 0x94);
    ENROL_WAITS =
        failed.program == address && failed.window == window && failed.students == before;
    let waited = ENROL_WAITS;
    orig(system, program);
    ENROL_WAITS = false;
    if !waited && rd::<i32>(address + 0x94) == before {
        *failed = FailedEnrol { program: address, window, students: before };
    }
}

// ----------------------------------------------------------------------------
// The student index must be refreshed only when a programme's student list changed
// ----------------------------------------------------------------------------

pub static UPDATE_THREAD: AtomicU32 = AtomicU32::new(0);
pub static UPDATE_WORLD: AtomicUsize = AtomicUsize::new(0);

/// False when the list is certainly not the student list of a reform programme.
#[inline]
pub unsafe fn may_be_student_list(list: usize) -> bool {
    let world = UPDATE_WORLD.load(Ordering::Relaxed);
    if world == 0 || UPDATE_THREAD.load(Ordering::Relaxed) != GetCurrentThreadId() {
        return true;
    }
    let programs: *const usize = rd(world + 0x2370);
    let count: i32 = rd(world + 0x237C);
    if programs.is_null() || count <= 0 {
        return true;
    }
    core::slice::from_raw_parts(programs, count as usize).contains(&list.wrapping_sub(0x88))
}

// ----------------------------------------------------------------------------
// Called around every World::Update
// ----------------------------------------------------------------------------

pub unsafe fn before_update(world: usize) {
    if LIST_WORLD.load(Ordering::Relaxed) != world {
        LIST_OK.store(false, Ordering::Relaxed);
        LIST_WORLD.store(world, Ordering::Relaxed);
        WORLD_TICKS = 0;
    }
    if CFG.character_list_opt && matches!(WORLD_TICKS % 4096, 0 | 200) {
        LIST_OK.store(audit_list(world), Ordering::Relaxed);
    }
    WORLD_TICKS = WORLD_TICKS.wrapping_add(1);
}

/// The world whose step is running on this thread right now, 0 for none.
pub unsafe fn set_updating(world: usize) {
    UPDATE_THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
    UPDATE_WORLD.store(world, Ordering::Relaxed);
}

pub unsafe fn after_update(world: usize, start: i64, end: i64) {
    if CFG.perf_stats || CFG.sim_verify {
        record_tick(world, start, end);
    }
}

// ----------------------------------------------------------------------------
// perf_stats=1: one line every five seconds in yester_stats.csv
// ----------------------------------------------------------------------------

struct Stats {
    file: usize,
    first: i64,
    window: i64,
    ticks: u32,
    spent: i64,
    slowest: i64,
    reform_searches: u32,
    reform_skipped: u32,
    reform_found: u32,
    reform_late: u32,
    checks: [u32; 3],
    differences: [u32; 3],
}

static mut STATS: Stats = Stats {
    file: 0,
    first: 0,
    window: 0,
    ticks: 0,
    spent: 0,
    slowest: 0,
    reform_searches: 0,
    reform_skipped: 0,
    reform_found: 0,
    reform_late: 0,
    checks: [0; 3],
    differences: [0; 3],
};

unsafe fn verify(which: usize, same: bool) {
    STATS.checks[which] += 1;
    STATS.differences[which] += !same as u32;
}

/// How far the characters walk, to check that the length of a step does not change it.
static mut POSITIONS: [(i32, f32, f32); 16384] = [(0, 0.0, 0.0); 16384];
static mut WALKED: f64 = 0.0;
static mut WALKERS: u32 = 0;
static mut GAME_TIME: f64 = 0.0;
static mut GAME_BEFORE: f64 = 0.0;

unsafe fn record_walking(world: usize) {
    let minutes: f64 = rd(world + 0x80);
    let passed = (minutes - GAME_BEFORE) * 60_000.0;
    GAME_BEFORE = minutes;
    if (0.0..60_000.0).contains(&passed) {
        GAME_TIME += passed;
    }
    let positions = (&raw mut POSITIONS).cast::<(i32, f32, f32)>();
    for &obj in character_list(world) {
        let slot = &mut *positions.add(rd::<i32>(obj + 0x38) as usize & 16383);
        let now = (rd::<i32>(obj + 0x38), rd::<f32>(obj + 0x48), rd::<f32>(obj + 0x4C));
        if slot.0 == now.0 {
            let (dx, dy) = (now.1 - slot.1, now.2 - slot.2);
            let way = _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(dx * dx + dy * dy)));
            // More than two tiles is a teleport (loading, being carried), not walking.
            if way > 0.001 && way < 2.0 {
                WALKED += way as f64;
                WALKERS += 1;
            }
        }
        *slot = now;
    }
}

unsafe fn record_tick(world: usize, start: i64, end: i64) {
    record_walking(world);
    let stats = &mut *(&raw mut STATS);
    if stats.first == 0 {
        stats.first = start;
        stats.window = start;
    }
    stats.ticks += 1;
    stats.spent += end - start;
    stats.slowest = stats.slowest.max(end - start);
    let freq = QPC_FREQ.max(1);
    if end - stats.window < 5 * freq {
        return;
    }
    let mut line = LogBuf::new();
    if stats.file == 0 {
        stats.file = CreateFileA(
            b"yester_stats.csv\0".as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ,
            ptr::null(),
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            ptr::null_mut(),
        ) as usize;
        line.push_bytes(b"seconds,window_ms,ticks,avg_tick_us,max_tick_us,world_second,characters,objects,small_slabs,medium_chunks,heap_overflows,reform_searches,reform_skipped,reform_found,reform_late,handles_built,handles_reused,handlers_shared,handlers_unshared,slices,longest_slice_us,steps_dropped,game_ms,walked_centitiles,walkers,zombie_skips,tiles_asked,tiles_known,posts_asked,posts_waited,posts_failed,tiles_prepared,prepared_used,uploads,upload_used_mb,upload_reserved_mb,checked_draws,wrong_draws,draw_us,swap_us,sound_us,wait_picture_us,wait_systems_us,picture_us,systems_us,lists_us,sys_76cd70_us,sys_64f520_us,sys_5e4ed0_us,sys_4f7780_us,lists_kept,driver_waits_saved,rows_only,frames,late_frames,people_shown,checked_places,wrong_places,uneven_frames,delay_ms,need_searches,checked_needs,wrong_needs,checked_view,wrong_view,checked_zombies,checked_tiles,checked_posts,wrong_zombies,wrong_tiles,wrong_posts,list_ok,checked_jobholder,checked_jobs,checked_presence,wrong_jobholder,wrong_jobs,wrong_presence\n");
    }
    let us = |t: i64| (t * 1_000_000 / freq) as u32;
    let fields = [
        ((end - stats.first) / freq) as u32,
        ((end - stats.window) * 1000 / freq) as u32,
        stats.ticks,
        us(stats.spent / stats.ticks as i64),
        us(stats.slowest),
        (rd::<f64>(world + 0x80) * 60.0) as u32,
        rd::<i32>(world + 0x4594) as u32,
        rd::<i32>(world + 0x44B4) as u32,
        slabs_in_use(),
        chunks_in_use(),
        HEAP_OVERFLOWS.load(Ordering::Relaxed) as u32,
        stats.reform_searches,
        stats.reform_skipped,
        stats.reform_found,
        stats.reform_late,
        core::mem::take(&mut *(&raw mut scripts::BUILT)),
        core::mem::take(&mut *(&raw mut scripts::REUSED)),
        core::mem::take(&mut *(&raw mut scripts::SHARED)),
        core::mem::take(&mut *(&raw mut scripts::UNSHARED)),
        core::mem::take(&mut *(&raw mut steps::SLICES)),
        us(core::mem::take(&mut *(&raw mut steps::LONGEST_SLICE))),
        *(&raw const steps::DROPPED),
        core::mem::take(&mut *(&raw mut GAME_TIME)) as u32,
        (core::mem::take(&mut *(&raw mut WALKED)) * 100.0) as u32,
        core::mem::take(&mut *(&raw mut WALKERS)),
        core::mem::take(&mut *(&raw mut lookups::ZOMBIE_SKIPS)),
        core::mem::take(&mut *(&raw mut lookups::TILE_ASKED)),
        core::mem::take(&mut *(&raw mut lookups::TILE_KNOWN)),
        core::mem::take(&mut *(&raw mut lookups::POST_ASKED)),
        core::mem::take(&mut *(&raw mut lookups::POST_WAITED)),
        core::mem::take(&mut *(&raw mut lookups::POST_FAILED)),
        prepare::PREPARED.swap(0, Ordering::Relaxed),
        core::mem::take(&mut *(&raw mut lookups::PREPARED_USED)),
        core::mem::take(&mut *(&raw mut drawing::UPLOADS)),
        (core::mem::take(&mut *(&raw mut drawing::USED)) >> 20) as u32,
        (core::mem::take(&mut *(&raw mut drawing::RESERVED)) >> 20) as u32,
        drawing::DRAWS_CHECKED,
        drawing::DRAWS_WRONG,
        clock::SPENT[0].swap(0, Ordering::Relaxed),
        clock::SPENT[1].swap(0, Ordering::Relaxed),
        clock::SPENT[2].swap(0, Ordering::Relaxed),
        clock::SPENT[3].swap(0, Ordering::Relaxed),
        clock::SPENT[4].swap(0, Ordering::Relaxed),
        clock::SPENT[5].swap(0, Ordering::Relaxed),
        clock::SPENT[6].swap(0, Ordering::Relaxed),
        systems::SPENT[0].swap(0, Ordering::Relaxed),
        systems::SPENT[1].swap(0, Ordering::Relaxed),
        systems::SPENT[2].swap(0, Ordering::Relaxed),
        systems::SPENT[3].swap(0, Ordering::Relaxed),
        systems::SPENT[4].swap(0, Ordering::Relaxed),
        systems::KEPT.swap(0, Ordering::Relaxed),
        drawing::take_answered(),
        core::mem::take(&mut *(&raw mut drawing::ROWS)),
        core::mem::take(&mut *(&raw mut glide::FRAMES)),
        core::mem::take(&mut *(&raw mut glide::LATE)),
        core::mem::take(&mut *(&raw mut glide::PEOPLE)),
        glide::CHECKED,
        glide::WRONG,
        core::mem::take(&mut *(&raw mut glide::UNEVEN)),
        glide::delay_ms(),
        core::mem::take(&mut *(&raw mut needs::SEARCHES)),
        needs::CHECKED,
        needs::WRONG,
        visible::CHECKED.load(Ordering::Relaxed),
        visible::WRONG.load(Ordering::Relaxed),
        lookups::CHECKED[0],
        lookups::CHECKED[1],
        lookups::CHECKED[2],
        lookups::WRONG[0],
        lookups::WRONG[1],
        lookups::WRONG[2],
        list_trusted(world) as u32,
        stats.checks[0],
        stats.checks[1],
        stats.checks[2],
        stats.differences[0],
        stats.differences[1],
        stats.differences[2],
    ];
    for (i, &value) in fields.iter().enumerate() {
        if i > 0 {
            line.push_bytes(b",");
        }
        line.push_u32(value);
    }
    line.push_bytes(b"\n");
    let mut written = 0u32;
    WriteFile(stats.file as _, line.buf.as_ptr(), line.len as u32, &mut written, ptr::null_mut());
    stats.window = end;
    stats.ticks = 0;
    stats.spent = 0;
    stats.slowest = 0;
    stats.reform_searches = 0;
    stats.reform_skipped = 0;
    stats.reform_found = 0;
}

// ----------------------------------------------------------------------------

pub unsafe fn install(base: usize, log: &mut LogBuf) {
    if CFG.character_list_opt {
        let mut n = 0;
        n += install_replace(
            base + 0x794B90,
            &[0x40, 0x57, 0x41, 0x8B, 0xF8, 0x4C, 0x8B, 0xCA, 0x41, 0x83, 0xF8, 0xFF, 0x75, 0x0C],
            hook_job_holder as *const () as usize,
        ) as u32;
        n += detour(
            base + 0x7A07B0,
            &[0x48, 0x89, 0x6C, 0x24, 0x20, 0x56, 0x57, 0x41, 0x54, 0x41, 0x57, 0x48, 0x63, 0x71, 0x54],
            hook_count_jobs as *const () as usize,
            &ORIG_COUNT_JOBS,
        );
        n += detour(
            base + 0x7C68B0,
            &[0x40, 0x56, 0x57, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x50, 0x4C, 0x63, 0x42, 0x04, 0x4C, 0x8B, 0xFA],
            hook_presence as *const () as usize,
            &ORIG_PRESENCE,
        );
        log.push_bytes(b"[OK]   character_list_opt: job and staff lookups (");
        log.push_u32(n);
        log.push_bytes(b"/3 hooks)\n");
    }
    if CFG.reform_rescan_minutes != 0 {
        let mut n = detour(
            base + 0x6DF6A0,
            &[0x48, 0x8B, 0xC4, 0x44, 0x88, 0x48, 0x20, 0x4C, 0x89, 0x40, 0x18, 0x48, 0x89, 0x48, 0x08],
            hook_candidates as *const () as usize,
            &ORIG_CANDIDATES,
        );
        n += detour(
            base + 0x6DF140,
            &[0x40, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x50],
            hook_enrol as *const () as usize,
            &ORIG_ENROL,
        );
        log.push_bytes(b"[OK]   reform_rescan_minutes: failed enrolments wait ");
        log.push_u32(CFG.reform_rescan_minutes);
        log.push_bytes(b" game min (");
        log.push_u32(n);
        log.push_bytes(b"/2 hooks)\n");
    }
}

/// The original must be published before the first call can arrive, so the patches are
/// installed from DllMain, before the game starts any thread.
pub unsafe fn detour(target: usize, signature: &[u8], hook: usize, original: &AtomicUsize) -> u32 {
    let trampoline = install_detour(target, signature, hook);
    original.store(trampoline, Ordering::Release);
    (trampoline != 0) as u32
}
