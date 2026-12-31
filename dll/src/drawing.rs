//! Cheaper frames: work outside the simulation that a large prison makes expensive.
//!
//! # Uploads
//!
//! Sends only the used part of a vertex buffer to the graphics driver. The game collects its sprites in arrays that grow by doubling. Before drawing, it hands
//! every array to the driver, including the reserved space behind the last vertex, although it
//! only ever draws the used part (0x1425B0). In a large prison that was about 34 MB per frame,
//! copied on the main thread. The buffers keep their full size here, because the game may later
//! replace single parts of them (0x1438F0).
//!
//! Two meshes cover the whole map with six vertices per tile (0x411E10, 0x416180). They were sent
//! completely in every frame, 17 MB each on a map of 400 x 320 tiles, but only the rows that the
//! camera shows are drawn. Here only those rows are sent, right before the drawing, because the
//! game may move the visible part between the two. That is always the present state: rows outside
//! are not drawn, and once they come into view they are sent before the first drawing.
//!
//! # Sound
//!
//! The sound system (0x14E1A0) goes through every sound source of the prison up to 20 times per
//! second and looks for the nearest object of each. Here it waits after every pass until the pass
//! was only a small share of the time. In a small prison that is shorter than the game's own pause.
//!
//! # Questions to the driver
//!
//! The driver can do its work on a thread of its own (Mesa: mesa_glthread, NVIDIA: threaded
//! optimization). The game undid that: after preparing every single array it asks for errors
//! (0x1433D0), and the main thread has to wait until the driver has done everything up to there.
//! The answer only goes into the game's log. Here these questions are answered at once with "no
//! error". One of them per 64 frames still reaches the driver. Questions during loading, where the
//! game uses the answer, are not touched.

use super::*;

const VERTEX_BUFFER: usize = 0xAB6BC8; // virtual functions of the class
const UPLOAD: usize = 0x143740;
const BIND: usize = 0x143A30;
const DRAW_ARRAYS: usize = 0x143520;
const DRAW_ELEMENTS: usize = 0x143B50;

const ARRAY_BUFFER: u32 = 0x8892;
const DYNAMIC_DRAW: u32 = 0x88E8;

type FnUpload = unsafe extern "C" fn(usize);
type FnDrawArrays = unsafe extern "C" fn(usize, i32, i32);
type FnDrawElements = unsafe extern "C" fn(usize, *const u32, i32);
type GlGenBuffers = unsafe extern "C" fn(i32, *mut u32);
type GlBindBuffer = unsafe extern "C" fn(u32, u32);
type GlBufferData = unsafe extern "C" fn(u32, isize, *const c_void, u32);
type GlBufferSubData = unsafe extern "C" fn(u32, isize, isize, *const c_void);

static BASE: AtomicUsize = AtomicUsize::new(0);
/// For the statistics. Everything here runs on the game's main thread.
pub static mut UPLOADS: u32 = 0;
pub static mut USED: u64 = 0;
pub static mut RESERVED: u64 = 0;
pub static mut DRAWS_CHECKED: u32 = 0;
pub static mut DRAWS_WRONG: u32 = 0;

/// Which vertices were sent last per buffer, only kept while the result is checked.
const SLOTS: usize = 1024;
static mut SENT: [(usize, i32, i32); SLOTS] = [(0, 0, 0); SLOTS];

unsafe fn sent(buffer: usize) -> &'static mut (usize, i32, i32) {
    &mut *(&raw mut SENT).cast::<(usize, i32, i32)>().add((buffer >> 4) % SLOTS)
}

unsafe fn gl(address: usize) -> usize {
    ptr::read((BASE.load(Ordering::Relaxed) + address) as *const usize)
}

/// A mesh over the whole map: buffer, its names at the driver, used vertices, array.
#[derive(Clone, Copy, PartialEq)]
struct Mesh(usize, [i32; 4], i32, usize);
const NO_MESH: Mesh = Mesh(0, [-1; 4], 0, 0);
static mut MESHES: [Mesh; 2] = [NO_MESH; 2];
/// Uploads of only the visible rows.
pub static mut ROWS: u32 = 0;

/// Return addresses of the uploads: of the new mesh, and of the same mesh in every frame.
const MESH_NEW: [usize; 2] = [0x412482, 0x416403];
const MESH_AGAIN: [usize; 2] = [0x412A1A, 0x418C64];

