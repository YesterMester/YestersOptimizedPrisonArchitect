//! All other functions of glu32.dll.
//!
//! The game only uses six functions of glu32.dll. But `opengl32.dll` of Windows needs ten more
//! of them, and it gets this file, because Windows loads every DLL name only once. If one is
//! missing, Windows does not start the game at all (0xC0000139, "entry point not found"). The
//! `opengl32.dll` of Wine and Proton needs none of them.
//!
//! So everything the real file has is here as well, and goes straight to the real file.

use super::*;

macro_rules! pass_on {
    ($($number:literal $name:ident)*) => {
        const NAMES: &[&[u8]] = &[$(concat!(stringify!($name), "\0").as_bytes()),*];
        // Whatever the arguments are, they stay where they are. rax and r10 are free here.
        core::arch::global_asm!(
            $(
                concat!(".globl ", stringify!($name)),
                concat!(stringify!($name), ":"),
                concat!("mov eax, ", $number),
                "jmp yester_glu",
            )*
            ".globl yester_glu",
            "yester_glu:",
            "lea r10, [rip + {places}]",
            "mov r10, [r10 + rax*8]",
            "test r10, r10",
            "jz 2f",
            "jmp r10",
            "2:",
            "sub rsp, 0x88",
            "mov [rsp+0x20], rcx", "mov [rsp+0x28], rdx", "mov [rsp+0x30], r8", "mov [rsp+0x38], r9",
            "movups [rsp+0x40], xmm0", "movups [rsp+0x50], xmm1", "movups [rsp+0x60], xmm2",
            "movups [rsp+0x70], xmm3",
            "mov ecx, eax",
            "call {find}",
            "mov rcx, [rsp+0x20]", "mov rdx, [rsp+0x28]", "mov r8, [rsp+0x30]", "mov r9, [rsp+0x38]",
            "movups xmm0, [rsp+0x40]", "movups xmm1, [rsp+0x50]", "movups xmm2, [rsp+0x60]",
            "movups xmm3, [rsp+0x70]",
            "add rsp, 0x88",
            "test rax, rax",
            "jz 3f",
            "jmp rax",
            "3:",
            "ret", // the real file does not have it: 0
            places = sym PLACES,
            find = sym find,
        );
    };
}

pass_on! {
    0 gluBeginCurve 1 gluBeginPolygon 2 gluBeginSurface 3 gluBeginTrim 4 gluBuild1DMipmaps
    5 gluCheckExtension 6 gluCylinder 7 gluDeleteNurbsRenderer 8 gluDeleteQuadric 9 gluDeleteTess
    10 gluDisk 11 gluEndCurve 12 gluEndPolygon 13 gluEndSurface 14 gluEndTrim
    15 gluErrorUnicodeStringEXT 16 gluGetNurbsProperty 17 gluGetString 18 gluGetTessProperty
    19 gluLoadSamplingMatrices 20 gluNewNurbsRenderer 21 gluNewQuadric 22 gluNewTess
    23 gluNextContour 24 gluNurbsCallback 25 gluNurbsCurve 26 gluNurbsProperty 27 gluNurbsSurface
    28 gluPartialDisk 29 gluPickMatrix 30 gluProject 31 gluPwlCurve 32 gluQuadricCallback
    33 gluQuadricDrawStyle 34 gluQuadricNormals 35 gluQuadricOrientation 36 gluQuadricTexture
    37 gluScaleImage 38 gluSphere 39 gluTessBeginContour 40 gluTessBeginPolygon 41 gluTessCallback
    42 gluTessEndContour 43 gluTessEndPolygon 44 gluTessNormal 45 gluTessProperty 46 gluTessVertex
}

static PLACES: [AtomicUsize; 64] = [const { AtomicUsize::new(0) }; 64];
const _: () = assert!(NAMES.len() <= 64);

unsafe extern "C" fn find(number: u32) -> usize {
    resolve_glu(&PLACES[number as usize], NAMES[number as usize])
}
