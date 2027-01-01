//! Loads the DLLs the way the game does: OPENGL32.dll and six functions of GLU32.dll. Windows only
//! starts this program if the glu32.dll beside it has everything that opengl32.dll needs.
//! Then it calls some of the functions that are only passed on, and checks the results.
#![no_std]
#![no_main]
#![allow(non_snake_case)]
use core::ffi::c_void;
use core::ptr::null;

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe { ExitProcess(99) }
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

extern "system" {
    fn ExitProcess(code: u32) -> !;
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetModuleFileNameW(module: *mut c_void, name: *mut u16, size: u32) -> u32;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *const c_void;
    fn GetStdHandle(which: u32) -> *mut c_void;
    fn WriteFile(file: *mut c_void, data: *const u8, size: u32, written: *mut u32, _: *mut c_void) -> i32;
    fn wglGetCurrentContext() -> *mut c_void;
    fn gluUnProject(x: f64, y: f64, z: f64, m: *const f64, p: *const f64, v: *const i32, a: *mut f64, b: *mut f64, c: *mut f64) -> i32;
    fn gluBuild2DMipmaps(t: u32, i: i32, w: i32, h: i32, f: u32, y: u32, d: *const c_void) -> i32;
    fn gluLookAt(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64, g: f64, h: f64, i: f64);
    fn gluPerspective(a: f64, b: f64, c: f64, d: f64);
    fn gluOrtho2D(a: f64, b: f64, c: f64, d: f64);
    fn gluErrorString(error: u32) -> *const u8;
}

unsafe fn say(text: &[u8]) {
    let mut written = 0;
    WriteFile(GetStdHandle(-11i32 as u32), text.as_ptr(), text.len() as u32, &mut written, null::<c_void>() as _);
}
unsafe fn check(right: bool, what: &[u8], code: u32) {
    say(if right { b"right: " } else { b"WRONG: " });
    say(what);
    say(b"\r\n");
    if !right {
        ExitProcess(code);
    }
}

/// As big as the game, and empty: when this program is called "Prison Architect64.exe", the patch
/// looks for the game's code in here, finds none of it and has to leave everything alone.
static mut ROOM: [u8; 0x200_0000] = [0; 0x200_0000];

/// The corners that came back, always three for a triangle.
static mut CORNERS: [[f64; 3]; 64] = [[0.0; 3]; 64];
static mut COUNT: usize = 0;
static mut KIND: u32 = 0;
unsafe extern "system" fn begin(kind: u32) {
    KIND = kind;
}
unsafe extern "system" fn corner(place: *const [f64; 3]) {
    if COUNT < 64 {
        CORNERS[COUNT] = *place;
        COUNT += 1;
    }
}
unsafe extern "system" fn end() {}
/// With this one there are only single triangles, no strips or fans.
unsafe extern "system" fn edge(_: u8) {}

const ALL: &[&[u8]] = &[
    b"gluBeginCurve\0", b"gluBeginPolygon\0", b"gluBeginSurface\0", b"gluBeginTrim\0", b"gluBuild1DMipmaps\0",
    b"gluBuild2DMipmaps\0", b"gluCylinder\0", b"gluDeleteNurbsRenderer\0", b"gluDeleteQuadric\0",
    b"gluDeleteTess\0", b"gluDisk\0", b"gluEndCurve\0", b"gluEndPolygon\0", b"gluEndSurface\0", b"gluEndTrim\0",
    b"gluErrorString\0", b"gluErrorUnicodeStringEXT\0", b"gluGetNurbsProperty\0", b"gluGetString\0",
    b"gluGetTessProperty\0", b"gluLoadSamplingMatrices\0", b"gluLookAt\0", b"gluNewNurbsRenderer\0",
    b"gluNewQuadric\0", b"gluNewTess\0", b"gluNextContour\0", b"gluNurbsCallback\0", b"gluNurbsCurve\0",
    b"gluNurbsProperty\0", b"gluNurbsSurface\0", b"gluOrtho2D\0", b"gluPartialDisk\0", b"gluPerspective\0",
    b"gluPickMatrix\0", b"gluProject\0", b"gluPwlCurve\0", b"gluQuadricCallback\0", b"gluQuadricDrawStyle\0",
    b"gluQuadricNormals\0", b"gluQuadricOrientation\0", b"gluQuadricTexture\0", b"gluScaleImage\0", b"gluSphere\0",
    b"gluTessBeginContour\0", b"gluTessBeginPolygon\0", b"gluTessCallback\0", b"gluTessEndContour\0",
    b"gluTessEndPolygon\0", b"gluTessNormal\0", b"gluTessProperty\0", b"gluTessVertex\0", b"gluUnProject\0",
];