unsafe fn mesh(buffer: usize) -> Mesh {
    let field = |offset: usize| ptr::read((buffer + offset) as *const i32);
    Mesh(
        buffer,
        [field(0x78), field(0x7C), field(0x80), field(0x84)],
        field(0x5C),
        ptr::read((buffer + 0x38) as *const usize),
    )
}

/// The vertices between the first and the last visible tile.
unsafe fn visible_rows(base: usize, used: i32) -> Option<(i32, i32)> {
    let app = ptr::read((base + 0xD57900) as *const usize);
    let world = if app == 0 { 0 } else { ptr::read((app + 0x198) as *const usize) };
    if world == 0 {
        return None;
    }
    let (width, height) = (ptr::read((world + 0x60) as *const i32), ptr::read((world + 0x64) as *const i32));
    let view = |offset: usize| ptr::read((app + 0x6B0 + offset) as *const i32);
    let (left, right, top, bottom) = (view(0x598), view(0x59C), view(0x5A0), view(0x5A4));
    if width as i64 * height as i64 * 6 != used as i64
        || left < 0
        || top < 0
        || right > width
        || bottom > height
        || left >= right
        || top >= bottom
    {
        return None;
    }
    Some(((top * width + left) * 6, ((bottom - 1) * width + right) * 6))
}

unsafe extern "C" {
    fn yester_upload(buffer: usize);
}
// The caller's address decides whether it is the ground mesh. The function has one argument.
core::arch::global_asm!(
    ".globl yester_upload",
    "yester_upload:",
    "mov rdx, [rsp]",
    "jmp {inner}",
    inner = sym upload,
);

/// Per mesh: it has to be sent before it is drawn, and which vertices the driver has.
static mut WAITING: [bool; 2] = [false; 2];
static mut PRESENT: [(i32, i32); 2] = [(0, 0); 2];

unsafe extern "C" fn upload(buffer: usize, from: usize) {
    let from = from.wrapping_sub(BASE.load(Ordering::Relaxed));
    for i in 0..2 {
        if from == MESH_AGAIN[i] && MESHES[i].0 == buffer && MESHES[i] == mesh(buffer) {
            WAITING[i] = true;
            return;
        }
    }
    let known = send(buffer, None);
    for i in 0..2 {
        if from == MESH_NEW[i] || from == MESH_AGAIN[i] {
            MESHES[i] = if known { mesh(buffer) } else { NO_MESH };
            WAITING[i] = false;
            PRESENT[i] = (0, MESHES[i].2);
        } else if MESHES[i].0 == buffer {
            MESHES[i] = NO_MESH;
        }
    }
}

/// The game is about to draw this buffer.
unsafe extern "C" fn hook_bind(buffer: usize) {
    let base = BASE.load(Ordering::Relaxed);
    for i in 0..2 {
        if MESHES[i].0 != buffer {
            continue;
        }
        let used = ptr::read((buffer + 0x5C) as *const i32);
        let rows = visible_rows(base, used);
        let (first, end) = rows.unwrap_or((0, used));
        // Drawn a second time with another view: the driver may not have those rows yet.
        if WAITING[i] || first < PRESENT[i].0 || end > PRESENT[i].1 {
            WAITING[i] = false;
            PRESENT[i] = (first, end);
            send(buffer, rows);
            ROWS += rows.is_some() as u32;
        }
    }
    let orig: FnUpload = core::mem::transmute(base + BIND);
    orig(buffer);
}

