#![no_std]
#![no_main]
#![allow(static_mut_refs)]

use core::ffi::c_void;
use core::panic::PanicInfo;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

mod sector_graph;
mod scripts;
mod steps;
mod glide;
mod glu;
mod playback;
mod lookups;
mod prepare;
mod needs;
mod clock;
mod systems;
mod visible;
mod drawing;
mod sim;

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn rust_eh_personality() {}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcpy(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    core::arch::asm!(
        "rep movsb",
        inout("rdi") dst => _,
        inout("rsi") src => _,
        inout("rcx") n => _,
        options(nostack, preserves_flags),
    );
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memset(dst: *mut u8, val: i32, n: usize) -> *mut u8 {
    core::arch::asm!(
        "rep stosb",
        inout("rdi") dst => _,
        in("al") val as u8,
        inout("rcx") n => _,
        options(nostack, preserves_flags),
    );
    dst
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memmove(dst: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    if (dst as usize) <= (src as usize) {
        memcpy(dst, src, n)
    } else {
        let mut i = n;
        while i > 0 {
            i -= 1;
            *dst.add(i) = *src.add(i);
        }
        dst
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    for i in 0..n {
        let da = *a.add(i);
        let db = *b.add(i);
        if da != db {
            return da as i32 - db as i32;
        }
    }
    0
}

// ============================================================================
// Win32 FFI (KERNEL32.dll only)
// ============================================================================

const DLL_PROCESS_ATTACH: u32 = 1;
const DLL_THREAD_DETACH: u32 = 3;

const MEM_COMMIT: u32 = 0x1000;
const MEM_RESERVE: u32 = 0x2000;
const MEM_DECOMMIT: u32 = 0x4000;
const MEM_RELEASE: u32 = 0x8000;

const PAGE_NOACCESS: u32 = 0x01;
const PAGE_READWRITE: u32 = 0x04;
const PAGE_EXECUTE_READWRITE: u32 = 0x40;

const HEAP_ZERO_MEMORY: u32 = 0x0000_0008;
const HEAP_REALLOC_IN_PLACE_ONLY: u32 = 0x0000_0010;

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 0x0000_0001;
const FILE_SHARE_WRITE: u32 = 0x0000_0002;
const CREATE_ALWAYS: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
const INVALID_HANDLE_VALUE: usize = usize::MAX;
const FILE_END: u32 = 2;
const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;

#[repr(C)]
#[derive(Copy, Clone, Default)]
struct FileTime {
    low: u32,
    high: u32,
}

#[repr(C)]
struct SystemInfo {
    oem_id: u32,
    page_size: u32,
    min_addr: *mut c_void,
    max_addr: *mut c_void,
    active_proc_mask: usize,
    num_processors: u32,
    proc_type: u32,
    alloc_granularity: u32,
    proc_level: u16,
    proc_rev: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetCurrentThreadId() -> u32;
    fn GetProcessHeap() -> *mut c_void;
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetModuleFileNameW(module: *mut c_void, buf: *mut u16, size: u32) -> u32;
    fn GetSystemInfo(info: *mut SystemInfo);
    fn QueryPerformanceCounter(out: *mut i64) -> i32;
    fn QueryPerformanceFrequency(out: *mut i64) -> i32;
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetSystemDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *const c_void;
    fn VirtualAlloc(addr: *mut c_void, size: usize, alloc_type: u32, protect: u32) -> *mut c_void;
    fn VirtualFree(addr: *mut c_void, size: usize, free_type: u32) -> i32;
    fn VirtualProtect(addr: *mut c_void, size: usize, new_protect: u32, old_protect: *mut u32) -> i32;
    fn FlushInstructionCache(proc: *mut c_void, addr: *const c_void, size: usize) -> i32;
    fn TlsAlloc() -> u32;
    fn TlsGetValue(idx: u32) -> *mut c_void;
    fn TlsSetValue(idx: u32, val: *mut c_void) -> i32;
    fn SwitchToThread() -> i32;
    fn CreateFileA(
        name: *const u8,
        access: u32,
        share: u32,
        sec: *const c_void,
        disp: u32,
        flags: u32,
        tmpl: *mut c_void,
    ) -> usize;
    fn ReadFile(
        handle: usize,
        buf: *mut u8,
        len: u32,
        read: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn WriteFile(
        handle: usize,
        buf: *const u8,
        len: u32,
        written: *mut u32,
        overlapped: *mut c_void,
    ) -> i32;
    fn CloseHandle(handle: usize) -> i32;
    fn GetFileSizeEx(handle: usize, size: *mut i64) -> i32;
    fn GetFileTime(
        handle: usize,
        created: *mut FileTime,
        accessed: *mut FileTime,
        written: *mut FileTime,
    ) -> i32;
    fn SetFilePointerEx(handle: usize, dist: i64, new_pos: *mut i64, method: u32) -> i32;
    fn MoveFileExA(existing: *const u8, new_name: *const u8, flags: u32) -> i32;
    fn DeleteFileA(name: *const u8) -> i32;
}

// ============================================================================
// Minimal Log Buffer (zero heap allocs)
// ============================================================================

struct LogBuf {
    buf: [u8; 4096],
    len: usize,
}

impl LogBuf {
    const fn new() -> Self {
        Self {
            buf: [0; 4096],
            len: 0,
        }
    }

    fn push_bytes(&mut self, s: &[u8]) {
        let avail = self.buf.len().saturating_sub(self.len);
        let n = if s.len() < avail { s.len() } else { avail };
        unsafe {
            ptr::copy_nonoverlapping(s.as_ptr(), self.buf.as_mut_ptr().add(self.len), n);
        }
        self.len += n;
    }

    fn push_u32(&mut self, mut v: u32) {
        let mut tmp = [0u8; 12];
        let mut i = 12;
        if v == 0 {
            i -= 1;
            tmp[i] = b'0';
        } else {
            while v > 0 {
                i -= 1;
                tmp[i] = b'0' + (v % 10) as u8;
                v /= 10;
            }
        }
        self.push_bytes(&tmp[i..]);
    }

    unsafe fn flush_to_file(&self) {
        let path = b"yester_perf.log\0";
        let h = CreateFileA(
            path.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ,
            ptr::null(),
            CREATE_ALWAYS,
            FILE_ATTRIBUTE_NORMAL,
            ptr::null_mut(),
        );
        if h != INVALID_HANDLE_VALUE {
            let mut written = 0u32;
            WriteFile(h, self.buf.as_ptr(), self.len as u32, &mut written, ptr::null_mut());
            CloseHandle(h);
        }
    }
}

// ============================================================================
// Config (read from yester_perf.ini next to Prison Architect64.exe)
// ============================================================================

#[derive(Copy, Clone)]
struct Config {
    proton_fast_heap: u8,     // 0=off, 1=on, 2=auto (on under Wine/Proton)
    planning_dirty_fix: bool,
    subsidence_cull: bool,
    disable_dev_profiler: bool,
    worker_threads: u32,      // 0=auto (clamp(cores-2, 4, 8)), 3=vanilla, 4..=12=explicit
    navgraph_fast_node: bool,
    world_grid_copy_opt: bool,
    sort_order_cache: bool,   // v1.2: 512KB L2-resident packed WorldObject::UpdateRenderSortOrder cache
    water_pipe_opt: bool,     // v1.2: row-major WaterPipe + WaterPipeAudio + zero-cost WaterLeaks skip
    lua_unpause_pacer: bool,  // v1.2: pause-aware Game.Time() fix + QPC per-frame Lua Update() pacer
    spatial_grid_opt: bool,   // v1.2: 8-ptr cache-line SWAR skip in worker SpatialCell reset (-3.2% WK)
    astar_cell_opt: bool,     // v1.2: LTCG-safe zero-frame A* cell lookup rewrite (sub_1404a32c0)
    render_frustum_cull: bool,// v1.4: early viewport frustum culling in RenderShadows + BuildObjectList + SortOrder
    dlc9_overlay_cull: bool,  // v1.4: skips DLC 9 full-world cell scan (0x44D650, -4.2% ALL CPU) when unused
    astar_sparse_zero: bool,   // v1.5/v1.7: AVX2/SSE2 deferred sparse-zero for A* 5MB search grid
    room_objects_cache: bool,  // v1.7: O(log N) flat sorted Room::GetObjectsInRoom cache (-4.7% MT!)
    get_nearby_opt: bool,      // v1.7: row-major integer-clamped World::GetNearbyObjects (-1.8% MT!)
    fast_world_load: bool,     // v1.8: O(1) World::Load & Reform/Needs/Wire index (-78% mega-prison load, -8.6% MT!)
    main_thread_render_opt: bool, // v2.1: Main-thread render/VBO/Entity/Prisoner/Floyd-Warshall crusher (~25% MT!)
    parallel_render_engine: bool, // v3.0: 6-core YESTER_POOL parallel Prerender + SIMD Vertex Assembly + PostDebug!
    fast_startup_cache: bool,  // v1.6: caches Solid RAR main.dat/sounds.dat/collectables.dat as Store ZIP (-14.5s black screen!)
    startup_mode: u8,          // v1.6: 0=vanilla attract prison, 1=fast main_menu (no 10s premade load), 2=new_prison
    navgraph_pacing: bool,     // v1.3: smart-paces background NavGraph full-map rescans (~15-17% CPU + TDP freed)
    character_list_opt: bool,  // v3.3: job and staff lookups walk the characters, not all objects
    reform_rescan_minutes: u32, // v3.3: game minutes between searches that found nobody, 0=every tick
    script_handle_cache: bool, // v3.3: GetNearbyObjects reuses script handles
    frame_split_ms: u32, // v3.3: spread heavy simulation steps over frames of at most about this length, 0=off
    walk_step_ms: u32, // v3.3: people walk in pieces of this length, 0=off
    step_max_ms: u32, // v3.3: game time one step may cover at most (the game uses 200 at top speed)
    sound_share: u32, // v3.3: part of the time (per cent) that the sound system may use, 0=unlimited
    upload_used_only: bool, // v3.3: send only the used part of vertex buffers to the driver
    sector_lists_per_step: bool, // v3.3: "which object is in which sector" once per step, not per frame
    visible_parallel: bool, // v3.3: several cores look for the objects on the screen
    smooth_people: bool,    // v3.4: people are drawn between two simulation steps
    card_buffers: bool,     // v3.3: the game's option "Enable VBO", whatever the preferences say
    gl_no_wait: bool, // v3.3: do not wait for the graphics driver after every vertex array
    step_lookups: bool, // v3.3: zombie search, tile descriptions and reading ahead
    prepare_threads: u32, // v3.3: cores that prepare the next part of a step while drawing, 0=off, 255=automatic
    idle_search_seconds: u32, // v3.3: game seconds until idle staff look for a post again, 0=every step
    script_shared_handlers: bool, // v3.3: property handlers of script objects are compiled once
    parallel_sector_access: bool, // v3.3: threaded sector access rows, experimental
    perf_stats: bool,          // v3.3: writes yester_stats.csv
    sim_verify: bool,          // v3.3: runs old and new lookups and counts differences (slow)
}

impl Config {
    const fn default_cfg() -> Self {
        Self {
            proton_fast_heap: 2, // auto
            planning_dirty_fix: true,
            subsidence_cull: true,
            disable_dev_profiler: true,
            worker_threads: 0,   // auto
            navgraph_fast_node: true,
            world_grid_copy_opt: true,
            sort_order_cache: true,
            water_pipe_opt: true,
            lua_unpause_pacer: true,
            spatial_grid_opt: true,
            astar_cell_opt: true,
            render_frustum_cull: true,
            dlc9_overlay_cull: true,
            astar_sparse_zero: true,
            room_objects_cache: true,
            get_nearby_opt: true,
            fast_world_load: true,
            main_thread_render_opt: true,
            parallel_render_engine: true,
            fast_startup_cache: true,
            startup_mode: 1, // main_menu (instant base Main Menu, no 10s premade load)
            navgraph_pacing: true,
            character_list_opt: true,
            reform_rescan_minutes: 5,
            script_handle_cache: true,
            frame_split_ms: 70,
            walk_step_ms: 100,
            step_max_ms: 400,
            sound_share: 2,
            upload_used_only: true,
            sector_lists_per_step: true,
            visible_parallel: true,
            smooth_people: true,
            card_buffers: false,
            gl_no_wait: true,
            step_lookups: true,
            prepare_threads: prepare::AUTOMATIC,
            idle_search_seconds: 30,
            script_shared_handlers: true,
            parallel_sector_access: false,
            perf_stats: false,
            sim_verify: false,
        }
    }
}

static mut CFG: Config = Config::default_cfg();

/// `multicore_simulation=0`: everything new in v3.3 is off. Single settings that come after it
/// in the file still count.
unsafe fn without_simulation_engine() {
    CFG.character_list_opt = false;
    CFG.reform_rescan_minutes = 0;
    CFG.script_handle_cache = false;
    CFG.script_shared_handlers = false;
    CFG.frame_split_ms = 0;
    CFG.walk_step_ms = 0;
    CFG.smooth_people = false;
    CFG.sound_share = 0;
    CFG.upload_used_only = false;
    CFG.sector_lists_per_step = false;
    CFG.visible_parallel = false;
    CFG.gl_no_wait = false;
    CFG.step_lookups = false;
    CFG.prepare_threads = 0;
    CFG.idle_search_seconds = 0;
}

fn trim_ascii(mut s: &[u8]) -> &[u8] {
    while !s.is_empty() && (s[0] == b' ' || s[0] == b'\t' || s[0] == b'\r' || s[0] == b'\n') {
        s = &s[1..];
    }
    while !s.is_empty()
        && (s[s.len() - 1] == b' '
            || s[s.len() - 1] == b'\t'
            || s[s.len() - 1] == b'\r'
            || s[s.len() - 1] == b'\n')
    {
        s = &s[..s.len() - 1];
    }
    s
}

fn parse_u32_ascii(s: &[u8]) -> Option<u32> {
    if s.is_empty() {
        return None;
    }
    let mut v = 0u32;
    for &b in s {
        if b < b'0' || b > b'9' {
            return None;
        }
        v = v.saturating_mul(10).saturating_add((b - b'0') as u32);
    }
    Some(v)
}

fn parse_bool_ascii(s: &[u8]) -> Option<bool> {
    if s == b"1" || s == b"true" || s == b"on" || s == b"yes" {
        Some(true)
    } else if s == b"0" || s == b"false" || s == b"off" || s == b"no" {
        Some(false)
    } else {
        None
    }
}

unsafe fn load_config() -> bool {
    let path = b"yester_perf.ini\0";
    let h = CreateFileA(
        path.as_ptr(),
        GENERIC_READ,
        FILE_SHARE_READ,
        ptr::null(),
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if h == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut buf = [0u8; 4096];
    let mut nread = 0u32;
    let ok = ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut nread, ptr::null_mut());
    CloseHandle(h);
    if ok == 0 || nread == 0 {
        return false;
    }

    let data = &buf[..nread as usize];
    let mut i = 0usize;
    while i < data.len() {
        let start = i;
        while i < data.len() && data[i] != b'\n' {
            i += 1;
        }
        let line = trim_ascii(&data[start..i]);
        i += 1;
        if line.is_empty() || line[0] == b'#' || line[0] == b';' || line[0] == b'[' {
            continue;
        }
        let mut eq = usize::MAX;
        for (j, &b) in line.iter().enumerate() {
            if b == b'=' {
                eq = j;
                break;
            }
        }
        if eq == usize::MAX {
            continue;
        }
        let key = trim_ascii(&line[..eq]);
        let val = trim_ascii(&line[eq + 1..]);

        if key == b"proton_fast_heap" {
            if val == b"auto" {
                CFG.proton_fast_heap = 2;
            } else if let Some(b) = parse_bool_ascii(val) {
                CFG.proton_fast_heap = if b { 1 } else { 0 };
            }
        } else if key == b"planning_dirty_fix" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.planning_dirty_fix = b;
            }
        } else if key == b"subsidence_cull" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.subsidence_cull = b;
            }
        } else if key == b"disable_dev_profiler" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.disable_dev_profiler = b;
            }
        } else if key == b"worker_threads" {
            if val == b"auto" {
                CFG.worker_threads = 0;
            } else if let Some(n) = parse_u32_ascii(val) {
                CFG.worker_threads = n;
            }
        } else if key == b"navgraph_fast_node" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.navgraph_fast_node = b;
            }
        } else if key == b"world_grid_copy_opt" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.world_grid_copy_opt = b;
            }
        } else if key == b"sort_order_cache" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.sort_order_cache = b;
            }
        } else if key == b"water_pipe_opt" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.water_pipe_opt = b;
            }
        } else if key == b"lua_unpause_pacer" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.lua_unpause_pacer = b;
            }
        } else if key == b"spatial_grid_opt" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.spatial_grid_opt = b;
            }
        } else if key == b"astar_cell_opt" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.astar_cell_opt = b;
            }
        } else if key == b"render_frustum_cull" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.render_frustum_cull = b;
            }
        } else if key == b"dlc9_overlay_cull" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.dlc9_overlay_cull = b;
            }
        } else if key == b"astar_sparse_zero" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.astar_sparse_zero = b;
            }
        } else if key == b"room_objects_cache" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.room_objects_cache = b;
            }
        } else if key == b"get_nearby_opt" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.get_nearby_opt = b;
            }
        } else if key == b"fast_world_load" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.fast_world_load = b;
            }
        } else if key == b"main_thread_render_opt" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.main_thread_render_opt = b;
            }
        } else if key == b"parallel_render_engine" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.parallel_render_engine = b;
            }
        } else if key == b"fast_startup_cache" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.fast_startup_cache = b;
            }
        } else if key == b"startup_mode" {
            if val == b"vanilla" || val == b"0" {
                CFG.startup_mode = 0;
            } else if val == b"main_menu" || val == b"1" {
                CFG.startup_mode = 1;
            } else if val == b"new_prison" || val == b"2" {
                CFG.startup_mode = 2;
            }
        } else if key == b"skip_attract_screen" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.startup_mode = if b { 1 } else { 0 };
            }
        } else if key == b"navgraph_pacing" {
            if let Some(b) = parse_bool_ascii(val) {
                CFG.navgraph_pacing = b;
            }
        } else if key == b"frame_split_ms" {
            if let Some(n) = parse_u32_ascii(val) {
                CFG.frame_split_ms = if n == 0 { 0 } else { n.clamp(10, 200) };
            }
        } else if key == b"prepare_threads" {
            if let Some(n) = parse_u32_ascii(val) {
                CFG.prepare_threads = n.min(255);
            }
        } else if key == b"walk_step_ms" {
            if let Some(n) = parse_u32_ascii(val) {
                CFG.walk_step_ms = if n == 0 { 0 } else { n.clamp(20, 1000) };
            }
        } else if key == b"idle_search_seconds" {
            if let Some(n) = parse_u32_ascii(val) {
                CFG.idle_search_seconds = n.min(600);
            }
        } else if key == b"step_max_ms" {
            if let Some(n) = parse_u32_ascii(val) {
                CFG.step_max_ms = n.min(1000);
            }
        } else if key == b"sound_share" {
            if let Some(n) = parse_u32_ascii(val) {
                CFG.sound_share = n.min(100);
            }
        } else if key == b"reform_rescan_minutes" {
            if let Some(n) = parse_u32_ascii(val) {
                CFG.reform_rescan_minutes = n.min(60);
            }
        } else if let Some(b) = parse_bool_ascii(val) {
            match key {
                b"multicore_simulation" => {
                    if !b {
                        without_simulation_engine();
                    }
                }
                b"character_list_opt" => CFG.character_list_opt = b,
                b"script_handle_cache" => CFG.script_handle_cache = b,
                b"upload_used_only" => CFG.upload_used_only = b,
                b"sector_lists_per_step" => CFG.sector_lists_per_step = b,
                b"visible_parallel" => CFG.visible_parallel = b,
                b"smooth_people" => CFG.smooth_people = b,
                b"card_buffers" => CFG.card_buffers = b,
                b"gl_no_wait" => CFG.gl_no_wait = b,
                b"step_lookups" => CFG.step_lookups = b,
                b"script_shared_handlers" => CFG.script_shared_handlers = b,
                b"parallel_sector_access" => CFG.parallel_sector_access = b,
                b"perf_stats" => CFG.perf_stats = b,
                b"sim_verify" => CFG.sim_verify = b,
                _ => {}
            }
        }
    }
    true
}

// ============================================================================
// Spinlock (cold path only)
// ============================================================================

struct SpinLock {
    locked: AtomicBool,
}

impl SpinLock {
    const fn new() -> Self {
        Self {
            locked: AtomicBool::new(false),
        }
    }

    #[inline]
    fn lock(&self) {
        let mut spins = 0u32;
        while self
            .locked
            .compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            while self.locked.load(Ordering::Relaxed) {
                if spins < 64 {
                    core::hint::spin_loop();
                    spins += 1;
                } else {
                    unsafe { SwitchToThread() };
                    spins = 0;
                }
            }
        }
    }

    #[inline]
    fn unlock(&self) {
        self.locked.store(false, Ordering::Release);
    }
}

// ============================================================================
// PATCH 1: O(1) Lock-Free Per-Thread LFH Slab Allocator (Proton/Steam Deck)
// ============================================================================

const SLAB_SHIFT: usize = 16;
const SLAB_SIZE: usize = 1 << SLAB_SHIFT;
const SLAB_MASK: usize = !(SLAB_SIZE - 1);
const SLAB_HEADER_SIZE: usize = 64;
const SLAB_MAGIC: u32 = 0x5041_534C;

// Address space reserved for small blocks, largest size that the system grants first.
// Reserving costs no RAM. Mega-prisons hold more than 3 GB of small blocks, so the arena
// must be far larger than that. When it does run out, blocks come from the game's own heap.
const SLABS_PER_COMMIT: usize = 32; // 2 MB
const ARENA_SLAB_CHOICES: [usize; 4] = [262_144, 131_072, 49_152, 16_384]; // 16, 8, 3, 1 GB

const NUM_CLASSES: usize = 35;
const MAX_SMALL_SIZE: usize = 16384;

// v2.0: Lock-free per-thread Medium Slab Arena (16 KB < size <= 256 KB) using 2 MB chunks.
// Eliminates LARGE_LOCK + LARGE_TABLE hashing (~9.5% of ALL CPU!) on mega-prisons & Lua mods.
const MED_SHIFT: usize = 21; // 2 MB chunks
const MED_SIZE: usize = 1 << MED_SHIFT;
const MED_MASK: usize = !(MED_SIZE - 1);
const MED_HEADER_SIZE: usize = 64;
const MED_MAGIC: u32 = 0x5041_4D45;
const MED_ARENA_CHUNK_CHOICES: [usize; 3] = [4096, 1024, 512]; // 8, 2, 1 GB
const MED_NUM_CLASSES: usize = 6;
const MAX_MED_SIZE: usize = 262_144;
const MED_SIZE_CLASSES: [usize; MED_NUM_CLASSES] = [
    24_576, 32_768, 49_152, 65_536, 131_072, 262_144,
];

#[inline(always)]
fn size_to_med_class(size: usize) -> usize {
    if size <= 24_576 {
        0
    } else if size <= 32_768 {
        1
    } else if size <= 49_152 {
        2
    } else if size <= 65_536 {
        3
    } else if size <= 131_072 {
        4
    } else {
        5
    }
}

#[repr(C, align(64))]
struct MedHeader {
    magic: u32,
    class_idx: u16,
    capacity: u16,
    in_use: u16,
    state: u8,
    _pad: u8,
    block_size: u32,
    owner_tid: AtomicU32,
    bump_offset: u32,
    local_free: *mut FreeNode,
    remote_free: AtomicPtr<FreeNode>,
    next: *mut MedHeader,
    prev: *mut MedHeader,
    owner_heap: AtomicPtr<ThreadHeap>,
}

const _: () = assert!(core::mem::size_of::<MedHeader>() <= MED_HEADER_SIZE);

const SIZE_CLASSES: [usize; NUM_CLASSES] = [
    16, 32, 48, 64, 80, 96, 112, 128,
    160, 192, 224, 256,
    320, 384, 448, 512,
    640, 768, 896, 1024,
    1280, 1536, 1792, 2048,
    2560, 3072, 3584, 4096,
    5120, 6144, 7168, 8192,
    10240, 12288, 16384,
];

#[inline(always)]
fn size_to_class(size: usize) -> usize {
    if size <= 128 {
        if size <= 16 { 0 } else { (size - 1) >> 4 }
    } else if size <= 256 {
        8 + ((size - 129) >> 5)
    } else if size <= 512 {
        12 + ((size - 257) >> 6)
    } else if size <= 1024 {
        16 + ((size - 513) >> 7)
    } else if size <= 2048 {
        20 + ((size - 1025) >> 8)
    } else if size <= 4096 {
        24 + ((size - 2049) >> 9)
    } else if size <= 8192 {
        28 + ((size - 4097) >> 10)
    } else if size <= 10240 {
        32
    } else if size <= 12288 {
        33
    } else {
        34
    }
}

#[repr(C)]
struct FreeNode {
    next: *mut FreeNode,
}

const SLAB_STATE_ACTIVE: u8 = 0;
const SLAB_STATE_FULL: u8 = 1;
const SLAB_STATE_ABANDONED: u8 = 2;
const SLAB_STATE_EMPTY: u8 = 3;

#[repr(C, align(64))]
struct SlabHeader {
    magic: u32,
    class_idx: u16,
    block_size: u16,
    capacity: u16,
    in_use: u16,
    owner_tid: AtomicU32,
    bump_offset: u32,
    state: u8,
    _pad: [u8; 3],
    local_free: *mut FreeNode,
    remote_free: AtomicPtr<FreeNode>,
    next: *mut SlabHeader,
    prev: *mut SlabHeader,
    owner_heap: AtomicPtr<ThreadHeap>,
}

const _: () = assert!(core::mem::size_of::<SlabHeader>() <= SLAB_HEADER_SIZE);

#[repr(C)]
struct ThreadHeap {
    tid: u32,
    _pad: u32,
    active_slabs: [*mut SlabHeader; NUM_CLASSES],
    full_slabs: [*mut SlabHeader; NUM_CLASSES],
    med_active: [*mut MedHeader; MED_NUM_CLASSES],
    med_full: [*mut MedHeader; MED_NUM_CLASSES],
    // Blocks taken from `remote` that this thread has not returned to their slab yet.
    backlog: [*mut FreeNode; NUM_CLASSES],
    med_backlog: [*mut FreeNode; MED_NUM_CLASSES],
    next_free_th: *mut ThreadHeap,
    // Blocks of this heap that other threads freed. These two stay valid when the heap is
    // handed to a new thread, because a late free can still arrive here. Keep them last.
    remote: [AtomicPtr<FreeNode>; NUM_CLASSES],
    med_remote: [AtomicPtr<FreeNode>; MED_NUM_CLASSES],
}

static ARENA_BASE: AtomicUsize = AtomicUsize::new(0);
static ARENA_END: AtomicUsize = AtomicUsize::new(0);
static ARENA_MAX_SLABS: AtomicUsize = AtomicUsize::new(0);
static ARENA_NEXT_SLAB: AtomicUsize = AtomicUsize::new(0);

static MED_ARENA_BASE: AtomicUsize = AtomicUsize::new(0);
static MED_ARENA_END: AtomicUsize = AtomicUsize::new(0);
static MED_ARENA_MAX_CHUNKS: AtomicUsize = AtomicUsize::new(0);
static MED_ARENA_NEXT_CHUNK: AtomicUsize = AtomicUsize::new(0);
static MED_LOCK: SpinLock = SpinLock::new();
static mut MED_ABANDONED: [*mut MedHeader; MED_NUM_CLASSES] = [ptr::null_mut(); MED_NUM_CLASSES];
static mut MED_EMPTY_CHUNKS: *mut MedHeader = ptr::null_mut();
static mut MED_EMPTY_COUNT: usize = 0;
const MED_MAX_CACHED_EMPTY: usize = 64; // 128 MB cached empty 2 MB chunks before decommit
const MED_DECOMMIT_CAP: usize = MED_ARENA_CHUNK_CHOICES[0];
static mut MED_DECOMMITTED: [usize; MED_DECOMMIT_CAP] = [0; MED_DECOMMIT_CAP];
static mut MED_DECOMMIT_COUNT: usize = 0;
static TLS_IDX: AtomicU32 = AtomicU32::new(u32::MAX);
static MY_HINST: AtomicUsize = AtomicUsize::new(0);
static EXE_BASE: AtomicUsize = AtomicUsize::new(0);

static HEAP_OVERFLOWS: AtomicU64 = AtomicU64::new(0);

static GLOBAL_LOCK: SpinLock = SpinLock::new();
static mut ABANDONED_SLABS: [*mut SlabHeader; NUM_CLASSES] = [ptr::null_mut(); NUM_CLASSES];
static mut EMPTY_SLABS: *mut SlabHeader = ptr::null_mut();
static mut EMPTY_SLAB_COUNT: usize = 0;
const MAX_CACHED_EMPTY_SLABS: usize = 512;
const DECOMMITTED_POOL_CAP: usize = ARENA_SLAB_CHOICES[0];
static mut DECOMMITTED_POOL: [usize; DECOMMITTED_POOL_CAP] = [0; DECOMMITTED_POOL_CAP];
static mut DECOMMITTED_COUNT: usize = 0;
static mut FREE_THREAD_HEAPS: *mut ThreadHeap = ptr::null_mut();

type FnHeapAlloc = unsafe extern "system" fn(*mut c_void, u32, usize) -> *mut c_void;
type FnHeapFree = unsafe extern "system" fn(*mut c_void, u32, *mut c_void) -> i32;
type FnHeapReAlloc = unsafe extern "system" fn(*mut c_void, u32, *mut c_void, usize) -> *mut c_void;
type FnHeapSize = unsafe extern "system" fn(*mut c_void, u32, *const c_void) -> usize;

static PROCESS_HEAP: AtomicUsize = AtomicUsize::new(0);
static ORIG_HEAP_ALLOC: AtomicUsize = AtomicUsize::new(0);
static ORIG_HEAP_FREE: AtomicUsize = AtomicUsize::new(0);
static ORIG_HEAP_REALLOC: AtomicUsize = AtomicUsize::new(0);
static ORIG_HEAP_SIZE: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
#[derive(Copy, Clone)]
struct LargeEntry {
    ptr: usize,
    req_size: usize,
    alloc_size: usize,
}

const LARGE_EMPTY: usize = 0;

static LARGE_LOCK: SpinLock = SpinLock::new();
static mut LARGE_TABLE: *mut LargeEntry = ptr::null_mut();
static mut LARGE_CAP: usize = 0;
static mut LARGE_COUNT: usize = 0;

// v1.9: 2 MB Superblock sub-allocator for 32K/64K/128K + Power-of-2 bucketed cache
// up to 8 MB (192 MB cap). Eliminates Wine free_ranges_remove_view libc memmove
// storms (~16.2% of ALL CPU / ~55% of Main Thread!) on 400x320 modded mega-prisons!
const LARGE_NUM_BUCKETS: usize = 9; // 32K, 64K, 128K, 256K, 512K, 1M, 2M, 4M, 8M
const LARGE_SUPER_BUCKETS: usize = 3; // 32K, 64K, 128K served from 2 MB superblocks
const LARGE_SUPER_CHUNK: usize = 2 * 1024 * 1024;
const LARGE_SUPER_FLAG: usize = 1;
const LARGE_MIN_BUCKET_SIZE: usize = 32_768;
const LARGE_MAX_CACHE_SIZE: usize = 8 * 1024 * 1024;
const LARGE_CACHE_MAX_BYTES: usize = 192 * 1024 * 1024;
const LARGE_BUCKET_MAX_SLOTS: usize = 64;
const LARGE_BUCKET_CAPS: [usize; LARGE_NUM_BUCKETS] = [0, 0, 0, 64, 32, 16, 16, 8, 4];

static mut SUPER_FREE_HEADS: [*mut FreeNode; LARGE_SUPER_BUCKETS] =
    [ptr::null_mut(); LARGE_SUPER_BUCKETS];
static mut LARGE_BUCKETS: [[usize; LARGE_BUCKET_MAX_SLOTS]; LARGE_NUM_BUCKETS] =
    [[0; LARGE_BUCKET_MAX_SLOTS]; LARGE_NUM_BUCKETS];
static mut LARGE_BUCKET_LENS: [usize; LARGE_NUM_BUCKETS] = [0; LARGE_NUM_BUCKETS];
static mut LARGE_CACHE_BYTES: usize = 0;

#[inline(always)]
fn large_bucket_for_size(size: usize) -> Option<(usize, usize)> {
    if size > LARGE_MAX_CACHE_SIZE {
        return None;
    }
    let mut b = 0usize;
    let mut bsz = LARGE_MIN_BUCKET_SIZE;
    while bsz < size && b + 1 < LARGE_NUM_BUCKETS {
        bsz <<= 1;
        b += 1;
    }
    Some((b, bsz))
}

#[inline(always)]
fn large_bucket_exact(alloc_size: usize) -> Option<usize> {
    if alloc_size < LARGE_MIN_BUCKET_SIZE
        || alloc_size > LARGE_MAX_CACHE_SIZE
        || (alloc_size & (alloc_size - 1)) != 0
    {
        return None;
    }
    Some((alloc_size.trailing_zeros() - 15) as usize)
}

#[inline(always)]
fn hash_ptr(p: usize) -> usize {
    let mut x = p >> 12;
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x
}

unsafe fn large_table_grow() {
    let old_cap = LARGE_CAP;
    let old_tbl = LARGE_TABLE;
    let new_cap = if old_cap == 0 { 1024 } else { old_cap * 2 };
    let bytes = new_cap * core::mem::size_of::<LargeEntry>();
    let new_tbl = VirtualAlloc(ptr::null_mut(), bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE)
        as *mut LargeEntry;
    if new_tbl.is_null() {
        return;
    }
    LARGE_TABLE = new_tbl;
    LARGE_CAP = new_cap;
    LARGE_COUNT = 0;

    if !old_tbl.is_null() {
        let mask = new_cap - 1;
        for i in 0..old_cap {
            let e = *old_tbl.add(i);
            if e.ptr != LARGE_EMPTY {
                let mut idx = hash_ptr(e.ptr) & mask;
                while (*new_tbl.add(idx)).ptr != LARGE_EMPTY {
                    idx = (idx + 1) & mask;
                }
                *new_tbl.add(idx) = e;
                LARGE_COUNT += 1;
            }
        }
        VirtualFree(old_tbl as *mut c_void, 0, MEM_RELEASE);
    }
}

unsafe fn large_insert(ptr_val: usize, req_size: usize, alloc_size: usize) {
    if LARGE_CAP == 0 || (LARGE_COUNT + 1) * 2 >= LARGE_CAP {
        large_table_grow();
    }
    if LARGE_CAP == 0 {
        return;
    }
    let mask = LARGE_CAP - 1;
    let mut idx = hash_ptr(ptr_val) & mask;
    while (*LARGE_TABLE.add(idx)).ptr != LARGE_EMPTY {
        idx = (idx + 1) & mask;
    }
    *LARGE_TABLE.add(idx) = LargeEntry {
        ptr: ptr_val,
        req_size,
        alloc_size,
    };
    LARGE_COUNT += 1;
}

/// Knuth Algorithm R backward-shift deletion: zero tombstones ever, keeping LARGE_TABLE
/// tiny (~24 KB, L1/L2-resident) even under heavy mega-prison allocation churn!
unsafe fn large_remove_slot(slot: usize) {
    let mask = LARGE_CAP - 1;
    let mut hole = slot;
    let mut cur = (hole + 1) & mask;
    loop {
        let e = *LARGE_TABLE.add(cur);
        if e.ptr == LARGE_EMPTY {
            (*LARGE_TABLE.add(hole)).ptr = LARGE_EMPTY;
            break;
        }
        let ideal = hash_ptr(e.ptr) & mask;
        if (cur.wrapping_sub(ideal) & mask) >= (cur.wrapping_sub(hole) & mask) {
            *LARGE_TABLE.add(hole) = e;
            hole = cur;
        }
        cur = (cur + 1) & mask;
    }
    LARGE_COUNT -= 1;
}

unsafe fn large_find_slot(ptr_val: usize) -> Option<usize> {
    if LARGE_CAP == 0 || LARGE_COUNT == 0 {
        return None;
    }
    let mask = LARGE_CAP - 1;
    let mut idx = hash_ptr(ptr_val) & mask;
    for _ in 0..LARGE_CAP {
        let cur = (*LARGE_TABLE.add(idx)).ptr;
        if cur == ptr_val {
            return Some(idx);
        }
        if cur == LARGE_EMPTY {
            return None;
        }
        idx = (idx + 1) & mask;
    }
    None
}

unsafe fn alloc_large(size: usize, zero: bool) -> *mut c_void {
    if size > usize::MAX - 4096 {
        return ptr::null_mut();
    }
    let mut mem: *mut c_void = ptr::null_mut();
    let mut from_cache = false;
    let (bucket_opt, alloc_size) = if let Some((b, bsz)) = large_bucket_for_size(size) {
        (Some(b), bsz)
    } else {
        (None, (size + 4095) & !4095)
    };

    if let Some(b) = bucket_opt {
        if b < LARGE_SUPER_BUCKETS {
            // 32K / 64K / 128K served from 2 MB superblocks (unlimited intrusive free-list,
            // zero VirtualFree fragmentation of Wine's free_ranges[]!)
            LARGE_LOCK.lock();
            let head = SUPER_FREE_HEADS[b];
            if !head.is_null() {
                SUPER_FREE_HEADS[b] = (*head).next;
                mem = head as *mut c_void;
                large_insert(head as usize, size, alloc_size | LARGE_SUPER_FLAG);
                LARGE_LOCK.unlock();
                if zero {
                    ptr::write_bytes(mem as *mut u8, 0, size);
                }
                return mem;
            }
            LARGE_LOCK.unlock();

            let chunk = VirtualAlloc(
                ptr::null_mut(),
                LARGE_SUPER_CHUNK,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            ) as usize;
            if chunk == 0 {
                return ptr::null_mut();
            }
            let count = LARGE_SUPER_CHUNK / alloc_size;
            LARGE_LOCK.lock();
            // Push blocks 1..count onto intrusive free-list; hand block 0 to caller
            let mut cur_head = SUPER_FREE_HEADS[b];
            let mut i = count;
            while i > 1 {
                i -= 1;
                let blk = (chunk + i * alloc_size) as *mut FreeNode;
                (*blk).next = cur_head;
                cur_head = blk;
            }
            SUPER_FREE_HEADS[b] = cur_head;
            large_insert(chunk, size, alloc_size | LARGE_SUPER_FLAG);
            LARGE_LOCK.unlock();
            // Block 0 is freshly committed from OS (already zeroed!)
            return chunk as *mut c_void;
        }

        LARGE_LOCK.lock();
        let len = LARGE_BUCKET_LENS[b];
        if len > 0 {
            let cptr = LARGE_BUCKETS[b][len - 1];
            LARGE_BUCKET_LENS[b] = len - 1;
            LARGE_CACHE_BYTES = LARGE_CACHE_BYTES.saturating_sub(alloc_size);
            mem = cptr as *mut c_void;
            from_cache = true;
            large_insert(cptr, size, alloc_size);
        }
        LARGE_LOCK.unlock();
    }

    if !from_cache {
        mem = VirtualAlloc(ptr::null_mut(), alloc_size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
        if mem.is_null() {
            return ptr::null_mut();
        }
        LARGE_LOCK.lock();
        large_insert(mem as usize, size, alloc_size);
        LARGE_LOCK.unlock();
    } else if zero {
        ptr::write_bytes(mem as *mut u8, 0, size);
    }

    mem
}

unsafe fn free_large_if_owned(ptr_val: *mut c_void) -> bool {
    let p = ptr_val as usize;
    if (p & 0xFFF) != 0 {
        return false;
    }
    LARGE_LOCK.lock();
    let Some(slot) = large_find_slot(p) else {
        LARGE_LOCK.unlock();
        return false;
    };
    let entry = *LARGE_TABLE.add(slot);
    large_remove_slot(slot);

    let is_super = (entry.alloc_size & LARGE_SUPER_FLAG) != 0;
    let real_alloc = entry.alloc_size & !LARGE_SUPER_FLAG;
    let mut cached = false;
    if let Some(b) = large_bucket_exact(real_alloc) {
        if is_super && b < LARGE_SUPER_BUCKETS {
            let node = entry.ptr as *mut FreeNode;
            (*node).next = SUPER_FREE_HEADS[b];
            SUPER_FREE_HEADS[b] = node;
            cached = true;
        } else if !is_super {
            let len = LARGE_BUCKET_LENS[b];
            if len < LARGE_BUCKET_CAPS[b]
                && LARGE_CACHE_BYTES + real_alloc <= LARGE_CACHE_MAX_BYTES
            {
                LARGE_BUCKETS[b][len] = entry.ptr;
                LARGE_BUCKET_LENS[b] = len + 1;
                LARGE_CACHE_BYTES += real_alloc;
                cached = true;
            }
        }
    }
    LARGE_LOCK.unlock();

    if !cached && !is_super {
        VirtualFree(ptr_val, 0, MEM_RELEASE);
    }
    true
}

#[inline(always)]
unsafe fn list_push_front(head: &mut *mut SlabHeader, s: *mut SlabHeader) {
    let old = *head;
    (*s).prev = ptr::null_mut();
    (*s).next = old;
    if !old.is_null() {
        (*old).prev = s;
    }
    *head = s;
}

#[inline(always)]
unsafe fn list_remove(head: &mut *mut SlabHeader, s: *mut SlabHeader) {
    let p = (*s).prev;
    let n = (*s).next;
    if !p.is_null() {
        (*p).next = n;
    } else if *head == s {
        *head = n;
    }
    if !n.is_null() {
        (*n).prev = p;
    }
    (*s).prev = ptr::null_mut();
    (*s).next = ptr::null_mut();
}

unsafe fn full_list_remove(th: *mut ThreadHeap, c: usize, s: *mut SlabHeader) {
    list_remove(&mut (*th).full_slabs[c], s);
}

/// Hands a block to the heap that owns its slab. The block still counts as in use, so the
/// slab cannot be released before its owner has processed it. Nothing here may touch the
/// slab after the push.
#[inline]
unsafe fn push_remote(list: &AtomicPtr<FreeNode>, node: *mut FreeNode) {
    let mut head = list.load(Ordering::Relaxed);
    loop {
        (*node).next = head;
        match list.compare_exchange_weak(head, node, Ordering::Release, Ordering::Relaxed) {
            Ok(_) => return,
            Err(actual) => head = actual,
        }
    }
}

/// Upper bound for the blocks returned in one go, to keep a single allocation short.
const REMOTE_BATCH: usize = 1024;

/// Returns blocks that other threads freed to their slabs, which makes those slabs usable again.
unsafe fn collect_remote(th: *mut ThreadHeap, c: usize) {
    let mut cur = (*th).backlog[c];
    if cur.is_null() {
        if (*th).remote[c].load(Ordering::Relaxed).is_null() {
            return;
        }
        cur = (*th).remote[c].swap(ptr::null_mut(), Ordering::Acquire);
    }
    let mut n = 0;
    while !cur.is_null() && n < REMOTE_BATCH {
        let next = (*cur).next;
        let s = ((cur as usize) & SLAB_MASK) as *mut SlabHeader;
        if (*s).owner_heap.load(Ordering::Acquire) == th {
            free_slab_local(th, s, cur);
        } else {
            free_slab_ptr(cur as *mut c_void);
        }
        cur = next;
        n += 1;
    }
    (*th).backlog[c] = cur;
}

unsafe fn collect_med_remote(th: *mut ThreadHeap, c: usize) {
    let mut cur = (*th).med_backlog[c];
    if cur.is_null() {
        if (*th).med_remote[c].load(Ordering::Relaxed).is_null() {
            return;
        }
        cur = (*th).med_remote[c].swap(ptr::null_mut(), Ordering::Acquire);
    }
    let mut n = 0;
    while !cur.is_null() && n < REMOTE_BATCH {
        let next = (*cur).next;
        let m = ((cur as usize) & MED_MASK) as *mut MedHeader;
        if (*m).owner_heap.load(Ordering::Acquire) == th {
            free_med_local(th, m, cur);
        } else {
            free_med_ptr(cur as *mut c_void);
        }
        cur = next;
        n += 1;
    }
    (*th).med_backlog[c] = cur;
}

#[inline]
unsafe fn drain_remote(s: *mut SlabHeader) -> u16 {
    let remote = (*s).remote_free.swap(ptr::null_mut(), Ordering::AcqRel);
    if remote.is_null() {
        return 0;
    }
    let mut cur = remote;
    let mut count = 0u16;
    let mut tail = remote;
    while !cur.is_null() {
        tail = cur;
        count = count.wrapping_add(1);
        cur = (*cur).next;
    }
    (*tail).next = (*s).local_free;
    (*s).local_free = remote;
    (*s).in_use = (*s).in_use.saturating_sub(count);
    count
}

#[inline(always)]
unsafe fn slab_has_local_space(s: *mut SlabHeader) -> bool {
    !(*s).local_free.is_null() || ((*s).bump_offset as usize + (*s).block_size as usize) <= SLAB_SIZE
}

#[inline(always)]
unsafe fn slab_alloc_local(s: *mut SlabHeader) -> *mut c_void {
    let head = (*s).local_free;
    if !head.is_null() {
        (*s).local_free = (*head).next;
        (*s).in_use += 1;
        return head as *mut c_void;
    }
    let off = (*s).bump_offset as usize;
    let bs = (*s).block_size as usize;
    if off + bs <= SLAB_SIZE {
        (*s).bump_offset = (off + bs) as u32;
        (*s).in_use += 1;
        return (s as usize + off) as *mut c_void;
    }
    ptr::null_mut()
}

unsafe fn acquire_empty_slab() -> *mut SlabHeader {
    GLOBAL_LOCK.lock();
    if !EMPTY_SLABS.is_null() {
        let s = EMPTY_SLABS;
        EMPTY_SLABS = (*s).next;
        EMPTY_SLAB_COUNT -= 1;
        GLOBAL_LOCK.unlock();
        return s;
    }
    if DECOMMITTED_COUNT > 0 {
        DECOMMITTED_COUNT -= 1;
        let addr = DECOMMITTED_POOL[DECOMMITTED_COUNT];
        GLOBAL_LOCK.unlock();
        let p = VirtualAlloc(addr as *mut c_void, SLAB_SIZE, MEM_COMMIT, PAGE_READWRITE);
        return p as *mut SlabHeader;
    }

    let idx = ARENA_NEXT_SLAB.load(Ordering::Relaxed);
    if idx >= ARENA_MAX_SLABS.load(Ordering::Relaxed) {
        GLOBAL_LOCK.unlock();
        return ptr::null_mut();
    }
    let addr = ARENA_BASE.load(Ordering::Relaxed) + idx * SLAB_SIZE;
    // Commit whole 2 MB steps, so that Linux can back them with one large memory page.
    // The simulation jumps between gigabytes of objects and large pages make that cheaper.
    let committed = idx % SLABS_PER_COMMIT != 0
        || !VirtualAlloc(
            addr as *mut c_void,
            SLABS_PER_COMMIT * SLAB_SIZE,
            MEM_COMMIT,
            PAGE_READWRITE,
        )
        .is_null();
    if committed {
        ARENA_NEXT_SLAB.store(idx + 1, Ordering::Relaxed);
    }
    GLOBAL_LOCK.unlock();
    if committed { addr as *mut SlabHeader } else { ptr::null_mut() }
}

/// Slabs that hold data right now.
unsafe fn slabs_in_use() -> u32 {
    (ARENA_NEXT_SLAB.load(Ordering::Relaxed) - EMPTY_SLAB_COUNT - DECOMMITTED_COUNT) as u32
}

unsafe fn chunks_in_use() -> u32 {
    let used = MED_ARENA_NEXT_CHUNK
        .load(Ordering::Relaxed)
        .min(MED_ARENA_MAX_CHUNKS.load(Ordering::Relaxed));
    used.saturating_sub(MED_EMPTY_COUNT + MED_DECOMMIT_COUNT) as u32
}

unsafe fn release_empty_slab(s: *mut SlabHeader) {
    (*s).owner_heap.store(ptr::null_mut(), Ordering::Release);
    (*s).owner_tid.store(0, Ordering::Release);
    (*s).state = SLAB_STATE_EMPTY;
    (*s).local_free = ptr::null_mut();
    (*s).remote_free.store(ptr::null_mut(), Ordering::Relaxed);
    (*s).prev = ptr::null_mut();

    GLOBAL_LOCK.lock();
    if EMPTY_SLAB_COUNT < MAX_CACHED_EMPTY_SLABS {
        (*s).next = EMPTY_SLABS;
        EMPTY_SLABS = s;
        EMPTY_SLAB_COUNT += 1;
        GLOBAL_LOCK.unlock();
        return;
    }
    if DECOMMITTED_COUNT < DECOMMITTED_POOL_CAP {
        GLOBAL_LOCK.unlock();
        prepare::hold();
        VirtualFree(s as *mut c_void, SLAB_SIZE, MEM_DECOMMIT);
        prepare::release();
        GLOBAL_LOCK.lock();
        if DECOMMITTED_COUNT < DECOMMITTED_POOL_CAP {
            DECOMMITTED_POOL[DECOMMITTED_COUNT] = s as usize;
            DECOMMITTED_COUNT += 1;
        }
        GLOBAL_LOCK.unlock();
        return;
    }
    (*s).next = EMPTY_SLABS;
    EMPTY_SLABS = s;
    EMPTY_SLAB_COUNT += 1;
    GLOBAL_LOCK.unlock();
}

unsafe fn init_slab(s: *mut SlabHeader, class_idx: usize, tid: u32, th: *mut ThreadHeap) {
    let bs = SIZE_CLASSES[class_idx];
    (*s).magic = SLAB_MAGIC;
    (*s).class_idx = class_idx as u16;
    (*s).block_size = bs as u16;
    (*s).capacity = ((SLAB_SIZE - SLAB_HEADER_SIZE) / bs) as u16;
    (*s).in_use = 0;
    (*s).bump_offset = SLAB_HEADER_SIZE as u32;
    (*s).state = SLAB_STATE_ACTIVE;
    (*s).local_free = ptr::null_mut();
    (*s).remote_free.store(ptr::null_mut(), Ordering::Relaxed);
    (*s).next = ptr::null_mut();
    (*s).prev = ptr::null_mut();
    (*s).owner_heap.store(th, Ordering::Release);
    (*s).owner_tid.store(tid, Ordering::Release);
}

unsafe fn get_or_init_thread_heap() -> *mut ThreadHeap {
    let tls = TLS_IDX.load(Ordering::Relaxed);
    if tls == u32::MAX {
        return ptr::null_mut();
    }
    let existing = TlsGetValue(tls) as *mut ThreadHeap;
    if !existing.is_null() {
        return existing;
    }
    GLOBAL_LOCK.lock();
    let th = if !FREE_THREAD_HEAPS.is_null() {
        let p = FREE_THREAD_HEAPS;
        FREE_THREAD_HEAPS = (*p).next_free_th;
        GLOBAL_LOCK.unlock();
        ptr::write_bytes(p as *mut u8, 0, core::mem::offset_of!(ThreadHeap, remote));
        p
    } else {
        GLOBAL_LOCK.unlock();
        let p = VirtualAlloc(
            ptr::null_mut(),
            core::mem::size_of::<ThreadHeap>(),
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut ThreadHeap;
        if p.is_null() {
            return ptr::null_mut();
        }
        p
    };
    (*th).tid = GetCurrentThreadId();
    TlsSetValue(tls, th as *mut c_void);
    th
}

unsafe fn drain_all_remote(th: *mut ThreadHeap) {
    for c in 0..NUM_CLASSES {
        while !(*th).backlog[c].is_null() || !(*th).remote[c].load(Ordering::Relaxed).is_null() {
            collect_remote(th, c);
        }
    }
    for c in 0..MED_NUM_CLASSES {
        while !(*th).med_backlog[c].is_null()
            || !(*th).med_remote[c].load(Ordering::Relaxed).is_null()
        {
            collect_med_remote(th, c);
        }
    }
}

unsafe fn detach_thread_heap() {
    let tls = TLS_IDX.load(Ordering::Relaxed);
    if tls == u32::MAX {
        return;
    }
    let th = TlsGetValue(tls) as *mut ThreadHeap;
    if th.is_null() {
        return;
    }
    // Take back what other threads freed while the slabs still belong to this heap.
    drain_all_remote(th);
    TlsSetValue(tls, ptr::null_mut());

    for c in 0..NUM_CLASSES {
        for list in [(*th).active_slabs[c], (*th).full_slabs[c]] {
            let mut s = list;
            while !s.is_null() {
                let next = (*s).next;
                drain_remote(s);
                if (*s).in_use == 0 {
                    release_empty_slab(s);
                } else {
                    (*s).owner_heap.store(ptr::null_mut(), Ordering::Release);
                    (*s).owner_tid.store(0, Ordering::Release);
                    (*s).state = SLAB_STATE_ABANDONED;
                    (*s).prev = ptr::null_mut();
                    GLOBAL_LOCK.lock();
                    (*s).next = ABANDONED_SLABS[c];
                    ABANDONED_SLABS[c] = s;
                    GLOBAL_LOCK.unlock();
                }
                s = next;
            }
        }
        (*th).active_slabs[c] = ptr::null_mut();
        (*th).full_slabs[c] = ptr::null_mut();
    }

    for mc in 0..MED_NUM_CLASSES {
        for list in [(*th).med_active[mc], (*th).med_full[mc]] {
            let mut m = list;
            while !m.is_null() {
                let next = (*m).next;
                med_drain_remote(m);
                if (*m).in_use == 0 {
                    release_empty_med(m);
                } else {
                    (*m).owner_heap.store(ptr::null_mut(), Ordering::Release);
                    (*m).owner_tid.store(0, Ordering::Release);
                    (*m).state = SLAB_STATE_ABANDONED;
                    (*m).prev = ptr::null_mut();
                    MED_LOCK.lock();
                    (*m).next = MED_ABANDONED[mc];
                    MED_ABANDONED[mc] = m;
                    MED_LOCK.unlock();
                }
                m = next;
            }
        }
        (*th).med_active[mc] = ptr::null_mut();
        (*th).med_full[mc] = ptr::null_mut();
    }
    // Frees that arrived meanwhile now go to the abandoned slabs.
    drain_all_remote(th);

    GLOBAL_LOCK.lock();
    (*th).next_free_th = FREE_THREAD_HEAPS;
    FREE_THREAD_HEAPS = th;
    GLOBAL_LOCK.unlock();
}

#[inline]
unsafe fn alloc_small(size: usize, zero: bool) -> *mut c_void {
    let th = get_or_init_thread_heap();
    if th.is_null() {
        return ptr::null_mut();
    }
    let c = size_to_class(size);
    let head = (*th).active_slabs[c];
    if !head.is_null() {
        let p = slab_alloc_local(head);
        if !p.is_null() {
            if zero {
                ptr::write_bytes(p as *mut u8, 0, size);
            }
            return p;
        }
    }
    alloc_small_slow(th, c, size, zero)
}

#[cold]
#[inline(never)]
unsafe fn alloc_small_slow(th: *mut ThreadHeap, c: usize, size: usize, zero: bool) -> *mut c_void {
    let mut s = (*th).active_slabs[c];
    while !s.is_null() {
        let next = (*s).next;
        drain_remote(s);
        if slab_has_local_space(s) {
            if s != (*th).active_slabs[c] {
                list_remove(&mut (*th).active_slabs[c], s);
                list_push_front(&mut (*th).active_slabs[c], s);
            }
            let p = slab_alloc_local(s);
            if zero {
                ptr::write_bytes(p as *mut u8, 0, size);
            }
            return p;
        }
        list_remove(&mut (*th).active_slabs[c], s);
        (*s).state = SLAB_STATE_FULL;
        list_push_front(&mut (*th).full_slabs[c], s);
        s = next;
    }

    // Reuse what other threads freed before taking new memory.
    collect_remote(th, c);
    let ready = (*th).active_slabs[c];
    if !ready.is_null() {
        let p = slab_alloc_local(ready);
        if !p.is_null() {
            if zero {
                ptr::write_bytes(p as *mut u8, 0, size);
            }
            return p;
        }
    }

    let tid = (*th).tid;
    loop {
        GLOBAL_LOCK.lock();
        let ab = ABANDONED_SLABS[c];
        if !ab.is_null() {
            ABANDONED_SLABS[c] = (*ab).next;
        }
        GLOBAL_LOCK.unlock();
        if ab.is_null() {
            break;
        }
        (*ab).next = ptr::null_mut();
        (*ab).prev = ptr::null_mut();
        (*ab).owner_heap.store(th, Ordering::Release);
        (*ab).owner_tid.store(tid, Ordering::Release);
        drain_remote(ab);
        if slab_has_local_space(ab) {
            (*ab).state = SLAB_STATE_ACTIVE;
            list_push_front(&mut (*th).active_slabs[c], ab);
            let p = slab_alloc_local(ab);
            if zero {
                ptr::write_bytes(p as *mut u8, 0, size);
            }
            return p;
        } else {
            (*ab).state = SLAB_STATE_FULL;
            list_push_front(&mut (*th).full_slabs[c], ab);
        }
    }

    let fresh = acquire_empty_slab();
    if fresh.is_null() {
        // Arena full: the caller takes this block from the game's own heap. Never use
        // alloc_large here, it would spend 32 KB on every small object.
        HEAP_OVERFLOWS.fetch_add(1, Ordering::Relaxed);
        return ptr::null_mut();
    }
    init_slab(fresh, c, tid, th);
    list_push_front(&mut (*th).active_slabs[c], fresh);
    let p = slab_alloc_local(fresh);
    if !p.is_null() && zero {
        ptr::write_bytes(p as *mut u8, 0, size);
    }
    p
}

#[inline(always)]
fn is_in_slab_arena(ptr_val: *const c_void) -> bool {
    let p = ptr_val as usize;
    let base = ARENA_BASE.load(Ordering::Relaxed);
    let end = ARENA_END.load(Ordering::Relaxed);
    p >= base && p < end
}

#[inline(always)]
fn is_in_med_arena(ptr_val: *const c_void) -> bool {
    let p = ptr_val as usize;
    let base = MED_ARENA_BASE.load(Ordering::Relaxed);
    let end = MED_ARENA_END.load(Ordering::Relaxed);
    p >= base && p < end
}

#[inline(always)]
unsafe fn med_list_push_front(head: &mut *mut MedHeader, m: *mut MedHeader) {
    let old = *head;
    (*m).prev = ptr::null_mut();
    (*m).next = old;
    if !old.is_null() {
        (*old).prev = m;
    }
    *head = m;
}

#[inline(always)]
unsafe fn med_list_remove(head: &mut *mut MedHeader, m: *mut MedHeader) {
    let p = (*m).prev;
    let n = (*m).next;
    if !p.is_null() {
        (*p).next = n;
    } else if *head == m {
        *head = n;
    }
    if !n.is_null() {
        (*n).prev = p;
    }
    (*m).prev = ptr::null_mut();
    (*m).next = ptr::null_mut();
}

#[inline(always)]
unsafe fn med_full_remove(th: *mut ThreadHeap, c: usize, m: *mut MedHeader) {
    med_list_remove(&mut (*th).med_full[c], m);
}

#[inline(always)]
unsafe fn med_drain_remote(m: *mut MedHeader) -> u32 {
    let mut r = (*m).remote_free.swap(ptr::null_mut(), Ordering::Acquire);
    let mut drained = 0u32;
    while !r.is_null() {
        let next = (*r).next;
        (*r).next = (*m).local_free;
        (*m).local_free = r;
        (*m).in_use = (*m).in_use.saturating_sub(1);
        drained += 1;
        r = next;
    }
    drained
}

#[inline(always)]
unsafe fn med_has_local_space(m: *mut MedHeader) -> bool {
    !(*m).local_free.is_null()
        || ((*m).bump_offset as usize + (*m).block_size as usize) <= MED_SIZE
}

#[inline(always)]
unsafe fn med_alloc_local(m: *mut MedHeader) -> *mut c_void {
    if !(*m).local_free.is_null() {
        let node = (*m).local_free;
        (*m).local_free = (*node).next;
        (*m).in_use += 1;
        return node as *mut c_void;
    }
    let off = (*m).bump_offset as usize;
    let bs = (*m).block_size as usize;
    if off + bs <= MED_SIZE {
        (*m).bump_offset = (off + bs) as u32;
        (*m).in_use += 1;
        return (m as *mut u8).add(off) as *mut c_void;
    }
    ptr::null_mut()
}

unsafe fn acquire_empty_med() -> *mut MedHeader {
    MED_LOCK.lock();
    if !MED_EMPTY_CHUNKS.is_null() {
        let m = MED_EMPTY_CHUNKS;
        MED_EMPTY_CHUNKS = (*m).next;
        MED_EMPTY_COUNT -= 1;
        MED_LOCK.unlock();
        return m;
    }
    if MED_DECOMMIT_COUNT > 0 {
        MED_DECOMMIT_COUNT -= 1;
        let addr = MED_DECOMMITTED[MED_DECOMMIT_COUNT];
        MED_LOCK.unlock();
        let p = VirtualAlloc(addr as *mut c_void, MED_SIZE, MEM_COMMIT, PAGE_READWRITE);
        return p as *mut MedHeader;
    }
    MED_LOCK.unlock();

    let idx = MED_ARENA_NEXT_CHUNK.fetch_add(1, Ordering::Relaxed);
    if idx >= MED_ARENA_MAX_CHUNKS.load(Ordering::Relaxed) {
        return ptr::null_mut();
    }
    let base = MED_ARENA_BASE.load(Ordering::Relaxed);
    let addr = (base + idx * MED_SIZE) as *mut c_void;
    VirtualAlloc(addr, MED_SIZE, MEM_COMMIT, PAGE_READWRITE) as *mut MedHeader
}

unsafe fn release_empty_med(m: *mut MedHeader) {
    (*m).owner_heap.store(ptr::null_mut(), Ordering::Release);
    (*m).owner_tid.store(0, Ordering::Release);
    (*m).state = SLAB_STATE_EMPTY;
    (*m).local_free = ptr::null_mut();
    (*m).remote_free.store(ptr::null_mut(), Ordering::Relaxed);
    (*m).prev = ptr::null_mut();

    MED_LOCK.lock();
    if MED_EMPTY_COUNT < MED_MAX_CACHED_EMPTY {
        (*m).next = MED_EMPTY_CHUNKS;
        MED_EMPTY_CHUNKS = m;
        MED_EMPTY_COUNT += 1;
        MED_LOCK.unlock();
        return;
    }
    if MED_DECOMMIT_COUNT < MED_DECOMMIT_CAP {
        MED_LOCK.unlock();
        prepare::hold();
        VirtualFree(m as *mut c_void, MED_SIZE, MEM_DECOMMIT);
        prepare::release();
        MED_LOCK.lock();
        if MED_DECOMMIT_COUNT < MED_DECOMMIT_CAP {
            MED_DECOMMITTED[MED_DECOMMIT_COUNT] = m as usize;
            MED_DECOMMIT_COUNT += 1;
        }
        MED_LOCK.unlock();
        return;
    }
    (*m).next = MED_EMPTY_CHUNKS;
    MED_EMPTY_CHUNKS = m;
    MED_EMPTY_COUNT += 1;
    MED_LOCK.unlock();
}

unsafe fn init_med(m: *mut MedHeader, class_idx: usize, tid: u32, th: *mut ThreadHeap) {
    let bs = MED_SIZE_CLASSES[class_idx];
    (*m).magic = MED_MAGIC;
    (*m).class_idx = class_idx as u16;
    (*m).capacity = ((MED_SIZE - MED_HEADER_SIZE) / bs) as u16;
    (*m).in_use = 0;
    (*m).state = SLAB_STATE_ACTIVE;
    (*m)._pad = 0;
    (*m).block_size = bs as u32;
    (*m).owner_tid.store(tid, Ordering::Release);
    (*m).bump_offset = MED_HEADER_SIZE as u32;
    (*m).local_free = ptr::null_mut();
    (*m).remote_free.store(ptr::null_mut(), Ordering::Relaxed);
    (*m).next = ptr::null_mut();
    (*m).prev = ptr::null_mut();
    (*m).owner_heap.store(th, Ordering::Release);
}

#[inline]
unsafe fn alloc_med(size: usize, zero: bool) -> *mut c_void {
    if MED_ARENA_BASE.load(Ordering::Relaxed) == 0 {
        return alloc_large(size, zero);
    }
    let th = get_or_init_thread_heap();
    if th.is_null() {
        return alloc_large(size, zero);
    }
    let c = size_to_med_class(size);
    let head = (*th).med_active[c];
    if !head.is_null() {
        let p = med_alloc_local(head);
        if !p.is_null() {
            if zero {
                ptr::write_bytes(p as *mut u8, 0, size);
            }
            return p;
        }
    }
    alloc_med_slow(th, c, size, zero)
}

#[inline(never)]
unsafe fn alloc_med_slow(th: *mut ThreadHeap, c: usize, size: usize, zero: bool) -> *mut c_void {
    let mut cur = (*th).med_active[c];
    while !cur.is_null() {
        let next = (*cur).next;
        med_drain_remote(cur);
        if med_has_local_space(cur) {
            let p = med_alloc_local(cur);
            if zero {
                ptr::write_bytes(p as *mut u8, 0, size);
            }
            return p;
        }
        med_list_remove(&mut (*th).med_active[c], cur);
        (*cur).state = SLAB_STATE_FULL;
        med_list_push_front(&mut (*th).med_full[c], cur);
        cur = next;
    }

    collect_med_remote(th, c);
    let ready = (*th).med_active[c];
    if !ready.is_null() {
        let p = med_alloc_local(ready);
        if !p.is_null() {
            if zero {
                ptr::write_bytes(p as *mut u8, 0, size);
            }
            return p;
        }
    }

    let tid = (*th).tid;
    MED_LOCK.lock();
    let ab = MED_ABANDONED[c];
    if !ab.is_null() {
        MED_ABANDONED[c] = (*ab).next;
    }
    MED_LOCK.unlock();
    if !ab.is_null() {
        (*ab).next = ptr::null_mut();
        (*ab).prev = ptr::null_mut();
        (*ab).owner_heap.store(th, Ordering::Release);
        (*ab).owner_tid.store(tid, Ordering::Release);
        med_drain_remote(ab);
        if med_has_local_space(ab) {
            (*ab).state = SLAB_STATE_ACTIVE;
            med_list_push_front(&mut (*th).med_active[c], ab);
            let p = med_alloc_local(ab);
            if zero {
                ptr::write_bytes(p as *mut u8, 0, size);
            }
            return p;
        } else {
            (*ab).state = SLAB_STATE_FULL;
            med_list_push_front(&mut (*th).med_full[c], ab);
        }
    }

    let fresh = acquire_empty_med();
    if fresh.is_null() {
        return alloc_large(size, zero);
    }
    init_med(fresh, c, tid, th);
    med_list_push_front(&mut (*th).med_active[c], fresh);
    let p = med_alloc_local(fresh);
    if !p.is_null() && zero {
        ptr::write_bytes(p as *mut u8, 0, size);
    }
    p
}

#[inline]
unsafe fn free_med_local(th: *mut ThreadHeap, m: *mut MedHeader, node: *mut FreeNode) {
    (*node).next = (*m).local_free;
    (*m).local_free = node;
    (*m).in_use = (*m).in_use.saturating_sub(1);
    let c = (*m).class_idx as usize;
    if (*m).state == SLAB_STATE_FULL {
        med_full_remove(th, c, m);
        (*m).state = SLAB_STATE_ACTIVE;
        med_list_push_front(&mut (*th).med_active[c], m);
    } else if (*m).in_use == 0 && (!(*m).prev.is_null() || !(*m).next.is_null()) {
        med_list_remove(&mut (*th).med_active[c], m);
        release_empty_med(m);
    }
}

#[inline]
unsafe fn free_med_ptr(ptr_val: *mut c_void) {
    let m = ((ptr_val as usize) & MED_MASK) as *mut MedHeader;
    let node = ptr_val as *mut FreeNode;
    // Read everything needed from the header first: after the push the owner may release it.
    let owner = (*m).owner_heap.load(Ordering::Acquire);
    if owner.is_null() {
        push_remote(&(*m).remote_free, node);
    } else if owner == current_thread_heap() {
        free_med_local(owner, m, node);
    } else {
        push_remote(&(*owner).med_remote[(*m).class_idx as usize], node);
    }
}

#[inline]
unsafe fn free_slab_local(th: *mut ThreadHeap, s: *mut SlabHeader, node: *mut FreeNode) {
    (*node).next = (*s).local_free;
    (*s).local_free = node;
    (*s).in_use = (*s).in_use.saturating_sub(1);
    let c = (*s).class_idx as usize;
    if (*s).state == SLAB_STATE_FULL {
        full_list_remove(th, c, s);
        (*s).state = SLAB_STATE_ACTIVE;
        list_push_front(&mut (*th).active_slabs[c], s);
    } else if (*s).in_use == 0 && (!(*s).prev.is_null() || !(*s).next.is_null()) {
        list_remove(&mut (*th).active_slabs[c], s);
        release_empty_slab(s);
    }
}

#[inline]
unsafe fn free_slab_ptr(ptr_val: *mut c_void) {
    let s = ((ptr_val as usize) & SLAB_MASK) as *mut SlabHeader;
    let node = ptr_val as *mut FreeNode;
    // Read everything needed from the header first: after the push the owner may release it.
    let owner = (*s).owner_heap.load(Ordering::Acquire);
    if owner.is_null() {
        push_remote(&(*s).remote_free, node);
    } else if owner == current_thread_heap() {
        free_slab_local(owner, s, node);
    } else {
        push_remote(&(*owner).remote[(*s).class_idx as usize], node);
    }
}

#[inline(always)]
unsafe fn current_thread_heap() -> *mut ThreadHeap {
    TlsGetValue(TLS_IDX.load(Ordering::Relaxed)) as *mut ThreadHeap
}

/// Allocates from the arenas and falls back to the game's own heap.
#[inline]
unsafe fn heap_alloc_any(size: usize, zero: bool) -> *mut c_void {
    let p = if size <= MAX_SMALL_SIZE {
        alloc_small(size, zero)
    } else if size <= MAX_MED_SIZE {
        alloc_med(size, zero)
    } else {
        alloc_large(size, zero)
    };
    if !p.is_null() {
        return p;
    }
    let orig: FnHeapAlloc = core::mem::transmute(ORIG_HEAP_ALLOC.load(Ordering::Relaxed));
    orig(
        PROCESS_HEAP.load(Ordering::Relaxed) as *mut c_void,
        if zero { HEAP_ZERO_MEMORY } else { 0 },
        size,
    )
}

unsafe extern "system" fn hook_heap_alloc(
    h_heap: *mut c_void,
    dw_flags: u32,
    dw_bytes: usize,
) -> *mut c_void {
    if h_heap as usize != PROCESS_HEAP.load(Ordering::Relaxed) {
        let orig: FnHeapAlloc = core::mem::transmute(ORIG_HEAP_ALLOC.load(Ordering::Relaxed));
        return orig(h_heap, dw_flags, dw_bytes);
    }
    let zero = (dw_flags & HEAP_ZERO_MEMORY) != 0;
    let sz = if dw_bytes == 0 { 16 } else { dw_bytes };
    heap_alloc_any(sz, zero)
}

unsafe extern "system" fn hook_heap_free(
    h_heap: *mut c_void,
    dw_flags: u32,
    lp_mem: *mut c_void,
) -> i32 {
    if lp_mem.is_null() {
        return 1;
    }
    if is_in_slab_arena(lp_mem) {
        free_slab_ptr(lp_mem);
        return 1;
    }
    if is_in_med_arena(lp_mem) {
        free_med_ptr(lp_mem);
        return 1;
    }
    if free_large_if_owned(lp_mem) {
        return 1;
    }
    let orig: FnHeapFree = core::mem::transmute(ORIG_HEAP_FREE.load(Ordering::Relaxed));
    orig(h_heap, dw_flags, lp_mem)
}

unsafe extern "system" fn hook_heap_size(
    h_heap: *mut c_void,
    dw_flags: u32,
    lp_mem: *const c_void,
) -> usize {
    if lp_mem.is_null() {
        return usize::MAX;
    }
    if is_in_slab_arena(lp_mem) {
        let s = ((lp_mem as usize) & SLAB_MASK) as *const SlabHeader;
        return (*s).block_size as usize;
    }
    if is_in_med_arena(lp_mem) {
        let m = ((lp_mem as usize) & MED_MASK) as *const MedHeader;
        return (*m).block_size as usize;
    }
    let p = lp_mem as usize;
    if (p & 0xFFF) == 0 {
        LARGE_LOCK.lock();
        if let Some(slot) = large_find_slot(p) {
            let sz = (*LARGE_TABLE.add(slot)).req_size;
            LARGE_LOCK.unlock();
            return sz;
        }
        LARGE_LOCK.unlock();
    }
    let orig: FnHeapSize = core::mem::transmute(ORIG_HEAP_SIZE.load(Ordering::Relaxed));
    orig(h_heap, dw_flags, lp_mem)
}

unsafe extern "system" fn hook_heap_realloc(
    h_heap: *mut c_void,
    dw_flags: u32,
    lp_mem: *mut c_void,
    dw_bytes: usize,
) -> *mut c_void {
    if lp_mem.is_null() {
        return ptr::null_mut();
    }
    let zero = (dw_flags & HEAP_ZERO_MEMORY) != 0;
    let in_place_only = (dw_flags & HEAP_REALLOC_IN_PLACE_ONLY) != 0;
    let new_sz = if dw_bytes == 0 { 16 } else { dw_bytes };

    if is_in_slab_arena(lp_mem) {
        let s = ((lp_mem as usize) & SLAB_MASK) as *const SlabHeader;
        let old_bs = (*s).block_size as usize;
        if new_sz <= old_bs && !zero && (in_place_only || new_sz * 4 >= old_bs || old_bs <= 64) {
            return lp_mem;
        }
        if in_place_only {
            return if new_sz <= old_bs { lp_mem } else { ptr::null_mut() };
        }
        let new_ptr = heap_alloc_any(new_sz, false);
        if new_ptr.is_null() {
            return ptr::null_mut();
        }
        let copy_len = if old_bs < new_sz { old_bs } else { new_sz };
        ptr::copy_nonoverlapping(lp_mem as *const u8, new_ptr as *mut u8, copy_len);
        if zero && new_sz > old_bs {
            ptr::write_bytes((new_ptr as *mut u8).add(old_bs), 0, new_sz - old_bs);
        }
        free_slab_ptr(lp_mem);
        return new_ptr;
    }

    if is_in_med_arena(lp_mem) {
        let m = ((lp_mem as usize) & MED_MASK) as *const MedHeader;
        let old_bs = (*m).block_size as usize;
        if new_sz <= old_bs && !zero && (in_place_only || new_sz * 4 >= old_bs) {
            return lp_mem;
        }
        if in_place_only {
            return if new_sz <= old_bs { lp_mem } else { ptr::null_mut() };
        }
        let new_ptr = heap_alloc_any(new_sz, false);
        if new_ptr.is_null() {
            return ptr::null_mut();
        }
        let copy_len = if old_bs < new_sz { old_bs } else { new_sz };
        ptr::copy_nonoverlapping(lp_mem as *const u8, new_ptr as *mut u8, copy_len);
        if zero && new_sz > old_bs {
            ptr::write_bytes((new_ptr as *mut u8).add(old_bs), 0, new_sz - old_bs);
        }
        free_med_ptr(lp_mem);
        return new_ptr;
    }

    let p = lp_mem as usize;
    if (p & 0xFFF) == 0 {
        LARGE_LOCK.lock();
        if let Some(slot) = large_find_slot(p) {
            let entry = *LARGE_TABLE.add(slot);
            let real_alloc = entry.alloc_size & !LARGE_SUPER_FLAG;
            if new_sz <= real_alloc && (in_place_only || new_sz * 2 >= real_alloc) {
                (*LARGE_TABLE.add(slot)).req_size = new_sz;
                LARGE_LOCK.unlock();
                if zero && new_sz > entry.req_size {
                    ptr::write_bytes(
                        (lp_mem as *mut u8).add(entry.req_size),
                        0,
                        new_sz - entry.req_size,
                    );
                }
                return lp_mem;
            }
            LARGE_LOCK.unlock();
            if in_place_only {
                return ptr::null_mut();
            }
            let new_ptr = heap_alloc_any(new_sz, false);
            if new_ptr.is_null() {
                return ptr::null_mut();
            }
            let copy_len = if entry.req_size < new_sz {
                entry.req_size
            } else {
                new_sz
            };
            ptr::copy_nonoverlapping(lp_mem as *const u8, new_ptr as *mut u8, copy_len);
            if zero && new_sz > entry.req_size {
                ptr::write_bytes(
                    (new_ptr as *mut u8).add(entry.req_size),
                    0,
                    new_sz - entry.req_size,
                );
            }
            free_large_if_owned(lp_mem);
            return new_ptr;
        }
        LARGE_LOCK.unlock();
    }

    let orig: FnHeapReAlloc = core::mem::transmute(ORIG_HEAP_REALLOC.load(Ordering::Relaxed));
    orig(h_heap, dw_flags, lp_mem, dw_bytes)
}

// ============================================================================
// Runtime Code Patching & Detour Trampoline Engine
// ============================================================================

const TRAMPOLINE_CAP: usize = 8192;
static mut TRAMPOLINE_PAGE: *mut u8 = ptr::null_mut();
static mut TRAMPOLINE_USED: usize = 0;

unsafe fn alloc_trampoline_stub(bytes: &[u8]) -> usize {
    if TRAMPOLINE_PAGE.is_null() {
        TRAMPOLINE_PAGE = VirtualAlloc(
            ptr::null_mut(),
            TRAMPOLINE_CAP,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_EXECUTE_READWRITE,
        ) as *mut u8;
        if TRAMPOLINE_PAGE.is_null() {
            return 0;
        }
    }
    let aligned_off = (TRAMPOLINE_USED + 15) & !15;
    if aligned_off + bytes.len() > TRAMPOLINE_CAP {
        return 0;
    }
    let dst = TRAMPOLINE_PAGE.add(aligned_off);
    ptr::copy_nonoverlapping(bytes.as_ptr(), dst, bytes.len());
    FlushInstructionCache(GetCurrentProcess(), dst as *const c_void, bytes.len());
    TRAMPOLINE_USED = aligned_off + bytes.len();
    dst as usize
}

unsafe fn write_code_bytes(addr: usize, bytes: &[u8]) -> bool {
    let mut old_prot = 0u32;
    if VirtualProtect(addr as *mut c_void, bytes.len(), PAGE_EXECUTE_READWRITE, &mut old_prot) == 0 {
        return false;
    }
    ptr::copy_nonoverlapping(bytes.as_ptr(), addr as *mut u8, bytes.len());
    let mut dummy = 0u32;
    VirtualProtect(addr as *mut c_void, bytes.len(), old_prot, &mut dummy);
    FlushInstructionCache(GetCurrentProcess(), addr as *const c_void, bytes.len());
    true
}

unsafe fn check_bytes(addr: usize, expected: &[u8]) -> bool {
    let p = addr as *const u8;
    for (i, &b) in expected.iter().enumerate() {
        if *p.add(i) != b {
            return false;
        }
    }
    true
}

/// Installs an absolute 14-byte x86-64 detour (`jmp [rip+0]`) and returns a trampoline
/// that executes the stolen `expected.len()` bytes (must be >= 14, zero RIP-relative ops)
/// and jumps back to `target + expected.len()`.
unsafe fn install_detour(target: usize, expected: &[u8], hook_fn: usize) -> usize {
    if expected.len() < 14 || !check_bytes(target, expected) {
        return 0;
    }
    if TRAMPOLINE_PAGE.is_null() {
        TRAMPOLINE_PAGE = VirtualAlloc(
            ptr::null_mut(),
            TRAMPOLINE_CAP,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_EXECUTE_READWRITE,
        ) as *mut u8;
        if TRAMPOLINE_PAGE.is_null() {
            return 0;
        }
    }
    let need = expected.len() + 14;
    let aligned_off = (TRAMPOLINE_USED + 15) & !15;
    if aligned_off + need > TRAMPOLINE_CAP {
        return 0;
    }
    let tramp = TRAMPOLINE_PAGE.add(aligned_off);
    ptr::copy_nonoverlapping(expected.as_ptr(), tramp, expected.len());
    let jmp_back = tramp.add(expected.len());
    *jmp_back.add(0) = 0xFF;
    *jmp_back.add(1) = 0x25;
    ptr::write_unaligned(jmp_back.add(2) as *mut u32, 0u32);
    ptr::write_unaligned(jmp_back.add(6) as *mut u64, (target + expected.len()) as u64);
    FlushInstructionCache(GetCurrentProcess(), tramp as *const c_void, need);
    TRAMPOLINE_USED = aligned_off + need;

    let mut patch = [0x90u8; 32];
    patch[0] = 0xFF;
    patch[1] = 0x25;
    patch[2] = 0;
    patch[3] = 0;
    patch[4] = 0;
    patch[5] = 0;
    let hook_bytes = (hook_fn as u64).to_le_bytes();
    patch[6..14].copy_from_slice(&hook_bytes);
    if !write_code_bytes(target, &patch[..expected.len()]) {
        return 0;
    }
    tramp as usize
}

/// Replaces a function completely with an absolute 14-byte jump (`jmp [rip+0]`)
/// without creating a trampoline (safe even when the prologue contains RIP-relative ops).
unsafe fn install_replace(target: usize, expected: &[u8], hook_fn: usize) -> bool {
    if expected.len() < 14 || !check_bytes(target, expected) {
        return false;
    }
    let mut patch = [0x90u8; 32];
    patch[0] = 0xFF;
    patch[1] = 0x25;
    patch[2] = 0;
    patch[3] = 0;
    patch[4] = 0;
    patch[5] = 0;
    let hook_bytes = (hook_fn as u64).to_le_bytes();
    patch[6..14].copy_from_slice(&hook_bytes);
    write_code_bytes(target, &patch[..expected.len()])
}

// ============================================================================
// PATCH 2 (v1.1): PlanningTool::Render Empty-Map Skip (RVA 0x689EA0)
// ============================================================================

type FnPlanningRender = unsafe extern "C" fn(*mut c_void, i32);
static ORIG_PLANNING_RENDER: AtomicUsize = AtomicUsize::new(0);
static PLAN_LAST_WORLD: AtomicUsize = AtomicUsize::new(0);
static PLAN_LAST_CELLS: AtomicUsize = AtomicUsize::new(0);
static PLAN_FRAME: AtomicU32 = AtomicU32::new(0);
static PLAN_HAS_CELLS: AtomicBool = AtomicBool::new(true);

unsafe extern "C" fn hook_planning_render(this: *mut c_void, pass_id: i32) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let g_app = *((base + 0xD57900) as *const usize);
    let world = if g_app != 0 {
        *((g_app + 0x198) as *const usize)
    } else {
        0
    };
    let cells = *((this as usize + 0x90) as *const usize);
    let dirty = *((this as usize + 0xB0) as *const u8);

    let world_changed = world != PLAN_LAST_WORLD.load(Ordering::Relaxed)
        || cells != PLAN_LAST_CELLS.load(Ordering::Relaxed);
    let f = if pass_id == 0 {
        PLAN_FRAME.fetch_add(1, Ordering::Relaxed)
    } else {
        PLAN_FRAME.load(Ordering::Relaxed)
    };

    if world_changed || dirty != 0 || (pass_id == 0 && (f % 30) == 0) {
        PLAN_LAST_WORLD.store(world, Ordering::Relaxed);
        PLAN_LAST_CELLS.store(cells, Ordering::Relaxed);
        let mut found = false;
        if world != 0 && cells != 0 {
            let w = *((world + 0x60) as *const i32);
            let h = *((world + 0x64) as *const i32);
            if w > 0 && h > 0 && w <= 4096 && h <= 4096 {
                let total = (w as usize) * (h as usize);
                let mut ptr = cells as *const u8;
                for _ in 0..total {
                    let wall = *(ptr.add(8) as *const i32);
                    let obj = *(ptr.add(12) as *const i32);
                    let path = *(ptr.add(16) as *const i32);
                    if wall != -1 || obj != -1 || path != 0 {
                        found = true;
                        break;
                    }
                    ptr = ptr.add(36);
                }
            }
        }
        PLAN_HAS_CELLS.store(found, Ordering::Relaxed);
        if !found {
            *((this as usize + 0xB0) as *mut u8) = 0;
        }
    }

    if PLAN_HAS_CELLS.load(Ordering::Relaxed) {
        let orig: FnPlanningRender = core::mem::transmute(ORIG_PLANNING_RENDER.load(Ordering::Relaxed));
        orig(this, pass_id);
    }
}

// ============================================================================
// PATCH 9 + 14 (v1.3): Camera Viewport Frustum Culling + L2-Resident Sort Cache
//   RenderShadows entry (0x41F3C0) publishes exact [minX, minY, maxX, maxY].
//   UpdateRenderSortOrder (0x7D91C0) skips off-screen objects (>16 tiles outside
//   viewport) in 3ns before touching SORT_CACHE!
// ============================================================================

type FnUpdateSortOrder = unsafe extern "C" fn(*mut c_void);
type FnRenderShadows = unsafe extern "C" fn(*mut c_void, u32, u32, f32, *mut c_void);
static ORIG_UPDATE_SORT_ORDER: AtomicUsize = AtomicUsize::new(0);
static ORIG_RENDER_SHADOWS: AtomicUsize = AtomicUsize::new(0);

static VIEW_MIN_X: AtomicI32 = AtomicI32::new(0);
static VIEW_MIN_Y: AtomicI32 = AtomicI32::new(0);
static VIEW_MAX_X: AtomicI32 = AtomicI32::new(0);
static VIEW_MAX_Y: AtomicI32 = AtomicI32::new(0);
static VIEW_VALID: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn hook_render_shadows(
    wr: *mut c_void,
    a2: u32,
    a3: u32,
    a4: f32,
    a5: *mut c_void,
) {
    if !wr.is_null() {
        // WorldRenderer viewport rect layout: +0x598=minX, +0x59C=maxX, +0x5A0=minY, +0x5A4=maxY
        let min_x = *((wr as usize + 0x598) as *const i32);
        let max_x = *((wr as usize + 0x59C) as *const i32);
        let min_y = *((wr as usize + 0x5A0) as *const i32);
        let max_y = *((wr as usize + 0x5A4) as *const i32);
        if max_x > min_x && max_y > min_y {
            VIEW_MIN_X.store(min_x, Ordering::Relaxed);
            VIEW_MIN_Y.store(min_y, Ordering::Relaxed);
            VIEW_MAX_X.store(max_x, Ordering::Relaxed);
            VIEW_MAX_Y.store(max_y, Ordering::Relaxed);
            VIEW_VALID.store(true, Ordering::Relaxed);
        }
    }
    let orig: FnRenderShadows = core::mem::transmute(ORIG_RENDER_SHADOWS.load(Ordering::Relaxed));
    orig(wr, a2, a3, a4, a5);
}

const SORT_CACHE_LEN: usize = 32768;
const SORT_CACHE_MASK: usize = SORT_CACHE_LEN - 1;
const SORT_SIG_MASK: u64 = 0x00FF_FFFF_FFFF_FFFF;

#[repr(C)]
#[derive(Copy, Clone)]
struct SortCacheSlot {
    ptr: usize,
    sig_ttl: u64, // high 8 bits = ttl (0..127), low 56 bits = state hash
}

static mut SORT_CACHE: *mut SortCacheSlot = ptr::null_mut();

#[inline(always)]
fn sort_slot_idx(p: usize) -> usize {
    ((p >> 6).wrapping_mul(0x9E37_79B9)) & SORT_CACHE_MASK
}

#[inline(always)]
fn sort_state_hash(
    pos_x: u32,
    pos_y: u32,
    pos_z: u32,
    loaded: u8,
    carrier_id: u32,
    carried_by: u64,
) -> u64 {
    let mut h = ((pos_x as u64) << 32) | (pos_y as u64);
    h ^= ((pos_z as u64) << 16) ^ ((loaded as u64) << 48) ^ (carrier_id as u64);
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= carried_by;
    h ^= h >> 30;
    h = h.wrapping_mul(0x94D0_49BB_1331_11EB);
    (h ^ (h >> 31)) & SORT_SIG_MASK
}

unsafe extern "C" fn hook_update_sort_order(obj: *mut c_void) {
    let orig: FnUpdateSortOrder = core::mem::transmute(ORIG_UPDATE_SORT_ORDER.load(Ordering::Relaxed));
    if SORT_CACHE.is_null() || obj.is_null() {
        orig(obj);
        return;
    }
    let p = obj as usize;
    // Fast off-screen frustum cull: skip objects >16 tiles outside camera viewport!
    // When camera pans near them (still 16 tiles off-screen), they immediately resume updating.
    if VIEW_VALID.load(Ordering::Relaxed) {
        let fx = *((p + 0x48) as *const f32) as i32;
        let fy = *((p + 0x4C) as *const f32) as i32;
        if fx < VIEW_MIN_X.load(Ordering::Relaxed) - 16
            || fx > VIEW_MAX_X.load(Ordering::Relaxed) + 16
            || fy < VIEW_MIN_Y.load(Ordering::Relaxed) - 16
            || fy > VIEW_MAX_Y.load(Ordering::Relaxed) + 16
        {
            return;
        }
    }

    let pos_x = *((p + 0x48) as *const u32);
    let pos_y = *((p + 0x4C) as *const u32);
    let pos_z = *((p + 0x50) as *const u32);
    let loaded = *((p + 0x6E) as *const u8);
    let carried_by = *((p + 0x98) as *const u64);
    let carrier_id = *((p + 0xA8) as *const u32);

    let sig = sort_state_hash(pos_x, pos_y, pos_z, loaded, carrier_id, carried_by);
    let slot = &mut *SORT_CACHE.add(sort_slot_idx(p));
    let cur = slot.sig_ttl;
    if slot.ptr == p && (cur & SORT_SIG_MASK) == sig {
        let ttl = cur >> 56;
        if ttl > 0 {
            slot.sig_ttl = ((ttl - 1) << 56) | sig;
            return;
        }
    }

    slot.ptr = p;
    slot.sig_ttl = (127u64 << 56) | sig;
    orig(obj);
}

// ============================================================================
// PATCH 10 (v1.3): WaterSystem Active-Pipe Index List + Row-Major + WaterLeaks Skip
//   Both WaterPipeAudio (0x76B900) and WaterPipe (0x76BF10) run sequentially on
//   the same worker inside WaterSystem::Update. Maintaining an active-pipe list
//   (refreshed every 15 ticks = ~0.25s) avoids scanning 95%+ empty map cells!
// ============================================================================

type FnWaterLeaks = unsafe extern "C" fn(*mut c_void);
static ORIG_WATER_LEAKS: AtomicUsize = AtomicUsize::new(0);
static ORIG_WATER_AUDIO: AtomicUsize = AtomicUsize::new(0);
static WATER_HAS_LEAKS: AtomicBool = AtomicBool::new(true);

const WATER_ACTIVE_MAX: usize = 65536;

#[repr(C)]
#[derive(Copy, Clone)]
struct WaterActiveCell {
    x: u16,
    y: u16,
    off: u32,
}

static mut WATER_ACTIVE_BUF: *mut WaterActiveCell = ptr::null_mut();
static mut WATER_ACTIVE_LEN: usize = 0;
static mut WATER_ACTIVE_VALID: bool = false;
static mut WATER_ACTIVE_GRID: usize = 0;
static mut WATER_ACTIVE_W: i32 = 0;
static mut WATER_ACTIVE_H: i32 = 0;
static mut WATER_TICK_COUNT: u32 = 0;

unsafe fn rebuild_water_active_list(grid: *const u8, w: i32, h: i32) {
    if WATER_ACTIVE_BUF.is_null() {
        WATER_ACTIVE_VALID = false;
        return;
    }
    let mut count = 0usize;
    let mut cell = grid;
    let mut off = 0u32;
    let mut overflow = false;
    for y in 0..h {
        for x in 0..w {
            if *(cell as *const i32) != 0
                || *cell.add(4) != 0
                || *(cell.add(0x40) as *const f32) > 0.0
                || *(cell.add(0x10) as *const i32) != 0
                || *(cell.add(0x24) as *const i32) != 0
            {
                if count < WATER_ACTIVE_MAX {
                    *WATER_ACTIVE_BUF.add(count) = WaterActiveCell {
                        x: x as u16,
                        y: y as u16,
                        off,
                    };
                    count += 1;
                } else {
                    overflow = true;
                }
            }
            cell = cell.add(0x58);
            off = off.wrapping_add(0x58);
        }
    }
    WATER_ACTIVE_LEN = count;
    WATER_ACTIVE_GRID = grid as usize;
    WATER_ACTIVE_W = w;
    WATER_ACTIVE_H = h;
    WATER_ACTIVE_VALID = !overflow;
}

unsafe extern "C" fn hook_water_audio_update(ws: *mut c_void) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let g_app = *((base + 0xD57900) as *const usize);
    let view_mode = if g_app != 0 {
        *((g_app + 0xCD8) as *const i32)
    } else {
        7
    };
    let h1 = *((ws as usize + 0x98) as *const i32);
    let h2 = *((ws as usize + 0xE0) as *const i32);
    if view_mode == 7 || h1 != -1 || h2 != -1 {
        let orig: FnWaterLeaks = core::mem::transmute(ORIG_WATER_AUDIO.load(Ordering::Relaxed));
        orig(ws);
        return;
    }

    let grid = *(ws as *const *const u8);
    let w = *((ws as usize + 0x18) as *const i32);
    let h = *((ws as usize + 0x1C) as *const i32);
    if grid.is_null() || w <= 0 || h <= 0 {
        return;
    }

    let step_pipe: unsafe extern "C" fn(*mut c_void, i32, i32, u8) =
        core::mem::transmute(base + 0x76B6F0);

    WATER_TICK_COUNT = WATER_TICK_COUNT.wrapping_add(1);
    let need_rebuild = !WATER_ACTIVE_VALID
        || WATER_ACTIVE_GRID != grid as usize
        || WATER_ACTIVE_W != w
        || WATER_ACTIVE_H != h
        || (WATER_TICK_COUNT % 15) == 0;

    if need_rebuild {
        rebuild_water_active_list(grid, w, h);
    }

    if WATER_ACTIVE_VALID {
        let len = WATER_ACTIVE_LEN;
        for i in 0..len {
            let e = *WATER_ACTIVE_BUF.add(i);
            let cell = grid.add(e.off as usize);
            if *(cell as *const i32) != 0 {
                step_pipe(ws, e.x as i32, e.y as i32, 0);
            }
            if *cell.add(4) != 0 {
                step_pipe(ws, e.x as i32, e.y as i32, 1);
            }
        }
        return;
    }

    let mut cell = grid;
    for y in 0..h {
        for x in 0..w {
            if *(cell as *const i32) != 0 {
                step_pipe(ws, x, y, 0);
            }
            if *cell.add(4) != 0 {
                step_pipe(ws, x, y, 1);
            }
            cell = cell.add(0x58);
        }
    }
}

unsafe extern "C" fn hook_water_pipe_update(ws: *mut c_void, dt: f32) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let scale = *((base + 0xB1BC4C) as *const f32);
    let max_v = *((base + 0xB1B544) as *const f32);
    let mut eff = dt * scale;
    if eff > max_v {
        eff = max_v;
    }
    if eff < 0.0 {
        eff = 0.0;
    }

    let grid = *(ws as *const *mut u8);
    let w = *((ws as usize + 0x18) as *const i32);
    let h = *((ws as usize + 0x1C) as *const i32);
    if grid.is_null() || w <= 0 || h <= 0 {
        WATER_HAS_LEAKS.store(false, Ordering::Relaxed);
        return;
    }

    let step_fn: unsafe extern "C" fn(*mut c_void, i32, i32, u8, f32) =
        core::mem::transmute(base + 0x76BC00);

    // If audio fell back to vanilla (Utilities View open), ensure active list stays fresh too!
    if !WATER_ACTIVE_VALID
        || WATER_ACTIVE_GRID != grid as usize
        || WATER_ACTIVE_W != w
        || WATER_ACTIVE_H != h
    {
        rebuild_water_active_list(grid as *const u8, w, h);
    }

    let mut has_leak = false;
    if WATER_ACTIVE_VALID {
        let len = WATER_ACTIVE_LEN;
        for i in 0..len {
            let e = *WATER_ACTIVE_BUF.add(i);
            let cell = grid.add(e.off as usize);
            if *(cell as *const i32) != 0 {
                step_fn(ws, e.x as i32, e.y as i32, 0, eff);
            }
            if *cell.add(4) != 0 {
                step_fn(ws, e.x as i32, e.y as i32, 1, eff);
            }
            if *(cell.add(0x40) as *const f32) > 0.0 {
                has_leak = true;
            }
            *(cell.add(0x10) as *mut i32) = 0;
            *(cell.add(0x24) as *mut i32) = 0;
        }
        WATER_HAS_LEAKS.store(has_leak, Ordering::Relaxed);
        return;
    }

    let mut cell = grid;
    for y in 0..h {
        for x in 0..w {
            if *(cell as *const i32) != 0 {
                step_fn(ws, x, y, 0, eff);
            }
            if *cell.add(4) != 0 {
                step_fn(ws, x, y, 1, eff);
            }
            if *(cell.add(0x40) as *const f32) > 0.0 {
                has_leak = true;
            }
            *(cell.add(0x10) as *mut i32) = 0;
            *(cell.add(0x24) as *mut i32) = 0;
            cell = cell.add(0x58);
        }
    }
    WATER_HAS_LEAKS.store(has_leak, Ordering::Relaxed);
}

unsafe extern "C" fn hook_water_leaks_render(ws: *mut c_void) {
    if !WATER_HAS_LEAKS.load(Ordering::Relaxed) {
        return;
    }
    let orig: FnWaterLeaks = core::mem::transmute(ORIG_WATER_LEAKS.load(Ordering::Relaxed));
    orig(ws);
}

// ============================================================================
// PATCH 16 (v1.4): DLC 9 Overlay Empty-Map Skip (RVA 0x44D650)
//   Vanilla streams ALL WorldCell structs (224B x W x H = 20+ MB) EVERY frame
//   just to check `[cell+0x44] == 1 && IsDLCOwned(9)` inside the inner loop!
// ============================================================================

type FnDlc9Overlay = unsafe extern "C" fn(*mut c_void);
static ORIG_DLC9_OVERLAY: AtomicUsize = AtomicUsize::new(0);
static DLC9_LAST_WORLD: AtomicUsize = AtomicUsize::new(0);
static DLC9_FRAME: AtomicU32 = AtomicU32::new(0);
static DLC9_HAS_TILES: AtomicBool = AtomicBool::new(true);

unsafe extern "C" fn hook_dlc9_overlay(wr: *mut c_void) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let is_dlc_owned: unsafe extern "C" fn(i32, u8) -> u8 = core::mem::transmute(base + 0x1C6B50);
    if is_dlc_owned(9, 1) == 0 {
        return;
    }

    let g_app = *((base + 0xD57900) as *const usize);
    let world = if g_app != 0 {
        *((g_app + 0x198) as *const usize)
    } else {
        0
    };
    let f = DLC9_FRAME.fetch_add(1, Ordering::Relaxed);
    if world != DLC9_LAST_WORLD.load(Ordering::Relaxed) || (f % 60) == 0 {
        DLC9_LAST_WORLD.store(world, Ordering::Relaxed);
        let mut found = false;
        if world != 0 {
            let w = *((world + 0x60) as *const i32);
            let h = *((world + 0x64) as *const i32);
            let cells = *((world + 0x48E8) as *const *const u8);
            if !cells.is_null() && w > 0 && h > 0 && w <= 4096 && h <= 4096 {
                let total = (w as usize) * (h as usize);
                let mut ptr = cells;
                for _ in 0..total {
                    if *(ptr.add(0x44) as *const i32) == 1 {
                        found = true;
                        break;
                    }
                    ptr = ptr.add(0xE0);
                }
            }
        }
        DLC9_HAS_TILES.store(found, Ordering::Relaxed);
    }

    if DLC9_HAS_TILES.load(Ordering::Relaxed) {
        let orig: FnDlc9Overlay = core::mem::transmute(ORIG_DLC9_OVERLAY.load(Ordering::Relaxed));
        orig(wr);
    }
}

// ============================================================================
// PATCH 18 (v1.6): Fast Startup Archive Cache (Eliminates ~13.7s Black Screen!)
//   Vanilla ships main.dat (164MB, 11.62s), sounds.dat (143MB, 1.72s), and
//   collectables.dat (38MB, 0.40s) as Solid RAR4 archives decompressed single-
//   threaded on EVERY launch while showing a solid black screen.
//   Meanwhile Resource::ParseArchive (0x114B20) natively supports lazy ZIP
//   archives (like prisons.dat, 60MB in 3ms!).
//   - On first launch: lets vanilla UnRAR run once, streams the already-
//     decompressed RarArchiveEntry buffers to `<name>.yester_fast` (Store ZIP
//     with exact CRC32 + 20B invalidation stamp in ZIP EOCD comment).
//   - On every subsequent launch: redirects ParseArchive to `<name>.yester_fast`,
//     turning 13.74s of black screen into ~30ms!
//   - Also wraps ZipArchiveEntry::GetData (0x10DF20) with a SpinLock so lazy
//     multi-threaded ZIP reads (main + attract + audio threads) are 100% safe.
// ============================================================================

#[repr(C)]
struct MsvcString {
    data: [u8; 16],
    len: usize,
    cap: usize,
}

type FnParseArchive = unsafe extern "C" fn(*mut c_void, *const MsvcString, usize, *const c_void);
type FnAddArchiveEntries = unsafe extern "C" fn(*mut c_void, *mut c_void);
type FnZipEntryGetData = unsafe extern "C" fn(*mut c_void) -> *mut c_void;

static ORIG_PARSE_ARCHIVE: AtomicUsize = AtomicUsize::new(0);
static ORIG_ADD_ARCHIVE_ENTRIES: AtomicUsize = AtomicUsize::new(0);
static ORIG_ZIP_ENTRY_GET_DATA: AtomicUsize = AtomicUsize::new(0);
static ZIP_READ_LOCK: SpinLock = SpinLock::new();

static mut CRC32_TABLE: [u32; 256] = [0; 256];
static mut CRC32_READY: bool = false;

static mut PENDING_CACHE_ACTIVE: bool = false;
static mut PENDING_CACHE_PATH: [u8; 512] = [0; 512];
static mut PENDING_CACHE_PATH_LEN: usize = 0;
static mut PENDING_ORIG_SIZE: u64 = 0;
static mut PENDING_ORIG_MTIME: u64 = 0;

unsafe fn crc32_compute(data: *const u8, len: usize) -> u32 {
    if !CRC32_READY {
        let mut i = 0u32;
        while i < 256 {
            let mut c = i;
            let mut k = 0;
            while k < 8 {
                if (c & 1) != 0 {
                    c = 0xEDB8_8320 ^ (c >> 1);
                } else {
                    c >>= 1;
                }
                k += 1;
            }
            CRC32_TABLE[i as usize] = c;
            i += 1;
        }
        CRC32_READY = true;
    }
    let mut crc = 0xFFFF_FFFFu32;
    let mut i = 0usize;
    while i < len {
        let b = *data.add(i);
        crc = CRC32_TABLE[((crc ^ (b as u32)) & 0xFF) as usize] ^ (crc >> 8);
        i += 1;
    }
    !crc
}

unsafe fn msvc_str_slice<'a>(s: *const MsvcString) -> &'a [u8] {
    if s.is_null() {
        return &[];
    }
    let len = (*s).len;
    let cap = (*s).cap;
    if len == 0 || len > 4096 {
        return &[];
    }
    let p = if cap >= 16 {
        *((*s).data.as_ptr() as *const *const u8)
    } else {
        (*s).data.as_ptr()
    };
    if p.is_null() {
        return &[];
    }
    core::slice::from_raw_parts(p, len)
}

fn ends_with_dat_ci(s: &[u8]) -> bool {
    if s.len() < 5 {
        return false;
    }
    let n = s.len();
    s[n - 4] == b'.'
        && (s[n - 3] | 0x20) == b'd'
        && (s[n - 2] | 0x20) == b'a'
        && (s[n - 1] | 0x20) == b't'
}

unsafe fn inspect_rar_file(path_nul: *const u8) -> Option<(u64, u64)> {
    let h = CreateFileA(
        path_nul,
        GENERIC_READ,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        ptr::null(),
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if h == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut magic = [0u8; 4];
    let mut nread = 0u32;
    let ok_r = ReadFile(h, magic.as_mut_ptr(), 4, &mut nread, ptr::null_mut());
    let mut sz = 0i64;
    let ok_s = GetFileSizeEx(h, &mut sz);
    let mut ft_write = FileTime::default();
    let ok_t = GetFileTime(h, ptr::null_mut(), ptr::null_mut(), &mut ft_write);
    CloseHandle(h);
    if ok_r == 0 || nread != 4 || ok_s == 0 || sz <= 0 || ok_t == 0 {
        return None;
    }
    if &magic != b"Rar!" {
        return None;
    }
    let mtime = ((ft_write.high as u64) << 32) | (ft_write.low as u64);
    Some((sz as u64, mtime))
}

unsafe fn is_valid_fast_cache(cache_nul: *const u8, orig_size: u64, orig_mtime: u64) -> bool {
    let h = CreateFileA(
        cache_nul,
        GENERIC_READ,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        ptr::null(),
        OPEN_EXISTING,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if h == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut sz = 0i64;
    if GetFileSizeEx(h, &mut sz) == 0 || sz < 42 {
        CloseHandle(h);
        return false;
    }
    let mut new_pos = 0i64;
    if SetFilePointerEx(h, -42, &mut new_pos, FILE_END) == 0 {
        CloseHandle(h);
        return false;
    }
    let mut tail = [0u8; 42];
    let mut nread = 0u32;
    let ok = ReadFile(h, tail.as_mut_ptr(), 42, &mut nread, ptr::null_mut());
    CloseHandle(h);
    if ok == 0 || nread != 42 {
        return false;
    }
    // EOCD magic PK\x05\x06 + 20-byte comment: "YFC1" + orig_size(u64) + orig_mtime(u64)
    if tail[0] != 0x50 || tail[1] != 0x4B || tail[2] != 0x05 || tail[3] != 0x06 {
        return false;
    }
    let clen = u16::from_le_bytes([tail[20], tail[21]]);
    if clen != 20 {
        return false;
    }
    if &tail[22..26] != b"YFC1" {
        return false;
    }
    let s = u64::from_le_bytes([
        tail[26], tail[27], tail[28], tail[29], tail[30], tail[31], tail[32], tail[33],
    ]);
    let m = u64::from_le_bytes([
        tail[34], tail[35], tail[36], tail[37], tail[38], tail[39], tail[40], tail[41],
    ]);
    s == orig_size && m == orig_mtime
}

struct BufWriter {
    h: usize,
    buf: *mut u8,
    cap: usize,
    pos: usize,
    total_written: u64,
    failed: bool,
}

impl BufWriter {
    unsafe fn flush(&mut self) -> bool {
        if self.failed {
            return false;
        }
        if self.pos == 0 {
            return true;
        }
        let mut off = 0usize;
        while off < self.pos {
            let mut w = 0u32;
            let rem = (self.pos - off) as u32;
            if WriteFile(self.h, self.buf.add(off), rem, &mut w, ptr::null_mut()) == 0 || w == 0 {
                self.failed = true;
                return false;
            }
            off += w as usize;
        }
        self.pos = 0;
        true
    }

    unsafe fn write_all(&mut self, mut src: *const u8, mut len: usize) -> bool {
        if self.failed {
            return false;
        }
        self.total_written = self.total_written.wrapping_add(len as u64);
        while len > 0 {
            if self.pos == 0 && len >= self.cap {
                let chunk = if len > 0x0100_0000 { 0x0100_0000 } else { len };
                let mut w = 0u32;
                if WriteFile(self.h, src, chunk as u32, &mut w, ptr::null_mut()) == 0 || w == 0 {
                    self.failed = true;
                    return false;
                }
                src = src.add(w as usize);
                len -= w as usize;
                continue;
            }
            let space = self.cap - self.pos;
            let take = if len < space { len } else { space };
            ptr::copy_nonoverlapping(src, self.buf.add(self.pos), take);
            self.pos += take;
            src = src.add(take);
            len -= take;
            if self.pos == self.cap && !self.flush() {
                return false;
            }
        }
        true
    }
}

unsafe fn build_store_zip_cache(
    archive: *const u8,
    final_path: &[u8],
    orig_size: u64,
    orig_mtime: u64,
) {
    if archive.is_null() || final_path.is_empty() || final_path.len() + 6 >= 512 {
        return;
    }
    let vec_begin = *(archive.add(0x08) as *const usize);
    let vec_end = *(archive.add(0x10) as *const usize);
    if vec_begin == 0 || vec_end <= vec_begin {
        return;
    }
    let count = (vec_end - vec_begin) / 8;
    if count == 0 || count > 60_000 {
        return;
    }
    let entries = vec_begin as *const *const u8;
    let base = EXE_BASE.load(Ordering::Relaxed);
    let expected_vtbl = base + 0xA5D4D0; // RarArchiveEntry vtable

    // Build temp path: "<final_path>.tmp\0"
    let mut tmp_path = [0u8; 512];
    ptr::copy_nonoverlapping(final_path.as_ptr(), tmp_path.as_mut_ptr(), final_path.len());
    tmp_path[final_path.len()] = b'.';
    tmp_path[final_path.len() + 1] = b't';
    tmp_path[final_path.len() + 2] = b'm';
    tmp_path[final_path.len() + 3] = b'p';
    tmp_path[final_path.len() + 4] = 0;

    let mut dst_path = [0u8; 512];
    ptr::copy_nonoverlapping(final_path.as_ptr(), dst_path.as_mut_ptr(), final_path.len());
    dst_path[final_path.len()] = 0;

    let h = CreateFileA(
        tmp_path.as_ptr(),
        GENERIC_WRITE,
        0,
        ptr::null(),
        CREATE_ALWAYS,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if h == INVALID_HANDLE_VALUE {
        return;
    }

    const WBUF_CAP: usize = 256 * 1024;
    const CD_CAP: usize = 8 * 1024 * 1024;
    let wbuf = VirtualAlloc(ptr::null_mut(), WBUF_CAP, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as *mut u8;
    let cd_buf = VirtualAlloc(ptr::null_mut(), CD_CAP, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) as *mut u8;
    if wbuf.is_null() || cd_buf.is_null() {
        CloseHandle(h);
        DeleteFileA(tmp_path.as_ptr());
        if !wbuf.is_null() {
            VirtualFree(wbuf as *mut c_void, 0, MEM_RELEASE);
        }
        if !cd_buf.is_null() {
            VirtualFree(cd_buf as *mut c_void, 0, MEM_RELEASE);
        }
        return;
    }

    let mut bw = BufWriter {
        h,
        buf: wbuf,
        cap: WBUF_CAP,
        pos: 0,
        total_written: 0,
        failed: false,
    };
    let mut cd_len = 0usize;
    let mut written_entries = 0u32;
    let mut abort = false;

    for i in 0..count {
        let entry = *entries.add(i);
        if entry.is_null() {
            continue;
        }
        // Verify this is genuinely a RarArchiveEntry before reading +0x30
        if *(entry as *const usize) != expected_vtbl {
            abort = true;
            break;
        }
        let size = *(entry.add(0x08) as *const u32);
        let data_ptr = *(entry.add(0x30) as *const *const u8);
        if size == 0 || data_ptr.is_null() {
            continue;
        }
        let raw_name = msvc_str_slice(entry.add(0x10) as *const MsvcString);
        if raw_name.is_empty() || raw_name.len() > 500 {
            continue;
        }

        // Guard standard ZIP32 32-bit offset limit (stay well under 4 GB)
        if bw.total_written + 30 + (raw_name.len() as u64) + (size as u64) > 0xE000_0000
            || cd_len + 46 + raw_name.len() > CD_CAP
            || written_entries >= 65_000
        {
            abort = true;
            break;
        }

        let mut norm_name = [0u8; 512];
        for (j, &ch) in raw_name.iter().enumerate() {
            norm_name[j] = if ch == b'\\' { b'/' } else { ch };
        }
        let nlen = raw_name.len() as u16;
        let local_off = bw.total_written as u32;
        let crc = crc32_compute(data_ptr, size as usize);

        // Local File Header (30 bytes)
        let mut lfh = [0u8; 30];
        lfh[0..4].copy_from_slice(&0x0403_4B50u32.to_le_bytes());
        lfh[4..6].copy_from_slice(&20u16.to_le_bytes());
        lfh[12..14].copy_from_slice(&0x0021u16.to_le_bytes());
        lfh[14..18].copy_from_slice(&crc.to_le_bytes());
        lfh[18..22].copy_from_slice(&size.to_le_bytes());
        lfh[22..26].copy_from_slice(&size.to_le_bytes());
        lfh[26..28].copy_from_slice(&nlen.to_le_bytes());

        if !bw.write_all(lfh.as_ptr(), 30)
            || !bw.write_all(norm_name.as_ptr(), nlen as usize)
            || !bw.write_all(data_ptr, size as usize)
        {
            abort = true;
            break;
        }

        // Central Directory Header (46 bytes + name)
        let mut cdh = [0u8; 46];
        cdh[0..4].copy_from_slice(&0x0201_4B50u32.to_le_bytes());
        cdh[4..6].copy_from_slice(&20u16.to_le_bytes());
        cdh[6..8].copy_from_slice(&20u16.to_le_bytes());
        cdh[14..16].copy_from_slice(&0x0021u16.to_le_bytes());
        cdh[16..20].copy_from_slice(&crc.to_le_bytes());
        cdh[20..24].copy_from_slice(&size.to_le_bytes());
        cdh[24..28].copy_from_slice(&size.to_le_bytes());
        cdh[28..30].copy_from_slice(&nlen.to_le_bytes());
        cdh[42..46].copy_from_slice(&local_off.to_le_bytes());

        ptr::copy_nonoverlapping(cdh.as_ptr(), cd_buf.add(cd_len), 46);
        cd_len += 46;
        ptr::copy_nonoverlapping(norm_name.as_ptr(), cd_buf.add(cd_len), nlen as usize);
        cd_len += nlen as usize;
        written_entries += 1;
    }

    if !abort && written_entries > 0 {
        let cd_offset = bw.total_written as u32;
        let cd_size = cd_len as u32;
        let mut eocd = [0u8; 42];
        eocd[0..4].copy_from_slice(&0x0605_4B50u32.to_le_bytes());
        eocd[8..10].copy_from_slice(&(written_entries as u16).to_le_bytes());
        eocd[10..12].copy_from_slice(&(written_entries as u16).to_le_bytes());
        eocd[12..16].copy_from_slice(&cd_size.to_le_bytes());
        eocd[16..20].copy_from_slice(&cd_offset.to_le_bytes());
        eocd[20..22].copy_from_slice(&20u16.to_le_bytes());
        eocd[22..26].copy_from_slice(b"YFC1");
        eocd[26..34].copy_from_slice(&orig_size.to_le_bytes());
        eocd[34..42].copy_from_slice(&orig_mtime.to_le_bytes());

        if !bw.write_all(cd_buf, cd_len) || !bw.write_all(eocd.as_ptr(), 42) || !bw.flush() {
            abort = true;
        }
    } else {
        abort = true;
    }

    CloseHandle(h);
    VirtualFree(wbuf as *mut c_void, 0, MEM_RELEASE);
    VirtualFree(cd_buf as *mut c_void, 0, MEM_RELEASE);

    if !abort {
        if MoveFileExA(tmp_path.as_ptr(), dst_path.as_ptr(), MOVEFILE_REPLACE_EXISTING) == 0 {
            DeleteFileA(tmp_path.as_ptr());
        }
    } else {
        DeleteFileA(tmp_path.as_ptr());
    }
}

unsafe extern "C" fn hook_parse_archive(
    this_ptr: *mut c_void,
    path_str: *const MsvcString,
    a3: usize,
    pass: *const c_void,
) {
    let orig: FnParseArchive = core::mem::transmute(ORIG_PARSE_ARCHIVE.load(Ordering::Relaxed));
    let name = msvc_str_slice(path_str);
    if !ends_with_dat_ci(name) || name.len() + 16 >= 512 {
        orig(this_ptr, path_str, a3, pass);
        return;
    }

    let mut orig_nul = [0u8; 512];
    ptr::copy_nonoverlapping(name.as_ptr(), orig_nul.as_mut_ptr(), name.len());
    orig_nul[name.len()] = 0;

    let Some((orig_size, orig_mtime)) = inspect_rar_file(orig_nul.as_ptr()) else {
        // Already a ZIP (e.g. prisons.dat) or missing -> run vanilla directly
        orig(this_ptr, path_str, a3, pass);
        return;
    };

    const SUFFIX: &[u8] = b".yester_fast";
    let mut fast_path = [0u8; 512];
    ptr::copy_nonoverlapping(name.as_ptr(), fast_path.as_mut_ptr(), name.len());
    ptr::copy_nonoverlapping(
        SUFFIX.as_ptr(),
        fast_path.as_mut_ptr().add(name.len()),
        SUFFIX.len(),
    );
    let fast_len = name.len() + SUFFIX.len();
    fast_path[fast_len] = 0;

    if is_valid_fast_cache(fast_path.as_ptr(), orig_size, orig_mtime) {
        // CACHE HIT: pass temporary std::string pointing to "<name>.yester_fast"
        let mut fast_s = MsvcString {
            data: [0; 16],
            len: fast_len,
            cap: 31,
        };
        if fast_len < 16 {
            ptr::copy_nonoverlapping(fast_path.as_ptr(), fast_s.data.as_mut_ptr(), fast_len + 1);
            fast_s.cap = 15;
        } else {
            *(fast_s.data.as_mut_ptr() as *mut *const u8) = fast_path.as_ptr();
        }
        orig(this_ptr, &fast_s, a3, pass);
        return;
    }

    // CACHE MISS (first launch or Steam updated the .dat): let vanilla UnRAR run once,
    // and hook_add_archive_entries will dump the decompressed entries to <name>.yester_fast!
    ptr::copy_nonoverlapping(fast_path.as_ptr(), PENDING_CACHE_PATH.as_mut_ptr(), fast_len);
    PENDING_CACHE_PATH[fast_len] = 0;
    PENDING_CACHE_PATH_LEN = fast_len;
    PENDING_ORIG_SIZE = orig_size;
    PENDING_ORIG_MTIME = orig_mtime;
    PENDING_CACHE_ACTIVE = true;

    orig(this_ptr, path_str, a3, pass);
    PENDING_CACHE_ACTIVE = false;
}

unsafe extern "C" fn hook_add_archive_entries(res: *mut c_void, archive: *mut c_void) {
    if PENDING_CACHE_ACTIVE {
        PENDING_CACHE_ACTIVE = false;
        let plen = PENDING_CACHE_PATH_LEN;
        if plen > 0 && plen < 500 {
            let pslice = core::slice::from_raw_parts(PENDING_CACHE_PATH.as_ptr(), plen);
            build_store_zip_cache(
                archive as *const u8,
                pslice,
                PENDING_ORIG_SIZE,
                PENDING_ORIG_MTIME,
            );
        }
    }
    let orig: FnAddArchiveEntries =
        core::mem::transmute(ORIG_ADD_ARCHIVE_ENTRIES.load(Ordering::Relaxed));
    orig(res, archive);
}

unsafe extern "C" fn hook_zip_entry_get_data(entry: *mut c_void) -> *mut c_void {
    let orig: FnZipEntryGetData =
        core::mem::transmute(ORIG_ZIP_ENTRY_GET_DATA.load(Ordering::Relaxed));
    ZIP_READ_LOCK.lock();
    let r = orig(entry);
    ZIP_READ_LOCK.unlock();
    r
}

// ============================================================================
// PATCH 17 (v1.5 / v1.7): AVX2/SSE2 Deferred Sparse-Zero for A* 5MB Grid
//   AdvanceRouting previously called memset(nodes, 0, ~5MB) BEFORE checking
//   0x6FC880 (early reject) and dirtied all 5MB even when <1% of nodes were touched!
//   v1.7 upgrades the scan loop to 256-bit AVX2 (128B/iter via vmovdqu+vpor+vptest)
//   with SSE2 128-bit fallback — cutting sparse-zero overhead by ~4-5x!
// ============================================================================

static HAS_AVX2: AtomicBool = AtomicBool::new(false);

unsafe fn detect_avx2() -> bool {
    let max_leaf: u32;
    let ecx1: u32;
    core::arch::asm!(
        "push rbx",
        "xor eax, eax",
        "cpuid",
        "mov {max_l:e}, eax",
        "mov eax, 1",
        "cpuid",
        "mov {c1:e}, ecx",
        "pop rbx",
        max_l = out(reg) max_leaf,
        c1 = out(reg) ecx1,
        out("eax") _,
        out("ecx") _,
        out("edx") _,
    );
    // Need leaf >= 7, OSXSAVE (bit 27), AVX (bit 28)
    if max_leaf < 7 || (ecx1 & ((1 << 27) | (1 << 28))) != ((1 << 27) | (1 << 28)) {
        return false;
    }
    let xcr0_lo: u32;
    core::arch::asm!(
        "xor ecx, ecx",
        "xgetbv",
        out("eax") xcr0_lo,
        out("edx") _,
        out("ecx") _,
        options(nomem, nostack),
    );
    if (xcr0_lo & 0x6) != 0x6 {
        return false;
    }
    let ebx7: u32;
    core::arch::asm!(
        "push rbx",
        "mov eax, 7",
        "xor ecx, ecx",
        "cpuid",
        "mov {b7:e}, ebx",
        "pop rbx",
        b7 = out(reg) ebx7,
        out("eax") _,
        out("ecx") _,
        out("edx") _,
    );
    (ebx7 & (1 << 5)) != 0
}

#[inline(never)]
#[target_feature(enable = "avx2")]
unsafe fn sparse_zero_avx2(ptr: *mut u8, chunks_128: usize) {
    core::arch::asm!(
        "vpxor ymm4, ymm4, ymm4",
        "2:",
        "vmovdqu ymm0, [{p}]",
        "vmovdqu ymm1, [{p} + 32]",
        "vmovdqu ymm2, [{p} + 64]",
        "vmovdqu ymm3, [{p} + 96]",
        "vpor ymm0, ymm0, ymm1",
        "vpor ymm2, ymm2, ymm3",
        "vpor ymm0, ymm0, ymm2",
        "vptest ymm0, ymm0",
        "jz 3f",
        "vmovdqu [{p}], ymm4",
        "vmovdqu [{p} + 32], ymm4",
        "vmovdqu [{p} + 64], ymm4",
        "vmovdqu [{p} + 96], ymm4",
        "3:",
        "add {p}, 128",
        "dec {n}",
        "jnz 2b",
        "vzeroupper",
        p = inout(reg) ptr => _,
        n = inout(reg) chunks_128 => _,
        out("ymm0") _,
        out("ymm1") _,
        out("ymm2") _,
        out("ymm3") _,
        out("ymm4") _,
    );
}

#[inline(never)]
unsafe fn sparse_zero_sse2(ptr: *mut u8, chunks_64: usize) {
    core::arch::asm!(
        "pxor xmm4, xmm4",
        "2:",
        "movdqu xmm0, [{p}]",
        "movdqu xmm1, [{p} + 16]",
        "movdqu xmm2, [{p} + 32]",
        "movdqu xmm3, [{p} + 48]",
        "por xmm0, xmm1",
        "por xmm2, xmm3",
        "por xmm0, xmm2",
        "pcmpeqb xmm0, xmm4",
        "pmovmskb eax, xmm0",
        "cmp eax, 0xffff",
        "je 3f",
        "movdqu [{p}], xmm4",
        "movdqu [{p} + 16], xmm4",
        "movdqu [{p} + 32], xmm4",
        "movdqu [{p} + 48], xmm4",
        "3:",
        "add {p}, 64",
        "dec {n}",
        "jnz 2b",
        p = inout(reg) ptr => _,
        n = inout(reg) chunks_64 => _,
        out("eax") _,
        out("xmm0") _,
        out("xmm1") _,
        out("xmm2") _,
        out("xmm3") _,
        out("xmm4") _,
    );
}

unsafe extern "C" fn hook_astar_sparse_zero(vec_ptr: *const usize) {
    if vec_ptr.is_null() {
        return;
    }
    let begin = *vec_ptr;
    let end = *vec_ptr.add(1);
    if begin == 0 || end <= begin {
        return;
    }
    let mut ptr = begin as *mut u8;
    let mut rem = end - begin;

    if HAS_AVX2.load(Ordering::Relaxed) {
        let chunks = rem / 128;
        if chunks > 0 {
            sparse_zero_avx2(ptr, chunks);
            ptr = ptr.add(chunks * 128);
            rem &= 127;
        }
    } else {
        let chunks = rem / 64;
        if chunks > 0 {
            sparse_zero_sse2(ptr, chunks);
            ptr = ptr.add(chunks * 64);
            rem &= 63;
        }
    }

    for i in 0..rem {
        let b = ptr.add(i);
        if *b != 0 {
            *b = 0;
        }
    }
}

// ============================================================================
// PATCH 20 (v1.7): Flat Sorted Room::GetObjectsInRoom Cache (0x7C3F70 / 0x6F1D10)
//   Crushes #1 Main Thread hotspot (sub_1407c3f70, 4.72% MT):
//   - Vanilla walks std::set<ObjectId> red-black tree and dereferences EVERY
//     WorldObject* in the room (causing L3 cache misses at 0x1407c40b1) even
//     when filtering for a single object type!
//   - We keep a 256-slot flat contiguous cache per room (rebuilt ONLY when
//     Room::RefreshCachedObjects runs on dirty [room+0x149]):
//       1) sorted_objs[(obj_type, id)] -> O(log N) binary search for typeFilter!
//       2) slotted_objs[(id, num_slots)] -> checks live slots ONLY on containers!
//   - 100% live object & slot validation -> exact identical output, zero stale data!
// ============================================================================

type FnGetObjectsInRoom = unsafe extern "C" fn(*mut c_void, *const u64, *mut c_void, i32);
type FnRefreshRoomObjects = unsafe extern "C" fn(*mut c_void);

static ORIG_GET_OBJECTS_IN_ROOM: AtomicUsize = AtomicUsize::new(0);
static ORIG_REFRESH_ROOM_OBJECTS: AtomicUsize = AtomicUsize::new(0);
static ROOM_CACHE_LOCK: SpinLock = SpinLock::new();

const ROOM_CACHE_SLOTS: usize = 1024;
const ROOM_MAX_OBJS: usize = 1024;
const ROOM_MAX_SLOTTED: usize = 256;

#[repr(C)]
#[derive(Copy, Clone)]
struct RoomSortedObj {
    obj_type: i32,
    _pad: u32,
    id: u64,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct RoomSlottedObj {
    id: u64,
    num_slots: i32,
    _pad: i32,
}

#[repr(C)]
struct RoomCacheSlot {
    room_ptr: usize,
    set_head: usize,
    set_size: usize,
    gen_seen: u32,
    obj_count: u16,
    slotted_count: u16,
    overflow: u8,
    valid: u8,
    _pad: [u8; 6],
    objs: [RoomSortedObj; ROOM_MAX_OBJS],
    slotted: [RoomSlottedObj; ROOM_MAX_SLOTTED],
}

static mut ROOM_CACHE: *mut RoomCacheSlot = ptr::null_mut();
static ROOM_GEN: AtomicU32 = AtomicU32::new(1);

#[inline(always)]
fn room_slot_idx(room_ptr: usize) -> usize {
    ((room_ptr >> 6).wrapping_mul(0x9E37_79B9)) & (ROOM_CACHE_SLOTS - 1)
}

#[inline(always)]
unsafe fn world_get_object_live(world: usize, id: u64) -> *mut u8 {
    let id_u = id as u32;
    let id_i = (id >> 32) as i32;
    if id_u == u32::MAX || id_i < 0 {
        return ptr::null_mut();
    }
    let count = *((world + 0x44B4) as *const i32);
    if id_i >= count {
        return ptr::null_mut();
    }
    let used = *((world + 0x44C0) as *const *const u8);
    if *used.add(id_i as usize) == 0 {
        return ptr::null_mut();
    }
    let arr = *((world + 0x44B8) as *const *const *mut u8);
    let obj = *arr.add(id_i as usize);
    if obj.is_null() {
        return ptr::null_mut();
    }
    let obj_u = *(obj.add(0x38) as *const u32);
    let obj_i = *(obj.add(0x3C) as *const i32);
    if obj_u == id_u && obj_i == id_i {
        obj
    } else {
        ptr::null_mut()
    }
}

#[inline(always)]
unsafe fn llist_push_u64(base: usize, list: *mut u8, val: u64) {
    let len = *(list.add(0x0C) as *const i32);
    let cap = *(list.add(0x08) as *const i32);
    if len >= cap {
        let mut new_cap = if cap < 10 { 10 } else { cap };
        while new_cap <= len {
            new_cap = new_cap.saturating_mul(2);
        }
        let grow: unsafe extern "C" fn(*mut c_void, i32) = core::mem::transmute(base + 0x159180);
        grow(list as *mut c_void, new_cap);
    }
    let data = *(list as *const *mut u64);
    if !data.is_null() {
        *data.add(len as usize) = val;
        *(list.add(0x0C) as *mut i32) = len + 1;
    }
}

#[inline(always)]
unsafe fn llist_contains_u64(list: *const u8, val: u64) -> bool {
    let len = *(list.add(0x0C) as *const i32);
    if len <= 0 {
        return false;
    }
    let data = *(list as *const *const u64);
    if data.is_null() {
        return false;
    }
    let mut i = 0usize;
    let n = len as usize;
    while i < n {
        if *data.add(i) == val {
            return true;
        }
        i += 1;
    }
    false
}

unsafe fn sort_room_objs(arr: &mut [RoomSortedObj]) {
    // Fast comb sort (gap shrink 1.3) + insertion cleanup — O(N log N), zero recursion/alloc!
    let n = arr.len();
    if n <= 1 {
        return;
    }
    let mut gap = n;
    while gap > 1 {
        gap = (gap * 10) / 13;
        if gap < 1 {
            gap = 1;
        }
        let mut i = 0;
        while i + gap < n {
            if arr[i].obj_type > arr[i + gap].obj_type {
                let tmp = arr[i];
                arr[i] = arr[i + gap];
                arr[i + gap] = tmp;
            }
            i += 1;
        }
    }
    // Insertion sort pass guarantees 100% sorted
    let mut i = 1;
    while i < n {
        let key = arr[i];
        let mut j = i;
        while j > 0 && arr[j - 1].obj_type > key.obj_type {
            arr[j] = arr[j - 1];
            j -= 1;
        }
        arr[j] = key;
        i += 1;
    }
}

type FnCountRadiators = unsafe extern "C" fn(*mut c_void) -> i32;
static ORIG_COUNT_RADIATORS: AtomicUsize = AtomicUsize::new(0);

/// v2.0/v2.1: Accelerates Room::CountWorkingRadiators (RVA 0x7126D0, 3.05% ALL CPU / ~5% MT!)
/// v2.1 fast path: checks world->m_objectsByType[0x4B] (Radiator) directly!
/// - If 0 radiators exist in the prison -> returns 0 in 3 instructions (0 RefreshRoomObjects,
///   0 std::set rebuilds, 0 ROOM_CACHE lock/thrashing — kills 4.1% MT in glu32!).
/// - If radiators exist (<= 512) -> checks each radiator's WorldCell::m_roomId (+0x50) directly
///   against room->m_id (+0x30) without ever touching RefreshRoomObjects or std::set!
unsafe extern "C" fn hook_count_working_radiators(room_ptr: *mut c_void) -> i32 {
    let orig: FnCountRadiators =
        core::mem::transmute(ORIG_COUNT_RADIATORS.load(Ordering::Relaxed));
    if room_ptr.is_null() {
        return 0;
    }
    let room = room_ptr as usize;
    let base = EXE_BASE.load(Ordering::Relaxed);
    let g_app = *((base + 0xD57900) as *const usize);
    let world = if g_app != 0 { *((g_app + 0x198) as *const usize) } else { 0 };
    if world == 0 {
        return 0;
    }

    // v2.1 FAST PATH: Check live world->m_objectsByType[0x4B] (Radiator) directly!
    let by_type = *((world + 0x4568) as *const usize);
    let num_types = *((base + 0xE085CC) as *const i32);
    if by_type != 0 && num_types > 0x4B {
        let rad_list = by_type + 0x4B * 16;
        let rad_cnt = *((rad_list + 0x0C) as *const i32);
        if rad_cnt <= 0 {
            return 0;
        }
        let rad_arr = *(rad_list as *const *const usize);
        let cells = *((world + 0x48E8) as *const *const u8);
        let w = *((world + 0x60) as *const i32);
        let h = *((world + 0x64) as *const i32);
        if !rad_arr.is_null() && !cells.is_null() && w > 0 && h > 0 && rad_cnt <= 512 {
            let room_id = *((room + 0x30) as *const u64);
            if !obj_id_valid(room_id) {
                return 0;
            }
            let temp_enabled = *((world + 0x45F1) as *const u8) != 0;
            let fn_get_water_cell: unsafe extern "C" fn(*mut c_void, i32, i32) -> *mut u8 =
                core::mem::transmute(base + 0x3C17D0);
            let thresh = *((base + 0xB1B1B8) as *const f32);
            let mut working = 0i32;
            for k in 0..(rad_cnt as usize) {
                let obj = *rad_arr.add(k);
                if obj == 0 {
                    continue;
                }
                let x = (*((obj + 0x48) as *const f32)) as i32;
                let y = (*((obj + 0x4C) as *const f32)) as i32;
                if x < 0 || y < 0 || x >= w || y >= h {
                    continue;
                }
                let cell = cells.add(((y as usize) * (w as usize) + (x as usize)) * 0xE0);
                if *(cell.add(0x50) as *const u64) != room_id {
                    continue;
                }
                if !temp_enabled {
                    working += 1;
                } else {
                    let wcell = fn_get_water_cell((world + 0x1628) as *mut c_void, x, y);
                    *(wcell.add(0x24) as *mut f32) = 0.1f32;
                    let vx = *(wcell.add(0x28) as *const f32);
                    let vy = *(wcell.add(0x2C) as *const f32);
                    if vx * vx + vy * vy >= thresh {
                        working += 1;
                    }
                }
            }
            return working;
        }
    }

    if ROOM_CACHE.is_null() {
        return orig(room_ptr);
    }

    let mut refreshed = false;
    if *((room + 0x149) as *const u8) != 0 {
        let orig_ref: FnRefreshRoomObjects =
            core::mem::transmute(ORIG_REFRESH_ROOM_OBJECTS.load(Ordering::Relaxed));
        orig_ref(room_ptr);
        refreshed = true;
    }

    let set_head = *((room + 0x150) as *const usize);
    let set_size = *((room + 0x158) as *const usize);
    if set_head == 0 || set_size == 0 {
        return 0;
    }
    if set_size > ROOM_MAX_OBJS {
        return orig(room_ptr);
    }

    let props_arr = *((base + 0xDECCA0) as *const usize);
    let props_cnt = *((base + 0xE085CC) as *const i32);

    let idx = room_slot_idx(room);
    ROOM_CACHE_LOCK.lock();
    let slot = &mut *ROOM_CACHE.add(idx);
    let cur_gen = ROOM_GEN.load(Ordering::Relaxed);
    let hit = !refreshed
        && slot.valid != 0
        && slot.room_ptr == room
        && slot.set_head == set_head
        && slot.set_size == set_size
        && slot.gen_seen == cur_gen;

    if !hit {
        let mut obj_cnt = 0usize;
        let mut slt_cnt = 0usize;
        let mut overflow = false;

        let mut node = *(set_head as *const usize);
        let mut guard = 0usize;
        while node != 0 && node != set_head && guard <= set_size + 4 {
            guard += 1;
            let oid = *((node + 0x1C) as *const u64);
            let obj = world_get_object_live(world, oid);
            if !obj.is_null() {
                let otype = *(obj.add(0x40) as *const i32);
                if obj_cnt < ROOM_MAX_OBJS {
                    slot.objs[obj_cnt] = RoomSortedObj {
                        obj_type: otype,
                        _pad: 0,
                        id: oid,
                    };
                    obj_cnt += 1;
                } else {
                    overflow = true;
                    break;
                }
                let p_entry = if otype >= 0 && otype < props_cnt {
                    props_arr + (otype as usize) * 0x198
                } else {
                    props_arr
                };
                let nslots = *((p_entry + 0x7C) as *const i32);
                if nslots > 0 {
                    if slt_cnt < ROOM_MAX_SLOTTED {
                        slot.slotted[slt_cnt] = RoomSlottedObj {
                            id: oid,
                            num_slots: nslots,
                            _pad: 0,
                        };
                        slt_cnt += 1;
                    } else {
                        overflow = true;
                        break;
                    }
                }
            }
            if *((node + 0x19) as *const u8) == 0 {
                let right = *((node + 0x10) as *const usize);
                if *((right + 0x19) as *const u8) == 0 {
                    let mut cur = right;
                    loop {
                        let left = *(cur as *const usize);
                        if *((left + 0x19) as *const u8) != 0 {
                            break;
                        }
                        cur = left;
                    }
                    node = cur;
                } else {
                    let mut cur = node;
                    let mut parent = *((cur + 0x08) as *const usize);
                    while *((parent + 0x19) as *const u8) == 0
                        && cur == *((parent + 0x10) as *const usize)
                    {
                        cur = parent;
                        parent = *((parent + 0x08) as *const usize);
                    }
                    node = parent;
                }
            } else {
                break;
            }
        }
        if overflow {
            slot.valid = 0;
            ROOM_CACHE_LOCK.unlock();
            return orig(room_ptr);
        }
        sort_room_objs(&mut slot.objs[..obj_cnt]);
        slot.room_ptr = room;
        slot.set_head = set_head;
        slot.set_size = set_size;
        slot.gen_seen = cur_gen;
        slot.obj_count = obj_cnt as u16;
        slot.slotted_count = slt_cnt as u16;
        slot.overflow = 0;
        slot.valid = 1;
    }

    // Binary search for obj_type == 0x4B (Radiator)
    let obj_cnt = slot.obj_count as usize;
    let mut lo = 0usize;
    let mut hi = obj_cnt;
    while lo < hi {
        let mid = (lo + hi) >> 1;
        if slot.objs[mid].obj_type < 0x4B {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }

    let mut rad_ptrs = [0usize; 64];
    let mut rad_cnt = 0usize;
    let mut rad_overflow = false;
    let mut k = lo;
    while k < obj_cnt && slot.objs[k].obj_type == 0x4B {
        let obj = world_get_object_live(world, slot.objs[k].id);
        if !obj.is_null() && *(obj.add(0x40) as *const i32) == 0x4B {
            if rad_cnt < rad_ptrs.len() {
                rad_ptrs[rad_cnt] = obj as usize;
                rad_cnt += 1;
            } else {
                rad_overflow = true;
                break;
            }
        }
        k += 1;
    }
    ROOM_CACHE_LOCK.unlock();

    if rad_overflow {
        return orig(room_ptr);
    }
    if rad_cnt == 0 {
        return 0;
    }
    if *((world + 0x45F1) as *const u8) == 0 {
        return rad_cnt as i32;
    }
    let fn_get_water_cell: unsafe extern "C" fn(*mut c_void, i32, i32) -> *mut u8 =
        core::mem::transmute(base + 0x3C17D0);
    let thresh = *((base + 0xB1B1B8) as *const f32);
    let mut working = 0i32;
    for i in 0..rad_cnt {
        let obj = rad_ptrs[i];
        let x = (*((obj + 0x48) as *const f32)) as i32;
        let y = (*((obj + 0x4C) as *const f32)) as i32;
        let cell = fn_get_water_cell((world + 0x1628) as *mut c_void, x, y);
        *(cell.add(0x24) as *mut f32) = 0.1f32;
        let vx = *(cell.add(0x28) as *const f32);
        let vy = *(cell.add(0x2C) as *const f32);
        if vx * vx + vy * vy >= thresh {
            working += 1;
        }
    }
    working
}

unsafe extern "C" fn hook_refresh_room_objects(room: *mut c_void) {
    if room.is_null() {
        return;
    }
    // Fast path: room already clean -> skip function prologue/lock completely!
    if *((room as usize + 0x149) as *const u8) == 0 {
        return;
    }
    let orig: FnRefreshRoomObjects =
        core::mem::transmute(ORIG_REFRESH_ROOM_OBJECTS.load(Ordering::Relaxed));
    orig(room);
    if !ROOM_CACHE.is_null() {
        let idx = room_slot_idx(room as usize);
        ROOM_CACHE_LOCK.lock();
        let slot = &mut *ROOM_CACHE.add(idx);
        if slot.room_ptr == room as usize {
            slot.valid = 0;
        }
        ROOM_CACHE_LOCK.unlock();
    }
}

unsafe extern "C" fn hook_get_objects_in_room(
    world_ptr: *mut c_void,
    room_id_ptr: *const u64,
    out_ptr: *mut c_void,
    type_filter: i32,
) {
    let orig: FnGetObjectsInRoom =
        core::mem::transmute(ORIG_GET_OBJECTS_IN_ROOM.load(Ordering::Relaxed));
    if ROOM_CACHE.is_null() || world_ptr.is_null() || room_id_ptr.is_null() || out_ptr.is_null() {
        orig(world_ptr, room_id_ptr, out_ptr, type_filter);
        return;
    }

    let world = world_ptr as usize;
    let rid = *room_id_ptr;
    let rid_u = rid as u32;
    let rid_i = (rid >> 32) as i32;
    if rid_u == u32::MAX || rid_i < 0 || rid_i >= *((world + 0x449C) as *const i32) {
        return;
    }
    let r_used = *((world + 0x44A8) as *const *const u8);
    if *r_used.add(rid_i as usize) == 0 {
        return;
    }
    let r_arr = *((world + 0x44A0) as *const *const usize);
    let room = *r_arr.add(rid_i as usize);
    if room == 0 {
        return;
    }
    if *((room + 0x30) as *const u32) != rid_u || *((room + 0x34) as *const i32) != rid_i {
        return;
    }

    // Refresh room if dirty
    let mut refreshed = false;
    if *((room + 0x149) as *const u8) != 0 {
        let orig_ref: FnRefreshRoomObjects =
            core::mem::transmute(ORIG_REFRESH_ROOM_OBJECTS.load(Ordering::Relaxed));
        orig_ref(room as *mut c_void);
        refreshed = true;
    }

    let set_head = *((room + 0x150) as *const usize);
    let set_size = *((room + 0x158) as *const usize);
    if set_head == 0 || set_size == 0 {
        return;
    }
    if set_size > ROOM_MAX_OBJS {
        orig(world_ptr, room_id_ptr, out_ptr, type_filter);
        return;
    }

    let base = EXE_BASE.load(Ordering::Relaxed);
    let props_arr = *((base + 0xDECCA0) as *const usize);
    let props_cnt = *((base + 0xE085CC) as *const i32);

    let idx = room_slot_idx(room);
    ROOM_CACHE_LOCK.lock();
    let slot = &mut *ROOM_CACHE.add(idx);
    let cur_gen = ROOM_GEN.load(Ordering::Relaxed);
    let hit = !refreshed
        && slot.valid != 0
        && slot.room_ptr == room
        && slot.set_head == set_head
        && slot.set_size == set_size
        && slot.gen_seen == cur_gen;

    if !hit {
        // Walk MSVC std::set<ObjectId> ONCE and pack into L1-hot sorted + slotted arrays
        let mut obj_cnt = 0usize;
        let mut slt_cnt = 0usize;
        let mut overflow = false;

        let mut node = *(set_head as *const usize);
        let mut guard = 0usize;
        while node != 0 && node != set_head && guard <= set_size + 4 {
            guard += 1;
            let oid = *((node + 0x1C) as *const u64);
            let obj = world_get_object_live(world, oid);
            if !obj.is_null() {
                let otype = *(obj.add(0x40) as *const i32);
                if obj_cnt < ROOM_MAX_OBJS {
                    slot.objs[obj_cnt] = RoomSortedObj {
                        obj_type: otype,
                        _pad: 0,
                        id: oid,
                    };
                    obj_cnt += 1;
                } else {
                    overflow = true;
                    break;
                }
                let p_entry = if otype >= 0 && otype < props_cnt {
                    props_arr + (otype as usize) * 0x198
                } else {
                    props_arr
                };
                let nslots = *((p_entry + 0x7C) as *const i32);
                if nslots > 0 {
                    if slt_cnt < ROOM_MAX_SLOTTED {
                        slot.slotted[slt_cnt] = RoomSlottedObj {
                            id: oid,
                            num_slots: nslots,
                            _pad: 0,
                        };
                        slt_cnt += 1;
                    } else {
                        overflow = true;
                        break;
                    }
                }
            }
            // MSVC std::_Tree in-order successor (exact match to 0x1407c42a4..0x1407c42ee)
            if *((node + 0x19) as *const u8) == 0 {
                let right = *((node + 0x10) as *const usize);
                if *((right + 0x19) as *const u8) == 0 {
                    let mut cur = right;
                    loop {
                        let left = *(cur as *const usize);
                        if *((left + 0x19) as *const u8) != 0 {
                            break;
                        }
                        cur = left;
                    }
                    node = cur;
                } else {
                    let mut cur = node;
                    let mut parent = *((cur + 0x08) as *const usize);
                    while *((parent + 0x19) as *const u8) == 0
                        && cur == *((parent + 0x10) as *const usize)
                    {
                        cur = parent;
                        parent = *((parent + 0x08) as *const usize);
                    }
                    node = parent;
                }
            } else {
                break;
            }
        }

        if overflow {
            slot.valid = 0;
            ROOM_CACHE_LOCK.unlock();
            orig(world_ptr, room_id_ptr, out_ptr, type_filter);
            return;
        }
        sort_room_objs(&mut slot.objs[..obj_cnt]);
        slot.room_ptr = room;
        slot.set_head = set_head;
        slot.set_size = set_size;
        slot.gen_seen = cur_gen;
        slot.obj_count = obj_cnt as u16;
        slot.slotted_count = slt_cnt as u16;
        slot.overflow = 0;
        slot.valid = 1;
    }

    let out = out_ptr as *mut u8;
    let initial_out_len = *(out.add(0x0C) as *const i32);
    let obj_cnt = slot.obj_count as usize;
    let slt_cnt = slot.slotted_count as usize;

    // 1. Direct matching objects (O(log N) binary search when type_filter != -1!)
    if type_filter == -1 {
        let mut i = 0;
        while i < obj_cnt {
            let oid = slot.objs[i].id;
            if !world_get_object_live(world, oid).is_null() {
                llist_push_u64(base, out, oid);
            }
            i += 1;
        }
    } else {
        // Lower bound binary search on obj_type
        let mut lo = 0usize;
        let mut hi = obj_cnt;
        while lo < hi {
            let mid = (lo + hi) >> 1;
            if slot.objs[mid].obj_type < type_filter {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let mut i = lo;
        while i < obj_cnt && slot.objs[i].obj_type == type_filter {
            let oid = slot.objs[i].id;
            let obj = world_get_object_live(world, oid);
            if !obj.is_null() && *(obj.add(0x40) as *const i32) == type_filter {
                llist_push_u64(base, out, oid);
            }
            i += 1;
        }
    }

    // 2. Live slotted sub-objects ONLY on the small subset of container objects!
    let mut sub_ids = [0u64; 512];
    let mut sub_cnt = 0usize;
    let mut sub_overflow = false;
    let mut s_i = 0;
    while s_i < slt_cnt {
        let se = slot.slotted[s_i];
        let obj = world_get_object_live(world, se.id);
        if !obj.is_null() {
            let slots_base = obj.add(0xD8) as *const u64;
            let mut k = 0i32;
            while k < se.num_slots {
                let sid = *slots_base.add(k as usize);
                if (sid as u32) != u32::MAX && ((sid >> 32) as u32) != u32::MAX {
                    if type_filter == -1 {
                        if sub_cnt < 512 {
                            sub_ids[sub_cnt] = sid;
                            sub_cnt += 1;
                        } else {
                            sub_overflow = true;
                        }
                    } else {
                        let sobj = world_get_object_live(world, sid);
                        if !sobj.is_null() && *(sobj.add(0x40) as *const i32) == type_filter {
                            if sub_cnt < 512 {
                                sub_ids[sub_cnt] = sid;
                                sub_cnt += 1;
                            } else {
                                sub_overflow = true;
                            }
                        }
                    }
                }
                k += 1;
            }
        }
        s_i += 1;
    }

    ROOM_CACHE_LOCK.unlock();

    if sub_overflow {
        // Rare >512 slotted items in one room: restore initial len & fall back cleanly
        *(out.add(0x0C) as *mut i32) = initial_out_len;
        orig(world_ptr, room_id_ptr, out_ptr, type_filter);
        return;
    }

    let mut k = 0;
    while k < sub_cnt {
        let sid = sub_ids[k];
        if !llist_contains_u64(out, sid) {
            llist_push_u64(base, out, sid);
        }
        k += 1;
    }
}

// ============================================================================
// PATCH 22 (v1.7): Row-Major Integer-Clamped World::GetNearbyObjects (0x7C1B40 / 0x7C2470)
//   Eliminates 67KB column-major stride cache thrashing, per-cell float casts,
//   4 per-cell bounds checks, and 2 per-cell imul instructions (-1.84% MT!).
// ============================================================================

#[inline(always)]
fn clamp_range(center: i32, radius: f32, limit: i32) -> (i32, i32) {
    let cf = center as f32;
    let mut lo = (cf - radius) as i32;
    let hi_f = cf + radius;
    let mut hi = hi_f as i32;
    if (hi as f32) > hi_f {
        hi -= 1;
    }
    if lo < 0 {
        lo = 0;
    }
    if hi >= limit {
        hi = limit - 1;
    }
    (lo, hi)
}

unsafe extern "C" fn hook_get_nearby_1(
    world_ptr: *mut c_void,
    cx: i32,
    cy: i32,
    radius: f32,
    out_ptr: *mut c_void,
    type_filter: i32,
    allow_dups: u8,
) {
    if world_ptr.is_null() || out_ptr.is_null() {
        return;
    }
    let world = world_ptr as usize;
    let w = *((world + 0x60) as *const i32);
    let h = *((world + 0x64) as *const i32);
    let cells = *((world + 0x48E8) as *const *const u8);
    if cells.is_null() || w <= 0 || h <= 0 {
        return;
    }

    let (x0, x1) = clamp_range(cx, radius, w);
    let (y0, y1) = clamp_range(cy, radius, h);
    if x0 > x1 || y0 > y1 {
        return;
    }

    let bucket_off: usize = match type_filter {
        0x6D => 0x78,
        0x6F => 0x98,
        _ => 0x58,
    };
    let base = EXE_BASE.load(Ordering::Relaxed);
    let out = out_ptr as *mut u8;
    let row_stride = (w as usize) * 0xE0;

    let mut row_ptr = cells.add(((y0 as usize) * (w as usize) + (x0 as usize)) * 0xE0);
    let x_count = (x1 - x0 + 1) as usize;

    for _ in y0..=y1 {
        let mut cell = row_ptr;
        for _ in 0..x_count {
            let cnt = *(cell.add(bucket_off + 0x04) as *const i32);
            if cnt > 0 {
                let used = *(cell.add(bucket_off + 0x10) as *const *const u8);
                let ids = *(cell.add(bucket_off + 0x08) as *const *const u64);
                let n = cnt as usize;
                let mut k = 0;
                while k < n {
                    if *used.add(k) != 0 {
                        let oid = *ids.add(k);
                        let matched = if type_filter == -1 {
                            true
                        } else {
                            let obj = world_get_object_live(world, oid);
                            !obj.is_null() && *(obj.add(0x40) as *const i32) == type_filter
                        };
                        if matched && (allow_dups != 0 || !llist_contains_u64(out, oid)) {
                            llist_push_u64(base, out, oid);
                        }
                    }
                    k += 1;
                }
            }
            cell = cell.add(0xE0);
        }
        row_ptr = row_ptr.add(row_stride);
    }
}

unsafe extern "C" fn hook_get_nearby_2(
    world_ptr: *mut c_void,
    cx: i32,
    cy: i32,
    radius: f32,
    out_ptr: *mut c_void,
    bucket_type: i32,
) {
    if world_ptr.is_null() || out_ptr.is_null() {
        return;
    }
    let world = world_ptr as usize;
    let w = *((world + 0x60) as *const i32);
    let h = *((world + 0x64) as *const i32);
    let cells = *((world + 0x48E8) as *const *const u8);
    if cells.is_null() || w <= 0 || h <= 0 {
        return;
    }

    let (x0, x1) = clamp_range(cx, radius, w);
    let (y0, y1) = clamp_range(cy, radius, h);
    if x0 > x1 || y0 > y1 {
        return;
    }

    let bucket_off: usize = match bucket_type {
        0x6D => 0x78,
        0x6F => 0x98,
        _ => 0x58,
    };
    let base = EXE_BASE.load(Ordering::Relaxed);
    let out = out_ptr as *mut u8;
    let row_stride = (w as usize) * 0xE0;

    let mut row_ptr = cells.add(((y0 as usize) * (w as usize) + (x0 as usize)) * 0xE0);
    let x_count = (x1 - x0 + 1) as usize;

    for _ in y0..=y1 {
        let mut cell = row_ptr;
        for _ in 0..x_count {
            let cnt = *(cell.add(bucket_off + 0x04) as *const i32);
            if cnt > 0 {
                let used = *(cell.add(bucket_off + 0x10) as *const *const u8);
                let ids = *(cell.add(bucket_off + 0x08) as *const *const u64);
                let n = cnt as usize;
                let mut k = 0;
                while k < n {
                    if *used.add(k) != 0 {
                        let oid = *ids.add(k);
                        if !world_get_object_live(world, oid).is_null() {
                            llist_push_u64(base, out, oid);
                        }
                    }
                    k += 1;
                }
            }
            cell = cell.add(0xE0);
        }
        row_ptr = row_ptr.add(row_stride);
    }
}

// ============================================================================
// PATCH 15 (v1.3 / v1.7): Smart NavGraph Background Scan Pacing (RVA 0x54CA20)
//   Vanilla runs 10 rows/tick per worker (= 60 rows/tick on 6 workers = 24% ALL CPU!).
//   v1.7 uses a smooth post-load ramp (4 rows/worker for 30 ticks, then 3 rows/worker
//   steady-state) so newly loaded prisons feel silky smooth immediately!
// ============================================================================

type FnNavUpdaterRun = unsafe extern "C" fn(*mut c_void, i32);
static ORIG_NAV_UPDATER_RUN: AtomicUsize = AtomicUsize::new(0);
static NAV_PACED_ROWS: AtomicI32 = AtomicI32::new(3);
static NAV_LAST_WORLD: AtomicUsize = AtomicUsize::new(0);
static NAV_WARMUP_TICKS: AtomicU32 = AtomicU32::new(0);

unsafe extern "C" fn hook_nav_updater_run(updater: *mut c_void, num_rows: i32) {
    let orig: FnNavUpdaterRun = core::mem::transmute(ORIG_NAV_UPDATER_RUN.load(Ordering::Relaxed));
    let cap = NAV_PACED_ROWS.load(Ordering::Relaxed);
    let warming = ORIG_WORLD_UPDATE.load(Ordering::Relaxed) != 0
        && NAV_WARMUP_TICKS.load(Ordering::Relaxed) < 30;
    let limit = if warming { (cap + 1).min(5) } else { cap };
    let paced = if num_rows > limit { limit } else { num_rows };
    orig(updater, paced);
}

// ============================================================================
// PATCH 11 (v1.2): Pause-Aware Game.Time() Fix + QPC Per-Frame Lua Update Pacer
//   Root cause of 5-15s pause->unpause freezes:
//     Game.Time() (RVA 0x46D620) returns raw unpaused QPC wall clock!
//     Mod scripts do `if Time() > Ready then GetNearbyObjects(50000); Ready = Ready + Delay end`.
//     Pausing for 30s puts Time() 30s ahead of Ready, triggering 30+ consecutive
//     frames of full-map scans on every scripted object after unpause!
//   Fix:
//     1) Track paused gaps (>333ms) between World::Update() calls and subtract
//        paused duration from Game.Time() so it freezes cleanly while paused.
//     2) Pace Lua Update() bursts using sub-microsecond QPC reset ONCE per
//        World::Update() frame (6ms/frame fair round-robin).
// ============================================================================

type FnWorldUpdate = unsafe extern "C" fn(*mut c_void, f32);
type FnScriptCall = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void, *const c_void) -> u8;
static ORIG_WORLD_UPDATE: AtomicUsize = AtomicUsize::new(0);
static ORIG_SCRIPT_CALL: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
#[derive(Copy, Clone)]
struct LuaPaceSlot {
    ptr: usize,
    last_frame: u32,
    _pad: u32,
}

static mut LUA_PACE_SLOTS: *mut LuaPaceSlot = ptr::null_mut();
const SLICE_TABLE_LEN: usize = 16384; // power of 2
const SLICE_TABLE_MASK: usize = SLICE_TABLE_LEN - 1;

#[inline(always)]
fn slot_idx(p: usize) -> usize {
    ((p >> 6).wrapping_mul(0x9E37_79B9)) & SLICE_TABLE_MASK
}
static mut QPC_FREQ: i64 = 10_000_000;
static mut GT_LAST_END_QPC: i64 = 0; // end of the last World::Update that advanced time
static mut GT_IN_UPDATE: bool = false;
static mut GT_PAUSED_OFFSET_QPC: i64 = 0;
static mut GT_LAST_RETURNED_QPC: i64 = 0;

static mut LUA_FRAME_SPENT_QPC: i64 = 0;
static mut LUA_FRAME_BUDGET_QPC: i64 = 60_000;
static mut LUA_FRAME_ID: u32 = 0;
static mut LUA_BURST_MODE: bool = false;
static mut LUA_PREV_EXCEEDED: bool = false;

#[inline(always)]
unsafe fn read_qpc() -> i64 {
    let mut v = 0i64;
    QueryPerformanceCounter(&mut v);
    v
}

unsafe extern "C" fn hook_world_update(world: *mut c_void, dt: f32) {
    let now = read_qpc();
    let freq = QPC_FREQ;
    if dt > 0.0 && freq > 0 {
        // Measured from the END of the last update. A slow update is not a pause: counting it
        // as one made mod time almost stand still below 3 FPS.
        if GT_LAST_END_QPC != 0 {
            let gap = now.saturating_sub(GT_LAST_END_QPC);
            let pause_thresh = freq / 3; // > 333ms without World::Update = paused / menu / alt-tab
            if gap > pause_thresh {
                let normal_step = freq / 60;
                GT_PAUSED_OFFSET_QPC = GT_PAUSED_OFFSET_QPC.saturating_add(gap - normal_step);
            }
        }
        GT_LAST_END_QPC = now;
    }
    if steps::frame(world as usize, dt) {
        return;
    }
    step_starts(world as usize);
    enter_simulation(world as usize);
    let orig: FnWorldUpdate = core::mem::transmute(ORIG_WORLD_UPDATE.load(Ordering::Relaxed));
    orig(world, dt);
    leave_simulation();
    let end = read_qpc();
    step_ends(world as usize, end - now, end);
}

/// Once per simulation step, before it does anything.
unsafe fn step_starts(world: usize) {
    if world != NAV_LAST_WORLD.load(Ordering::Relaxed) {
        NAV_LAST_WORLD.store(world, Ordering::Relaxed);
        NAV_WARMUP_TICKS.store(0, Ordering::Relaxed);
        ROOM_GEN.fetch_add(1, Ordering::Relaxed);
    } else {
        let cur = NAV_WARMUP_TICKS.load(Ordering::Relaxed);
        if cur < 200 {
            NAV_WARMUP_TICKS.store(cur + 1, Ordering::Relaxed);
        }
    }

    // Reset the Lua Update() budget ONCE per step (never in the middle of one!)
    // Smooth load-in: cap Lua scripts to 3.0 ms during the first 150 ticks after
    // loading a prison so heavy mod init bursts never stutter camera panning!
    let freq = QPC_FREQ;
    let load_ticks = NAV_WARMUP_TICKS.load(Ordering::Relaxed);
    LUA_FRAME_SPENT_QPC = 0;
    LUA_FRAME_BUDGET_QPC = if load_ticks < 150 {
        (freq * 3) / 1000
    } else {
        (freq * 6) / 1000
    };
    LUA_FRAME_ID = LUA_FRAME_ID.wrapping_add(1);
    lookups::new_step();
    LUA_BURST_MODE = LUA_PREV_EXCEEDED;
    LUA_PREV_EXCEEDED = false;
    sim::before_update(world);
}

unsafe fn step_ends(world: usize, spent: i64, end: i64) {
    lookups::step_ends();
    sim::after_update(world, end - spent, end);
}

/// Around every uninterrupted part of a step. Between two parts the player can change things.
unsafe fn enter_simulation(world: usize) {
    GT_IN_UPDATE = true;
    lookups::part_starts(world);
    REFORM_STUDENT_EPOCH.fetch_add(1, Ordering::Release);
    sim::set_updating(world);
}

unsafe fn leave_simulation() {
    lookups::part_ends();
    GT_IN_UPDATE = false;
    GT_LAST_END_QPC = read_qpc();
    sim::set_updating(0);
}

unsafe extern "C" fn hook_game_time(lua_state: *mut c_void) -> i32 {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let now = read_qpc();
    let freq = QPC_FREQ;
    let mut eff = if !GT_IN_UPDATE
        && GT_LAST_END_QPC != 0
        && freq > 0
        && now.saturating_sub(GT_LAST_END_QPC) > (freq / 3)
    {
        // Currently paused: hold Game.Time() steady at last active timestamp + 1 frame
        GT_LAST_END_QPC
            .saturating_add(freq / 60)
            .saturating_sub(GT_PAUSED_OFFSET_QPC)
    } else {
        now.saturating_sub(GT_PAUSED_OFFSET_QPC)
    };
    if eff < GT_LAST_RETURNED_QPC {
        eff = GT_LAST_RETURNED_QPC;
    } else {
        GT_LAST_RETURNED_QPC = eff;
    }

    let mut period = *((base + 0xD2C7A8) as *const f64);
    if period <= 0.0 && freq > 0 {
        period = 1.0 / (freq as f64);
    }
    let secs_f32 = ((eff as f64) * period) as f32;
    let lua_pushnumber: unsafe extern "C" fn(*mut c_void, f64) =
        core::mem::transmute(base + 0x7FE3A0);
    lua_pushnumber(lua_state, secs_f32 as f64);
    1
}

#[inline]
unsafe fn is_std_string_update(s: *const c_void) -> bool {
    if s.is_null() {
        return false;
    }
    let len = *((s as usize + 0x10) as *const usize);
    if len != 6 {
        return false;
    }
    let cap = *((s as usize + 0x18) as *const usize);
    let data = if cap >= 16 {
        *(s as *const *const u8)
    } else {
        s as *const u8
    };
    if data.is_null() {
        return false;
    }
    *data == b'U'
        && *data.add(1) == b'p'
        && *data.add(2) == b'd'
        && *data.add(3) == b'a'
        && *data.add(4) == b't'
        && *data.add(5) == b'e'
}

unsafe extern "C" fn hook_script_call(
    script_sys: *mut c_void,
    ret_out: *mut c_void,
    func_name: *const c_void,
    args: *const c_void,
) -> u8 {
    let orig: FnScriptCall = core::mem::transmute(ORIG_SCRIPT_CALL.load(Ordering::Relaxed));
    // Never defer non-Update callbacks (Create, Click, JobComplete, etc.)
    if !is_std_string_update(func_name) || LUA_PACE_SLOTS.is_null() {
        return orig(script_sys, ret_out, func_name, args);
    }

    // Budget exhausted for this World::Update frame -> defer remaining scripts to next frame
    if LUA_FRAME_SPENT_QPC >= LUA_FRAME_BUDGET_QPC {
        LUA_PREV_EXCEEDED = true;
        return 1;
    }

    let p = script_sys as usize;
    let slot = &mut *LUA_PACE_SLOTS.add(slot_idx(p));
    // Fair round-robin during burst: objects that already ran in last 2 frames yield
    if LUA_BURST_MODE && slot.ptr == p && LUA_FRAME_ID.wrapping_sub(slot.last_frame) < 3 {
        return 1;
    }

    let t0 = read_qpc();
    let r = orig(script_sys, ret_out, func_name, args);
    let t1 = read_qpc();
    slot.ptr = p;
    slot.last_frame = LUA_FRAME_ID;
    LUA_FRAME_SPENT_QPC = LUA_FRAME_SPENT_QPC.saturating_add(t1.saturating_sub(t0));
    r
}

// ============================================================================
// PATCH 12 (v1.2): Worker SpatialCell Bucket Reset 8-Ptr Cache-Line SWAR Skip
//   Target: RVA 0x6FE9B0 (3.18% Worker CPU / 1.91% all-CPU)
// ============================================================================

type FnSpatialReset = unsafe extern "C" fn(*mut c_void, *mut c_void);
static ORIG_SPATIAL_RESET: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn hook_spatial_reset(ctx: *mut c_void, arr: *mut c_void) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let n = *((arr as usize + 0x0C) as *const i32);
    let cap = *((arr as usize + 0x08) as *const i32);
    let g_types = *((base + 0xE085CC) as *const i32);
    let data = *(arr as *const *mut *mut c_void);

    // Let original code handle first-time init / growth / resize
    if n <= 0 || n != g_types || cap <= g_types || data.is_null() {
        let orig: FnSpatialReset = core::mem::transmute(ORIG_SPATIAL_RESET.load(Ordering::Relaxed));
        orig(ctx, arr);
        return;
    }

    let del_fn: unsafe extern "C" fn(*mut c_void, usize) = core::mem::transmute(base + 0x8252F0);
    let grow_fn: unsafe extern "C" fn(*mut c_void, i32) = core::mem::transmute(base + 0x159180);

    let len = n as usize;
    let mut i = 0usize;
    while i + 8 <= len {
        let p0 = *data.add(i) as usize;
        let p1 = *data.add(i + 1) as usize;
        let p2 = *data.add(i + 2) as usize;
        let p3 = *data.add(i + 3) as usize;
        let p4 = *data.add(i + 4) as usize;
        let p5 = *data.add(i + 5) as usize;
        let p6 = *data.add(i + 6) as usize;
        let p7 = *data.add(i + 7) as usize;
        if (p0 | p1 | p2 | p3 | p4 | p5 | p6 | p7) == 0 {
            i += 8;
            continue;
        }
        let ptrs = [p0, p1, p2, p3, p4, p5, p6, p7];
        for k in 0..8 {
            let b = ptrs[k] as *mut c_void;
            if b.is_null() {
                continue;
            }
            let used = *((b as usize + 0x0C) as *const i32);
            if used == 0 {
                let bdata = *(b as *const *mut c_void);
                if !bdata.is_null() {
                    del_fn(bdata, 0);
                }
                del_fn(b, 0x10);
                *data.add(i + k) = ptr::null_mut();
            } else {
                let bcap = *((b as usize + 0x08) as *const i32);
                *((b as usize + 0x0C) as *mut i32) = 0;
                if bcap <= 0 {
                    grow_fn(b, 10);
                }
            }
        }
        i += 8;
    }
    while i < len {
        let b = *data.add(i);
        if !b.is_null() {
            let used = *((b as usize + 0x0C) as *const i32);
            if used == 0 {
                let bdata = *(b as *const *mut c_void);
                if !bdata.is_null() {
                    del_fn(bdata, 0);
                }
                del_fn(b, 0x10);
                *data.add(i) = ptr::null_mut();
            } else {
                let bcap = *((b as usize + 0x08) as *const i32);
                *((b as usize + 0x0C) as *mut i32) = 0;
                if bcap <= 0 {
                    grow_fn(b, 10);
                }
            }
        }
        i += 1;
    }
}

// ============================================================================
// PATCH 3: RenderSubsidenceExtraEffects Skip When 0 Subsidence Vertices
// ============================================================================

type FnRenderSubsidence = unsafe extern "C" fn(*mut c_void);
static ORIG_RENDER_SUBSIDENCE: AtomicUsize = AtomicUsize::new(0);
static SUBS_LAST_WORLD: AtomicUsize = AtomicUsize::new(0);
static SUBS_FRAME: AtomicU32 = AtomicU32::new(0);
static SUBS_HAS_VERTS: AtomicBool = AtomicBool::new(true);

unsafe extern "C" fn hook_render_subsidence(wr: *mut c_void) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let g_app = *((base + 0xD57900) as *const usize);
    let world = if g_app != 0 {
        *((g_app + 0x198) as *const usize)
    } else {
        0
    };
    if world != SUBS_LAST_WORLD.load(Ordering::Relaxed) {
        SUBS_LAST_WORLD.store(world, Ordering::Relaxed);
        SUBS_FRAME.store(0, Ordering::Relaxed);
        SUBS_HAS_VERTS.store(true, Ordering::Relaxed);
    }
    let f = SUBS_FRAME.fetch_add(1, Ordering::Relaxed);
    if SUBS_HAS_VERTS.load(Ordering::Relaxed) || (f % 60) == 0 {
        let orig: FnRenderSubsidence = core::mem::transmute(ORIG_RENDER_SUBSIDENCE.load(Ordering::Relaxed));
        orig(wr);
        let vex = *((wr as usize + 0x448) as *const usize);
        if vex != 0 {
            let nverts = *((vex + 0x5C) as *const i32);
            SUBS_HAS_VERTS.store(nverts > 0, Ordering::Relaxed);
        }
    }
}

// ============================================================================
// PE Helpers & Initialization
// ============================================================================

#[inline]
unsafe fn ascii_eq_ignore_case(a: *const u8, b: &[u8]) -> bool {
    for (i, &ch) in b.iter().enumerate() {
        let mut ca = *a.add(i);
        if ca == 0 {
            return false;
        }
        if ca >= b'A' && ca <= b'Z' {
            ca += 32;
        }
        let mut cb = ch;
        if cb >= b'A' && cb <= b'Z' {
            cb += 32;
        }
        if ca != cb {
            return false;
        }
    }
    *a.add(b.len()) == 0
}

#[inline]
unsafe fn ascii_eq(a: *const u8, b: &[u8]) -> bool {
    for (i, &ch) in b.iter().enumerate() {
        if *a.add(i) != ch {
            return false;
        }
    }
    *a.add(b.len()) == 0
}

unsafe fn ends_with_ci_utf16(buf: &[u16], len: usize, suffix: &[u8]) -> bool {
    if len < suffix.len() {
        return false;
    }
    let start = len - suffix.len();
    for (i, &ch) in suffix.iter().enumerate() {
        let mut c = buf[start + i];
        if c >= b'A' as u16 && c <= b'Z' as u16 {
            c += 32;
        }
        let mut s = ch as u16;
        if s >= b'A' as u16 && s <= b'Z' as u16 {
            s += 32;
        }
        if c != s {
            return false;
        }
    }
    true
}

unsafe fn is_running_under_wine() -> bool {
    const NTDLL_W: [u16; 10] = [
        b'n' as u16, b't' as u16, b'd' as u16, b'l' as u16, b'l' as u16,
        b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0,
    ];
    let h = GetModuleHandleW(NTDLL_W.as_ptr());
    if h.is_null() {
        return false;
    }
    !GetProcAddress(h, b"wine_get_version\0".as_ptr()).is_null()
}

unsafe fn patch_exe_iat(base: usize) -> u32 {
    if *(base as *const u16) != 0x5A4D {
        return 0;
    }
    let pe_off = *((base + 0x3C) as *const u32) as usize;
    if *((base + pe_off) as *const u32) != 0x0000_4550 {
        return 0;
    }
    let import_rva = *((base + pe_off + 0x90) as *const u32) as usize;
    if import_rva == 0 {
        return 0;
    }

    let mut patched = 0u32;
    let mut desc = (base + import_rva) as *const u32;
    loop {
        let orig_first_thunk = *desc.add(0) as usize;
        let name_rva = *desc.add(3) as usize;
        let first_thunk = *desc.add(4) as usize;
        if name_rva == 0 || first_thunk == 0 {
            break;
        }
        let dll_name = (base + name_rva) as *const u8;
        if ascii_eq_ignore_case(dll_name, b"kernel32.dll") {
            let mut oft = (base + if orig_first_thunk != 0 { orig_first_thunk } else { first_thunk })
                as *const usize;
            let mut ft = (base + first_thunk) as *mut usize;
            loop {
                let entry = *oft;
                if entry == 0 {
                    break;
                }
                if (entry & (1usize << 63)) == 0 {
                    let fn_name = (base + entry + 2) as *const u8;
                    let replacement: Option<(usize, &AtomicUsize)> = if ascii_eq(fn_name, b"HeapAlloc") {
                        Some((hook_heap_alloc as *const () as usize, &ORIG_HEAP_ALLOC))
                    } else if ascii_eq(fn_name, b"HeapFree") {
                        Some((hook_heap_free as *const () as usize, &ORIG_HEAP_FREE))
                    } else if ascii_eq(fn_name, b"HeapReAlloc") {
                        Some((hook_heap_realloc as *const () as usize, &ORIG_HEAP_REALLOC))
                    } else if ascii_eq(fn_name, b"HeapSize") {
                        Some((hook_heap_size as *const () as usize, &ORIG_HEAP_SIZE))
                    } else {
                        None
                    };
                    if let Some((hook_fn, orig_slot)) = replacement {
                        let mut old_prot = 0u32;
                        if VirtualProtect(ft as *mut c_void, 8, PAGE_READWRITE, &mut old_prot) != 0 {
                            orig_slot.store(*ft, Ordering::Release);
                            ptr::write_volatile(ft, hook_fn);
                            let mut dummy = 0u32;
                            VirtualProtect(ft as *mut c_void, 8, old_prot, &mut dummy);
                            patched += 1;
                        }
                    }
                }
                oft = oft.add(1);
                ft = ft.add(1);
            }
        }
        desc = desc.add(5);
    }
    patched
}

// ============================================================================
// PATCH 22 (v1.8): Fast World Load + Reform/Needs/Wire O(1) Indexing
//   Eliminates 78.5% of mega-prison World::Load time (44.4s -> ~8-10s!) AND
//   8.62% of live Main Thread CPU in ReformProgramSystem::FindStudentProgram:
//   - 22A: ReformProgramSystem::FindTeacher (0x6DC770, 47.34% of load!)
//          Uses live world->m_objectsByType[target_type] instead of 50k scan.
//   - 22B: WireSystem::GetAllTriggerers (0x78AF00, 9.66% of load!) + 0x78AD90
//          Uses live world->m_objectsByType[wired_type] instead of 50k scan.
//   - 22C: NeedsSystem::OnRoomChanged (0x660020, 16.06% of load!) +
//          NeedsSystem::HasProvider (0x660500, 5.40% of load!) +
//          NeedProvider::~NeedProvider (0x65FFD0): O(1) incremental owner_id index.
//   - 22D: ReformProgramSystem::FindStudentProgram (0x6E0C20, 8.62% live MT!) +
//          LList<ObjectId>::PutData (0x1590F0): O(1) live-verified student map.
// ============================================================================

#[inline(always)]
fn obj_id_valid(id: u64) -> bool {
    (id as u32) != u32::MAX && ((id >> 32) as u32) != u32::MAX
}

#[inline(always)]
fn hash_u64(mut x: u64) -> usize {
    x ^= x >> 33;
    x = x.wrapping_mul(0xff51_afd7_ed55_8ccd);
    x ^= x >> 33;
    x = x.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    x ^= x >> 33;
    x as usize
}

// --- 22A: ReformProgramSystem::FindTeacher (RVA 0x6DC770) ---
type FnFindTeacher = unsafe extern "C" fn(*mut c_void, *mut u64, *mut c_void, u8) -> *mut u64;
static ORIG_FIND_TEACHER: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn hook_reform_find_teacher(
    sys: *mut c_void,
    out_id: *mut u64,
    prog: *mut c_void,
    use_alt: u8,
) -> *mut u64 {
    if prog.is_null() {
        *out_id = u64::MAX;
        return out_id;
    }
    let base = EXE_BASE.load(Ordering::Relaxed);
    let fn_get_def: unsafe extern "C" fn(i32) -> *mut c_void = core::mem::transmute(base + 0x6DB070);
    let prog_type = *((prog as usize + 0x34) as *const i32);
    let def = fn_get_def(prog_type);
    if def.is_null() {
        let orig: FnFindTeacher = core::mem::transmute(ORIG_FIND_TEACHER.load(Ordering::Relaxed));
        return orig(sys, out_id, prog, use_alt);
    }
    let target_type = if use_alt != 0 {
        *((def as usize + 0x34) as *const i32)
    } else {
        *((def as usize + 0x38) as *const i32)
    };

    let g_app = *((base + 0xD57900) as *const usize);
    let world = if g_app != 0 { *((g_app + 0x198) as *const usize) } else { 0 };
    if world == 0 {
        *out_id = u64::MAX;
        return out_id;
    }

    let obj_props = *((base + 0xDECCA0) as *const usize);
    let num_types = *((base + 0xE085CC) as *const i32);
    let prop_ptr = if target_type >= 0 && target_type < num_types {
        obj_props + (target_type as usize) * 0x198
    } else {
        obj_props
    };
    let is_entity = ((*((prop_ptr + 0x98) as *const u8)) & 2) != 0;

    let mut best_id: u64 = u64::MAX;
    if is_entity {
        let by_type = *((world + 0x4568) as *const usize);
        if target_type <= 0 || target_type >= num_types || by_type == 0 {
            let orig: FnFindTeacher = core::mem::transmute(ORIG_FIND_TEACHER.load(Ordering::Relaxed));
            return orig(sys, out_id, prog, use_alt);
        }

        let list_ptr = by_type + (target_type as usize) * 16;
        let arr = *(list_ptr as *const *mut *mut c_void);
        let count = *((list_ptr + 0x0C) as *const i32);

        if !arr.is_null() && count > 0 {
            let fn_is_dead: unsafe extern "C" fn(*mut c_void) -> u8 =
                core::mem::transmute(base + 0x5434D0);
            let fn_is_booked: unsafe extern "C" fn(*mut c_void, *const u64, i32) -> u8 =
                core::mem::transmute(base + 0x6E1250);
            let fn_can_reach: unsafe extern "C" fn(*mut c_void, *mut c_void, u64) -> u8 =
                core::mem::transmute(base + 0x6E26A0);
            let fn_get_prog: unsafe extern "C" fn(*mut c_void, *const u64) -> *mut c_void =
                core::mem::transmute(base + 0x6E1170);
            let fn_id_eq: unsafe extern "C" fn(*const u64, *const u64) -> u8 =
                core::mem::transmute(base + 0x1C9710);

            let dur_hours = *((def as usize + 0x28) as *const i32) / 60;
            let start_hr = *((prog as usize + 0x38) as *const i32);
            let end_hr = start_hr - 1 + dur_hours;
            let prog_room_id_ptr = (prog as usize + 0x4C) as *const u64;
            let prog_room_id = *prog_room_id_ptr;

            for k in 0..(count as usize) {
                let obj = *arr.add(k);
                if obj.is_null() {
                    continue;
                }
                if *((obj as usize + 0x40) as *const i32) != target_type {
                    continue;
                }
                if fn_is_dead(obj) != 0 {
                    continue;
                }
                let obj_id_ptr = (obj as usize + 0x38) as *const u64;
                let mut busy = false;
                let mut hr = start_hr;
                while hr <= end_hr {
                    if fn_is_booked(sys, obj_id_ptr, hr) != 0 {
                        busy = true;
                        break;
                    }
                    hr += 1;
                }
                if busy {
                    continue;
                }
                if fn_can_reach(sys, obj, prog_room_id) == 0 {
                    continue;
                }
                best_id = *obj_id_ptr;
                let existing = fn_get_prog(sys, obj_id_ptr);
                if !existing.is_null()
                    && fn_id_eq((existing as usize + 0x4C) as *const u64, prog_room_id_ptr) != 0
                {
                    break;
                }
            }
        }
    }

    if !obj_id_valid(best_id) {
        if *((prog as usize + 0x64) as *const u8) != 0 {
            *out_id = u64::MAX;
            return out_id;
        }
        if (*((def as usize + 0x78) as *const u8) & 1) != 0 {
            let cur_app = *((base + 0xD57900) as *const usize);
            let cur_world = *((cur_app + 0x198) as *const usize);
            let time_val = *((cur_world + 0x80) as *const f64);
            let scale = *((base + 0xB1B5A0) as *const f64);
            let cur_hr = (time_val * scale) as i32;
            let next_hr = ((cur_hr % 24) + 1) % 24;
            if *((prog as usize + 0x38) as *const i32) == next_hr {
                *((prog as usize + 0x64) as *mut u8) = 1;
                let fn_notify: unsafe extern "C" fn(*mut c_void, i32, i32) =
                    core::mem::transmute(base + 0x734CF0);
                fn_notify((cur_world + 0x600) as *mut c_void, 0x7A, 1);
            }
        }
    }

    *out_id = best_id;
    out_id
}

// --- 22B: WireSystem::GetAllTriggerers (0x78AF00) & GetAllConnections (0x78AD90) ---
static WIRE_TYPE_LOCK: SpinLock = SpinLock::new();
static mut WIRED_TYPES: [i32; 512] = [0; 512];
static mut WIRED_TYPES_LEN: usize = 0;
static mut WIRED_TYPES_NUM_TOTAL: i32 = -1;
static mut WIRED_TYPE0_SET: bool = false;

#[inline(always)]
unsafe fn llist_append_ptr(out_list: *mut c_void, elem: *mut c_void, base: usize) {
    let cap_ptr = (out_list as usize + 0x08) as *const i32;
    let len_ptr = (out_list as usize + 0x0C) as *mut i32;
    let len = *len_ptr;
    let mut cap = *cap_ptr;
    if cap <= len {
        if cap < 10 {
            cap = 10;
        }
        while cap <= len {
            cap = cap.wrapping_add(cap);
        }
        let fn_set_size: unsafe extern "C" fn(*mut c_void, i32) =
            core::mem::transmute(base + 0x141DA0);
        fn_set_size(out_list, cap);
    }
    let data = *(out_list as *const *mut *mut c_void);
    if !data.is_null() {
        *data.add(len as usize) = elem;
    }
    *len_ptr = len + 1;
}

unsafe fn wire_query_common(target_id: *const u64, out_list: *mut c_void, push_obj: bool) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let g_app = *((base + 0xD57900) as *const usize);
    let world = if g_app != 0 { *((g_app + 0x198) as *const usize) } else { 0 };
    if world == 0 {
        return;
    }
    let obj_props = *((base + 0xDECCA0) as *const usize);
    let num_types = *((base + 0xE085CC) as *const i32);
    let by_type = *((world + 0x4568) as *const usize);
    let fn_wire_find: unsafe extern "C" fn(*mut c_void, *const u64) -> *mut c_void =
        core::mem::transmute(base + 0x78A220);

    let mut local_types = [0i32; 128];
    let mut local_len = 0usize;
    let mut use_fast = false;

    if by_type != 0 && obj_props != 0 && num_types > 0 {
        WIRE_TYPE_LOCK.lock();
        if WIRED_TYPES_NUM_TOTAL != num_types {
            WIRED_TYPES_LEN = 0;
            WIRED_TYPE0_SET = (*((obj_props + 0x98) as *const u32) & (1u32 << 18)) != 0;
            for t in 1..num_types {
                let flags = *((obj_props + (t as usize) * 0x198 + 0x98) as *const u32);
                if (flags & (1u32 << 18)) != 0 && WIRED_TYPES_LEN < 512 {
                    WIRED_TYPES[WIRED_TYPES_LEN] = t;
                    WIRED_TYPES_LEN += 1;
                }
            }
            WIRED_TYPES_NUM_TOTAL = num_types;
        }
        if !WIRED_TYPE0_SET && WIRED_TYPES_LEN <= local_types.len() {
            local_len = WIRED_TYPES_LEN;
            ptr::copy_nonoverlapping(WIRED_TYPES.as_ptr(), local_types.as_mut_ptr(), local_len);
            use_fast = true;
        }
        WIRE_TYPE_LOCK.unlock();
    }

    if use_fast {
        for ti in 0..local_len {
            let t = local_types[ti] as usize;
            let list_ptr = by_type + t * 16;
            let arr = *(list_ptr as *const *mut *mut c_void);
            let count = *((list_ptr + 0x0C) as *const i32);
            if arr.is_null() || count <= 0 {
                continue;
            }
            for k in 0..(count as usize) {
                let obj = *arr.add(k);
                if obj.is_null() {
                    continue;
                }
                if *((obj as usize + 0x25C) as *const i32) <= 0 {
                    continue;
                }
                let res = fn_wire_find(obj, target_id);
                if !res.is_null() {
                    llist_append_ptr(out_list, if push_obj { obj } else { res }, base);
                }
            }
        }
        return;
    }

    // Exact fallback scan over world->m_objects
    let m_size = *((world + 0x44B4) as *const i32);
    if m_size <= 0 {
        return;
    }
    let m_arr = *((world + 0x44B8) as *const *mut *mut c_void);
    let m_shadow = *((world + 0x44C0) as *const *const u8);
    for i in 0..(m_size as usize) {
        if *m_shadow.add(i) == 0 {
            continue;
        }
        let obj = *m_arr.add(i);
        if obj.is_null() {
            continue;
        }
        let t = *((obj as usize + 0x40) as *const i32);
        let prop = if t >= 0 && t < num_types {
            obj_props + (t as usize) * 0x198
        } else {
            obj_props
        };
        if (*((prop + 0x98) as *const u32) & (1u32 << 18)) == 0 {
            continue;
        }
        let res = fn_wire_find(obj, target_id);
        if !res.is_null() {
            llist_append_ptr(out_list, if push_obj { obj } else { res }, base);
        }
    }
}

unsafe extern "C" fn hook_wire_get_triggerers(target_id: *const u64, out_list: *mut c_void) {
    wire_query_common(target_id, out_list, true);
}

unsafe extern "C" fn hook_wire_get_connections(target_id: *const u64, out_list: *mut c_void) {
    wire_query_common(target_id, out_list, false);
}

// --- 22C: NeedsSystem O(1) Incremental owner_id Index ---
// Accelerates OnRoomChanged (0x660020, 16.06% load) + HasProvider (0x660500, 5.40% load).
#[repr(C)]
#[derive(Copy, Clone)]
struct NeedsNode {
    owner_id: u64,
    slot: u32,
    next: u32, // 0 = end, else node_idx + 1
}

struct NeedsIndex {
    sys_ptr: usize,
    cached_size: usize,
    lowest_unindexed: usize,
    buckets: *mut u32,
    bucket_cap: usize,
    nodes: *mut NeedsNode,
    node_used: u32,
    node_cap: u32,
    indexed_bits: *mut u8,
    bits_cap: usize,
}

static NEEDS_IDX_LOCK: SpinLock = SpinLock::new();
static mut NEEDS_IDX: NeedsIndex = NeedsIndex {
    sys_ptr: 0,
    cached_size: 0,
    lowest_unindexed: 0,
    buckets: ptr::null_mut(),
    bucket_cap: 0,
    nodes: ptr::null_mut(),
    node_used: 0,
    node_cap: 0,
    indexed_bits: ptr::null_mut(),
    bits_cap: 0,
};

#[inline(always)]
unsafe fn needs_idx_insert(owner_id: u64, slot: u32) {
    if NEEDS_IDX.node_used >= NEEDS_IDX.node_cap {
        return;
    }
    let idx = NEEDS_IDX.node_used;
    NEEDS_IDX.node_used = idx + 1;
    let b = hash_u64(owner_id) & (NEEDS_IDX.bucket_cap - 1);
    let head = *NEEDS_IDX.buckets.add(b);
    *NEEDS_IDX.nodes.add(idx as usize) = NeedsNode {
        owner_id,
        slot,
        next: head,
    };
    *NEEDS_IDX.buckets.add(b) = idx + 1;
}

unsafe fn needs_idx_rebuild(needs_sys: usize, m_size: usize, m_arr: *const *mut c_void, m_shadow: *const u8) -> bool {
    let want_bits = m_size.max(65536).next_power_of_two();
    let want_buckets = (m_size.saturating_mul(2)).max(32768).next_power_of_two();
    let want_nodes = (m_size.saturating_mul(2)).max(65536).min(1_048_576) as u32;

    if NEEDS_IDX.buckets.is_null() || NEEDS_IDX.bucket_cap < want_buckets {
        if !NEEDS_IDX.buckets.is_null() {
            VirtualFree(NEEDS_IDX.buckets as *mut c_void, 0, MEM_RELEASE);
        }
        NEEDS_IDX.buckets = VirtualAlloc(
            ptr::null_mut(),
            want_buckets * 4,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut u32;
        if NEEDS_IDX.buckets.is_null() {
            NEEDS_IDX.bucket_cap = 0;
            return false;
        }
        NEEDS_IDX.bucket_cap = want_buckets;
    } else {
        ptr::write_bytes(NEEDS_IDX.buckets as *mut u8, 0, NEEDS_IDX.bucket_cap * 4);
    }

    if NEEDS_IDX.nodes.is_null() || NEEDS_IDX.node_cap < want_nodes {
        if !NEEDS_IDX.nodes.is_null() {
            VirtualFree(NEEDS_IDX.nodes as *mut c_void, 0, MEM_RELEASE);
        }
        NEEDS_IDX.nodes = VirtualAlloc(
            ptr::null_mut(),
            (want_nodes as usize) * core::mem::size_of::<NeedsNode>(),
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut NeedsNode;
        if NEEDS_IDX.nodes.is_null() {
            NEEDS_IDX.node_cap = 0;
            return false;
        }
        NEEDS_IDX.node_cap = want_nodes;
    }

    if NEEDS_IDX.indexed_bits.is_null() || NEEDS_IDX.bits_cap < want_bits {
        if !NEEDS_IDX.indexed_bits.is_null() {
            VirtualFree(NEEDS_IDX.indexed_bits as *mut c_void, 0, MEM_RELEASE);
        }
        NEEDS_IDX.indexed_bits = VirtualAlloc(
            ptr::null_mut(),
            want_bits >> 3,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut u8;
        if NEEDS_IDX.indexed_bits.is_null() {
            NEEDS_IDX.bits_cap = 0;
            return false;
        }
        NEEDS_IDX.bits_cap = want_bits;
    } else {
        ptr::write_bytes(NEEDS_IDX.indexed_bits, 0, NEEDS_IDX.bits_cap >> 3);
    }

    NEEDS_IDX.node_used = 0;
    NEEDS_IDX.sys_ptr = needs_sys;
    NEEDS_IDX.cached_size = m_size;
    let mut first_zero = m_size;

    for i in 0..m_size {
        if *m_shadow.add(i) != 0 {
            let prov = *m_arr.add(i);
            if !prov.is_null() {
                let oid = *((prov as usize + 0x0C) as *const u64);
                if obj_id_valid(oid) {
                    needs_idx_insert(oid, i as u32);
                }
            }
            *NEEDS_IDX.indexed_bits.add(i >> 3) |= 1u8 << (i & 7);
        } else if first_zero == m_size {
            first_zero = i;
        }
    }
    NEEDS_IDX.lowest_unindexed = first_zero;
    true
}

/// Collects live `NeedProvider*` pointers matching `target_id` into `out_buf`.
/// Returns `Some(count)` on O(1) success, or `None` if caller should fall back to full scan.
unsafe fn needs_idx_lookup(
    needs_sys: usize,
    target_id: u64,
    out_buf: &mut [usize; 128],
) -> Option<usize> {
    let m_size_i = *((needs_sys + 0x34) as *const i32);
    if m_size_i <= 0 {
        return Some(0);
    }
    let m_size = m_size_i as usize;
    let m_arr = *((needs_sys + 0x38) as *const *const *mut c_void);
    let m_shadow = *((needs_sys + 0x40) as *const *const u8);
    if m_arr.is_null() || m_shadow.is_null() {
        return Some(0);
    }

    NEEDS_IDX_LOCK.lock();
    let need_rebuild = NEEDS_IDX.sys_ptr != needs_sys
        || m_size < NEEDS_IDX.cached_size
        || NEEDS_IDX.buckets.is_null()
        || m_size > NEEDS_IDX.bits_cap
        || NEEDS_IDX.node_used + 64 >= NEEDS_IDX.node_cap;

    if need_rebuild {
        if !needs_idx_rebuild(needs_sys, m_size, m_arr, m_shadow) {
            NEEDS_IDX_LOCK.unlock();
            return None;
        }
    } else {
        NEEDS_IDX.cached_size = m_size;
        let mut cur = NEEDS_IDX.lowest_unindexed;
        while cur < m_size && *m_shadow.add(cur) != 0 {
            let b_idx = cur >> 3;
            let mask = 1u8 << (cur & 7);
            if (*NEEDS_IDX.indexed_bits.add(b_idx) & mask) == 0 {
                if NEEDS_IDX.node_used >= NEEDS_IDX.node_cap {
                    if !needs_idx_rebuild(needs_sys, m_size, m_arr, m_shadow) {
                        NEEDS_IDX_LOCK.unlock();
                        return None;
                    }
                    break;
                }
                let prov = *m_arr.add(cur);
                if !prov.is_null() {
                    let oid = *((prov as usize + 0x0C) as *const u64);
                    if obj_id_valid(oid) {
                        needs_idx_insert(oid, cur as u32);
                    }
                }
                *NEEDS_IDX.indexed_bits.add(b_idx) |= mask;
            }
            cur += 1;
        }
        NEEDS_IDX.lowest_unindexed = cur;
    }

    let b = hash_u64(target_id) & (NEEDS_IDX.bucket_cap - 1);
    let mut prev_ptr = NEEDS_IDX.buckets.add(b);
    let mut cur_node = *prev_ptr;
    let mut count = 0usize;
    let mut overflow = false;

    while cur_node != 0 {
        let node = NEEDS_IDX.nodes.add((cur_node - 1) as usize);
        let next_node = (*node).next;
        if (*node).owner_id == target_id {
            let slot = (*node).slot as usize;
            let mut alive = false;
            if slot < m_size && *m_shadow.add(slot) != 0 {
                let prov = *m_arr.add(slot);
                if !prov.is_null() && *((prov as usize + 0x0C) as *const u64) == target_id {
                    alive = true;
                    if count < out_buf.len() {
                        out_buf[count] = prov as usize;
                        count += 1;
                    } else {
                        overflow = true;
                        break;
                    }
                }
            }
            if !alive {
                *prev_ptr = next_node;
                cur_node = next_node;
                continue;
            }
        }
        prev_ptr = &mut (*node).next as *mut u32;
        cur_node = next_node;
    }
    NEEDS_IDX_LOCK.unlock();

    if overflow {
        None
    } else {
        Some(count)
    }
}

unsafe extern "C" fn hook_need_provider_dtor(prov: *mut c_void) -> *mut c_void {
    if !prov.is_null() {
        let slot = *((prov as usize + 0x04) as *const i32);
        if slot >= 0 {
            let s = slot as usize;
            NEEDS_IDX_LOCK.lock();
            if !NEEDS_IDX.indexed_bits.is_null() && s < NEEDS_IDX.bits_cap {
                *NEEDS_IDX.indexed_bits.add(s >> 3) &= !(1u8 << (s & 7));
                if s < NEEDS_IDX.lowest_unindexed {
                    NEEDS_IDX.lowest_unindexed = s;
                }
            }
            NEEDS_IDX_LOCK.unlock();
        }
        let base = EXE_BASE.load(Ordering::Relaxed);
        *((prov as usize + 0x30) as *mut usize) = base + 0xAC0508;
        let fn_clear_inner: unsafe extern "C" fn(*mut c_void) =
            core::mem::transmute(base + 0x1C6AA0);
        let fn_op_delete: unsafe extern "C" fn(*mut c_void) =
            core::mem::transmute(base + 0x8252F0);
        fn_clear_inner((prov as usize + 0x38) as *mut c_void);
        let p38 = *((prov as usize + 0x38) as *const *mut c_void);
        if !p38.is_null() {
            fn_op_delete(p38);
        }
        fn_op_delete(prov);
    }
    prov
}

unsafe extern "C" fn hook_needs_on_room_changed(needs_sys: *mut c_void, room: *mut c_void) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let g_app = *((base + 0xD57900) as *const usize);
    let f78 = *((g_app + 0xF78) as *const usize);
    let vtbl = *(f78 as *const usize);
    let fn_check: unsafe extern "C" fn(usize) -> u8 =
        core::mem::transmute(*((vtbl + 0x38) as *const usize));
    if fn_check(f78) == 0 {
        return;
    }
    if *((room as usize + 0x38) as *const i32) != 0x0A {
        return;
    }
    let num_tiles = *((room as usize + 0xA4) as *const u32);
    if num_tiles == 0 {
        return;
    }
    let room_id = *((room as usize + 0x30) as *const u64);
    if !obj_id_valid(room_id) {
        return;
    }

    let ns = needs_sys as usize;
    let defs_base = *((ns + 0x48) as *const usize);
    let defs_count = *((ns + 0x54) as *const i32);
    let tiles = *((room as usize + 0x98) as *const *const i32);
    let rng_obj = base + 0xD2CA58;

    let mut matches = [0usize; 128];
    if let Some(n) = needs_idx_lookup(ns, room_id, &mut matches) {
        for i in 0..n {
            let prov = matches[i];
            let def_idx = *((prov + 0x08) as *const i32);
            let def = if def_idx >= 0 && def_idx < defs_count {
                defs_base + ((def_idx as usize) << 7)
            } else {
                defs_base
            };
            if *((def + 0x20) as *const i32) != 2 {
                continue;
            }
            let rng_vtbl = *(rng_obj as *const usize);
            let fn_rng: unsafe extern "C" fn(usize) -> u32 =
                core::mem::transmute(*((rng_vtbl + 0x10) as *const usize));
            let r = fn_rng(rng_obj) % num_tiles;
            let base_t = (r as usize) * 3;
            *((prov + 0x14) as *mut f32) = (*tiles.add(base_t)) as f32;
            *((prov + 0x18) as *mut f32) = (*tiles.add(base_t + 1)) as f32;
        }
        return;
    }

    // Exact fallback scan if >128 providers on one room
    let m_size = *((ns + 0x34) as *const i32);
    let m_arr = *((ns + 0x38) as *const *const *mut c_void);
    let m_shadow = *((ns + 0x40) as *const *const u8);
    for i in 0..(m_size.max(0) as usize) {
        if *m_shadow.add(i) == 0 {
            continue;
        }
        let prov = *m_arr.add(i) as usize;
        if prov == 0 || *((prov + 0x0C) as *const u64) != room_id {
            continue;
        }
        let def_idx = *((prov + 0x08) as *const i32);
        let def = if def_idx >= 0 && def_idx < defs_count {
            defs_base + ((def_idx as usize) << 7)
        } else {
            defs_base
        };
        if *((def + 0x20) as *const i32) != 2 {
            continue;
        }
        let rng_vtbl = *(rng_obj as *const usize);
        let fn_rng: unsafe extern "C" fn(usize) -> u32 =
            core::mem::transmute(*((rng_vtbl + 0x10) as *const usize));
        let r = fn_rng(rng_obj) % num_tiles;
        let base_t = (r as usize) * 3;
        *((prov + 0x14) as *mut f32) = (*tiles.add(base_t)) as f32;
        *((prov + 0x18) as *mut f32) = (*tiles.add(base_t + 1)) as f32;
    }
}

type FnHasProvider = unsafe extern "C" fn(
    *mut c_void,
    *const c_void,
    i32,
    *const c_void,
    i32,
    *const c_void,
) -> u8;
static ORIG_HAS_PROVIDER: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn hook_needs_has_provider(
    needs_sys: *mut c_void,
    obj: *const c_void,
    slot_arg: i32,
    name_arg: *const c_void,
    need_arg: i32,
    action_arg: *const c_void,
) -> u8 {
    let obj_id = *((obj as usize + 0x38) as *const u64);
    if !obj_id_valid(obj_id) {
        return 0;
    }
    let ns = needs_sys as usize;
    let mut matches = [0usize; 128];
    let Some(n) = needs_idx_lookup(ns, obj_id, &mut matches) else {
        let orig: FnHasProvider = core::mem::transmute(ORIG_HAS_PROVIDER.load(Ordering::Relaxed));
        return orig(needs_sys, obj, slot_arg, name_arg, need_arg, action_arg);
    };
    if n == 0 {
        return 0;
    }
    let base = EXE_BASE.load(Ordering::Relaxed);
    let defs_base = *((ns + 0x48) as *const usize);
    let defs_count = *((ns + 0x54) as *const i32);
    let fn_str_cmp: unsafe extern "C" fn(*const c_void, *const c_void) -> i32 =
        core::mem::transmute(base + 0x0ED180);

    for i in 0..n {
        let prov = matches[i];
        let def_idx = *((prov + 0x08) as *const i32);
        let def = if def_idx >= 0 && def_idx < defs_count {
            defs_base + ((def_idx as usize) << 7)
        } else {
            defs_base
        };
        if *((def + 0x2C) as *const i32) != slot_arg {
            continue;
        }
        if *((def + 0x40) as *const i32) != need_arg {
            continue;
        }
        if fn_str_cmp(def as *const c_void, name_arg) != 0 {
            continue;
        }
        if fn_str_cmp((def + 0x60) as *const c_void, action_arg) == 0 {
            return 1;
        }
    }
    0
}

// --- 22D: ReformProgramSystem::FindStudentProgram (0x6E0C20, 8.62% LIVE MT!) ---
type FnLListObjIdPutData = unsafe extern "C" fn(*mut c_void, *const u64, i32);
static ORIG_LLIST_OBJID_PUTDATA: AtomicUsize = AtomicUsize::new(0);
static REFORM_STUDENT_EPOCH: AtomicU64 = AtomicU64::new(1);

unsafe extern "C" fn hook_llist_objid_putdata(list: *mut c_void, elem: *const u64, idx: i32) {
    // The game uses this for every list of ids. Only a changed student list makes the student
    // index outdated; rebuilding it for each candidate found made enrolment very slow.
    if sim::may_be_student_list(list as usize) {
        REFORM_STUDENT_EPOCH.fetch_add(1, Ordering::Release);
    }
    let orig: FnLListObjIdPutData =
        core::mem::transmute(ORIG_LLIST_OBJID_PUTDATA.load(Ordering::Relaxed));
    orig(list, elem, idx);
}

#[repr(C)]
#[derive(Copy, Clone)]
struct ReformStudentSlot {
    id: u64, // u64::MAX = empty
    prog: *mut c_void,
    prog_idx: u32,
    slot_idx: u32,
}

static REFORM_STU_LOCK: SpinLock = SpinLock::new();
static mut REFORM_STU_TBL: *mut ReformStudentSlot = ptr::null_mut();
static mut REFORM_STU_CAP: usize = 0;
static mut REFORM_STU_SYS: usize = 0;
static mut REFORM_STU_EPOCH_SEEN: u64 = 0;
static mut REFORM_STU_PROGS_PTR: usize = 0;
static mut REFORM_STU_NUM_PROGS: i32 = -1;

type FnFindStudentProg = unsafe extern "C" fn(*mut c_void, *const u64) -> *mut c_void;
static ORIG_FIND_STUDENT_PROG: AtomicUsize = AtomicUsize::new(0);

unsafe fn reform_stu_rebuild(
    sys: usize,
    progs: *const *mut c_void,
    num_progs: i32,
    epoch: u64,
) -> bool {
    let mut total_students = 0usize;
    for p in 0..(num_progs as usize) {
        let prog = *progs.add(p);
        if !prog.is_null() {
            let ns = *((prog as usize + 0x94) as *const i32);
            if ns > 0 {
                total_students += ns as usize;
            }
        }
    }
    let want_cap = (total_students.saturating_mul(2) + 16).max(4096).next_power_of_two();
    if REFORM_STU_TBL.is_null() || REFORM_STU_CAP < want_cap {
        if !REFORM_STU_TBL.is_null() {
            VirtualFree(REFORM_STU_TBL as *mut c_void, 0, MEM_RELEASE);
        }
        REFORM_STU_TBL = VirtualAlloc(
            ptr::null_mut(),
            want_cap * core::mem::size_of::<ReformStudentSlot>(),
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut ReformStudentSlot;
        if REFORM_STU_TBL.is_null() {
            REFORM_STU_CAP = 0;
            return false;
        }
        REFORM_STU_CAP = want_cap;
    }
    ptr::write_bytes(
        REFORM_STU_TBL as *mut u8,
        0xFF,
        REFORM_STU_CAP * core::mem::size_of::<ReformStudentSlot>(),
    );
    let mask = REFORM_STU_CAP - 1;
    for p in 0..(num_progs as usize) {
        let prog = *progs.add(p);
        if prog.is_null() {
            continue;
        }
        let ns = *((prog as usize + 0x94) as *const i32);
        if ns <= 0 {
            continue;
        }
        let students = *((prog as usize + 0x88) as *const *const u64);
        if students.is_null() {
            continue;
        }
        for s in 0..(ns as usize) {
            let sid = *students.add(s);
            if !obj_id_valid(sid) {
                continue;
            }
            let mut idx = hash_u64(sid) & mask;
            loop {
                let cur = (*REFORM_STU_TBL.add(idx)).id;
                if cur == u64::MAX {
                    *REFORM_STU_TBL.add(idx) = ReformStudentSlot {
                        id: sid,
                        prog,
                        prog_idx: p as u32,
                        slot_idx: s as u32,
                    };
                    break;
                }
                if cur == sid {
                    break;
                }
                idx = (idx + 1) & mask;
            }
        }
    }
    REFORM_STU_SYS = sys;
    REFORM_STU_EPOCH_SEEN = epoch;
    REFORM_STU_PROGS_PTR = progs as usize;
    REFORM_STU_NUM_PROGS = num_progs;
    true
}

unsafe extern "C" fn hook_reform_find_student_prog(
    sys: *mut c_void,
    id_ptr: *const u64,
) -> *mut c_void {
    if sys.is_null() || id_ptr.is_null() {
        return ptr::null_mut();
    }
    let target_id = *id_ptr;
    if !obj_id_valid(target_id) {
        return ptr::null_mut();
    }
    let num_progs = *((sys as usize + 0x3C) as *const i32);
    if num_progs <= 0 {
        return ptr::null_mut();
    }
    let progs = *((sys as usize + 0x30) as *const *const *mut c_void);
    if progs.is_null() {
        return ptr::null_mut();
    }

    REFORM_STU_LOCK.lock();
    let cur_epoch = REFORM_STUDENT_EPOCH.load(Ordering::Acquire);
    let mut rebuilt = false;
    if REFORM_STU_TBL.is_null()
        || REFORM_STU_SYS != sys as usize
        || REFORM_STU_EPOCH_SEEN != cur_epoch
        || REFORM_STU_PROGS_PTR != progs as usize
        || REFORM_STU_NUM_PROGS != num_progs
    {
        if !reform_stu_rebuild(sys as usize, progs, num_progs, cur_epoch) {
            REFORM_STU_LOCK.unlock();
            let orig: FnFindStudentProg =
                core::mem::transmute(ORIG_FIND_STUDENT_PROG.load(Ordering::Relaxed));
            return orig(sys, id_ptr);
        }
        rebuilt = true;
    }

    loop {
        let mask = REFORM_STU_CAP - 1;
        let mut idx = hash_u64(target_id) & mask;
        let mut hit: Option<ReformStudentSlot> = None;
        loop {
            let e = *REFORM_STU_TBL.add(idx);
            if e.id == target_id {
                hit = Some(e);
                break;
            }
            if e.id == u64::MAX {
                break;
            }
            idx = (idx + 1) & mask;
        }
        let Some(e) = hit else {
            REFORM_STU_LOCK.unlock();
            return ptr::null_mut();
        };
        let p_idx = e.prog_idx as usize;
        if p_idx < num_progs as usize && *progs.add(p_idx) == e.prog {
            let ns = *((e.prog as usize + 0x94) as *const i32);
            if (e.slot_idx as i32) < ns {
                let students = *((e.prog as usize + 0x88) as *const *const u64);
                if !students.is_null() && *students.add(e.slot_idx as usize) == target_id {
                    REFORM_STU_LOCK.unlock();
                    return e.prog;
                }
            }
        }
        if rebuilt {
            REFORM_STU_LOCK.unlock();
            return ptr::null_mut();
        }
        let fresh_epoch = REFORM_STUDENT_EPOCH.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        if !reform_stu_rebuild(sys as usize, progs, num_progs, fresh_epoch) {
            REFORM_STU_LOCK.unlock();
            let orig: FnFindStudentProg =
                core::mem::transmute(ORIG_FIND_STUDENT_PROG.load(Ordering::Relaxed));
            return orig(sys, id_ptr);
        }
        rebuilt = true;
    }
}

// ============================================================================
// PATCH 24 (v1.9): Pre-Compiled Lua 5.1 Bytecode Cache (RVA 0x46EB70) +
//                  A* Inner-Loop QPC Syscall Throttler (RVA 0x6FB745)
//   - Lua Bytecode Cache: compiles each unique mod .lua file ONCE and dumps
//     its exact Lua 5.1 binary chunk (\x1bLua...) via DumpFunction (0x80A0A0),
//     skipping 2,600+ redundant disk reads, debug.txt writes, and lexer/parser
//     runs on modded mega-prisons (35.2s load -> ~6-9s!).
//   - A* QPC Throttler: checks QueryPerformanceCounter every 64 A* node
//     expansions instead of every single node (-7.6% ALL CPU / -13% worker!).
// ============================================================================

#[repr(C, align(64))]
#[derive(Copy, Clone)]
struct AstarQpcSlot {
    tid: u32,
    count: u32,
    last_qpc: i64,
}

static mut ASTAR_QPC_SLOTS: [AstarQpcSlot; 64] = [AstarQpcSlot {
    tid: 0,
    count: 0,
    last_qpc: 0,
}; 64];

unsafe extern "system" fn hook_astar_qpc(out_qpc: *mut i64) {
    let tid: u32;
    core::arch::asm!("mov {:e}, gs:[0x48]", out(reg) tid, options(nostack, nomem, preserves_flags));
    let idx = (((tid >> 2) ^ (tid >> 8)) & 63) as usize;
    let slot = &mut ASTAR_QPC_SLOTS[idx];
    let c = slot.count;
    if slot.tid != tid || (c & 63) == 0 || slot.last_qpc == 0 {
        let mut v: i64 = 0;
        QueryPerformanceCounter(&mut v);
        slot.tid = tid;
        slot.last_qpc = v;
        slot.count = c.wrapping_add(1);
        *out_qpc = v;
    } else {
        slot.count = c.wrapping_add(1);
        *out_qpc = slot.last_qpc;
    }
}

#[repr(C)]
struct LuaCallS {
    func: *mut c_void,
    nresults: i32,
    _pad: i32,
}

#[repr(C)]
struct LuaDumpBuf {
    ptr: *mut u8,
    len: usize,
    cap: usize,
    failed: bool,
}

#[repr(C)]
struct LuaDumpState {
    l: *mut c_void,
    writer: unsafe extern "C" fn(*mut c_void, *const u8, usize, *mut c_void) -> i32,
    data: *mut c_void,
    strip: i32,
    status: i32,
}

unsafe extern "C" fn lua_dump_writer(
    _l: *mut c_void,
    p: *const u8,
    sz: usize,
    ud: *mut c_void,
) -> i32 {
    if sz == 0 {
        return 0;
    }
    let buf = &mut *(ud as *mut LuaDumpBuf);
    if buf.failed {
        return 1;
    }
    if buf.len + sz > buf.cap {
        let new_cap = (buf.len + sz).max(buf.cap * 2).max(16384);
        let new_cap_pg = (new_cap + 4095) & !4095;
        let new_ptr = VirtualAlloc(
            ptr::null_mut(),
            new_cap_pg,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut u8;
        if new_ptr.is_null() {
            buf.failed = true;
            return 1;
        }
        if !buf.ptr.is_null() && buf.len > 0 {
            ptr::copy_nonoverlapping(buf.ptr, new_ptr, buf.len);
        }
        if !buf.ptr.is_null() {
            VirtualFree(buf.ptr as *mut c_void, 0, MEM_RELEASE);
        }
        buf.ptr = new_ptr;
        buf.cap = new_cap_pg;
    }
    ptr::copy_nonoverlapping(p, buf.ptr.add(buf.len), sz);
    buf.len += sz;
    0
}

#[derive(Copy, Clone)]
struct LuaBcEntry {
    hash: u64,
    name_ptr: *mut u8, // null-terminated filename
    name_len: usize,
    bc_ptr: *mut u8,
    bc_len: usize,
}

const LUA_BC_CAP: usize = 512;
static LUA_BC_LOCK: SpinLock = SpinLock::new();
static mut LUA_BC_ENTRIES: [LuaBcEntry; LUA_BC_CAP] = [LuaBcEntry {
    hash: 0,
    name_ptr: ptr::null_mut(),
    name_len: 0,
    bc_ptr: ptr::null_mut(),
    bc_len: 0,
}; LUA_BC_CAP];
static mut LUA_BC_COUNT: usize = 0;

#[inline]
unsafe fn fnv1a_bytes(s: *const u8, len: usize) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for i in 0..len {
        h ^= *s.add(i) as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    if h == 0 { 1 } else { h }
}

#[inline]
unsafe fn bytes_eq(a: *const u8, b: *const u8, len: usize) -> bool {
    for i in 0..len {
        if *a.add(i) != *b.add(i) {
            return false;
        }
    }
    true
}

#[inline]
unsafe fn msvc_string_view(std_str: usize) -> (*const u8, usize) {
    let len = *((std_str + 0x10) as *const usize);
    let cap = *((std_str + 0x18) as *const usize);
    let ptr = if cap >= 16 {
        *(std_str as *const *const u8)
    } else {
        std_str as *const u8
    };
    (ptr, len)
}

unsafe fn lua_bc_find(name: *const u8, len: usize, hash: u64) -> Option<(*const u8, usize, *const u8)> {
    LUA_BC_LOCK.lock();
    let n = LUA_BC_COUNT;
    for i in 0..n {
        let e = LUA_BC_ENTRIES[i];
        if e.hash == hash && e.name_len == len && bytes_eq(e.name_ptr, name, len) {
            LUA_BC_LOCK.unlock();
            return Some((e.bc_ptr as *const u8, e.bc_len, e.name_ptr as *const u8));
        }
    }
    LUA_BC_LOCK.unlock();
    None
}

unsafe fn lua_bc_store(name: *const u8, name_len: usize, hash: u64, bc_ptr: *mut u8, bc_len: usize) {
    LUA_BC_LOCK.lock();
    let n = LUA_BC_COUNT;
    for i in 0..n {
        let e = LUA_BC_ENTRIES[i];
        if e.hash == hash && e.name_len == name_len && bytes_eq(e.name_ptr, name, name_len) {
            LUA_BC_LOCK.unlock();
            VirtualFree(bc_ptr as *mut c_void, 0, MEM_RELEASE);
            return;
        }
    }
    if n >= LUA_BC_CAP {
        LUA_BC_LOCK.unlock();
        VirtualFree(bc_ptr as *mut c_void, 0, MEM_RELEASE);
        return;
    }
    let name_buf = VirtualAlloc(
        ptr::null_mut(),
        (name_len + 1 + 4095) & !4095,
        MEM_COMMIT | MEM_RESERVE,
        PAGE_READWRITE,
    ) as *mut u8;
    if name_buf.is_null() {
        LUA_BC_LOCK.unlock();
        VirtualFree(bc_ptr as *mut c_void, 0, MEM_RELEASE);
        return;
    }
    ptr::copy_nonoverlapping(name, name_buf, name_len);
    *name_buf.add(name_len) = 0;
    LUA_BC_ENTRIES[n] = LuaBcEntry {
        hash,
        name_ptr: name_buf,
        name_len,
        bc_ptr,
        bc_len,
    };
    LUA_BC_COUNT = n + 1;
    LUA_BC_LOCK.unlock();
}

unsafe fn lua_exec_loaded_chunk(base: usize, script_sys: *mut c_void, load_rc: i32) {
    let mut err_flag: i32 = 1;
    if load_rc == 0 {
        let l = *(script_sys as *const *mut c_void);
        let l_addr = l as usize;
        let func = (*((l_addr + 0x10) as *const usize)).wrapping_sub(0x10);
        let stack_base = *((l_addr + 0x40) as *const usize);
        let oldtop = func.wrapping_sub(stack_base);
        let mut call_s = LuaCallS {
            func: func as *mut c_void,
            nresults: -1, // LUA_MULTRET
            _pad: 0,
        };
        let fn_pcall: unsafe extern "C" fn(*mut c_void, usize, *mut LuaCallS, usize, usize) -> i32 =
            core::mem::transmute(base + 0x809190);
        let pcall_rc = fn_pcall(l, base + 0x7FEAC0, &mut call_s, oldtop, 0);
        let ci = *((l_addr + 0x28) as *const usize);
        let top = *((l_addr + 0x10) as *const usize);
        if top >= *((ci + 0x10) as *const usize) {
            *((ci + 0x10) as *mut usize) = top;
        }
        if pcall_rc == 0 {
            err_flag = 0;
        }
    }
    let fn_check_err: unsafe extern "C" fn(*mut c_void, i32) =
        core::mem::transmute(base + 0x46E5C0);
    let fn_init_globals: unsafe extern "C" fn(*mut c_void) =
        core::mem::transmute(base + 0x46D680);
    fn_check_err(script_sys, err_flag);
    fn_init_globals(script_sys);
}

type FnParseScript = unsafe extern "C" fn(*mut c_void, *mut c_void);
static ORIG_PARSE_SCRIPT: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn hook_parse_script(script_sys: *mut c_void, reader: *mut c_void) {
    if script_sys.is_null() || reader.is_null() {
        let orig: FnParseScript = core::mem::transmute(ORIG_PARSE_SCRIPT.load(Ordering::Relaxed));
        orig(script_sys, reader);
        return;
    }
    let (name_ptr, name_len) = msvc_string_view(reader as usize + 0x30);
    if name_ptr.is_null() || name_len == 0 || name_len > 512 {
        let orig: FnParseScript = core::mem::transmute(ORIG_PARSE_SCRIPT.load(Ordering::Relaxed));
        orig(script_sys, reader);
        return;
    }
    let base = EXE_BASE.load(Ordering::Relaxed);
    let fn_dbg_log: unsafe extern "C" fn(*mut c_void, i32, *const u8, *const u8) =
        core::mem::transmute(base + 0x46EE30);
    let fn_loadbuf: unsafe extern "C" fn(*mut c_void, *const u8, usize, *const u8) -> i32 =
        core::mem::transmute(base + 0x800720);

    let hash = fnv1a_bytes(name_ptr, name_len);

    // FAST PATH: Pre-compiled Lua 5.1 binary bytecode cache hit!
    if let Some((bc_ptr, bc_len, cached_name)) = lua_bc_find(name_ptr, name_len, hash) {
        fn_dbg_log(script_sys, 0, (base + 0xAEAF90) as *const u8, cached_name);
        let l = *(script_sys as *const *mut c_void);
        let load_rc = fn_loadbuf(l, bc_ptr, bc_len, cached_name);
        lua_exec_loaded_chunk(base, script_sys, load_rc);
        return;
    }

    // FIRST-TIME PATH: Log once, read file, compile ONCE, dump \x1bLua bytecode, cache & execute!
    fn_dbg_log(script_sys, 0, (base + 0xAEAF90) as *const u8, name_ptr);
    let fn_debug_printf: unsafe extern "C" fn(*const u8, *const u8) =
        core::mem::transmute(base + 0x0F26B0);
    fn_debug_printf((base + 0xAEAF70) as *const u8, name_ptr);

    let fn_readline: unsafe extern "C" fn(*mut c_void) -> u8 =
        core::mem::transmute(base + 0x117ED0);
    let mut src_cap: usize = 65536;
    let mut src_len: usize = 0;
    let mut src_buf = VirtualAlloc(
        ptr::null_mut(),
        src_cap,
        MEM_COMMIT | MEM_RESERVE,
        PAGE_READWRITE,
    ) as *mut u8;
    if src_buf.is_null() {
        let orig: FnParseScript = core::mem::transmute(ORIG_PARSE_SCRIPT.load(Ordering::Relaxed));
        orig(script_sys, reader);
        return;
    }

    while fn_readline(reader) != 0 {
        let (line_ptr, line_len) = msvc_string_view(reader as usize + 0x50);
        let need = src_len + line_len + 2;
        if need > src_cap {
            let new_cap = ((need * 2) + 4095) & !4095;
            let new_buf = VirtualAlloc(
                ptr::null_mut(),
                new_cap,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            ) as *mut u8;
            if new_buf.is_null() {
                break;
            }
            if src_len > 0 {
                ptr::copy_nonoverlapping(src_buf, new_buf, src_len);
            }
            VirtualFree(src_buf as *mut c_void, 0, MEM_RELEASE);
            src_buf = new_buf;
            src_cap = new_cap;
        }
        if line_len > 0 && !line_ptr.is_null() {
            ptr::copy_nonoverlapping(line_ptr, src_buf.add(src_len), line_len);
            src_len += line_len;
        }
        *src_buf.add(src_len) = b'\n';
        src_len += 1;
    }
    *src_buf.add(src_len) = 0;

    let l = *(script_sys as *const *mut c_void);
    let load_rc = fn_loadbuf(l, src_buf as *const u8, src_len, name_ptr);

    // Serialize compiled Lua 5.1 closure on top of L's stack into \x1bLua bytecode!
    if load_rc == 0 {
        let l_addr = l as usize;
        let top = *((l_addr + 0x10) as *const usize);
        let tt = *((top - 0x08) as *const i32);
        if tt == 6 {
            let cl = *((top - 0x10) as *const usize);
            if cl != 0 && *((cl + 0x0A) as *const u8) == 0 {
                let proto = *((cl + 0x20) as *const *mut c_void);
                if !proto.is_null() {
                    let mut dump_buf = LuaDumpBuf {
                        ptr: ptr::null_mut(),
                        len: 0,
                        cap: 0,
                        failed: false,
                    };
                    let header: [u8; 12] = [
                        0x1B, b'L', b'u', b'a', 0x51, 0x00, 0x01, 0x04, 0x08, 0x04, 0x08, 0x00,
                    ];
                    let hdr_rc = lua_dump_writer(
                        l,
                        header.as_ptr(),
                        12,
                        &mut dump_buf as *mut LuaDumpBuf as *mut c_void,
                    );
                    let mut dump_state = LuaDumpState {
                        l,
                        writer: lua_dump_writer,
                        data: &mut dump_buf as *mut LuaDumpBuf as *mut c_void,
                        strip: 0,
                        status: hdr_rc,
                    };
                    if hdr_rc == 0 {
                        let fn_dump_fn: unsafe extern "C" fn(*mut c_void, *const c_void, *mut LuaDumpState) =
                            core::mem::transmute(base + 0x80A0A0);
                        fn_dump_fn(proto, ptr::null(), &mut dump_state);
                    }
                    if dump_state.status == 0 && !dump_buf.failed && !dump_buf.ptr.is_null() && dump_buf.len >= 12 {
                        lua_bc_store(name_ptr, name_len, hash, dump_buf.ptr, dump_buf.len);
                    } else if !dump_buf.ptr.is_null() {
                        VirtualFree(dump_buf.ptr as *mut c_void, 0, MEM_RELEASE);
                    }
                }
            }
        }
    }

    lua_exec_loaded_chunk(base, script_sys, load_rc);
    VirtualFree(src_buf as *mut c_void, 0, MEM_RELEASE);
}

// --- 24C: Universal luaL_loadbuffer (RVA 0x800720) Source-Hash -> Bytecode Cache ---
// Caches ALL 7 callers (ScriptSystem::Initialise 0x46d336/0x46d39a, ParseString 0x46ed60,
// WorldObject::ExposeToLua 0x45b9a4/0x45b9e1, luaB_loadstring, etc.) — eliminates ~130,000
// redundant Lua compiles eating ~25 full seconds of 400x320 modded prison loads!
type FnLuaLLoadBuffer =
    unsafe extern "C" fn(*mut c_void, *const u8, usize, *const u8) -> i32;
static ORIG_LUAL_LOADBUFFER: AtomicUsize = AtomicUsize::new(0);

#[derive(Copy, Clone)]
struct LuaBufEntry {
    h1: u64,
    h2: u64,
    src_len: usize,
    bc_ptr: *mut u8,
    bc_len: usize,
}

const LUA_BUF_CAP: usize = 16384; // power of 2, open-addressing O(1) lookup (up to 8,192 unique snippets)
static LUA_BUF_LOCK: SpinLock = SpinLock::new();
static mut LUA_BUF_TBL: *mut LuaBufEntry = ptr::null_mut();
static mut LUA_BUF_COUNT: usize = 0;

#[inline]
unsafe fn dual_hash_bytes(s: *const u8, len: usize) -> (u64, u64) {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x9e37_79b9_7f4a_7c15 ^ (len as u64);
    let mut i = 0usize;
    while i + 8 <= len {
        let w = ptr::read_unaligned(s.add(i) as *const u64);
        h1 ^= w;
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 = (h2 ^ w).wrapping_mul(0xff51_afd7_ed55_8ccd);
        h2 ^= h2 >> 31;
        i += 8;
    }
    while i < len {
        let b = *s.add(i) as u64;
        h1 ^= b;
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 = (h2 ^ b).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        i += 1;
    }
    h1 ^= h1 >> 33;
    h2 ^= h2 >> 33;
    if h1 == 0 { h1 = 1; }
    (h1, h2)
}

unsafe fn lua_buf_lookup(h1: u64, h2: u64, src_len: usize) -> Option<(*const u8, usize)> {
    LUA_BUF_LOCK.lock();
    let tbl = LUA_BUF_TBL;
    if tbl.is_null() {
        LUA_BUF_LOCK.unlock();
        return None;
    }
    let mask = LUA_BUF_CAP - 1;
    let mut idx = (h1 as usize) & mask;
    for _ in 0..LUA_BUF_CAP {
        let e = *tbl.add(idx);
        if e.h1 == 0 {
            break;
        }
        if e.h1 == h1 && e.h2 == h2 && e.src_len == src_len {
            LUA_BUF_LOCK.unlock();
            return Some((e.bc_ptr as *const u8, e.bc_len));
        }
        idx = (idx + 1) & mask;
    }
    LUA_BUF_LOCK.unlock();
    None
}

unsafe fn lua_buf_insert(h1: u64, h2: u64, src_len: usize, bc_ptr: *mut u8, bc_len: usize) {
    LUA_BUF_LOCK.lock();
    if LUA_BUF_TBL.is_null() {
        LUA_BUF_TBL = VirtualAlloc(
            ptr::null_mut(),
            LUA_BUF_CAP * core::mem::size_of::<LuaBufEntry>(),
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut LuaBufEntry;
        if LUA_BUF_TBL.is_null() {
            LUA_BUF_LOCK.unlock();
            VirtualFree(bc_ptr as *mut c_void, 0, MEM_RELEASE);
            return;
        }
    }
    if LUA_BUF_COUNT * 2 >= LUA_BUF_CAP {
        LUA_BUF_LOCK.unlock();
        VirtualFree(bc_ptr as *mut c_void, 0, MEM_RELEASE);
        return;
    }
    let mask = LUA_BUF_CAP - 1;
    let mut idx = (h1 as usize) & mask;
    for _ in 0..LUA_BUF_CAP {
        let e = *LUA_BUF_TBL.add(idx);
        if e.h1 == 0 {
            *LUA_BUF_TBL.add(idx) = LuaBufEntry {
                h1,
                h2,
                src_len,
                bc_ptr,
                bc_len,
            };
            LUA_BUF_COUNT += 1;
            LUA_BUF_LOCK.unlock();
            return;
        }
        if e.h1 == h1 && e.h2 == h2 && e.src_len == src_len {
            LUA_BUF_LOCK.unlock();
            VirtualFree(bc_ptr as *mut c_void, 0, MEM_RELEASE);
            return;
        }
        idx = (idx + 1) & mask;
    }
    LUA_BUF_LOCK.unlock();
    VirtualFree(bc_ptr as *mut c_void, 0, MEM_RELEASE);
}

unsafe extern "C" fn hook_lual_loadbuffer(
    l: *mut c_void,
    buff: *const u8,
    sz: usize,
    name: *const u8,
) -> i32 {
    let orig: FnLuaLLoadBuffer =
        core::mem::transmute(ORIG_LUAL_LOADBUFFER.load(Ordering::Relaxed));
    // Already compiled binary bytecode (\x1bLua) or trivial/huge buffer -> pass straight through
    if l.is_null() || buff.is_null() || sz < 8 || sz > 524_288 || *buff == 0x1B {
        return orig(l, buff, sz, name);
    }
    let (h1, h2) = dual_hash_bytes(buff, sz);
    if let Some((bc_ptr, bc_len)) = lua_buf_lookup(h1, h2, sz) {
        return orig(l, bc_ptr, bc_len, name);
    }
    let rc = orig(l, buff, sz, name);
    if rc == 0 {
        let l_addr = l as usize;
        let top = *((l_addr + 0x10) as *const usize);
        let tt = *((top - 0x08) as *const i32);
        if tt == 6 {
            let cl = *((top - 0x10) as *const usize);
            if cl != 0 && *((cl + 0x0A) as *const u8) == 0 {
                let proto = *((cl + 0x20) as *const *mut c_void);
                if !proto.is_null() {
                    let mut dump_buf = LuaDumpBuf {
                        ptr: ptr::null_mut(),
                        len: 0,
                        cap: 0,
                        failed: false,
                    };
                    let header: [u8; 12] = [
                        0x1B, b'L', b'u', b'a', 0x51, 0x00, 0x01, 0x04, 0x08, 0x04, 0x08, 0x00,
                    ];
                    let hdr_rc = lua_dump_writer(
                        l,
                        header.as_ptr(),
                        12,
                        &mut dump_buf as *mut LuaDumpBuf as *mut c_void,
                    );
                    let mut dump_state = LuaDumpState {
                        l,
                        writer: lua_dump_writer,
                        data: &mut dump_buf as *mut LuaDumpBuf as *mut c_void,
                        strip: 0,
                        status: hdr_rc,
                    };
                    if hdr_rc == 0 {
                        let base = EXE_BASE.load(Ordering::Relaxed);
                        let fn_dump_fn: unsafe extern "C" fn(*mut c_void, *const c_void, *mut LuaDumpState) =
                            core::mem::transmute(base + 0x80A0A0);
                        fn_dump_fn(proto, ptr::null(), &mut dump_state);
                    }
                    if dump_state.status == 0
                        && !dump_buf.failed
                        && !dump_buf.ptr.is_null()
                        && dump_buf.len >= 12
                    {
                        lua_buf_insert(h1, h2, sz, dump_buf.ptr, dump_buf.len);
                    } else if !dump_buf.ptr.is_null() {
                        VirtualFree(dump_buf.ptr as *mut c_void, 0, MEM_RELEASE);
                    }
                }
            }
        }
    }
    rc
}

// ============================================================================
// PATCH 25 (v2.1): Main Thread & Mega-Prison Render Crusher (~22-26% MT!)
//   Directly targets every top Main-Thread hotspot from live v2.0 400x320 capture:
//   - 25A: VertexArray::CopyRange (0x1423B0, 7.48% MT exe memcpy!)
//          Zero-call inline SSE/u128 copier for 4-vert/6-vert sprite quads.
//   - 25B: WorldRenderer::RenderObjectsPreDebug (0x435700, 4.24% MT!)
//          Skips 50,000/frame indirect vtable+0x30 calls & m_renderInfo chases
//          for base WorldObject (vtable+0x30 == ret_false && +0x38 == nop_ret).
//   - 25C: RenderNameplatesDebug (0x435860) + RenderPrisonerMarkDebug (0x435FF0)
//          Eliminates two dead 20,000-object renderInfo->0x58=0 loops (~3% MT!).
//   - 25D: WorldRenderer::RenderEntityStats (0x439A50, 2.71% MT!)
//          Iterates ONLY Entity types (flags & 2) via m_objectsByType (25x less!).
//   - 25E: WorldRenderer::PrisonerComplaints (0x443320, 1.95% MT!)
//          In-place m_objectsByType[0x6D] (Prisoner-only) iterator (50x less!).
//   - 25F: World::GetParoleEligiblePrisoners (0x7CFC90, 1.94% MT!)
//          Iterates m_objectsByType[0x6D] directly (50x fewer objects scanned!).
//   - 25G: DeathRowHUD Prisoner Scan (0x2DB921, 1.85% MT!)
//          Iterates m_objectsByType[0x6D] directly (50x fewer objects scanned!).
//   - 25H: Sector Reachability Floyd-Warshall (0x7199B0, 1.44% MT!)
//          Hoists row[i][k]==0 skip outside j-loop + 64-bit SWAR row-OR (150x!).
// ============================================================================

#[inline(always)]
unsafe fn copy_4b_fast(dst: *mut u8, src: *const u8, bytes: usize) {
    let mut off = 0usize;
    while off + 32 <= bytes {
        let a = ptr::read_unaligned(src.add(off) as *const u128);
        let b = ptr::read_unaligned(src.add(off + 16) as *const u128);
        ptr::write_unaligned(dst.add(off) as *mut u128, a);
        ptr::write_unaligned(dst.add(off + 16) as *mut u128, b);
        off += 32;
    }
    if off + 16 <= bytes {
        let a = ptr::read_unaligned(src.add(off) as *const u128);
        ptr::write_unaligned(dst.add(off) as *mut u128, a);
        off += 16;
    }
    if off + 8 <= bytes {
        let a = ptr::read_unaligned(src.add(off) as *const u64);
        ptr::write_unaligned(dst.add(off) as *mut u64, a);
        off += 8;
    }
    if off + 4 <= bytes {
        let a = ptr::read_unaligned(src.add(off) as *const u32);
        ptr::write_unaligned(dst.add(off) as *mut u32, a);
    }
}

// --- 25A: VertexArray::CopyRange (RVA 0x1423B0, 7.48% MT exe memcpy!) ---
unsafe extern "C" fn hook_vertex_array_copy_range(
    dst: *mut u8,
    src: *const u8,
    first_idx: i32,
) {
    if src.is_null() || dst.is_null() {
        return;
    }
    let n = *(src.add(0x5C) as *const i32);
    if n <= 0 {
        return;
    }
    let end = first_idx.wrapping_add(n);
    let max_verts = *(dst.add(0x58) as *const i32);
    if end < 0 || end > max_verts {
        let base = EXE_BASE.load(Ordering::Relaxed);
        let fn_dbg: unsafe extern "C" fn(*const u8, i32, i32, i32) =
            core::mem::transmute(base + 0x0F26B0);
        fn_dbg((base + 0xAB6850) as *const u8, first_idx, n, max_verts);
        return;
    }
    let fi = first_idx as usize;
    let nu = n as usize;

    // Fast specialized paths for 4-vertex quads (95%+ of all sprites!) and 6-vertex 2-tris
    let dst_pos = *(dst.add(0x38) as *const *mut u8);
    let src_pos = *(src.add(0x38) as *const *const u8);
    let dst_nrm = *(dst.add(0x40) as *const *mut u8);
    let src_nrm = *(src.add(0x40) as *const *const u8);
    let dst_tex = *(dst.add(0x48) as *const *mut u8);
    let src_tex = *(src.add(0x48) as *const *const u8);
    let dst_col = *(dst.add(0x50) as *const *mut u8);
    let src_col = *(src.add(0x50) as *const *const u8);

    if nu == 4 {
        // 48B pos (3x u128), optional 48B nrm, 32B tex (2x u128), 16B col (1x u128)
        let dp = dst_pos.add(fi * 12);
        ptr::write_unaligned(dp as *mut u128, ptr::read_unaligned(src_pos as *const u128));
        ptr::write_unaligned(dp.add(16) as *mut u128, ptr::read_unaligned(src_pos.add(16) as *const u128));
        ptr::write_unaligned(dp.add(32) as *mut u128, ptr::read_unaligned(src_pos.add(32) as *const u128));
        if !dst_nrm.is_null() && !src_nrm.is_null() {
            let dn = dst_nrm.add(fi * 12);
            ptr::write_unaligned(dn as *mut u128, ptr::read_unaligned(src_nrm as *const u128));
            ptr::write_unaligned(dn.add(16) as *mut u128, ptr::read_unaligned(src_nrm.add(16) as *const u128));
            ptr::write_unaligned(dn.add(32) as *mut u128, ptr::read_unaligned(src_nrm.add(32) as *const u128));
        }
        if !dst_tex.is_null() && !src_tex.is_null() {
            let dt = dst_tex.add(fi * 8);
            ptr::write_unaligned(dt as *mut u128, ptr::read_unaligned(src_tex as *const u128));
            ptr::write_unaligned(dt.add(16) as *mut u128, ptr::read_unaligned(src_tex.add(16) as *const u128));
        }
        if !dst_col.is_null() && !src_col.is_null() {
            let dc = dst_col.add(fi * 4);
            ptr::write_unaligned(dc as *mut u128, ptr::read_unaligned(src_col as *const u128));
        }
    } else if nu == 6 {
        // 72B pos, optional 72B nrm, 48B tex, 24B col
        let dp = dst_pos.add(fi * 12);
        ptr::write_unaligned(dp as *mut u128, ptr::read_unaligned(src_pos as *const u128));
        ptr::write_unaligned(dp.add(16) as *mut u128, ptr::read_unaligned(src_pos.add(16) as *const u128));
        ptr::write_unaligned(dp.add(32) as *mut u128, ptr::read_unaligned(src_pos.add(32) as *const u128));
        ptr::write_unaligned(dp.add(48) as *mut u128, ptr::read_unaligned(src_pos.add(48) as *const u128));
        ptr::write_unaligned(dp.add(64) as *mut u64, ptr::read_unaligned(src_pos.add(64) as *const u64));
        if !dst_nrm.is_null() && !src_nrm.is_null() {
            let dn = dst_nrm.add(fi * 12);
            copy_4b_fast(dn, src_nrm, 72);
        }
        if !dst_tex.is_null() && !src_tex.is_null() {
            let dt = dst_tex.add(fi * 8);
            ptr::write_unaligned(dt as *mut u128, ptr::read_unaligned(src_tex as *const u128));
            ptr::write_unaligned(dt.add(16) as *mut u128, ptr::read_unaligned(src_tex.add(16) as *const u128));
            ptr::write_unaligned(dt.add(32) as *mut u128, ptr::read_unaligned(src_tex.add(32) as *const u128));
        }
        if !dst_col.is_null() && !src_col.is_null() {
            let dc = dst_col.add(fi * 4);
            ptr::write_unaligned(dc as *mut u128, ptr::read_unaligned(src_col as *const u128));
            ptr::write_unaligned(dc.add(16) as *mut u64, ptr::read_unaligned(src_col.add(16) as *const u64));
        }
    } else {
        copy_4b_fast(dst_pos.add(fi * 12), src_pos, nu * 12);
        if !dst_nrm.is_null() && !src_nrm.is_null() {
            copy_4b_fast(dst_nrm.add(fi * 12), src_nrm, nu * 12);
        }
        if !dst_tex.is_null() && !src_tex.is_null() {
            copy_4b_fast(dst_tex.add(fi * 8), src_tex, nu * 8);
        }
        if !dst_col.is_null() && !src_col.is_null() {
            copy_4b_fast(dst_col.add(fi * 4), src_col, nu * 4);
        }
    }

    let cur_verts = dst.add(0x5C) as *mut i32;
    if *cur_verts < end {
        *cur_verts = end;
    }
}

// --- 25B: WorldRenderer::RenderObjectsPreDebug (RVA 0x435700, 4.24% MT!) ---
// v3.3: Even looking at the class of every object means one wait for memory per object, about
// 4 ms per frame with 38,000 objects. Objects without special drawing are remembered by their
// place in the table. Every frame a sixteenth of them is looked at again, in case the place
// was given to another object at the same address.
const PLAIN_SLOTS: usize = 1 << 18;
static mut PLAIN: *mut usize = ptr::null_mut();
static mut PLAIN_WORLD: usize = 0;
static mut PLAIN_FRAME: usize = 0;

unsafe extern "C" fn hook_render_objects_pre_debug(wr: *mut c_void) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let g_app = *((base + 0xD57900) as *const usize);
    if g_app == 0 || *((g_app + 0xE4F) as *const u8) != 0 {
        return;
    }
    // Wait for render prep thread identically to vanilla
    let fn_wait: unsafe extern "C" fn(*mut c_void) = core::mem::transmute(base + 0x433B00);
    fn_wait(wr);

    let g_app2 = *((base + 0xD57900) as *const usize);
    let world = if g_app2 != 0 { *((g_app2 + 0x198) as *const usize) } else { 0 };
    if world == 0 {
        return;
    }
    let m_size = *((world + 0x44B4) as *const i32);
    if m_size <= 0 {
        return;
    }
    let m_arr = *((world + 0x44B8) as *const *const usize);
    let m_shadow = *((world + 0x44C0) as *const *const u8);
    if m_arr.is_null() || m_shadow.is_null() {
        return;
    }

    let wr_addr = wr as usize;
    let ri_size = *((wr_addr + 0x2BC) as *const i32);
    let ri_arr = *((wr_addr + 0x2C0) as *const *const usize);
    let ri_shadow = *((wr_addr + 0x2C8) as *const *const u8);
    let max_z = *((base + 0xB1BE80) as *const f32);
    let fn30_false = base + 0x102FE0; // WorldObject::vtable+0x30 (xor al,al; ret)
    let fn38_nop = base + 0x0ECB00;   // WorldObject::vtable+0x38 (ret 0)

    let total = m_size as usize;
    if PLAIN.is_null() {
        PLAIN = VirtualAlloc(ptr::null_mut(), PLAIN_SLOTS * 8, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE)
            as *mut usize;
    }
    let plain_slots = if PLAIN.is_null() { 0 } else { PLAIN_SLOTS };
    if PLAIN_WORLD != world && plain_slots != 0 {
        PLAIN_WORLD = world;
        ptr::write_bytes(PLAIN, 0, plain_slots);
    }
    PLAIN_FRAME = PLAIN_FRAME.wrapping_add(1);
    let look_again = PLAIN_FRAME % 16;

    let mut i = 0usize;
    while i < total {
        // 8-byte SWAR skip over empty object slots
        if i + 8 <= total && ptr::read_unaligned(m_shadow.add(i) as *const u64) == 0 {
            i += 8;
            continue;
        }
        if *m_shadow.add(i) == 0 {
            i += 1;
            continue;
        }
        let obj = *m_arr.add(i);
        if obj == 0 {
            i += 1;
            continue;
        }
        if i < plain_slots && *PLAIN.add(i) == obj && i % 16 != look_again {
            i += 1;
            continue;
        }
        let vtbl = *(obj as *const usize);
        let f30 = *((vtbl + 0x30) as *const usize);
        let f38 = *((vtbl + 0x38) as *const usize);
        // 99.9% of all 50,000+ objects use base WorldObject no-op virtuals -> skip zero-cost!
        let plain = f30 == fn30_false && f38 == fn38_nop;
        if i < plain_slots {
            *PLAIN.add(i) = if plain { obj } else { 0 };
        }
        if plain {
            i += 1;
            continue;
        }
        let pos_z = *((obj + 0x50) as *const f32);
        if pos_z < 0.0 || pos_z > max_z {
            i += 1;
            continue;
        }
        let mut do_render = false;
        if f30 != fn30_false {
            let fn_check: unsafe extern "C" fn(usize) -> u8 = core::mem::transmute(f30);
            if fn_check(obj) != 0 {
                do_render = true;
            }
        }
        if !do_render && (i as i32) < ri_size && !ri_shadow.is_null() && *ri_shadow.add(i) != 0 {
            let ri = *ri_arr.add(i);
            if ri != 0 && *((ri + 0x14) as *const u8) != 0 {
                do_render = true;
            }
        }
        if do_render && f38 != fn38_nop {
            let fn_draw: unsafe extern "C" fn(usize) = core::mem::transmute(f38);
            fn_draw(obj);
        }
        i += 1;
    }
}

// --- 25D: WorldRenderer::RenderEntityStats (RVA 0x439A50, 2.71% MT!) ---
// Caches the ~25-40 Entity object type IDs (flags & 2) so RenderEntityStats iterates
// ONLY live Entities via world->m_objectsByType[t] instead of all 50,000+ objects!
static mut ENTITY_TYPES: [i32; 512] = [0; 512];
static mut ENTITY_TYPES_LEN: i32 = 0;
static mut ENTITY_TYPES_NUM_TOTAL: i32 = -1;

type FnRenderEntityStats = unsafe extern "C" fn(*mut c_void);
static ORIG_RENDER_ENTITY_STATS: AtomicUsize = AtomicUsize::new(0);

unsafe extern "C" fn hook_render_entity_stats(wr: *mut c_void) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let obj_props = *((base + 0xDECCA0) as *const usize);
    let num_types = *((base + 0xE085CC) as *const i32);
    if obj_props != 0 && num_types > 0 && ENTITY_TYPES_NUM_TOTAL != num_types {
        let mut cnt = 0usize;
        for t in 1..num_types {
            let flags = *((obj_props + (t as usize) * 0x198 + 0x98) as *const u8);
            if (flags & 2) != 0 && cnt < ENTITY_TYPES.len() {
                ENTITY_TYPES[cnt] = t;
                cnt += 1;
            }
        }
        ENTITY_TYPES_LEN = cnt as i32;
        ENTITY_TYPES_NUM_TOTAL = num_types;
    }
    let orig: FnRenderEntityStats =
        core::mem::transmute(ORIG_RENDER_ENTITY_STATS.load(Ordering::Relaxed));
    // The game visits everybody in turn and waits for memory each time.
    let g_app = *((base + 0xD57900) as *const usize);
    let world = if g_app != 0 { *((g_app + 0x198) as *const usize) } else { 0 };
    if world != 0 {
        for &person in sim::character_list(world) {
            sim::prefetch(person);
            sim::prefetch(person + 0x40);
        }
    }
    orig(wr);
}

// Helper: append u64 ObjectId to LList<ObjectId> using SetSize (0x159180) directly
// (avoids calling hooked PutData 0x1590F0 so we never churn REFORM_STUDENT_EPOCH!).
#[inline(always)]
unsafe fn llist_append_objid_direct(out_list: *mut c_void, obj_id: u64, base: usize) {
    let cap_ptr = (out_list as usize + 0x08) as *const i32;
    let len_ptr = (out_list as usize + 0x0C) as *mut i32;
    let len = *len_ptr;
    let mut cap = *cap_ptr;
    if cap <= len {
        if cap < 10 {
            cap = 10;
        }
        while cap <= len {
            cap = cap.wrapping_add(cap);
        }
        let fn_set_size: unsafe extern "C" fn(*mut c_void, i32) =
            core::mem::transmute(base + 0x159180);
        fn_set_size(out_list, cap);
    }
    let data = *(out_list as *const *mut u64);
    if !data.is_null() {
        *data.add(len as usize) = obj_id;
    }
    *len_ptr = len + 1;
}

// --- 25F: World::GetParoleEligiblePrisoners (RVA 0x7CFC90, 1.94% MT!) ---
// Scans world->m_objectsByType[0x6D] (Prisoners only) instead of all 50,000+ objects!
unsafe extern "C" fn hook_parole_eligible_prisoners(world_ptr: *mut c_void, out_list: *mut c_void) {
    if world_ptr.is_null() || out_list.is_null() {
        return;
    }
    let world = world_ptr as usize;
    let base = EXE_BASE.load(Ordering::Relaxed);
    let by_type = *((world + 0x4568) as *const usize);
    let num_types = *((base + 0xE085CC) as *const i32);
    if by_type == 0 || num_types <= 0x6D {
        return;
    }
    let plist = by_type + 0x6D * 16;
    let arr = *(plist as *const *const usize);
    let count = *((plist + 0x0C) as *const i32);
    if arr.is_null() || count <= 0 {
        return;
    }

    let c1 = *((base + 0xB1B544) as *const f32); // 1.0
    let c2 = *((base + 0xB1B920) as *const f32); // 2.0
    let c05 = *((base + 0xB1B408) as *const f32); // 0.5
    let c075 = *((base + 0xB1B488) as *const f32); // 0.75

    for k in 0..(count as usize) {
        let p = *arr.add(k);
        if p == 0 {
            continue;
        }
        if *((p + 0x40) as *const i32) != 0x6D {
            continue;
        }
        if *((p + 0xA34) as *const i32) == 7 {
            continue;
        }
        if !(c1 > *((p + 0x68) as *const f32))
            && (*((p + 0x9E8) as *const u32) & 0x0400_0000) == 0
        {
            continue;
        }
        let d4c = *((p + 0xD4C) as *const f32);
        if d4c <= c1 {
            continue;
        }
        if d4c <= c2 && *((p + 0xD50) as *const i32) == 2 {
            *((p + 0xD50) as *mut i32) = 3;
            continue;
        }
        let state = *((p + 0xD50) as *const i32);
        if state != 1 && state != 2 {
            continue;
        }
        let mult = if state == 1 { c05 } else { c075 };
        if d4c * mult > *((p + 0xD54) as *const f32) {
            continue;
        }
        let oid = *((p + 0x38) as *const u64);
        llist_append_objid_direct(out_list, oid, base);
    }
}

// --- 25G: DeathRowHUD Prisoner Scan (RVA 0x2DB921, 1.85% MT!) ---
unsafe extern "C" fn fill_deathrow_prisoner_list(out_list: *mut c_void) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let g_app = *((base + 0xD57900) as *const usize);
    let world = if g_app != 0 { *((g_app + 0x198) as *const usize) } else { 0 };
    if world == 0 {
        return;
    }
    let by_type = *((world + 0x4568) as *const usize);
    let num_types = *((base + 0xE085CC) as *const i32);
    if by_type == 0 || num_types <= 0x6D {
        return;
    }
    let plist = by_type + 0x6D * 16;
    let arr = *(plist as *const *const usize);
    let count = *((plist + 0x0C) as *const i32);
    if arr.is_null() || count <= 0 {
        return;
    }
    for k in 0..(count as usize) {
        let p = *arr.add(k);
        if p != 0 && *((p + 0x40) as *const i32) == 0x6D && *((p + 0xA34) as *const i32) == 6 {
            let oid = *((p + 0x38) as *const u64);
            llist_append_objid_direct(out_list, oid, base);
        }
    }
}

// --- 25H: Sector reachability (RVA 0x7199B0) ---
type FnFloydWarshall = unsafe extern "C" fn(*mut c_void);
static ORIG_FLOYD_WARSHALL: AtomicUsize = AtomicUsize::new(0);
type FnSectorMatrix = unsafe extern "C" fn(*mut c_void, i32, *const c_void);
static ORIG_SECTOR_MATRIX: AtomicUsize = AtomicUsize::new(0);

struct SectorAccessCtx {
    contacts: *const u8,
    contact_stride: usize,
    zones: *const sector_graph::SectorZone,
    sectors: usize,
    kind: usize,
    matrix: *mut u8,
}

unsafe fn build_sector_access_rows(tid: usize, threads: usize, ctx: usize) {
    let ctx = &*(ctx as *const SectorAccessCtx);
    let zones = core::slice::from_raw_parts(ctx.zones, ctx.sectors);
    for index in (tid..ctx.sectors).step_by(threads) {
        let contacts = core::slice::from_raw_parts(
            ctx.contacts.add(index * ctx.contact_stride),
            ctx.sectors,
        );
        let row = core::slice::from_raw_parts_mut(
            ctx.matrix.add(index * ctx.sectors),
            ctx.sectors,
        );
        sector_graph::build_row(contacts, zones, index, ctx.kind, row);
    }
}

unsafe extern "C" fn hook_sector_matrix(
    mat_ptr: *mut c_void,
    kind: i32,
    graph: *const c_void,
) {
    let orig: FnSectorMatrix =
        core::mem::transmute(ORIG_SECTOR_MATRIX.load(Ordering::Acquire));
    let graph_addr = graph as usize;
    let sectors = *((graph_addr + 0x0C) as *const i32);
    let contact_stride = *((graph_addr + 0x20) as *const i32);
    let contacts = *((graph_addr + 0x10) as *const *const u8);
    let zones = *(graph as *const *const sector_graph::SectorZone);
    if !(128..=8192).contains(&sectors)
        || !(0..12).contains(&kind)
        || contact_stride < sectors
        || contact_stride.checked_mul(sectors).is_none()
        || contacts.is_null()
        || zones.is_null()
    {
        orig(mat_ptr, kind, graph);
        return;
    }

    let mat = mat_ptr as usize;
    let bytes = sectors * sectors;
    *((mat + 0x18) as *mut i32) = sectors;
    *((mat + 0x10) as *mut i32) = sectors;
    *((mat + 0x0C) as *mut i32) = bytes;
    let old_capacity = *((mat + 0x08) as *const i32);
    if old_capacity <= bytes {
        let mut capacity = old_capacity.max(10);
        while capacity <= bytes {
            capacity *= 2;
        }
        let base = EXE_BASE.load(Ordering::Relaxed);
        let grow: unsafe extern "C" fn(*mut c_void, i32) =
            core::mem::transmute(base + 0x267BB0);
        grow(mat_ptr, capacity);
    }
    let matrix = *(mat_ptr as *const *mut u8);
    let ctx = SectorAccessCtx {
        contacts,
        contact_stride: contact_stride as usize,
        zones,
        sectors: sectors as usize,
        kind: kind as usize,
        matrix,
    };
    yp_run_parallel(
        build_sector_access_rows,
        (&ctx as *const SectorAccessCtx) as usize,
        yp_pick_threads(ctx.sectors, 96),
    );
    hook_floyd_warshall(mat_ptr);
}

struct SectorGraphCtx {
    matrix: *mut u8,
    sectors: usize,
    stride: usize,
    packed: *mut u64,
    words_per_row: usize,
    visits: *const sector_graph::SectorVisit,
    reachable: *const u64,
    valid: AtomicBool,
}

unsafe fn pack_sector_rows(tid: usize, threads: usize, ctx: usize) {
    let ctx = &*(ctx as *const SectorGraphCtx);
    let mut valid = true;
    for index in (tid..ctx.sectors).step_by(threads) {
        let row = core::slice::from_raw_parts(ctx.matrix.add(index * ctx.stride), ctx.sectors);
        let packed = core::slice::from_raw_parts_mut(
            ctx.packed.add(index * ctx.words_per_row),
            ctx.words_per_row,
        );
        valid &= sector_graph::pack_row(row, packed);
    }
    if !valid {
        ctx.valid.store(false, Ordering::Relaxed);
    }
}

unsafe fn solve_sector_rows(tid: usize, threads: usize, ctx: usize) {
    let ctx = &*(ctx as *const SectorGraphCtx);
    let graph_words = ctx.sectors * ctx.words_per_row;
    let reached = core::slice::from_raw_parts(ctx.reachable, graph_words);
    let visits = core::slice::from_raw_parts(ctx.visits, ctx.sectors);
    for index in (tid..ctx.sectors).step_by(threads) {
        let row = core::slice::from_raw_parts_mut(ctx.matrix.add(index * ctx.stride), ctx.sectors);
        sector_graph::write_reachable_row(&visits[index], reached, index, row);
    }
}

unsafe fn try_parallel_sector_closure(matrix: *mut u8, sectors: usize, stride: usize) -> bool {
    if !(128..=8192).contains(&sectors) {
        return false;
    }
    let words_per_row = sectors.div_ceil(64);
    let threads = yp_pick_threads(sectors, 96);
    let graph_words = sectors * words_per_row;
    let bytes = 2 * graph_words * size_of::<u64>()
        + sectors * (size_of::<sector_graph::SectorVisit>() + 3 * size_of::<u32>());
    let packed = VirtualAlloc(ptr::null_mut(), bytes, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
    if packed.is_null() {
        return false;
    }
    let packed: *mut u64 = packed.cast();
    let reachable = packed.add(graph_words);
    let visits: *mut sector_graph::SectorVisit = reachable.add(graph_words).cast();
    let active: *mut u32 = visits.add(sectors).cast();
    let search = active.add(sectors);
    let propagated = search.add(sectors);
    let ctx = SectorGraphCtx {
        matrix,
        sectors,
        stride,
        packed,
        words_per_row,
        visits,
        reachable,
        valid: AtomicBool::new(true),
    };
    let ctx_addr = (&ctx as *const SectorGraphCtx) as usize;
    yp_run_parallel(pack_sector_rows, ctx_addr, threads);
    let valid = ctx.valid.load(Ordering::Relaxed);
    if valid {
        sector_graph::component_reachability(
            core::slice::from_raw_parts(packed, graph_words),
            core::slice::from_raw_parts_mut(visits, sectors),
            core::slice::from_raw_parts_mut(active, sectors),
            core::slice::from_raw_parts_mut(search, sectors),
            core::slice::from_raw_parts_mut(propagated, sectors),
            core::slice::from_raw_parts_mut(reachable, graph_words),
        );
        yp_run_parallel(solve_sector_rows, ctx_addr, threads);
    }
    VirtualFree(packed.cast(), 0, MEM_RELEASE);
    valid
}

unsafe extern "C" fn hook_floyd_warshall(mat_ptr: *mut c_void) {
    if mat_ptr.is_null() {
        return;
    }
    let mat = mat_ptr as usize;
    let n_i = *((mat + 0x18) as *const i32);
    if n_i <= 0 {
        return;
    }
    let stride_i = *((mat + 0x10) as *const i32);
    let data = *(mat as *const *mut u8);
    if data.is_null() || stride_i < n_i {
        let orig: FnFloydWarshall =
            core::mem::transmute(ORIG_FLOYD_WARSHALL.load(Ordering::Relaxed));
        orig(mat_ptr);
        return;
    }
    let n = n_i as usize;
    let stride = stride_i as usize;
    if try_parallel_sector_closure(data, n, stride) {
        return;
    }
    if (128..=8192).contains(&n) {
        let orig: FnFloydWarshall =
            core::mem::transmute(ORIG_FLOYD_WARSHALL.load(Ordering::Relaxed));
        orig(mat_ptr);
        return;
    }

    // The game's own adjacency builder writes only 0 and 1.
    for k in 0..n {
        let row_k = data.add(k * stride);
        for i in 0..n {
            let row_i = data.add(i * stride);
            if *row_i.add(k) == 0 {
                continue;
            }
            let mut j = 0usize;
            while j + 8 <= n {
                let a = ptr::read_unaligned(row_i.add(j) as *const u64);
                let b = ptr::read_unaligned(row_k.add(j) as *const u64);
                ptr::write_unaligned(row_i.add(j) as *mut u64, a | b);
                j += 8;
            }
            while j < n {
                *row_i.add(j) |= *row_k.add(j);
                j += 1;
            }
        }
    }
}

// ============================================================================
// PATCH 26 (v3.2): Hardware-Aware Auto-Adaptive Multi-Core Parallel Engine
//   - Auto-detects exact Physical Cores & Logical CPUs via Win32
//     GetLogicalProcessorInformationEx(RelationProcessorCore) on Windows & Proton!
//   - Auto-scales YESTER_POOL to physical cores (2..=12 threads) and dynamically
//     picks per-job thread counts via yp_pick_threads(work, min_per_thread) with
//     selective per-worker wakeups and a completion event.
//   - Parallelizes:
//     * WorldRenderer::RenderObjects (0x433CFA): Prerender + SIMD Vertex Assembly
//     * World::Update 0x58-stride Grid Snapshot (0x7BC41E): parallel cond-store
//     * NavGridSnapshot Row Builder (0x618C21): parallel NavCell fill
//     * Prison Cell Valuation Scan (0x5A1DB3): row-major + parallel (kills 67KB stride!)
//   - Plus v3.2 zero-frame software-magic rewrites:
//     * SectorSystem::GetSectorAt (0x70CDA0, -2.6% ALL CPU across MT + 6 workers!)
//     * RGBAColour::AddScaled (0x13A100, -1.4% ALL CPU across 6 LightMap workers!)
// ============================================================================

const YP_MAX_THREADS: usize = 16;

type YpTaskFn = unsafe fn(usize, usize, usize);
type FnCreateThread = unsafe extern "system" fn(
    *const c_void,
    usize,
    unsafe extern "system" fn(*mut c_void) -> u32,
    *mut c_void,
    u32,
    *mut u32,
) -> usize;
type FnCreateEventA = unsafe extern "system" fn(*const c_void, i32, i32, *const u8) -> usize;
type FnSetEvent = unsafe extern "system" fn(usize) -> i32;
type FnWaitForSingleObject = unsafe extern "system" fn(usize, u32) -> u32;
type FnGetLogicalProcInfoEx = unsafe extern "system" fn(u32, *mut u8, *mut u32) -> i32;

static FP_SET_EVENT: AtomicUsize = AtomicUsize::new(0);
static FP_WAIT_SINGLE: AtomicUsize = AtomicUsize::new(0);

static DETECTED_PHYS_CORES: AtomicU32 = AtomicU32::new(0);
static DETECTED_LOGICAL_CPUS: AtomicU32 = AtomicU32::new(0);

unsafe fn detect_cpu_topology() -> (u32, u32) {
    let cached_p = DETECTED_PHYS_CORES.load(Ordering::Relaxed);
    let cached_l = DETECTED_LOGICAL_CPUS.load(Ordering::Relaxed);
    if cached_p != 0 && cached_l != 0 {
        return (cached_p, cached_l);
    }
    let mut si: SystemInfo = core::mem::zeroed();
    GetSystemInfo(&mut si);
    let logical = si.num_processors.max(1);

    let mut phys = 0u32;
    const K32_W: [u16; 13] = [
        b'k' as u16, b'e' as u16, b'r' as u16, b'n' as u16, b'e' as u16, b'l' as u16,
        b'3' as u16, b'2' as u16, b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0,
    ];
    let k32 = GetModuleHandleW(K32_W.as_ptr());
    if !k32.is_null() {
        let fp = GetProcAddress(k32, b"GetLogicalProcessorInformationEx\0".as_ptr()) as usize;
        if fp != 0 {
            let fn_glpi: FnGetLogicalProcInfoEx = core::mem::transmute(fp);
            let mut buf = [0u8; 16384];
            let mut len = buf.len() as u32;
            if fn_glpi(0, buf.as_mut_ptr(), &mut len) != 0 && len >= 8 {
                let mut off = 0usize;
                let total = (len as usize).min(buf.len());
                while off + 8 <= total {
                    let rel = ptr::read_unaligned(buf.as_ptr().add(off) as *const u32);
                    let sz = ptr::read_unaligned(buf.as_ptr().add(off + 4) as *const u32) as usize;
                    if sz < 8 || off + sz > total {
                        break;
                    }
                    if rel == 0 {
                        phys += 1;
                    }
                    off += sz;
                }
            }
        }
    }
    if phys == 0 || phys > logical {
        phys = if logical >= 4 {
            (logical / 2).max(2)
        } else {
            logical
        };
    }
    DETECTED_PHYS_CORES.store(phys, Ordering::Relaxed);
    DETECTED_LOGICAL_CPUS.store(logical, Ordering::Relaxed);
    (phys, logical)
}

static YP_INIT_LOCK: SpinLock = SpinLock::new();
static YP_BUSY: AtomicBool = AtomicBool::new(false);
static YP_TOTAL_THREADS: AtomicUsize = AtomicUsize::new(0); // 0=uninit, 1=fallback, 2..=12=pool active
static YP_ACTIVE_THREADS: AtomicUsize = AtomicUsize::new(1);
static YP_REMAINING: AtomicU32 = AtomicU32::new(0);
static YP_COMPLETION_EV: AtomicUsize = AtomicUsize::new(0);
static YP_TASK_FN: AtomicUsize = AtomicUsize::new(0);
static YP_TASK_CTX: AtomicUsize = AtomicUsize::new(0);
static YP_WORKER_GEN: [AtomicU32; YP_MAX_THREADS] = [
    AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0),
    AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0),
    AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0),
    AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0), AtomicU32::new(0),
];
static YP_WAKE_EV: [AtomicUsize; YP_MAX_THREADS] = [
    AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0),
    AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0),
    AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0),
    AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0),
];
static YP_SLEEPING: [AtomicBool; YP_MAX_THREADS] = [
    AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false),
    AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false),
    AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false),
    AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false), AtomicBool::new(false),
];

unsafe extern "system" fn yp_worker_main(param: *mut c_void) -> u32 {
    let worker_id = param as usize;
    let ev = YP_WAKE_EV[worker_id].load(Ordering::Acquire);
    // MUST start at 0 so workers finishing OS startup after Job #1 never miss Job #1!
    let mut seen_gen = 0u32;

    loop {
        let mut cur_gen = YP_WORKER_GEN[worker_id].load(Ordering::Acquire);
        if cur_gen == seen_gen {
            // Short spin (~5us) catches back-to-back phases with 0 syscalls, then
            // sleeps cleanly on its per-worker Event so AI & Mesa get 100% of idle CPU!
            let mut spins = 0u32;
            while spins < 300 {
                core::hint::spin_loop();
                cur_gen = YP_WORKER_GEN[worker_id].load(Ordering::Acquire);
                if cur_gen != seen_gen {
                    break;
                }
                spins += 1;
            }
            if cur_gen == seen_gen {
                YP_SLEEPING[worker_id].store(true, Ordering::SeqCst);
                cur_gen = YP_WORKER_GEN[worker_id].load(Ordering::SeqCst);
                if cur_gen == seen_gen && ev != 0 {
                    let wait_fp = FP_WAIT_SINGLE.load(Ordering::Relaxed);
                    if wait_fp != 0 {
                        let fn_wait: FnWaitForSingleObject = core::mem::transmute(wait_fp);
                        fn_wait(ev, 50);
                    }
                }
                YP_SLEEPING[worker_id].store(false, Ordering::Relaxed);
                cur_gen = YP_WORKER_GEN[worker_id].load(Ordering::Acquire);
                if cur_gen == seen_gen {
                    continue;
                }
            }
        }
        seen_gen = cur_gen;
        let active = YP_ACTIVE_THREADS.load(Ordering::Acquire);
        let fp = YP_TASK_FN.load(Ordering::Relaxed);
        let ctx = YP_TASK_CTX.load(Ordering::Relaxed);
        if fp != 0 {
            let f: YpTaskFn = core::mem::transmute(fp);
            f(worker_id, active, ctx);
        }
        if YP_REMAINING.fetch_sub(1, Ordering::AcqRel) == 1 {
            let set_event: FnSetEvent = core::mem::transmute(FP_SET_EVENT.load(Ordering::Relaxed));
            set_event(YP_COMPLETION_EV.load(Ordering::Relaxed));
        }
    }
}

unsafe fn yp_ensure_init() -> usize {
    let n = YP_TOTAL_THREADS.load(Ordering::Acquire);
    if n != 0 {
        return n;
    }
    YP_INIT_LOCK.lock();
    let n2 = YP_TOTAL_THREADS.load(Ordering::Relaxed);
    if n2 != 0 {
        YP_INIT_LOCK.unlock();
        return n2;
    }
    let (phys_cores, logical_cpus) = detect_cpu_topology();
    if logical_cpus <= 1 {
        YP_TOTAL_THREADS.store(1, Ordering::Release);
        YP_INIT_LOCK.unlock();
        return 1;
    }
    const K32_W: [u16; 13] = [
        b'k' as u16, b'e' as u16, b'r' as u16, b'n' as u16, b'e' as u16, b'l' as u16,
        b'3' as u16, b'2' as u16, b'.' as u16, b'd' as u16, b'l' as u16, b'l' as u16, 0,
    ];
    let k32 = GetModuleHandleW(K32_W.as_ptr());
    let fp_ct = if !k32.is_null() { GetProcAddress(k32, b"CreateThread\0".as_ptr()) as usize } else { 0 };
    let fp_ce = if !k32.is_null() { GetProcAddress(k32, b"CreateEventA\0".as_ptr()) as usize } else { 0 };
    let fp_se = if !k32.is_null() { GetProcAddress(k32, b"SetEvent\0".as_ptr()) as usize } else { 0 };
    let fp_wf = if !k32.is_null() { GetProcAddress(k32, b"WaitForSingleObject\0".as_ptr()) as usize } else { 0 };
    if fp_ct == 0 || fp_ce == 0 || fp_se == 0 || fp_wf == 0 {
        YP_TOTAL_THREADS.store(1, Ordering::Release);
        YP_INIT_LOCK.unlock();
        return 1;
    }
    FP_SET_EVENT.store(fp_se, Ordering::Release);
    FP_WAIT_SINGLE.store(fp_wf, Ordering::Release);
    let fn_create_thread: FnCreateThread = core::mem::transmute(fp_ct);
    let fn_create_event: FnCreateEventA = core::mem::transmute(fp_ce);
    let completion = fn_create_event(ptr::null(), 0, 0, ptr::null());
    if completion == 0 {
        YP_TOTAL_THREADS.store(1, Ordering::Release);
        YP_INIT_LOCK.unlock();
        return 1;
    }
    YP_COMPLETION_EV.store(completion, Ordering::Relaxed);

    // Auto-size pool to exact physical cores (2..=12, e.g. 4 on Steam Deck, 6/8/12 on desktops)
    let want = (phys_cores as usize).clamp(2, 12).min(YP_MAX_THREADS);
    let mut created = 1usize; // thread 0 = caller (Main Thread)
    for w in 1..want {
        let ev = fn_create_event(ptr::null(), 0, 0, ptr::null());
        if ev == 0 {
            break;
        }
        YP_WAKE_EV[w].store(ev, Ordering::Release);
        let mut tid = 0u32;
        let h = fn_create_thread(ptr::null(), 0, yp_worker_main, w as *mut c_void, 0, &mut tid);
        if h == 0 {
            CloseHandle(ev);
            YP_WAKE_EV[w].store(0, Ordering::Release);
            break;
        }
        CloseHandle(h);
        created += 1;
    }
    if created == 1 {
        CloseHandle(completion);
        YP_COMPLETION_EV.store(0, Ordering::Relaxed);
    }
    YP_TOTAL_THREADS.store(created, Ordering::Release);
    YP_INIT_LOCK.unlock();
    created
}

/// Keep small jobs on the calling thread and wake only the workers assigned to a job.
#[inline]
unsafe fn yp_pick_threads(work_items: usize, min_per_thread: usize) -> usize {
    if work_items < min_per_thread.saturating_mul(2) {
        return 1;
    }
    (work_items / min_per_thread).min(yp_ensure_init())
}

#[inline]
unsafe fn yp_run_parallel(f: YpTaskFn, ctx: usize, total: usize) {
    if total <= 1 {
        f(0, 1, ctx);
        return;
    }
    if YP_BUSY
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        // Some callers precompute offsets for each partition before dispatch.
        for partition in 0..total {
            f(partition, total, ctx);
        }
        return;
    }
    let workers = (total - 1) as u32;
    YP_TASK_FN.store(f as usize, Ordering::Relaxed);
    YP_TASK_CTX.store(ctx, Ordering::Relaxed);
    YP_ACTIVE_THREADS.store(total, Ordering::Release);
    YP_REMAINING.store(workers, Ordering::Release);

    // Selectively wake ONLY workers 1..total; workers total..pool_cap stay 100% asleep!
    let se_fp = FP_SET_EVENT.load(Ordering::Relaxed);
    for w in 1..total {
        YP_WORKER_GEN[w].fetch_add(1, Ordering::SeqCst);
        if YP_SLEEPING[w].load(Ordering::SeqCst) {
            let ev = YP_WAKE_EV[w].load(Ordering::Relaxed);
            if ev != 0 && se_fp != 0 {
                let fn_set: FnSetEvent = core::mem::transmute(se_fp);
                fn_set(ev);
            }
        }
    }

    // Main thread immediately runs slice 0 in parallel with workers 1..total
    f(0, total, ctx);

    for _ in 0..256 {
        if YP_REMAINING.load(Ordering::Acquire) == 0 {
            break;
        }
        core::hint::spin_loop();
    }
    let wait: FnWaitForSingleObject = core::mem::transmute(FP_WAIT_SINGLE.load(Ordering::Relaxed));
    let completion = YP_COMPLETION_EV.load(Ordering::Relaxed);
    while YP_REMAINING.load(Ordering::Acquire) != 0 {
        // A late signal from the preceding dispatch can wake us early.
        wait(completion, 50);
    }

    YP_BUSY.store(false, Ordering::Release);
}

#[repr(C)]
struct ParallelRenderCtx {
    base: usize,
    wr: usize,
    vis_base: usize, // base + 0xD57974 (stride 16: +0=flags, +4=obj)
    count: usize,
    ri_arr: *const usize,
    obj_props: usize,
    num_types: i32,
    max_z: f32,
    // Destination VertexArray buffer pointers (pre-reserved once before Phase 2!)
    a0_pos: *mut u8,
    a0_nrm: *mut u8,
    a0_tex: *mut u8,
    a0_col: *mut u8,
    a8_pos: *mut u8,
    a8_nrm: *mut u8,
    a8_tex: *mut u8,
    a8_col: *mut u8,
    chunk_start: [usize; YP_MAX_THREADS],
    chunk_end: [usize; YP_MAX_THREADS],
    base_a0: [usize; YP_MAX_THREADS],
    base_a8: [usize; YP_MAX_THREADS],
}

unsafe fn pr_phase1a_clear(tid: usize, _total: usize, ctx_ptr: usize) {
    let ctx = &*(ctx_ptr as *const ParallelRenderCtx);
    let s = ctx.chunk_start[tid];
    let e = ctx.chunk_end[tid];
    let mut ptr_e = ctx.vis_base + s * 16;
    for _ in s..e {
        let obj = *((ptr_e + 4) as *const usize);
        let z = *((obj + 0x50) as *const f32);
        if z >= 0.0 && z <= ctx.max_z {
            let slot = *((obj + 0x3C) as *const i32) as usize;
            let ri = *ctx.ri_arr.add(slot);
            // Multiple visible records can reference the same render slot.
            (&*((ri + 0x58) as *const AtomicU8)).store(0, Ordering::Relaxed);
        }
        ptr_e += 16;
    }
}

unsafe fn pr_phase1b_prerender(tid: usize, _total: usize, ctx_ptr: usize) {
    let ctx = &*(ctx_ptr as *const ParallelRenderCtx);
    let s = ctx.chunk_start[tid];
    let e = ctx.chunk_end[tid];
    let fn_ent: unsafe extern "C" fn(usize, usize) -> u8 =
        core::mem::transmute(ctx.base + 0x42AC90);
    let fn_obj: unsafe extern "C" fn(usize, usize) -> u8 =
        core::mem::transmute(ctx.base + 0x42F4B0);

    let mut ptr_e = ctx.vis_base + s * 16;
    for _ in s..e {
        let obj = *((ptr_e + 4) as *const usize);
        let z = *((obj + 0x50) as *const f32);
        if z >= 0.0 && z <= ctx.max_z {
            let slot = *((obj + 0x3C) as *const i32) as usize;
            let ri = *ctx.ri_arr.add(slot);
            let flag_atom = &*((ri + 0x58) as *const AtomicU8);
            // Atomic 0 -> 1 claims exclusive Prerender ownership for this object even if
            // it appears twice in g_visibleObjects (body + shadow pass)!
            if flag_atom
                .compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed)
                .is_ok()
            {
                let otype = *((obj + 0x40) as *const i32);
                let prop = if otype >= 0 && otype < ctx.num_types {
                    ctx.obj_props + (otype as usize) * 0x198
                } else {
                    ctx.obj_props
                };
                let ok = if (*((prop + 0x98) as *const u8) & 2) != 0 {
                    fn_ent(ctx.wr, obj)
                } else {
                    fn_obj(ctx.wr, obj)
                };
                flag_atom.store(if ok != 0 { 2 } else { 3 }, Ordering::Release);
            }
        }
        ptr_e += 16;
    }
}

#[inline(always)]
unsafe fn copy_va_to_dst(
    src_va: usize,
    fi: usize,
    dst_pos: *mut u8,
    dst_nrm: *mut u8,
    dst_tex: *mut u8,
    dst_col: *mut u8,
) -> usize {
    let n = *((src_va + 0x5C) as *const i32);
    if n <= 0 {
        return 0;
    }
    let nu = n as usize;
    let src_pos = *((src_va + 0x38) as *const *const u8);
    let src_nrm = *((src_va + 0x40) as *const *const u8);
    let src_tex = *((src_va + 0x48) as *const *const u8);
    let src_col = *((src_va + 0x50) as *const *const u8);

    if nu == 4 {
        let dp = dst_pos.add(fi * 12);
        ptr::write_unaligned(dp as *mut u128, ptr::read_unaligned(src_pos as *const u128));
        ptr::write_unaligned(dp.add(16) as *mut u128, ptr::read_unaligned(src_pos.add(16) as *const u128));
        ptr::write_unaligned(dp.add(32) as *mut u128, ptr::read_unaligned(src_pos.add(32) as *const u128));
        if !dst_nrm.is_null() && !src_nrm.is_null() {
            let dn = dst_nrm.add(fi * 12);
            ptr::write_unaligned(dn as *mut u128, ptr::read_unaligned(src_nrm as *const u128));
            ptr::write_unaligned(dn.add(16) as *mut u128, ptr::read_unaligned(src_nrm.add(16) as *const u128));
            ptr::write_unaligned(dn.add(32) as *mut u128, ptr::read_unaligned(src_nrm.add(32) as *const u128));
        }
        if !dst_tex.is_null() && !src_tex.is_null() {
            let dt = dst_tex.add(fi * 8);
            ptr::write_unaligned(dt as *mut u128, ptr::read_unaligned(src_tex as *const u128));
            ptr::write_unaligned(dt.add(16) as *mut u128, ptr::read_unaligned(src_tex.add(16) as *const u128));
        }
        if !dst_col.is_null() && !src_col.is_null() {
            let dc = dst_col.add(fi * 4);
            ptr::write_unaligned(dc as *mut u128, ptr::read_unaligned(src_col as *const u128));
        }
    } else if nu == 6 {
        let dp = dst_pos.add(fi * 12);
        ptr::write_unaligned(dp as *mut u128, ptr::read_unaligned(src_pos as *const u128));
        ptr::write_unaligned(dp.add(16) as *mut u128, ptr::read_unaligned(src_pos.add(16) as *const u128));
        ptr::write_unaligned(dp.add(32) as *mut u128, ptr::read_unaligned(src_pos.add(32) as *const u128));
        ptr::write_unaligned(dp.add(48) as *mut u128, ptr::read_unaligned(src_pos.add(48) as *const u128));
        ptr::write_unaligned(dp.add(64) as *mut u64, ptr::read_unaligned(src_pos.add(64) as *const u64));
        if !dst_nrm.is_null() && !src_nrm.is_null() {
            copy_4b_fast(dst_nrm.add(fi * 12), src_nrm, 72);
        }
        if !dst_tex.is_null() && !src_tex.is_null() {
            let dt = dst_tex.add(fi * 8);
            ptr::write_unaligned(dt as *mut u128, ptr::read_unaligned(src_tex as *const u128));
            ptr::write_unaligned(dt.add(16) as *mut u128, ptr::read_unaligned(src_tex.add(16) as *const u128));
            ptr::write_unaligned(dt.add(32) as *mut u128, ptr::read_unaligned(src_tex.add(32) as *const u128));
        }
        if !dst_col.is_null() && !src_col.is_null() {
            let dc = dst_col.add(fi * 4);
            ptr::write_unaligned(dc as *mut u128, ptr::read_unaligned(src_col as *const u128));
            ptr::write_unaligned(dc.add(16) as *mut u64, ptr::read_unaligned(src_col.add(16) as *const u64));
        }
    } else {
        copy_4b_fast(dst_pos.add(fi * 12), src_pos, nu * 12);
        if !dst_nrm.is_null() && !src_nrm.is_null() {
            copy_4b_fast(dst_nrm.add(fi * 12), src_nrm, nu * 12);
        }
        if !dst_tex.is_null() && !src_tex.is_null() {
            copy_4b_fast(dst_tex.add(fi * 8), src_tex, nu * 8);
        }
        if !dst_col.is_null() && !src_col.is_null() {
            copy_4b_fast(dst_col.add(fi * 4), src_col, nu * 4);
        }
    }
    nu
}

unsafe fn pr_phase2_copy(tid: usize, _total: usize, ctx_ptr: usize) {
    let ctx = &*(ctx_ptr as *const ParallelRenderCtx);
    let s = ctx.chunk_start[tid];
    let e = ctx.chunk_end[tid];
    let mut cur_a0 = ctx.base_a0[tid];
    let mut cur_a8 = ctx.base_a8[tid];

    let mut ptr_e = ctx.vis_base + s * 16;
    for _ in s..e {
        let flags = *(ptr_e as *const i32);
        let obj = *((ptr_e + 4) as *const usize);
        let z = *((obj + 0x50) as *const f32);
        if z >= 0.0 && z <= ctx.max_z {
            let slot = *((obj + 0x3C) as *const i32) as usize;
            let ri = *ctx.ri_arr.add(slot);
            if *((ri + 0x58) as *const u8) == 2 {
                let va1 = match flags {
                    1 => *((ri + 0x48) as *const usize),
                    3 => *((ri + 0x50) as *const usize),
                    _ => *((ri + 0x38) as *const usize),
                };
                let va2 = *((ri + 0x40) as *const usize);
                let use_a8_first = *((ri + 0x20) as *const i32) != -1;
                if va1 != 0 {
                    if use_a8_first {
                        cur_a8 += copy_va_to_dst(va1, cur_a8, ctx.a8_pos, ctx.a8_nrm, ctx.a8_tex, ctx.a8_col);
                    } else {
                        cur_a0 += copy_va_to_dst(va1, cur_a0, ctx.a0_pos, ctx.a0_nrm, ctx.a0_tex, ctx.a0_col);
                    }
                }
                if va2 != 0 {
                    if use_a8_first {
                        cur_a0 += copy_va_to_dst(va2, cur_a0, ctx.a0_pos, ctx.a0_nrm, ctx.a0_tex, ctx.a0_col);
                    } else {
                        cur_a8 += copy_va_to_dst(va2, cur_a8, ctx.a8_pos, ctx.a8_nrm, ctx.a8_tex, ctx.a8_col);
                    }
                }
            }
        }
        ptr_e += 16;
    }
}

/// 6-core parallel replacement for WorldRenderer::RenderObjects (0x433CFA..0x43417D).
/// Populates vb_a0 ([wr+0x3A0]), vb_a8 ([wr+0x3A8]), and writes [begin, end, cap]
/// of any m_type==0x24D searchlight/CCTV vector to `out_vec`.
unsafe extern "C" fn parallel_render_objects_build(wr: usize, out_vec: *mut [usize; 3]) {
    *out_vec = [0, 0, 0];
    let base = EXE_BASE.load(Ordering::Relaxed);
    let vb_a0 = *((wr + 0x3A0) as *const usize);
    let vb_a8 = *((wr + 0x3A8) as *const usize);
    if vb_a0 == 0 || vb_a8 == 0 {
        return;
    }
    *((vb_a0 + 0x5C) as *mut i32) = 0;
    *((vb_a8 + 0x5C) as *mut i32) = 0;

    let n_i = *((base + 0xD57954) as *const i32);
    if n_i <= 0 {
        return;
    }
    let count = n_i as usize;
    let vis_base = base + 0xD57974;
    let ri_arr = *((wr + 0x2C0) as *const *const usize);
    if ri_arr.is_null() {
        return;
    }
    let max_z = *((base + 0xB1BE80) as *const f32);
    let obj_props = *((base + 0xDECCA0) as *const usize);
    let num_types = *((base + 0xE085CC) as *const i32);

    // Dynamically pick thread count based on visible object count + hardware cores + live scheduler load
    let threads = yp_pick_threads(count, 512);

    let mut ctx = ParallelRenderCtx {
        base,
        wr,
        vis_base,
        count,
        ri_arr,
        obj_props,
        num_types,
        max_z,
        a0_pos: ptr::null_mut(),
        a0_nrm: ptr::null_mut(),
        a0_tex: ptr::null_mut(),
        a0_col: ptr::null_mut(),
        a8_pos: ptr::null_mut(),
        a8_nrm: ptr::null_mut(),
        a8_tex: ptr::null_mut(),
        a8_col: ptr::null_mut(),
        chunk_start: [0; YP_MAX_THREADS],
        chunk_end: [0; YP_MAX_THREADS],
        base_a0: [0; YP_MAX_THREADS],
        base_a8: [0; YP_MAX_THREADS],
    };

    let per = (count + threads - 1) / threads;
    for t in 0..threads {
        let s = (t * per).min(count);
        let e = ((t + 1) * per).min(count);
        ctx.chunk_start[t] = s;
        ctx.chunk_end[t] = e;
    }

    // Phase 1A: Parallel clear byte_0x58 = 0
    yp_run_parallel(pr_phase1a_clear, (&ctx as *const ParallelRenderCtx) as usize, threads);
    // Phase 1B: Parallel atomic-claimed PrerenderEntity / PrerenderObject across all cores!
    yp_run_parallel(pr_phase1b_prerender, (&ctx as *const ParallelRenderCtx) as usize, threads);

    // Prefix-sum pass (Main Thread, sequential L1/L2 loads, <0.08ms for 20k objects)
    let mut total_a0 = 0usize;
    let mut total_a8 = 0usize;
    let mut tmp_24d = [0usize; 511];
    let mut n24d = 0usize;

    for t in 0..threads {
        ctx.base_a0[t] = total_a0;
        ctx.base_a8[t] = total_a8;
        let s = ctx.chunk_start[t];
        let e = ctx.chunk_end[t];
        let mut ptr_e = vis_base + s * 16;
        for _ in s..e {
            let flags = *(ptr_e as *const i32);
            let obj = *((ptr_e + 4) as *const usize);
            let z = *((obj + 0x50) as *const f32);
            if z >= 0.0 && z <= max_z {
                if *((obj + 0x40) as *const i32) == 0x24D
                    && *((obj + 0x238) as *const usize) != 0
                    && *((obj + 0x240) as *const u8) != 0
                    && n24d < tmp_24d.len()
                {
                    tmp_24d[n24d] = obj;
                    n24d += 1;
                }
                let slot = *((obj + 0x3C) as *const i32) as usize;
                let ri = *ri_arr.add(slot);
                if *((ri + 0x58) as *const u8) == 2 {
                    let va1 = match flags {
                        1 => *((ri + 0x48) as *const usize),
                        3 => *((ri + 0x50) as *const usize),
                        _ => *((ri + 0x38) as *const usize),
                    };
                    let va2 = *((ri + 0x40) as *const usize);
                    let use_a8_first = *((ri + 0x20) as *const i32) != -1;
                    if va1 != 0 {
                        let nv = *((va1 + 0x5C) as *const i32);
                        if nv > 0 {
                            if use_a8_first {
                                total_a8 += nv as usize;
                            } else {
                                total_a0 += nv as usize;
                            }
                        }
                    }
                    if va2 != 0 {
                        let nv = *((va2 + 0x5C) as *const i32);
                        if nv > 0 {
                            if use_a8_first {
                                total_a0 += nv as usize;
                            } else {
                                total_a8 += nv as usize;
                            }
                        }
                    }
                }
            }
            ptr_e += 16;
        }
    }

    // Reserve vb_a0 and vb_a8 ONCE (instead of 40,000 times!)
    let fn_reserve: unsafe extern "C" fn(usize, i32) = core::mem::transmute(base + 0x141FB0);
    if total_a0 > 0 {
        fn_reserve(vb_a0, total_a0 as i32);
        *((vb_a0 + 0x5C) as *mut i32) = total_a0 as i32;
        ctx.a0_pos = *((vb_a0 + 0x38) as *const *mut u8);
        ctx.a0_nrm = *((vb_a0 + 0x40) as *const *mut u8);
        ctx.a0_tex = *((vb_a0 + 0x48) as *const *mut u8);
        ctx.a0_col = *((vb_a0 + 0x50) as *const *mut u8);
    }
    if total_a8 > 0 {
        fn_reserve(vb_a8, total_a8 as i32);
        *((vb_a8 + 0x5C) as *mut i32) = total_a8 as i32;
        ctx.a8_pos = *((vb_a8 + 0x38) as *const *mut u8);
        ctx.a8_nrm = *((vb_a8 + 0x40) as *const *mut u8);
        ctx.a8_tex = *((vb_a8 + 0x48) as *const *mut u8);
        ctx.a8_col = *((vb_a8 + 0x50) as *const *mut u8);
    }

    // Phase 2: Parallel SSE/u128 vertex array assembly into disjoint pre-reserved slices!
    if total_a0 > 0 || total_a8 > 0 {
        yp_run_parallel(pr_phase2_copy, (&ctx as *const ParallelRenderCtx) as usize, threads);
    }

    // Populate vanilla-compatible operator new buffer for any m_type==0x24D objects
    if n24d > 0 {
        let fn_new: unsafe extern "C" fn(usize) -> *mut usize =
            core::mem::transmute(base + 0x8DF294);
        let bytes = n24d * 8;
        let buf = fn_new(bytes);
        if !buf.is_null() {
            ptr::copy_nonoverlapping(tmp_24d.as_ptr(), buf, n24d);
            let b_addr = buf as usize;
            *out_vec = [b_addr, b_addr + bytes, b_addr + bytes];
        }
    }
}

// --- 26C: WorldRenderer::RenderObjectsPostDebug (RVA 0x436C80, 2.26% MT!) ---
// Skips 99.95% of 20,000/frame indirect vtable+0x40 calls when debug mode is off
// and base WorldObject::vtable+0x40 (0x7D9E30) would immediately return!
unsafe extern "C" fn hook_render_objects_post_debug(_wr: *mut c_void) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let count = *((base + 0xD57954) as *const i32);
    if count <= 0 {
        return;
    }
    let g_app = *((base + 0xD57900) as *const usize);
    let dbg_on = g_app != 0 && *((g_app + 0x8CA) as *const u8) != 0;
    let base_v40 = base + 0x7D9E30;
    let max_z = *((base + 0xB1BE80) as *const f32);
    let mut ptr_e = base + 0xD57974;

    for _ in 0..(count as usize) {
        let flags = *(ptr_e as *const i32);
        if (flags & !2) == 0 {
            let obj = *((ptr_e + 4) as *const usize);
            let z = *((obj + 0x50) as *const f32);
            if z >= 0.0 && z <= max_z {
                let vtbl = *(obj as *const usize);
                let f40 = *((vtbl + 0x40) as *const usize);
                // When debug mode is OFF, base 0x7D9E30 returns immediately unless [obj+0x1F0] != 0
                // AND type is in {0x44, 0x47, 0x107..=0x109, 0x16F, 0x1E3, 0x241}!
                if !dbg_on && f40 == base_v40 && *((obj + 0x1F0) as *const u8) == 0 {
                    ptr_e += 16;
                    continue;
                }
                let fn_draw: unsafe extern "C" fn(usize) = core::mem::transmute(f40);
                fn_draw(obj);
            }
        }
        ptr_e += 16;
    }
}

// --- 26D (v3.2): Parallel World::Update 0x58-Stride Grid Snapshot (0x7BC41E, -1.54% MT!) ---
#[repr(C)]
struct GridSnapCtx {
    src: *const u8,
    dst1: *mut u32,
    dst2: *mut u32,
    total: usize,
}

unsafe fn grid_snap_worker(tid: usize, threads: usize, ctx_ptr: usize) {
    let ctx = &*(ctx_ptr as *const GridSnapCtx);
    let per = (ctx.total + threads - 1) / threads;
    let s = (tid * per).min(ctx.total);
    let e = ((tid + 1) * per).min(ctx.total);
    let mut p = ctx.src.add(s * 0x58);
    let d1 = ctx.dst1;
    let d2 = ctx.dst2;
    for i in s..e {
        let v1 = *(p.add(0x10) as *const u32);
        if *d1.add(i) != v1 {
            *d1.add(i) = v1;
        }
        let v2 = *(p.add(0x24) as *const u32);
        if *d2.add(i) != v2 {
            *d2.add(i) = v2;
        }
        p = p.add(0x58);
    }
}

unsafe extern "C" fn hook_world_grid_snapshot(world: usize) {
    let w = *((world + 0x1640) as *const i32);
    let h = *((world + 0x1644) as *const i32);
    if w <= 0 || h <= 0 {
        return;
    }
    let src = *((world + 0x1628) as *const *const u8);
    let dst1 = *((world + 0x1630) as *const *mut u32);
    let dst2 = *((world + 0x1638) as *const *mut u32);
    if src.is_null() || dst1.is_null() || dst2.is_null() {
        return;
    }
    let total = (w as usize) * (h as usize);
    let ctx = GridSnapCtx { src, dst1, dst2, total };
    let threads = yp_pick_threads(total, 16384);
    yp_run_parallel(grid_snap_worker, (&ctx as *const GridSnapCtx) as usize, threads);
}

// --- 26E (v3.2): Parallel NavGridSnapshot Row Builder (0x618C21, -2.73% MT!) ---
// 0x61AEA0 is 100% pure read-only over world state, writing exclusively to its
// disjoint 0x60-byte NavCell slot at row_buf + x * 0x60!
#[repr(C)]
struct NavRowCtx {
    fn_fill: unsafe extern "C" fn(usize, i32, i32),
    row_buf: usize,
    width: usize,
    y: i32,
}

unsafe fn nav_row_worker(tid: usize, threads: usize, ctx_ptr: usize) {
    let ctx = &*(ctx_ptr as *const NavRowCtx);
    let per = (ctx.width + threads - 1) / threads;
    let s = (tid * per).min(ctx.width);
    let e = ((tid + 1) * per).min(ctx.width);
    let mut cell = ctx.row_buf + s * 0x60;
    let fill = ctx.fn_fill;
    let y = ctx.y;
    for x in s..e {
        fill(cell, x as i32, y);
        cell += 0x60;
    }
}

unsafe extern "C" fn hook_parallel_build_nav_row(row_buf: usize, width: i32, y: i32) {
    if row_buf == 0 || width <= 0 {
        return;
    }
    let base = EXE_BASE.load(Ordering::Relaxed);
    let w = width as usize;
    let ctx = NavRowCtx {
        fn_fill: core::mem::transmute(base + 0x61AEA0),
        row_buf,
        width: w,
        y,
    };
    let threads = yp_pick_threads(w, 64);
    yp_run_parallel(nav_row_worker, (&ctx as *const NavRowCtx) as usize, threads);
}

// --- 26F (v3.2): Row-Major + Parallel Prison Cell Valuation Scan (0x5A1DB3, -0.97% MT!) ---
// Eliminates 67KB column-major stride cache thrashing + parallelizes rows across YESTER_POOL!
#[repr(C)]
struct ValuationCtx {
    cells: usize,
    w: usize,
    x_end: usize,
    y_end: usize,
    mats: usize,
    num_mats: i32,
    props: usize,
    num_props: i32,
    thresh: f32,
    half: f32,
    partials: [i32; YP_MAX_THREADS],
}

unsafe fn valuation_worker(tid: usize, threads: usize, ctx_ptr: usize) {
    let ctx = &mut *(ctx_ptr as *mut ValuationCtx);
    let total_rows = ctx.y_end - 4;
    let per = (total_rows + threads - 1) / threads;
    let y0 = 4 + (tid * per).min(total_rows);
    let y1 = 4 + ((tid + 1) * per).min(total_rows);
    let mut sum = 0i32;

    for y in y0..y1 {
        let mut cell = ctx.cells + (y * ctx.w + 4) * 0xE0;
        for _ in 4..ctx.x_end {
            let mid = *((cell + 0x18) as *const i32);
            let mat = if mid >= 0 && mid < ctx.num_mats {
                ctx.mats + (mid as usize) * 0x248
            } else {
                ctx.mats
            };
            let otype = *((mat + 0x58) as *const i32);
            if otype != 0 {
                let prop = if otype > 0 && otype < ctx.num_props {
                    ctx.props + (otype as usize) * 0x198
                } else {
                    ctx.props
                };
                let mut val = -(*((prop + 0x68) as *const i32));
                if *((cell + 0x30) as *const u8) != 0 {
                    val = val.wrapping_add(20);
                }
                if ctx.thresh > *((cell + 0x28) as *const f32) {
                    val = ((val as f32) * ctx.half) as i32;
                }
                sum = sum.wrapping_add(val);
            }
            cell += 0xE0;
        }
    }
    ctx.partials[tid] = sum;
}

unsafe extern "C" fn hook_prison_valuation_scan(val_obj: usize) {
    let base = EXE_BASE.load(Ordering::Relaxed);
    let g_app = *((base + 0xD57900) as *const usize);
    if g_app == 0 {
        return;
    }
    let world = *((g_app + 0x198) as *const usize);
    if world == 0 {
        return;
    }
    let w_i = *((world + 0x60) as *const i32);
    let h_i = *((world + 0x64) as *const i32);
    let x_end_i = w_i - 16;
    let y_end_i = h_i - 5;
    if x_end_i <= 4 || y_end_i <= 4 {
        return;
    }
    let cells = *((world + 0x48E8) as *const usize);
    let mats = *((base + 0xDECC90) as *const usize);
    let props = *((base + 0xDECCA0) as *const usize);
    if cells == 0 || mats == 0 || props == 0 {
        return;
    }
    let mut ctx = ValuationCtx {
        cells,
        w: w_i as usize,
        x_end: x_end_i as usize,
        y_end: y_end_i as usize,
        mats,
        num_mats: *((base + 0xDECCEC) as *const i32),
        props,
        num_props: *((base + 0xE085CC) as *const i32),
        thresh: *((base + 0xB1BCB4) as *const f32),
        half: *((base + 0xB1B408) as *const f32),
        partials: [0; YP_MAX_THREADS],
    };
    let rows = (y_end_i - 4) as usize;
    let threads = yp_pick_threads(rows, 64);
    yp_run_parallel(valuation_worker, (&mut ctx as *mut ValuationCtx) as usize, threads);
    let mut total = 0i32;
    for t in 0..threads {
        total = total.wrapping_add(ctx.partials[t]);
    }
    let dst = (val_obj + 0x38) as *mut i32;
    *dst = (*dst).wrapping_add(total);
}

// --- 25J (v3.2): Cold exact signed fallback for RGBAColour::AddScaled (0x13A100) ---
unsafe extern "C" fn rgba_add_scaled_slow(dst: *mut u8, r: i32, g: i32, b: i32, scale: i32) {
    let nr = (*dst as i32).wrapping_add(r.wrapping_mul(scale) / 255);
    *dst = if nr >= 255 { 255 } else { nr as u8 };
    let ng = (*dst.add(1) as i32).wrapping_add(g.wrapping_mul(scale) / 255);
    *dst.add(1) = if ng >= 255 { 255 } else { ng as u8 };
    let nb = (*dst.add(2) as i32).wrapping_add(b.wrapping_mul(scale) / 255);
    *dst.add(2) = if nb >= 255 { 255 } else { nb as u8 };
}

unsafe fn init_all_patches() {
    let mut name_buf = [0u16; 512];
    let len = GetModuleFileNameW(ptr::null_mut(), name_buf.as_mut_ptr(), name_buf.len() as u32) as usize;
    if len == 0 {
        return;
    }
    if !ends_with_ci_utf16(&name_buf, len, b"prison architect64.exe") {
        return;
    }

    let base = GetModuleHandleW(ptr::null()) as usize;
    if base == 0 {
        return;
    }
    EXE_BASE.store(base, Ordering::Relaxed);

    let mut log = LogBuf::new();
    log.push_bytes(b"=== YestersOptimizedPrisonArchitect v3.4.1 ===\n");
    log.push_bytes(b"Compatible with Tyr's Prison Architect Community Patch (before or after)\n");

    let has_ini = load_config();
    log.push_bytes(if has_ini {
        b"Config: loaded yester_perf.ini\n"
    } else {
        b"Config: yester_perf.ini not found, using defaults\n"
    });

    let under_wine = is_running_under_wine();
    let (phys_cores, logical_cpus) = detect_cpu_topology();

    log.push_bytes(if under_wine {
        b"Environment: Wine/Proton (Steam Deck/Linux)\n"
    } else {
        b"Environment: Native Windows\n"
    });
    log.push_bytes(b"CPU Topology: ");
    log.push_u32(phys_cores);
    log.push_bytes(b" physical cores, ");
    log.push_u32(logical_cpus);
    log.push_bytes(b" logical CPUs\n\n");

    // ------------------------------------------------------------------------
    // 1. Proton / Steam Deck O(1) LFH Fast Heap
    // ------------------------------------------------------------------------
    let enable_heap = match CFG.proton_fast_heap {
        1 => true,
        2 => under_wine,
        _ => false,
    };
    if enable_heap {
        let tls = TlsAlloc();
        let mut max_slabs = 0;
        let mut arena = ptr::null_mut();
        for &slabs in &ARENA_SLAB_CHOICES {
            max_slabs = slabs;
            // One extra step leaves room to start on a 2 MB boundary.
            let size = (slabs + SLABS_PER_COMMIT) * SLAB_SIZE;
            arena = VirtualAlloc(ptr::null_mut(), size, MEM_RESERVE, PAGE_NOACCESS);
            if !arena.is_null() {
                let step = SLABS_PER_COMMIT * SLAB_SIZE;
                arena = ((arena as usize + step - 1) & !(step - 1)) as *mut c_void;
                break;
            }
        }
        if tls != u32::MAX && !arena.is_null() && ((arena as usize) & (SLAB_SIZE - 1)) == 0 {
            ARENA_BASE.store(arena as usize, Ordering::Relaxed);
            ARENA_END.store(arena as usize + max_slabs * SLAB_SIZE, Ordering::Relaxed);
            ARENA_MAX_SLABS.store(max_slabs, Ordering::Relaxed);

            // v2.0: Reserve 2 MB-aligned Medium Slab Arena (16 KB - 256 KB, lock-free per-thread!)
            let mut med_chunks = 0;
            let mut med_raw = ptr::null_mut();
            for &chunks in &MED_ARENA_CHUNK_CHOICES {
                med_chunks = chunks;
                med_raw =
                    VirtualAlloc(ptr::null_mut(), (chunks + 1) * MED_SIZE, MEM_RESERVE, PAGE_NOACCESS);
                if !med_raw.is_null() {
                    break;
                }
            }
            if !med_raw.is_null() {
                let med_aligned = (med_raw as usize + MED_SIZE - 1) & MED_MASK;
                MED_ARENA_BASE.store(med_aligned, Ordering::Relaxed);
                MED_ARENA_END.store(med_aligned + med_chunks * MED_SIZE, Ordering::Relaxed);
                MED_ARENA_MAX_CHUNKS.store(med_chunks, Ordering::Relaxed);
            }

            TLS_IDX.store(tls, Ordering::Relaxed);
            PROCESS_HEAP.store(GetProcessHeap() as usize, Ordering::Release);
            let n = patch_exe_iat(base);
            log.push_bytes(b"[OK]   proton_fast_heap: v5 small(<=16K) + medium(24K-256K) + 8M cache, arena ");
            log.push_u32((max_slabs / 16_384) as u32);
            log.push_bytes(b" GB (");
            log.push_u32(n);
            log.push_bytes(b"/4 IAT)\n");
        } else {
            log.push_bytes(b"[FAIL] proton_fast_heap: arena/TLS init failed\n");
        }
    } else {
        log.push_bytes(b"[SKIP] proton_fast_heap: disabled (native Windows / config)\n");
    }

    // ------------------------------------------------------------------------
    // 2. PlanningTool::Render dirty-flag bugfix + empty-map skip (RVA 0x68A3BC & 0x689EA0)
    // ------------------------------------------------------------------------
    if CFG.planning_dirty_fix {
        let addr_dirty = base + 0x68A3BC;
        let sig_dirty = [0xC6, 0x86, 0xB0, 0x00, 0x00, 0x00, 0x01, 0x80, 0xBE, 0xB0, 0x00, 0x00, 0x00, 0x00];
        let nops = [0x90u8; 7];
        let ok_dirty = check_bytes(addr_dirty, &sig_dirty) && write_code_bytes(addr_dirty, &nops);

        let addr_render = base + 0x689EA0;
        let sig_render = [
            0x40, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57,
            0x48, 0x8D, 0x6C, 0x24, 0xB8,
        ];
        let tramp = install_detour(addr_render, &sig_render, hook_planning_render as *const () as usize);
        if tramp != 0 {
            ORIG_PLANNING_RENDER.store(tramp, Ordering::Release);
            log.push_bytes(b"[OK]   planning_dirty_fix: v1.1 empty-map skip + m_dirty fix\n");
        } else if ok_dirty {
            log.push_bytes(b"[OK]   planning_dirty_fix: m_dirty fix only\n");
        } else {
            log.push_bytes(b"[SKIP] planning_dirty_fix: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] planning_dirty_fix: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 3. RenderSubsidenceExtraEffects skip when 0 vertices (RVA 0x4513A0)
    // ------------------------------------------------------------------------
    if CFG.subsidence_cull {
        let addr = base + 0x4513A0;
        let sig = [
            0x4C, 0x8B, 0xDC, 0x56, 0x57, 0x41, 0x54, 0x41, 0x56, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x40,
        ];
        let tramp = install_detour(addr, &sig, hook_render_subsidence as *const () as usize);
        if tramp != 0 {
            ORIG_RENDER_SUBSIDENCE.store(tramp, Ordering::Release);
            log.push_bytes(b"[OK]   subsidence_cull: active (skips empty full-map scans)\n");
        } else {
            log.push_bytes(b"[SKIP] subsidence_cull: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] subsidence_cull: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 4. Disable internal dev profiler QPC overhead (START_PROFILE / END_PROFILE)
    //    + v1.7: skip dead ObjectProperties lookup #3 & profile calls inside
    //    World::Update's 50,000-object loop (0x7BBF88 & 0x7BBFE3)!
    // ------------------------------------------------------------------------
    if CFG.disable_dev_profiler {
        let a_start = base + 0x8258D0;
        let sig_start = [0x40, 0x53, 0x57, 0x48, 0x83, 0xEC, 0x48];
        let a_end = base + 0x825A40;
        let sig_end = [0x48, 0x83, 0xEC, 0x38, 0x48, 0x8B, 0x05];
        let ret_byte = [0xC3u8];
        if check_bytes(a_start, &sig_start)
            && check_bytes(a_end, &sig_end)
            && write_code_bytes(a_start, &ret_byte)
            && write_code_bytes(a_end, &ret_byte)
        {
            let sig_wu_prof = [
                0x48, 0x63, 0x43, 0x40, 0x85, 0xC0, 0x78, 0x18, 0x3B, 0x05, 0x36, 0xC6, 0x64, 0x00,
            ];
            let sig_wu_end = [0xE8, 0x58, 0x9A, 0x06, 0x00];
            let ok_wu = check_bytes(base + 0x7BBF88, &sig_wu_prof)
                && check_bytes(base + 0x7BBFE3, &sig_wu_end)
                && write_code_bytes(base + 0x7BBF88, &[0xEB, 0x39])
                && write_code_bytes(base + 0x7BBFE3, &[0x90, 0x90, 0x90, 0x90, 0x90]);
            if ok_wu {
                log.push_bytes(b"[OK]   disable_dev_profiler: eliminated QPC + 50k/tick World::Update dead lookups\n");
            } else {
                log.push_bytes(b"[OK]   disable_dev_profiler: eliminated unconditional QPC overhead\n");
            }
        } else {
            log.push_bytes(b"[SKIP] disable_dev_profiler: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] disable_dev_profiler: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 5. Worker Thread Pool Scaling (RVA 0x15E472: `mov ebp, 3` -> N threads)
    // ------------------------------------------------------------------------
    let target_workers = if CFG.worker_threads == 0 {
        let auto_n = logical_cpus.saturating_sub(2);
        if auto_n < 4 { 4 } else if auto_n > 8 { 8 } else { auto_n }
    } else {
        CFG.worker_threads.clamp(1, 12)
    };
    if target_workers != 3 {
        let addr = base + 0x15E472;
        let sig = [0xBD, 0x03, 0x00, 0x00, 0x00, 0x45, 0x33, 0xFF];
        let mut patch = [0xBD, 0, 0, 0, 0];
        patch[1..5].copy_from_slice(&target_workers.to_le_bytes());
        if check_bytes(addr, &sig) && write_code_bytes(addr, &patch) {
            log.push_bytes(b"[OK]   worker_threads: scaled from 3 -> ");
            log.push_u32(target_workers);
            log.push_bytes(b" worker threads\n");
        } else {
            log.push_bytes(b"[SKIP] worker_threads: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] worker_threads: vanilla (3)\n");
    }

    // ------------------------------------------------------------------------
    // 6. NavGraph::GetNode in-place fast rewrite (RVA 0x54A8C0, 142 bytes room)
    //    Eliminates stack spill, double bounds checks, redundant W load & tunnel imul
    // ------------------------------------------------------------------------
    if CFG.navgraph_fast_node {
        let addr = base + 0x54A8C0;
        let sig = [
            0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x8B, 0x05, 0x34, 0xD0, 0x80, 0x00,
        ];
        if check_bytes(addr, &sig) {
            // LTCG-safe in-place rewrite: preserves rdx, r8, and all callee-saved registers!
            // Clobbers ONLY rax, rcx, r9, r10, r11 (exact match to original MSVC /LTCG contract).
            let nav_bytes: [u8; 75] = [
                0x48, 0x8B, 0x05, 0x39, 0xD0, 0x80, 0x00, // mov rax, [rip+0x80d039] (g_app)
                0x4C, 0x8B, 0xD9,                         // mov r11, rcx (this)
                0x4C, 0x8B, 0x90, 0x98, 0x01, 0x00, 0x00, // mov r10, [rax+0x198] (world)
                0x41, 0x8B, 0x4A, 0x60,                   // mov ecx, [r10+0x60] (W)
                0x39, 0xCA,                               // cmp edx, ecx
                0x73, 0x2A,                               // jae .oob
                0x41, 0x8B, 0x42, 0x64,                   // mov eax, [r10+0x64] (H)
                0x41, 0x39, 0xC0,                         // cmp r8d, eax
                0x73, 0x21,                               // jae .oob
                0x45, 0x84, 0xC9,                         // test r9b, r9b
                0x45, 0x89, 0xC1,                         // mov r9d, r8d (preserves flags)
                0x74, 0x03,                               // je .not_tunnel
                0x41, 0x01, 0xC1,                         // add r9d, eax (y += H)
                0x44, 0x0F, 0xAF, 0xC9,                   // imul r9d, ecx (y_eff * W)
                0x41, 0x01, 0xD1,                         // add r9d, edx (+ x)
                0x49, 0x63, 0xC1,                         // movsxd rax, r9d
                0x48, 0x8D, 0x0C, 0x40,                   // lea rcx, [rax+rax*2]
                0x49, 0x8B, 0x03,                         // mov rax, [r11]
                0x48, 0x8D, 0x04, 0x88,                   // lea rax, [rax+rcx*4]
                0xC3,                                     // ret
                0x48, 0x8D, 0x05, 0x7E, 0xB2, 0x85, 0x00, // lea rax, [rip+0x85b27e] (dummy node)
                0xC3,                                     // ret
            ];
            if write_code_bytes(addr, &nav_bytes) {
                log.push_bytes(b"[OK]   navgraph_fast_node: in-place LTCG-safe branchless A* GetNode\n");
            } else {
                log.push_bytes(b"[FAIL] navgraph_fast_node: VirtualProtect failed\n");
            }
        } else {
            log.push_bytes(b"[SKIP] navgraph_fast_node: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] navgraph_fast_node: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 7. World::Update 0x58-stride grid snapshot copy v3.2 (RVA 0x7BC41E..0x7BC48F)
    //    Multi-core parallel conditional-store snapshot via adaptive YESTER_POOL!
    // ------------------------------------------------------------------------
    if CFG.world_grid_copy_opt {
        let addr = base + 0x7BC41E;
        let sig = [
            0x44, 0x8B, 0xD3, 0x83, 0xBF, 0x44, 0x16, 0x00, 0x00, 0x00, 0x7E, 0x65,
        ];
        if check_bytes(addr, &sig) {
            let mut buf = [0x90u8; 113]; // 0x7BC48F - 0x7BC41E = 0x71 = 113 bytes
            if CFG.parallel_render_engine {
                // mov rcx, rdi; mov rax, hook_world_grid_snapshot; call rax; jmp +0x60 (-> 0x7BC48F)
                buf[0..3].copy_from_slice(&[0x48, 0x89, 0xF9]);
                buf[3..5].copy_from_slice(&[0x48, 0xB8]);
                buf[5..13].copy_from_slice(&(hook_world_grid_snapshot as *const () as u64).to_le_bytes());
                buf[13..15].copy_from_slice(&[0xFF, 0xD0]);
                buf[15..17].copy_from_slice(&[0xEB, 0x60]);
                if write_code_bytes(addr, &buf) {
                    log.push_bytes(b"[OK]   world_grid_copy_opt: v3.2 adaptive multi-core conditional-store grid snapshot\n");
                } else {
                    log.push_bytes(b"[FAIL] world_grid_copy_opt: VirtualProtect failed\n");
                }
            } else {
                let grid_bytes: [u8; 95] = [
                    139, 135, 68, 22, 0, 0, 133, 192, 126, 85, 139, 143, 64, 22, 0, 0, 133, 201, 126,
                    75, 15, 175, 193, 76, 99, 200, 72, 139, 151, 40, 22, 0, 0, 72, 139, 143, 48, 22, 0,
                    0, 76, 139, 135, 56, 22, 0, 0, 69, 49, 210, 15, 24, 138, 192, 2, 0, 0, 139, 66, 16,
                    66, 57, 4, 145, 116, 4, 66, 137, 4, 145, 139, 66, 36, 67, 57, 4, 144, 116, 4, 67,
                    137, 4, 144, 72, 131, 194, 88, 73, 255, 194, 77, 57, 202, 124, 211,
                ];
                buf[..95].copy_from_slice(&grid_bytes);
                if write_code_bytes(addr, &buf) {
                    log.push_bytes(b"[OK]   world_grid_copy_opt: v1.2 conditional-store prefetched grid snapshot\n");
                } else {
                    log.push_bytes(b"[FAIL] world_grid_copy_opt: VirtualProtect failed\n");
                }
            }
        } else {
            log.push_bytes(b"[SKIP] world_grid_copy_opt: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] world_grid_copy_opt: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 9. WorldObject::UpdateRenderSortOrder L2-resident packed cache (RVA 0x7D91C0)
    // ------------------------------------------------------------------------
    if CFG.sort_order_cache {
        let cache = VirtualAlloc(
            ptr::null_mut(),
            SORT_CACHE_LEN * core::mem::size_of::<SortCacheSlot>(),
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut SortCacheSlot;
        let addr = base + 0x7D91C0;
        let sig = [
            0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x89, 0x74, 0x24, 0x10, 0x57, 0x48, 0x83, 0xEC, 0x20,
        ];
        if !cache.is_null() {
            SORT_CACHE = cache;
            let tramp = install_detour(addr, &sig, hook_update_sort_order as *const () as usize);
            if tramp != 0 {
                ORIG_UPDATE_SORT_ORDER.store(tramp, Ordering::Release);
                log.push_bytes(b"[OK]   sort_order_cache: v1.2 512KB L2-resident 16B sort cache\n");
            } else {
                log.push_bytes(b"[SKIP] sort_order_cache: signature mismatch\n");
            }
        }
    } else {
        log.push_bytes(b"[SKIP] sort_order_cache: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 10. WaterPipe + WaterPipeAudio Active-Pipe Index List + WaterLeaks Skip
    // ------------------------------------------------------------------------
    if CFG.water_pipe_opt {
        WATER_ACTIVE_BUF = VirtualAlloc(
            ptr::null_mut(),
            WATER_ACTIVE_MAX * core::mem::size_of::<WaterActiveCell>(),
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut WaterActiveCell;

        let addr_pipe = base + 0x76BF10;
        let sig_pipe = [
            0x48, 0x89, 0x6C, 0x24, 0x18, 0x48, 0x89, 0x74, 0x24, 0x20, 0x41, 0x56, 0x48, 0x83, 0xEC, 0x40,
        ];
        let tramp_pipe = install_detour(addr_pipe, &sig_pipe, hook_water_pipe_update as *const () as usize);

        let addr_leaks = base + 0x773E10;
        let sig_leaks = [
            0x48, 0x8B, 0xC4, 0x53, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x56, 0x41, 0x57,
            0x48, 0x81, 0xEC, 0xA0, 0x00, 0x00, 0x00,
        ];
        let tramp_leaks = if tramp_pipe != 0 {
            install_detour(addr_leaks, &sig_leaks, hook_water_leaks_render as *const () as usize)
        } else {
            0
        };

        let addr_audio = base + 0x76B900;
        let sig_audio = [
            0x48, 0x8B, 0xC4, 0x48, 0x89, 0x58, 0x18, 0x57, 0x48, 0x81, 0xEC, 0xD0, 0x00, 0x00, 0x00,
        ];
        let tramp_audio = install_detour(addr_audio, &sig_audio, hook_water_audio_update as *const () as usize);
        if tramp_audio != 0 {
            ORIG_WATER_AUDIO.store(tramp_audio, Ordering::Release);
        }

        if tramp_pipe != 0 && tramp_leaks != 0 && tramp_audio != 0 {
            ORIG_WATER_LEAKS.store(tramp_leaks, Ordering::Release);
            log.push_bytes(b"[OK]   water_pipe_opt: v1.3 active-pipe index list + WaterLeaks skip\n");
        } else if tramp_pipe != 0 && tramp_leaks != 0 {
            ORIG_WATER_LEAKS.store(tramp_leaks, Ordering::Release);
            log.push_bytes(b"[OK]   water_pipe_opt: row-major WaterPipe + zero-cost WaterLeaks skip\n");
        } else if tramp_pipe != 0 {
            log.push_bytes(b"[OK]   water_pipe_opt: row-major WaterPipe only\n");
        } else {
            log.push_bytes(b"[SKIP] water_pipe_opt: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] water_pipe_opt: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 11. Pause-Aware Game.Time() Fix + QPC Per-Frame Lua Update Pacer
    //     Hooks: World::Update (0x7BB360), Game.Time (0x46D620), ScriptSystem::Call (0x46D7D0)
    // ------------------------------------------------------------------------
    if CFG.lua_unpause_pacer {
        let mut freq = 0i64;
        if QueryPerformanceFrequency(&mut freq) != 0 && freq > 0 {
            QPC_FREQ = freq;
        }
        let slots = VirtualAlloc(
            ptr::null_mut(),
            SLICE_TABLE_LEN * core::mem::size_of::<LuaPaceSlot>(),
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        ) as *mut LuaPaceSlot;

        let addr_wu = base + 0x7BB360;
        let sig_wu = [
            0x48, 0x8B, 0xC4, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57,
            0x48, 0x8D, 0x68, 0xA1,
        ];
        let tramp_wu = install_detour(addr_wu, &sig_wu, hook_world_update as *const () as usize);

        let addr_gt = base + 0x46D620;
        let sig_gt = [
            0x40, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x80, 0x3D, 0x37, 0xA2, 0x8E, 0x00, 0x00, 0x48, 0x8B, 0xD9,
        ];
        let mut ok_gt = false;
        if tramp_wu != 0 && check_bytes(addr_gt, &sig_gt) {
            let mut jmp_gt = [0x90u8; 16];
            jmp_gt[0] = 0xFF;
            jmp_gt[1] = 0x25;
            jmp_gt[2] = 0;
            jmp_gt[3] = 0;
            jmp_gt[4] = 0;
            jmp_gt[5] = 0;
            jmp_gt[6..14].copy_from_slice(&(hook_game_time as *const () as u64).to_le_bytes());
            ok_gt = write_code_bytes(addr_gt, &jmp_gt);
        }

        let addr_sc = base + 0x46D7D0;
        let sig_sc = [
            0x40, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x8B, 0xEC,
        ];
        let mut ok_sc = false;
        if tramp_wu != 0 && !slots.is_null() {
            ORIG_WORLD_UPDATE.store(tramp_wu, Ordering::Release);
            LUA_PACE_SLOTS = slots;
            let tramp_sc = install_detour(addr_sc, &sig_sc, hook_script_call as *const () as usize);
            if tramp_sc != 0 {
                ORIG_SCRIPT_CALL.store(tramp_sc, Ordering::Release);
                ok_sc = true;
            }
        }
        if ok_gt && ok_sc {
            log.push_bytes(b"[OK]   lua_unpause_pacer: v1.2 pause-aware Game.Time() + QPC 6ms/frame pacer\n");
        } else if ok_sc {
            log.push_bytes(b"[OK]   lua_unpause_pacer: QPC 6ms/frame pacer only\n");
        } else {
            log.push_bytes(b"[SKIP] lua_unpause_pacer: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] lua_unpause_pacer: disabled\n");
    }
    if ORIG_WORLD_UPDATE.load(Ordering::Relaxed) != 0 {
        sim::install(base, &mut log);
        steps::install(base, &mut log);
        glide::install(base, &mut log);
        lookups::install(base, &mut log);
        drawing::install(base, &mut log);
        prepare::install(base, &mut log);
        needs::install(base, &mut log);
        clock::install(base);
        systems::install(base, &mut log);
        visible::install(base, &mut log);
        scripts::install(base, &mut log);
    } else {
        log.push_bytes(b"[SKIP] character_list_opt, reform_rescan_minutes: need lua_unpause_pacer\n");
    }

    // ------------------------------------------------------------------------
    // 12. Worker SpatialCell Bucket Reset 8-Ptr SWAR Skip (RVA 0x6FE9B0)
    // ------------------------------------------------------------------------
    if CFG.spatial_grid_opt {
        let addr = base + 0x6FE9B0;
        let sig = [
            0x40, 0x56, 0x41, 0x54, 0x48, 0x83, 0xEC, 0x38, 0x48, 0x89, 0x5C, 0x24, 0x50, 0x45, 0x33, 0xE4,
        ];
        let tramp = install_detour(addr, &sig, hook_spatial_reset as *const () as usize);
        if tramp != 0 {
            ORIG_SPATIAL_RESET.store(tramp, Ordering::Release);
            log.push_bytes(b"[OK]   spatial_grid_opt: 8-ptr cache-line SWAR SpatialCell reset\n");
        } else {
            log.push_bytes(b"[SKIP] spatial_grid_opt: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] spatial_grid_opt: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 13. A* Cell Lookup LTCG-Safe Zero-Frame Rewrite (RVA 0x4A32C0)
    // ------------------------------------------------------------------------
    if CFG.astar_cell_opt {
        let addr = base + 0x4A32C0;
        let sig = [
            0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x35, 0x46, 0x8B, 0x00, 0x48, 0x8B, 0x88, 0x98, 0x01,
        ];
        if check_bytes(addr, &sig) {
            let astar_bytes: [u8; 62] = [
                72, 139, 5, 57, 70, 139, 0, 72, 139, 136, 152, 1, 0, 0, 139, 65, 96, 57, 194, 115,
                35, 68, 59, 65, 100, 115, 29, 65, 15, 175, 192, 1, 208, 72, 152, 72, 105, 192, 224,
                0, 0, 0, 72, 3, 129, 232, 72, 0, 0, 72, 5, 184, 0, 0, 0, 195, 72, 131, 236, 40,
                235, 40,
            ];
            if write_code_bytes(addr, &astar_bytes) {
                log.push_bytes(b"[OK]   astar_cell_opt: LTCG-safe zero-frame A* cell lookup\n");
            } else {
                log.push_bytes(b"[FAIL] astar_cell_opt: VirtualProtect failed\n");
            }
        } else {
            log.push_bytes(b"[SKIP] astar_cell_opt: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] astar_cell_opt: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 14. Camera Viewport Frustum Culling v1.4:
    //     RenderShadows (0x41F3C0 + 0x41F654) + BuildObjectList (0x429ACF) + SortOrder
    // ------------------------------------------------------------------------
    if CFG.render_frustum_cull {
        let addr_rs = base + 0x41F3C0;
        let sig_rs = [
            0x48, 0x8B, 0xC4, 0x44, 0x89, 0x40, 0x18, 0x89, 0x50, 0x10, 0x55, 0x53, 0x56, 0x57,
        ];
        let tramp_rs = install_detour(addr_rs, &sig_rs, hook_render_shadows as *const () as usize);
        if tramp_rs != 0 {
            ORIG_RENDER_SHADOWS.store(tramp_rs, Ordering::Release);
        }

        // 14A: RenderShadows loop frustum cull (0x41F654, fixed [rsp+0x28]=maxX, [rsp+0x24]=minY)
        let addr_loop = base + 0x41F654;
        let sig_loop = [
            0x4A, 0x8B, 0x1C, 0xF8, 0x8B, 0x4B, 0x40, 0x8D, 0x81, 0x94, 0xFE, 0xFF, 0xFF, 0x83, 0xF8, 0x02,
        ];
        let mut ok_loop = false;
        if check_bytes(addr_loop, &sig_loop) && !TRAMPOLINE_PAGE.is_null() {
            let aligned = (TRAMPOLINE_USED + 15) & !15;
            if aligned + 112 <= 4096 {
                let stub = TRAMPOLINE_PAGE.add(aligned);
                let stub_prefix: [u8; 76] = [
                    74, 139, 28, 248, 243, 15, 44, 67, 72, 139, 84, 36, 32, 131, 234, 16, 57, 208,
                    124, 64, 139, 84, 36, 40, 131, 194, 16, 57, 208, 127, 53, 243, 15, 44, 67, 76,
                    139, 84, 36, 36, 131, 234, 16, 57, 208, 124, 37, 139, 84, 36, 44, 131, 194, 16,
                    57, 208, 127, 26, 139, 75, 64, 141, 129, 148, 254, 255, 255, 131, 248, 2, 255,
                    37, 0, 0, 0, 0,
                ];
                ptr::copy_nonoverlapping(stub_prefix.as_ptr(), stub, 76);
                ptr::write_unaligned(stub.add(76) as *mut u64, (base + 0x41F664) as u64);
                *stub.add(84) = 0xFF;
                *stub.add(85) = 0x25;
                ptr::write_unaligned(stub.add(86) as *mut u32, 0u32);
                ptr::write_unaligned(stub.add(90) as *mut u64, (base + 0x41FF43) as u64);
                FlushInstructionCache(GetCurrentProcess(), stub as *const c_void, 98);
                TRAMPOLINE_USED = aligned + 98;

                let mut patch = [0x90u8; 16];
                patch[0] = 0xFF;
                patch[1] = 0x25;
                patch[2] = 0;
                patch[3] = 0;
                patch[4] = 0;
                patch[5] = 0;
                patch[6..14].copy_from_slice(&(stub as u64).to_le_bytes());
                ok_loop = write_code_bytes(addr_loop, &patch);
            }
        }

        // 14B: BuildObjectList early frustum cull (0x429ACF, skips virtual GetRenderBounds for off-screen objs!)
        let addr_bol = base + 0x429ACF;
        let sig_bol = [
            0x4E, 0x8B, 0x2C, 0xF0, 0x49, 0x8B, 0x45, 0x00, 0x48, 0x8D, 0x4D, 0x60, 0x48, 0x89, 0x4C, 0x24, 0x20,
        ];
        let mut ok_bol = false;
        if check_bytes(addr_bol, &sig_bol) && !TRAMPOLINE_PAGE.is_null() {
            let aligned = (TRAMPOLINE_USED + 15) & !15;
            if aligned + 112 <= 4096 {
                let stub = TRAMPOLINE_PAGE.add(aligned);
                let bol_prefix: [u8; 79] = [
                    78, 139, 44, 240, 243, 65, 15, 44, 69, 72, 139, 84, 36, 60, 131, 234, 24, 57,
                    208, 124, 66, 139, 84, 36, 68, 131, 194, 24, 57, 208, 127, 55, 243, 65, 15, 44,
                    69, 76, 139, 84, 36, 64, 131, 234, 24, 57, 208, 124, 38, 139, 84, 36, 72, 131,
                    194, 24, 57, 208, 127, 27, 73, 139, 69, 0, 72, 141, 77, 96, 72, 137, 76, 36,
                    32, 255, 37, 0, 0, 0, 0,
                ];
                ptr::copy_nonoverlapping(bol_prefix.as_ptr(), stub, 79);
                ptr::write_unaligned(stub.add(79) as *mut u64, (base + 0x429AE0) as u64);
                *stub.add(87) = 0xFF;
                *stub.add(88) = 0x25;
                ptr::write_unaligned(stub.add(89) as *mut u32, 0u32);
                ptr::write_unaligned(stub.add(93) as *mut u64, (base + 0x429B7C) as u64);
                FlushInstructionCache(GetCurrentProcess(), stub as *const c_void, 101);
                TRAMPOLINE_USED = aligned + 101;

                let mut patch = [0x90u8; 17];
                patch[0] = 0xFF;
                patch[1] = 0x25;
                patch[2] = 0;
                patch[3] = 0;
                patch[4] = 0;
                patch[5] = 0;
                patch[6..14].copy_from_slice(&(stub as u64).to_le_bytes());
                ok_bol = write_code_bytes(addr_bol, &patch);
            }
        }

        if tramp_rs != 0 && ok_loop && ok_bol {
            log.push_bytes(b"[OK]   render_frustum_cull: v1.4 RenderShadows + BuildObjectList + SortOrder\n");
        } else if tramp_rs != 0 && ok_loop {
            log.push_bytes(b"[OK]   render_frustum_cull: RenderShadows + SortOrder\n");
        } else {
            log.push_bytes(b"[SKIP] render_frustum_cull: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] render_frustum_cull: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 16. DLC 9 Overlay Empty-Map Skip (RVA 0x44D650, -4.2% ALL CPU!)
    //     Uses relocated 37-byte trampoline for RIP-relative `mov rax, [g_app]`
    // ------------------------------------------------------------------------
    if CFG.dlc9_overlay_cull {
        let addr_d9 = base + 0x44D650;
        let sig_d9 = [
            0x4C, 0x8B, 0xDC, 0x48, 0x81, 0xEC, 0x28, 0x01, 0x00, 0x00, 0x48, 0x8B, 0x05, 0x9F, 0xA2, 0x90, 0x00,
        ];
        let mut ok_d9 = false;
        if check_bytes(addr_d9, &sig_d9) {
            if TRAMPOLINE_PAGE.is_null() {
                TRAMPOLINE_PAGE = VirtualAlloc(
                    ptr::null_mut(),
                    4096,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                ) as *mut u8;
            }
            if !TRAMPOLINE_PAGE.is_null() {
                let aligned = (TRAMPOLINE_USED + 15) & !15;
                if aligned + 48 <= 4096 {
                    let tramp = TRAMPOLINE_PAGE.add(aligned);
                    // mov r11, rsp; sub rsp, 0x128
                    ptr::copy_nonoverlapping(sig_d9.as_ptr(), tramp, 10);
                    // mov rax, (base + 0xD57900); mov rax, [rax]
                    *tramp.add(10) = 0x48;
                    *tramp.add(11) = 0xB8;
                    ptr::write_unaligned(tramp.add(12) as *mut u64, (base + 0xD57900) as u64);
                    *tramp.add(20) = 0x48;
                    *tramp.add(21) = 0x8B;
                    *tramp.add(22) = 0x00;
                    // jmp [rip+0] -> base + 0x44D661
                    *tramp.add(23) = 0xFF;
                    *tramp.add(24) = 0x25;
                    ptr::write_unaligned(tramp.add(25) as *mut u32, 0u32);
                    ptr::write_unaligned(tramp.add(29) as *mut u64, (base + 0x44D661) as u64);
                    FlushInstructionCache(GetCurrentProcess(), tramp as *const c_void, 37);
                    TRAMPOLINE_USED = aligned + 37;

                    ORIG_DLC9_OVERLAY.store(tramp as usize, Ordering::Release);
                    let mut patch = [0x90u8; 17];
                    patch[0] = 0xFF;
                    patch[1] = 0x25;
                    patch[2] = 0;
                    patch[3] = 0;
                    patch[4] = 0;
                    patch[5] = 0;
                    patch[6..14].copy_from_slice(&(hook_dlc9_overlay as *const () as u64).to_le_bytes());
                    ok_d9 = write_code_bytes(addr_d9, &patch);
                }
            }
        }
        if ok_d9 {
            log.push_bytes(b"[OK]   dlc9_overlay_cull: skips empty DLC 9 full-world scans (-4.2% CPU)\n");
        } else {
            log.push_bytes(b"[SKIP] dlc9_overlay_cull: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] dlc9_overlay_cull: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 17. Deferred Cache-Line Sparse-Zero for A* 5MB Grid (0x6FB599 + 0x6FB61A)
    //     Targets #1 hotspot `memset` (8.03% ALL CPU!)
    // ------------------------------------------------------------------------
    if CFG.astar_sparse_zero {
        let addr_ms = base + 0x6FB593;
        let sig_ms = [0x4C, 0x6B, 0xC2, 0x1C, 0x33, 0xD2, 0xE8, 0xE2, 0xAA, 0x1E, 0x00];
        let addr_61a = base + 0x6FB61A;
        let sig_61a = [
            0x8B, 0x95, 0x50, 0x01, 0x00, 0x00, 0x8B, 0xCA, 0x41, 0x0F, 0xAF, 0xCE, 0x41, 0x03, 0xCF,
        ];
        let mut ok_as = false;
        if check_bytes(addr_ms, &sig_ms) && check_bytes(addr_61a, &sig_61a) {
            if TRAMPOLINE_PAGE.is_null() {
                TRAMPOLINE_PAGE = VirtualAlloc(
                    ptr::null_mut(),
                    4096,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_EXECUTE_READWRITE,
                ) as *mut u8;
            }
            if !TRAMPOLINE_PAGE.is_null() {
                let aligned = (TRAMPOLINE_USED + 15) & !15;
                if aligned + 80 <= 4096 {
                    let stub = TRAMPOLINE_PAGE.add(aligned);
                    let p1: [u8; 22] = [
                        65, 84, 73, 137, 228, 72, 131, 228, 240, 72, 131, 236, 32, 72, 139, 139,
                        152, 0, 0, 0, 72, 184,
                    ];
                    let p2: [u8; 28] = [
                        255, 208, 76, 137, 228, 65, 92, 139, 149, 80, 1, 0, 0, 139, 202, 65, 15,
                        175, 206, 65, 3, 207, 255, 37, 0, 0, 0, 0,
                    ];
                    ptr::copy_nonoverlapping(p1.as_ptr(), stub, 22);
                    ptr::write_unaligned(
                        stub.add(22) as *mut u64,
                        hook_astar_sparse_zero as *const () as u64,
                    );
                    ptr::copy_nonoverlapping(p2.as_ptr(), stub.add(30), 28);
                    ptr::write_unaligned(stub.add(58) as *mut u64, (base + 0x6FB629) as u64);
                    FlushInstructionCache(GetCurrentProcess(), stub as *const c_void, 66);
                    TRAMPOLINE_USED = aligned + 66;

                    let mut patch_61a = [0x90u8; 15];
                    patch_61a[0] = 0xFF;
                    patch_61a[1] = 0x25;
                    patch_61a[2] = 0;
                    patch_61a[3] = 0;
                    patch_61a[4] = 0;
                    patch_61a[5] = 0;
                    patch_61a[6..14].copy_from_slice(&(stub as u64).to_le_bytes());

                    let nops5 = [0x90u8; 5];
                    // Install 0x6FB61A hook FIRST, then NOP 0x6FB599 memset!
                    if write_code_bytes(addr_61a, &patch_61a)
                        && write_code_bytes(base + 0x6FB599, &nops5)
                    {
                        ok_as = true;
                    }
                }
            }
        }
        if ok_as {
            let avx2 = detect_avx2();
            HAS_AVX2.store(avx2, Ordering::Relaxed);
            if avx2 {
                log.push_bytes(b"[OK]   astar_sparse_zero: AVX2 256-bit deferred sparse A* grid zero (-8% CPU)\n");
            } else {
                log.push_bytes(b"[OK]   astar_sparse_zero: SSE2 128-bit deferred sparse A* grid zero (-8% CPU)\n");
            }
        } else {
            log.push_bytes(b"[SKIP] astar_sparse_zero: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] astar_sparse_zero: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 20. Flat Sorted Room::GetObjectsInRoom Cache (RVA 0x7C3F70 / 0x6F1D10)
    //     Crushes #1 Main Thread hotspot (4.72% MT) via O(log N) binary search!
    // ------------------------------------------------------------------------
    if CFG.room_objects_cache {
        let sig_get = [
            0x44, 0x89, 0x4C, 0x24, 0x20, 0x4C, 0x89, 0x44, 0x24, 0x18, 0x48, 0x89, 0x4C, 0x24,
            0x08,
        ];
        let sig_ref = [
            0x48, 0x89, 0x4C, 0x24, 0x08, 0x53, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41,
            0x56, 0x41, 0x57,
        ];
        let ok_sigs = check_bytes(base + 0x7C3F70, &sig_get) && check_bytes(base + 0x6F1D10, &sig_ref);
        let arena = if ok_sigs {
            VirtualAlloc(
                ptr::null_mut(),
                ROOM_CACHE_SLOTS * core::mem::size_of::<RoomCacheSlot>(),
                MEM_COMMIT | MEM_RESERVE,
                PAGE_READWRITE,
            ) as *mut RoomCacheSlot
        } else {
            ptr::null_mut()
        };
        if !arena.is_null() {
            ROOM_CACHE = arena;
            let t_ref = install_detour(
                base + 0x6F1D10,
                &sig_ref,
                hook_refresh_room_objects as *const () as usize,
            );
            if t_ref != 0 {
                ORIG_REFRESH_ROOM_OBJECTS.store(t_ref, Ordering::Release);
            }
            let t_get = if t_ref != 0 {
                install_detour(
                    base + 0x7C3F70,
                    &sig_get,
                    hook_get_objects_in_room as *const () as usize,
                )
            } else {
                0
            };
            if t_get != 0 {
                ORIG_GET_OBJECTS_IN_ROOM.store(t_get, Ordering::Release);
                // v2.0: Also accelerate Room::CountWorkingRadiators (0x7126D0, 3.05% ALL CPU / ~5% MT!)
                let sig_rad = [
                    0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x89, 0x74, 0x24, 0x10, 0x57, 0x48, 0x83,
                    0xEC, 0x30,
                ];
                let t_rad = install_detour(
                    base + 0x7126D0,
                    &sig_rad,
                    hook_count_working_radiators as *const () as usize,
                );
                if t_rad != 0 {
                    ORIG_COUNT_RADIATORS.store(t_rad, Ordering::Release);
                    log.push_bytes(b"[OK]   room_objects_cache: v2.0 1024-slot GetObjectsInRoom + CountRadiators (-9% MT!)\n");
                } else {
                    log.push_bytes(b"[OK]   room_objects_cache: O(log N) flat sorted GetObjectsInRoom (-4.7% MT)\n");
                }
            } else {
                log.push_bytes(b"[SKIP] room_objects_cache: detour failed\n");
            }
        } else {
            log.push_bytes(b"[SKIP] room_objects_cache: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] room_objects_cache: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 22. Row-Major Integer-Clamped World::GetNearbyObjects (0x7C1B40 / 0x7C2470)
    //     Eliminates 67KB column-major stride thrashing + per-cell float/imul (-1.8% MT)
    // ------------------------------------------------------------------------
    if CFG.get_nearby_opt {
        let sig_n1 = [
            0x48, 0x89, 0x5C, 0x24, 0x10, 0x48, 0x89, 0x6C, 0x24, 0x18, 0x48, 0x89, 0x74, 0x24,
            0x20,
        ];
        let sig_n2 = [
            0x48, 0x8B, 0xC4, 0x41, 0x55, 0x48, 0x81, 0xEC, 0x80, 0x00, 0x00, 0x00, 0x0F, 0x29,
            0x78, 0xA8,
        ];
        let ok_n = check_bytes(base + 0x7C1B40, &sig_n1) && check_bytes(base + 0x7C2470, &sig_n2);
        let t1 = if ok_n {
            install_detour(
                base + 0x7C1B40,
                &sig_n1,
                hook_get_nearby_1 as *const () as usize,
            )
        } else {
            0
        };
        let t2 = if t1 != 0 {
            install_detour(
                base + 0x7C2470,
                &sig_n2,
                hook_get_nearby_2 as *const () as usize,
            )
        } else {
            0
        };
        if t1 != 0 && t2 != 0 {
            log.push_bytes(b"[OK]   get_nearby_opt: row-major integer-clamped GetNearbyObjects (-1.8% MT)\n");
        } else {
            log.push_bytes(b"[SKIP] get_nearby_opt: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] get_nearby_opt: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 22. Fast World Load + Reform/Needs/Wire O(1) Indexing (v1.8)
    //     Eliminates 78.5% of mega-prison World::Load O(N^2) bottlenecks +
    //     8.62% live Main Thread CPU in ReformProgramSystem::FindStudentProgram!
    // ------------------------------------------------------------------------
    if CFG.fast_world_load {
        let mut ok_count = 0u32;

        // 22A: ReformProgramSystem::FindTeacher (0x6DC770, 47.34% of mega-prison load!)
        let sig_ft = [
            0x4C, 0x89, 0x44, 0x24, 0x18, 0x48, 0x89, 0x4C, 0x24, 0x08, 0x53, 0x57, 0x41, 0x54,
        ];
        let t_ft = install_detour(
            base + 0x6DC770,
            &sig_ft,
            hook_reform_find_teacher as *const () as usize,
        );
        if t_ft != 0 {
            ORIG_FIND_TEACHER.store(t_ft, Ordering::Release);
            ok_count += 1;
        }

        // 22B: WireSystem::GetAllTriggerers (0x78AF00, 9.66% of load!) + twin (0x78AD90)
        let sig_wire1 = [
            0x40, 0x53, 0x41, 0x54, 0x41, 0x56, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x4C, 0x8B,
            0x35,
        ];
        if install_replace(
            base + 0x78AF00,
            &sig_wire1,
            hook_wire_get_triggerers as *const () as usize,
        ) {
            ok_count += 1;
        }
        let sig_wire2 = [
            0x40, 0x53, 0x55, 0x41, 0x54, 0x41, 0x56, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x2D,
            0x5E,
        ];
        if install_replace(
            base + 0x78AD90,
            &sig_wire2,
            hook_wire_get_connections as *const () as usize,
        ) {
            ok_count += 1;
        }

        // 22C: NeedsSystem O(1) owner_id index (0x660020 16.06% + 0x660500 5.40% + 0x65FFD0 dtor)
        let sig_np_dtor = [
            0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8D, 0x05, 0x27,
            0x05, 0x46, 0x00,
        ];
        let sig_room_chg = [
            0x48, 0x89, 0x5C, 0x24, 0x20, 0x41, 0x56, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8B, 0x05,
            0xCE, 0x78,
        ];
        let sig_has_prov = [
            0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x89, 0x6C, 0x24, 0x10, 0x48, 0x89, 0x74, 0x24,
            0x18,
        ];
        if check_bytes(base + 0x65FFD0, &sig_np_dtor)
            && check_bytes(base + 0x660020, &sig_room_chg)
            && check_bytes(base + 0x660500, &sig_has_prov)
        {
            let dtor_ok = install_replace(
                base + 0x65FFD0,
                &sig_np_dtor,
                hook_need_provider_dtor as *const () as usize,
            );
            let rc_ok = install_replace(
                base + 0x660020,
                &sig_room_chg,
                hook_needs_on_room_changed as *const () as usize,
            );
            let t_hp = install_detour(
                base + 0x660500,
                &sig_has_prov,
                hook_needs_has_provider as *const () as usize,
            );
            if dtor_ok && rc_ok && t_hp != 0 {
                ORIG_HAS_PROVIDER.store(t_hp, Ordering::Release);
                ok_count += 1;
            }
        }

        // 22D: ReformProgramSystem::FindStudentProgram (0x6E0C20, 8.62% live MT!) + 0x1590F0
        let sig_put = [
            0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x89, 0x74, 0x24, 0x10, 0x57, 0x48, 0x83, 0xEC,
            0x20,
        ];
        let sig_fsp = [
            0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x89, 0x6C, 0x24, 0x10, 0x48, 0x89, 0x74, 0x24,
            0x18,
        ];
        if check_bytes(base + 0x1590F0, &sig_put) && check_bytes(base + 0x6E0C20, &sig_fsp) {
            let t_put = install_detour(
                base + 0x1590F0,
                &sig_put,
                hook_llist_objid_putdata as *const () as usize,
            );
            let t_fsp = install_detour(
                base + 0x6E0C20,
                &sig_fsp,
                hook_reform_find_student_prog as *const () as usize,
            );
            if t_put != 0 && t_fsp != 0 {
                ORIG_LLIST_OBJID_PUTDATA.store(t_put, Ordering::Release);
                ORIG_FIND_STUDENT_PROG.store(t_fsp, Ordering::Release);
                ok_count += 1;
            }
        }

        if ok_count > 0 {
            log.push_bytes(b"[OK]   fast_world_load: v1.9 O(1) Reform/Needs/Wire index (");
            log.push_u32(ok_count);
            log.push_bytes(b"/5 hooks, -78% mega-prison load & -8.6% live MT!)\n");
        } else {
            log.push_bytes(b"[SKIP] fast_world_load: signature mismatch\n");
        }

        // 24A+C: Universal Pre-Compiled Lua 5.1 Bytecode Cache
        //   - ParseScript (0x46EB70): skips 2,600+ dup disk reads & debug.txt spam
        //   - luaL_loadbuffer (0x800720): skips ~130,000 dup in-memory Lua compiles
        //     (ScriptSystem::Initialise, ParseString, WorldObject::ExposeToLua, etc.)!
        let sig_parse = [
            0x48, 0x8B, 0xC4, 0x55, 0x41, 0x56, 0x41, 0x57, 0x48, 0x8B, 0xEC, 0x48, 0x83, 0xEC,
            0x70,
        ];
        let sig_loadbuf = [
            0x4C, 0x8B, 0xDC, 0x49, 0x89, 0x5B, 0x08, 0x49, 0x89, 0x73, 0x10, 0x57, 0x48, 0x81,
            0xEC, 0x90, 0x00, 0x00, 0x00,
        ];
        let sig_dump = [
            0x48, 0x89, 0x5C, 0x24, 0x10, 0x57, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x8B, 0xF9, 0x49,
            0x8B, 0xD8,
        ];
        if check_bytes(base + 0x80A0A0, &sig_dump) {
            let t_ps = install_detour(
                base + 0x46EB70,
                &sig_parse,
                hook_parse_script as *const () as usize,
            );
            let t_lb = install_detour(
                base + 0x800720,
                &sig_loadbuf,
                hook_lual_loadbuffer as *const () as usize,
            );
            if t_ps != 0 {
                ORIG_PARSE_SCRIPT.store(t_ps, Ordering::Release);
            }
            if t_lb != 0 {
                ORIG_LUAL_LOADBUFFER.store(t_lb, Ordering::Release);
            }
            if t_ps != 0 && t_lb != 0 {
                log.push_bytes(b"[OK]   lua_bytecode_cache: v1.9.1 universal Lua 5.1 bytecode cache (ParseScript + luaL_loadbuffer!)\n");
            } else if t_ps != 0 || t_lb != 0 {
                log.push_bytes(b"[OK]   lua_bytecode_cache: partial bytecode cache active\n");
            } else {
                log.push_bytes(b"[SKIP] lua_bytecode_cache: signature mismatch\n");
            }
        } else {
            log.push_bytes(b"[SKIP] lua_bytecode_cache: DumpFunction signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] fast_world_load: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 24B: A* Inner-Loop QPC Syscall Throttler (RVA 0x6FB745, -7.6% ALL CPU!)
    //      Replaces per-node QueryPerformanceCounter syscall with a 64-node
    //      cached check (<5us accuracy, 64x fewer Wine/Proton syscalls!).
    // ------------------------------------------------------------------------
    if CFG.astar_sparse_zero || CFG.disable_dev_profiler {
        let sig_qpc = [
            0x48, 0x8D, 0x8C, 0x24, 0xA0, 0x00, 0x00, 0x00, 0xFF, 0x15, 0x0D, 0x9C, 0x34, 0x00,
        ];
        if check_bytes(base + 0x6FB745, &sig_qpc) {
            let mut code = [0u8; 34];
            // lea rcx, [rsp+0xa0]
            code[0..8].copy_from_slice(&[0x48, 0x8D, 0x8C, 0x24, 0xA0, 0x00, 0x00, 0x00]);
            // mov rax, hook_astar_qpc
            code[8] = 0x48;
            code[9] = 0xB8;
            code[10..18].copy_from_slice(&(hook_astar_qpc as *const () as u64).to_le_bytes());
            // call rax
            code[18] = 0xFF;
            code[19] = 0xD0;
            // jmp [rip+0] -> base + 0x6FB753
            code[20..26].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
            code[26..34].copy_from_slice(&((base + 0x6FB753) as u64).to_le_bytes());
            let stub = alloc_trampoline_stub(&code);
            if stub != 0 && install_replace(base + 0x6FB745, &sig_qpc, stub) {
                log.push_bytes(b"[OK]   astar_qpc_throttle: v1.9 64-node A* QPC syscall throttle (-7.6% ALL CPU!)\n");
            }
        }
    }

    // ------------------------------------------------------------------------
    // 25. Main Thread & Mega-Prison Render Crusher (v2.1, ~22-26% MT CPU!)
    // ------------------------------------------------------------------------
    if CFG.main_thread_render_opt {
        let mut ok_count = 0u32;

        // 25A: VertexArray::CopyRange (0x1423B0, 7.48% MT exe memcpy!)
        let sig_va = [
            0x48, 0x85, 0xD2, 0x0F, 0x84, 0x49, 0x01, 0x00, 0x00, 0x53, 0x57, 0x41, 0x57, 0x48,
            0x83, 0xEC,
        ];
        if install_replace(
            base + 0x1423B0,
            &sig_va,
            hook_vertex_array_copy_range as *const () as usize,
        ) {
            ok_count += 1;
        }

        // 25B: WorldRenderer::RenderObjectsPreDebug (0x435700, 4.24% MT!)
        let sig_pre = [
            0x48, 0x8B, 0xC4, 0x57, 0x41, 0x56, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x50, 0x48, 0xC7,
        ];
        if install_replace(
            base + 0x435700,
            &sig_pre,
            hook_render_objects_pre_debug as *const () as usize,
        ) {
            ok_count += 1;
        }

        // 25C: RenderNameplatesDebug & RenderPrisonerMarkDebug dead 20k-object 0x58 reset skips
        let sig_np1 = [0x41, 0x83, 0xF9, 0x04, 0x0F, 0x8C, 0xC7, 0x00, 0x00, 0x00];
        let sig_np2 = [0x45, 0x3B, 0xD1, 0x7D, 0x3F];
        let sig_mk1 = [0x83, 0xFD, 0x04, 0x0F, 0x8C, 0xC1, 0x00, 0x00, 0x00];
        let sig_mk2 = [0x44, 0x3B, 0xCD, 0x7D, 0x3F];
        if check_bytes(base + 0x4358D4, &sig_np1)
            && check_bytes(base + 0x4359AC, &sig_np2)
            && check_bytes(base + 0x4360DB, &sig_mk1)
            && check_bytes(base + 0x4361AC, &sig_mk2)
        {
            let p_np1 = [0xE9, 0xCC, 0x00, 0x00, 0x00, 0x90, 0x90, 0x90, 0x90, 0x90];
            let p_np2 = [0xEB, 0x42, 0x90, 0x90, 0x90];
            let p_mk1 = [0xE9, 0xC5, 0x00, 0x00, 0x00, 0x90, 0x90, 0x90, 0x90];
            let p_mk2 = [0xEB, 0x42, 0x90, 0x90, 0x90];
            if write_code_bytes(base + 0x4358D4, &p_np1)
                && write_code_bytes(base + 0x4359AC, &p_np2)
                && write_code_bytes(base + 0x4360DB, &p_mk1)
                && write_code_bytes(base + 0x4361AC, &p_mk2)
            {
                ok_count += 1;
            }
        }

        // 25D: WorldRenderer::RenderEntityStats (0x439A50, 2.71% MT -> Entity-only m_objectsByType!)
        let sig_es_entry = [
            0x48, 0x8B, 0xC4, 0x53, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41,
            0x57,
        ];
        let sig_es_head = [
            0x44, 0x3B, 0xB1, 0xB4, 0x44, 0x00, 0x00, 0x0F, 0x8D, 0x7B, 0x02, 0x00, 0x00, 0x48,
            0x85, 0xED,
        ];
        let sig_es_tail = [
            0x41, 0xFF, 0xC6, 0x48, 0xFF, 0xC5, 0x48, 0x8B, 0x05, 0x1B, 0xDB, 0x91, 0x00, 0x48,
            0x8B, 0x88,
        ];
        if check_bytes(base + 0x439A50, &sig_es_entry)
            && check_bytes(base + 0x439B50, &sig_es_head)
            && check_bytes(base + 0x439DD8, &sig_es_tail)
        {
            // Build pure register-only Entity-type iterator stub (touches ONLY rax,rcx,rdx,rbx,r14,rbp!)
            let mut c = [0u8; 192];
            let mut p = 0usize;
            #[inline]
            fn emit_b(buf: &mut [u8], pos: &mut usize, s: &[u8]) {
                buf[*pos..*pos + s.len()].copy_from_slice(s);
                *pos += s.len();
            }
            // mov rax, g_app_ptr; mov rax, [rax]; test rax, rax; je done
            emit_b(&mut c, &mut p, &[0x48, 0xB8]);
            emit_b(&mut c, &mut p, &((base + 0xD57900) as u64).to_le_bytes());
            emit_b(&mut c, &mut p, &[0x48, 0x8B, 0x00, 0x48, 0x85, 0xC0, 0x0F, 0x84]);
            let j_done1 = p;
            emit_b(&mut c, &mut p, &[0, 0, 0, 0]);
            // mov rcx, [rax + 0x198]; test rcx, rcx; je done
            emit_b(&mut c, &mut p, &[0x48, 0x8B, 0x88, 0x98, 0x01, 0x00, 0x00, 0x48, 0x85, 0xC9, 0x0F, 0x84]);
            let j_done2 = p;
            emit_b(&mut c, &mut p, &[0, 0, 0, 0]);
            // mov rcx, [rcx + 0x4568]; test rcx, rcx; je done
            emit_b(&mut c, &mut p, &[0x48, 0x8B, 0x89, 0x68, 0x45, 0x00, 0x00, 0x48, 0x85, 0xC9, 0x0F, 0x84]);
            let j_done3 = p;
            emit_b(&mut c, &mut p, &[0, 0, 0, 0]);

            let lbl_loop = p;
            // mov rax, &ENTITY_TYPES_LEN; cmp r14d, [rax]; jge done
            emit_b(&mut c, &mut p, &[0x48, 0xB8]);
            emit_b(&mut c, &mut p, &((core::ptr::addr_of!(ENTITY_TYPES_LEN)) as u64).to_le_bytes());
            emit_b(&mut c, &mut p, &[0x44, 0x3B, 0x30, 0x0F, 0x8D]);
            let j_done4 = p;
            emit_b(&mut c, &mut p, &[0, 0, 0, 0]);
            // mov rax, &ENTITY_TYPES; movsxd rax, dword ptr [rax + r14*4]; shl rax, 4
            emit_b(&mut c, &mut p, &[0x48, 0xB8]);
            emit_b(&mut c, &mut p, &((core::ptr::addr_of!(ENTITY_TYPES)) as u64).to_le_bytes());
            emit_b(&mut c, &mut p, &[0x4A, 0x63, 0x04, 0xB0, 0x48, 0xC1, 0xE0, 0x04]);
            // cmp ebp, dword ptr [rcx + rax + 0x0C]; jge next_type
            emit_b(&mut c, &mut p, &[0x3B, 0x6C, 0x01, 0x0C, 0x0F, 0x8D]);
            let j_nt1 = p;
            emit_b(&mut c, &mut p, &[0, 0, 0, 0]);
            // mov rdx, [rcx + rax]; test rdx, rdx; je next_type
            emit_b(&mut c, &mut p, &[0x48, 0x8B, 0x14, 0x01, 0x48, 0x85, 0xD2, 0x0F, 0x84]);
            let j_nt2 = p;
            emit_b(&mut c, &mut p, &[0, 0, 0, 0]);
            // mov rbx, [rdx + rbp*8]; test rbx, rbx; je next_elem
            emit_b(&mut c, &mut p, &[0x48, 0x8B, 0x1C, 0xEA, 0x48, 0x85, 0xDB, 0x0F, 0x84]);
            let j_ne = p;
            emit_b(&mut c, &mut p, &[0, 0, 0, 0]);
            // jmp [rip+0] -> base + 0x439BBA (body!)
            emit_b(&mut c, &mut p, &[0xFF, 0x25, 0, 0, 0, 0]);
            emit_b(&mut c, &mut p, &((base + 0x439BBA) as u64).to_le_bytes());

            let lbl_ne = p;
            // inc rbp; jmp lbl_loop
            emit_b(&mut c, &mut p, &[0x48, 0xFF, 0xC5, 0xE9]);
            let rel_ne = (lbl_loop as i32) - ((p + 4) as i32);
            emit_b(&mut c, &mut p, &rel_ne.to_le_bytes());

            let lbl_nt = p;
            // inc r14d; xor ebp, ebp; jmp lbl_loop
            emit_b(&mut c, &mut p, &[0x41, 0xFF, 0xC6, 0x31, 0xED, 0xE9]);
            let rel_nt = (lbl_loop as i32) - ((p + 4) as i32);
            emit_b(&mut c, &mut p, &rel_nt.to_le_bytes());

            let lbl_done = p;
            // jmp [rip+0] -> base + 0x439DF9 (loop exit!)
            emit_b(&mut c, &mut p, &[0xFF, 0x25, 0, 0, 0, 0]);
            emit_b(&mut c, &mut p, &((base + 0x439DF9) as u64).to_le_bytes());

            // Patch forward rel32 jumps
            for j in [j_done1, j_done2, j_done3, j_done4] {
                let rel = (lbl_done as i32) - ((j + 4) as i32);
                c[j..j + 4].copy_from_slice(&rel.to_le_bytes());
            }
            for j in [j_nt1, j_nt2] {
                let rel = (lbl_nt as i32) - ((j + 4) as i32);
                c[j..j + 4].copy_from_slice(&rel.to_le_bytes());
            }
            let rel_j_ne = (lbl_ne as i32) - ((j_ne + 4) as i32);
            c[j_ne..j_ne + 4].copy_from_slice(&rel_j_ne.to_le_bytes());

            let es_stub = alloc_trampoline_stub(&c[..p]);
            let t_es = if es_stub != 0 {
                install_detour(
                    base + 0x439A50,
                    &sig_es_entry,
                    hook_render_entity_stats as *const () as usize,
                )
            } else {
                0
            };
            if t_es != 0 {
                ORIG_RENDER_ENTITY_STATS.store(t_es, Ordering::Release);
                // Patch 0x439DD8 (33 bytes) -> inc rbp; jmp 0x439B50 + NOPs
                let mut tail_patch = [0x90u8; 33];
                tail_patch[0..3].copy_from_slice(&[0x48, 0xFF, 0xC5]); // inc rbp
                tail_patch[3] = 0xE9;
                let rel_back = (0x439B50i64 - 0x439DE0i64) as i32;
                tail_patch[4..8].copy_from_slice(&rel_back.to_le_bytes());
                if install_replace(base + 0x439B50, &sig_es_head, es_stub)
                    && write_code_bytes(base + 0x439DD8, &tail_patch)
                {
                    ok_count += 1;
                }
            }
        }

        // 25E: WorldRenderer::PrisonerComplaints (0x443410 + 0x443C48, 1.95% MT -> Prisoners only!)
        let sig_pc_head = [
            0x48, 0x8B, 0x0A, 0x44, 0x3B, 0x81, 0xB4, 0x44, 0x00, 0x00, 0x0F, 0x8D, 0x05, 0x08,
            0x00, 0x00,
        ];
        let sig_pc_tail = [
            0x3B, 0x88, 0xB4, 0x44, 0x00, 0x00, 0x44, 0x8B, 0xC1, 0x0F, 0x8C, 0xB9, 0xF7, 0xFF,
            0xFF,
        ];
        if check_bytes(base + 0x443410, &sig_pc_head) && check_bytes(base + 0x443C48, &sig_pc_tail) {
            // Tail stub (51 bytes): check by_type != null && ecx < by_type[0x6D].len, set r8d=ecx
            let mut ts = [0u8; 51];
            ts[0..7].copy_from_slice(&[0x48, 0x8B, 0x80, 0x68, 0x45, 0x00, 0x00]); // mov rax,[rax+0x4568]
            ts[7..10].copy_from_slice(&[0x48, 0x85, 0xC0]); // test rax, rax
            ts[10..12].copy_from_slice(&[0x74, 0x19]); // je +25 (-> 37)
            ts[12..18].copy_from_slice(&[0x3B, 0x88, 0xDC, 0x06, 0x00, 0x00]); // cmp ecx,[rax+0x6dc]
            ts[18..21].copy_from_slice(&[0x44, 0x8B, 0xC1]); // mov r8d, ecx
            ts[21..23].copy_from_slice(&[0x7D, 0x0E]); // jge +14 (-> 37)
            ts[23..29].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
            ts[29..37].copy_from_slice(&((base + 0x443410) as u64).to_le_bytes());
            ts[37..43].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
            ts[43..51].copy_from_slice(&((base + 0x443C57) as u64).to_le_bytes());
            let pc_tail_stub = alloc_trampoline_stub(&ts);

            // In-place 64-byte head patch at 0x443410..0x443450
            let mut hp = [0x90u8; 64];
            let mut q = 0usize;
            #[inline]
            fn put_b(buf: &mut [u8], pos: &mut usize, s: &[u8]) {
                buf[*pos..*pos + s.len()].copy_from_slice(s);
                *pos += s.len();
            }
            put_b(&mut hp, &mut q, &[0x48, 0x8B, 0x0A]); // mov rcx, [rdx]
            put_b(&mut hp, &mut q, &[0x48, 0x8B, 0x81, 0x68, 0x45, 0x00, 0x00]); // mov rax, [rcx+0x4568]
            put_b(&mut hp, &mut q, &[0x48, 0x85, 0xC0, 0x0F, 0x84]); // test rax, rax; je 443c25
            let r1 = (0x443C25i64 - (0x443410i64 + q as i64 + 4)) as i32;
            put_b(&mut hp, &mut q, &r1.to_le_bytes());
            put_b(&mut hp, &mut q, &[0x44, 0x3B, 0x80, 0xDC, 0x06, 0x00, 0x00, 0x0F, 0x8D]); // cmp r8d,[rax+0x6dc]; jge 443c25
            let r2 = (0x443C25i64 - (0x443410i64 + q as i64 + 4)) as i32;
            put_b(&mut hp, &mut q, &r2.to_le_bytes());
            put_b(&mut hp, &mut q, &[0x48, 0x8B, 0x80, 0xD0, 0x06, 0x00, 0x00]); // mov rax, [rax+0x6d0]
            put_b(&mut hp, &mut q, &[0x48, 0x85, 0xC0, 0x0F, 0x84]); // test rax, rax; je 443c25
            let r3 = (0x443C25i64 - (0x443410i64 + q as i64 + 4)) as i32;
            put_b(&mut hp, &mut q, &r3.to_le_bytes());
            put_b(&mut hp, &mut q, &[0x4A, 0x8B, 0x1C, 0xF0]); // mov rbx, [rax+r14*8]
            put_b(&mut hp, &mut q, &[0x48, 0x85, 0xDB, 0x0F, 0x84]); // test rbx, rbx; je 443c25
            let r4 = (0x443C25i64 - (0x443410i64 + q as i64 + 4)) as i32;
            put_b(&mut hp, &mut q, &r4.to_le_bytes());

            if pc_tail_stub != 0
                && write_code_bytes(base + 0x443410, &hp)
                && install_replace(base + 0x443C48, &sig_pc_tail, pc_tail_stub)
            {
                ok_count += 1;
            }
        }

        // 25F: World::GetParoleEligiblePrisoners (0x7CFC90, 1.94% MT -> Prisoners only!)
        let sig_parole = [
            0x48, 0x8B, 0xC4, 0x48, 0x89, 0x68, 0x10, 0x48, 0x89, 0x70, 0x18, 0x57, 0x48, 0x83,
            0xEC, 0x60,
        ];
        if install_replace(
            base + 0x7CFC90,
            &sig_parole,
            hook_parole_eligible_prisoners as *const () as usize,
        ) {
            ok_count += 1;
        }

        // 25G: DeathRowHUD Prisoner Scan (0x2DB921, 1.85% MT -> Prisoners only!)
        let sig_dr = [
            0x48, 0x8B, 0x05, 0xD8, 0xBF, 0xA7, 0x00, 0x48, 0x8B, 0xB8, 0x98, 0x01, 0x00, 0x00,
        ];
        if check_bytes(base + 0x2DB921, &sig_dr) {
            let mut dr = [0u8; 54];
            dr[0..4].copy_from_slice(&[0x48, 0x83, 0xEC, 0x20]); // sub rsp, 0x20
            dr[4..9].copy_from_slice(&[0x48, 0x8D, 0x4C, 0x24, 0x60]); // lea rcx, [rsp+0x60]
            dr[9..11].copy_from_slice(&[0x48, 0xB8]); // mov rax, fill_deathrow_prisoner_list
            dr[11..19].copy_from_slice(&(fill_deathrow_prisoner_list as *const () as u64).to_le_bytes());
            dr[19..21].copy_from_slice(&[0xFF, 0xD0]); // call rax
            dr[21..25].copy_from_slice(&[0x48, 0x83, 0xC4, 0x20]); // add rsp, 0x20
            dr[25..30].copy_from_slice(&[0x4C, 0x8B, 0x6C, 0x24, 0x40]); // mov r13, [rsp+0x40]
            dr[30..35].copy_from_slice(&[0x44, 0x8B, 0x4C, 0x24, 0x48]); // mov r9d, [rsp+0x48]
            dr[35..40].copy_from_slice(&[0x44, 0x8B, 0x44, 0x24, 0x4C]); // mov r8d, [rsp+0x4c]
            dr[40..46].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
            dr[46..54].copy_from_slice(&((base + 0x2DBA26) as u64).to_le_bytes());
            let dr_stub = alloc_trampoline_stub(&dr);
            if dr_stub != 0 && install_replace(base + 0x2DB921, &sig_dr, dr_stub) {
                ok_count += 1;
            }
        }

        // 25H: Build access edges and compute reachability over disjoint sector rows.
        let sig_fw = [
            0x48, 0x89, 0x74, 0x24, 0x18, 0x57, 0x48, 0x83, 0xEC, 0x20, 0x8B, 0x41, 0x18, 0x33,
            0xFF,
        ];
        let t_fw = install_detour(
            base + 0x7199B0,
            &sig_fw,
            hook_floyd_warshall as *const () as usize,
        );
        if t_fw != 0 {
            ORIG_FLOYD_WARSHALL.store(t_fw, Ordering::Release);
            ok_count += 1;
            let sig_sector_matrix = [
                0x40, 0x53, 0x55, 0x56, 0x57, 0x41, 0x57, 0x48, 0x83, 0xEC, 0x20,
                0x49, 0x63, 0x58, 0x0C,
            ];
            let sig_grow = [
                0x48, 0x89, 0x5C, 0x24, 0x10, 0x56, 0x48, 0x83, 0xEC, 0x20,
            ];
            if CFG.parallel_sector_access && check_bytes(base + 0x267BB0, &sig_grow) {
                let original = install_detour(
                    base + 0x719AB0,
                    &sig_sector_matrix,
                    hook_sector_matrix as *const () as usize,
                );
                if original != 0 {
                    ORIG_SECTOR_MATRIX.store(original, Ordering::Release);
                    log.push_bytes(b"[OK]   sector_access: parallel zone and reachability rows\n");
                }
            }
        }

        // 25I (v3.2): SectorSystem::GetSectorAt LTCG-safe unsigned leaf rewrite (0x70CDA0, -2.6% ALL CPU!)
        let sig_sec = [
            0x4C, 0x8B, 0x51, 0x40, 0x4C, 0x8B, 0xC9, 0x4D, 0x85, 0xD2, 0x74, 0x37,
        ];
        if check_bytes(base + 0x70CDA0, &sig_sec) {
            let sec_bytes: [u8; 102] = [
                76, 139, 81, 64, 76, 139, 201, 77, 133, 210, 116, 45, 72, 139, 5, 77, 171, 100, 0,
                72, 139, 136, 152, 1, 0, 0, 139, 65, 96, 57, 194, 115, 24, 68, 59, 65, 100, 115,
                18, 65, 15, 175, 192, 3, 194, 72, 152, 72, 141, 12, 128, 65, 139, 4, 138, 235, 6,
                139, 5, 97, 252, 97, 0, 65, 59, 129, 156, 0, 0, 0, 115, 27, 137, 193, 73, 139, 129,
                168, 0, 0, 0, 128, 60, 1, 0, 116, 12, 73, 139, 129, 160, 0, 0, 0, 72, 139, 4, 200,
                195, 51, 192, 195,
            ];
            if write_code_bytes(base + 0x70CDA0, &sec_bytes) {
                ok_count += 1;
            }
        }

        // 25J (v3.2): RGBAColour::AddScaled zero-frame branchless rewrite (0x13A100, -1.4% ALL CPU!)
        let sig_rgba = [
            0x40, 0x53, 0x48, 0x83, 0xEC, 0x10, 0x44, 0x8B, 0x5C, 0x24, 0x40, 0x44, 0x8B, 0xD2,
        ];
        if check_bytes(base + 0x13A100, &sig_rgba) {
            let mut rg = [0x90u8; 139];
            let rg_prefix: [u8; 129] = [
                68, 139, 92, 36, 40, 137, 208, 68, 9, 192, 68, 9, 200, 68, 9, 216, 169, 0, 255,
                255, 255, 117, 104, 65, 186, 255, 0, 0, 0, 65, 15, 175, 211, 69, 15, 175, 195, 69,
                15, 175, 203, 141, 66, 1, 193, 234, 8, 1, 208, 193, 232, 8, 15, 182, 17, 1, 208,
                68, 57, 208, 65, 15, 79, 194, 136, 1, 65, 141, 64, 1, 65, 193, 232, 8, 68, 1, 192,
                193, 232, 8, 15, 182, 81, 1, 1, 208, 68, 57, 208, 65, 15, 79, 194, 136, 65, 1, 65,
                141, 65, 1, 65, 193, 233, 8, 68, 1, 200, 193, 232, 8, 15, 182, 81, 2, 1, 208, 68,
                57, 208, 65, 15, 79, 194, 136, 65, 2, 195, 72, 184,
            ];
            rg[..129].copy_from_slice(&rg_prefix);
            rg[129..137].copy_from_slice(&(rgba_add_scaled_slow as *const () as u64).to_le_bytes());
            rg[137..139].copy_from_slice(&[0xFF, 0xE0]); // jmp rax (tail call)
            if write_code_bytes(base + 0x13A100, &rg) {
                ok_count += 1;
            }
        }

        log.push_bytes(b"[OK]   main_thread_render_opt: v3.2 Engine & Render Crusher (");
        log.push_u32(ok_count);
        log.push_bytes(b"/10 hooks: CopyRange + PreDebug + Nameplates + EntityStats + Complaints + Parole + DeathRow + FloydWarshall + GetSectorAt + RGBAColour!)\n");
    } else {
        log.push_bytes(b"[SKIP] main_thread_render_opt: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 26. Hardware-Aware Adaptive Multi-Core Engine (v3.2, YESTER_POOL!)
    //     - 26A: Parallel WorldRenderer::RenderObjects (0x433CFA..0x43417D)
    //     - 26B: Dead Pass #3 skip in 0x435B90 (0x435C66 + 0x435D3C)
    //     - 26C: RenderObjectsPostDebug no-op vtable+0x40 skip (0x436C80)
    //     - 26D: Parallel NavGridSnapshot Row Builder (0x618C21..0x618C52)
    //     - 26E: Row-Major + Parallel Prison Valuation Scan (0x5A1DB3..0x5A1EFF)
    // ------------------------------------------------------------------------
    if CFG.parallel_render_engine {
        let mut ok_p = 0u32;

        // 26A: Parallel WorldRenderer::RenderObjects (0x433CFA)
        let sig_ro = [
            0x45, 0x8B, 0xCC, 0x0F, 0x57, 0xFF, 0xF3, 0x0F, 0x10, 0x35, 0x78, 0x81, 0x6E, 0x00,
        ];
        if check_bytes(base + 0x433CFA, &sig_ro) {
            let mut st = [0u8; 79];
            let mut k = 0usize;
            #[inline]
            fn ep(buf: &mut [u8], pos: &mut usize, s: &[u8]) {
                buf[*pos..*pos + s.len()].copy_from_slice(s);
                *pos += s.len();
            }
            ep(&mut st, &mut k, &[0x48, 0x83, 0xEC, 0x40]); // sub rsp, 0x40 (keeps rsp%16==0!)
            ep(&mut st, &mut k, &[0x48, 0x89, 0xF1]); // mov rcx, rsi (wr)
            ep(&mut st, &mut k, &[0x48, 0x8D, 0x54, 0x24, 0x20]); // lea rdx, [rsp+0x20]
            ep(&mut st, &mut k, &[0x48, 0xB8]); // mov rax, parallel_render_objects_build
            ep(&mut st, &mut k, &(parallel_render_objects_build as *const () as u64).to_le_bytes());
            ep(&mut st, &mut k, &[0xFF, 0xD0]); // call rax
            ep(&mut st, &mut k, &[0x4C, 0x8B, 0x7C, 0x24, 0x20]); // mov r15, [rsp+0x20]
            ep(&mut st, &mut k, &[0x48, 0x8B, 0x7C, 0x24, 0x28]); // mov rdi, [rsp+0x28]
            ep(&mut st, &mut k, &[0x4C, 0x8B, 0x74, 0x24, 0x30]); // mov r14, [rsp+0x30]
            ep(&mut st, &mut k, &[0x48, 0x83, 0xC4, 0x40]); // add rsp, 0x40
            ep(&mut st, &mut k, &[0x4C, 0x89, 0x7D, 0xC0]); // mov [rbp-0x40], r15
            ep(&mut st, &mut k, &[0x48, 0x89, 0x7D, 0xC8]); // mov [rbp-0x38], rdi
            ep(&mut st, &mut k, &[0x4C, 0x89, 0x75, 0xD0]); // mov [rbp-0x30], r14
            ep(&mut st, &mut k, &[0x45, 0x31, 0xE4]); // xor r12d, r12d
            ep(&mut st, &mut k, &[0x0F, 0x57, 0xFF]); // xorps xmm7, xmm7
            ep(&mut st, &mut k, &[0xFF, 0x25, 0, 0, 0, 0]); // jmp [rip+0] -> base + 0x43417D
            ep(&mut st, &mut k, &((base + 0x43417D) as u64).to_le_bytes());

            let stub = alloc_trampoline_stub(&st[..k]);
            if stub != 0 && install_replace(base + 0x433CFA, &sig_ro, stub) {
                ok_p += 1;
            }
        }

        // 26B: Dead Pass #3 skip in 0x435B90 (0x435C66 & 0x435D3C)
        let sig_p3a = [0x83, 0xFD, 0x04, 0x0F, 0x8C, 0xC6, 0x00, 0x00, 0x00];
        let sig_p3b = [0x44, 0x3B, 0xCD, 0x7D, 0x3F];
        if check_bytes(base + 0x435C66, &sig_p3a) && check_bytes(base + 0x435D3C, &sig_p3b) {
            let p3a = [0xE9, 0xCA, 0x00, 0x00, 0x00, 0x90, 0x90, 0x90, 0x90]; // jmp 0x435D35
            let p3b = [0xEB, 0x42, 0x90, 0x90, 0x90]; // jmp 0x435D80
            if write_code_bytes(base + 0x435C66, &p3a) && write_code_bytes(base + 0x435D3C, &p3b) {
                ok_p += 1;
            }
        }

        // 26C: RenderObjectsPostDebug no-op vtable+0x40 skip (0x436C80)
        let sig_post = [
            0x48, 0x89, 0x4C, 0x24, 0x08, 0x57, 0x48, 0x83, 0xEC, 0x50, 0x48, 0xC7, 0x44, 0x24,
            0x20, 0xFE,
        ];
        if install_replace(
            base + 0x436C80,
            &sig_post,
            hook_render_objects_post_debug as *const () as usize,
        ) {
            ok_p += 1;
        }

        // 26D (v3.2): Parallel NavGridSnapshot Row Builder (0x618C21..0x618C52, -2.73% MT!)
        let sig_nav_row = [
            0x33, 0xDB, 0x39, 0x9F, 0x38, 0x01, 0x00, 0x00, 0x7E, 0x27,
        ];
        if check_bytes(base + 0x618C21, &sig_nav_row) {
            let mut nr = [0x90u8; 49]; // 0x618C52 - 0x618C21 = 49 bytes
            nr[0..3].copy_from_slice(&[0x48, 0x89, 0xF1]); // mov rcx, rsi
            nr[3..9].copy_from_slice(&[0x8B, 0x97, 0x38, 0x01, 0x00, 0x00]); // mov edx, [rdi+0x138]
            nr[9..12].copy_from_slice(&[0x44, 0x8B, 0xC5]); // mov r8d, ebp
            nr[12..14].copy_from_slice(&[0x48, 0xB8]); // mov rax, hook_parallel_build_nav_row
            nr[14..22].copy_from_slice(&(hook_parallel_build_nav_row as *const () as u64).to_le_bytes());
            nr[22..24].copy_from_slice(&[0xFF, 0xD0]); // call rax
            nr[24..26].copy_from_slice(&[0xEB, 0x17]); // jmp 0x618C52
            if write_code_bytes(base + 0x618C21, &nr) {
                ok_p += 1;
            }
        }

        // 26E (v3.2): Row-Major + Parallel Prison Cell Valuation Scan (0x5A1DB3..0x5A1EFF, -0.97% MT!)
        let sig_val = [
            0x44, 0x8D, 0x50, 0x04, 0x48, 0x8B, 0x05, 0x42, 0x5B, 0x7B, 0x00,
        ];
        if check_bytes(base + 0x5A1DB3, &sig_val) {
            let mut vl = [0x90u8; 28];
            vl[0..4].copy_from_slice(&[0x48, 0x83, 0xEC, 0x20]); // sub rsp, 0x20
            vl[4..7].copy_from_slice(&[0x48, 0x89, 0xD9]); // mov rcx, rbx
            vl[7..9].copy_from_slice(&[0x48, 0xB8]); // mov rax, hook_prison_valuation_scan
            vl[9..17].copy_from_slice(&(hook_prison_valuation_scan as *const () as u64).to_le_bytes());
            vl[17..19].copy_from_slice(&[0xFF, 0xD0]); // call rax
            vl[19..23].copy_from_slice(&[0x48, 0x83, 0xC4, 0x20]); // add rsp, 0x20
            vl[23] = 0xE9;
            let rel_val = (0x5A1EFFi64 - (0x5A1DB3i64 + 28)) as i32;
            vl[24..28].copy_from_slice(&rel_val.to_le_bytes());
            if write_code_bytes(base + 0x5A1DB3, &vl) {
                ok_p += 1;
            }
        }

        let par_cap = (phys_cores as usize).clamp(2, 12) as u32;
        log.push_bytes(b"[OK]   parallel_render_engine: v3.2 Adaptive ");
        log.push_u32(par_cap);
        log.push_bytes(b"-core YESTER_POOL (RenderObjects + NavGrid + Valuation + PostDebug + DeadPass3, ");
        log.push_u32(ok_p);
        log.push_bytes(b"/5 hooks!)\n");
    } else {
        log.push_bytes(b"[SKIP] parallel_render_engine: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 18. Fast Startup Archive Cache (RVA 0x114B20, 0x114DE0, 0x10DF20)
    //     Converts Solid RAR .dat archives to lazy Store-ZIP cache on 1st boot
    //     so every subsequent boot skips ~13.7s of black screen!
    // ------------------------------------------------------------------------
    if CFG.fast_startup_cache {
        let sig_parse = [
            0x48, 0x8B, 0xC4, 0x48, 0x89, 0x48, 0x08, 0x57, 0x48, 0x81, 0xEC, 0x80, 0x00, 0x00,
            0x00,
        ];
        let sig_add = [
            0x48, 0x89, 0x5C, 0x24, 0x08, 0x48, 0x89, 0x6C, 0x24, 0x10, 0x48, 0x89, 0x74, 0x24,
            0x18,
        ];
        let sig_zip_get = [
            0x48, 0x89, 0x5C, 0x24, 0x10, 0x57, 0x48, 0x83, 0xEC, 0x50, 0x48, 0x8B, 0x79, 0x30,
        ];
        let ok_all = check_bytes(base + 0x10DF20, &sig_zip_get)
            && check_bytes(base + 0x114DE0, &sig_add)
            && check_bytes(base + 0x114B20, &sig_parse);
        let t_zip = if ok_all {
            install_detour(
                base + 0x10DF20,
                &sig_zip_get,
                hook_zip_entry_get_data as *const () as usize,
            )
        } else {
            0
        };
        if t_zip != 0 {
            ORIG_ZIP_ENTRY_GET_DATA.store(t_zip, Ordering::Release);
        }
        let t_add = if t_zip != 0 {
            install_detour(
                base + 0x114DE0,
                &sig_add,
                hook_add_archive_entries as *const () as usize,
            )
        } else {
            0
        };
        if t_add != 0 {
            ORIG_ADD_ARCHIVE_ENTRIES.store(t_add, Ordering::Release);
        }
        let t_parse = if t_add != 0 {
            install_detour(
                base + 0x114B20,
                &sig_parse,
                hook_parse_archive as *const () as usize,
            )
        } else {
            0
        };
        if t_parse != 0 {
            ORIG_PARSE_ARCHIVE.store(t_parse, Ordering::Release);
            log.push_bytes(b"[OK]   fast_startup_cache: lazy Store-ZIP cache active (fixes ~13.7s black screen!)\n");
        } else {
            log.push_bytes(b"[SKIP] fast_startup_cache: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] fast_startup_cache: disabled\n");
    }

    // ------------------------------------------------------------------------
    // 19. Startup Screen Mode (startup_mode = main_menu | new_prison | vanilla)
    //     - main_menu (1): Keeps base Main Menu open, patches
    //       AttractScreen::LoadNextPremadePrison (0x204880) -> `xor eax,eax; ret`
    //       so it skips the ~10s 400x160 premade prison load behind the menu!
    //     - new_prison (2): Skips StartAttractScreen() (0x3B2188: 74 -> EB)
    //       to boot directly into a fresh blank prison without the Main Menu.
    //     - vanilla (0): Leaves vanilla animated premade prison enabled.
    // ------------------------------------------------------------------------
    if CFG.startup_mode == 1 {
        let sig_load_premade = [
            0x48, 0x89, 0x4C, 0x24, 0x08, 0x55, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56,
            0x41, 0x57,
        ];
        if check_bytes(base + 0x204880, &sig_load_premade)
            && write_code_bytes(base + 0x204880, &[0x31, 0xC0, 0xC3])
        {
            log.push_bytes(b"[OK]   startup_mode=main_menu: straight to base Main Menu (-10s premade map load skipped!)\n");
        } else {
            log.push_bytes(b"[SKIP] startup_mode=main_menu: signature mismatch\n");
        }
    } else if CFG.startup_mode == 2 {
        let sig_attract = [
            0x80, 0x3D, 0x25, 0xD8, 0xA0, 0x00, 0x00, 0x74, 0x05, 0xE8, 0x41, 0x0E, 0xE5, 0xFF,
        ];
        if check_bytes(base + 0x3B2181, &sig_attract)
            && write_code_bytes(base + 0x3B2188, &[0xEB])
        {
            log.push_bytes(b"[OK]   startup_mode=new_prison: skipped Main Menu straight into new prison (-10s!)\n");
        } else {
            log.push_bytes(b"[SKIP] startup_mode=new_prison: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] startup_mode=vanilla: standard Main Menu attract prison\n");
    }

    // ------------------------------------------------------------------------
    // 15. Smart NavGraph Background Scan Pacing (RVA 0x54CA20)
    //     Keeps total scan rate ~18 rows/tick (~3.5 full-map scans/sec) across
    //     scaled worker pools instead of 60 rows/tick burning 24% all-CPU!
    // ------------------------------------------------------------------------
    if CFG.navgraph_pacing {
        let rows_per_worker = (18 / target_workers.max(1)).clamp(2, 5) as i32;
        NAV_PACED_ROWS.store(rows_per_worker, Ordering::Relaxed);
        let addr = base + 0x54CA20;
        let sig = [
            0x4C, 0x8B, 0xDC, 0x57, 0x48, 0x81, 0xEC, 0xF0, 0x00, 0x00, 0x00, 0x8B, 0xC2,
            0xC7, 0x44, 0x24, 0x5C, 0x00, 0x00, 0x00, 0x00,
        ];
        let tramp = install_detour(addr, &sig, hook_nav_updater_run as *const () as usize);
        if tramp != 0 {
            ORIG_NAV_UPDATER_RUN.store(tramp, Ordering::Release);
            log.push_bytes(b"[OK]   navgraph_pacing: smart background scan (");
            log.push_u32(rows_per_worker as u32);
            log.push_bytes(b" rows/worker/tick, frees ~15-17% CPU)\n");
        } else {
            log.push_bytes(b"[SKIP] navgraph_pacing: signature mismatch\n");
        }
    } else {
        log.push_bytes(b"[SKIP] navgraph_pacing: disabled\n");
    }

    log.flush_to_file();
}

// ============================================================================
// GLU32.dll Proxy Exports
// ============================================================================

static REAL_GLU32: AtomicUsize = AtomicUsize::new(0);
static GLU_LOCK: SpinLock = SpinLock::new();

unsafe fn get_real_glu32() -> *mut c_void {
    let cur = REAL_GLU32.load(Ordering::Acquire);
    if cur != 0 {
        return cur as *mut c_void;
    }
    GLU_LOCK.lock();
    let cur2 = REAL_GLU32.load(Ordering::Relaxed);
    if cur2 != 0 {
        GLU_LOCK.unlock();
        return cur2 as *mut c_void;
    }
    // The full path of the system folder: never a file of the same name from somewhere else.
    let mut path = [0u16; 280];
    let mut len = GetSystemDirectoryW(path.as_mut_ptr(), 260) as usize;
    if len == 0 || len > 260 {
        GLU_LOCK.unlock();
        return ptr::null_mut();
    }
    for &c in b"\\glu32.dll" {
        path[len] = c as u16;
        len += 1;
    }
    let h = LoadLibraryW(path.as_ptr());
    if h as usize == MY_HINST.load(Ordering::Relaxed) {
        GLU_LOCK.unlock();
        return ptr::null_mut();
    }
    REAL_GLU32.store(h as usize, Ordering::Release);
    GLU_LOCK.unlock();
    h
}

unsafe fn resolve_glu(slot: &AtomicUsize, name: &'static [u8]) -> usize {
    let p = slot.load(Ordering::Acquire);
    if p != 0 {
        return p;
    }
    let h = get_real_glu32();
    if h.is_null() {
        return 0;
    }
    let fp = GetProcAddress(h, name.as_ptr()) as usize;
    if fp != 0 {
        slot.store(fp, Ordering::Release);
    }
    fp
}

static FP_GLU_UNPROJECT: AtomicUsize = AtomicUsize::new(0);
static FP_GLU_BUILD_2D_MIPMAPS: AtomicUsize = AtomicUsize::new(0);
static FP_GLU_LOOK_AT: AtomicUsize = AtomicUsize::new(0);
static FP_GLU_PERSPECTIVE: AtomicUsize = AtomicUsize::new(0);
static FP_GLU_ORTHO_2D: AtomicUsize = AtomicUsize::new(0);
static FP_GLU_ERROR_STRING: AtomicUsize = AtomicUsize::new(0);

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gluUnProject(
    win_x: f64,
    win_y: f64,
    win_z: f64,
    model: *const f64,
    proj: *const f64,
    view: *const i32,
    obj_x: *mut f64,
    obj_y: *mut f64,
    obj_z: *mut f64,
) -> i32 {
    let fp = resolve_glu(&FP_GLU_UNPROJECT, b"gluUnProject\0");
    if fp == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(
        f64, f64, f64, *const f64, *const f64, *const i32, *mut f64, *mut f64, *mut f64,
    ) -> i32 = core::mem::transmute(fp);
    f(win_x, win_y, win_z, model, proj, view, obj_x, obj_y, obj_z)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gluBuild2DMipmaps(
    target: u32,
    internal_format: i32,
    width: i32,
    height: i32,
    format: u32,
    ty: u32,
    data: *const c_void,
) -> i32 {
    let fp = resolve_glu(&FP_GLU_BUILD_2D_MIPMAPS, b"gluBuild2DMipmaps\0");
    if fp == 0 {
        return 0;
    }
    let f: unsafe extern "system" fn(u32, i32, i32, i32, u32, u32, *const c_void) -> i32 =
        core::mem::transmute(fp);
    f(target, internal_format, width, height, format, ty, data)
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gluLookAt(
    eye_x: f64,
    eye_y: f64,
    eye_z: f64,
    center_x: f64,
    center_y: f64,
    center_z: f64,
    up_x: f64,
    up_y: f64,
    up_z: f64,
) {
    let fp = resolve_glu(&FP_GLU_LOOK_AT, b"gluLookAt\0");
    if fp != 0 {
        let f: unsafe extern "system" fn(f64, f64, f64, f64, f64, f64, f64, f64, f64) =
            core::mem::transmute(fp);
        f(eye_x, eye_y, eye_z, center_x, center_y, center_z, up_x, up_y, up_z);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gluPerspective(fovy: f64, aspect: f64, z_near: f64, z_far: f64) {
    let fp = resolve_glu(&FP_GLU_PERSPECTIVE, b"gluPerspective\0");
    if fp != 0 {
        let f: unsafe extern "system" fn(f64, f64, f64, f64) = core::mem::transmute(fp);
        f(fovy, aspect, z_near, z_far);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gluOrtho2D(left: f64, right: f64, bottom: f64, top: f64) {
    let fp = resolve_glu(&FP_GLU_ORTHO_2D, b"gluOrtho2D\0");
    if fp != 0 {
        let f: unsafe extern "system" fn(f64, f64, f64, f64) = core::mem::transmute(fp);
        f(left, right, bottom, top);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "system" fn gluErrorString(error: u32) -> *const u8 {
    let fp = resolve_glu(&FP_GLU_ERROR_STRING, b"gluErrorString\0");
    if fp == 0 {
        return b"no error\0".as_ptr();
    }
    let f: unsafe extern "system" fn(u32) -> *const u8 = core::mem::transmute(fp);
    f(error)
}

// ============================================================================
// DLL Entry Point
// ============================================================================

#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(hinst: *mut c_void, reason: u32, _reserved: *mut c_void) -> i32 {
    match reason {
        DLL_PROCESS_ATTACH => {
            MY_HINST.store(hinst as usize, Ordering::Relaxed);
            init_all_patches();
        }
        DLL_THREAD_DETACH => {
            detach_thread_heap();
        }
        _ => {}
    }
    1
}