#[no_mangle]
unsafe extern "system" fn start() -> ! {
    // Which file is "glu32.dll" for this process? It has to be the one beside this program.
    let mut name = [0u16; 10];
    for (to, from) in name.iter_mut().zip(b"glu32.dll") {
        *to = *from as u16;
    }
    let glu = GetModuleHandleW(name.as_ptr());
    let (mut own, mut its) = ([0u16; 520], [0u16; 520]);
    let n = GetModuleFileNameW(null::<c_void>() as _, own.as_mut_ptr(), 520) as usize;
    let m = GetModuleFileNameW(glu, its.as_mut_ptr(), 520) as usize;
    let folder = own[..n].iter().rposition(|&c| c == b'\\' as u16).unwrap_or(0);
    check(m == folder + 10 && own[..folder] == its[..folder], b"glu32.dll is the file beside this program", 10);

    let of = |name: &[u8]| GetProcAddress(glu, name.as_ptr());
    for name in ALL {
        if of(name).is_null() {
            check(false, &name[..name.len() - 1], 11);
        }
    }
    check(true, b"all 52 functions of glu32.dll are there", 11);
    check(wglGetCurrentContext().is_null(), b"opengl32.dll answers", 12);

    // Used by the game.
    let one = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0f64];
    let view = [0, 0, 200, 100];
    let (mut x, mut y, mut z) = (9.0, 9.0, 9.0);
    let done = gluUnProject(150.0, 25.0, 0.5, one.as_ptr(), one.as_ptr(), view.as_ptr(), &mut x, &mut y, &mut z);
    check(done == 1 && (x, y, z) == (0.5, -0.5, 0.0), b"gluUnProject", 13);
    check(!gluErrorString(0x500).is_null(), b"gluErrorString", 14);

    // Passed on, with arguments in registers and on the stack.
    type Project = unsafe extern "system" fn(f64, f64, f64, *const f64, *const f64, *const i32, *mut f64, *mut f64, *mut f64) -> i32;
    let project: Project = core::mem::transmute(of(b"gluProject\0"));
    for _ in 0..2 {
        (x, y, z) = (9.0, 9.0, 9.0);
        let done = project(0.5, -0.5, 0.0, one.as_ptr(), one.as_ptr(), view.as_ptr(), &mut x, &mut y, &mut z);
        check(done == 1 && (x, y, z) == (150.0, 25.0, 0.5), b"gluProject", 15);
    }

    // What opengl32.dll uses: an L of 3 x 1 squares is cut into triangles.
    let new: unsafe extern "system" fn() -> usize = core::mem::transmute(of(b"gluNewTess\0"));
    let callback: unsafe extern "system" fn(usize, u32, *const c_void) = core::mem::transmute(of(b"gluTessCallback\0"));
    let normal: unsafe extern "system" fn(usize, f64, f64, f64) = core::mem::transmute(of(b"gluTessNormal\0"));
    let property: unsafe extern "system" fn(usize, u32, f64) = core::mem::transmute(of(b"gluTessProperty\0"));
    let polygon: unsafe extern "system" fn(usize, *const c_void) = core::mem::transmute(of(b"gluTessBeginPolygon\0"));
    let contour: unsafe extern "system" fn(usize) = core::mem::transmute(of(b"gluTessBeginContour\0"));
    let vertex: unsafe extern "system" fn(usize, *const f64, *const f64) = core::mem::transmute(of(b"gluTessVertex\0"));
    let contour_end: unsafe extern "system" fn(usize) = core::mem::transmute(of(b"gluTessEndContour\0"));
    let polygon_end: unsafe extern "system" fn(usize) = core::mem::transmute(of(b"gluTessEndPolygon\0"));
    let delete: unsafe extern "system" fn(usize) = core::mem::transmute(of(b"gluDeleteTess\0"));
    let tess = new();
    check(tess != 0, b"gluNewTess", 16);
    callback(tess, 100100, begin as *const c_void);
    callback(tess, 100101, corner as *const c_void);
    callback(tess, 100102, end as *const c_void);
    callback(tess, 100104, edge as *const c_void);
    property(tess, 100140, 100130.0);
    normal(tess, 0.0, 0.0, 1.0);
    let shape = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 2.0, 0.0], [0.0, 2.0, 0.0f64]];
    polygon(tess, null());
    contour(tess);
    for place in &shape {
        vertex(tess, place.as_ptr(), place.as_ptr());
    }
    contour_end(tess);
    polygon_end(tess);
    delete(tess);
    let mut area = 0.0;
    for i in 0..COUNT / 3 {
        let (a, b, c) = (CORNERS[i * 3], CORNERS[i * 3 + 1], CORNERS[i * 3 + 2]);
        area += ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])) / 2.0;
    }
    check(KIND == 4 && COUNT % 3 == 0 && area == 3.0, b"the ten functions that opengl32.dll needs", 17);

    // Never true: the game's other three are only here so that they are imported.
    if KIND == 7 {
        gluBuild2DMipmaps(0, 0, 0, 0, 0, 0, null());
        gluLookAt(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        gluPerspective(0.0, 0.0, 0.0, 0.0);
        gluOrtho2D(0.0, 0.0, 0.0, 0.0);
    }
    let room = (&raw const ROOM).cast::<u8>();
    for i in 0..0x200_0000 {
        if room.add(i).read_volatile() != 0 {
            check(false, b"the patch changed a program that is not the game", 18);
        }
    }
    say(b"everything right\r\n");
    ExitProcess(0)
}