/// Sends the used part, or only some vertices to a buffer that exists already.
unsafe fn send(buffer: usize, rows: Option<(i32, i32)>) -> bool {
    let field = |offset: usize| ptr::read((buffer + offset) as *const i32);
    let (size, used) = (field(0x58), field(0x5C));
    let (generate, bind, data, part) = (gl(0xD2B0B0), gl(0xD2B9A8), gl(0xD2C240), gl(0xD2B5B0));
    if CFG.sim_verify {
        let (first, end) = rows.unwrap_or((0, used));
        *sent(buffer) = (buffer, first, end);
    }
    if generate == 0 || bind == 0 || data == 0 || part == 0 || used <= 0 || used > size {
        let orig: FnUpload = core::mem::transmute(BASE.load(Ordering::Relaxed) + UPLOAD);
        orig(buffer);
        return false;
    }
    let generate: GlGenBuffers = core::mem::transmute(generate);
    let bind: GlBindBuffer = core::mem::transmute(bind);
    let data: GlBufferData = core::mem::transmute(data);
    let part: GlBufferSubData = core::mem::transmute(part);
    let flag = |offset: usize| ptr::read((buffer + offset) as *const u8) != 0;
    // Present, buffer name, array, bytes per vertex: place, normal, texture place, colour.
    let arrays = [
        (true, 0x78, 0x38, 12),
        (flag(0x68), 0x7C, 0x40, 12),
        (flag(0x69), 0x80, 0x48, 8),
        (flag(0x6A), 0x84, 0x50, 4),
    ];
    UPLOADS += 1;
    for (present, name, array, bytes) in arrays {
        if !present {
            continue;
        }
        let vertices = ptr::read((buffer + array) as *const *const c_void);
        if let Some((first, end)) = rows {
            let (from, length) = (first as isize * bytes, (end - first) as isize * bytes);
            bind(ARRAY_BUFFER, field(name) as u32);
            part(ARRAY_BUFFER, from, length, vertices.offset(from));
            USED += length as u64;
            continue;
        }
        if field(name) == -1 {
            generate(1, (buffer + name) as *mut u32);
        }
        bind(ARRAY_BUFFER, field(name) as u32);
        data(ARRAY_BUFFER, size as isize * bytes, ptr::null(), DYNAMIC_DRAW);
        part(ARRAY_BUFFER, 0, used as isize * bytes, vertices);
        USED += (used as isize * bytes) as u64;
        RESERVED += (size as isize * bytes) as u64;
    }
    bind(ARRAY_BUFFER, 0);
    ptr::write((buffer + 0x30) as *mut u8, 1);
    true
}

unsafe fn check(buffer: usize, first: i64, end: i64) {
    let known = *sent(buffer);
    if known.0 == buffer {
        DRAWS_CHECKED += 1;
        if first < known.1 as i64 || end > known.2 as i64 {
            DRAWS_WRONG += 1;
            note_wrong(buffer, first, end, known);
        }
    }
}

/// The first wrong draws go into a file of their own.
#[cold]
unsafe fn note_wrong(buffer: usize, first: i64, end: i64, known: (usize, i32, i32)) {
    static mut NOTES: LogBuf = LogBuf::new();
    let notes = &mut *(&raw mut NOTES);
    if DRAWS_WRONG > 60 {
        return;
    }
    let app = ptr::read((BASE.load(Ordering::Relaxed) + 0xD57900) as *const usize);
    let view = |offset: usize| ptr::read((app + 0x6B0 + offset) as *const i32) as u32;
    let world = ptr::read((app + 0x198) as *const usize);
    let which = if MESHES[0].0 == buffer { 1 } else if MESHES[1].0 == buffer { 2 } else { 0 };
    for (name, value) in [
        (b" draw " as &[u8], DRAWS_CHECKED),
        (b" mesh ", which),
        (b" first ", first as u32),
        (b" end ", end as u32),
        (b" sent ", known.1 as u32),
        (b" to ", known.2 as u32),
        (b" used ", ptr::read((buffer + 0x5C) as *const u32)),
        (b" size ", ptr::read((buffer + 0x58) as *const u32)),
        (b" left ", view(0x598)),
        (b" right ", view(0x59C)),
        (b" top ", view(0x5A0)),
        (b" bottom ", view(0x5A4)),
        (b" width ", if world == 0 { 0 } else { ptr::read((world + 0x60) as *const u32) }),
        (b" height ", if world == 0 { 0 } else { ptr::read((world + 0x64) as *const u32) }),
    ] {
        notes.push_bytes(name);
        notes.push_u32(value);
    }
    notes.push_bytes(b"\n");
    let file = CreateFileA(
        b"yester_draws.txt\0".as_ptr(),
        GENERIC_WRITE,
        FILE_SHARE_READ,
        ptr::null(),
        CREATE_ALWAYS,
        FILE_ATTRIBUTE_NORMAL,
        ptr::null_mut(),
    );
    if file != INVALID_HANDLE_VALUE {
        let mut written = 0u32;
        WriteFile(file, notes.buf.as_ptr(), notes.len as u32, &mut written, ptr::null_mut());
        CloseHandle(file);
    }
}

unsafe extern "C" fn hook_draw_arrays(buffer: usize, first: i32, count: i32) {
    if count > 0 {
        check(buffer, first as i64, first as i64 + count as i64);
    }
    let orig: FnDrawArrays = core::mem::transmute(BASE.load(Ordering::Relaxed) + DRAW_ARRAYS);
    orig(buffer, first, count);
}

unsafe extern "C" fn hook_draw_elements(buffer: usize, indices: *const u32, count: i32) {
    if count > 0 && !indices.is_null() {
        let indices = core::slice::from_raw_parts(indices, count as usize);
        let (first, last) = indices.iter().fold((u32::MAX, 0), |(a, b), &i| (a.min(i), b.max(i)));
        check(buffer, first as i64, last as i64 + 1);
    }
    let orig: FnDrawElements = core::mem::transmute(BASE.load(Ordering::Relaxed) + DRAW_ELEMENTS);
    orig(buffer, indices, count);
}

unsafe fn replace(base: usize, slot: usize, old: usize, new: usize) -> bool {
    let place = base + VERTEX_BUFFER + slot;
    ptr::read(place as *const usize) == base + old && write_code_bytes(place, &(new as u64).to_le_bytes())
}

type FnSound = unsafe extern "C" fn(usize);
static ORIG_SOUND: AtomicUsize = AtomicUsize::new(0);
static mut SOUND_NEXT: i64 = 0;

unsafe extern "C" fn hook_sound(system: usize) {
    let start = read_qpc();
    if start < SOUND_NEXT {
        return;
    }
    let orig: FnSound = core::mem::transmute(ORIG_SOUND.load(Ordering::Relaxed));
    orig(system);
    let end = read_qpc();
    clock::add(clock::SOUND, start);
    let pause = (end - start) * (100 / CFG.sound_share.clamp(1, 100) as i64 - 1);
    SOUND_NEXT = end + pause.min(QPC_FREQ / 4);
}

// ----------------------------------------------------------------------------
// glGetError
// ----------------------------------------------------------------------------

const GET_ERROR: usize = 0xA458A8; // import table
/// `call [glGetError]` followed by `mov ebx/edi/esi, eax; test`: after every array, and twice per frame.
const QUESTIONS: [(usize, &[u8]); 3] = [
    (0x143481, &[0xFF, 0x15, 0x21, 0x24, 0x90, 0x00, 0x8B, 0xD8, 0x85, 0xC0]),
    (0x3B2081, &[0xFF, 0x15, 0x21, 0x38, 0x69, 0x00, 0x8B, 0xF8, 0x85, 0xC0]),
    (0x3B2921, &[0xFF, 0x15, 0x81, 0x2F, 0x69, 0x00, 0x8B, 0xF0, 0x85, 0xC0]),
];

#[repr(C)]
struct Questions {
    original: usize, // 0
    places: [usize; 3], // 8: return addresses
    answered: u32,   // 32
    frames: u32,     // 36
}
static mut ASKED: Questions = Questions { original: 0, places: [0; 3], answered: 0, frames: 0 };

unsafe extern "C" {
    fn yester_get_error();
}

core::arch::global_asm!(
    ".globl yester_get_error",
    "yester_get_error:",
    "mov rax, [rsp]",
    "lea rcx, [rip + {asked}]",
    "cmp rax, [rcx+8]",
    "je 2f",
    "cmp rax, [rcx+16]",
    "je 3f",
    "cmp rax, [rcx+24]",
    "je 2f",
    "4:",
    "jmp qword ptr [rcx]",
    "3:",
    "inc dword ptr [rcx+36]",
    "test dword ptr [rcx+36], 63",
    "je 4b",
    "2:",
    "inc dword ptr [rcx+32]",
    "xor eax, eax",
    "ret",
    asked = sym ASKED,
);

/// For the statistics: questions answered without the driver.
pub unsafe fn take_answered() -> u32 {
    let asked = &mut *(&raw mut ASKED);
    core::mem::take(&mut asked.answered)
}

unsafe fn install_questions(base: usize, log: &mut LogBuf) {
    if !CFG.gl_no_wait {
        log.push_bytes(b"[SKIP] gl_no_wait: disabled\n");
        return;
    }
    let asked = &mut *(&raw mut ASKED);
    for (place, (call, code)) in asked.places.iter_mut().zip(QUESTIONS) {
        if !check_bytes(base + call, code) {
            log.push_bytes(b"[SKIP] gl_no_wait: signature mismatch\n");
            return;
        }
        *place = base + call + 6;
    }
    asked.original = ptr::read((base + GET_ERROR) as *const usize);
    let new = (yester_get_error as *const () as u64).to_le_bytes();
    let done = asked.original != 0 && write_code_bytes(base + GET_ERROR, &new);
    log.push_bytes(if done {
        b"[OK]   gl_no_wait: the graphics driver can work on its own thread\n" as &[u8]
    } else {
        b"[SKIP] gl_no_wait: import table not writable\n"
    });
}

pub unsafe fn install(base: usize, log: &mut LogBuf) {
    BASE.store(base, Ordering::Release);
    install_questions(base, log);
    if CFG.card_buffers {
        // The one function that creates vertex buffers (0x142510): test cl, cl / je "without".
        // It still asks whether the driver can do it.
        let done = check_bytes(base + 0x14251F, &[0x84, 0xC9, 0x74, 0x2A]) && write_code_bytes(base + 0x142521, &[0x90, 0x90]);
        log.push_bytes(if done {
            b"[OK]   card_buffers: the picture data stays on the graphics card\n" as &[u8]
        } else {
            b"[SKIP] card_buffers: signature mismatch\n"
        });
    }
    if CFG.sound_share == 0 {
        log.push_bytes(b"[SKIP] sound_share: disabled\n");
    } else {
        let n = sim::detour(
            base + 0x14E1A0,
            &[0x48, 0x8B, 0xC4, 0x48, 0x89, 0x48, 0x08, 0x55, 0x53, 0x56, 0x57, 0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57],
            hook_sound as *const () as usize,
            &ORIG_SOUND,
        );
        log.push_bytes(if n == 1 {
            b"[OK]   sound_share: large numbers of sound sources are updated less often\n" as &[u8]
        } else {
            b"[SKIP] sound_share: signature mismatch\n"
        });
    }
    if !CFG.upload_used_only {
        log.push_bytes(b"[SKIP] upload_used_only: disabled\n");
        return;
    }
    // The start of the function and the sizes it uses must be the known ones.
    let known = check_bytes(
        base + UPLOAD,
        &[0x48, 0x89, 0x5C, 0x24, 0x08, 0x57, 0x48, 0x83, 0xEC, 0x20, 0x83, 0x79, 0x78, 0xFF],
    ) && check_bytes(base + 0x143785, &[0x48, 0x63, 0x43, 0x58])
        && check_bytes(base + 0x1425C4, &[0x44, 0x8B, 0x43, 0x5C])
        && MESH_NEW.iter().chain(&MESH_AGAIN).all(|at| check_bytes(base + at - 3, &[0xFF, 0x50, 0x20]))
        // Both draw row after row from the first visible tile on.
        && check_bytes(base + 0x412A22, &[0x44, 0x8B, 0x86, 0x98, 0x05, 0x00, 0x00, 0x44, 0x8B, 0x8E, 0x9C, 0x05])
        && check_bytes(base + 0x418C81, &[0x45, 0x8B, 0x86, 0x98, 0x05, 0x00, 0x00, 0x45, 0x8B, 0x8E, 0x9C, 0x05]);
    // The second only does something for a buffer that the first one has noted.
    let known = known && replace(base, 0x30, BIND, hook_bind as *const () as usize);
    if !known || !replace(base, 0x20, UPLOAD, yester_upload as *const () as usize) {
        log.push_bytes(b"[SKIP] upload_used_only: signature mismatch\n");
        return;
    }
    if CFG.sim_verify {
        replace(base, 0x38, DRAW_ARRAYS, hook_draw_arrays as *const () as usize);
        replace(base, 0x40, DRAW_ELEMENTS, hook_draw_elements as *const () as usize);
    }
    log.push_bytes(b"[OK]   upload_used_only: reserved vertex space stays out of the uploads\n");
}
